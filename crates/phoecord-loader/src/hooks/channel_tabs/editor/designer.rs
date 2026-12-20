//! Presentation rules are per account. The draft never stores commands or user routes.
use super::super::popup::actions::{KINDS, defaults, merge};
use super::{ACCENT, Draft, Op, Snapshot, TILE, Tile, draw};
use crate::ui::channel_tabs::{MenuLayout, MenuRow};
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Tool {
    Row(usize),
    Prev,
    Next,
    Show,
    Icon,
    Line,
    More,
    Note,
    Reset,
    Preview,
    Info,
}
#[derive(Clone)]
pub(super) struct Design {
    menus: Vec<MenuLayout>,
    kind: usize,
    selected: usize,
    preview: bool,
    pub(super) dirty: bool,
}
impl Design {
    pub(super) fn new(f: &Snapshot) -> Self {
        Self {
            menus: (0..KINDS.len())
                .map(|i| merge(i as u8, &f.book.menus))
                .collect(),
            kind: 0,
            selected: 0,
            preview: false,
            dirty: false,
        }
    }
    pub(super) fn saved(&self) -> Vec<MenuLayout> {
        self.menus
            .iter()
            .filter(|m| **m != defaults(m.kind))
            .cloned()
            .collect()
    }
    pub(super) fn current(&mut self) -> &mut MenuRow {
        &mut self.menus[self.kind].rows[self.selected]
    }
    pub(super) fn reorder(&mut self, a: usize, b: usize) {
        let rows = &mut self.menus[self.kind].rows;
        if a >= rows.len() || b >= rows.len() {
            return;
        }
        if a != b {
            let entry = rows.remove(a);
            rows.insert(b, entry);
            self.dirty = true;
        }
        self.selected = b;
    }
    pub(super) fn change(&mut self, action: Tool) {
        use Tool::*;
        match action {
            Prev | Next => {
                self.kind =
                    (self.kind + if action == Next { 1 } else { KINDS.len() - 1 }) % KINDS.len();
                self.selected = 0;
                self.preview = false;
                return;
            }
            Preview => {
                self.preview = !self.preview;
                return;
            }
            Reset => {
                self.menus[self.kind] = defaults(self.kind as u8);
                self.selected = 0;
                self.preview = false;
            }
            Show => self.current().hidden = !self.current().hidden,
            Icon => self.current().plain = !self.current().plain,
            Line => self.current().line = !self.current().line,
            More => self.current().nested = !self.current().nested,
            Note => {
                let r = self.current();
                r.note = if r.note.as_deref() == Some("") {
                    None
                } else {
                    Some(String::new())
                };
            }
            _ => return,
        }
        self.dirty = true;
    }
    pub(super) fn tiles(&self, t: &[String], d: &Draft) -> Vec<Tile> {
        use Tool::*;
        let mut out = vec![];
        let mut tile = |x, y, w, h, op, text: &str, bg| {
            out.push(Tile {
                rect: [x, y, w, h],
                op,
                text: draw::clipped(text, w - 8., 12.),
                bg,
            })
        };
        tile(12., 10., 34., 30., Op::Tool(Prev), "‹", TILE);
        tile(
            50.,
            10.,
            298.,
            30.,
            Op::Tool(Info),
            &format!(
                "{} · {} / {}",
                t[KINDS[self.kind]],
                self.kind + 1,
                KINDS.len()
            ),
            0x25272d,
        );
        tile(352., 10., 34., 30., Op::Tool(Next), "›", TILE);
        let rows = &self.menus[self.kind].rows;
        let row = &rows[self.selected];
        let label = |r: &MenuRow| {
            if r.title.is_empty() {
                t[r.id as usize].clone()
            } else {
                r.title.clone()
            }
        };
        if self.preview {
            let mut y = 49.;
            let step = if rows.len() > 8 { 17. } else { 22. };
            for r in rows.iter().filter(|r| !r.hidden && !r.nested) {
                let op = Op::Tool(Info);
                if r.line && y > 49. {
                    tile(23., y, 352., 1., op, "", 0x50535c);
                    y += 2.;
                }
                let glyph = if r.plain {
                    ""
                } else {
                    match r.id {
                        0 | 61 | 102 => "⧉",
                        62 => "★",
                        5 => "◆",
                        24 | 97 | 14 | 57 | 33 => "×",
                        23 | 79 | 17 => "↗",
                        47 | 84 => "✎",
                        80 | 32 => "│",
                        10 => "↶",
                        12 => "＋",
                        3 => "−",
                        _ => "›",
                    }
                };
                tile(
                    12.,
                    y,
                    374.,
                    step,
                    op,
                    &format!("{}   {}", label(r), glyph),
                    if matches!(r.id, 97 | 14 | 57 | 33 | 60) {
                        0x783842
                    } else {
                        TILE
                    },
                );
                y += step + 1.;
                let note = r
                    .note
                    .as_deref()
                    .unwrap_or(if r.id == 5 { &t[46] } else { "" });
                if !note.is_empty() {
                    tile(12., y, 374., 14., op, note, 0x24272e);
                    y += 14.;
                }
            }
            let nested = rows
                .iter()
                .filter(|r| !r.hidden && r.nested)
                .map(label)
                .collect::<Vec<_>>();
            if !nested.is_empty() {
                tile(
                    12.,
                    y,
                    374.,
                    22.,
                    Op::Tool(Info),
                    &format!("{} › {}", t[27], nested.join(" · ")),
                    TILE,
                );
            }
        } else {
            tile(12., 48., 215., 24., Op::Tool(Info), &t[96], 0x25272d);
            for (i, r) in rows.iter().enumerate() {
                let op = Op::Tool(Row(i));
                let bg = if d.pressed == Some(op) {
                    0x345f91
                } else if d.hover == Some(op) && matches!(d.pressed, Some(Op::Tool(Row(_)))) {
                    0x247958
                } else if self.selected == i {
                    ACCENT
                } else if r.hidden {
                    0x222327
                } else {
                    TILE
                };
                let y = 76. + i as f32 * 29.;
                if r.line {
                    tile(16., y - 2., 207., 1., Op::Tool(Info), "", 0x777d88);
                }
                tile(
                    12.,
                    y,
                    215.,
                    26.,
                    op,
                    &format!(
                        "{}  {}",
                        if r.hidden {
                            "×"
                        } else if r.nested {
                            "›"
                        } else {
                            "≡"
                        },
                        label(r)
                    ),
                    bg,
                );
            }
            tile(
                233.,
                48.,
                153.,
                24.,
                Op::Tool(Info),
                &t[row.id as usize],
                0x25272d,
            );
            for (i, (op, k, on)) in [
                (Show, 91, !row.hidden),
                (Icon, 92, !row.plain),
                (Line, 93, row.line),
                (More, 94, row.nested),
                (Note, 100, row.note.as_deref() == Some("")),
            ]
            .into_iter()
            .enumerate()
            {
                tile(
                    233.,
                    76. + 29. * i as f32,
                    153.,
                    26.,
                    Op::Tool(op),
                    &format!("{} {}", if on { "✓" } else { "○" }, t[k]),
                    if on { 0x374763 } else { TILE },
                );
            }
            if !matches!(row.id, 3 | 5 | 62) {
                tile(
                    233.,
                    226.,
                    153.,
                    28.,
                    Op::Field(3),
                    &format!("✎ {}", t[103]),
                    TILE,
                );
            }
            tile(
                233.,
                258.,
                153.,
                28.,
                Op::Field(4),
                &format!("✎ {}", t[90]),
                TILE,
            );
            tile(233., 306., 153., 30., Op::Tool(Reset), &t[31], TILE);
        }
        tile(12., 386., 120., 30., Op::Save, &t[21], ACCENT);
        tile(
            137.,
            386.,
            110.,
            30.,
            Op::Cancel,
            &t[if d.confirm == Some(Op::Cancel) {
                101
            } else {
                22
            }],
            TILE,
        );
        tile(
            252.,
            386.,
            134.,
            30.,
            Op::Tool(Preview),
            &t[if self.preview { 71 } else { 95 }],
            TILE,
        );
        out
    }
}
