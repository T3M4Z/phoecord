//! Preview and release use the same destination. Do not mutate the book
//! during a drag, so cancellation never needs a compensating move.
use super::{Input, Snapshot, draw};
use crate::ui::channel_tabs::{
    Action::Select,
    Library,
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
    source: Control,
    target: Option<(Control, Cue)>,
}
thread_local! {static CURRENT:Cell<Option<Preview>>=const{Cell::new(None)};}

pub(super) fn cue(c: Control) -> Option<Cue> {
    let preview = CURRENT.get()?;
    if preview.source == c {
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

// The destination passed to Vec::insert is measured after removal.
fn index(a: usize, b: usize, after: bool) -> usize {
    b + usize::from(after) - usize::from(a < b)
}

fn plan(f: &Snapshot, source: Control, dest: Control, after: bool) -> Option<(Cue, Input)> {
    let book = &f.book;
    let edge = Cue::Edge(after);
    let lib = |mark, op| Some((mark, Input::Library(op)));
    if source == dest {
        return None;
    }
    match (source, dest) {
        (Edit(Select(a)), Edit(Select(b))) => {
            let position = |s| book.tabs.iter().position(|t| t.slot == s);
            let i = position(a)?;
            let j = index(i, position(b)?, after);
            (i != j).then_some((
                edge,
                Input::Gesture(a, Gesture::Move(book.tabs.get(j)?.slot)),
            ))
        }
        (Edit(Select(a)), Folder(g)) => {
            let r = book.tab(a)?.route;
            if book.group_of(r.channel) == Some(g)
                || (book.favorites.len() >= crate::ui::channel_tabs::LIMIT as usize
                    && !book.favorites.contains(&r))
            {
                return None;
            }
            lib(Cue::Inside, Library::SaveTab(a, g))
        }
        (OpenFavorite(i), Folder(g)) => {
            if book.group_of(book.favorites.get(i as usize)?.channel) == Some(g) {
                return None;
            }
            lib(Cue::Inside, Library::Assign(i, Some(g)))
        }
        (Folder(a), Folder(b)) => {
            let j = index(a as usize, b as usize, after) as u8;
            if a == j {
                return None;
            }
            lib(edge, Library::MoveGroup(a, j))
        }
        (OpenFavorite(a), OpenFavorite(b)) => {
            let group = |i: u8| book.group_of(book.favorites[i as usize].channel);
            let j = index(a as usize, b as usize, after) as u8;
            if group(a) == group(b) {
                if a == j {
                    return None;
                }
                lib(edge, Library::MoveFavorite(a, j))
            } else if group(b).is_none() {
                lib(edge, Library::DropFavorite(a, j))
            } else {
                None
            }
        }
        (Divider(i), target) => {
            let at = book.boundary(target)? + u8::from(after);
            if book.dividers.contains(&at) {
                return None;
            }
            lib(edge, Library::Divider(Some(i), at))
        }
        _ => None,
    }
}

pub(super) fn preview(
    f: &Snapshot,
    source: Control,
    target: Option<(Control, bool)>,
) -> (bool, Option<Input>) {
    let mut action = None;
    let target = target.and_then(|(dest, after)| {
        let (mark, input) = plan(f, source, dest, after)?;
        action = Some(input);
        Some((dest, mark))
    });
    let next = Some(Preview { source, target });
    (CURRENT.replace(next) != next, action)
}

pub(super) fn side(f: &Snapshot, c: Control, x: f32) -> Option<(Control, bool)> {
    use crate::ui::channel_tabs::Action::{Close, Unpin};
    let c = match c {
        Edit(Close(s) | Unpin(s)) => Edit(Select(s)),
        other => other,
    };
    let mut left = 3.;
    for (b, w) in draw::cells(&f.panel) {
        if b.control == c && matches!(c, Edit(Select(_))) {
            return Some((c, x >= left + (w + 22.) / 2.));
        }
        left += w;
    }
    for row in f.panel.favorite_rows() {
        left = 3.;
        for (b, w) in f.panel.cells(row) {
            if b.control == c {
                return Some((c, x >= left + w / 2.));
            }
            left += w;
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::channel_tabs::{
        Route, Tabs,
        bar::{Bar, Labels, Options},
    };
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
        tabs.library(Library::Divider(None, 1));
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
        assert_eq!(side(&f, Folder(0), 4.), Some((Folder(0), false)));
        assert!(matches!(
            preview(&f, source, Some((dest, false))).1,
            Some(Input::Gesture(0, Gesture::Move(1)))
        ));
        assert_eq!(cue(source), Some(Cue::Source));
        assert_eq!(cue(dest), Some(Cue::Edge(false)));
        assert!(matches!(
            preview(&f, source, Some((dest, true))).1,
            Some(Input::Gesture(0, Gesture::Move(2)))
        ));
        assert!(matches!(
            preview(&f, OpenFavorite(0), Some((Folder(1), true))).1,
            Some(Input::Library(Library::Assign(0, Some(1))))
        ));
        assert_eq!(cue(Folder(1)), Some(Cue::Inside));
        assert!(matches!(
            preview(&f, Divider(0), Some((Folder(1), true))).1,
            Some(Input::Library(Library::Divider(Some(0), 2)))
        ));
        assert!(active());
        assert!(clear());
        assert_eq!(cue(source), None);
        assert_eq!(tabs.book, f.book);
    }
}
