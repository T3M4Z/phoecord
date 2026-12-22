//! Window-local search. The palette owns no client handles and cannot navigate directly.
use super::{
    Bridge, Input, Message, Snapshot, drag, draw, editor, popup,
    session::{Target, Work},
};
use crate::hooks::{
    element::{Block, Builders, Child, intern},
    style::{Align, Direction, Edges, Hsla, Length, Style},
};
use crate::ui::channel_tabs::{Action, bar::Control};
use std::{cell::RefCell, sync::atomic::Ordering};
thread_local! {static HUB:RefCell<Option<Hub>>=const{RefCell::new(None)};}
mod catalog;
pub(super) use catalog::space;
use catalog::{Go, Row, catalog};
#[derive(Clone, Copy, PartialEq, Eq)]
enum Hit {
    Page(usize),
    Actions(usize),
    Back,
    Clear,
    Item(usize),
    Up,
    Down,
    Close,
    Field,
}
struct Hub {
    caption: Option<String>,
    rev: u64,
    page: usize,
    q: String,
    catalog: Vec<Row>,
    rows: Vec<usize>,
    parent: Option<Box<Hub>>,
    wheel: i32,
    focus: usize,
    first: usize,
    hover: Option<Hit>,
    pressed: Option<Hit>,
    armed: Option<Go>,
}
struct Layout {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    n: usize,
}
const SECTIONS: [(usize, usize); 5] = [(0, 124), (1, 125), (4, 155), (2, 127), (3, 128)];
impl Layout {
    fn section(&self, i: usize) -> (f32, f32) {
        let stops = [0., 0.16, 0.42, 0.62, 0.82, 1.];
        let x = |n: usize| 10. + ((self.w - 20.) * stops[n] as f32).round();
        (x(i), x(i + 1) - x(i))
    }
    fn new(width: usize, height: f32) -> Self {
        let w = (width as f32 - 24.).clamp(360., 586.);
        let n = (((height - 144.) / 44.).floor() as usize).clamp(1, 8);
        let h = 120. + 44. * n as f32;
        Self {
            x: ((width as f32 - w) * 0.5).floor(),
            y: ((height - h) * 0.33).max(0.).floor(),
            w,
            h,
            n,
        }
    }
    fn hit(&self, x: f32, y: f32) -> Option<Hit> {
        let (x, y) = (x - self.x, y - self.y);
        if !(0.0..self.w).contains(&x) || !(0.0..self.h).contains(&y) {
            return None;
        }
        Some(if y < 46. {
            if x > self.w - 42. {
                Hit::Close
            } else {
                Hit::Field
            }
        } else if y < 82. {
            let i = (0..5).rfind(|&i| x >= self.section(i).0).unwrap_or(0);
            Hit::Page(SECTIONS[i].0)
        } else if y < self.h - 38. {
            Hit::Item(((y - 82.) / 44.) as usize)
        } else if x < self.w - 68. {
            Hit::Field
        } else if x < self.w - 36. {
            Hit::Up
        } else {
            Hit::Down
        })
    }
}
pub(super) const KEY_REVERSE: u8 = 1;
pub(super) const KEY_WORD: u8 = 2;
pub(super) const KEY_CLEAR: u8 = 3;
impl Hub {
    fn new(f: &Snapshot, page: usize) -> Self {
        Self::build(f, page, None)
    }
    fn build(f: &Snapshot, page: usize, scope: Option<Go>) -> Self {
        let mut h = Self {
            caption: match scope {
                Some(Go::Where(r)) => Some(catalog::name(f, r).0),
                _ => None,
            },
            rev: f.revision,
            page,
            q: String::new(),
            catalog: catalog(f, scope),
            rows: vec![],
            parent: None,
            wheel: 0,
            focus: 0,
            first: 0,
            hover: None,
            pressed: None,
            armed: None,
        };
        if scope.is_none() {
            h.filter();
        }
        h
    }
    fn row(&self, i: usize) -> Option<&Row> {
        self.catalog.get(*self.rows.get(i)?)
    }
    fn expandable(&self, i: usize) -> bool {
        self.row(i).is_some_and(|r| {
            matches!(r.go, Go::Where(_) | Go::Reveal(_)) || self.parent.is_none() && r.expandable()
        })
    }
    fn expand(&mut self, f: &Snapshot, i: usize) {
        if !self.expandable(i) {
            return;
        }
        self.focus = i;
        let mut next = Self::build(f, self.page, Some(self.row(i).unwrap().go));
        self.pressed = None;
        self.hover = None;
        self.armed = None;
        std::mem::swap(self, &mut next);
        self.parent = Some(Box::new(next));
        self.filter();
    }
    fn back(&mut self) {
        if let Some(parent) = self.parent.take() {
            *self = *parent;
        }
    }
    fn filter(&mut self) {
        let query = self.q.trim().to_lowercase();
        let words: Vec<_> = query.split_whitespace().collect();
        self.rows.clear();
        let mut buckets: [Vec<usize>; 4] = Default::default();
        for (i, r) in self.catalog.iter().enumerate() {
            if self.parent.is_none() && !r.in_section(self.page, !query.is_empty()) {
                continue;
            }
            if !words.iter().all(|v| r.searchable.contains(v)) {
                continue;
            }
            let title = r
                .searchable
                .split('\0')
                .next()
                .unwrap_or_default()
                .trim_start_matches(['#', '@']);
            let rank = if query.is_empty() || title == query {
                0
            } else if title.starts_with(&query) {
                1
            } else if title.contains(&query) {
                2
            } else {
                3
            };
            buckets[rank].push(i);
        }
        self.rows.extend(buckets.into_iter().flatten());
        self.focus = 0;
        self.first = 0;
        self.armed = None;
        self.hover = None;
        self.pressed = None;
        self.wheel = 0;
    }
    fn section(&mut self, page: usize) {
        self.back();
        self.page = page;
        self.filter();
    }
    fn scroll(&mut self, delta: i32, n: usize) {
        self.wheel += delta;
        let lines = self.wheel / 120;
        self.wheel %= 120;
        if lines != 0 {
            self.first = self
                .first
                .saturating_add_signed(-3 * lines as isize)
                .min(self.rows.len().saturating_sub(n));
            self.focus = self.focus.clamp(self.first, self.first + n - 1);
            self.pressed = None;
            self.hover = None;
            self.armed = None;
        }
    }
    fn step(&mut self, by: isize, n: usize) {
        let last = self.rows.len().saturating_sub(1);
        self.focus = self.focus.saturating_add_signed(by).min(last);
        if by.unsigned_abs() >= n {
            self.first = self
                .first
                .saturating_add_signed(by)
                .min(self.rows.len().saturating_sub(n));
        }
        self.first = self
            .first
            .min(self.focus)
            .max((self.focus + 1).saturating_sub(n));
        self.armed = None;
        self.hover = None;
        self.pressed = None;
    }
    fn choose(&mut self) -> Option<Go> {
        let row = self.row(self.focus)?;
        if row.confirm() && self.armed != Some(row.go) {
            self.armed = Some(row.go);
            return None;
        }
        Some(row.go)
    }
    fn key(&mut self, f: &Snapshot, key: u8, text: &str, n: usize) -> Option<Go> {
        match key {
            13 => {
                if let Some(go @ (Go::Where(_) | Go::Reveal(_))) =
                    self.row(self.focus).map(|r| r.go)
                {
                    self.expand(f, self.focus);
                    if let Go::Reveal(k) = go
                        && let Some(index) = self
                            .rows
                            .iter()
                            .position(|&i| self.catalog[i].go == Go::Bookmark(k))
                    {
                        self.step(index as isize, n);
                    }
                } else if self.parent.is_none()
                    && self
                        .row(self.focus)
                        .is_some_and(|r| r.go == Go::Work(Work::Switch(f.book.current, None)))
                {
                    self.expand(f, self.focus);
                } else {
                    return self.choose();
                }
            }
            9 | KEY_REVERSE => {
                let i = SECTIONS
                    .iter()
                    .position(|&(page, _)| page == self.page)
                    .unwrap_or(0);
                self.section(SECTIONS[(i + if key == 9 { 1 } else { 4 }) % 5].0);
            }
            8 if self.q.is_empty() => self.back(),
            8 | KEY_WORD => {
                if key == KEY_WORD {
                    self.q.truncate(self.q.trim_end().len());
                    self.q
                        .truncate(self.q.rfind(char::is_whitespace).unwrap_or(0));
                } else {
                    self.q.pop();
                }
                self.filter();
            }
            27 if self.armed.is_some() => self.armed = None,
            27 if self.q.is_empty() => self.back(),
            27 | KEY_CLEAR => {
                self.q.clear();
                self.filter();
            }
            39 if self
                .row(self.focus)
                .is_some_and(|r| matches!(r.go, Go::Where(_) | Go::Reveal(_))) =>
            {
                return self.key(f, 13, "", n);
            }
            39 => self.expand(f, self.focus),
            37 => self.back(),
            36 => self.step(-(self.rows.len() as isize), n),
            35 => self.step(self.rows.len() as isize, n),
            38 => self.step(-1, n),
            40 => self.step(1, n),
            33 => self.step(-(n as isize), n),
            34 => self.step(n as isize, n),
            _ => {
                if !text.is_empty()
                    && self.q.len() + text.len() <= 96
                    && !text.chars().any(char::is_control)
                {
                    self.q.push_str(text);
                    self.filter()
                }
            }
        }
        None
    }
}
pub(super) fn mode_scope(f: &Snapshot) -> &str {
    &f.panel.menu[if f.book.prefs.mode.is_some() {
        250
    } else {
        249
    }]
}
pub(super) fn mode_toggle(f: &Snapshot) -> (&str, String) {
    let t = &f.panel.menu;
    if f.book.prefs.mode.is_some() {
        (&t[248], t[183 + f.book.shelf as usize].clone())
    } else {
        (&t[261], space(f, f.book.current))
    }
}
pub(super) fn open(b: &Bridge, f: &Snapshot, page: usize) {
    if f.panel.private {
        return;
    }
    popup::dismiss(b);
    drag::reset();
    HUB.set(Some(Hub::new(f, page)));
    b.dirty.store(true, Ordering::Release);
}
pub(super) fn cancel(b: &Bridge) {
    if HUB.take().is_some() {
        b.dirty.store(true, Ordering::Release);
    }
}
pub(super) fn active() -> bool {
    HUB.with_borrow(Option::is_some)
}
pub(super) fn locations(b: &Bridge, f: &Snapshot, r: crate::ui::channel_tabs::Route) {
    if f.panel.private {
        return;
    }
    open(b, f, 2);
    let mut next = Hub::build(f, 2, Some(Go::Where(r)));
    next.parent = HUB.take().map(Box::new);
    next.filter();
    HUB.set(Some(next));
}
fn execute(b: &Bridge, f: &Snapshot, go: Go) {
    cancel(b);
    let op = match go {
        Go::Where(_) | Go::Reveal(_) => return,
        Go::Work(w) => Input::Work(w),
        Go::Tab(s) => Input::Work(Work::Act(Action::Select(s))),
        Go::Bookmark(i) => Input::OpenMember(i),
        Go::Manage(e) => {
            if let Some(c) = f.book.control(e) {
                popup::open(b, f, c, true, (32., 72.), editor::window_height());
            }
            return;
        }
        Go::Edit(target) => return editor::personal(b, f, target),
        Go::OpenAll(i) => Input::Library(crate::ui::channel_tabs::Library::OpenAll(i)),
        Go::Customize => return editor::customize(b, f),
        Go::Menus => return editor::design(b, f),
        Go::Folder(i) => {
            return popup::open(
                b,
                f,
                Control::Folder(i),
                false,
                (32., 72.),
                editor::window_height(),
            );
        }
        Go::Pin => Input::Work(Work::Act(Action::Pin)),
        Go::Duplicate => Input::Work(Work::Act(Action::Duplicate)),
        Go::Close => Input::Work(Work::Act(Action::Close(f.book.selected.unwrap_or(u8::MAX)))),
    };
    let _ = b.tx.try_send(Message::Action(f.revision, op));
}
pub(super) fn key(b: &Bridge, f: &Snapshot, k: u8, text: &str) {
    let Some(mut hub) = HUB.take() else { return };
    b.dirty.store(true, Ordering::Release);
    if hub.rev != f.revision
        || f.panel.private
        || k == 27 && hub.q.is_empty() && hub.armed.is_none() && hub.parent.is_none()
    {
        return;
    }
    if let Some(go) = hub.key(
        f,
        k,
        text,
        Layout::new(f.panel.viewport, editor::window_height()).n,
    ) {
        execute(b, f, go)
    } else {
        HUB.set(Some(hub))
    }
}
#[cfg(windows)]
pub(super) fn wheel(b: &Bridge, f: &Snapshot, delta: i32) {
    HUB.with_borrow_mut(|v| {
        if let Some(h) = v
            && h.rev == f.revision
            && !f.panel.private
        {
            h.scroll(
                delta,
                Layout::new(f.panel.viewport, editor::window_height()).n,
            );
            b.dirty.store(true, Ordering::Release);
        }
    })
}
pub(super) fn mouse(b: &Bridge, f: &Snapshot, x: f32, y: f32, m: popup::Mouse) -> bool {
    let Some(mut hub) = HUB.take() else {
        return false;
    };
    if hub.rev != f.revision || f.panel.private {
        return true;
    }
    let l = Layout::new(f.panel.viewport, editor::window_height());
    let hit = match l.hit(x, y) {
        Some(Hit::Up | Hit::Down) if hub.rows.len() <= l.n => Some(Hit::Field),
        Some(Hit::Page(_)) if hub.parent.is_some() => Some(Hit::Back),
        Some(Hit::Field) if !hub.q.is_empty() && x - l.x > l.w - 85. && y - l.y < 46. => {
            Some(Hit::Clear)
        }
        Some(Hit::Item(i)) if hub.expandable(i + hub.first) && x - l.x >= l.w - 50. => {
            Some(Hit::Actions(i))
        }
        other => other,
    };
    if hit != hub.hover || m != popup::Mouse::Move {
        b.dirty.store(true, Ordering::Release);
    }
    hub.hover = hit;
    if m == popup::Mouse::Down {
        if hit.is_none() {
            return true;
        }
        hub.pressed = hit;
    } else if m == popup::Mouse::Up && hub.pressed.take() == hit {
        match hit {
            Some(Hit::Close) => return true,
            Some(Hit::Page(i)) => hub.section(i),
            Some(Hit::Actions(i)) => {
                hub.focus = i + hub.first;
                hub.key(f, 39, "", l.n);
            }
            Some(Hit::Back) => hub.back(),
            Some(Hit::Clear) => {
                hub.q.clear();
                hub.filter();
            }
            Some(Hit::Up) => hub.step(-(l.n as isize), l.n),
            Some(Hit::Down) => hub.step(l.n as isize, l.n),
            Some(Hit::Item(i)) if i + hub.first < hub.rows.len() => {
                hub.focus = hub.first + i;
                if let Some(go) = hub.key(f, 13, "", l.n) {
                    execute(b, f, go);
                    return true;
                }
            }
            _ => {}
        }
    }
    HUB.set(Some(hub));
    true
}
fn portrait(f: &Snapshot, go: Go) -> draw::Face<'_> {
    use draw::Face;
    let b = &f.book;
    if f.panel.private {
        return Face::default();
    }
    let route = match go {
        Go::Where(r) => Some(r),
        Go::Work(Work::Previous) => f.panel.previous_chat.map(|v| v.2),
        Go::Tab(s) => b.tab(s).map(|t| t.route),
        Go::Manage(crate::ui::channel_tabs::Entry::Bookmark(i)) | Go::Bookmark(i) => {
            b.favorites.get(i as usize).copied()
        }
        Go::Manage(crate::ui::channel_tabs::Entry::Group(i)) | Go::Folder(i) => {
            return Face::control(&f.panel, Control::Folder(i));
        }
        Go::Work(Work::Recent(i)) => b.recent.get(i).map(|(_, t)| t.route),
        Go::Work(Work::Switch(k, slot)) if k <= b.others.len() => {
            let (g, tabs) = b.space(k);
            let Some(s) = slot else {
                return Face::styled(g, Some(("icons/MagnifyingGlass.svg", "⌕")));
            };
            tabs.iter().find(|t| t.slot == s).map(|t| t.route)
        }
        _ => None,
    };
    route
        .map(|r| {
            b.look(r)
                .map(|g| Face::styled(g, None))
                .unwrap_or_default()
                .channel(&f.panel, r)
        })
        .unwrap_or_default()
}
unsafe fn layer(builders: &Builders, f: &Snapshot, h: &Hub, l: &Layout) -> Option<Child> {
    let t = &f.panel.menu;
    let mut children = vec![];
    let mut cell = |image: Option<Child>,
                    [x, y, w, height]: [f32; 4],
                    text: &str,
                    size,
                    fg,
                    bg,
                    center|
     -> Option<()> {
        let mut content = vec![];
        if let Some(pic) = image {
            content.push(pic);
        } else if !h.q.is_empty() && std::ptr::eq(text, h.q.as_str()) {
            // The host string pool is permanent. Reuse glyphs for incremental
            // Latin/Cyrillic typing rather than retaining every input prefix.
            let mut used = 0.;
            let mut tail = vec![];
            for c in text.chars().rev() {
                used += crate::ui::channel_tabs::bar::advance(c, size);
                if used > w - 10. {
                    break;
                }
                tail.push(c);
            }
            for c in tail.into_iter().rev() {
                content.push(Child::Text(intern(&c.to_string())?));
            }
        } else if !text.is_empty() {
            // SAFETY: only existing bundled assets, one new child in this frame.
            let glyph = match text {
                "⌕" => Some("icons/MagnifyingGlass.svg"),
                "★" => Some("icons/Star.svg"),
                "⧉" => Some("icons/Copy.svg"),
                "▸" => Some("icons/Folder.svg"),
                "↗" => Some("icons/WindowLaunch.svg"),
                "◆" => Some("icons/Pin.svg"),
                _ => None,
            };
            // SAFETY: static, bundled paths selected above.
            if let Some(icon) = glyph.and_then(|path| unsafe { builders.icon(path, 16., fg) }) {
                content.push(icon);
            } else {
                let text = if text == "↗" { "→" } else { text };
                content.push(Child::Text(intern(&draw::clipped(text, w - 4., size))?));
            }
        }
        let style = Style {
            inset: Some([Some(y), None, None, Some(x)]),
            width: Some(Length::Px(w)),
            height: Some(Length::Px(height)),
            flex: Some(Direction::Row),
            align: Some(Align::Center),
            justify: Some(if center {
                crate::hooks::style::Justify::Center
            } else {
                crate::hooks::style::Justify::Start
            }),
            padding: Some(Edges::xy(2., 0.)),
            clip: true,
            text_color: Some(Hsla::rgb(fg, 1.)),
            text_size: Some(size),
            background: (bg != 0).then_some(Hsla::rgb(bg, 1.)),
            radius: Some(6.),
            ..Default::default()
        };
        // SAFETY: fresh passive row, observed in the foreground window only.
        children.push(unsafe {
            draw::make(
                builders,
                Block {
                    style,
                    children: &content,
                    ..Default::default()
                },
            )
        }?);
        Some(())
    };
    let (w, white, muted, active) = (l.w, 0xf4f5f8, 0xb0b6c4, 0x414993);
    cell(
        None,
        [12., 8., w - 56., 34.],
        "",
        12.,
        white,
        0x131519,
        false,
    )?;
    cell(None, [16., 8., 30., 34.], "⌕", 20., 0xb8c3ff, 0, true)?;
    cell(
        None,
        [48., 8., w - if h.q.is_empty() { 98. } else { 140. }, 34.],
        if h.q.is_empty() {
            &t[if h.parent.is_some() {
                123
            } else {
                [123, 168, 169, 170, 167][h.page]
            }]
        } else {
            &h.q
        },
        14.,
        if h.q.is_empty() { muted } else { white },
        0,
        false,
    )?;
    cell(
        None,
        [w - 40., 9., 30., 30.],
        "×",
        17.,
        muted,
        if h.hover == Some(Hit::Close) {
            0x464952
        } else {
            0
        },
        true,
    )?;
    if !h.q.is_empty() {
        cell(
            None,
            [w - 82., 11., 32., 28.],
            "⌫",
            15.,
            white,
            if h.hover == Some(Hit::Clear) {
                0x464952
            } else {
                0x282b33
            },
            true,
        )?;
    }
    if let Some(parent) = &h.parent {
        cell(
            None,
            [10., 49., 90., 26.],
            &format!("‹  {}", t[165]),
            12.,
            white,
            if h.hover == Some(Hit::Back) {
                active
            } else {
                0x353844
            },
            true,
        )?;
        cell(
            None,
            [112., 49., w - 128., 26.],
            if let Some(title) = &h.caption {
                title
            } else {
                let row = parent.row(parent.focus)?;
                if matches!(row.go, Go::Reveal(_)) {
                    &row.detail
                } else {
                    &row.title
                }
            },
            14.,
            white,
            0,
            false,
        )?;
    } else {
        for (pos, (i, key)) in SECTIONS.into_iter().enumerate() {
            let (x, col) = l.section(pos);
            let selected = h.page == i;
            cell(
                None,
                [x, 49., col - 3., 26.],
                &t[key],
                if w < 495. { 11. } else { 12. },
                if selected { white } else { muted },
                if selected {
                    active
                } else if h.hover == Some(Hit::Page(i)) {
                    0x323640
                } else {
                    0
                },
                true,
            )?;
        }
    }
    if h.rows.is_empty() {
        let label = match (h.q.is_empty(), h.page) {
            (true, 3) => 171,
            (true, 4) => 172,
            _ => 129,
        };
        cell(
            None,
            [16., 110., w - 32., 38.],
            &t[label],
            15.,
            muted,
            0,
            true,
        )?;
    }
    for (i, &id) in h.rows.iter().skip(h.first).take(l.n).enumerate() {
        let row = &h.catalog[id];
        let y = 82. + i as f32 * 44.;
        let selected = h.focus == i + h.first;
        let armed = h.armed == Some(row.go);
        let bg = if armed {
            0x713341
        } else if selected {
            0x33395d
        } else if h.hover == Some(Hit::Item(i)) {
            0x30333a
        } else {
            0
        };
        cell(None, [10., y, w - 20., 42.], "", 12., white, bg, false)?;
        let face = portrait(f, row.go);
        let tint = face.color.unwrap_or(0xb7c2ff);
        // SAFETY: only visible rows construct elements in this frame.
        let image = unsafe { face.render(builders, tint) };
        cell(
            image,
            [14., y + 5., 34., 32.],
            row.icon,
            16.,
            if row.confirm() { 0xff9d9d } else { tint },
            0,
            true,
        )?;
        cell(
            None,
            [
                50.,
                y + if row.detail.trim().is_empty() {
                    11.
                } else {
                    3.
                },
                w - 104.,
                19.,
            ],
            &row.title,
            14.,
            face.color.unwrap_or(white),
            0,
            false,
        )?;
        if !row.detail.trim().is_empty() {
            cell(
                None,
                [
                    50.,
                    y + 22.,
                    w - if h.expandable(i + h.first) { 104. } else { 68. },
                    17.,
                ],
                &row.detail,
                11.,
                if selected { 0xd5dcff } else { muted },
                0,
                false,
            )?;
        }
        if h.expandable(i + h.first) {
            cell(
                None,
                [w - 48., y + 5., 32., 32.],
                "›",
                20.,
                white,
                if h.hover == Some(Hit::Actions(i)) {
                    active
                } else if selected || h.hover == Some(Hit::Item(i)) {
                    0x444969
                } else {
                    0
                },
                true,
            )?;
        } else if selected {
            cell(
                None,
                [w - 40., y + 3., 25., 20.],
                "↵",
                14.,
                0xc3ceff,
                0,
                true,
            )?;
        }
    }
    cell(
        None,
        [
            12.,
            l.h - 34.,
            w - if h.rows.len() > l.n { 152. } else { 90. },
            28.,
        ],
        if h.armed.is_some() {
            &t[144]
        } else if h.expandable(h.focus) {
            &t[174]
        } else {
            &t[145]
        },
        11.,
        muted,
        0,
        false,
    )?;
    if !h.rows.is_empty() {
        cell(
            None,
            [
                w - if h.rows.len() > l.n { 135. } else { 76. },
                l.h - 34.,
                66.,
                28.,
            ],
            &format!(
                "{}/{}",
                if h.rows.is_empty() { 0 } else { h.focus + 1 },
                h.rows.len()
            ),
            11.,
            muted,
            0,
            true,
        )?;
    }
    if h.rows.len() > l.n {
        for (x, g, action) in [(w - 68., "‹", Hit::Up), (w - 36., "›", Hit::Down)] {
            cell(
                None,
                [x, l.h - 33., 27., 25.],
                g,
                17.,
                white,
                if h.hover == Some(action) {
                    active
                } else {
                    0x343741
                },
                true,
            )?;
        }
    }
    let style = Style {
        width: Some(Length::Px(w)),
        height: Some(Length::Px(l.h)),
        radius: Some(12.),
        clip: true,
        blocks_hits: true,
        background: Some(Hsla::rgb(0x202126, 1.)),
        ..Default::default()
    };
    // SAFETY: every block consumed once by this frame.
    unsafe {
        draw::make(
            builders,
            Block {
                style,
                children: &children,
                ..Default::default()
            },
        )
    }
}
#[cfg(windows)]
pub(super) unsafe fn paint(
    b: &Bridge,
    builders: &Builders,
    mem: &dyn crate::hooks::abi::Memory,
    out: usize,
    f: &Snapshot,
) {
    let Some(h) = HUB.take() else { return };
    if h.rev != f.revision || f.panel.private {
        return;
    }
    let l = Layout::new(f.panel.viewport, editor::window_height());
    let at = crate::hooks::element::Placement {
        top: l.y,
        right: l.x,
        from_left: true,
        from_bottom: false,
    };
    // SAFETY: current validated app render and transient blocks only.
    if unsafe {
        layer(builders, f, &h, &l)
            .is_some_and(|v| matches!(builders.overlay(mem, out, &[v], at), Ok(true)))
    } {
        HUB.set(Some(h));
    } else {
        b.trace("channel tabs: search paint refused");
    }
}
#[cfg(test)]
pub(super) fn sample(b: &Bridge, f: &Snapshot, scene: &str, height: f32) {
    let page = match scene {
        "spaces" | "manage" | "crowded" => 1,
        "saved" | "inside" | "none" => 4,
        "previous" | "localcommands" | "commands" | "import" => 2,
        "recent" => 3,
        _ => 0,
    };
    open(b, f, page);
    assert!(active());
    let l = Layout::new(f.panel.viewport, height);
    match scene {
        "wherechat" | "reveal" | "unique" => {
            let r = f.book.tabs[if scene == "unique" { 2 } else { 1 }].route;
            locations(b, f, r);
            if scene == "reveal" {
                key(b, f, 35, "");
                key(b, f, 13, "");
            }
        }
        "search" => {
            key(b, f, 0, "диз");
            key(b, f, 40, "");
        }
        "empty" => key(b, f, 0, "xyz123"),
        "import" => {
            HUB.with_borrow(|h| {
                assert_eq!(
                    h.as_ref().and_then(|h| h.row(0)).map(|r| r.go),
                    Some(Go::Work(Work::Replace))
                )
            });
            key(b, f, 13, "");
        }
        "commands" => key(b, f, 40, ""),
        "spaces" => key(b, f, 40, ""),
        "manage" => {
            key(b, f, 40, "");
            key(b, f, 39, "");
            key(b, f, 40, "");
        }
        "inside" => key(b, f, 39, ""),
        "crowded" => key(b, f, 34, ""),
        _ => {}
    }
    let h = HUB.take().unwrap();
    // SAFETY: synthetic frame with no client surface.
    let el = unsafe { layer(&crate::hooks::element::stand_in::BUILDERS, f, &h, &l) }.unwrap();
    super::visual::place(el, l.x, l.y);
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, mpsc};
    #[test]
    fn search_filters_by_path_tracks_keyboard_and_rejects_stale_clicks() {
        let (tx, rx) = mpsc::sync_channel(5);
        let b = Bridge::new(tx, Arc::new(|_| {}));
        let mut f = super::super::visual::fixture(640, "ru");
        let l = Layout::new(640, editor::window_height());
        let mut ranked = Hub::new(&f, 0);
        ranked.key(&f, 0, "диз", 5);
        assert_eq!(ranked.row(0).unwrap().title, "#дизайн-интерфейса");
        open(&b, &f, 0);
        key(&b, &f, 0, "дизайн-инт про");
        key(&b, &f, 13, "");
        assert!(matches!(
            rx.try_recv(),
            Ok(Message::Action(3, Input::OpenMember(1)))
        ));
        open(&b, &f, 1);
        let (x, y) = (l.x + 45., l.y + 145.);
        for mouse in [popup::Mouse::Down, popup::Mouse::Up] {
            assert!(super::mouse(&b, &f, x, y, mouse));
        }
        assert!(matches!(
            rx.try_recv(),
            Ok(Message::Action(3, Input::Work(Work::Switch(1, None))))
        ));
        open(&b, &f, 2);
        key(&b, &f, 0, "экспорт");
        f.revision += 1;
        key(&b, &f, 13, "");
        assert!(rx.try_recv().is_err() && !active());
        f.panel.private = true;
        open(&b, &f, 0);
        assert!(!active());
    }
    #[test]
    fn large_profile_reuses_index_and_restores_selection_after_drilling_down() {
        let mut f = super::super::visual::fixture(640, "ru");
        while f.book.tabs.len() < 32 {
            let r = f.book.tabs[0].route;
            f.book.insert(r, 0, false).unwrap();
        }
        for i in 4..=12 {
            assert!(
                f.book
                    .create_space(&format!("Studio {i}"), true, f.book.tabs[0].route)
            );
        }
        assert!(f.book.valid());
        let mut h = Hub::new(&f, 0);
        let index = h.catalog.as_ptr();
        assert!(h.rows.len() >= 320);
        h.key(&f, 0, "studio", 5);
        h.key(&f, 9, "", 5);
        assert_eq!(h.rows.len(), 9);
        h.scroll(-60, 5);
        assert_eq!(h.first, 0);
        h.scroll(-60, 5);
        assert_eq!(h.first, 3);
        h.key(&f, 40, "", 5);
        let focus = h.focus;
        h.key(&f, 39, "", 5);
        assert!(h.parent.is_some());
        h.key(&f, 0, "xxx", 5);
        h.key(&f, 27, "", 5);
        assert!(h.q.is_empty() && h.parent.is_some());
        h.key(&f, 27, "", 5);
        assert_eq!((h.first, h.focus, h.q.as_str()), (3, focus, "studio"));
        assert_eq!(index, h.catalog.as_ptr());
        h.key(&f, KEY_REVERSE, "", 5);
        assert_eq!(h.page, 0);
        h.key(&f, KEY_CLEAR, "", 5);
        h.key(&f, 35, "", 5);
        assert_eq!(h.focus + 1, h.rows.len());
        h.key(&f, 36, "", 5);
        assert_eq!((h.focus, h.first), (0, 0));
    }
    #[test]
    fn action_button_roundtrip_and_section_filters_keep_the_query() {
        let (tx, rx) = mpsc::sync_channel(4);
        let b = Bridge::new(tx, Arc::new(|_| {}));
        let f = super::super::visual::fixture(640, "ru");
        open(&b, &f, 4);
        key(&b, &f, 0, "про");
        let l = Layout::new(640, editor::window_height());
        for m in [popup::Mouse::Down, popup::Mouse::Up] {
            assert!(mouse(&b, &f, l.x + l.w - 27., l.y + 100., m));
        }
        HUB.with_borrow(|h| assert!(h.as_ref().unwrap().parent.is_some()));
        key(&b, &f, 37, "");
        HUB.with_borrow(|h| assert_eq!(h.as_ref().unwrap().q, "про"));
        key(&b, &f, 39, "");
        key(&b, &f, 40, "");
        key(&b, &f, 13, "");
        assert!(matches!(
            rx.try_recv(),
            Ok(Message::Action(
                3,
                Input::Library(crate::ui::channel_tabs::Library::OpenAll(0))
            ))
        ));
        assert!(!active());
    }
    #[test]
    fn import_is_reviewed_first_and_cancel_never_dispatches_replace() {
        let mut f = super::super::visual::fixture(640, "ru");
        f.panel.import = Some((2, 6, 3, 1));
        let mut h = Hub::new(&f, 2);
        assert_eq!(h.key(&f, 13, "", 5), None);
        assert_eq!(h.armed, Some(Go::Work(Work::Replace)));
        h.key(&f, 27, "", 5);
        assert!(h.armed.is_none());
        h.key(&f, 40, "", 5);
        assert_eq!(h.key(&f, 13, "", 5), Some(Go::Work(Work::CancelImport)));
    }
    #[test]
    fn confirmation_requires_repeating_one_action() {
        let f = super::super::visual::fixture(640, "ru");
        let mut h = Hub::new(&f, 1);
        h.key(&f, 40, "", 5);
        h.key(&f, 40, "", 5);
        h.key(&f, 39, "", 5);
        h.key(&f, 0, "удалить", 5);
        assert_eq!(h.choose(), None);
        h.step(1, 5);
        assert_eq!(h.choose(), None);
        assert!(matches!(h.choose(), Some(Go::Work(Work::Remove(2)))));
    }
}

#[test]
fn visible_palette_rows_use_current_metadata_across_scopes() {
    let mut f = super::visual::fixture(640, "ru");
    let r = f.book.tabs[1].route;
    let slot = f.book.space(1).1[0].slot;
    let sources = [
        Go::Tab(f.book.tabs[1].slot),
        Go::Bookmark(1),
        Go::Work(Work::Recent(0)),
        Go::Work(Work::Switch(1, Some(slot))),
    ];
    for go in sources {
        assert_eq!(portrait(&f, go).url, Some("fixture:server"));
    }
    f.panel.icons.insert(r, "updated".into());
    for go in sources {
        assert_eq!(portrait(&f, go).url, Some("updated"));
    }
    assert!(
        portrait(&f, Go::Work(Work::Switch(1, None)))
            .pixels
            .is_some()
    );
    assert_eq!(portrait(&f, Go::Folder(0)).color, f.book.groups[0].tint());
    assert!(portrait(&f, Go::Bookmark(0)).url.is_none());
    f.panel.private = true;
    for go in sources {
        assert!(portrait(&f, go).url.is_none());
    }
}

#[test]
fn places_use_route_and_resolve_hidden_siblings_without_navigation() {
    use crate::ui::channel_tabs::Entry;
    let mut f = super::visual::fixture(640, "ru");
    let r = f.book.tabs[1].route;
    let same_name = f.panel.names[&r].clone();
    f.panel.names.insert(f.book.tabs[3].route, same_name);
    let slot = f.book.insert(r, 2, false).unwrap();
    f.book.save_copies(&[r], Some(2), 0);
    assert!(f.book.transfer_entries(&[Entry::Group(0)], Some(1), false));
    let before = f.book.clone();
    let mut h = Hub::build(&f, 2, Some(Go::Where(r)));
    h.parent = Some(Box::new(Hub::new(&f, 2)));
    h.filter();
    assert_eq!(h.rows.len(), 5);
    assert_eq!(h.row(0).unwrap().go, Go::Tab(1));
    assert_eq!(h.row(1).unwrap().go, Go::Tab(slot));
    assert_eq!(h.row(2).unwrap().go, Go::Work(Work::Switch(1, Some(0))));
    assert!(h.row(4).unwrap().detail.contains("Проекты / Документы"));
    h.focus = 4;
    assert!(h.key(&f, 13, "", 5).is_none());
    assert!(matches!(h.row(h.focus).unwrap().go, Go::Bookmark(_)));
    assert_eq!(f.book, before);
    h.back();
    assert_eq!(h.focus, 4);
    f.panel.private = true;
    assert!(catalog(&f, Some(Go::Where(r))).is_empty());
}
