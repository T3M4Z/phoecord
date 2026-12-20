//! Preview and release use the same destination. Do not mutate the book
//! during a drag, so cancellation never needs a compensating move.
use super::{Input, Snapshot, draw};
use crate::ui::channel_tabs::{
    Action::Select,
    Book, Entry, LIMIT, Library, Route,
    bar::{
        Control::{self, *},
        Gesture,
    },
};
use std::cell::Cell;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Cue {
    Source,
    Inside,
    Edge(bool),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Preview {
    point: (i32, i32, i32),
    source: Control,
    target: Option<(Control, Cue)>,
}
thread_local! {static CURRENT:Cell<Option<Preview>>=const{Cell::new(None)};}

pub(super) fn cue(c: Control) -> Option<Cue> {
    let preview = CURRENT.get()?;
    if preview.source == c || (selected(preview.source) && selected(c)) {
        return Some(Cue::Source);
    }
    preview
        .target
        .filter(|(dest, _)| *dest == c)
        .map(|(_, mark)| mark)
}
pub(super) fn clear() -> bool {
    CURRENT.take().is_some()
}
pub(super) fn active() -> bool {
    CURRENT.get().is_some()
}
pub(super) fn movable(c: Control) -> bool {
    matches!(
        c,
        Edit(Select(_)) | OpenFavorite(_) | Folder(_) | Divider(_)
    )
}

// Selection belongs to one list in one immutable frame. Its ordering is the
// list's visual ordering, independent of the order in which Ctrl was clicked.
#[derive(Default)]
struct Selection {
    rev: u64,
    anchor: Option<Control>,
    items: Vec<Control>,
}
thread_local! {static PICK:std::cell::RefCell<Selection>=std::cell::RefCell::default();}
pub(super) fn reset() -> bool {
    !PICK.take().items.is_empty()
}
pub(super) fn sync(rev: u64) {
    PICK.with_borrow_mut(|s| {
        if s.rev != rev {
            *s = Selection {
                rev,
                ..Selection::default()
            };
        }
    });
}
pub(super) fn selected(c: Control) -> bool {
    PICK.with_borrow(|s| s.items.contains(&c))
}
pub(super) fn choose(f: &Snapshot, c: Control, range: bool, add: bool) {
    sync(f.revision);
    let book = &f.book;
    let order: Vec<_> = if let Some(e) = book.entry(c) {
        book.list(book.parent(e))
            .into_iter()
            .filter_map(|x| book.control(x))
            .collect()
    } else {
        book.tabs.iter().map(|t| Edit(Select(t.slot))).collect()
    };
    let Some(to) = order.iter().position(|v| *v == c) else {
        return;
    };
    PICK.with_borrow_mut(|s| {
        s.items.retain(|v| order.contains(v));
        let from = s.anchor.and_then(|a| order.iter().position(|v| *v == a));
        if range && let Some(from) = from {
            let span = &order[from.min(to)..=from.max(to)];
            s.items = order
                .iter()
                .copied()
                .filter(|v| span.contains(v) || (add && s.items.contains(v)))
                .collect();
        } else {
            if !add {
                s.items.clear();
            }
            if s.items.contains(&c) {
                s.items.retain(|v| *v != c);
            } else {
                s.items.push(c);
            }
            s.items.sort_by_key(|v| order.iter().position(|o| o == v));
            s.anchor = Some(c);
        }
    });
}
fn collection(source: Control) -> Vec<Control> {
    PICK.with_borrow(|s| {
        if s.items.contains(&source) {
            s.items.clone()
        } else {
            vec![source]
        }
    })
}

#[derive(Clone, Debug)]
pub(super) enum Batch {
    Shelf(Vec<Entry>, Option<u8>, u8),
    Tabs(Vec<u8>, usize),
    Save(Vec<u8>, u8),
}
impl Batch {
    pub(super) fn apply(self, book: &mut Book) {
        match self {
            Self::Shelf(entries, parent, at) => book.relocate(&entries, parent, at),
            Self::Tabs(slots, at) => {
                let moving: Vec<_> = book
                    .tabs
                    .iter()
                    .copied()
                    .filter(|t| slots.contains(&t.slot))
                    .collect();
                if moving.len() != slots.len() || at > book.tabs.len() - moving.len() {
                    return;
                }
                book.tabs.retain(|t| !slots.contains(&t.slot));
                book.tabs.splice(at..at, moving);
            }
            Self::Save(slots, g) => {
                let Some(routes) = saveable(book, &slots, g) else {
                    return;
                };
                let entries: Vec<_> = routes.iter().map(|r| Entry::Channel(r.channel)).collect();
                for route in routes {
                    if !book.favorites.contains(&route) {
                        book.favorites.push(route);
                    }
                }
                book.relocate(&entries, Some(g), u8::MAX);
            }
        }
    }
}
fn saveable(book: &Book, slots: &[u8], g: u8) -> Option<Vec<Route>> {
    if g as usize >= book.groups.len() {
        return None;
    }
    let mut routes = Vec::new();
    let mut n = book.favorites.len();
    for &slot in slots {
        let r = book.tab(slot)?.route;
        if routes.contains(&r) {
            continue;
        }
        if book
            .favorites
            .iter()
            .any(|other| other.channel == r.channel && *other != r)
        {
            return None;
        }
        n += usize::from(!book.favorites.contains(&r));
        routes.push(r);
    }
    (n <= LIMIT as usize && routes.iter().any(|r| book.group_of(r.channel) != Some(g)))
        .then_some(routes)
}

fn plan(
    f: &Snapshot,
    source: Control,
    dest: Control,
    after: bool,
    inside: bool,
) -> Option<(Cue, Input)> {
    let book = &f.book;
    let sources = collection(source);
    if sources.contains(&dest) {
        return None;
    }
    let edge = Cue::Edge(after);
    if let Edit(Select(a)) = source {
        let slots = sources
            .iter()
            .map(|v| match v {
                Edit(Select(i)) => Some(*i),
                _ => None,
            })
            .collect::<Option<Vec<_>>>()?;
        return match dest {
            Edit(Select(b)) => {
                let target = book.tabs.iter().position(|t| t.slot == b)?;
                let pos = book.tabs[..target]
                    .iter()
                    .filter(|t| !slots.contains(&t.slot))
                    .count()
                    + usize::from(after);
                if slots.len() == 1 {
                    if book.tabs.get(pos)?.slot == a {
                        return None;
                    }
                    Some((edge, Input::Gesture(a, Gesture::Move(book.tabs[pos].slot))))
                } else {
                    Some((edge, Input::Batch(Batch::Tabs(slots, pos))))
                }
            }
            Folder(g) => {
                saveable(book, &slots, g)?;
                Some((
                    Cue::Inside,
                    if slots.len() == 1 {
                        Input::Library(Library::SaveTab(a, g))
                    } else {
                        Input::Batch(Batch::Save(slots, g))
                    },
                ))
            }
            _ => None,
        };
    }
    let entries = sources
        .into_iter()
        .map(|v| book.entry(v))
        .collect::<Option<Vec<_>>>()?;
    let target = book.entry(dest)?;
    let (parent, at, cue) = if let Folder(i) = dest
        && inside
    {
        (Some(i), u8::MAX, Cue::Inside)
    } else {
        let parent = book.parent(target);
        let list = book.list(parent);
        let at = list.iter().position(|v| *v == target)?;
        let at = list[..at].iter().filter(|v| !entries.contains(v)).count() as u8 + u8::from(after);
        (parent, at, edge)
    };
    if let Some(p) = parent
        && entries
            .iter()
            .any(|e| matches!(e,Entry::Group(i) if book.contains_group(*i,p)))
    {
        return None;
    }
    let before = book.list(parent);
    let mut next: Vec<_> = before
        .iter()
        .copied()
        .filter(|v| !entries.contains(v))
        .collect();
    let at = (at as usize).min(next.len());
    next.splice(at..at, entries.iter().copied());
    if next == before {
        return None;
    }
    Some((cue, Input::Batch(Batch::Shelf(entries, parent, at as u8))))
}
pub(super) fn preview(
    f: &Snapshot,
    source: Control,
    target: Option<(Control, bool, bool)>,
    point: (f32, f32, f32),
) -> (bool, Option<Input>) {
    sync(f.revision);
    let mut action = None;
    let target = target.and_then(|(dest, after, inside)| {
        let (mark, input) = plan(f, source, dest, after, inside)?;
        action = Some(input);
        Some((dest, mark))
    });
    let next = Some(Preview {
        source,
        target,
        point: (
            point.0.round() as i32,
            point.1.round() as i32,
            point.2.round() as i32,
        ),
    });
    (CURRENT.replace(next) != next, action)
}

pub(super) fn side(f: &Snapshot, c: Control, x: f32) -> Option<(Control, bool, bool)> {
    use crate::ui::channel_tabs::Action::{Close, Unpin};
    let c = match c {
        Edit(Close(s) | Unpin(s)) => Edit(Select(s)),
        other => other,
    };
    let mut left = 3.;
    for (b, w) in draw::cells(&f.panel) {
        if b.control == c && matches!(c, Edit(Select(_))) {
            return Some((c, x >= left + (w + 22.) / 2., false));
        }
        left += w;
    }
    for row in f.panel.favorite_rows() {
        left = 3.;
        for (b, w) in f.panel.cells(row) {
            if b.control == c {
                let inside = matches!(c, Folder(_)) && x >= left + w * 0.24 && x < left + w * 0.76;
                return Some((c, x >= left + w / 2., inside));
            }
            left += w;
        }
    }
    None
}

/// A passive, offset ghost. No click listeners, ids or hit blocking. The
/// pointer adapter continues to test the original immutable strip geometry.
#[cfg(windows)]
pub(super) unsafe fn ghost(
    builders: &crate::hooks::element::Builders,
    mem: &dyn crate::hooks::abi::Memory,
    out: usize,
    frame: &Snapshot,
) -> Option<()> {
    use crate::hooks::{
        element::{Block, Placement},
        style::{Align, Direction, Edges, Hsla, Length, Style},
    };
    let preview = CURRENT.get()?;
    let panel = &frame.panel;
    let divider = crate::ui::channel_tabs::bar::Button::new(preview.source, "");
    let b = panel
        .strip
        .iter()
        .chain(&panel.favorites)
        .chain(&panel.all_favs)
        .chain(&panel.folders)
        .find(|b| b.control == preview.source)
        .or_else(|| matches!(preview.source, Divider(_)).then_some(&divider))?;
    let count = collection(preview.source).len();
    let width = if matches!(b.control, Divider(_)) {
        18.
    } else {
        let text: f32 = b
            .label
            .chars()
            .map(|c| crate::ui::channel_tabs::bar::advance(c, 13.))
            .sum();
        (text
            + if panel.icons.contains_key(&b.control.key())
                || panel.decoration(b.control).1.is_some()
                || panel.artwork(b.control).is_some()
            {
                44.
            } else {
                18.
            })
        .clamp(44., 220.)
    };
    let (x, y, h) = preview.point;
    let left = if x as f32 + 16. + width > panel.viewport as f32 {
        x as f32 - width - 12.
    } else {
        x as f32 + 14.
    };
    let at = Placement {
        right: left.clamp(0., (panel.viewport as f32 - width).max(0.)),
        top: (y as f32 + 15.).clamp(0., (h as f32 - 32.).max(0.)),
        from_left: true,
        from_bottom: false,
    };
    // SAFETY: same builders and live result as the strip. Every child is fresh.
    let mut parts = unsafe { draw::content(builders, panel, b, width, 13., true, false) }?;
    let width = if count > 1 {
        use crate::hooks::element::{Child, intern};
        parts.insert(0, Child::Text(intern(&format!("×{count}"))?));
        width + 40.
    } else {
        width
    };
    let at = Placement {
        right: at.right.min((panel.viewport as f32 - width).max(0.)),
        ..at
    };
    let block = Block {
        style: Style {
            flex: Some(Direction::Row),
            align: Some(Align::Center),
            gap: Some(6.),
            padding: Some(Edges::xy(6., 0.)),
            width: Some(Length::Px(width)),
            height: Some(Length::Px(28.)),
            radius: Some(6.),
            text_color: Some(Hsla::rgb(
                panel.decoration(b.control).0.unwrap_or(0xffffff),
                0.94,
            )),
            text_size: Some(13.),
            background: Some(Hsla::rgb(0x454b68, 0.83)),
            clip: true,
            ..Style::default()
        },
        children: &parts,
        ..Block::default()
    };
    // SAFETY: one new passive overlay, never retained across frames.
    unsafe {
        let child = draw::make(builders, block)?;
        builders.overlay(mem, out, &[child], at).ok()?.then_some(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::channel_tabs::{
        Route, Tabs,
        bar::{Bar, Labels, Options},
    };
    #[test]
    fn mixed_selection_keeps_visual_order_across_a_nested_move() {
        let mut tabs = Tabs::default();
        for i in 0..4 {
            tabs.observe(
                Route {
                    channel: 1000000000000000001 + i,
                    guild: None,
                },
                true,
            );
        }
        tabs.book.favorites = tabs.book.tabs.iter().map(|t| t.route).collect();
        tabs.book.name_group(None, "First");
        tabs.book.name_group(None, "Second");
        tabs.book.subgroup(0, "Child");
        tabs.library(Library::Divider(1));
        let mut f = Snapshot {
            revision: 70,
            account: 1,
            channel: 2,
            book: tabs.book,
            panel: Default::default(),
            awaiting_mount: false,
        };
        choose(&f, OpenFavorite(1), false, true);
        choose(&f, Divider(0), false, true);
        choose(&f, Folder(0), false, true);
        assert_eq!(
            collection(Folder(0)),
            [Folder(0), Divider(0), OpenFavorite(1)]
        );
        assert!(plan(&f, Folder(0), Folder(2), true, true).is_none());
        let (_, Input::Batch(op)) = plan(&f, Divider(0), Folder(1), false, true).unwrap() else {
            panic!()
        };
        op.apply(&mut f.book);
        assert!(f.book.valid());
        assert_eq!(
            f.book.list(Some(1)),
            [
                Entry::Group(0),
                Entry::Divider(0),
                Entry::Channel(f.book.favorites[1].channel)
            ]
        );
        f.revision += 1;
        sync(f.revision);
        assert!(!selected(Divider(0)));
        choose(&f, Folder(0), false, true);
        choose(&f, OpenFavorite(1), true, false);
        assert_eq!(collection(Divider(0)).len(), 3);
        let (_, Input::Batch(op)) = plan(&f, Divider(0), OpenFavorite(3), true, false).unwrap()
        else {
            panic!()
        };
        op.apply(&mut f.book);
        assert!(f.book.list(Some(1)).is_empty());
        assert!(f.book.valid());
        assert!(reset());
        let tab = |i| Edit(Select(i));
        choose(&f, tab(0), false, true);
        choose(&f, tab(2), true, false);
        choose(&f, tab(1), false, true);
        assert_eq!(collection(tab(0)), [tab(0), tab(2)]);
        let active = f.book.selected;
        let (_, Input::Batch(op)) = plan(&f, tab(0), tab(3), true, false).unwrap() else {
            panic!()
        };
        op.apply(&mut f.book);
        assert_eq!(
            f.book.tabs.iter().map(|t| t.slot).collect::<Vec<_>>(),
            [1, 3, 0, 2]
        );
        assert_eq!(active, f.book.selected);
        let (_, Input::Batch(op)) = plan(&f, tab(0), Folder(1), false, true).unwrap() else {
            panic!()
        };
        op.apply(&mut f.book);
        assert_eq!(f.book.favorites.len(), 4);
        assert_eq!(f.book.tabs.len(), 4);
        assert_eq!(f.book.groups[1].members.len(), 2);
        assert!(f.book.valid());
        reset();
    }
    #[test]
    fn preview_does_not_commit_and_uses_edges_and_folder_targets() {
        let mut tabs = Tabs::default();
        for i in 0..3 {
            tabs.observe(
                Route {
                    channel: 1000000000000000001 + i,
                    guild: None,
                },
                true,
            );
        }
        tabs.book.name_group(None, "One");
        tabs.book.name_group(None, "Two");
        tabs.library(Library::SaveTab(0, 0));
        tabs.library(Library::Divider(1));
        let panel = Bar::default().panel(
            &tabs,
            Options {
                viewport: 1024,
                ..Options::default()
            },
            &Labels::new("en".into()),
            &Default::default(),
            None,
        );
        let f = Snapshot {
            revision: 2,
            account: 1,
            channel: 2,
            book: tabs.book.clone(),
            panel,
            awaiting_mount: false,
        };
        let source = Edit(Select(0));
        let dest = Edit(Select(2));
        assert!(movable(source));
        assert_eq!(side(&f, Folder(0), 4.), Some((Folder(0), false, false)));
        assert!(matches!(
            preview(&f, source, Some((dest, false, true)), (100., 100., 500.)).1,
            Some(Input::Gesture(0, Gesture::Move(1)))
        ));
        assert_eq!(cue(source), Some(Cue::Source));
        assert_eq!(cue(dest), Some(Cue::Edge(false)));
        assert!(matches!(
            preview(&f, source, Some((dest, true, true)), (100., 100., 500.)).1,
            Some(Input::Gesture(0, Gesture::Move(2)))
        ));

        assert!(matches!(
            preview(
                &f,
                OpenFavorite(0),
                Some((Folder(1), true, true)),
                (100., 100., 500.)
            )
            .1,
            Some(Input::Batch(Batch::Shelf(_, Some(1), 0)))
        ));
        assert_eq!(cue(Folder(1)), Some(Cue::Inside));
        assert!(matches!(
            preview(
                &f,
                Divider(0),
                Some((Folder(1), true, true)),
                (100., 100., 500.)
            )
            .1,
            Some(Input::Batch(Batch::Shelf(_, Some(1), 0)))
        ));
        assert!(active());
        assert!(clear());
        assert_eq!(cue(source), None);
        assert_eq!(tabs.book, f.book);
    }
}
