//! GPUI popovers for the app strip. The Phoenix menu hook extends an
//! existing native menu and cannot open one for an arbitrary GPUI child.
use super::{Bridge, Input, Message, Snapshot, draw};
use crate::hooks::{
    abi::Memory,
    element::{Block, Builders, Child, Placement, intern},
    style::{Align, Direction, Edges, Hsla, Length, Style},
};
use crate::ui::channel_tabs::{
    Action, Library,
    bar::{Control, Gesture, Panel, advance},
};
use std::{cell::RefCell, sync::atomic::Ordering};

const WIDTH: f32 = 216.;
const PAD: f32 = 6.;
const ROW: f32 = 30.;
const SEP: f32 = 9.;

#[derive(Clone)]
enum Command {
    Design,
    Customize,
    Where(crate::ui::channel_tabs::Route),
    Hub,
    Personal(super::session::Target),
    Send(Input),
    Name(Option<u8>),
    SaveNew(u8),
    Create(super::Target),
    Editor(u8),
    Branch(u8),
    Rule(u8),
    Empty(u8),
    Sub(u8),
    Choices(Vec<Item>),
    Disabled,
}
#[derive(Clone)]
struct Item {
    symbol: u8,
    tint: u8,
    workspace: Option<crate::ui::channel_tabs::Group>,
    id: Option<u8>,
    label: String,
    note: Option<String>,
    icon: &'static str,
    command: Command,
    height: f32,
    danger: bool,
    line: bool,
}

impl Item {
    fn control(&self) -> Option<Control> {
        match self.command {
            Command::Branch(i) | Command::Empty(i) => Some(Control::Folder(i)),
            Command::Rule(i) => Some(Control::Divider(i)),
            Command::Send(Input::OpenMember(i)) => Some(Control::OpenFavorite(i)),
            _ => None,
        }
    }
    fn action(t: &[String], i: usize, icon: &'static str, command: Command) -> Self {
        let mut row = Self::new(&t[i], icon, command);
        row.id = Some(match i {
            63 => 62,
            4 => 3,
            6 => 5,
            7..=9 | 11 => 24,
            _ => i as u8,
        });
        row
    }
    fn new(label: &str, icon: &'static str, command: Command) -> Self {
        Self {
            workspace: None,
            symbol: 0,
            tint: 0,
            id: None,
            label: label.to_owned(),
            note: None,
            icon,
            command,
            height: ROW,
            danger: false,
            line: false,
        }
    }
    fn workspace(mut self, f: &Snapshot, i: usize) -> Self {
        self.workspace = Some(f.book.space(i).0.clone());
        self
    }
    fn member(mut self, compact: bool) -> Self {
        self.height = if compact { 22. } else { 28. };
        self
    }
    fn split(mut self) -> Self {
        self.line = true;
        self
    }
    fn danger(mut self) -> Self {
        self.danger = true;
        self
    }
}

// All three pickers use the displayed tree order. Start with the leaf
// so truncation never hides the destination behind a long ancestor name.
fn destinations(frame: &Snapshot) -> Vec<(u8, String)> {
    use crate::ui::channel_tabs::Entry;
    let book = &frame.book;
    book.walk(None)
        .into_iter()
        .filter(|e| book.visible_entry(*e))
        .filter_map(|e| {
            let Entry::Group(i) = e else { return None };
            if frame.panel.private {
                return Some((i, "••••".into()));
            }
            let mut label = book.groups[i as usize].name.clone();
            if book.mode() == crate::ui::channel_tabs::Shelf::Combined && book.owner(e).is_some() {
                label.insert_str(0, "· ");
            }
            let mut parent = book.parent(e);
            while let Some(p) = parent {
                label.push_str(" ‹ ");
                label.push_str(&book.groups[p as usize].name);
                parent = book.parent(Entry::Group(p));
            }
            Some((i, label))
        })
        .collect()
}
fn insertions(frame: &Snapshot, g: u8) -> Vec<Item> {
    use Command::*;
    let t = &frame.panel.menu;
    let book = &frame.book;
    let limit = crate::ui::channel_tabs::LIMIT as usize;
    let mut rows = vec![];
    if frame.panel.quick_save
        && let Some(slot) = book.selected
        && let Some(tab) = book.tab(slot)
        && book.saved_at(tab.route, Some(g)).is_none()
        && book.favorites.len() < crate::ui::channel_tabs::BOOKMARKS
    {
        rows.push(Item::action(
            t,
            59,
            "★",
            Send(Input::Library(Library::SaveTab(slot, g))),
        ));
    }
    if !frame.panel.private && book.groups.len() < limit {
        rows.push(Item::action(t, 53, "＋", Sub(g)));
    }
    if book.next_divider().is_some() {
        rows.push(Item::action(
            t,
            54,
            "─",
            Send(Input::Library(Library::Insert(Some(g), u8::MAX))),
        ));
    }
    rows
}
pub(super) mod actions;
fn items(frame: &Snapshot, control: Control, context: bool) -> Vec<Item> {
    if !context {
        return available(frame, control, false);
    }
    let (kind, rows) = actions::commands(frame, control);
    let mut rows = actions::layout(frame, kind, rows);
    // Keep an entry point even when the proxy or the native settings page
    // is unavailable. This preference is independent of the menu designer.
    if kind == 5
        && matches!(control, Control::More | Control::Edit(Action::Duplicate))
        && !frame.panel.private
    {
        use crate::ui::channel_tabs::bar::MenuClick::*;
        let t = &frame.panel.menu;
        let current = frame.panel.base.menu_click;
        let mut selected = String::new();
        let choices = [Ctrl, CtrlShift, Off]
            .into_iter()
            .enumerate()
            .map(|(i, value)| {
                let label = &t[272 + i];
                let checked = value == current;
                if checked {
                    selected = label.clone();
                }
                Item::new(
                    label,
                    if checked { "✓" } else { " " },
                    Command::Send(Input::MenuClick(value)),
                )
            })
            .collect();
        let mut item = Item::new(&t[271], "›", Command::Choices(choices)).split();
        item.note = Some(selected);
        item.height = 46.;
        rows.push(item);
    }
    rows
}
fn available(frame: &Snapshot, control: Control, context: bool) -> Vec<Item> {
    use Command::*;
    use Control::*;
    let book = &frame.book;
    let p = &frame.panel;
    let t = &p.menu;
    let lib = |i: usize, icon, op| Item::action(t, i, icon, Send(Input::Library(op)));
    let mut rows = Vec::new();
    let create = || Item::action(t, 12, "＋", Name(None));
    match control {
        Edit(Action::Select(slot) | Action::Close(slot) | Action::Unpin(slot)) => {
            let Some(tab) = book.tab(slot) else {
                return rows;
            };
            let saved = book.saved_at(tab.route, None).is_some();
            let total = book
                .favorites
                .iter()
                .enumerate()
                .filter(|(i, r)| {
                    **r == tab.route
                        && book.visible_entry(crate::ui::channel_tabs::Entry::Bookmark(*i as u8))
                })
                .count();
            let act = |i: usize, icon, op| Item::action(t, i, icon, Send(Input::Gesture(slot, op)));
            if book.tabs.len() < crate::ui::channel_tabs::LIMIT as usize {
                rows.push(act(0, "⧉", Gesture::Duplicate));
            }
            let limit = crate::ui::channel_tabs::LIMIT as usize;
            let room = book.favorites.len() < crate::ui::channel_tabs::BOOKMARKS;
            if saved || room {
                rows.push(act(if saved { 63 } else { 62 }, "★", Gesture::Favorite));
            }
            if room {
                let mut groups = Vec::new();

                for (j, title) in destinations(frame) {
                    let current = book.saved_at(tab.route, Some(j)).is_some();
                    groups.push(Item::new(
                        &title,
                        if current { "✓" } else { "▸" },
                        if current {
                            Disabled
                        } else {
                            Send(Input::Library(Library::SaveTab(slot, j)))
                        },
                    ));
                }
                if !p.private && book.groups.len() < limit {
                    let new = Item::action(t, 12, "＋", SaveNew(slot));
                    groups.push(if groups.is_empty() { new } else { new.split() });
                }
                if !groups.is_empty() {
                    rows.push(Item::action(t, 28, "▸", Choices(groups)));
                }
            }
            if total > usize::from(saved) {
                let mut remove = lib(60, "×", Library::RemoveAll(slot)).danger();
                remove.label.push_str(&format!(" ({total})"));
                rows.push(Item::action(t, 60, "›", Choices(vec![remove])).danger());
            }
            rows.push(
                act(
                    if tab.minimized { 4 } else { 3 },
                    if tab.minimized { "□" } else { "−" },
                    Gesture::Minimize,
                )
                .split(),
            );
            rows.push(act(
                if tab.pinned { 6 } else { 5 },
                if tab.pinned { "◇" } else { "◆" },
                Gesture::Pin,
            ));
            if let Some(pin) = rows.last_mut() {
                pin.note = Some(t[if tab.pinned { 74 } else { 46 }].clone());
                pin.height = 46.;
            }
            if p.can_reopen {
                rows.push(act(10, "↶", Gesture::Reopen).split());
            }
            let mut close = vec![];
            let at = book.tabs.iter().position(|t| t.slot == slot).unwrap();
            let left = book.tabs[..at].iter().any(|t| !t.pinned);
            let right = book.tabs[at + 1..].iter().any(|t| !t.pinned);
            if left || right {
                close.push(act(8, "↔", Gesture::Others));
            }
            if left && right {
                close.push(act(11, "←", Gesture::Left));
                close.push(act(9, "→", Gesture::Right));
            }
            if !tab.pinned {
                close.insert(0, act(7, "×", Gesture::Close).danger());
            }
            if close.len() == 1 {
                rows.push(close.remove(0).split());
            } else if !close.is_empty() {
                rows.push(Item::action(t, 24, "×", Choices(close)).danger().split());
            }
        }
        Folder(g) if !context => {
            for e in book.list(Some(g)) {
                let item = match book.control(e) {
                    Some(OpenFavorite(i)) => Item::new(
                        &p.all_favs[i as usize].label,
                        "★",
                        Send(Input::OpenMember(i)),
                    ),
                    Some(Folder(j)) => Item::new(&p.folders[j as usize].label, "›", Branch(j)),
                    Some(Divider(i)) => {
                        let mut item = Item::new("", "", Command::Rule(i));
                        item.height = 14.;
                        rows.push(item);
                        continue;
                    }
                    _ => continue,
                };
                rows.push(item.member(p.compact));
            }
            if rows.is_empty() {
                rows.push(Item::action(t, 25, "·", Empty(g)));
            }
            return rows;
        }
        Folder(g) => {
            if book
                .walk(Some(g))
                .iter()
                .any(|e| matches!(e, crate::ui::channel_tabs::Entry::Bookmark(_)))
            {
                rows.push(lib(17, "↗", Library::OpenAll(g)));
            }
            if !p.private {
                rows.push(Item::action(t, 47, "✎", Editor(g)));
            }
            let add = insertions(frame, g);
            if !add.is_empty() {
                rows.push(Item::action(t, 82, "＋", Choices(add)));
            }
        }
        OpenFavorite(i) => {
            let mut item = lib(23, "↗", Library::OpenBackground(i));
            item.note = Some(t[99].clone());
            rows.push(item);
        }
        Divider(_) => {}
        _ => {}
    }
    if context && let Some(entry) = book.entry(control) {
        let parent = book.parent(entry);
        let mut choices = vec![];
        let transfer = |to| match control {
            OpenFavorite(i) => Library::Assign(i, to),
            _ => Library::Put(control, to, u8::MAX),
        };
        if parent.is_some() {
            choices.push(lib(16, "★", transfer(None)));
        }
        for (j, title) in destinations(frame) {
            if parent == Some(j) || matches!(control,Folder(i) if book.contains_group(i,j)) {
                continue;
            }
            choices.push(Item::new(
                &title,
                "▸",
                Send(Input::Library(transfer(Some(j)))),
            ));
        }
        if !choices.is_empty() {
            rows.push(Item::action(t, 15, "→", Choices(choices)).split());
        }
        if let OpenFavorite(i) = control
            && book.favorites.len() < crate::ui::channel_tabs::BOOKMARKS
        {
            let r = book.favorites[i as usize];
            let mut copies = vec![];
            if book.saved_at(r, None).is_none() {
                copies.push(lib(16, "★", Library::CopyTo(i, None)));
            }
            for (j, name) in destinations(frame) {
                if book.saved_at(r, Some(j)).is_none() {
                    copies.push(Item::new(
                        &name,
                        "▸",
                        Send(Input::Library(Library::CopyTo(i, Some(j)))),
                    ));
                }
            }
            if !copies.is_empty() {
                rows.push(Item::action(t, 61, "⧉", Choices(copies)));
            }
        }
        let mut shift_rows = vec![];
        if let Some(at) = book.boundary(control) {
            let shift = |pos| {
                if parent.is_none() {
                    Library::Place(control, pos)
                } else {
                    Library::Put(control, parent, pos)
                }
            };
            if at > 0 {
                shift_rows.push(if parent.is_some() {
                    lib(55, "↑", shift(at - 1))
                } else {
                    lib(18, "←", shift(at - 1))
                });
            }
            if at + 1 < book.list(parent).len() as u8 {
                shift_rows.push(if parent.is_some() {
                    lib(56, "↓", shift(at + 1))
                } else {
                    lib(19, "→", shift(at + 1))
                });
            }
            if book.next_divider().is_some() {
                rows.push(lib(
                    32,
                    if parent.is_some() { "─" } else { "│" },
                    Library::Insert(parent, at + 1),
                ));
            }
        }
        if !shift_rows.is_empty() {
            rows.push(Item::action(t, 81, "↔", Choices(shift_rows)));
        }

        match control {
            Folder(i) => {
                let mut keep = lib(57, "↗", Library::RemoveGroup(i));
                keep.note = Some(t[181].clone());
                rows.push(keep);
                rows.push(actions::removal(
                    frame,
                    179,
                    vec![crate::ui::channel_tabs::Entry::Group(i)],
                ));
            }
            Divider(i) => rows.push(lib(33, "×", Library::DeleteDivider(i)).danger()),
            OpenFavorite(i) => rows.push(lib(14, "×", Library::RemoveFavorite(i)).danger()),
            _ => {}
        }
    } else if context && matches!(control, More | CycleFavorites) && book.next_divider().is_some() {
        rows.push(lib(32, "│", Library::Divider(u8::MAX)));
    }
    if let Divider(id) = control
        && book.rail(control).is_some()
    {
        rows.push(Item::action(
            t,
            16,
            "★",
            Send(Input::Batch(super::drag::Batch::Shelf(
                vec![crate::ui::channel_tabs::Entry::Divider(id)],
                None,
                u8::MAX,
            ))),
        ));
        rows.push(lib(33, "×", Library::DeleteDivider(id)).danger());
    }
    let can_rail =
        book.rails.len() < crate::ui::channel_tabs::RAIL_LIMIT && book.next_divider().is_some();
    if let Edit(Action::Select(i) | Action::Close(i) | Action::Unpin(i)) = control
        && can_rail
        && let Some(at) = book.tabs.iter().position(|t| t.slot == i)
    {
        rows.push(lib(80, "│", Library::Rail(at as u8 + 1)));
    }
    if matches!(
        control,
        More | CycleFavorites
            | Edit(Action::Duplicate)
            | Back
            | Forward
            | Previous
            | Next
            | CloseCurrent
    ) {
        rows.push(create());
        if can_rail {
            rows.push(lib(80, "│", Library::Rail(book.tabs.len() as u8)));
        }
        if !matches!(control, More | CycleFavorites) && book.next_divider().is_some() {
            rows.push(lib(32, "│", Library::Divider(u8::MAX)));
        }
    }
    rows.retain(|r| match r.command {
        Name(None) => !p.private && book.groups.len() < crate::ui::channel_tabs::LIMIT as usize,
        Name(Some(_)) => !p.private,
        _ => true,
    });
    rows
}

pub(super) mod preview;
#[derive(Clone)]
struct List {
    owner: Option<u64>,
    pad: f32,
    gap: f32,
    width: f32,
    x: f32,
    y: f32,
    rows: Vec<Item>,
    editing: Option<u8>,
    hover: Option<usize>,
}
impl List {
    fn new(x: f32, y: f32, mut rows: Vec<Item>, w: f32, h: f32) -> Self {
        // Keep long folders and move destinations reachable at high DPI.
        // A horizontal rule uses less than half the space of a command.
        // Reserve one overflow row only when the full list cannot fit.
        let mut used = 2. * PAD;
        let mut count = 0;
        for (i, row) in rows.iter().enumerate() {
            let cost = row.height + if row.line { SEP } else { 0. } + 3.;
            let reserve = if i + 1 == rows.len() { 0. } else { ROW + 3. };
            if used + cost + reserve > h {
                break;
            }
            used += cost;
            count += 1;
        }
        if count.max(1) < rows.len() {
            let more = rows.split_off(count.max(1));
            rows.push(Item::new("…", "›", Command::Choices(more)));
        }
        let members = rows.iter().any(|r| r.control().is_some());
        let min = if members { 92. } else { WIDTH };
        let width = rows
            .iter()
            .map(|r| r.label.chars().map(|c| advance(c, 13.)).sum::<f32>() + 58.)
            .chain(
                rows.iter()
                    .filter_map(|r| r.note.as_ref())
                    .map(|v| v.chars().map(|c| advance(c, 11.)).sum::<f32>() + 58.),
            )
            .fold(min, f32::max)
            .ceil()
            .min(if members { 232. } else { 316. })
            .min(w);
        let mut list = Self {
            owner: None,
            pad: if members { 4. } else { PAD },
            gap: if members { 3. } else { 0. },
            width,
            x: x.clamp(0., (w - width).max(0.)),
            y,
            rows,
            editing: None,
            hover: None,
        };
        list.y = y.clamp(0., (h - list.height()).max(0.));
        list
    }
    fn child(&self, rows: Vec<Item>, top: f32, w: f32, h: f32) -> Self {
        let mut child = Self::new(0., top, rows, w, h);
        child.y = (top - child.pad).clamp(0., (h - child.height()).max(0.));
        let right = self.x + self.width - 2.;
        let left = self.x - child.width + 2.;
        child.x = if right + child.width <= w || w - right >= self.x {
            right
        } else {
            left
        }
        .clamp(0., (w - child.width).max(0.));
        child
    }
    fn height(&self) -> f32 {
        2. * self.pad
            + self.gap * self.rows.len().saturating_sub(1) as f32
            + self
                .rows
                .iter()
                .map(|r| r.height + if r.line { SEP } else { 0. })
                .sum::<f32>()
    }
    fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.x + self.width && y >= self.y && y < self.y + self.height()
    }
    fn hit(&self, x: f32, y: f32) -> Option<(usize, f32)> {
        if !self.contains(x, y) {
            return None;
        }
        if x < self.x + self.pad || x >= self.x + self.width - self.pad {
            return None;
        }
        let mut top = self.y + self.pad;
        for (i, r) in self.rows.iter().enumerate() {
            if r.line {
                top += SEP;
            }
            if y >= top && y < top + r.height {
                return Some((i, top));
            }
            top += r.height + self.gap;
        }
        None
    }
}

struct Menu {
    account: u64,
    channel: u64,
    folder: Option<Control>,
    painted: bool,
    private: bool,
    rev: u64,
    width: f32,
    height: f32,
    lists: Vec<List>,
    pressed: Option<(usize, usize, bool)>,
}
// A folder list survives edits. Command lists, hover and pressed indices
// belong to exactly one snapshot. Rebuild from UIDs, never replay an input.
fn anchor(frame: &Snapshot, control: Control) -> Option<(f32, f32)> {
    let p = &frame.panel;
    let mut bottom = if p.compact { 22. } else { 32. };
    for start in p.favorite_rows() {
        bottom += if p.compact { 26. } else { 32. };
        let mut x = 3.;
        for (b, w) in p.cells(start) {
            if b.control == control {
                return Some((x, bottom + 3.));
            }
            x += w;
        }
    }
    None
}
impl Menu {
    fn retain_folders(&mut self) {
        self.pressed = None;
        self.lists
            .truncate(self.lists.iter().take_while(|v| v.owner.is_some()).count());
        if let Some(last) = self.lists.last_mut() {
            last.hover = None;
        }
    }
    fn rebuild(&mut self, frame: &Snapshot) -> bool {
        use crate::ui::channel_tabs::Entry;
        if self.account != frame.account
            || self.channel != frame.channel
            || self.private != frame.panel.private
        {
            return false;
        }
        let book = &frame.book;
        let Some(mut g) = self
            .lists
            .iter()
            .rev()
            .filter_map(|l| l.owner)
            .find_map(|uid| {
                book.groups
                    .iter()
                    .position(|v| v.uid == uid)
                    .map(|i| i as u8)
            })
        else {
            return false;
        };
        let mut path = vec![g];
        while let Some(parent) = book.parent(Entry::Group(g)) {
            path.push(parent);
            g = parent;
        }
        let root = Control::Folder(g);
        let Some((x, y)) = anchor(frame, root) else {
            return false;
        };
        self.folder = Some(root);
        self.width = frame.panel.viewport as f32;
        self.rev = frame.revision;
        self.pressed = None;
        let mut list = List::new(x, y, items(frame, root, false), self.width, self.height);
        list.owner = Some(book.groups[g as usize].uid);
        self.lists.clear();
        for i in path.into_iter().rev().skip(1) {
            // Follow overflow links when the branch moved beyond the first page.
            loop {
                let mut top = list.y + list.pad;
                let mut found = None;
                for (j, row) in list.rows.iter().enumerate() {
                    if row.line {
                        top += SEP
                    }
                    match &row.command {
                        Command::Branch(k) if *k == i => {
                            found = Some((j, items(frame, Control::Folder(i), false), false));
                            break;
                        }
                        Command::Choices(more) => {
                            found = Some((j, more.clone(), true));
                            break;
                        }
                        _ => {}
                    }
                    top += row.height + list.gap;
                }
                let Some((j, rows, more)) = found else {
                    return false;
                };
                list.hover = Some(j);
                let mut child = list.child(rows, top, self.width, self.height);
                child.owner = if more {
                    list.owner
                } else {
                    Some(book.groups[i as usize].uid)
                };
                self.lists.push(list);
                list = child;
                if !more {
                    break;
                }
            }
        }
        self.lists.push(list);
        true
    }
}
pub(super) fn finish_edit(bridge: &Bridge) {
    MENU.with_borrow_mut(|state| {
        if let Some(menu) = state {
            menu.retain_folders();
            if menu.lists.is_empty() {
                *state = None;
            }
            bridge.dirty.store(true, Ordering::Release);
        }
    });
}

thread_local! {static MENU:RefCell<Option<Menu>>=const{RefCell::new(None)};}

#[cfg(windows)]
pub(super) fn is_open() -> bool {
    MENU.with(|m| m.borrow().is_some())
}

#[cfg(test)]
pub(super) fn member_at(x: f32, y: f32) -> Option<(Control, bool)> {
    drop_at(x, y).map(|(c, a, _)| (c, a))
}
#[cfg(windows)]
pub(super) fn contains_point(x: f32, y: f32) -> bool {
    MENU.with_borrow(|m| {
        m.as_ref()
            .is_some_and(|m| m.lists.iter().any(|l| l.contains(x, y)))
    })
}
pub(super) fn drop_at(x: f32, y: f32) -> Option<(Control, bool, bool)> {
    MENU.with(|cell| {
        let state = cell.borrow();
        let menu = state.as_ref()?;
        let list = menu.lists.iter().rev().find(|l| l.contains(x, y))?;
        let (index, top) = list.hit(x, y)?;
        let row = &list.rows[index];
        let ratio = (y - top) / row.height;
        Some((
            row.control()?,
            ratio >= 0.5,
            matches!(row.command, Command::Empty(_)) || (0.25..0.75).contains(&ratio),
        ))
    })
}

#[cfg(windows)]
pub(super) fn cancel_press() {
    MENU.with(|m| {
        if let Some(menu) = m.borrow_mut().as_mut() {
            menu.pressed = None;
        }
    });
}

pub(super) fn expanded(control: Control) -> bool {
    MENU.with(|cell| cell.borrow().as_ref().and_then(|m| m.folder) == Some(control))
}

pub(super) fn escape(bridge: &Bridge) -> bool {
    MENU.with(|cell| {
        let mut state = cell.borrow_mut();
        let Some(menu) = state.as_mut() else {
            return false;
        };
        menu.pressed = None;
        menu.lists.pop();
        if let Some(parent) = menu.lists.last_mut() {
            parent.hover = None;
        } else {
            *state = None;
        }
        bridge.dirty.store(true, Ordering::Release);
        true
    })
}

pub(super) fn dismiss(bridge: &Bridge) -> bool {
    let open = MENU.with(|cell| cell.take().is_some());
    if open {
        bridge.dirty.store(true, Ordering::Release);
    }
    open
}

pub(super) fn open(
    bridge: &Bridge,
    frame: &Snapshot,
    control: Control,
    context: bool,
    point: (f32, f32),
    height: f32,
) {
    #[cfg(windows)]
    if context && !frame.panel.private && super::designer_pending() {
        super::DESIGN_REQUEST
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        dismiss(bridge);
        super::editor::design(bridge, frame);
        return;
    }
    let folder = (!context && matches!(control, Control::Folder(_))).then_some(control);
    let point = folder.and_then(|c| anchor(frame, c)).unwrap_or(point);
    let rows = items(frame, control, context);
    show(bridge, frame, folder, point, height, rows);
}

pub(super) fn native(
    bridge: &Bridge,
    frame: &Snapshot,
    target: super::Target,
    point: (f32, f32),
    height: f32,
) {
    let rows = native_rows(frame, target);
    bridge.trace("channel tabs: native menu opened");
    show(bridge, frame, None, point, height, rows);
}

fn native_rows(frame: &Snapshot, target: super::Target) -> Vec<Item> {
    use super::Native::*;
    let t = &frame.panel.menu;
    let op = |label: &str, icon, action| {
        Item::new(label, icon, Command::Send(Input::Native(target, action)))
    };
    let mut rows = vec![
        op(&t[98], "＋", Foreground),
        op(&t[23], "↗", Background),
        op(&t[1], "★", Favorite).split(),
    ];
    let mut groups: Vec<_> = destinations(frame)
        .into_iter()
        .map(|(i, title)| op(&title, "▸", Group(i)))
        .collect();
    if !frame.panel.private && frame.book.groups.len() < crate::ui::channel_tabs::LIMIT as usize {
        groups.push(Item::action(t, 12, "＋", Command::Create(target)));
    }
    if !groups.is_empty() {
        rows.push(Item::action(t, 28, "›", Command::Choices(groups)));
    }
    rows[1].note = Some(t[99].clone());
    rows[1].height = 46.;
    if !frame.panel.private
        && let Some(chord) = frame.panel.base.menu_click.chord()
    {
        rows[0].note = Some(format!("{chord}{}", t[270]));
        rows[0].height = 46.;
    }
    rows
}

fn show(
    bridge: &Bridge,
    frame: &Snapshot,
    folder: Option<Control>,
    point: (f32, f32),
    height: f32,
    rows: Vec<Item>,
) {
    let width = frame.panel.viewport as f32;
    if rows.is_empty() {
        return;
    }
    MENU.with(|cell| {
        let mut list = List::new(point.0, point.1, rows, width, height);
        if let Some(Control::Folder(i)) = folder {
            list.owner = Some(frame.book.groups[i as usize].uid);
        }
        cell.replace(Some(Menu {
            account: frame.account,
            channel: frame.channel,
            folder,
            painted: false,
            private: frame.panel.private,
            rev: frame.revision,
            width,
            height,
            lists: vec![list],
            pressed: None,
        }))
    });
    bridge.trace("channel tabs: menu opened");
    bridge.dirty.store(true, Ordering::Release);
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Mouse {
    Move,
    Middle,
    Down,
    Up,
    Right,
}
pub(super) fn event(bridge: &Bridge, frame: &Snapshot, x: f32, y: f32, mouse: Mouse) -> bool {
    let mut command = None;
    let taken = MENU.with(|cell| {
        let mut state = cell.borrow_mut();
        let Some(menu) = state.as_mut() else {
            return false;
        };
        if menu.rev != frame.revision
            || menu.private != frame.panel.private
            || menu.width != frame.panel.viewport as f32
        {
            *state = None;
            return false;
        }
        let level = menu.lists.iter().rposition(|l| l.contains(x, y));
        let hit = level.and_then(|i| menu.lists[i].hit(x, y));
        if hit.is_none() {
            if mouse == Mouse::Up {
                menu.pressed = None;
            }
            // Keep the parent highlighted across the small padding between
            // panels. Clear the leaf when crossing a divider or leaving.
            if mouse == Mouse::Move
                && let Some(leaf) = menu.lists.last_mut()
                && leaf.hover.take().is_some()
            {
                bridge.dirty.store(true, Ordering::Release);
            }
        }
        let Some(level) = level else {
            if matches!(mouse, Mouse::Down | Mouse::Right | Mouse::Middle) {
                *state = None;
                bridge.dirty.store(true, Ordering::Release);
                return mouse != Mouse::Right;
            }
            return true;
        };
        let Some((index, top)) = hit else {
            if mouse == Mouse::Right
                && let Some(row) = menu.lists[level].rows.first()
            {
                let parent = match row.command {
                    Command::Empty(i) => Some(i),
                    _ => row
                        .control()
                        .and_then(|c| frame.book.entry(c))
                        .and_then(|e| frame.book.parent(e)),
                };
                if let Some(g) = parent {
                    let entries = insertions(frame, g);
                    if !entries.is_empty() {
                        menu.lists.truncate(level + 1);
                        menu.pressed = None;
                        let child = menu.lists[level].child(entries, y, menu.width, menu.height);
                        menu.lists.push(child);
                        bridge.dirty.store(true, Ordering::Release);
                    }
                }
            }
            return true;
        };
        if mouse == Mouse::Right {
            if let Some(control) = menu.lists[level].rows[index].control() {
                let rows = items(frame, control, true);
                menu.lists.truncate(level + 1);
                menu.lists[level].hover = Some(index);
                menu.pressed = None;
                let child = menu.lists[level].child(rows, top, menu.width, menu.height);
                menu.lists.push(child);
                bridge.dirty.store(true, Ordering::Release);
            }
            return true;
        }
        if menu.lists[level].hover != Some(index) {
            menu.pressed = None;
            menu.lists.truncate(level + 1);
            let list = &mut menu.lists[level];
            list.hover = Some(index);
            let children = match &list.rows[index].command {
                Command::Choices(v) => Some(v.clone()),
                Command::Branch(i) => Some(items(frame, Control::Folder(*i), false)),
                _ => None,
            };
            if let Some(children) = children {
                let mut sub = list.child(children, top, menu.width, menu.height);
                sub.owner = match list.rows[index].command {
                    Command::Branch(i) => Some(frame.book.groups[i as usize].uid),
                    _ => list.owner,
                };
                menu.lists.push(sub);
            }
            bridge.dirty.store(true, Ordering::Release);
        }
        if matches!(mouse, Mouse::Down | Mouse::Middle) {
            menu.pressed = Some((level, index, mouse == Mouse::Middle));
        }
        if mouse == Mouse::Up
            && let Some((l, i, middle)) = menu.pressed.take()
            && (l, i) == (level, index)
        {
            let action = &menu.lists[level].rows[index].command;
            if middle {
                if let Command::Branch(i) = action {
                    command = Some(Command::Send(Input::Library(Library::OpenAll(*i))));
                    *state = None;
                } else if let Command::Send(Input::OpenMember(i)) = action {
                    command = Some(Command::Send(Input::Library(Library::OpenBackground(*i))));
                    *state = None;
                }
                return true;
            }
            if matches!(
                action,
                Command::Hub
                    | Command::Where(_)
                    | Command::Personal(_)
                    | Command::Customize
                    | Command::Design
                    | Command::Sub(_)
                    | Command::Editor(_)
                    | Command::Name(_)
                    | Command::Create(_)
                    | Command::SaveNew(_)
                    | Command::Send(_)
            ) {
                let preserve = matches!(
                    action,
                    Command::Sub(_)
                        | Command::Editor(_)
                        | Command::Name(_)
                        | Command::Send(Input::Batch(_))
                        | Command::Send(Input::Library(_))
                ) && !matches!(
                    action,
                    Command::Send(Input::Library(
                        Library::OpenBackground(_) | Library::OpenAll(_)
                    ))
                );
                command = Some(action.clone());
                if preserve && menu.folder.is_some() {
                    menu.retain_folders();
                } else {
                    *state = None;
                }
            }
        }
        true
    });
    if let Some(action) = command {
        bridge.dirty.store(true, Ordering::Release);
        bridge.trace("channel tabs: menu action");
        super::drag::reset();
        match action {
            Command::Where(r) => super::hub::locations(bridge, frame, r),
            Command::Hub => super::hub::open(bridge, frame, 0),
            Command::Personal(r) => super::editor::personal(bridge, frame, r),
            Command::Customize => super::editor::customize(bridge, frame),
            Command::Design => super::editor::design(bridge, frame),
            Command::Editor(i) => super::editor::open(bridge, frame, i),
            Command::Send(input) => {
                let _ = bridge.tx.try_send(Message::Action(frame.revision, input));
            }
            Command::Sub(_) | Command::Name(_) | Command::Create(_) | Command::SaveNew(_) => {
                let (kind, index, rename) = match action {
                    Command::Create(target) => {
                        *super::CREATE.lock().unwrap_or_else(|e| e.into_inner()) =
                            Some((frame.revision, target));
                        ("native", 0, false)
                    }
                    Command::Sub(i) => ("sub", i, false),
                    Command::SaveNew(slot) => ("savegroup", slot, false),
                    Command::Name(i) => ("folder", i.unwrap_or(u8::MAX), i.is_some()),
                    _ => unreachable!(),
                };
                use phoecord_core::{Modal, ModalButton};
                use phoecord_transport::modal::ModalSink;
                let t = &frame.panel.menu;
                let modal = Modal::new(
                    format!("{kind}_{}_{index}", frame.revision),
                    t[if rename { 13 } else { 26 }].clone(),
                )
                .field("name", t[20].clone())
                .button(ModalButton::new("save", t[21].clone()))
                .button(ModalButton::new("cancel", t[22].clone()));
                if crate::ui::modal::SharedSink
                    .open("channel_tabs", modal)
                    .is_err()
                {
                    bridge.trace("channel tabs: name form unavailable");
                } else {
                    // The window adapter consumes clicks before GPUI's normal
                    // modal poller. Request a layer redraw on the next frame.
                    bridge.form_pending.store(true, Ordering::Release);
                }
            }
            _ => {}
        }
    }
    taken
}

// SAFETY: called only in the validated app render with the current frame's
// builders. Each child is consumed by one row and each row by one overlay.
unsafe fn layer(builders: &Builders, list: &List, panel: &Panel) -> Option<Child> {
    let mut children = Vec::new();
    for (i, item) in list.rows.iter().enumerate() {
        let selected = list.hover == Some(i) && !matches!(item.command, Command::Disabled);
        if item.line {
            let line = Block {
                style: Style {
                    height: Some(Length::Px(1.)),
                    width: Some(Length::Fraction(1.)),
                    background: Some(Hsla::rgb(0x414248, 1.)),
                    ..Style::default()
                },
                ..Block::default()
            };
            // SAFETY: each separator belongs to this render.
            let child = unsafe { draw::make(builders, line) }?;
            let space = Block {
                style: Style {
                    height: Some(Length::Px(SEP)),
                    padding: Some(Edges::xy(4., 4.)),
                    ..Style::default()
                },
                children: &[child],
                ..Block::default()
            };
            // SAFETY: consume the separator once.
            children.push(unsafe { draw::make(builders, space) }?);
        }
        let fg = if selected {
            0xffffff
        } else if item.danger {
            0xff656b
        } else {
            item.tint
                .checked_sub(1)
                .and_then(|i| crate::ui::channel_tabs::COLORS.get(i as usize))
                .copied()
                .unwrap_or(0xdbdee1)
        };
        if let Some(control) = item.control()
            && !matches!(item.command, Command::Empty(_))
        {
            use crate::ui::channel_tabs::bar::Button;
            let divider = Button::new(control, "");
            let b = match control {
                Control::OpenFavorite(i) => panel.all_favs.get(i as usize)?,
                Control::Folder(i) => panel.folders.get(i as usize)?,
                _ => &divider,
            };
            let font = panel.fav_font(b);
            let fg = panel.decoration(control).0.unwrap_or(fg);
            // SAFETY: create distinct children from the same validated snapshot as the strip.
            let mut content = if matches!(control, Control::Divider(_)) {
                let style = Style {
                    width: Some(Length::Fraction(1.)),
                    height: Some(Length::Px(1.)),
                    background: Some(Hsla::rgb(0x80848e, 0.85)),
                    ..Style::default()
                };
                // SAFETY: fresh horizontal rule owned by this row.
                vec![unsafe {
                    draw::make(
                        builders,
                        Block {
                            style,
                            ..Block::default()
                        },
                    )
                }?]
            } else {
                // SAFETY: fresh children with the current frame's builders.
                unsafe {
                    draw::content(
                        builders,
                        panel,
                        b,
                        list.width
                            - 2. * list.pad
                            - if matches!(control, Control::Folder(_)) {
                                16.
                            } else {
                                0.
                            },
                        font,
                        true,
                        false,
                    )
                }?
            };
            if matches!(control, Control::Folder(_)) {
                content.push(Child::Text("›"));
            }
            let mut style = Style {
                flex: Some(Direction::Row),
                align: Some(Align::Center),
                width: Some(Length::Fraction(1.)),
                height: Some(Length::Px(item.height)),
                padding: Some(Edges::xy(6., 0.)),
                gap: Some(6.),
                clip: true,
                radius: Some(4.),
                pointer: true,
                text_size: Some(font),
                text_color: Some(Hsla::rgb(fg, 1.)),
                background: selected.then_some(Hsla::rgb(0x393c41, 1.)),
                ..Style::default()
            };
            // SAFETY: the dropdown owns the row and its preview.
            unsafe { draw::feedback(builders, b.control, true, &mut content, &mut style) };
            let row = Block {
                style,
                children: &content,
                ..Block::default()
            };
            // SAFETY: each image and label is consumed once.
            children.push(unsafe { draw::make(builders, row) }?);
            continue;
        }
        // Below normal menu width, spend less of the child on empty gutters.
        let (inset, gap) = if list.width < 180. {
            (4., 4.)
        } else {
            (9., 8.)
        };
        let room = list.width
            - 2. * (list.pad + inset)
            - 18.
            - gap
            - 2.
            - if item.workspace.is_some() {
                20. + gap
            } else {
                0.
            };
        let label = draw::clipped(&item.label, room, 13.);
        let icon = if matches!(item.command, Command::Choices(_)) {
            "›"
        } else {
            item.icon
        };
        // Reuse only bundled paths used elsewhere in PhoeCord. Preserve the
        // original glyph when this build lacks the optional SVG constructors.
        let mut custom = None;
        let mut tint = fg;
        let mut fallback = icon;
        let path = match &item.command {
            Command::Send(Input::Library(
                Library::Assign(_, Some(g))
                | Library::CopyTo(_, Some(g))
                | Library::Put(_, Some(g), _)
                | Library::SaveTab(_, g),
            ))
            | Command::Send(Input::Native(_, super::Native::Group(g)))
            | Command::Send(Input::Batch(
                super::drag::Batch::Shelf(_, Some(g), _) | super::drag::Batch::Save(_, Some(g), _),
            )) if icon == "▸" => {
                // SAFETY: same frame as the folder rows, no retained child.
                custom =
                    unsafe { draw::Face::control(panel, Control::Folder(*g)).render(builders, fg) };
                let (color, icon) = panel.decoration(Control::Folder(*g));
                tint = color.unwrap_or(fg);
                let (path, symbol) = icon.unwrap_or(("icons/Folder.svg", "▸"));
                fallback = symbol;
                Some(path)
            }
            _ => match icon {
                "★" => Some("icons/Star.svg"),
                "⧉" => Some("icons/Copy.svg"),
                "◇" => Some("icons/PinUprightSlash.svg"),
                "◆" => Some("icons/Pin.svg"),
                "↗" => Some("icons/WindowLaunch.svg"),
                "↔" => Some("icons/ArrowsLeftRight.svg"),
                "▸" => Some("icons/Folder.svg"),
                "×" if matches!(
                    item.command,
                    Command::Send(Input::Library(
                        Library::RemoveGroup(_) | Library::RemoveFavorite(_)
                    ))
                ) =>
                {
                    Some("icons/Trash.svg")
                }
                _ => None,
            },
        };
        // SAFETY: located builders from this client and constant bundled paths only.
        let fallback = match fallback {
            "" => " ",
            "↗" => "→",
            other => other,
        };
        // SAFETY: static bundled paths and active frame builders.
        let glyph = if let Some((path, fallback)) = item
            .symbol
            .checked_sub(1)
            .and_then(|i| crate::ui::channel_tabs::SYMBOLS.get(i as usize))
            .copied()
            && !matches!(item.command, Command::Choices(_))
        {
            // SAFETY: static bundled path and fresh frame builders.
            unsafe { builders.icon(path, 16., tint) }.unwrap_or(Child::Text(fallback))
        } else {
            custom
                .or_else(|| path.and_then(|path| unsafe { builders.icon(path, 16., tint) }))
                .unwrap_or(Child::Text(fallback))
        };
        let slot = Block {
            style: Style {
                flex: Some(Direction::Row),
                align: Some(Align::Center),
                justify: Some(crate::hooks::style::Justify::Center),
                text_color: Some(Hsla::rgb(tint, 1.)),
                width: Some(Length::Px(18.)),
                shrink: Some(0.),
                ..Style::default()
            },
            children: &[glyph],
            ..Block::default()
        };
        // SAFETY: the slot consumes one new icon.
        let slot = unsafe { draw::make(builders, slot) }?;
        // Phoenix holds text pointers. Never intern every prefix while typing.
        let transient = panel.passive && (item.id.is_none() || item.id == list.editing);
        let glyphs = |s: &str| {
            s.chars()
                .map(|c| intern(&c.to_string()).map(Child::Text))
                .collect::<Option<Vec<_>>>()
        };
        let mut lines = if transient {
            let parts = glyphs(&label)?;
            // SAFETY: this row owns all its glyphs for this frame.
            vec![unsafe {
                draw::make(
                    builders,
                    Block {
                        style: Style {
                            flex: Some(Direction::Row),
                            ..Default::default()
                        },
                        children: &parts,
                        ..Default::default()
                    },
                )
            }?]
        } else {
            vec![Child::Text(intern(&label)?)]
        };
        if let Some(note) = &item.note {
            let text = draw::clipped(note, room, 11.);
            let parts = if transient {
                glyphs(&text)?
            } else {
                vec![Child::Text(intern(&text)?)]
            };
            let style = Style {
                flex: Some(Direction::Row),
                text_size: Some(11.),
                text_color: Some(Hsla::rgb(if selected { 0xe5e8ff } else { 0xaeb2bc }, 1.)),
                ..Style::default()
            };
            // SAFETY: the secondary label belongs to the same pin hit region.
            lines.push(unsafe {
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
        let text = Block {
            style: Style {
                flex: Some(Direction::Column),
                grow: Some(1.),
                min_width: Some(Length::Px(0.)),
                clip: true,
                ..Style::default()
            },
            children: &lines,
            ..Block::default()
        };
        // SAFETY: the label is an interned single-line string.
        let text = unsafe { draw::make(builders, text) }?;
        let mut cells = vec![];
        if let Some(g) = &item.workspace {
            let face = draw::Face::styled(g, Some(("icons/MagnifyingGlass.svg", "⌕")));
            // SAFETY: this menu owns the style and the new child.
            cells.push(unsafe { face.render(builders, fg) }?);
            tint = face.color.unwrap_or(fg);
        }
        cells.extend([text, slot]);
        let row = Block {
            style: Style {
                flex: Some(Direction::Row),
                align: Some(Align::Center),
                width: Some(Length::Fraction(1.)),
                height: Some(Length::Px(item.height)),
                padding: Some(Edges::xy(inset, 0.)),
                gap: Some(gap),
                radius: Some(4.),
                pointer: true,
                text_size: Some(13.),
                text_color: Some(Hsla::rgb(if selected { fg } else { tint }, 1.)),
                background: selected
                    .then_some(Hsla::rgb(if item.danger { 0xda373c } else { 0x4752c4 }, 1.))
                    .or_else(|| {
                        list.editing
                            .filter(|id| item.id == Some(*id))
                            .map(|_| Hsla::rgb(0x35395a, 1.))
                    }),
                ..Style::default()
            },
            children: &cells,
            ..Block::default()
        };
        // SAFETY: no child is shared with a sibling.
        children.push(unsafe { draw::make(builders, row) }?);
    }
    let block = Block {
        style: Style {
            flex: Some(Direction::Column),
            width: Some(Length::Px(list.width)),
            height: Some(Length::Px(list.height())),
            border: Some(crate::hooks::style::Border {
                width: 1.,
                color: Hsla::rgb(0x383a40, 1.),
            }),
            padding: Some(Edges::xy(list.pad - 1., list.pad - 1.)),
            gap: Some(list.gap),
            background: Some(Hsla::rgb(0x18191c, 1.)),
            radius: Some(if list.gap > 0. { 4. } else { 8. }),
            clip: true,
            blocks_hits: true,
            ..Style::default()
        },
        children: &children,
        ..Block::default()
    };
    // SAFETY: takes all rows once.
    unsafe { draw::make(builders, block) }
}

pub(super) unsafe fn paint(
    bridge: &Bridge,
    builders: &Builders,
    memory: &dyn Memory,
    out: usize,
    frame: &Snapshot,
) -> bool {
    MENU.with(|cell| {
        let mut state = cell.borrow_mut();
        let Some(menu) = state.as_mut() else {
            return false;
        };
        if menu.rev != frame.revision
            || menu.width != frame.panel.viewport as f32
            || menu.private != frame.panel.private
        {
            if !menu.rebuild(frame) {
                *state = None;
                return false;
            }
            bridge.trace("channel tabs: folders restored");
        }
        if super::editor::active()
            || crate::ui::modal::shared()
                .try_lock()
                .is_ok_and(|m| m.is_open())
        {
            return false;
        }
        for list in &menu.lists {
            let at = Placement {
                top: list.y,
                right: list.x,
                from_bottom: false,
                from_left: true,
            };
            // SAFETY: wrap the just-drawn GPUI root in order, never reusing
            // a previous result or retaining its address past the render.
            let ok = unsafe {
                layer(builders, list, &frame.panel).is_some_and(|child| {
                    matches!(builders.overlay(memory, out, &[child], at), Ok(true))
                })
            };
            if !ok {
                bridge.trace("channel tabs: menu paint refused");
                *state = None;
                return false;
            }
        }
        if !menu.painted {
            bridge.trace("channel tabs: menu painted");
            menu.painted = true;
        }
        true
    })
}

#[cfg(test)]
pub(super) fn sample_native(f: &Snapshot, height: f32) {
    let rows = native_rows(f, super::Target::Channel(f.channel, None));
    let list = List::new(12., 72., rows, f.panel.viewport as f32, height);
    // SAFETY: synthetic data and stand-in builders only.
    let el = unsafe { layer(&crate::hooks::element::stand_in::BUILDERS, &list, &f.panel) }.unwrap();
    super::visual::place(el, list.x, list.y);
}

#[cfg(test)]
pub(super) fn sample(
    f: &Snapshot,
    c: Control,
    context: bool,
    x: f32,
    y: f32,
    height: f32,
    branch: Option<u8>,
) {
    let w = f.panel.viewport as f32;
    let mut list = List::new(x, y, items(f, c, context), w, height);
    let mut child = None;
    if let Some(id) = branch {
        let mut top = list.y + list.pad;
        for (i, r) in list.rows.iter().enumerate() {
            if r.line {
                top += SEP;
            }
            if r.id == Some(id)
                || (id == u8::MAX
                    && matches!(&r.command, Command::Choices(v) if v.first().is_some_and(|c| matches!(c.command, Command::Send(Input::MenuClick(_))))))
            {
                list.hover = Some(i);
                if let Command::Choices(rows) = &r.command {
                    child = Some(list.child(rows.clone(), top, w, height));
                }
                break;
            }
            top += r.height + list.gap;
        }
    }
    for l in [Some(list), child].into_iter().flatten() {
        // SAFETY: only synthetic data, no client pointers.
        let el =
            unsafe { layer(&crate::hooks::element::stand_in::BUILDERS, &l, &f.panel) }.unwrap();
        super::visual::place(el, l.x, l.y);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hooks::element::stand_in;
    use crate::ui::channel_tabs::{
        Route, Tabs,
        bar::{Bar, Labels, Options},
    };
    use std::sync::{Arc, mpsc};
    struct Words(usize);
    impl Memory for Words {
        fn read(&self, at: usize, buf: &mut [u8]) -> bool {
            let Some(i) = at.checked_sub(self.0) else {
                return false;
            };
            let Some(word) = [1u64, 2, 3, 0].get(i / 8) else {
                return false;
            };
            buf.copy_from_slice(&word.to_le_bytes());
            true
        }
    }

    #[test]
    fn cross_level_selection_uses_one_order_and_normalizes_descendants() {
        use super::super::drag::{self, Batch};
        use crate::ui::channel_tabs::Entry;
        use Control::*;
        let mut tabs = Tabs::default();
        let r = |i: u64| Route {
            channel: 1000000000000000001 + i,
            guild: None,
        };
        tabs.observe(r(0), true);
        tabs.book.name_group(None, "A");
        tabs.book.subgroup(0, "B");
        tabs.book.save_copies(&[r(1)], Some(0), 0);
        tabs.book.save_copies(&[r(2), r(1)], Some(1), 0);
        let panel = Bar::default().panel(
            &tabs,
            Options {
                viewport: 900,
                ..Default::default()
            },
            &Labels::new("ru".into()),
            &Default::default(),
            None,
        );
        let mut f = Snapshot {
            revision: 95,
            account: 1,
            channel: 2,
            book: tabs.book,
            panel,
            awaiting_mount: false,
        };
        drag::choose(&f, OpenFavorite(1), false, true);
        drag::choose(&f, OpenFavorite(0), false, true);
        let rows = items(&f, OpenFavorite(1), true);
        let Command::Send(Input::Batch(op)) = rows[0].command.clone() else {
            panic!()
        };
        let mut book = f.book.clone();
        op.apply(&mut book);
        assert_eq!(
            book.tabs.iter().map(|t| t.route).collect::<Vec<_>>(),
            [r(0), r(1), r(2)]
        );
        assert_eq!(book.selected, f.book.selected);
        let (_, Some(Input::Batch(drop))) = drag::preview(
            &f,
            OpenFavorite(1),
            Some((Edit(Action::Select(0)), false, false)),
            (0., 0., 400.),
        ) else {
            panic!()
        };
        drop.apply(&mut book);
        assert_eq!(
            book.tabs.iter().map(|t| t.route).collect::<Vec<_>>(),
            [r(1), r(2), r(0)]
        );
        assert_eq!(book.favorites.len(), 3);
        drag::choose(&f, Folder(0), false, true);
        let roots = drag::roots(&f.book, &drag::collection(OpenFavorite(1)));
        assert_eq!(roots, [Entry::Group(0)]);
        assert_eq!(drag::routes(&book, &roots), [r(1), r(2)]);
        assert!(
            drag::preview(
                &f,
                Folder(0),
                Some((Folder(1), false, true)),
                (0., 0., 400.)
            )
            .1
            .is_none()
        );
        Batch::Remove(roots).apply(&mut book);
        assert!(
            book.valid()
                && book.groups.is_empty()
                && book.favorites.is_empty()
                && book.tabs.len() == 3
        );
        drag::clear();
        drag::reset();
        let c = Edit(Action::Select(0));
        let mut prefs = actions::defaults(0);
        prefs.rows[0].hidden = true;
        prefs.rows[2].title = "Test".into();
        prefs.rows[2].plain = true;
        prefs.rows[2].note = Some("Note".into());
        prefs.rows.swap(1, 2);
        f.book.menus.push(prefs);
        let rows = items(&f, c, true);
        assert_eq!(rows[0].label, "Test");
        assert_eq!(rows[0].icon, "");
        assert_eq!(rows[0].note.as_deref(), Some("Note"));
        assert!(!rows.iter().any(|r| r.id == Some(0)));
        f.panel.private = true;
        assert!(!items(&f, c, true).iter().any(|r| r.label == "Test"));
        f.panel.private = false;
        assert!(!insertions(&f, 1).iter().any(|r| r.id == Some(59)));
        f.book.selected = Some(0);
        f.panel.quick_save = true;
        assert!(insertions(&f, 1).iter().any(|r| r.id == Some(59)));
    }
    #[test]
    fn submenu_aligns_to_parent_and_flips_at_right_edge() {
        let rows = vec![Item::new("Test", "", Command::Disabled); 3];
        let parent = List::new(790., 540., rows.clone(), 800., 600.);
        let child = parent.child(rows.clone(), parent.y + PAD, 800., 600.);
        assert!(child.x < parent.x && child.x >= 0.);
        assert_eq!(child.y, parent.y);
        assert!(child.y + child.height() <= 600.);
        assert!(child.hit(child.x + 1., child.y + PAD + 1.).is_none());
        let parent = List::new(0., 30., rows.clone(), 360., 250.);
        let child = parent.child(rows, 200., 360., 250.);
        assert!(child.x > parent.x && child.x + child.width <= 360.);
        assert!(child.y + child.height() <= 250.);
    }

    #[test]
    fn separator_context_stays_in_the_actual_subfolder() {
        let mut tabs = Tabs::default();
        tabs.book.name_group(None, "A");
        tabs.book.subgroup(0, "B");
        tabs.book.favorites.push(Route {
            channel: 1000000000000000001,
            guild: None,
        });
        tabs.library(Library::Assign(0, Some(1)));
        let panel = Bar::default().panel(
            &tabs,
            Options {
                viewport: 900,
                ..Default::default()
            },
            &Labels::new("en".into()),
            &Default::default(),
            None,
        );
        let frame = Snapshot {
            revision: 4,
            account: 1,
            channel: 2,
            book: tabs.book.clone(),
            panel,
            awaiting_mount: false,
        };
        assert_eq!(frame.panel.favorites.len(), 1);
        assert!(matches!(
            items(&frame, Control::Folder(0), false)[0].command,
            Command::Branch(1)
        ));
        let rows = items(&frame, Control::OpenFavorite(0), true);
        let op = rows
            .iter()
            .find_map(|r| match r.command {
                Command::Send(Input::Library(op @ Library::Insert(..))) => Some(op),
                _ => None,
            })
            .unwrap();
        tabs.library(op);
        assert_eq!(
            tabs.book.sequence(),
            [crate::ui::channel_tabs::Entry::Group(0)]
        );
        assert_eq!(tabs.book.boundary(Control::Divider(0)), Some(1));
        assert_eq!(
            tabs.book.parent(crate::ui::channel_tabs::Entry::Divider(0)),
            Some(1)
        );
    }
    #[test]
    fn path_survives_command_reorder_reparent_and_dissolution() {
        use crate::ui::channel_tabs::Entry;
        let (tx, _) = mpsc::sync_channel(5);
        let bridge = Bridge::new(tx, Arc::new(|_| {}));
        let mut tabs = Tabs::default();
        tabs.book.name_group(None, "A");
        tabs.book.subgroup(0, "B");
        tabs.book.name_group(None, "C");
        let snapshot = |tabs: &Tabs, revision| Snapshot {
            revision,
            account: 3,
            channel: 7,
            book: tabs.book.clone(),
            panel: Bar::default().panel(
                tabs,
                Options {
                    viewport: 1000,
                    ..Default::default()
                },
                &Labels::new("en".into()),
                &Default::default(),
                None,
            ),
            awaiting_mount: false,
        };
        let f = snapshot(&tabs, 1);
        open(&bridge, &f, Control::Folder(0), false, (10., 10.), 550.);
        assert!(event(&bridge, &f, 12., 85., Mouse::Move));
        finish_edit(&bridge);
        let mut menu = MENU.take().unwrap();
        assert_eq!(menu.lists.len(), 2);
        tabs.library(Library::Insert(Some(1), 0));
        assert!(menu.rebuild(&snapshot(&tabs, 2)));
        assert!(matches!(menu.lists[1].rows[0].command, Command::Rule(0)));
        tabs.book.relocate(&[Entry::Group(1)], Some(2), 0);
        assert!(menu.rebuild(&snapshot(&tabs, 3)));
        assert_eq!(menu.folder, Some(Control::Folder(2)));
        tabs.library(Library::RemoveGroup(1));
        assert!(menu.rebuild(&snapshot(&tabs, 4)));
        assert_eq!(menu.folder, Some(Control::Folder(1)));
        assert_eq!(menu.lists.len(), 1);
        let mut foreign = snapshot(&tabs, 5);
        foreign.account = 4;
        assert!(!menu.rebuild(&foreign));
        tabs.library(Library::RemoveGroup(1));
        assert!(!menu.rebuild(&snapshot(&tabs, 6)));
    }
    #[test]
    fn quick_open_choices_send_only_the_selected_setting_for_the_current_frame() {
        use crate::ui::channel_tabs::bar::MenuClick;
        let (tx, rx) = mpsc::sync_channel(10);
        let b = Bridge::new(tx, Arc::new(|_| {}));
        let f = super::super::visual::fixture(460, "ru");
        for (i, expected) in [MenuClick::Ctrl, MenuClick::CtrlShift, MenuClick::Off]
            .into_iter()
            .enumerate()
        {
            open(
                &b,
                &f,
                Control::Edit(Action::Duplicate),
                true,
                (310., 25.),
                480.,
            );
            let (x, y) = MENU.with_borrow(|m| {
                let list = &m.as_ref().unwrap().lists[0];
                assert_eq!(list.rows.last().unwrap().label, "Быстрое открытие");
                (list.x + 15., list.y + list.height() - 20.)
            });
            assert!(event(&b, &f, x, y, Mouse::Move));
            let (x, y) = MENU.with_borrow(|m| {
                let list = &m.as_ref().unwrap().lists[1];
                assert_eq!(list.rows.len(), 3);
                (list.x + 15., list.y + list.pad + ROW * (i as f32 + 0.5))
            });
            for mouse in [Mouse::Down, Mouse::Up] {
                assert!(event(&b, &f, x, y, mouse));
            }
            assert!(
                matches!(rx.try_recv(),Ok(Message::Action(revision, Input::MenuClick(value))) if revision==f.revision && value==expected)
            );
            assert!(MENU.with_borrow(Option::is_none));
        }
    }

    #[test]
    fn menu_owns_only_the_opening_revision_and_uses_gpui() {
        let (tx, rx) = mpsc::sync_channel(10);
        let bridge = Bridge::new(tx, Arc::new(|_| {}));
        let mut tabs = Tabs::default();
        tabs.observe(
            Route {
                channel: 1000000000000000001,
                guild: None,
            },
            true,
        );
        tabs.book.favorites.push(tabs.book.tabs[0].route);
        tabs.book.name_group(None, "Group");
        let panel = Bar::default().panel(
            &tabs,
            Options {
                viewport: 900,
                ..Options::default()
            },
            &Labels::new("en".into()),
            &Default::default(),
            None,
        );
        let mut frame = Snapshot {
            revision: 2,
            account: 1,
            channel: 2,
            book: tabs.book,
            panel,
            awaiting_mount: false,
        };
        native(
            &bridge,
            &frame,
            super::super::Target::User(1),
            (10., 10.),
            620.,
        );
        for mouse in [Mouse::Down, Mouse::Up] {
            assert!(event(&bridge, &frame, 22., 24., mouse));
        }
        assert!(matches!(
            rx.try_recv(),
            Ok(Message::Action(
                2,
                Input::Native(
                    super::super::Target::User(1),
                    super::super::Native::Foreground
                )
            ))
        ));
        let target = Control::Edit(Action::Select(0));
        open(&bridge, &frame, target, true, (10., 10.), 620.);
        let mut out = [1usize, 2, 3, 0];
        let at = (&raw mut out) as usize;
        stand_in::take();
        // SAFETY: the stand-in writes a four-word element into local storage.
        assert!(unsafe { paint(&bridge, &stand_in::BUILDERS, &Words(at), at, &frame) });
        assert_ne!(out, [1, 2, 3, 0]);
        assert!(!stand_in::take().is_empty());
        for mouse in [Mouse::Move, Mouse::Down, Mouse::Up] {
            assert!(event(&bridge, &frame, 22., 24., mouse));
        }
        assert!(matches!(
            rx.try_recv(),
            Ok(Message::Action(2, Input::Gesture(0, Gesture::Duplicate)))
        ));
        open(
            &bridge,
            &frame,
            Control::OpenFavorite(0),
            true,
            (10., 10.),
            620.,
        );
        assert!(event(&bridge, &frame, 22., 78., Mouse::Move));
        assert_eq!(MENU.with(|m| m.borrow().as_ref().unwrap().lists.len()), 2);
        let child = MENU.with(|m| {
            let menu = m.borrow();
            let list = &menu.as_ref().unwrap().lists[1];
            (list.x + 14., list.y + 15.)
        });
        for mouse in [Mouse::Down, Mouse::Up] {
            assert!(event(&bridge, &frame, child.0, child.1, mouse));
        }
        assert!(matches!(
            rx.try_recv(),
            Ok(Message::Action(
                2,
                Input::Library(Library::Assign(0, Some(0)))
            ))
        ));
        open(&bridge, &frame, target, true, (10., 10.), 620.);
        assert!(event(&bridge, &frame, 22., 83., Mouse::Move));
        let child_x = MENU.with(|m| m.borrow().as_ref().unwrap().lists[1].x + 10.);
        for mouse in [Mouse::Down, Mouse::Up] {
            assert!(event(&bridge, &frame, child_x, 84., mouse));
        }
        assert!(matches!(
            rx.try_recv(),
            Ok(Message::Action(2, Input::Library(Library::SaveTab(0, 0))))
        ));
        frame.book.groups[0]
            .members
            .push(crate::ui::channel_tabs::Entry::Bookmark(0));
        open(
            &bridge,
            &frame,
            Control::Folder(0),
            false,
            (400., 50.),
            620.,
        );
        assert!(expanded(Control::Folder(0)));
        assert_eq!(member_at(14., 80.), Some((Control::OpenFavorite(0), false)));
        assert!(event(&bridge, &frame, 14., 80., Mouse::Right));
        let depth = || MENU.with(|m| m.borrow().as_ref().unwrap().lists.len());
        assert_eq!(depth(), 2);
        let (x, y) = MENU.with(|m| {
            let m = m.borrow();
            let child = &m.as_ref().unwrap().lists[1];
            (
                child.x + 12.,
                child.y + child.pad + child.rows[0].height + SEP + 10.,
            )
        });
        assert!(event(&bridge, &frame, x, y, Mouse::Move));
        assert_eq!(depth(), 3);
        assert!(escape(&bridge));
        assert_eq!(depth(), 2);
        assert!(escape(&bridge));
        assert!(expanded(Control::Folder(0)));
        assert_eq!(depth(), 1);
        for mouse in [Mouse::Middle, Mouse::Up] {
            assert!(event(&bridge, &frame, 14., 80., mouse));
        }
        assert!(matches!(
            rx.try_recv(),
            Ok(Message::Action(
                2,
                Input::Library(Library::OpenBackground(0))
            ))
        ));
        assert!(!expanded(Control::Folder(0)));
        open(&bridge, &frame, Control::Folder(0), false, (14., 50.), 620.);
        assert!(event(&bridge, &frame, 14., 80., Mouse::Right));
        assert!(event(&bridge, &frame, 800., 590., Mouse::Down));
        assert!(!expanded(Control::Folder(0)));
        open(&bridge, &frame, Control::Folder(0), false, (14., 50.), 620.);
        assert!(event(&bridge, &frame, 14., 80., Mouse::Right));
        for mouse in [Mouse::Down, Mouse::Up] {
            assert!(event(&bridge, &frame, x, y - 38., mouse));
        }
        assert!(!expanded(Control::Folder(0)));
        assert!(matches!(
            rx.try_recv(),
            Ok(Message::Action(
                2,
                Input::Library(Library::OpenBackground(0))
            ))
        ));
        open(&bridge, &frame, Control::Folder(0), true, (10., 10.), 620.);
        dismiss(&bridge);
        use super::super::editor;
        editor::open(&bridge, &frame, 0);
        assert!(editor::active());
        editor::field(&bridge, frame.revision, 1, "#123456");
        // SAFETY: stand-in GPUI root with the same local memory as the menu.
        unsafe { editor::paint(&bridge, &stand_in::BUILDERS, &Words(at), at, &frame) };
        assert!(editor::active());
        let x = ((frame.panel.viewport as f32 - 398.) / 2.).max(0.).floor();
        let y = (super::super::editor::origin(&frame, super::super::editor::window_height())).1;
        for (dx, dy, mouse) in [
            (243., 195., Mouse::Down),
            (379., 195., Mouse::Move),
            (410., 400., Mouse::Up),
            (379., 195., Mouse::Right),
            (275., 195., Mouse::Move),
            (100., 100., Mouse::Up),
            (320., 200., Mouse::Move),
        ] {
            assert!(editor::event(&bridge, &frame, x + dx, y + dy, mouse));
        }
        editor::shortcut(&bridge, &frame, b'Z', 1);
        for (dx, dy) in [
            (300., 400.),
            (160., 355.),
            (300., 400.),
            (300., 355.),
            (300., 355.),
            (28., 210.),
            (85., 210.),
            (30., 398.),
        ] {
            for mouse in [Mouse::Down, Mouse::Up] {
                assert!(editor::event(&bridge, &frame, x + dx, y + dy, mouse));
            }
        }
        assert!(
            matches!(rx.try_recv(),Ok(Message::Action(2,Input::Style(0,g,pics))) if pics.len()==2 && pics[0][..10]==[0x123456ff;10] && pics[1]==g.pixels && g.rgb==Some(0x123456) && g.pixels[..2]==[0x123456ff;2] && g.pixels[2..].iter().all(|p|*p==0))
        );
        editor::open(&bridge, &frame, 0);
        editor::field(&bridge, frame.revision, 1, "#ffffff");
        editor::shortcut(&bridge, &frame, 27, 0);
        assert!(editor::active());
        editor::shortcut(&bridge, &frame, 27, 0);
        assert!(!editor::active());
        editor::design(&bridge, &frame);
        let [a, b, c, save] = editor::points(&frame);
        for ((px, py), m) in [
            (a, Mouse::Down),
            (b, Mouse::Move),
            (b, Mouse::Up),
            (c, Mouse::Down),
            (c, Mouse::Up),
        ] {
            assert!(editor::event(&bridge, &frame, px, py, m));
        }
        // SAFETY: same synthetic root as the personal artwork test.
        unsafe { editor::paint(&bridge, &stand_in::BUILDERS, &Words(at), at, &frame) };
        for mouse in [Mouse::Down, Mouse::Up] {
            assert!(editor::event(&bridge, &frame, save.0, save.1, mouse));
        }
        assert!(
            matches!(rx.try_recv(),Ok(Message::Action(2,Input::Menus(m))) if m[0].rows[1].id==0&&m[0].rows[1].hidden)
        );
        use super::super::drag;
        let src = Control::Folder(0);
        drag::choose(&frame, src, false, true);
        drag::choose(&frame, Control::OpenFavorite(0), false, true);
        drag::preview(&frame, src, None, (899., 538., 540.));
        for expanded in [false, true] {
            frame.panel.drag_list = expanded;
            // SAFETY: synthetic root with checked stand-in builders.
            assert!(unsafe { drag::ghost(&stand_in::BUILDERS, &Words(at), at, &frame) }.is_some());
        }
        drag::clear();
        drag::reset();
        open(&bridge, &frame, Control::Folder(0), true, (10., 10.), 620.);
        frame.revision += 1;
        assert!(!event(&bridge, &frame, 22., 24., Mouse::Down));
        assert!(!dismiss(&bridge));
        assert!(rx.try_recv().is_err());
    }
}
