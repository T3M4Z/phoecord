//! Window-local group draft. The worker accepts only one validated edit at Save.
//! Hit testing and GPUI consume the same rectangles. No pointer or file path is persisted.
use super::{Bridge, Input, Message, Snapshot, draw, popup::Mouse};
use crate::hooks::{
    abi::Memory,
    element::{Block, Builders, Child, Placement, intern},
    style::{Align, Direction, Hsla, Justify, Length, Style},
};
use crate::ui::channel_tabs::{COLORS, Group, SYMBOLS, valid_name};
use std::sync::{
    Mutex,
    atomic::{AtomicU64, Ordering},
};

mod designer;
mod studio;
use designer::{Design, Tool};
const W: f32 = 398.;
const H: f32 = 430.;
const TILE: u32 = 0x303237;
const ACCENT: u32 = 0x4752c4;
static DRAFT: Mutex<Option<Draft>> = Mutex::new(None);
static NEXT: AtomicU64 = AtomicU64::new(1);
#[derive(Clone)]
struct Draft {
    initial: Group,
    personal: Option<super::session::Target>,
    design: Option<Design>,
    search: String,
    token: u64,
    rev: u64,
    index: u8,
    group: Group,
    gallery: Vec<Vec<u32>>,
    library: bool,
    confirm: Option<Op>,
    undo: Vec<Art>,
    redo: Vec<Art>,
    recorded: bool,
    error: bool,
    busy: bool,
    hits: Vec<([f32; 4], Op)>,
    stroke: Option<(usize, bool)>,
    pressed: Option<Op>,
    hover: Option<Op>,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Op {
    Panel(studio::Edit),
    Tool(Tool),
    Field(u8),
    Color(Option<u32>),
    Icon(u8),
    Pixel(usize),
    Undo,
    Redo,
    Clear,
    Keep,
    Library,
    Load(usize),
    Delete,
    SaveLibrary,
    Import,
    Save,
    Cancel,
}
fn state() -> std::sync::MutexGuard<'static, Option<Draft>> {
    DRAFT.lock().unwrap_or_else(|e| e.into_inner())
}
pub(super) fn active() -> bool {
    state().is_some()
}
pub(super) fn cancel(bridge: &Bridge) {
    state().take();
    bridge.dirty.store(true, Ordering::Release);
}
pub(super) fn open(bridge: &Bridge, f: &Snapshot, index: u8) {
    if let Some(g) = f.book.groups.get(index as usize) {
        begin(bridge, f, index, g.clone(), None);
    }
}
pub(super) fn personal(bridge: &Bridge, f: &Snapshot, target: super::session::Target) {
    use super::session::Target;
    if f.panel.private {
        return;
    }
    let mut g = match target {
        Target::Chat(r) => f.book.look(r).cloned().unwrap_or_default(),
        Target::Space(i) | Target::ToFolder(i) if i <= f.book.others.len() => {
            f.book.space(i).0.clone()
        }
        Target::Space(_) | Target::ToFolder(_) => return,
        Target::FromFolder(i) => {
            let Some(folder) = f.book.groups.get(i as usize) else {
                return;
            };
            let mut style = folder.clone();
            style.members.clear();
            style.uid = 0;
            style
        }
        Target::New(true) => f.book.desk.clone(),
        Target::New(false) => Group::default(),
    };
    match target {
        Target::Space(i) | Target::ToFolder(i) if g.name.is_empty() => {
            g.name = super::hub::space(f, i)
        }
        Target::New(_) => g.name = format!("{} {}", f.panel.menu[126], f.book.others.len() + 2),
        _ => {}
    }
    begin(bridge, f, 0, g, None);
    if let Some(d) = state().as_mut() {
        d.personal = Some(target);
        d.layout();
    }
}
pub(super) fn customize(bridge: &Bridge, f: &Snapshot) {
    if f.panel.private {
        return;
    }
    let mut m = Design::new(f);
    m.studio = Some(studio::Studio::new(f));
    begin(bridge, f, 0, Group::default(), Some(m));
}
pub(super) fn design(bridge: &Bridge, f: &Snapshot) {
    begin(bridge, f, 0, Group::default(), Some(Design::new(f)));
}
fn begin(bridge: &Bridge, f: &Snapshot, index: u8, group: Group, design: Option<Design>) {
    if !f.panel.private {
        let mut draft = Draft {
            personal: None,
            initial: group.clone(),
            design,
            search: String::new(),
            token: NEXT.fetch_add(1, Ordering::Relaxed),
            rev: f.revision,
            index,
            group,
            gallery: f.book.gallery.clone(),
            library: false,
            confirm: None,
            undo: vec![],
            redo: vec![],
            recorded: false,
            error: false,
            busy: false,
            hits: vec![],
            stroke: None,
            pressed: None,
            hover: None,
        };
        if draft.design.is_some() {
            draft.resize(f, window_height());
        } else {
            draft.layout();
        }
        *state() = Some(draft);
        bridge.trace(if state().as_ref().is_some_and(|d| d.design.is_some()) {
            "channel tabs: menu editor opened"
        } else {
            "channel tabs: group editor opened"
        });
        bridge.dirty.store(true, Ordering::Release);
    }
}

fn rgb(s: &str) -> Option<u32> {
    let s = s.trim();
    let hex = s.strip_prefix('#').unwrap_or(s);
    if hex.len() == 6 && hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return u32::from_str_radix(hex, 16).ok();
    }
    let mut parts = s.split(',').map(|v| v.trim().parse::<u8>().ok());
    let result = u32::from_be_bytes([0, parts.next()??, parts.next()??, parts.next()??]);
    parts.next().is_none().then_some(result)
}

pub(super) fn field(bridge: &Bridge, rev: u64, key: u8, value: &str) {
    if let Some(d) = state().as_mut()
        && d.rev == rev
    {
        if let Some(m) = &mut d.design {
            if matches!(key, 3..=5)
                && valid_name(value.trim())
                && (key != 5 || value.trim().chars().count() <= 24)
            {
                m.checkpoint();
                let row = m.current();
                if key == 5 {
                    row.nested = true;
                    row.branch = value.trim().into();
                } else if key == 3 {
                    row.title = value.trim().into();
                } else {
                    row.note = Some(value.trim().into());
                }
                m.dirty = true;
                d.layout();
                bridge.dirty.store(true, Ordering::Release);
            }
            return;
        }
        d.error = match key {
            0 if valid_name(value.trim()) => {
                d.group.name = value.trim().to_owned();
                false
            }
            1 if let Some(c) = rgb(value) => {
                d.color(Some(c));
                false
            }
            2 if value.len() <= 32 => {
                d.search = value.trim().to_ascii_lowercase();
                d.layout();
                false
            }
            _ => true,
        };
        bridge.dirty.store(true, Ordering::Release);
    }
}

fn form(bridge: &Bridge, f: &Snapshot, key: u8) {
    use phoecord_core::{Modal, ModalButton};
    use phoecord_transport::modal::ModalSink;
    let t = &f.panel.menu;
    let personal = state().as_ref().is_some_and(|d| d.personal.is_some());
    let label = match key {
        0 if personal => &t[150],
        0 => &t[20],
        1 => "#RRGGBB / R, G, B",
        3 => &t[103],
        4 => &t[90],
        5 => &t[153],
        _ => "Star, User, Link, Image…",
    };
    let m = Modal::new(
        format!("style_{}_{key}", f.revision),
        t[if key > 2 {
            84
        } else if personal {
            150
        } else {
            47
        }]
        .clone(),
    )
    .field("name", label.to_owned())
    .button(ModalButton::new("save", t[21].clone()))
    .button(ModalButton::new("cancel", t[22].clone()));
    if crate::ui::modal::SharedSink.open("channel_tabs", m).is_ok() {
        bridge.form_pending.store(true, Ordering::Release);
    }
}

const MAX: usize = 2 * 1024 * 1024;
fn thumbnail(bytes: &[u8]) -> Option<Vec<u32>> {
    use image::{ImageFormat, ImageReader, Limits, RgbaImage};
    if bytes.len() > MAX {
        return None;
    }
    let mut reader = ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    if !matches!(reader.format()?, ImageFormat::Png | ImageFormat::Jpeg) {
        return None;
    }
    let mut limits = Limits::default();
    limits.max_image_width = Some(2048);
    limits.max_image_height = Some(2048);
    limits.max_alloc = Some(32 * 1024 * 1024);
    reader.limits(limits);
    let pic = reader
        .decode()
        .ok()?
        .resize(10, 10, image::imageops::FilterType::Triangle)
        .into_rgba8();
    let mut out = RgbaImage::new(10, 10);
    image::imageops::overlay(
        &mut out,
        &pic,
        ((10 - pic.width()) / 2).into(),
        ((10 - pic.height()) / 2).into(),
    );
    Some(out.pixels().map(|p| u32::from_be_bytes(p.0)).collect())
}

#[cfg(windows)]
fn read_icon(path: &std::path::Path) -> Option<Vec<u32>> {
    use std::{
        io::Read,
        path::{Component, Prefix},
    };
    let Some(Component::Prefix(prefix)) = path.components().next() else {
        return None;
    };
    let Prefix::Disk(letter) = prefix.kind() else {
        return None;
    };
    let root = [letter as u16, 58, 92, 0];
    // SAFETY: terminated drive root. Reject network drives and device/UNC paths.
    if !path.is_absolute()
        || !matches!(
            unsafe { windows_sys::Win32::Storage::FileSystem::GetDriveTypeW(root.as_ptr()) },
            2 | 3
        )
    {
        return None;
    }
    let file = std::fs::File::open(path).ok()?;
    let info = file.metadata().ok()?;
    if !info.is_file() || info.len() > MAX as u64 {
        return None;
    }
    let mut buf = Vec::new();
    file.take(MAX as u64 + 1).read_to_end(&mut buf).ok()?;
    thumbnail(&buf)
}

fn import(token: u64) {
    #[cfg(windows)]
    if std::thread::Builder::new()
        .name("channel-tabs-icon".into())
        .spawn(move || {
            let result =
                crate::ui::file_dialog::open("ChannelTabs", ("PNG / JPEG", "*.png;*.jpg;*.jpeg"))
                    .map(|p| read_icon(&p));
            finish(token, result);
        })
        .is_ok()
    {
        return;
    }
    finish(token, Some(None));
}
fn finish(token: u64, result: Option<Option<Vec<u32>>>) {
    if let Some(d) = state().as_mut()
        && d.token == token
    {
        d.busy = false;
        if let Some(pic) = result {
            if let Some(pixels) = pic {
                d.checkpoint();
                d.group.pixels = pixels;
                d.group.icon = 0;
            } else {
                d.error = true;
            }
        }
        if let Some(b) = super::BRIDGE.get() {
            b.dirty.store(true, Ordering::Release);
        }
    }
}

struct Tile {
    rect: [f32; 4],
    op: Op,
    text: String,
    bg: u32,
}
pub(super) fn window_height() -> f32 {
    #[cfg(windows)]
    let height = super::pointer::height();
    #[cfg(not(windows))]
    let height = 540.;
    height
}
pub(super) fn origin(f: &Snapshot, height: f32) -> (f32, f32) {
    (
        ((f.panel.viewport as f32 - W) * 0.5).max(0.).floor(),
        ((height - H) * 0.5).max(0.).floor(),
    )
}

// Interpolate along the longer axis. At most ten samples per mouse message.
fn line(pixels: &mut [u32], a: usize, b: usize, color: u32) {
    let n = (a % 10)
        .abs_diff(b % 10)
        .max((a / 10).abs_diff(b / 10))
        .max(1);
    for k in 0..=n {
        let mix = |x, y| (x * (n - k) + y * k + n / 2) / n;
        pixels[mix(a / 10, b / 10) * 10 + mix(a % 10, b % 10)] = color;
    }
}
#[cfg(windows)]
pub(super) fn stop() {
    if let Some(d) = state().as_mut() {
        d.stroke = None;
        d.pressed = None;
    }
}
#[cfg(windows)]
pub(super) fn drawing() -> bool {
    state().as_ref().is_some_and(|d| {
        d.stroke.is_some()
            || matches!(
                d.pressed,
                Some(Op::Tool(designer::Tool::Row(_)) | Op::Panel(studio::Edit::Row(_)))
            )
    })
}
type Art = (u8, Vec<u32>);
#[cfg(windows)]
pub(super) fn editing() -> bool {
    state()
        .as_ref()
        .and_then(|d| d.design.as_ref())
        .is_some_and(|m| m.typing.is_some())
}
#[cfg(any(windows, test))]
pub(super) fn input(bridge: &Bridge, f: &Snapshot, key: u8, mods: u8, text: &str) {
    if let Some(d) = state().as_mut()
        && d.rev == f.revision
        && !f.panel.private
        && let Some(m) = &mut d.design
    {
        m.input(key, mods, text);
        if m.typing.is_none() {
            d.layout();
        }
        bridge.dirty.store(true, Ordering::Release);
    }
}
pub(super) fn shortcut(bridge: &Bridge, f: &Snapshot, key: u8, mods: u8) {
    let mut guard = state();
    let Some(d) = guard.as_mut() else { return };
    if d.rev != f.revision || f.panel.private {
        *guard = None;
        return;
    }
    match (key, mods) {
        (27, _) => {
            d.stroke = None;
            d.pressed = None;
            if !d.warn(f, Op::Cancel) {
                *guard = None;
            }
        }
        (b'Z', 1 | 3) | (b'Y', 1) if !d.busy && d.stroke.is_none() => {
            if let Some(m) = &mut d.design {
                m.history(key == b'Y' || mods == 3);
                d.confirm = None;
                d.pressed = None;
                d.layout();
            } else {
                d.history(bridge, key == b'Y' || mods == 3)
            }
        }
        _ => return,
    }
    bridge.dirty.store(true, Ordering::Release);
}
impl Draft {
    fn art(&self) -> Art {
        (self.group.icon, self.group.pixels.clone())
    }
    fn checkpoint(&mut self) {
        if self.undo.len() == 32 {
            self.undo.remove(0);
        }
        self.undo.push(self.art());
        self.redo.clear();
        self.confirm = None;
    }
    fn history(&mut self, bridge: &Bridge, redo: bool) {
        self.confirm = None;
        let old = self.art();
        let (src, dst) = if redo {
            (&mut self.redo, &mut self.undo)
        } else {
            (&mut self.undo, &mut self.redo)
        };
        if let Some((icon, pixels)) = src.pop() {
            dst.push(old);
            self.group.icon = icon;
            self.group.pixels = pixels;
            bridge.trace(if redo {
                "channel tabs: art redo"
            } else {
                "channel tabs: art undo"
            });
        }
    }
    fn warn(&mut self, f: &Snapshot, op: Op) -> bool {
        let dirty = self
            .design
            .as_ref()
            .map_or_else(|| self.initial != self.group, |m| m.dirty);
        let required = match op {
            Op::Tool(Tool::Reset) => self.design.as_ref().is_some_and(|m| m.customized()),
            Op::Cancel => dirty || self.gallery != f.book.gallery,
            Op::SaveLibrary => dirty,
            Op::Delete => true,
            Op::Clear => self.group.icon != 0 || !self.group.pixels.is_empty(),
            _ => false,
        };
        if self.confirm.take() != Some(op) && required {
            self.confirm = Some(op);
            true
        } else {
            false
        }
    }

    fn resize(&mut self, f: &Snapshot, height: f32) -> (f32, f32) {
        let Some(m) = self.design.as_mut() else {
            return origin(f, height);
        };
        let width = f.panel.viewport as f32;
        let w = (width - 16.).clamp(348., 940.);
        let h = (height - 16.).clamp(432., if m.studio.is_some() { 582. } else { 550. });
        if m.w != w || m.h != h {
            m.w = w;
            m.h = h;
            self.hover = None;
            self.pressed = None;
            self.layout();
        }
        (
            ((width - w) * 0.5).max(0.).floor(),
            ((height - h) * 0.5).max(0.).floor(),
        )
    }
    fn layout(&mut self) {
        if let Some(m) = &mut self.design {
            m.refresh();
        }
        // Text does not affect geometry. Cache hit rectangles for mouse moves.
        let empty = vec![String::new(); crate::ui::channel_tabs::bar::MENU_KEYS.len()];
        self.hits = self
            .tiles(&empty)
            .into_iter()
            .filter(|v| !matches!(v.op, Op::Tool(Tool::Info | Tool::Heading)))
            .map(|v| (v.rect, v.op))
            .collect();
    }
    fn color(&mut self, c: Option<u32>) {
        self.group.rgb = c;
        self.group.color = 0;
    }
    fn tiles(&self, t: &[String]) -> Vec<Tile> {
        if let Some(m) = &self.design {
            return m.tiles(t, self);
        }
        use Op::*;
        let mut out = Vec::new();
        let mut push = |rect, op, text: &str, bg| {
            out.push(Tile {
                rect,
                op,
                text: text.into(),
                bg,
            })
        };
        let color = self.group.tint().unwrap_or(0xdbdee1);
        push(
            [14., 12., 370., 32.],
            Field(0),
            &format!(
                "{}   ✎",
                draw::clipped(
                    if self.group.name.is_empty() {
                        &t[150]
                    } else {
                        &self.group.name
                    },
                    286.,
                    14.
                )
            ),
            TILE,
        );
        for (i, c) in COLORS.iter().copied().enumerate() {
            push([14. + i as f32 * 28., 54., 24., 24.], Color(Some(c)), "", c);
        }
        push(
            [186., 54., 96., 24.],
            Field(1),
            &format!("#{color:06X}"),
            TILE,
        );
        push([288., 54., 96., 24.], Color(None), &t[115], TILE);
        // Hue columns, lightness rows and a neutral column.
        for row in 0..5 {
            for col in 0..19 {
                let k = (col % 3) * 85;
                let base = match col / 3 {
                    0 => [255, k, 0],
                    1 => [255 - k, 255, 0],
                    2 => [0, 255, k],
                    3 => [0, 255 - k, 255],
                    4 => [k, 0, 255],
                    5 => [255, 0, 255 - k],
                    _ => [255; 3],
                };
                let c = base.into_iter().fold(0u32, |c, n: u32| {
                    (c << 8)
                        | if col == 18 {
                            255 - row * 255 / 4
                        } else if row < 2 {
                            n + (255 - n) * (2 - row) / 3
                        } else {
                            n * (5 - row) / 3
                        }
                });
                push(
                    [14. + col as f32 * 19.5, 86. + row as f32 * 13., 19.5, 13.],
                    Color(Some(c)),
                    "",
                    c,
                );
            }
        }
        let query = draw::clipped(&self.search, 82., 12.);
        push(
            [14., 162., 94., 24.],
            Field(2),
            if self.search.is_empty() {
                &t[116]
            } else {
                &query
            },
            TILE,
        );
        push(
            [112., 162., 118., 24.],
            Library,
            if self.library { &t[117] } else { &t[67] },
            if self.library { ACCENT } else { TILE },
        );
        push(
            [238., 162., 146., 24.],
            Import,
            if self.busy { "…" } else { &t[49] },
            TILE,
        );
        if self.library {
            for (i, pic) in self.gallery.iter().enumerate() {
                push(
                    [
                        14. + (i % 4) as f32 * 54.,
                        192. + (i / 4) as f32 * 28.,
                        50.,
                        25.,
                    ],
                    Load(i),
                    "",
                    if &self.group.pixels == pic {
                        ACCENT
                    } else {
                        TILE
                    },
                );
            }
            if !self.gallery.is_empty() {
                push(
                    [14., 306., 75., 30.],
                    Delete,
                    if self.confirm == Some(Delete) {
                        &t[66]
                    } else {
                        &t[75]
                    },
                    if self.confirm == Some(Delete) {
                        0x913540
                    } else {
                        TILE
                    },
                );
            }
            if self.personal.is_none() {
                push(
                    [93., 306., 137., 30.],
                    SaveLibrary,
                    if self.confirm == Some(SaveLibrary) {
                        &t[66]
                    } else {
                        &t[76]
                    },
                    TILE,
                );
            }
        } else {
            for (pos, (i, _)) in SYMBOLS
                .iter()
                .enumerate()
                .filter(|(_, v)| {
                    v.0[6..v.0.len() - 4]
                        .to_ascii_lowercase()
                        .contains(&self.search)
                })
                .enumerate()
            {
                let icon = i as u8 + 1;
                push(
                    [
                        14. + (pos % 6) as f32 * 36.,
                        192. + (pos / 6) as f32 * 36.,
                        33.,
                        33.,
                    ],
                    Icon(icon),
                    "",
                    if self.group.icon == icon {
                        ACCENT
                    } else {
                        TILE
                    },
                );
            }
        }
        for i in 0..100 {
            let p = self.group.pixels.get(i).copied().unwrap_or(0);
            let c = if p & 255 == 0 {
                if (i + i / 10) % 2 == 0 {
                    0x34363c
                } else {
                    0x44464b
                }
            } else {
                p >> 8
            };
            push(
                [
                    240. + (i % 10) as f32 * 14.4,
                    192. + (i / 10) as f32 * 14.4,
                    13.6,
                    13.6,
                ],
                Pixel(i),
                "",
                c,
            );
        }
        push([14., 346., 105., 28.], Undo, &format!("↶  {}", t[70]), TILE);
        push(
            [123., 346., 107., 28.],
            Redo,
            &format!("↷  {}", t[71]),
            TILE,
        );
        push(
            [238., 346., 146., 28.],
            Clear,
            if self.confirm == Some(Clear) {
                &t[66]
            } else {
                &t[65]
            },
            if self.confirm == Some(Clear) {
                0x873840
            } else {
                TILE
            },
        );
        let creation = match self.personal {
            Some(super::session::Target::FromFolder(_)) => Some(159),
            Some(super::session::Target::ToFolder(_)) => Some(166),
            _ => None,
        };
        let extra = if creation.is_some() { 36. } else { 0. };
        push(
            [14., 386., 105. + extra, 30.],
            Save,
            &t[creation.unwrap_or(21)],
            ACCENT,
        );
        push(
            [123. + extra, 386., 107. - extra * 0.5, 30.],
            Cancel,
            if self.confirm == Some(Cancel) {
                &t[66]
            } else {
                &t[22]
            },
            TILE,
        );
        push(
            [238. + extra * 0.5, 386., 146. - extra * 0.5, 30.],
            Keep,
            if self.gallery.contains(&self.group.pixels) {
                "✓"
            } else {
                &t[68]
            },
            TILE,
        );
        out
    }
}

pub(super) fn event(bridge: &Bridge, f: &Snapshot, x: f32, y: f32, mouse: Mouse) -> bool {
    use Op::*;
    let mut guard = state();
    let Some(d) = guard.as_mut() else {
        return false;
    };
    if d.rev != f.revision || f.panel.private {
        *guard = None;
        return false;
    }
    let (left, top) = d.resize(f, window_height());
    let (x, y) = (x - left, y - top);
    let (over, id) = d.design.as_mut().map(|m| m.focus(x, y)).unwrap_or_default();
    let hit = if over {
        Some(Op::Tool(designer::Tool::Example(id.unwrap_or(255))))
    } else {
        d.hits.iter().find_map(|&([a, b, w, h], op)| {
            (x >= a && x < a + w && y >= b && y < b + h).then_some(op)
        })
    };
    // Include the visual gutters in the grid hit test.
    let cell = if d.design.is_none() && (240.0..384.0).contains(&x) && (192.0..336.0).contains(&y) {
        Some((((y - 192.) / 14.4) as usize).min(9) * 10 + (((x - 240.) / 14.4) as usize).min(9))
    } else {
        None
    };
    if !d.busy
        && let Some(i) = cell
        && matches!(mouse, Mouse::Down | Mouse::Right)
    {
        d.pressed = None;
        d.confirm = None;
        d.recorded = false;
        d.error = false;
        d.stroke = Some((i, mouse == Mouse::Right));
        bridge.trace("channel tabs: brush started");
    }
    if let Some((from, right)) = d.stroke {
        if let Some(i) = cell {
            let color = if right {
                0
            } else {
                (d.group.tint().unwrap_or(0xdbdee1) << 8) | 255
            };
            if (color != 0 || !d.group.pixels.is_empty())
                && (from != i || d.group.pixels.get(i) != Some(&color))
            {
                let mut next = d.group.pixels.clone();
                next.resize(100, 0);
                line(&mut next, from, i, color);
                if next.iter().all(|p| *p == 0) {
                    next.clear();
                }
                if next != d.group.pixels {
                    if !d.recorded {
                        d.checkpoint();
                        d.recorded = true;
                    }
                    d.group.icon = 0;
                    d.group.pixels = next;
                }
                bridge.dirty.store(true, Ordering::Release);
            }
            d.stroke = Some((i, right));
        }
        if mouse == Mouse::Up {
            d.stroke = None;
        }
        return true;
    }
    if mouse == Mouse::Move {
        if d.hover != hit || over {
            d.hover = hit;
            bridge.dirty.store(true, Ordering::Release);
        }
        return true;
    }
    if mouse == Mouse::Down {
        if let Some(m) = &mut d.design
            && m.typing.is_some()
        {
            m.commit();
            d.layout();
        }
        d.pressed = hit;
        if d.design.is_some() {
            bridge.dirty.store(true, Ordering::Release);
        }
        return true;
    }
    if mouse == Mouse::Up
        && let Some(m) = &mut d.design
        && let Some(s) = &mut m.studio
        && let Some(Panel(studio::Edit::Row(i))) = d.pressed
    {
        d.pressed = None;
        if let Some(Panel(studio::Edit::Row(j))) = hit
            && i != j
        {
            s.reorder(i, j);
            m.dirty = true;
            d.confirm = None;
            d.layout();
        }
        bridge.dirty.store(true, Ordering::Release);
        return true;
    }
    if mouse == Mouse::Up
        && let Some(design) = &mut d.design
        && let Some(Op::Tool(designer::Tool::Row(a))) = d.pressed
    {
        d.pressed = None;
        if let Some(Op::Tool(designer::Tool::Row(b))) = hit {
            design.reorder(a, b);
            d.confirm = None;
            d.layout();
        } else if let Some(Op::Tool(designer::Tool::Example(id))) = hit {
            design.place_by_example(a, id);
            d.confirm = None;
            d.layout();
        }
        bridge.dirty.store(true, Ordering::Release);
        return true;
    }
    if mouse != Mouse::Up || d.pressed.take() != hit {
        return true;
    }
    let Some(op) = hit else { return true };
    if d.busy && op != Cancel {
        return true;
    }
    d.error = false;
    bridge.dirty.store(true, Ordering::Release);
    if op == Delete && !d.gallery.contains(&d.group.pixels) {
        return true;
    }
    if d.warn(f, op) {
        return true;
    }
    match op {
        Cancel => *guard = None,
        Panel(edit) => {
            if let Some(m) = &mut d.design
                && let Some(s) = &mut m.studio
            {
                s.change(edit);
                m.dirty |= !matches!(edit, studio::Edit::Scope(_) | studio::Edit::Page(_));
                d.layout();
            }
        }
        Tool(action) => {
            if let Some(m) = &mut d.design {
                d.hover = None;
                m.change(action);
                d.layout();
            }
        }
        Save if d.design.is_some() => {
            if let Some(m) = &d.design
                && bridge
                    .tx
                    .try_send(Message::Action(
                        f.revision,
                        match &m.studio {
                            Some(s) => Input::Customize(Box::new(s.settings.clone())),
                            None => Input::Menus(m.saved()),
                        },
                    ))
                    .is_ok()
            {
                *guard = None;
            }
        }
        Save if d.personal.is_some() => {
            if bridge
                .tx
                .try_send(Message::Action(
                    f.revision,
                    Input::Personal(d.personal.unwrap(), d.group.clone(), d.gallery.clone()),
                ))
                .is_ok()
            {
                *guard = None;
            } else {
                d.error = true;
            }
        }
        Save | SaveLibrary if !d.busy => {
            let group = if op == SaveLibrary {
                f.book.groups[d.index as usize].clone()
            } else {
                d.group.clone()
            };
            if bridge
                .tx
                .try_send(Message::Action(
                    f.revision,
                    Input::Style(d.index, group, d.gallery.clone()),
                ))
                .is_ok()
            {
                *guard = None;
            } else {
                d.error = true;
            }
        }
        Color(c) => d.color(c),
        Icon(i) => {
            if d.group.icon != i {
                d.checkpoint();
            }
            d.group.icon = i;
            d.group.pixels.clear();
            d.search.clear();
            d.layout();
        }
        Pixel(_) => {}
        Clear => {
            if d.group.icon != 0 || !d.group.pixels.is_empty() {
                d.checkpoint();
                d.group.icon = 0;
                d.group.pixels.clear();
            }
        }
        Undo | Redo => d.history(bridge, op == Redo),
        Library => {
            d.library = !d.library;
            d.layout();
        }
        Keep => {
            if d.group.pixels.is_empty() {
                return true;
            }
            if !d.gallery.contains(&d.group.pixels) {
                if d.gallery.len() == crate::ui::channel_tabs::GALLERY {
                    d.error = true;
                } else {
                    d.gallery.push(d.group.pixels.clone());
                }
            }
            d.library = true;
            d.layout();
        }
        Delete => {
            if let Some(i) = d.gallery.iter().position(|p| p == &d.group.pixels) {
                d.gallery.remove(i);
            }
            d.layout();
        }
        Load(i) => {
            if d.group.pixels != d.gallery[i] {
                d.checkpoint();
                d.group.pixels = d.gallery[i].clone();
                d.group.icon = 0;
            }
        }
        Import if !d.busy => {
            d.busy = true;
            let token = d.token;
            drop(guard);
            import(token);
        }
        Field(key) if key >= 3 && d.design.is_some() => {
            if let Some(m) = &mut d.design {
                m.begin_text(key);
            }
        }
        Field(key) => {
            if key == 2 {
                d.library = false;
                d.layout();
            }
            drop(guard);
            form(bridge, f, key);
        }
        _ => {}
    }
    true
}

// SAFETY: same render and checked builders as the strip. No element survives the frame.
unsafe fn layer(builders: &Builders, d: &Draft, t: &[String]) -> Option<Child> {
    let mut children = vec![];
    for tile in d.tiles(t) {
        let [x, y, w, h] = tile.rect;
        if let Some(m) = &d.design {
            let (style, text) = m.style(d, &tile);
            let mut parts = vec![];
            if matches!(tile.op, Op::Field(_)) && m.typing.is_some() {
                // Keep transient prefixes out of the permanent host string pool.
                for c in text.chars() {
                    parts.push(Child::Text(intern(&c.to_string())?));
                }
            } else if let Op::Tool(Tool::Symbol(k @ 1..)) = tile.op {
                let (path, symbol) = SYMBOLS[k as usize - 1];
                // SAFETY: static symbol, current frame only.
                parts.push(
                    unsafe { builders.icon(path, 14., 0xe9ebf5) }.unwrap_or(Child::Text(symbol)),
                );
            } else if !text.is_empty() {
                parts.push(Child::Text(intern(&text)?));
            }
            // SAFETY: one fresh block per draft tile.
            children.push(unsafe {
                draw::make(
                    builders,
                    Block {
                        style,
                        children: &parts,
                        ..Default::default()
                    },
                )
            }?);
            continue;
        }
        let mut content = vec![];
        let preview = tile.op == Op::Field(0);
        let fg = if preview {
            d.group.tint().unwrap_or(0xdbdee1)
        } else {
            0xf2f3f5
        };
        let icon = match tile.op {
            Op::Icon(i) => i,
            Op::Field(0) => d.group.icon,
            _ => 0,
        };
        if let Op::Load(i) = tile.op {
            // SAFETY: validated personal thumbnails share the group artwork format.
            content.push(unsafe { draw::artwork(builders, &d.gallery[i]) }?);
        } else if preview && !d.group.pixels.is_empty() {
            // SAFETY: only the draft's bounded RGBA grid.
            content.push(unsafe { draw::artwork(builders, &d.group.pixels) }?);
        } else if let Some((path, fallback)) =
            icon.checked_sub(1).and_then(|i| SYMBOLS.get(i as usize))
        {
            // SAFETY: only bundled icon paths.
            content.push(unsafe { builders.icon(path, 16., fg) }.unwrap_or(Child::Text(fallback)));
        }
        let warning = match d.confirm {
            Some(Op::Cancel) => Some(69),
            Some(Op::Delete) => Some(73),
            Some(Op::SaveLibrary) => Some(77),
            _ if d.error => Some(
                if d.library && d.gallery.len() == crate::ui::channel_tabs::GALLERY {
                    72
                } else {
                    51
                },
            ),
            _ => None,
        };
        if preview && let Some(idx) = warning {
            content.push(Child::Text(intern(&t[idx])?));
        } else if !tile.text.is_empty() {
            content.push(Child::Text(intern(&tile.text)?));
        }
        let swatch = matches!(tile.op, Op::Pixel(_) | Op::Color(Some(_)));
        let hover =
            d.hover == Some(tile.op) && !matches!(tile.op, Op::Tool(designer::Tool::Row(_)));
        let style = Style {
            inset: Some([Some(y), None, None, Some(x)]),
            width: Some(Length::Px(w)),
            height: Some(Length::Px(h)),
            align: Some(Align::Center),
            justify: Some(Justify::Center),
            flex: Some(Direction::Row),
            gap: Some(6.),
            text_size: Some(if preview { 14. } else { 12. }),
            text_color: Some(Hsla::rgb(
                if preview && warning.is_some() {
                    0xff8888
                } else if (tile.op == Op::Delete && !d.gallery.contains(&d.group.pixels))
                    || (tile.op == Op::Undo && d.undo.is_empty())
                    || (tile.op == Op::Redo && d.redo.is_empty())
                    || (tile.op == Op::Keep && d.group.pixels.is_empty())
                    || (tile.op == Op::Clear && d.group.pixels.is_empty() && d.group.icon == 0)
                {
                    0x93969e
                } else {
                    fg
                },
                1.,
            )),
            radius: Some(if swatch { 1. } else { 5. }),
            clip: true,
            pointer: true,
            background: Some(Hsla::rgb(
                if hover && !swatch { 0x515566 } else { tile.bg },
                if hover && swatch { 0.58 } else { 1. },
            )),
            ..Style::default()
        };
        // SAFETY: consume only fresh children.
        children.push(unsafe {
            draw::make(
                builders,
                Block {
                    style,
                    children: &content,
                    ..Block::default()
                },
            )
        }?);
    }
    let (w, h) = if let Some(m) = &d.design {
        // SAFETY: render with current frame's builders only.
        unsafe { m.overlay(builders, d.hover, &mut children) }?;
        (m.w, m.h)
    } else {
        (W, H)
    };
    let style = Style {
        width: Some(Length::Px(w)),
        height: Some(Length::Px(h)),
        background: Some(Hsla::rgb(0x1e1f22, 1.)),
        clip: true,
        radius: Some(10.),
        blocks_hits: true,
        ..Style::default()
    };
    // SAFETY: all tiles belong to this frame.
    unsafe {
        draw::make(
            builders,
            Block {
                style,
                children: &children,
                ..Block::default()
            },
        )
    }
}

pub(super) unsafe fn paint(
    bridge: &Bridge,
    builders: &Builders,
    memory: &dyn Memory,
    out: usize,
    f: &Snapshot,
) {
    let mut guard = state();
    let Some(current) = guard.as_mut() else {
        return;
    };
    let (right, top) = current.resize(f, window_height());
    let d = current.clone();
    drop(guard);
    if d.rev != f.revision || f.panel.private {
        cancel(bridge);
        return;
    }
    if crate::ui::modal::shared()
        .try_lock()
        .map_or(true, |m| m.is_open())
    {
        return;
    }

    let at = Placement {
        top,
        right,
        from_bottom: false,
        from_left: true,
    };
    // SAFETY: the just-built layer is attached once to this frame's validated root.
    if !unsafe {
        layer(builders, &d, &f.panel.menu)
            .is_some_and(|child| matches!(builders.overlay(memory, out, &[child], at), Ok(true)))
    } {
        cancel(bridge);
        bridge.trace("channel tabs: editor paint refused");
    }
}

#[cfg(test)]
pub(super) fn sample(b: &Bridge, f: &Snapshot, kind: &str, height: f32) {
    if matches!(kind, "studio" | "arrange" | "global") {
        customize(b, f);
    } else if kind == "copy" {
        personal(b, f, super::session::Target::FromFolder(0));
    } else if kind == "personal" {
        personal(b, f, super::session::Target::Space(f.book.current));
    } else if kind == "channel" {
        personal(b, f, super::session::Target::Chat(f.book.tabs[2].route));
    } else if matches!(kind, "art" | "gallery") {
        open(b, f, 0);
    } else {
        design(b, f);
    }
    if kind == "typing" {
        state()
            .as_mut()
            .unwrap()
            .design
            .as_mut()
            .unwrap()
            .begin_text(3);
        input(b, f, 65, 0, "Создать копию");
    }
    if kind == "branch" {
        state()
            .as_mut()
            .unwrap()
            .design
            .as_mut()
            .unwrap()
            .begin_text(5);
        input(b, f, 65, 0, "Организация");
        input(b, f, 13, 0, "");
    }
    let mut d = state().take().unwrap();
    if kind == "gallery" {
        d.library = true;
        for i in 0..16 {
            d.gallery.push(
                (0..100)
                    .map(|n| if (n + i) % 7 < 3 { 0x93afffff } else { 0 })
                    .collect(),
            );
        }
        d.group.pixels = d.gallery[2].clone();
        d.group.icon = 0;
    }
    let (x, y) = d.resize(f, height);
    if let Some(m) = d.design.as_mut() {
        if let Some(s) = &mut m.studio {
            if kind == "global" {
                s.change(studio::Edit::Scope(false));
            }
            s.change(studio::Edit::Value(1));
            s.change(studio::Edit::Value(0));
            s.change(studio::Edit::Value(2));
            if kind == "arrange" {
                s.change(studio::Edit::Value(0));
                s.change(studio::Edit::Page(true));
                s.change(studio::Edit::Toggle(5));
                s.reorder(5, 2);
                d.pressed = Some(Op::Panel(studio::Edit::Row(2)));
                d.hover = Some(Op::Panel(studio::Edit::Row(4)));
            }
            m.refresh();
        }
        if kind == "appearance" {
            m.change(Tool::Properties(1));
            m.change(Tool::Symbol(3));
            m.change(Tool::Tint(3));
            m.refresh();
        }
        if kind == "branch" {
            m.change(Tool::Properties(2));
        }
        if kind == "rail" {
            m.change(Tool::Category(3));
            m.change(Tool::Example(16));
            if m.w < 592. {
                m.change(Tool::Switch);
            }
            m.refresh();
        }
        if kind == "order" {
            d.pressed = Some(Op::Tool(Tool::Row(2)));
            d.hover = Some(Op::Tool(Tool::Row(5)));
        }
        if kind == "preview" {
            if m.w < 592. {
                m.change(Tool::Switch);
            }
            m.change(Tool::More);
            m.refresh();
            m.focus(m.w - 146., if m.w >= 780. { 126. } else { 176. });
        }
        if let Some(i) = kind.strip_prefix("kind") {
            m.change(Tool::Category(i.parse().unwrap()));
            m.refresh();
        }
    }
    // SAFETY: rendering synthetic data into an isolated capture.
    let el = unsafe {
        layer(
            &crate::hooks::element::stand_in::BUILDERS,
            &d,
            &f.panel.menu,
        )
    }
    .unwrap();
    super::visual::place(el, x, y);
}

#[cfg(test)]
pub(super) fn points(f: &Snapshot) -> [(f32, f32); 4] {
    let mut g = state();
    let d = g.as_mut().unwrap();
    let (x, y) = d.resize(f, window_height());
    [
        Op::Tool(Tool::Row(0)),
        Op::Tool(Tool::Row(1)),
        Op::Tool(Tool::Show(1)),
        Op::Save,
    ]
    .map(|op| {
        let [a, b, w, h] = d.hits.iter().find(|v| v.1 == op).unwrap().0;
        (x + a + w / 2., y + b + h / 2.)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fast_lines_are_contiguous_and_reversible() {
        for a in 0usize..100 {
            for b in 0usize..100 {
                let mut pixels = [0; 100];
                line(&mut pixels, a, b, 1);
                assert_eq!(
                    pixels.iter().sum::<u32>() as usize,
                    1 + (a % 10).abs_diff(b % 10).max((a / 10).abs_diff(b / 10))
                );
                line(&mut pixels, b, a, 0);
                assert_eq!(pixels, [0; 100]);
            }
        }
    }
    #[test]
    fn custom_rgb_and_bounded_local_thumbnail() {
        assert_eq!(rgb(" #ff0022 "), Some(0xff0022));
        assert_eq!(rgb("255, 0, 34"), Some(0xff0022));
        for bad in ["#abc", "-1,0,0", "256,0,0", "1,2,3,4", "http://x"] {
            assert_eq!(rgb(bad), None)
        }
        assert!(thumbnail(&vec![0; MAX + 1]).is_none());
        assert!(thumbnail(b"GIF89a").is_none());
        let png = |w| {
            let img = image::RgbaImage::from_pixel(w, 1, image::Rgba([1, 2, 3, 255]));
            let mut buf = std::io::Cursor::new(Vec::new());
            img.write_to(&mut buf, image::ImageFormat::Png).unwrap();
            buf.into_inner()
        };
        assert!(thumbnail(&png(2049)).is_none());
        let v = thumbnail(&png(2)).unwrap();
        assert_eq!(v.len(), 100);
        assert_eq!(v[0], 0);
        assert_eq!(v[55], 0x010203ff);
    }
}

#[test]
fn edit_inline_properties_and_undo_without_mutating_snapshot() {
    let f = super::visual::fixture(1024, "ru");
    let mut m = Design::new(&f);
    let initial = m.saved();
    m.begin_text(3);
    m.input(65, 0, "Действие");
    m.input(27, 0, "");
    assert_eq!(m.saved(), initial);
    m.begin_text(3);
    m.input(65, 0, "Копия");
    m.input(13, 0, "");
    assert_eq!(m.current().title, "Копия");
    m.change(Tool::History(false));
    assert_eq!(m.saved(), initial);
    m.change(Tool::History(true));
    m.change(Tool::Symbol(2));
    m.change(Tool::Tint(4));
    assert_eq!(m.current().title, "Копия");
    assert_eq!(m.current().tint, 4);
    assert_eq!(m.current().symbol, 2);
    m.begin_text(5);
    m.input(65, 0, "Работа");
    m.input(13, 0, "");
    m.reorder(1, 1);
    m.change(Tool::Location(2));
    assert_eq!(m.current().branch, "Работа");
    assert!(crate::ui::channel_tabs::valid_menus(&m.saved()));
}
