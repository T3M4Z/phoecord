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
    Send(Input),
    Name(Option<u8>),
    SaveNew(u8),
    Create(super::Target),
    Editor(u8),
    Choices(Vec<Item>),
    Disabled,
}
#[derive(Clone)]
struct Item {
    label: String,
    icon: &'static str,
    command: Command,
    height: f32,
    danger: bool,
    line: bool,
}

impl Item {
    fn new(label: &str, icon: &'static str, command: Command) -> Self {
        Self {
            label: label.to_owned(),
            icon,
            command,
            height: ROW,
            danger: false,
            line: false,
        }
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

fn items(frame: &Snapshot, control: Control, context: bool) -> Vec<Item> {
    use Command::*;
    use Control::*;
    let book = &frame.book;
    let p = &frame.panel;
    let t = &p.menu;
    let lib = |i: usize, icon, op| Item::new(&t[i], icon, Send(Input::Library(op)));
    let mut rows = Vec::new();
    let create = || Item::new(&t[12], "＋", Name(None));
    match control {
        Edit(Action::Select(slot) | Action::Close(slot) | Action::Unpin(slot)) => {
            let Some(tab) = book.tab(slot) else {
                return rows;
            };
            let saved = book.favorites.contains(&tab.route);
            let act = |i: usize, icon, op| Item::new(&t[i], icon, Send(Input::Gesture(slot, op)));
            rows.push(act(0, "⧉", Gesture::Duplicate));
            let limit = crate::ui::channel_tabs::LIMIT as usize;
            if saved || book.favorites.len() < limit {
                rows.push(act(if saved { 2 } else { 1 }, "★", Gesture::Favorite));
                let mut groups = Vec::new();
                let current_group = book.group_of(tab.route.channel);
                for (j, g) in book.groups.iter().enumerate() {
                    let title = if p.private { "••••" } else { &g.name };
                    let current = current_group == Some(j as u8);
                    groups.push(Item::new(
                        title,
                        if current { "✓" } else { "▸" },
                        if current {
                            Disabled
                        } else {
                            Send(Input::Library(Library::SaveTab(slot, j as u8)))
                        },
                    ));
                }
                if !p.private && book.groups.len() < limit {
                    let new = Item::new(&t[12], "＋", SaveNew(slot));
                    groups.push(if groups.is_empty() { new } else { new.split() });
                }
                if !groups.is_empty() {
                    rows.push(Item::new(&t[28], "▸", Choices(groups)));
                }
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
            rows.push(Item::new(&t[46], "·", Disabled));
            rows.push(act(10, "↶", Gesture::Reopen).split());
            let mut close = vec![
                act(8, "↔", Gesture::Others),
                act(11, "←", Gesture::Left),
                act(9, "→", Gesture::Right),
            ];
            if !tab.pinned {
                close.insert(0, act(7, "×", Gesture::Close).danger());
            }
            rows.push(Item::new(&t[24], "×", Choices(close)).danger().split());
        }
        Folder(g) if !context => {
            for (i, r) in book.favorites.iter().enumerate() {
                if book.group_of(r.channel) == Some(g) {
                    rows.push(
                        Item::new(&p.all_favs[i].label, "★", Send(Input::OpenMember(i as u8)))
                            .member(p.compact),
                    );
                }
            }
            if rows.is_empty() {
                rows.push(Item::new(&t[25], "·", Disabled));
            }
        }
        Folder(g) => {
            rows.push(lib(17, "↗", Library::OpenAll(g)));
            if !p.private {
                rows.push(Item::new(&t[47], "✎", Editor(g)).split());
                let group = &book.groups[g as usize];
                for (title, first, selected, style) in [
                    (29, 34, group.color, Library::Color as fn(u8, u8) -> Library),
                    (30, 40, group.icon, Library::Icon),
                ] {
                    let mut choices = vec![];
                    for i in 0..=6 {
                        let label = if i == 0 { 31 } else { first + i as usize - 1 };
                        let mut item = lib(label, if i == 0 { "−" } else { "●" }, style(g, i));
                        if i == selected {
                            item.label.insert_str(0, "✓ ");
                        }
                        choices.push(item);
                    }
                    rows.push(Item::new(&t[title], "›", Choices(choices)));
                }
            }
            rows.push(Item::new(&t[13], "✎", Name(Some(g))).split());
            rows.push(create());
            rows.push(lib(14, "×", Library::RemoveGroup(g)).danger().split());
        }
        OpenFavorite(i) => {
            rows.push(lib(23, "↗", Library::OpenBackground(i)));
            let mut choices = vec![lib(16, "★", Library::Assign(i, None))];
            for (j, g) in book.groups.iter().enumerate() {
                let title = if p.private { "••••" } else { &g.name };
                choices.push(Item::new(
                    title,
                    "▸",
                    Send(Input::Library(Library::Assign(i, Some(j as u8)))),
                ));
            }
            rows.push(Item::new(&t[15], "→", Choices(choices)).split());
            rows.push(create());
            if let Some(group) = book.group_of(book.favorites[i as usize].channel) {
                let member =
                    |j: &u8| book.group_of(book.favorites[*j as usize].channel) == Some(group);
                if let Some(j) = (0..i).rev().find(member) {
                    rows.push(lib(18, "←", Library::MoveFavorite(i, j)).split());
                }
                if let Some(j) = (i + 1..book.favorites.len() as u8).find(member) {
                    rows.push(lib(19, "→", Library::MoveFavorite(i, j)));
                }
            }
            rows.push(lib(14, "×", Library::RemoveFavorite(i)).danger().split());
        }
        Divider(i) => rows.push(lib(33, "×", Library::DeleteDivider(i)).danger()),
        _ => rows.push(create()),
    }
    if context && let Some(at) = book.boundary(control) {
        if at > 0 {
            rows.push(lib(18, "←", Library::Place(control, at - 1)).split());
        }
        if at + 1 < book.sequence().len() as u8 {
            rows.push(lib(19, "→", Library::Place(control, at + 1)));
        }
    }
    if context
        && book.next_divider().is_some()
        && matches!(
            control,
            More | Folder(_) | OpenFavorite(_) | Divider(_) | CycleFavorites
        )
    {
        let at = book
            .boundary(control)
            .map_or_else(|| book.sequence().len() as u8, |i| i + 1);
        rows.push(lib(32, "│", Library::Divider(at)).split());
    }
    rows.retain(|r| match r.command {
        Name(None) => !p.private && book.groups.len() < crate::ui::channel_tabs::LIMIT as usize,
        Name(Some(_)) => !p.private,
        _ => true,
    });
    rows
}

struct List {
    pad: f32,
    gap: f32,
    width: f32,
    x: f32,
    y: f32,
    rows: Vec<Item>,
    hover: Option<usize>,
}
impl List {
    fn new(x: f32, y: f32, mut rows: Vec<Item>, w: f32, h: f32) -> Self {
        // Keep long folders and move destinations reachable at high DPI.
        let limit = ((h - 2. * PAD) / (ROW + SEP)).floor().max(2.) as usize;
        if rows.len() > limit {
            let more = rows.split_off(limit - 1);
            rows.push(Item::new("…", "›", Command::Choices(more)));
        }

        let members = rows
            .iter()
            .any(|r| matches!(r.command, Command::Send(Input::OpenMember(_))));
        let min = if members { 92. } else { WIDTH };
        let width = rows
            .iter()
            .map(|r| r.label.chars().map(|c| advance(c, 13.)).sum::<f32>() + 58.)
            .fold(min, f32::max)
            .ceil()
            .min(if members { 232. } else { 288. })
            .min(w);
        let mut list = Self {
            pad: if members { 4. } else { PAD },
            gap: if members { 3. } else { 0. },
            width,
            x: x.clamp(0., (w - width).max(0.)),
            y,
            rows,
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
    folder: Option<Control>,
    painted: bool,
    private: bool,
    rev: u64,
    width: f32,
    height: f32,
    lists: Vec<List>,
    pressed: Option<(usize, usize, bool)>,
}
thread_local! {static MENU:RefCell<Option<Menu>>=const{RefCell::new(None)};}

#[cfg(windows)]
pub(super) fn is_open() -> bool {
    MENU.with(|m| m.borrow().is_some())
}

pub(super) fn member_at(x: f32, y: f32) -> Option<(Control, bool)> {
    MENU.with(|cell| {
        let state = cell.borrow();
        let menu = state.as_ref()?;
        let list = menu.lists.iter().rev().find(|l| l.contains(x, y))?;
        let (index, top) = list.hit(x, y)?;
        let row = &list.rows[index];
        if let Command::Send(Input::OpenMember(i)) = row.command {
            Some((Control::OpenFavorite(i), y >= top + row.height / 2.))
        } else {
            None
        }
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
    let p = &frame.panel;

    let folder = (!context && matches!(control, Control::Folder(_))).then_some(control);
    let mut point = point;
    if folder.is_some() {
        let mut bottom = if p.compact { 22. } else { 32. };
        for start in p.favorite_rows() {
            bottom += if p.compact { 26. } else { 32. };
            let mut x = 3.;
            for (b, w) in p.cells(start) {
                if b.control == control {
                    point = (x, bottom + 3.);
                }
                x += w;
            }
        }
    }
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
    use super::Native::*;
    let t = &frame.panel.menu;
    let op = |label: &str, icon, action| {
        Item::new(label, icon, Command::Send(Input::Native(target, action)))
    };
    let mut rows = vec![
        op(&t[48], "＋", Foreground),
        op(&t[23], "↗", Background),
        op(&t[1], "★", Favorite).split(),
    ];
    let mut groups: Vec<_> = frame
        .book
        .groups
        .iter()
        .enumerate()
        .map(|(i, g)| {
            op(
                if frame.panel.private {
                    "••••"
                } else {
                    &g.name
                },
                "▸",
                Group(i as u8),
            )
        })
        .collect();
    if !frame.panel.private && frame.book.groups.len() < crate::ui::channel_tabs::LIMIT as usize {
        groups.push(Item::new(&t[12], "＋", Command::Create(target)));
    }
    if !groups.is_empty() {
        rows.push(Item::new(&t[28], "›", Command::Choices(groups)));
    }
    bridge.trace("channel tabs: native menu opened");
    show(bridge, frame, None, point, height, rows);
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
        cell.replace(Some(Menu {
            folder,
            painted: false,
            private: frame.panel.private,
            rev: frame.revision,
            width,
            height,
            lists: vec![List::new(point.0, point.1, rows, width, height)],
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
            return true;
        };
        if mouse == Mouse::Right {
            if let Command::Send(Input::OpenMember(i)) = menu.lists[level].rows[index].command {
                let rows = items(frame, Control::OpenFavorite(i), true);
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
            if let Command::Choices(children) = &list.rows[index].command {
                let sub = list.child(children.clone(), top, menu.width, menu.height);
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
                if let Command::Send(Input::OpenMember(i)) = action {
                    command = Some(Command::Send(Input::Library(Library::OpenBackground(*i))));
                    *state = None;
                }
                return true;
            }
            if matches!(
                action,
                Command::Editor(_)
                    | Command::Name(_)
                    | Command::Create(_)
                    | Command::SaveNew(_)
                    | Command::Send(_)
            ) {
                command = Some(action.clone());
                *state = None;
            }
        }
        true
    });
    if let Some(action) = command {
        bridge.dirty.store(true, Ordering::Release);
        bridge.trace("channel tabs: menu action");
        match action {
            Command::Editor(i) => super::editor::open(bridge, frame, i),
            Command::Send(input) => {
                let _ = bridge.tx.try_send(Message::Action(frame.revision, input));
            }
            Command::Name(_) | Command::Create(_) | Command::SaveNew(_) => {
                let (kind, index, rename) = match action {
                    Command::Create(target) => {
                        *super::CREATE.lock().unwrap_or_else(|e| e.into_inner()) =
                            Some((frame.revision, target));
                        ("native", 0, false)
                    }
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
            0xdbdee1
        };
        if let Command::Send(Input::OpenMember(index)) = item.command {
            let b = panel.all_favs.get(index as usize)?;
            let font = panel.fav_font(b);
            // SAFETY: create distinct children from the same validated snapshot as the strip.
            let mut content = unsafe {
                draw::content(
                    builders,
                    panel,
                    b,
                    list.width - 2. * list.pad,
                    font,
                    true,
                    false,
                )
            }?;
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
        let label = draw::clipped(&item.label, list.width - 58., 13.);
        let icon = if matches!(item.command, Command::Choices(_)) {
            "›"
        } else {
            item.icon
        };
        // Reuse only bundled paths used elsewhere in PhoeCord. Preserve the
        // original glyph when this build lacks the optional SVG constructors.
        let mut tint = fg;
        let mut fallback = icon;
        let path = match &item.command {
            Command::Send(Input::Library(Library::Color(_, c))) if *c != 0 => {
                tint = crate::ui::channel_tabs::COLORS[*c as usize - 1];
                None
            }
            Command::Send(Input::Library(Library::Icon(_, i))) if *i != 0 => {
                let (path, symbol) = crate::ui::channel_tabs::SYMBOLS[*i as usize - 1];
                fallback = symbol;
                Some(path)
            }
            Command::Send(Input::Library(Library::Assign(_, Some(g)) | Library::SaveTab(_, g))) => {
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
        let glyph = path
            .and_then(|path| unsafe { builders.icon(path, 16., tint) })
            .unwrap_or(Child::Text(fallback));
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
        let text = Block {
            style: Style {
                grow: Some(1.),
                min_width: Some(Length::Px(0.)),
                clip: true,
                ..Style::default()
            },
            children: &[Child::Text(intern(&label)?)],
            ..Block::default()
        };
        // SAFETY: the label is an interned single-line string.
        let text = unsafe { draw::make(builders, text) }?;
        let row = Block {
            style: Style {
                flex: Some(Direction::Row),
                align: Some(Align::Center),
                width: Some(Length::Fraction(1.)),
                height: Some(Length::Px(ROW)),
                padding: Some(Edges::xy(9., 0.)),
                gap: Some(8.),
                radius: Some(4.),
                pointer: true,
                text_size: Some(13.),
                text_color: Some(Hsla::rgb(fg, 1.)),
                background: selected
                    .then_some(Hsla::rgb(if item.danger { 0xda373c } else { 0x4752c4 }, 1.)),
                ..Style::default()
            },
            children: &[text, slot],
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
            padding: Some(Edges::xy(list.pad, list.pad)),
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
            *state = None;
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
        assert!(event(&bridge, &frame, 22., 68., Mouse::Move));
        assert_eq!(MENU.with(|m| m.borrow().as_ref().unwrap().lists.len()), 2);
        assert!(event(&bridge, &frame, 238., 105., Mouse::Down));
        assert!(event(&bridge, &frame, 238., 105., Mouse::Up));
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
            .push(frame.book.favorites[0].channel);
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
            (child.x + 12., child.y + 55.)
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
        let y = (super::super::editor::origin(&frame)).1;
        for (dx, dy) in [(243., 195.), (30., 358.)] {
            for mouse in [Mouse::Down, Mouse::Up] {
                assert!(editor::event(&bridge, &frame, x + dx, y + dy, mouse));
            }
        }
        assert!(
            matches!(rx.try_recv(),Ok(Message::Action(2,Input::Style(0,g))) if g.rgb==Some(0x123456) && g.pixels[0]==0x123456ff)
        );
        editor::open(&bridge, &frame, 0);
        editor::cancel(&bridge);
        assert!(!editor::active());
        open(&bridge, &frame, Control::Folder(0), true, (10., 10.), 620.);
        frame.revision += 1;
        assert!(!event(&bridge, &frame, 22., 24., Mouse::Down));
        assert!(!dismiss(&bridge));
        assert!(rx.try_recv().is_err());
    }
}
