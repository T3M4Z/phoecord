//! A draft edits presentation IDs only. The adjacent example uses the popup renderer.
use super::super::popup::{
    actions::{KINDS, defaults, merge},
    preview::Preview,
};
use super::*;
use crate::hooks::style::Edges;
use crate::ui::channel_tabs::{MenuLayout, MenuRow};
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Tool {
    Properties(u8),
    Tint(u8),
    Symbol(u8),
    Icons,
    Location(usize),
    ClearText(u8),
    Category(usize),
    Row(usize),
    Show(usize),
    Icon,
    Line,
    #[cfg(test)]
    More,
    Note,
    History(bool),
    Reset,
    Restore,
    Switch,
    Example(u8),
    Heading,
    Info,
}
#[derive(Clone)]
pub(super) struct Design {
    pub(super) studio: Option<studio::Studio>,
    pub(super) typing: Option<Writing>,
    section: u8,
    icons: usize,
    undo: Vec<(MenuLayout, usize)>,
    redo: Vec<(MenuLayout, usize)>,
    menus: Vec<MenuLayout>,
    kind: usize,
    selected: usize,
    pub(super) dirty: bool,
    pub(super) w: f32,
    pub(super) h: f32,
    single_preview: bool,
    labels: std::sync::Arc<[String]>,
    preview: Preview,
    notes: std::collections::BTreeMap<(usize, u8), String>,
}
#[derive(Clone)]
pub(super) struct Writing {
    key: u8,
    value: String,
    select: bool,
}
impl Design {
    fn locations(&self) -> Vec<String> {
        let mut names = vec![String::new()];
        for row in &self.menus[self.kind].rows {
            if row.nested && !names.contains(&row.branch) {
                names.push(row.branch.clone())
            }
        }
        names
    }
    pub(super) fn begin_text(&mut self, key: u8) {
        let r = self.current();
        let value = match key {
            3 => r.title.clone(),
            4 => r.note.clone().unwrap_or_default(),
            _ => String::new(),
        };
        self.typing = Some(Writing {
            key,
            value,
            select: true,
        });
    }
    pub(super) fn commit(&mut self) {
        let Some(w) = self.typing.take() else { return };
        let s = w.value.trim();
        if w.select || (!s.is_empty() && !valid_name(s)) || w.key == 5 && s.is_empty() {
            return;
        }
        self.checkpoint();
        Self::write(self.current(), w.key, s);
        self.dirty = true;
    }
    fn write(r: &mut MenuRow, key: u8, s: &str) {
        match key {
            3 => r.title = s.into(),
            4 => r.note = (!s.is_empty()).then(|| s.to_owned()),
            _ => {
                r.nested = true;
                r.branch = s.into();
            }
        }
    }
    pub(super) fn input(&mut self, key: u8, mods: u8, text: &str) {
        let Some(w) = &mut self.typing else { return };
        match (key, mods) {
            (27, _) => self.typing = None,
            (13 | 9, _) => self.commit(),
            (b'A', 1) => w.select = true,
            (35 | 39, _) => w.select = false,
            (8 | 46, _) => {
                if w.select || mods == 1 {
                    w.value.clear()
                } else {
                    w.value.pop();
                }
                w.select = false;
            }
            _ if !text.is_empty() && !text.chars().any(char::is_control) => {
                let mut next = if w.select {
                    String::new()
                } else {
                    w.value.clone()
                };
                next.push_str(text);
                if next.len() <= 96 && (w.key != 5 || next.chars().count() <= 24) {
                    w.value = next;
                    w.select = false;
                }
            }
            _ => {}
        }
    }

    pub(super) fn new(f: &Snapshot) -> Self {
        Self {
            studio: None,
            typing: None,
            section: 0,
            icons: 0,
            undo: vec![],
            redo: vec![],
            menus: (0..KINDS.len())
                .map(|i| merge(i as u8, f.book.menu_profile()))
                .collect(),
            kind: 0,
            selected: 0,
            dirty: false,
            w: 0.,
            h: 0.,
            single_preview: false,
            labels: f.panel.menu.clone(),
            preview: Preview::default(),
            notes: Default::default(),
        }
    }
    pub(super) fn customized(&self) -> bool {
        self.menus[self.kind] != defaults(self.kind as u8)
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
    pub(super) fn checkpoint(&mut self) {
        if self.undo.len() >= 32 {
            self.undo.remove(0);
        }
        self.undo
            .push((self.menus[self.kind].clone(), self.selected));
        self.redo.clear();
    }
    pub(super) fn history(&mut self, redo: bool) {
        let (src, dst) = if redo {
            (&mut self.redo, &mut self.undo)
        } else {
            (&mut self.undo, &mut self.redo)
        };
        if let Some((before, selected)) = src.pop() {
            let kind = before.kind as usize;
            dst.push((
                std::mem::replace(&mut self.menus[kind], before),
                if kind == self.kind { self.selected } else { 0 },
            ));
            self.kind = kind;
            self.selected = selected;
            self.single_preview = false;
        }
    }
    // A preview row supplies placement only, never its command or availability.
    pub(super) fn place_by_example(&mut self, from: usize, id: u8) {
        let rows = &self.menus[self.kind].rows;
        let Some(at) = rows.iter().position(|r| r.id == id) else {
            return;
        };
        if from >= rows.len() || from == at {
            return;
        }
        let (nested, branch) = (rows[at].nested, rows[at].branch.clone());
        self.reorder(from, at);
        let row = self.current();
        row.nested = nested;
        row.branch = branch;
    }
    pub(super) fn reorder(&mut self, a: usize, b: usize) {
        if a != b {
            self.checkpoint();
        }
        let rows = &mut self.menus[self.kind].rows;
        if a >= rows.len() || b >= rows.len() {
            return;
        }
        if a != b {
            let row = rows.remove(a);
            rows.insert(b, row);
            self.dirty = true;
        }
        self.selected = b;
    }
    pub(super) fn change(&mut self, action: Tool) {
        use Tool::*;
        if matches!(
            action,
            Reset
                | Restore
                | Show(_)
                | Icon
                | Line
                | Note
                | Tint(_)
                | Symbol(_)
                | Location(_)
                | ClearText(_)
        ) {
            self.checkpoint();
        }
        match action {
            Properties(i) => {
                self.section = i;
                return;
            }
            Icons => {
                self.icons = (self.icons + 1) % 3;
                return;
            }
            Symbol(i) => {
                let r = self.current();
                r.symbol = i;
                r.plain = false;
            }
            Tint(i) => self.current().tint = i,
            ClearText(3) => self.current().title.clear(),
            ClearText(_) => self.current().note = None,
            Location(i) => {
                let names = self.locations();
                let r = self.current();
                r.nested = i != 0;
                r.branch = names.get(i.wrapping_sub(1)).cloned().unwrap_or_default();
            }
            History(redo) => {
                self.history(redo);
                return;
            }
            Category(i) => {
                self.kind = i;
                self.selected = 0;
                return;
            }
            Switch => {
                self.single_preview = !self.single_preview;
                return;
            }
            Example(id) => {
                if let Some(i) = self.menus[self.kind].rows.iter().position(|r| r.id == id) {
                    self.selected = i;
                    self.single_preview = false;
                }
                return;
            }
            Reset => {
                self.notes.retain(|(kind, _), _| *kind != self.kind);
                self.menus[self.kind] = defaults(self.kind as u8);
                self.selected = 0;
            }
            Restore => {
                let id = self.current().id;
                self.notes.remove(&(self.kind, id));
                *self.current() = defaults(self.kind as u8)
                    .rows
                    .into_iter()
                    .find(|r| r.id == id)
                    .unwrap();
            }
            Show(i) => {
                self.selected = i;
                self.current().hidden = !self.current().hidden;
            }
            Icon => self.current().plain = !self.current().plain,
            Line => self.current().line = !self.current().line,
            #[cfg(test)]
            More => {
                self.checkpoint();
                let r = self.current();
                r.nested = !r.nested;
                r.branch.clear();
            }
            Note => {
                let key = (self.kind, self.current().id);
                if self.current().note.as_deref() == Some("") {
                    self.current().note = self.notes.remove(&key);
                } else if let Some(old) = self.current().note.replace(String::new()) {
                    self.notes.insert(key, old);
                }
            }
            _ => return,
        }
        self.dirty = true;
    }
    fn wide(&self) -> bool {
        self.w >= 780.
    }
    fn single(&self) -> bool {
        self.w < 592.
    }
    fn example(&self) -> bool {
        !self.single() || self.single_preview
    }
    fn top(&self) -> f32 {
        if self.wide() { 78. } else { 128. }
    }
    fn left(&self) -> f32 {
        if self.single() {
            12.
        } else {
            self.w - 12. - (self.w * 0.47).min(316.)
        }
    }
    fn rail(&self) -> bool {
        self.kind == 3 && self.menus[3].rows[self.selected].id == 16
    }
    pub(super) fn refresh(&mut self) {
        if let Some(s) = &mut self.studio {
            s.refresh(self.w);
            return;
        }
        // Preview the draft without committing intermediate values to history.
        let mut transient;
        let menus = if let Some(w) = &self.typing
            && !w.select
            && (w.key != 5 || !w.value.trim().is_empty())
        {
            transient = self.menus.clone();
            Self::write(
                &mut transient[self.kind].rows[self.selected],
                w.key,
                w.value.trim(),
            );
            &transient
        } else {
            &self.menus
        };
        self.preview = Preview::build(
            &self.labels,
            menus,
            self.kind,
            self.rail(),
            self.w - self.left() - 12.,
            self.h - self.top() - 10.,
        );
        self.preview.transient = self.typing.is_some();
    }
    pub(super) fn focus(&mut self, x: f32, y: f32) -> (bool, Option<u8>) {
        if self.studio.is_some() || !self.example() {
            return (false, None);
        }
        let left = self.left();
        let top = self.top();
        self.preview
            .focus(x - left, y - top, left, self.h - top - 10.)
    }
    pub(super) fn tiles(&self, t: &[String], d: &Draft) -> Vec<Tile> {
        use Tool::*;
        if let Some(s) = &self.studio {
            return s.tiles(t, d, self.w, self.h);
        }
        let mut out = vec![];
        let mut tile = |x, y, w, h, op, text: &str, bg| {
            out.push(Tile {
                rect: [x, y, w, h],
                op,
                text: text.to_string(),
                bg,
            })
        };
        let w = self.w;
        let h = self.h;
        let side = if self.wide() { 172. } else { 12. };
        let left = self.left();
        let end = if self.single() { w - 12. } else { left - 12. };
        let area = end - side;
        let top = self.top();
        let compact = self.single();
        let active = 0x35395a;
        let button = 0x32343b;
        let muted = 0x272931;
        let info = Op::Tool(Info);
        let small = if compact { 74. } else { 100. };
        tile(
            14.,
            9.,
            w - 2. * small - 104.,
            32.,
            Op::Tool(Heading),
            &t[84],
            0,
        );
        for (redo, glyph) in [(false, "↶"), (true, "↷")] {
            let available = if redo {
                !self.redo.is_empty()
            } else {
                !self.undo.is_empty()
            };
            tile(
                w - 2. * small - if redo { 52. } else { 86. },
                10.,
                30.,
                30.,
                if available {
                    Op::Tool(History(redo))
                } else {
                    info
                },
                glyph,
                if available { button } else { 0 },
            );
        }
        tile(
            w - 2. * small - 18.,
            10.,
            small,
            30.,
            Op::Cancel,
            &t[if d.confirm == Some(Op::Cancel) {
                101
            } else {
                22
            }],
            if d.confirm == Some(Op::Cancel) {
                0xa13a49
            } else {
                0
            },
        );
        tile(w - small - 12., 10., small, 30., Op::Save, &t[21], ACCENT);
        tile(12., 48., w - 24., 1., info, "", 0x393b42);
        if self.wide() {
            tile(12., 51., 144., 24., info, &t[114], 0);
        }
        for (i, kind) in [0, 1, 2, 3, 6, 4, 5].into_iter().enumerate() {
            let (x, y, cw, ch) = if self.wide() {
                (12., top + i as f32 * 36., 148., 33.)
            } else {
                let cols = if i < 4 || compact { 4. } else { 3. };
                let cw = (w - 24.) / cols;
                (
                    12. + (i % 4) as f32 * cw,
                    53. + (i / 4) as f32 * 25.,
                    cw - 2.,
                    24.,
                )
            };
            tile(
                x,
                y,
                cw,
                ch,
                Op::Tool(Category(kind)),
                &t[KINDS[kind]],
                if kind == self.kind { ACCENT } else { 0 },
            );
        }
        if compact {
            tile(
                w - 12. - (w - 24.) / 4.,
                78.,
                (w - 24.) / 4.,
                24.,
                Op::Tool(Switch),
                &t[if self.single_preview { 110 } else { 95 }],
                button,
            );
        }
        if self.example() {
            let sample = if self.kind == 3 {
                &t[if self.rail() { 80 } else { 32 }]
            } else {
                &t[111]
            };
            tile(left, top - 25., w - left - 12., 24., info, sample, 0);
            tile(
                left - 3.,
                top - 2.,
                w - left - 6.,
                h - top - 6.,
                info,
                "",
                0x151619,
            );
        }
        if compact && self.single_preview {
            return out;
        }
        tile(side, top - 25., area - 56., 24., info, &t[96], 0);
        tile(end - 43., top - 25., 45., 24., info, &t[118], 0);
        let rows = &self.menus[self.kind].rows;
        let count = rows.len() as f32;
        let props = h - 116.;
        let pitch = ((props - 9. - top) / count).min(34.).floor();
        for (i, r) in rows.iter().enumerate() {
            let y = top + i as f32 * pitch;
            let title = if r.title.is_empty() {
                &t[r.id as usize]
            } else {
                &r.title
            };
            let text = format!("≡   {}{}", if r.nested { "›  " } else { "" }, title);
            let selected = self.selected == i;
            let linked = d.hover == Some(Op::Tool(Example(r.id)));
            let bg = if d.pressed == Some(Op::Tool(Row(i))) {
                ACCENT
            } else if linked {
                0x444969
            } else if selected {
                active
            } else {
                0
            };
            let dropping =
                matches!(d.pressed, Some(Op::Tool(Row(_)))) && d.hover == Some(Op::Tool(Row(i)));
            tile(side, y, area - 31., pitch - 2., Op::Tool(Row(i)), &text, bg);
            tile(
                end - 30.,
                y,
                30.,
                pitch - 2.,
                Op::Tool(Show(i)),
                if r.hidden { "○" } else { "✓" },
                bg,
            );
            if dropping || r.line && i > 0 {
                let below = matches!(d.pressed,Some(Op::Tool(Row(a))) if a<i);
                tile(
                    side,
                    y + if dropping && below { pitch - 2. } else { -2. },
                    area,
                    if dropping { 2. } else { 1. },
                    info,
                    "",
                    if dropping { 0xa1adff } else { 0x434550 },
                );
            }
        }
        let r = &rows[self.selected];
        let col = area / 3.;
        tile(side, props - 6., area, 1., info, "", 0x464952);
        for i in 0..3 {
            tile(
                side + i as f32 * col,
                props,
                col - 3.,
                23.,
                Op::Tool(Properties(i)),
                &t[232 + i as usize],
                if i == self.section { active } else { 0 },
            );
        }
        let y = props + 28.;
        match self.section {
            0 => {
                for (i, key) in [3u8, 4].into_iter().enumerate() {
                    let yy = y + i as f32 * 27.;
                    let fixed = key == 3 && matches!(r.id, 3 | 5 | 62);
                    let value = if key == 3 {
                        if fixed {
                            &t[235]
                        } else if r.title.is_empty() {
                            &t[r.id as usize]
                        } else {
                            &r.title
                        }
                    } else {
                        r.note.as_deref().filter(|v| !v.is_empty()).unwrap_or("…")
                    };
                    let focus = self.typing.as_ref().filter(|v| v.key == key);
                    let label = focus.map(|v| format!("{}│", v.value));
                    tile(
                        side,
                        yy,
                        if key == 3 { 72. } else { 79. },
                        24.,
                        info,
                        &t[if key == 3 { 242 } else { 238 }],
                        0,
                    );
                    tile(
                        side + if key == 3 { 73. } else { 80. },
                        yy,
                        area - if key == 3 { 104. } else { 138. },
                        24.,
                        if fixed { info } else { Op::Field(key) },
                        label.as_deref().unwrap_or(value),
                        if focus.is_some() { active } else { 0x141619 },
                    );
                    if key == 4 {
                        tile(
                            end - 55.,
                            yy,
                            25.,
                            24.,
                            Op::Tool(Note),
                            if r.note.as_deref() == Some("") {
                                "○"
                            } else {
                                "✓"
                            },
                            muted,
                        );
                    }
                    if !fixed {
                        tile(end - 28., yy, 26., 24., Op::Tool(ClearText(key)), "↶", 0);
                    }
                }
            }
            1 => {
                let branch = matches!(
                    r.id,
                    28 | 60 | 15 | 61 | 81 | 82 | 83 | 182 | 186 | 179 | 97 | 102 | 106 | 108 | 122
                );
                if !branch {
                    tile(
                        side,
                        y,
                        78.,
                        24.,
                        Op::Tool(Icon),
                        &format!("{} {}", if r.plain { "○" } else { "✓" }, t[92]),
                        muted,
                    );
                    let cw = (area - 82.) / 10.;
                    for j in 0..=8 {
                        let k = if j == 0 { 0 } else { self.icons * 8 + j };
                        tile(
                            side + 82. + j as f32 * cw,
                            y,
                            cw - 2.,
                            24.,
                            Op::Tool(Symbol(k as u8)),
                            if k == 0 { "↶" } else { SYMBOLS[k - 1].1 },
                            if r.symbol as usize == k {
                                ACCENT
                            } else {
                                button
                            },
                        );
                    }
                    tile(end - cw, y, cw, 24., Op::Tool(Icons), "›", muted);
                } else {
                    tile(side, y, area, 24., info, &format!("›  {}", t[113]), 0);
                }
                tile(side, y + 27., 78., 24., info, &t[243], 0);
                for k in 0..=COLORS.len() {
                    let cw = (area - 82.) / 7.;
                    tile(
                        side + 82. + k as f32 * cw,
                        y + 27.,
                        cw - 3.,
                        24.,
                        Op::Tool(Tint(k as u8)),
                        if k == 0 {
                            "↶"
                        } else if r.tint as usize == k {
                            "◆"
                        } else {
                            "●"
                        },
                        if r.tint as usize == k { active } else { button },
                    );
                }
            }
            _ => {
                let names = self.locations();
                let at = if !r.nested {
                    0
                } else {
                    names
                        .iter()
                        .position(|v| v == &r.branch)
                        .unwrap_or_default()
                        + 1
                };
                let current = if at == 0 {
                    &t[236]
                } else if at == 1 {
                    &t[27]
                } else {
                    &r.branch
                };
                tile(
                    side,
                    y,
                    29.,
                    24.,
                    Op::Tool(Location((at + names.len()) % (names.len() + 1))),
                    "‹",
                    button,
                );
                tile(side + 32., y, area - 64., 24., info, current, 0x141619);
                tile(
                    end - 29.,
                    y,
                    29.,
                    24.,
                    Op::Tool(Location((at + 1) % (names.len() + 1))),
                    "›",
                    button,
                );
                let name = self
                    .typing
                    .as_ref()
                    .filter(|v| v.key == 5)
                    .map(|v| format!("{}│", v.value));
                tile(
                    side,
                    y + 27.,
                    area,
                    24.,
                    Op::Field(5),
                    name.as_deref().unwrap_or(&t[237]),
                    if name.is_some() { active } else { button },
                );
            }
        }
        tile(
            side,
            props + 82.,
            col - 3.,
            25.,
            Op::Tool(Line),
            &format!("{} {}", if r.line { "✓" } else { "○" }, t[239]),
            if r.line { active } else { 0 },
        );
        tile(
            side + col,
            props + 82.,
            col - 3.,
            25.,
            Op::Tool(Restore),
            &t[241],
            0,
        );
        let confirm = d.confirm == Some(Op::Tool(Reset));
        tile(
            side + 2. * col,
            props + 82.,
            col - 3.,
            25.,
            Op::Tool(Reset),
            &t[if confirm { 66 } else { 240 }],
            if confirm { 0x983644 } else { 0 },
        );
        out
    }
    pub(super) fn style(&self, d: &Draft, v: &Tile) -> (Style, String) {
        use Tool::*;
        let [x, y, w, h] = v.rect;
        let heading = v.op == Op::Tool(Heading);
        let info = v.op == Op::Tool(Info);
        let row = matches!(v.op, Op::Tool(Row(_)) | Op::Panel(studio::Edit::Row(_)));
        let left = matches!(v.op, Op::Field(_))
            || heading
            || row
            || (info && w > 50.)
            || self.wide() && matches!(v.op, Op::Tool(Category(_)));
        let muted =
            info || matches!(v.op,Op::Tool(Row(i)|Show(i)) if self.menus[self.kind].rows[i].hidden);
        let hover = d.hover == Some(v.op) && !info && !heading;
        let size = if heading {
            17.
        } else if h < 17. {
            11.
        } else if row || v.op == Op::Save {
            13.
        } else if w < 112. || info {
            11.
        } else {
            12.
        };
        let bg = if hover { 0x454958 } else { v.bg };
        let fg = if let Op::Tool(Tint(i @ 1..)) = v.op {
            COLORS[i as usize - 1]
        } else if muted {
            0xa9afbf
        } else if bg == 0x35395a || matches!(v.op, Op::Tool(Show(_) | Restore | Reset)) {
            0xc2caff
        } else {
            0xf3f4f8
        };
        let pad = if left { 6. } else { 1. };
        (
            Style {
                inset: Some([Some(y), None, None, Some(x)]),
                width: Some(Length::Px(w)),
                height: Some(Length::Px(h)),
                align: Some(Align::Center),
                justify: Some(if left {
                    Justify::Start
                } else {
                    Justify::Center
                }),
                padding: Some(Edges::xy(pad, 0.)),
                flex: Some(Direction::Row),
                text_size: Some(size),
                text_color: Some(Hsla::rgb(fg, 1.)),
                background: (bg != 0).then_some(Hsla::rgb(bg, 1.)),
                radius: Some(if h < 3. { 0. } else { 5. }),
                clip: true,
                pointer: !info && !heading,
                ..Style::default()
            },
            draw::clipped(&v.text, w - 2. * pad, size),
        )
    }
    pub(super) unsafe fn overlay(
        &self,
        b: &Builders,
        hover: Option<Op>,
        children: &mut Vec<Child>,
    ) -> Option<()> {
        if let Some(s) = &self.studio {
            // SAFETY: render passive panel with frame builders.
            return unsafe { s.paint(b, children) };
        }
        if self.example() {
            let highlight = match hover {
                Some(Op::Tool(Tool::Row(i) | Tool::Show(i))) => {
                    self.menus[self.kind].rows.get(i).map(|row| row.id)
                }
                _ => None,
            };
            // SAFETY: same frame, only inert example blocks.
            unsafe {
                self.preview.paint(
                    b,
                    self.left(),
                    self.top(),
                    highlight,
                    self.menus[self.kind].rows[self.selected].id,
                    children,
                )
            }?;
        }
        Some(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn undo_across_categories_preserves_custom_branches_and_forks_history() {
        let f = super::super::super::visual::fixture(820, "ru");
        let mut m = Design::new(&f);
        m.checkpoint();
        let r = m.current();
        r.nested = true;
        r.branch = "Tools".into();
        m.change(Tool::Category(1));
        m.change(Tool::Show(0));
        m.history(false);
        assert_eq!(m.kind, 1);
        m.history(false);
        assert_eq!(m.kind, 0);
        assert!(m.current().branch.is_empty());
        m.history(true);
        assert_eq!(m.current().branch, "Tools");
        let id = m.current().id;
        m.place_by_example(1, id);
        assert_eq!(m.current().branch, "Tools");
        m.history(false);
        assert_eq!(m.current().id, id);
        m.change(Tool::More);
        assert!(m.current().branch.is_empty());
        assert!(m.redo.is_empty());
    }
}
