//! Window-local search. The palette owns no client handles and cannot navigate directly.
use super::{
    Bridge, Input, Message, Snapshot, drag, draw, editor, popup,
    session::{Target, Work},
};
use crate::hooks::{
    element::{Block, Builders, Child, intern},
    style::{Align, Direction, Edges, Hsla, Length, Style},
};
use crate::ui::channel_tabs::{Action, Entry, Route, bar::Control, spaces::SPACES};
use std::{cell::RefCell, sync::atomic::Ordering};
thread_local! {static HUB:RefCell<Option<Hub>>=const{RefCell::new(None)};}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Go {
    Work(Work),
    Edit(Target),
    Tab(u8),
    Bookmark(u8),
    Folder(u8),
    Menus,
    Duplicate,
    Pin,
    Close,
}
#[derive(Clone)]
struct Row {
    title: String,
    detail: String,
    icon: &'static str,
    go: Go,
}
impl Row {
    fn confirm(&self) -> bool {
        matches!(
            self.go,
            Go::Work(Work::Remove(_) | Work::Replace | Work::Undo | Work::Reset(_))
        )
    }
}
fn name(f: &Snapshot, r: Route) -> (String, String) {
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
            label
        },
        detail,
    )
}
pub(super) fn space(f: &Snapshot, i: usize) -> String {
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
fn rows(f: &Snapshot, page: usize, q: &str) -> Vec<Row> {
    let t = &f.panel.menu;
    let b = &f.book;
    let mut rows = vec![];
    let mut add = |title: String, detail: String, icon, go| {
        rows.push(Row {
            title,
            detail,
            icon,
            go,
        })
    };
    if page == 0 || page == 1 {
        for i in 0..=b.others.len() {
            let (g, tabs) = b.space(i);
            let label = space(f, i);
            if page == 1 || !q.is_empty() {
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
            if page == 0 {
                for tab in tabs {
                    let (title, context) = name(f, tab.route);
                    let here = i == b.current;
                    add(
                        title,
                        format!("{label}   {context}"),
                        if here && b.selected == Some(tab.slot) {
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
    if page == 0 {
        for e in b.walk(None) {
            let trail = path(f, e);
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
                _ => {}
            }
        }
    }
    if page == 3 || page == 0 && !q.is_empty() {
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
    if page == 1 || page == 0 && !q.is_empty() {
        if b.others.len() + 1 < SPACES {
            add(
                t[130].clone(),
                t[147].clone(),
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
        add(
            t[132].clone(),
            space(f, b.current),
            "✎",
            Go::Edit(Target::Space),
        );
        for i in 0..=b.others.len() {
            if i != b.current {
                add(t[133].clone(), space(f, i), "×", Go::Work(Work::Remove(i)));
            }
        }
    }
    if page == 2 || page == 0 && !q.is_empty() {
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
            add(t[138].clone(), t[149].clone(), "↶", Go::Work(Work::Undo));
        }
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
            if b.tabs.len() < 32 {
                add(t[0].clone(), ctx.clone(), "⧉", Go::Duplicate);
            }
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
    let q = q.trim().to_lowercase();
    if !q.is_empty() {
        rows.retain(|r| {
            let s = format!("{} {}", r.title, r.detail).to_lowercase();
            q.split_whitespace().all(|v| s.contains(v))
        });
        rows.sort_by_cached_key(|r| {
            let s = r.title.trim_start_matches(['#', '@']).to_lowercase();
            if s == q {
                0
            } else if s.starts_with(&q) {
                1
            } else if s.contains(&q) {
                2
            } else {
                3
            }
        });
    }
    rows
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Hit {
    Page(usize),
    Item(usize),
    Up,
    Down,
    Close,
    Field,
}
struct Hub {
    rev: u64,
    page: usize,
    q: String,
    rows: Vec<Row>,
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
impl Layout {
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
            Hit::Page((((x - 10.) / ((self.w - 20.) / 4.)) as usize).min(3))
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
impl Hub {
    fn new(f: &Snapshot, page: usize) -> Self {
        Self {
            rev: f.revision,
            page,
            q: String::new(),
            rows: rows(f, page, ""),
            focus: 0,
            first: 0,
            hover: None,
            pressed: None,
            armed: None,
        }
    }
    fn filter(&mut self, f: &Snapshot) {
        self.rows = rows(f, self.page, &self.q);
        self.focus = 0;
        self.first = 0;
        self.armed = None;
        self.hover = None;
        self.pressed = None;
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
        let row = self.rows.get(self.focus)?;
        if row.confirm() && self.armed != Some(row.go) {
            self.armed = Some(row.go);
            return None;
        }
        Some(row.go)
    }
    fn key(&mut self, f: &Snapshot, key: u8, text: &str, n: usize) -> Option<Go> {
        match key {
            13 => return self.choose(),
            9 => {
                self.page = (self.page + 1) % 4;
                self.q.clear();
                self.filter(f)
            }
            8 => {
                self.q.pop();
                self.filter(f)
            }
            27 => {
                self.q.clear();
                self.filter(f)
            }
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
                    self.filter(f)
                }
            }
        }
        None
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
fn execute(b: &Bridge, f: &Snapshot, go: Go) {
    cancel(b);
    let op = match go {
        Go::Work(w) => Input::Work(w),
        Go::Tab(s) => Input::Work(Work::Act(Action::Select(s))),
        Go::Bookmark(i) => Input::OpenMember(i),
        Go::Edit(target) => return editor::personal(b, f, target),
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
        || k == 27 && hub.q.is_empty() && hub.armed.is_none()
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
pub(super) fn mouse(b: &Bridge, f: &Snapshot, x: f32, y: f32, m: popup::Mouse) -> bool {
    let Some(mut hub) = HUB.take() else {
        return false;
    };
    if hub.rev != f.revision || f.panel.private {
        return true;
    }
    let l = Layout::new(f.panel.viewport, editor::window_height());
    let hit = l.hit(x, y);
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
            Some(Hit::Page(i)) => {
                hub.page = i;
                hub.q.clear();
                hub.filter(f);
            }
            Some(Hit::Up) => hub.step(-(l.n as isize), l.n),
            Some(Hit::Down) => hub.step(l.n as isize, l.n),
            Some(Hit::Item(i)) if i + hub.first < hub.rows.len() => {
                hub.focus = hub.first + i;
                if let Some(go) = hub.choose() {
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
unsafe fn layer(builders: &Builders, f: &Snapshot, h: &Hub, l: &Layout) -> Option<Child> {
    let t = &f.panel.menu;
    let mut children = vec![];
    let mut cell = |[x, y, w, height]: [f32; 4], text: &str, size, fg, bg, center| -> Option<()> {
        let mut content = vec![];
        if !text.is_empty() {
            content.push(Child::Text(intern(&draw::clipped(text, w - 4., size))?));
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
    cell([12., 8., w - 56., 34.], "", 12., white, 0x131519, false)?;
    cell([16., 8., 30., 34.], "⌕", 20., 0xb8c3ff, 0, true)?;
    cell(
        [48., 8., w - 98., 34.],
        if h.q.is_empty() { &t[123] } else { &h.q },
        14.,
        if h.q.is_empty() { muted } else { white },
        0,
        false,
    )?;
    cell(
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
    let col = (w - 20.) / 4.;
    for (i, key) in [124, 125, 127, 128].into_iter().enumerate() {
        let selected = h.page == i;
        cell(
            [10. + col * i as f32, 49., col - 3., 26.],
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
    if h.rows.is_empty() {
        cell([16., 110., w - 32., 38.], &t[129], 15., muted, 0, true)?;
    }
    for (i, row) in h.rows.iter().skip(h.first).take(l.n).enumerate() {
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
        cell([10., y, w - 20., 42.], "", 12., white, bg, false)?;
        let tint = match row.go {
            Go::Work(Work::Switch(k, _)) => f.book.space(k).0.tint(),
            _ => None,
        }
        .unwrap_or(0xb7c2ff);
        cell(
            [14., y + 5., 34., 32.],
            row.icon,
            16.,
            if row.confirm() { 0xff9d9d } else { tint },
            0,
            true,
        )?;
        cell(
            [50., y + 3., w - 92., 19.],
            &row.title,
            14.,
            white,
            0,
            false,
        )?;
        cell(
            [50., y + 22., w - 68., 17.],
            &row.detail,
            11.,
            if selected { 0xd5dcff } else { muted },
            0,
            false,
        )?;
        if selected {
            cell([w - 40., y + 3., 25., 20.], "↵", 14., 0xc3ceff, 0, true)?;
        }
    }
    cell(
        [12., l.h - 34., w - 152., 28.],
        if h.armed.is_some() { &t[144] } else { &t[145] },
        11.,
        muted,
        0,
        false,
    )?;
    cell(
        [w - 135., l.h - 34., 66., 28.],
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
    for (x, g) in [(w - 68., "‹"), (w - 36., "›")] {
        cell([x, l.h - 33., 27., 25.], g, 17., white, 0x343741, true)?;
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
        "spaces" => 1,
        "commands" | "import" => 2,
        "recent" => 3,
        _ => 0,
    };
    open(b, f, page);
    assert!(active());
    let l = Layout::new(f.panel.viewport, height);
    match scene {
        "search" => {
            key(b, f, 0, "диз");
            key(b, f, 40, "");
        }
        "empty" => key(b, f, 0, "xyz123"),
        "import" => key(b, f, 13, ""),
        "commands" => key(b, f, 40, ""),
        "spaces" => key(b, f, 40, ""),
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
        assert_eq!(rows(&f, 0, "диз")[0].title, "#дизайн-интерфейса");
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
    fn confirmation_requires_repeating_one_action() {
        let f = super::super::visual::fixture(640, "ru");
        let mut h = Hub::new(&f, 1);
        h.key(&f, 0, "удалить", 5);
        assert_eq!(h.choose(), None);
        h.step(1, 5);
        assert_eq!(h.choose(), None);
        assert!(matches!(h.choose(), Some(Go::Work(Work::Remove(2)))));
    }
}
