//! Immutable search rows for one palette scope. No host handles, file I/O or dispatch.
use super::{Snapshot, Target, Work};
use crate::ui::channel_tabs::{Entry, Route, spaces::SPACES};
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Go {
    Where(Route),
    Reveal(u8),
    Work(Work),
    Edit(Target),
    Tab(u8),
    Bookmark(u8),
    Manage(Entry),
    Folder(u8),
    Menus,
    Customize,
    OpenAll(u8),
    Duplicate,
    Pin,
    Close,
}
#[derive(Clone)]
pub(super) struct Row {
    pub(super) searchable: String,
    pub(super) title: String,
    pub(super) detail: String,
    pub(super) icon: &'static str,
    pub(super) go: Go,
}
impl Row {
    pub(super) fn in_section(&self, page: usize, searching: bool) -> bool {
        let section = match self.go {
            Go::Work(Work::Switch(_, None)) | Go::Edit(Target::New(_)) => 1,
            Go::Tab(_) | Go::Work(Work::Switch(_, Some(_))) => 0,
            Go::Bookmark(_) | Go::Folder(_) | Go::Manage(_) => 4,
            Go::Work(Work::Recent(_)) => 3,
            _ => 2,
        };
        if page == 0 {
            searching || matches!(section, 0 | 4)
        } else {
            section == page
        }
    }
    pub(super) fn expandable(&self) -> bool {
        matches!(
            self.go,
            Go::Work(Work::Switch(_, None)) | Go::Folder(_) | Go::Bookmark(_)
        )
    }
    pub(super) fn confirm(&self) -> bool {
        matches!(
            self.go,
            Go::Work(Work::Remove(_) | Work::Replace | Work::Undo | Work::Reset(_))
        )
    }
}
pub(super) fn name(f: &Snapshot, r: Route) -> (String, String) {
    let (real, server) = f.panel.names.get(&r).cloned().unwrap_or_default();
    let label = f
        .book
        .look(r)
        .map(|g| g.name.clone())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| real.clone());
    let detail = if label != real {
        format!("{server}  {real}")
    } else {
        server
    };
    (
        if label.is_empty() {
            format!(
                "{} · {:04}",
                if r.guild.is_some() { "#" } else { "@" },
                r.channel % 10000
            )
        } else if r.guild.is_some() {
            format!("#{label}")
        } else {
            format!("@{label}")
        },
        detail,
    )
}
pub(in super::super) fn space(f: &Snapshot, i: usize) -> String {
    let g = f.book.space(i).0;
    if g.name.is_empty() {
        format!("{} {}", f.panel.menu[126], i + 1)
    } else {
        g.name.clone()
    }
}
fn path(f: &Snapshot, mut e: Entry) -> String {
    let mut names = vec![];
    while let Some(i) = f.book.parent(e) {
        names.push(f.book.groups[i as usize].name.as_str());
        e = Entry::Group(i);
    }
    names.reverse();
    names.join(" / ")
}
pub(super) fn catalog(f: &Snapshot, scope: Option<Go>) -> Vec<Row> {
    let t = &f.panel.menu;
    let b = &f.book;
    let mut rows = vec![];
    let mut add = |title: String, detail: String, icon, go| {
        rows.push(Row {
            searchable: format!(
                "{title}\0{detail} {}",
                if matches!(go, Go::Work(Work::Mode(_) | Work::OverrideMode)) {
                    &t[182]
                } else {
                    ""
                }
            )
            .to_lowercase(),
            title,
            detail,
            icon,
            go,
        })
    };
    if f.panel.private {
        return rows;
    }
    if let Some(Go::Where(route)) = scope {
        for i in 0..=b.others.len() {
            let label = space(f, i);
            for (pos, tab) in b
                .space(i)
                .1
                .iter()
                .enumerate()
                .filter(|(_, tab)| tab.route == route)
            {
                let active =
                    i == b.current && Some(tab.slot) == b.selected && f.channel == route.channel;
                let detail = format!(
                    "{} {} · {}{}",
                    t[85],
                    pos + 1,
                    label,
                    if active {
                        format!(" · {}", t[177])
                    } else {
                        String::new()
                    }
                );
                add(
                    name(f, route).0,
                    detail,
                    "▤",
                    if i == b.current {
                        Go::Tab(tab.slot)
                    } else {
                        Go::Work(Work::Switch(i, Some(tab.slot)))
                    },
                );
            }
        }
        for e in b.walk(None) {
            if let Entry::Bookmark(i) = e
                && b.favorites[i as usize] == route
            {
                let owner = b.owner(e).map_or_else(|| t[187].clone(), |k| space(f, k));
                let trail = path(f, e);
                let (title, detail) = if trail.is_empty() {
                    (252, owner)
                } else {
                    (251, format!("{owner} / {trail}"))
                };
                add(t[title].clone(), detail, "★", Go::Reveal(i));
            }
        }
        return rows;
    }
    if let Some(Go::Reveal(i)) = scope {
        let target = Entry::Bookmark(i);
        let parent = b.parent(target);
        let owner = b.owner(target);
        let entries = parent.map_or_else(|| b.sequence(), |_| b.list(parent));
        for e in entries.into_iter().filter(|e| b.owner(*e) == owner) {
            match e {
                Entry::Bookmark(k) => {
                    let (title, server) = name(f, b.favorites[k as usize]);
                    add(
                        title,
                        if k == i { t[269].clone() } else { server },
                        "★",
                        Go::Bookmark(k),
                    );
                }
                Entry::Group(k) => add(
                    b.groups[k as usize].name.clone(),
                    t[40].clone(),
                    "▸",
                    Go::Folder(k),
                ),
                Entry::Divider(_) => {}
            }
        }
        return rows;
    }
    if let Some(Go::Bookmark(i)) = scope {
        let e = Entry::Bookmark(i);
        let (title, context) = name(f, b.favorites[i as usize]);
        add(title, context, "★", Go::Bookmark(i));
        add(t[191].clone(), t[186].clone(), "›", Go::Manage(e));
        return rows;
    }
    if let Some(Go::Folder(i)) = scope {
        let routes = b.folder_routes(i);
        add(t[175].clone(), String::new(), "▸", Go::Folder(i));
        if !routes.is_empty() {
            add(
                t[17].clone(),
                format!("{} · {}", t[155], routes.len()),
                "↗",
                Go::OpenAll(i),
            );
            if b.others.len() + 1 < SPACES {
                add(
                    t[157].clone(),
                    t[163].clone(),
                    "⧉",
                    Go::Edit(Target::FromFolder(i)),
                );
            }
        }

        add(
            t[191].clone(),
            t[47].clone(),
            "›",
            Go::Manage(Entry::Group(i)),
        );
        for e in b.walk(Some(i)) {
            if let Entry::Bookmark(id) = e {
                let (title, context) = name(f, b.favorites[id as usize]);
                add(
                    title,
                    format!("{}   {context}", path(f, e)),
                    "★",
                    Go::Bookmark(id),
                );
            }
        }
        return rows;
    }
    let scoped = match scope {
        Some(Go::Work(Work::Switch(i, None))) => Some(i),
        _ => None,
    };
    {
        for i in 0..=b.others.len() {
            if scoped.is_some_and(|s| s != i) {
                continue;
            }
            let (g, tabs) = b.space(i);
            let label = space(f, i);
            if scoped.is_some() {
                if i != b.current {
                    add(
                        t[176].clone(),
                        String::new(),
                        "↗",
                        Go::Work(Work::Switch(i, None)),
                    );
                }
                add(
                    t[132].clone(),
                    String::new(),
                    "✎",
                    Go::Edit(Target::Space(i)),
                );
                if !tabs.is_empty() {
                    add(
                        t[158].clone(),
                        t[164].clone(),
                        "★",
                        Go::Edit(Target::ToFolder(i)),
                    );
                }
                if i != b.current {
                    if let Some(tab) = b.selected.and_then(|s| b.tab(s)).filter(|tab| {
                        tab.route.channel == f.channel
                            && tabs.len() < crate::ui::channel_tabs::LIMIT as usize
                    }) {
                        let ctx = name(f, tab.route).0;
                        add(
                            t[135].clone(),
                            ctx.clone(),
                            "⧉",
                            Go::Work(Work::Transfer(tab.slot, i, false)),
                        );
                        if !tab.pinned {
                            add(
                                t[134].clone(),
                                ctx,
                                "→",
                                Go::Work(Work::Transfer(tab.slot, i, true)),
                            );
                        }
                    }
                    add(
                        t[133].clone(),
                        if b.local_roots(i).is_empty() {
                            String::new()
                        } else {
                            t[190].clone()
                        },
                        "×",
                        Go::Work(Work::Remove(i)),
                    );
                }
            } else {
                let mut seen = std::collections::HashSet::new();
                let mut count = 0u32;
                let mut unread = false;
                for tab in tabs {
                    if seen.insert(tab.route.channel)
                        && let Some((n, u)) = f.panel.badges.get(&tab.route.channel)
                    {
                        count = count.saturating_add(*n);
                        unread |= *u;
                    }
                }
                let badge = if count > 0 {
                    format!("   {} · {count}", t[148])
                } else if unread {
                    format!("   {} •", t[148])
                } else {
                    String::new()
                };
                let icon = g
                    .icon
                    .checked_sub(1)
                    .and_then(|i| crate::ui::channel_tabs::SYMBOLS.get(i as usize))
                    .map_or("◇", |s| s.1);
                add(
                    label.clone(),
                    format!(
                        "{} · {}{}",
                        t[if i == b.current { 146 } else { 126 }],
                        tabs.len(),
                        badge
                    ),
                    icon,
                    Go::Work(Work::Switch(i, None)),
                );
            }
            {
                for tab in tabs {
                    let (title, context) = name(f, tab.route);
                    let here = i == b.current;
                    add(
                        title,
                        if here && b.selected == Some(tab.slot) && f.channel == tab.route.channel {
                            format!("{} · {label}   {context}", t[177])
                        } else {
                            format!("{label}   {context}")
                        },
                        if here && b.selected == Some(tab.slot) && f.channel == tab.route.channel {
                            "●"
                        } else {
                            "▤"
                        },
                        if here {
                            Go::Tab(tab.slot)
                        } else {
                            Go::Work(Work::Switch(i, Some(tab.slot)))
                        },
                    );
                }
            }
        }
    }
    {
        for e in b.walk(None) {
            let owner = b.owner(e);
            if scoped.is_some() && scoped != owner {
                continue;
            }
            let mut trail = path(f, e);
            if let Some(i) = owner {
                trail = format!("{}   {trail}", space(f, i));
            } else if !b.local.is_empty() {
                trail = format!("{}   {trail}", t[187]);
            }
            if scoped.is_some() {
                let (title, icon) = match e {
                    Entry::Bookmark(id) => (name(f, b.favorites[id as usize]).0, "★"),
                    Entry::Group(id) => (b.groups[id as usize].name.clone(), "▸"),
                    Entry::Divider(_) => (t[32].clone(), "│"),
                };
                add(title, format!("{} · {trail}", t[191]), icon, Go::Manage(e));
                continue;
            }
            match e {
                Entry::Group(i) => add(
                    b.groups[i as usize].name.clone(),
                    format!("{}   {trail}", t[40]),
                    "▸",
                    Go::Folder(i),
                ),
                Entry::Bookmark(i) => {
                    let (title, server) = name(f, b.favorites[i as usize]);
                    add(
                        title,
                        format!("{}   {trail}   {server}", t[86]),
                        "★",
                        Go::Bookmark(i),
                    )
                }
                Entry::Divider(_) if owner.is_some() => add(
                    t[32].clone(),
                    format!("{} · {trail}", t[191]),
                    "│",
                    Go::Manage(e),
                ),
                _ => {}
            }
        }
    }
    if scoped.is_some() {
        return rows;
    }
    {
        for (i, (_, tab)) in b.recent.iter().enumerate() {
            let (title, server) = name(f, tab.route);
            add(
                title,
                format!("{}   {server}", t[128]),
                "↶",
                Go::Work(Work::Recent(i)),
            );
        }
    }
    {
        if b.others.len() + 1 < SPACES {
            add(
                t[130].clone(),
                t[match b.mode() {
                    crate::ui::channel_tabs::Shelf::Shared => 183,
                    crate::ui::channel_tabs::Shelf::Local => 184,
                    crate::ui::channel_tabs::Shelf::Combined => 185,
                }]
                .clone(),
                "+",
                Go::Edit(Target::New(false)),
            );
            add(
                t[131].clone(),
                space(f, b.current),
                "⧉",
                Go::Edit(Target::New(true)),
            );
        }
    }
    {
        if let Some((n, tabs, s, g)) = f.panel.import {
            add(
                t[142].clone(),
                format!(
                    "{} {n}   {} {tabs}   {} {s}   {} {g}",
                    t[125], t[154], t[155], t[156]
                ),
                "↓",
                Go::Work(Work::Replace),
            );
            add(
                t[143].clone(),
                t[149].clone(),
                "×",
                Go::Work(Work::CancelImport),
            );
        }
        if f.panel.can_undo {
            add(t[194].clone(), t[138].clone(), "↶", Go::Work(Work::Undo));
        }
        if let Some((i, _, route)) = f.panel.previous_chat {
            add(
                t[246].clone(),
                format!("{} · {}", space(f, i), name(f, route).0),
                "↶",
                Go::Work(Work::Previous),
            );
        }
        if let Some(tab) = b
            .selected
            .and_then(|s| b.tab(s))
            .filter(|tab| tab.route.channel == f.channel)
        {
            add(
                t[245].clone(),
                name(f, tab.route).0,
                "⌕",
                Go::Where(tab.route),
            );
        }
        add(t[197].clone(), space(f, b.current), "⚙", Go::Customize);
        use crate::ui::channel_tabs::Shelf::*;
        for (i, m) in [Shared, Local, Combined].into_iter().enumerate() {
            add(
                t[183 + i].clone(),
                format!(
                    "{} · {}",
                    super::mode_scope(f),
                    t[if m == Shared { 193 } else { 192 }]
                ),
                if b.mode() == m { "✓" } else { "★" },
                Go::Work(Work::Mode(m)),
            );
        }
        let (toggle, detail) = super::mode_toggle(f);
        add(toggle.into(), detail, "↶", Go::Work(Work::OverrideMode));
        if let Some(tab) = b
            .selected
            .and_then(|s| b.tab(s))
            .filter(|tab| tab.route.channel == f.channel)
        {
            let ctx = name(f, tab.route).0;
            add(
                t[121].clone(),
                ctx.clone(),
                "✎",
                Go::Edit(Target::Chat(tab.route)),
            );
            if b.look(tab.route).is_some() {
                add(
                    t[136].clone(),
                    ctx.clone(),
                    "↺",
                    Go::Work(Work::Reset(tab.route)),
                );
            }
            add(
                t[if tab.pinned { 6 } else { 5 }].clone(),
                ctx.clone(),
                "◆",
                Go::Pin,
            );
            if !tab.pinned {
                add(t[7].clone(), ctx.clone(), "×", Go::Close);
            }
            if b.tabs.len() < crate::ui::channel_tabs::LIMIT as usize {
                add(t[0].clone(), ctx.clone(), "⧉", Go::Duplicate);
            }
        }
        add(
            t[132].clone(),
            space(f, b.current),
            "✎",
            Go::Edit(Target::Space(b.current)),
        );
        if !b.tabs.is_empty() {
            add(
                t[158].clone(),
                space(f, b.current),
                "★",
                Go::Edit(Target::ToFolder(b.current)),
            );
        }
        add(t[84].clone(), t[89].clone(), "≡", Go::Menus);
        add(
            t[137].clone(),
            space(f, b.current),
            "↕",
            Go::Work(Work::Sort),
        );
        for (id, op) in [
            (139, Work::Export),
            (140, Work::Inspect(false)),
            (141, Work::Inspect(true)),
        ] {
            add(t[id].clone(), t[149].clone(), "↓", Go::Work(op));
        }
    }
    rows
}
