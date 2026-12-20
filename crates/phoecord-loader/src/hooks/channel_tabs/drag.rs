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
    point: (i32, i32, i32),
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

fn plan(
    f: &Snapshot,
    source: Control,
    dest: Control,
    after: bool,
    inside: bool,
) -> Option<(Cue, Input)> {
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
        (OpenFavorite(i), Folder(g)) if inside => {
            if book.group_of(book.favorites.get(i as usize)?.channel) == Some(g) {
                return None;
            }
            lib(Cue::Inside, Library::Assign(i, Some(g)))
        }
        (OpenFavorite(a), OpenFavorite(b))
            if book.group_of(book.favorites[b as usize].channel).is_some() =>
        {
            let j = index(a as usize, b as usize, after) as u8;
            if a == j {
                return None;
            }
            lib(edge, Library::MoveFavorite(a, j))
        }
        (Folder(_) | Divider(_) | OpenFavorite(_), target) => {
            let at = book.boundary(target)?;
            let old = book.boundary(source);
            let pos = at + u8::from(after) - u8::from(old.is_some_and(|i| i < at));
            if old == Some(pos) {
                return None;
            }
            lib(edge, Library::Place(source, pos))
        }
        _ => None,
    }
}

pub(super) fn preview(
    f: &Snapshot,
    source: Control,
    target: Option<(Control, bool, bool)>,
    point: (f32, f32, f32),
) -> (bool, Option<Input>) {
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
    let b = panel
        .strip
        .iter()
        .chain(&panel.favorites)
        .chain(&panel.all_favs)
        .find(|b| b.control == preview.source)?;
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
    let parts = unsafe { draw::content(builders, panel, b, width, 13., true, false) }?;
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
            Some(Input::Library(Library::Assign(0, Some(1))))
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
            Some(Input::Library(Library::Place(Divider(0), 2)))
        ));
        assert!(active());
        assert!(clear());
        assert_eq!(cue(source), None);
        assert_eq!(tabs.book, f.book);
    }
}
