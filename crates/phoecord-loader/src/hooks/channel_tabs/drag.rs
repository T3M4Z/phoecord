//! Preview and release use the same destination. Do not mutate the book
//! during a drag, so cancellation never needs a compensating move.
use super::{Input, Snapshot, draw};
use crate::ui::channel_tabs::{
    Action::Select,
    Book, Entry, Route,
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
enum Hint {
    Copy(usize),
    Move(u8, usize),
    Text(usize),
    Blocked(usize),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Preview {
    hint: Option<Hint>,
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

// A revision scopes indices to one account and one immutable tree. Folder
// disclosure and paging never change these identities. Ctrl spans the tree,
// Shift stays among siblings so hidden descendants cannot enter a range.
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
    let siblings = |v| book.entry(v).and_then(|e| book.parent(e));
    let order: Vec<_> = if book.entry(c).is_some() {
        book.walk(None)
            .into_iter()
            .filter(|e| book.visible_entry(*e))
            .filter_map(|x| book.control(x))
            .collect()
    } else {
        if book.rail(c).is_some() {
            return;
        }
        book.tabs.iter().map(|t| Edit(Select(t.slot))).collect()
    };
    let Some(to) = order.iter().position(|v| *v == c) else {
        return;
    };
    PICK.with_borrow_mut(|s| {
        s.items.retain(|v| order.contains(v));
        let from = s.anchor.and_then(|a| order.iter().position(|v| *v == a));
        if range
            && let Some(from) = from
            && siblings(order[from]) == siblings(c)
        {
            let span = &order[from.min(to)..=from.max(to)];
            s.items = order
                .iter()
                .copied()
                .filter(|v| {
                    (span.contains(v) && siblings(*v) == siblings(c))
                        || (add && s.items.contains(v))
                })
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
pub(super) fn collection(source: Control) -> Vec<Control> {
    PICK.with_borrow(|s| {
        if s.items.contains(&source) {
            s.items.clone()
        } else {
            vec![source]
        }
    })
}

pub(super) fn roots(book: &Book, items: &[Control]) -> Vec<Entry> {
    let all: Vec<_> = items.iter().filter_map(|&v| book.entry(v)).collect();
    all.iter()
        .copied()
        .filter(|&e| {
            book.parent(e).is_none_or(|p| {
                !all.iter()
                    .any(|a| matches!(a,Entry::Group(i) if book.contains_group(*i,p)))
            })
        })
        .collect()
}
pub(super) fn flatten(book: &Book, items: &[Entry]) -> Vec<Entry> {
    let mut result = Vec::new();
    for &e in items {
        result.push(e);
        if let Entry::Group(i) = e {
            result.extend(book.walk(Some(i)));
        }
    }
    result
}
pub(super) fn routes(book: &Book, items: &[Entry]) -> Vec<Route> {
    let mut out = Vec::new();
    for e in flatten(book, items) {
        if let Entry::Bookmark(i) = e
            && let Some(&r) = book.favorites.get(i as usize)
            && !out.contains(&r)
        {
            out.push(r);
        }
    }
    out
}
#[derive(Clone, Debug)]
pub(super) enum Batch {
    Open(Vec<Route>, usize, bool),
    Remove(Vec<Entry>),
    Dissolve(Vec<u8>),
    Rail(u8, u8, Option<(u8, bool)>),
    Pin(Vec<u8>, bool),
    Shelf(Vec<Entry>, Option<u8>, u8),
    Tabs(Vec<u8>, usize),
    Save(Vec<Route>, Option<u8>, u8),
}
impl Batch {
    pub(super) fn apply(self, book: &mut Book) {
        match self {
            Self::Open(routes, at, position) => {
                book.open_routes(&routes, at, position);
            }
            Self::Pin(slots, value) => {
                for tab in &mut book.tabs {
                    if slots.contains(&tab.slot) {
                        tab.pinned = value;
                    }
                }
            }
            Self::Rail(id, at, anchor) => book.to_rail(id, at, anchor),
            Self::Dissolve(ids) => {
                // Descending indices remain valid even for nested selections.
                for i in (0..book.groups.len()).rev() {
                    if ids.contains(&(i as u8)) {
                        book.dissolve(i as u8);
                    }
                }
            }
            Self::Remove(entries) => {
                let all = flatten(book, &entries);
                for i in (0..book.favorites.len()).rev() {
                    if all.contains(&Entry::Bookmark(i as u8)) {
                        book.remove_favorite(i);
                    }
                }
                for e in &all {
                    if matches!(e, Entry::Divider(_)) {
                        book.detach(*e);
                    }
                }
                for i in (0..book.groups.len()).rev() {
                    if all.contains(&Entry::Group(i as u8)) {
                        book.dissolve(i as u8);
                    }
                }
            }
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
            Self::Save(routes, parent, at) => book.save_copies(&routes, parent, at),
        }
    }
}
fn room_for_copy(b: &Book, entries: &[Entry]) -> bool {
    use crate::ui::channel_tabs::{BOOKMARKS, DIVIDERS, LIMIT};
    let (mut slots, mut folders, mut lines) =
        (b.favorites.len(), b.groups.len(), b.divider_count());
    for e in flatten(b, entries) {
        match e {
            Entry::Bookmark(_) => slots += 1,
            Entry::Group(_) => folders += 1,
            Entry::Divider(_) => lines += 1,
        }
    }
    slots <= BOOKMARKS && folders <= LIMIT as usize && lines <= DIVIDERS
}
fn hint(book: &Book, input: &Input) -> Option<Hint> {
    use super::session::Work;
    match input {
        Input::Work(Work::Transfer(_, i, false)) | Input::TransferEntries(_, Some(i), true) => {
            Some(Hint::Copy(*i))
        }
        Input::Batch(Batch::Shelf(items, Some(g), _)) => {
            let owner = book.owner(Entry::Group(*g));
            let changed = items.iter().filter(|&&e| book.owner(e) != owner).count();
            if changed == 0 {
                return None;
            }
            let key = if changed < items.len() {
                264
            } else if changed == 1 {
                259
            } else {
                254
            };
            Some(Hint::Move(*g, key + usize::from(owner.is_none())))
        }
        Input::Batch(Batch::Save(routes, parent, _))
            if routes.iter().any(|r| book.saved_at(*r, *parent).is_none()) =>
        {
            let local = parent.map_or_else(
                || book.mode() != crate::ui::channel_tabs::Shelf::Shared,
                |g| book.owner(Entry::Group(g)).is_some(),
            );
            Some(Hint::Text(if local { 267 } else { 268 }))
        }
        Input::Batch(Batch::Open(..)) => Some(Hint::Text(258)),
        _ => None,
    }
}
fn blocked(book: &Book, source: Control, dest: Control, inside: bool) -> Option<Hint> {
    if let Space(i) = dest
        && i as usize != book.current
        && i as usize <= book.others.len()
    {
        let items = collection(source);
        if matches!(source, Edit(Select(_))) {
            return Some(Hint::Blocked(if items.len() > 1 { 266 } else { 257 }));
        }
        if !roots(book, &items).is_empty() {
            return Some(Hint::Blocked(257));
        }
    }
    if matches!(source, Edit(Select(_))) && (dest == More || book.entry(dest).is_some()) {
        let parent = match dest {
            Folder(i) if inside => Some(i),
            _ => book.entry(dest).and_then(|e| book.parent(e)),
        };
        let routes: Vec<_> = collection(source)
            .into_iter()
            .filter_map(|v| match v {
                Edit(Select(s)) => book.tab(s).map(|t| t.route),
                _ => None,
            })
            .collect();
        if !book.can_save(&routes, parent) {
            return Some(Hint::Blocked(257));
        }
        if inside && routes.iter().all(|r| book.saved_at(*r, parent).is_some()) {
            return Some(Hint::Blocked(262));
        }
    }
    if matches!(
        dest,
        Edit(Select(_) | crate::ui::channel_tabs::Action::Duplicate)
    ) && book.entry(source).is_some()
    {
        let routes = routes(book, &roots(book, &collection(source)));
        if !routes.is_empty() {
            return Some(Hint::Blocked(257));
        }
    }
    None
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
    if let Control::Space(i) = dest {
        let i = i as usize;
        if i == book.current || i > book.others.len() {
            return None;
        }
        let op = if let [Edit(Select(slot))] = sources.as_slice() {
            if !book.can_copy_tab(*slot, i) {
                return None;
            }
            Input::Work(super::session::Work::Transfer(*slot, i, false))
        } else {
            let entries = roots(book, &sources);
            if entries.is_empty() || !room_for_copy(book, &entries) {
                return None;
            }
            Input::TransferEntries(entries, Some(i), true)
        };
        return Some((Cue::Inside, op));
    }
    let edge = Cue::Edge(after);
    let rail = book.rail(dest);
    let boundary = match dest {
        Edit(Select(i)) => Some(book.tabs.iter().position(|t| t.slot == i)? + usize::from(after)),
        Edit(crate::ui::channel_tabs::Action::Duplicate) => Some(book.tabs.len()),
        _ => rail.map(usize::from),
    };
    if let Some(at) = boundary {
        if let [Divider(id)] = sources.as_slice() {
            if book.rails.len() >= crate::ui::channel_tabs::RAIL_LIMIT
                && book.rail(source).is_none()
            {
                return None;
            }
            let anchor = if let Divider(i) = dest {
                Some((i, after))
            } else {
                None
            };
            return Some((edge, Input::Batch(Batch::Rail(*id, at as u8, anchor))));
        }
        if !matches!(source, Edit(Select(_))) {
            let routes = routes(book, &roots(book, &sources));
            if routes.is_empty()
                || book.tabs.len()
                    + routes
                        .iter()
                        .filter(|r| !book.tabs.iter().any(|t| t.route == **r))
                        .count()
                    > crate::ui::channel_tabs::LIMIT as usize
            {
                return None;
            }
            return Some((edge, Input::Batch(Batch::Open(routes, at, true))));
        }
    }
    if let Edit(Select(a)) = source {
        let slots = sources
            .iter()
            .map(|v| match v {
                Edit(Select(i)) => Some(*i),
                _ => None,
            })
            .collect::<Option<Vec<_>>>()?;
        if let Some(at) = boundary
            && !matches!(dest, Edit(Select(_)))
        {
            let pos = book.tabs[..at]
                .iter()
                .filter(|t| !slots.contains(&t.slot))
                .count();
            return Some((edge, Input::Batch(Batch::Tabs(slots, pos))));
        }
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
            _ => {
                let (cue, parent, at) = match dest {
                    Folder(g) if inside => (Cue::Inside, Some(g), u8::MAX),
                    More => (Cue::Edge(true), None, book.list(None).len() as u8),
                    _ => {
                        let e = book.entry(dest)?;
                        (edge, book.parent(e), book.boundary(dest)? + u8::from(after))
                    }
                };
                let routes = slots
                    .into_iter()
                    .map(|s| book.tab(s).map(|t| t.route))
                    .collect::<Option<Vec<_>>>()?;
                if !book.can_save(&routes, parent)
                    || (at == u8::MAX && routes.iter().all(|r| book.saved_at(*r, parent).is_some()))
                {
                    return None;
                }
                Some((cue, Input::Batch(Batch::Save(routes, parent, at))))
            }
        };
    }
    let entries = if let Divider(id) = source
        && book.rail(source).is_some()
    {
        vec![Entry::Divider(id)]
    } else {
        roots(book, &sources)
    };
    if entries.is_empty() {
        return None;
    }
    if dest == More {
        return Some((edge, Input::Batch(Batch::Shelf(entries, None, u8::MAX))));
    }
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
    let mut message = None;
    let target = target.and_then(|(dest, after, inside)| {
        let Some((mark, input)) = plan(f, source, dest, after, inside) else {
            if !f.panel.private {
                message = blocked(&f.book, source, dest, inside);
            }
            return None;
        };
        if !f.panel.private {
            message = hint(&f.book, &input);
        }
        action = Some(input);
        Some((dest, mark))
    });
    let next = Some(Preview {
        hint: message,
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
        if b.control == c
            && matches!(
                c,
                Space(_) | Divider(_) | Edit(crate::ui::channel_tabs::Action::Duplicate)
            )
        {
            return Some((c, x >= left + w / 2., false));
        }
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

pub(super) fn tab_drag() -> bool {
    CURRENT
        .get()
        .is_some_and(|v| matches!(v.source, Edit(Select(_)) | Divider(_)))
}

// Whitespace after a row means after its last visible item (including on
// overflow pages). The first ever save has its own temporary landing row.
pub(super) fn gap(f: &Snapshot, x: f32, y: f32) -> Option<(Control, bool, bool)> {
    let p = &f.panel;
    if y >= 0. && y < if p.compact { 22. } else { 32. } && x >= 3. && x < p.viewport as f32 - 144. {
        let row = draw::cells(p);
        if x >= 3. + row.iter().map(|(_, w)| w).sum::<f32>() {
            return row
                .iter()
                .rev()
                .find(|(b, _)| matches!(b.control, Edit(Select(_)) | Divider(_)))
                .map(|(b, _)| (b.control, true, false));
        }
    }
    if p.hide_fav || x < 3. || x >= p.viewport as f32 {
        return None;
    }
    let top = if p.compact { 26. } else { 36. };
    let height = if p.compact { 26. } else { 32. };
    if y < top {
        return None;
    }
    let row = ((y - top) / height).floor() as usize;
    if p.favorites.is_empty() {
        return (row == 0).then_some((More, true, false));
    }
    let start = p.favorite_rows().nth(row)?;
    let mut end = 3.;
    let mut last = None;
    for (b, w) in p.cells(start) {
        end += w;
        last = Some(b.control);
    }
    (x >= end).then_some((last?, true, false))
}

fn preview_rows(count: usize, h: i32) -> usize {
    count.min((h.max(0) as usize / 84).clamp(1, 6))
}

/// Passive overlay, no handlers. The height budget includes a remainder row.
pub(super) unsafe fn ghost(
    builders: &crate::hooks::element::Builders,
    mem: &dyn crate::hooks::abi::Memory,
    out: usize,
    frame: &Snapshot,
) -> Option<()> {
    use crate::hooks::{
        element::{Block, Child, Placement, intern},
        style::{Align, Direction, Edges, Hsla, Length, Style},
    };
    let preview = CURRENT.get()?;
    let panel = &frame.panel;
    let items = collection(preview.source);
    let (x, y, h) = preview.point;
    let n = items.len();
    let expanded = panel.drag_list && n > 1;
    let budget = if expanded { preview_rows(n, h) } else { 1 };
    let show = if expanded && n > budget && budget > 1 {
        budget - 1
    } else {
        budget
    };
    let t = &panel.menu;
    let hint = if panel.private { None } else { preview.hint };
    let mut lines = Vec::new();
    match hint {
        Some(Hint::Copy(i)) => lines.push(format!("{} «{}»", t[253], super::hub::space(frame, i))),
        Some(Hint::Move(g, id)) => {
            lines.push(format!(
                "{} «{}»",
                t[263],
                frame.book.groups.get(g as usize)?.name
            ));
            lines.push(t[id].clone());
        }
        Some(Hint::Text(id) | Hint::Blocked(id)) => lines.push(t[id].clone()),
        None => {}
    }
    let width = if !lines.is_empty() {
        244.
    } else if expanded {
        208.
    } else {
        let text = panel
            .strip
            .iter()
            .chain(&panel.off_page)
            .chain(&panel.folders)
            .chain(&panel.all_favs)
            .find(|b| b.control == preview.source)
            .map_or(0., |b| {
                b.label
                    .chars()
                    .map(|c| crate::ui::channel_tabs::bar::advance(c, 13.))
                    .sum::<f32>()
            });
        (text + if n > 1 { 86. } else { 46. }).clamp(44., 252.)
    }
    .min(panel.viewport as f32);
    let height = budget as f32 * 26. + lines.len() as f32 * 23.;
    let left = if x as f32 + 14. + width <= panel.viewport as f32 {
        x as f32 + 14.
    } else {
        (x as f32 - width - 14.).max(0.)
    };
    let margin = if lines.is_empty() { 14. } else { 36. };
    // Keep the entire shelf visible while crossing the space switcher.
    let rows = panel.favorite_rows().count().max(usize::from(
        panel.favorites.is_empty() && !panel.hide_fav && tab_drag(),
    ));
    let shelf_end = if panel.compact {
        26. + rows as f32 * 26.
    } else {
        36. + rows as f32 * 32.
    };
    let below = (y as f32 + margin).max(shelf_end);
    let top = if below + height <= h as f32 {
        below
    } else if y as f32 + margin + height <= h as f32 {
        y as f32 + margin
    } else {
        y as f32 - height - margin
    };
    let at = Placement {
        right: left.max(0.),
        top: top.max(0.),
        from_left: true,
        from_bottom: false,
    };
    let mut rows = Vec::new();
    for text in lines {
        let style = Style {
            flex: Some(Direction::Row),
            align: Some(Align::Center),
            padding: Some(Edges::xy(8., 0.)),
            height: Some(Length::Px(23.)),
            text_size: Some(12.),
            text_color: Some(Hsla::rgb(0xffffff, 1.)),
            background: Some(Hsla::rgb(
                if matches!(hint, Some(Hint::Blocked(_))) {
                    0x913840
                } else {
                    0x4752bc
                },
                1.,
            )),
            ..Default::default()
        };
        let caption = draw::clipped(&text, width - 16., 12.);
        // SAFETY: this passive row consumes only frame-local children.
        rows.push(unsafe {
            draw::make(
                builders,
                Block {
                    style,
                    children: &[Child::Text(intern(&caption)?)],
                    ..Default::default()
                },
            )
        }?);
    }
    for (i, &item) in items.iter().take(budget).enumerate() {
        let mut parts = vec![];
        let mut color = 0xffffff;
        if i == show {
            parts.push(Child::Text(intern(&format!("+ {}", n - show))?));
        } else {
            let c = if budget == 1 { preview.source } else { item };
            let count = n > 1 && budget == 1;
            if count {
                parts.push(Child::Text(intern(&format!("×{n}"))?));
            }
            if matches!(c, Divider(_)) {
                parts.push(Child::Text("────────────"));
            } else {
                let b = panel
                    .strip
                    .iter()
                    .chain(&panel.off_page)
                    .chain(&panel.folders)
                    .chain(&panel.all_favs)
                    .find(|b| b.control == c)?;
                color = panel.decoration(c).0.unwrap_or(color);
                // SAFETY: fresh passive contents from this validated frame.
                parts.extend(unsafe {
                    draw::content(
                        builders,
                        panel,
                        b,
                        width - if count { 40. } else { 0. },
                        13.,
                        true,
                        false,
                    )
                }?);
            }
        }
        let style = Style {
            flex: Some(Direction::Row),
            align: Some(Align::Center),
            gap: Some(6.),
            padding: Some(Edges::xy(6., 0.)),
            width: Some(Length::Px(width)),
            height: Some(Length::Px(26.)),
            text_color: Some(Hsla::rgb(color, 0.96)),
            text_size: Some(13.),
            clip: true,
            ..Style::default()
        };
        // SAFETY: each row consumes its own children once.
        rows.push(unsafe {
            draw::make(
                builders,
                Block {
                    style,
                    children: &parts,
                    ..Block::default()
                },
            )
        }?);
    }
    let style = Style {
        flex: Some(Direction::Column),
        width: Some(Length::Px(width)),
        height: Some(Length::Px(height)),
        radius: Some(6.),
        background: Some(Hsla::rgb(0x454b68, 0.89)),
        clip: true,
        ..Style::default()
    };
    // SAFETY: one noninteractive layer above the current root.
    unsafe {
        let child = draw::make(
            builders,
            Block {
                style,
                children: &rows,
                ..Block::default()
            },
        )?;
        #[cfg(test)]
        if super::visual::place(child, at.right, at.top) {
            return Some(());
        }
        builders.overlay(mem, out, &[child], at).ok()?.then_some(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::channel_tabs::{
        Library, Route, Tabs,
        bar::{Bar, Labels, Options},
    };
    #[test]
    fn divider_round_trip_across_bars_preserves_identity() {
        let mut f = Snapshot {
            revision: 112,
            account: 1,
            channel: 2,
            book: Book::default(),
            panel: Default::default(),
            awaiting_mount: false,
        };
        f.book.insert(
            Route {
                channel: 1000000000000000001,
                guild: None,
            },
            0,
            true,
        );
        f.book.relocate(&[Entry::Divider(12)], None, 0);
        f.book.name_group(None, "Target");
        let before = f.book.tabs.clone();
        for (target, inside) in [(Edit(Select(0)), false), (Folder(0), true)] {
            let (_, Some(Input::Batch(op))) = preview(
                &f,
                Divider(12),
                Some((target, true, inside)),
                (3., 3., 400.),
            ) else {
                panic!()
            };
            op.apply(&mut f.book);
            assert_eq!(f.book.tabs, before);
            assert!(f.book.valid());
            if !inside {
                assert_eq!(f.book.rails, [(12, 1)]);
            }
            f.revision += 1;
            clear();
        }
        assert_eq!(f.book.list(Some(0)), [Entry::Divider(12)]);
        assert!(f.book.rails.is_empty());
    }
    #[test]
    fn tab_drop_uses_empty_shelf_and_distinguishes_edge_from_inside() {
        let mut tabs = Tabs::default();
        for i in 0..2 {
            tabs.observe(
                Route {
                    channel: 1000000000000000001 + i,
                    guild: None,
                },
                true,
            );
        }
        let mut f = Snapshot {
            revision: 88,
            account: 1,
            channel: 2,
            book: tabs.book,
            panel: Default::default(),
            awaiting_mount: false,
        };
        f.panel.viewport = 900;
        let a = Edit(Select(0));
        let b = Edit(Select(1));
        choose(&f, b, false, true);
        choose(&f, a, false, true);
        let (_, Some(Input::Batch(op))) = preview(&f, b, gap(&f, 14., 43.), (14., 43., 600.))
        else {
            panic!()
        };
        assert!(tab_drag());
        op.apply(&mut f.book);
        clear();
        f.book.name_group(None, "A");
        f.book.relocate(&[Entry::Group(0)], None, 0);
        let (Cue::Inside, Input::Batch(op)) = plan(&f, b, Folder(0), true, true).unwrap() else {
            panic!()
        };
        op.apply(&mut f.book);
        let (Cue::Edge(false), Input::Batch(op)) = plan(&f, b, Folder(0), false, false).unwrap()
        else {
            panic!()
        };
        op.apply(&mut f.book);
        assert_eq!(
            f.book.sequence(),
            [Entry::Bookmark(0), Entry::Bookmark(1), Entry::Group(0)]
        );
        assert_eq!(f.book.favorites.len(), 4);
        assert_eq!(f.book.tabs.len(), 2);
        assert!(f.book.valid());
        assert_eq!(preview_rows(40, 300), 3);
        assert_eq!(preview_rows(40, 1024), 6);
        reset();
    }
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
            [Entry::Group(0), Entry::Divider(0), Entry::Bookmark(1)]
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
        assert_eq!(f.book.favorites.len(), 6);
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

#[test]
fn drop_on_another_space_copies_and_never_targets_self() {
    reset();
    let f = super::visual::fixture(1024, "ru");
    let src = Edit(Select(f.book.tabs[0].slot));
    assert!(plan(&f, src, Space(0), false, false).is_none());
    assert!(matches!(
        plan(&f, src, Space(1), false, false),
        Some((
            Cue::Inside,
            Input::Work(super::session::Work::Transfer(_, 1, false))
        ))
    ));
    assert!(matches!(
        plan(&f, OpenFavorite(0), Space(2), false, false),
        Some((Cue::Inside, Input::TransferEntries(_, Some(2), true)))
    ));
}

#[test]
fn predicted_scope_tracks_target_and_mixed_roots_and_is_cancelled() {
    let mut f = super::visual::fixture(640, "ru");
    let b = &mut f.book;
    b.shelf = crate::ui::channel_tabs::Shelf::Combined;
    assert!(b.transfer_entries(&[Entry::Group(0)], Some(0), false));
    reset();
    clear();
    let before = f.book.clone();
    let at = (10., 45., 480.);
    let src = OpenFavorite(3);
    let drop = |dest, inside| preview(&f, src, Some((dest, false, inside)), at).1;
    let hint = || CURRENT.get().unwrap().hint;
    drop(Space(1), true);
    assert_eq!(hint(), Some(Hint::Copy(1)));
    drop(Folder(0), false);
    assert_eq!(hint(), None);
    drop(Folder(0), true);
    assert_eq!(hint(), Some(Hint::Move(0, 259)));
    choose(&f, src, false, true);
    choose(&f, Folder(1), false, true);
    choose(&f, OpenFavorite(0), false, true);
    drop(Folder(0), true);
    assert_eq!(hint(), Some(Hint::Move(0, 264)));
    choose(&f, Folder(1), false, true);
    let Some(Input::Batch(action)) = drop(Folder(0), true) else {
        panic!()
    };
    assert_eq!(hint(), Some(Hint::Move(0, 264)));
    let mut result = f.book.clone();
    action.apply(&mut result);
    assert_eq!(result.owner(Entry::Bookmark(3)), Some(0));
    assert_eq!(result.owner(Entry::Bookmark(0)), Some(0));
    assert!(result.valid());
    clear();
    reset();
    assert_eq!(f.book, before);
    assert!(!active());
}
#[test]
fn copy_preview_counts_descendants_once_and_blocks_full_destinations() {
    let mut f = super::visual::fixture(640, "ru");
    reset();
    clear();
    choose(&f, Folder(0), false, true);
    choose(&f, OpenFavorite(0), false, true);
    let target = Some((Space(1), false, false));
    let at = (20., 16., 480.);
    let Some(Input::TransferEntries(items, to, copy)) = preview(&f, Folder(0), target, at).1 else {
        panic!()
    };
    assert_eq!(items, [Entry::Group(0)]);
    let mut next = f.book.clone();
    assert!(next.transfer_entries(&items, to, copy));
    assert_eq!(next.favorites.len(), f.book.favorites.len() + 2);
    while f.book.copy_to_space(1, 1) {}
    assert!(preview(&f, Edit(Select(1)), target, at).1.is_none());
    assert_eq!(CURRENT.get().unwrap().hint, Some(Hint::Blocked(257)));
    while f.book.transfer_entries(&items, to, true) {}
    assert!(preview(&f, Folder(0), target, at).1.is_none());
    assert_eq!(CURRENT.get().unwrap().hint, Some(Hint::Blocked(257)));
    clear();
    reset();
}
