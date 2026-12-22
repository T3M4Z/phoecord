//! Bind presentation only after constructing the permitted commands for this frame.
use super::super::drag::{self, Batch};
use super::*;
use crate::ui::channel_tabs::{Entry, LIMIT, MenuLayout, MenuRow};
pub(in super::super) const KINDS: [usize; 7] = [85, 86, 40, 87, 88, 89, 105];
// Stable label slots in Panel::menu. Append new labels, never renumber shipped slots.
const CATALOG: [&[u8]; 7] = [
    &[0, 62, 28, 60, 245, 3, 5, 10, 80, 24, 83, 121, 122],
    &[23, 15, 186, 61, 245, 32, 81, 14, 83, 121],
    &[17, 157, 47, 82, 15, 186, 32, 81, 57, 179, 83],
    &[15, 186, 16, 32, 81, 33, 83],
    &[79, 15, 186, 102, 180, 97, 83],
    &[12, 32, 80, 197, 182, 194, 84, 120],
    &[106, 5, 108, 83],
];
pub(in super::super) fn defaults(kind: u8) -> MenuLayout {
    MenuLayout {
        kind,
        rows: CATALOG[kind as usize]
            .iter()
            .map(|&id| MenuRow {
                id,
                line: matches!(id, 3 | 15 | 24 | 14 | 57 | 33 | 97 | 83 | 84),
                nested: matches!(id, 121 | 122),
                ..Default::default()
            })
            .collect(),
    }
}
pub(in super::super) fn merge(kind: u8, layouts: &[MenuLayout]) -> MenuLayout {
    let mut m = defaults(kind);
    if let Some(saved) = layouts.iter().find(|l| l.kind == kind) {
        let mut rows: Vec<_> = saved
            .rows
            .iter()
            .filter(|r| CATALOG[kind as usize].contains(&r.id))
            .cloned()
            .collect();
        rows.extend(
            m.rows
                .into_iter()
                .filter(|r| !saved.rows.iter().any(|x| x.id == r.id)),
        );
        m.rows = rows;
    }
    m
}
pub(super) fn layout(f: &Snapshot, kind: u8, mut rows: Vec<Item>) -> Vec<Item> {
    let t = &f.panel.menu;
    let mut main = vec![];
    let mut more = vec![];
    let mut branches: std::collections::HashMap<String, usize> = Default::default();
    for spec in merge(kind, f.book.menu_profile()).rows {
        let Some(j) = rows.iter().position(|row| row.id == Some(spec.id)) else {
            continue;
        };
        let mut row = rows.remove(j);
        if spec.hidden {
            continue;
        }
        // Preserve state-dependent verbs for reversible commands.
        if !f.panel.private && !spec.title.is_empty() && !matches!(spec.id, 3 | 5 | 62) {
            row.label = spec.title;
        }
        if !f.panel.private
            && let Some(note) = spec.note
        {
            row.note = (!note.is_empty()).then_some(note);
        }
        if !f.panel.private {
            row.tint = spec.tint;
            if !spec.plain {
                row.symbol = spec.symbol;
            }
        }
        if spec.plain {
            row.icon = "";
        }
        row.height = if row.note.is_some() { 46. } else { ROW };
        // The first visible member anchors a named submenu. No empty branches,
        // recursive user structures or changes to command capabilities.
        let target =
            if spec.nested && !spec.branch.is_empty() && !f.panel.private && spec.branch != t[27] {
                let at = *branches.entry(spec.branch.clone()).or_insert_with(|| {
                    let mut branch = Item::new(&spec.branch, "›", Command::Choices(vec![]));
                    branch.line = spec.line && !main.is_empty();
                    main.push(branch);
                    main.len() - 1
                });
                let Command::Choices(children) = &mut main[at].command else {
                    unreachable!()
                };
                children
            } else if spec.nested {
                &mut more
            } else {
                &mut main
            };
        row.line = spec.line && !target.is_empty();
        target.push(row);
    }
    // Disabled capacity warning leads the menu. Commands unknown to an old
    // customization retain their default visibility.
    rows.append(&mut main);
    let mut main = rows;
    if !more.is_empty() {
        main.push(Item::action(t, 27, "›", Command::Choices(more)));
    }
    if main.is_empty() && !f.panel.private {
        main.push(Item::action(t, 84, "✎", Command::Design));
    }
    if let Some(first) = main.first_mut() {
        first.line = false;
    }
    main
}
pub(super) fn removal(f: &Snapshot, id: usize, entries: Vec<Entry>) -> Item {
    let t = &f.panel.menu;
    let count = drag::flatten(&f.book, &entries).len();
    let folders = entries.iter().any(|e| matches!(e, Entry::Group(_)));
    let mut confirm = Item::action(
        t,
        66,
        "×",
        Command::Send(Input::Batch(Batch::Remove(entries))),
    )
    .danger();
    confirm.label = format!("{} · {count}", t[196]);
    if folders {
        confirm.note = Some(t[104].clone());
        confirm.height = 46.;
    }
    Item::action(t, id, "×", Command::Choices(vec![confirm])).danger()
}
pub(super) fn commands(f: &Snapshot, c: Control) -> (u8, Vec<Item>) {
    use Control::*;
    let picked = drag::collection(match c {
        Edit(Action::Close(i) | Action::Unpin(i)) => Edit(Action::Select(i)),
        _ => c,
    });
    for_selection(f, c, picked)
}
pub(super) fn for_selection(f: &Snapshot, c: Control, picked: Vec<Control>) -> (u8, Vec<Item>) {
    use Control::*;
    let t = &f.panel.menu;
    let b = &f.book;
    let (kind, mut rows) = if picked.len() > 1 {
        let entries = drag::roots(b, &picked);
        let slots: Vec<_> = picked
            .iter()
            .filter_map(|v| {
                if let Edit(Action::Select(i)) = v {
                    Some(*i)
                } else {
                    None
                }
            })
            .collect();
        let tabs = !slots.is_empty();
        let routes = if tabs {
            slots
                .iter()
                .filter_map(|&s| b.tab(s).map(|tab| tab.route))
                .collect()
        } else {
            drag::routes(b, &entries)
        };
        let batch = |k: usize, icon, op| Item::action(t, k, icon, Command::Send(Input::Batch(op)));
        let mut rows = vec![];
        if !tabs && !routes.is_empty() {
            let extra = routes
                .iter()
                .filter(|r| !b.tabs.iter().any(|tab| tab.route == **r))
                .count();
            if b.tabs.len() + extra <= LIMIT as usize {
                let mut open = batch(79, "↗", Batch::Open(routes.clone(), b.tabs.len(), false));
                open.note = Some(format!("{} · {}", routes.len(), t[99]));
                rows.push(open);
            } else {
                rows.push(Item::action(t, 107, "!", Command::Disabled));
            }
        }
        let mut moves = vec![];
        let mut copies = vec![];
        for (parent, label) in std::iter::once((None, t[16].clone()))
            .chain(destinations(f).into_iter().map(|(i, s)| (Some(i), s)))
        {
            let dest = |op| {
                Item::new(
                    &label,
                    if parent.is_none() { "★" } else { "▸" },
                    Command::Send(Input::Batch(op)),
                )
            };
            if !tabs && entries.iter().any(|&e|b.parent(e)!=parent)
                && !entries.iter().any(|e|matches!(e,Entry::Group(i) if parent.is_some_and(|p|b.contains_group(*i,p)))){
                moves.push(dest(Batch::Shelf(entries.clone(),parent,u8::MAX)));
            }
            if b.can_save(&routes, parent)
                && routes.iter().any(|r| b.saved_at(*r, parent).is_none())
            {
                copies.push(dest(Batch::Save(routes.clone(), parent, u8::MAX)));
            }
        }
        if !moves.is_empty() {
            rows.push(Item::action(t, 15, "→", Command::Choices(moves)));
        }
        if !copies.is_empty() {
            rows.push(Item::action(
                t,
                if tabs { 106 } else { 102 },
                "⧉",
                Command::Choices(copies),
            ));
        }
        if tabs {
            let pin = slots.iter().any(|&s| b.tab(s).is_some_and(|v| !v.pinned));
            rows.push(batch(
                if pin { 5 } else { 6 },
                if pin { "◆" } else { "◇" },
                Batch::Pin(slots.clone(), pin),
            ));
            if pin {
                let count = slots
                    .iter()
                    .filter(|&&s| b.tab(s).is_some_and(|tab| !tab.pinned))
                    .count();
                let mut confirm =
                    Item::action(t, 66, "×", Command::Send(Input::CloseSelected(slots))).danger();
                confirm.label.push_str(&format!(" ({count})"));
                rows.push(Item::action(t, 108, "×", Command::Choices(vec![confirm])).danger());
            }
        } else if !entries.is_empty() {
            if picked.iter().all(|c| matches!(c, Folder(_))) {
                let ids = picked
                    .iter()
                    .filter_map(|c| if let Folder(i) = c { Some(*i) } else { None })
                    .collect();
                rows.push(batch(180, "↗", Batch::Dissolve(ids)));
            }
            rows.push(removal(f, 97, entries));
        }
        (if tabs { 6 } else { 4 }, rows)
    } else {
        let kind = match c {
            Edit(Action::Select(_) | Action::Close(_) | Action::Unpin(_)) => 0,
            OpenFavorite(_) => 1,
            Folder(_) => 2,
            Divider(_) => 3,
            _ => 5,
        };
        (kind, available(f, c, true))
    };
    if !f.panel.private {
        if matches!(kind, 1..=4) {
            let entries = drag::roots(b, &picked);
            if !entries.is_empty() {
                let mut destinations = vec![];
                for to in std::iter::once(None).chain((0..=b.others.len()).map(Some)) {
                    let mut children = vec![];
                    for copy in [false, true] {
                        if entries
                            .iter()
                            .all(|&e| b.owner(e) == to && b.parent(e).is_none())
                        {
                            continue;
                        }
                        children.push(Item::action(
                            t,
                            if copy { 189 } else { 188 },
                            if copy { "⧉" } else { "→" },
                            Command::Send(Input::TransferEntries(entries.clone(), to, copy)),
                        ));
                    }
                    if children.is_empty() {
                        continue;
                    }
                    let choices = Command::Choices(children);
                    destinations.push(match to {
                        Some(i) => {
                            Item::new(&super::super::hub::space(f, i), "›", choices).workspace(f, i)
                        }
                        None => Item::new(&t[187], "›", choices),
                    });
                }
                if !destinations.is_empty() {
                    rows.push(Item::action(t, 186, "›", Command::Choices(destinations)));
                }
            }
        }
        if let Folder(i) = c
            && kind == 2
            && b.others.len() + 1 < crate::ui::channel_tabs::spaces::SPACES
            && !b.folder_routes(i).is_empty()
        {
            rows.push(Item::action(
                t,
                157,
                "⧉",
                Command::Personal(super::super::session::Target::FromFolder(i)),
            ));
        }
        let route = match c {
            Edit(Action::Select(slot) | Action::Close(slot) | Action::Unpin(slot)) if kind == 0 => {
                if let Some(tab) = b.tab(slot) {
                    let mut dests = vec![];
                    for i in 0..=b.others.len() {
                        if i == b.current || b.space(i).1.len() >= LIMIT as usize {
                            continue;
                        }
                        let mut choices = vec![];
                        for moving in [false, true] {
                            if moving && tab.pinned {
                                continue;
                            }
                            choices.push(Item::action(
                                t,
                                if moving { 134 } else { 135 },
                                if moving { "→" } else { "⧉" },
                                Command::Send(Input::Work(super::super::session::Work::Transfer(
                                    slot, i, moving,
                                ))),
                            ));
                        }
                        dests.push(
                            Item::new(
                                &super::super::hub::space(f, i),
                                "›",
                                Command::Choices(choices),
                            )
                            .workspace(f, i),
                        );
                    }
                    if !dests.is_empty() {
                        rows.push(Item::action(t, 122, "›", Command::Choices(dests)));
                    }
                }
                b.tab(slot).map(|v| v.route)
            }
            OpenFavorite(i) if kind == 1 => b.favorites.get(i as usize).copied(),
            _ => None,
        };
        if let Some(r) = route {
            rows.push(Item::action(t, 245, "⌕", Command::Where(r)));
            rows.push(Item::action(
                t,
                121,
                "✎",
                Command::Personal(super::super::session::Target::Chat(r)),
            ));
        }
    }
    let mut tools = if kind == 5 {
        vec![]
    } else {
        available(f, More, true)
    };
    if !f.panel.private {
        use super::super::session::Work;
        use crate::ui::channel_tabs::Shelf::*;
        let mut modes: Vec<_> = [Shared, Local, Combined]
            .into_iter()
            .enumerate()
            .map(|(i, m)| {
                let mut row = Item::action(
                    t,
                    183 + i,
                    if b.mode() == m { "✓" } else { " " },
                    Command::Send(Input::Work(Work::Mode(m))),
                );
                row.note = Some(t[if m == Shared { 193 } else { 192 }].clone());
                row.height = 46.;
                row
            })
            .collect();
        let (label, detail) = super::super::hub::mode_toggle(f);
        let mut toggle = Item::new(label, "↶", Command::Send(Input::Work(Work::OverrideMode)));
        toggle.line = true;
        toggle.note = Some(detail);
        toggle.height = 46.;
        modes.push(toggle);
        let mut mode = Item::action(t, 182, "›", Command::Choices(modes));
        mode.note = Some(super::super::hub::mode_scope(f).into());
        mode.height = 46.;
        tools.push(mode);
        if f.panel.can_undo {
            tools.push(Item::action(
                t,
                194,
                "↶",
                Command::Send(Input::Work(Work::Undo)),
            ));
        }
        tools.push(Item::action(t, 197, "⚙", Command::Customize));
        tools.push(Item::action(t, 120, "⌕", Command::Hub));
        tools.push(Item::action(t, 84, "✎", Command::Design));
    }
    // Prefer contextual insertion over adding a second divider at the end.
    tools.retain(|tool| tool.id.is_none() || !rows.iter().any(|row| row.id == tool.id));
    if kind == 5 {
        rows.extend(tools);
    } else {
        let tools = layout(f, 5, tools);
        if tools.is_empty() {
            return (kind, rows);
        }

        rows.push(Item::action(t, 83, "›", Command::Choices(tools)));
    }
    (kind, rows)
}

#[test]
fn deletion_counts_once_and_obeys_saved_layout() {
    use Control::*;
    let mut f = super::super::visual::fixture(640, "ru");
    let (kind, rows) = for_selection(&f, Folder(0), vec![Folder(0), Folder(2), OpenFavorite(1)]);
    assert_eq!(kind, 4);
    let r = rows.iter().find(|r| r.id == Some(97)).unwrap();
    let Command::Choices(children) = &r.command else {
        panic!()
    };
    assert!(children[0].label.ends_with("· 4"));
    assert!(children[0].danger && children[0].note.is_some());
    let mut old = defaults(2);
    old.rows.retain(|r| r.id != 179);
    f.book.menus = vec![old];
    let (kind, rows) = for_selection(&f, Folder(0), vec![Folder(0)]);
    let visible = layout(&f, kind, rows.clone());
    for id in [57, 179, 186] {
        assert!(visible.iter().any(|r| r.id == Some(id)));
    }
    let mut customized = merge(kind, &f.book.menus);
    customized
        .rows
        .iter_mut()
        .find(|r| r.id == 179)
        .unwrap()
        .hidden = true;
    f.book.menus = vec![customized];
    assert!(!layout(&f, kind, rows).iter().any(|r| r.id == Some(179)));
}
