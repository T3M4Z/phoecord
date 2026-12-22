//! A single transactional draft for both scopes. Preview uses the actual
//! renderer, without registering any more click listeners.
use super::*;
use crate::ui::channel_tabs::{
    Book, Shelf, Tabs,
    bar::{Bar, Labels, Panel},
    personal::*,
};
use phoecord_transport::phoenix_store::channels::Channel;
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Edit {
    Scope(bool),
    Page(bool),
    Value(usize),
    Clear(usize),
    Row(usize),
    Toggle(usize),
    Reset,
}
#[derive(Clone)]
pub(super) struct Studio {
    source: Arc<Book>,
    panel: Arc<Panel>,
    pub settings: Settings,
    local: bool,
    arrangement: bool,
    name: String,
    preview: Arc<Panel>,
}
fn cycle<T: Copy + PartialEq>(old: T, values: &[T]) -> T {
    values[(values.iter().position(|v| *v == old).unwrap_or(0) + 1) % values.len()]
}
impl Studio {
    pub fn new(f: &Snapshot) -> Self {
        Self {
            source: Arc::new(f.book.clone()),
            panel: Arc::new(f.panel.clone()),
            settings: Settings::from_book(&f.book),
            local: true,
            arrangement: false,
            name: super::super::hub::space(f, f.book.current),
            preview: Default::default(),
        }
    }
    fn prefs(&self) -> &Prefs {
        if self.local {
            &self.settings.local
        } else {
            &self.settings.global
        }
    }
    fn prefs_mut(&mut self) -> &mut Prefs {
        if self.local {
            &mut self.settings.local
        } else {
            &mut self.settings.global
        }
    }
    fn effective(&self) -> Book {
        let mut b = (*self.source).clone();
        self.settings.apply(&mut b);
        if !self.local {
            b.prefs = Prefs::default();
        }
        b
    }
    pub fn refresh(&mut self, w: f32) {
        let b = self.effective();
        let data = self
            .panel
            .names
            .iter()
            .map(|(&r, (name, server))| {
                let (mentions, unread) = self
                    .panel
                    .badges
                    .get(&r.channel)
                    .copied()
                    .unwrap_or_default();
                (
                    r,
                    Channel {
                        guild: r.guild,
                        group_dm: self.panel.group_dms.contains(&r),
                        name: Some(name.clone()),
                        guild_name: Some(server.clone()),
                        icon: self.panel.icons.get(&r).cloned(),
                        mentions,
                        unread,
                    },
                )
            })
            .collect();
        let mut tabs = Tabs::start(b);
        tabs.shown = tabs
            .book
            .selected
            .and_then(|i| tabs.book.tab(i))
            .map(|t| t.route);
        let mut opt = self.panel.base;
        opt.viewport = w as usize + 116;
        let mut bar = Bar::default();
        bar.reveal(&tabs, tabs.active(), opt);
        let mut p = bar.panel(
            &tabs,
            opt,
            &Labels::new(self.panel.language.clone()),
            &data,
            None,
        );
        p.passive = true;
        self.preview = Arc::new(p);
    }
    pub fn reorder(&mut self, from: usize, to: usize) {
        if from == to {
            return;
        }
        let mut layout = self.effective().arrangement();
        if from < to {
            layout.order[from..=to].rotate_left(1);
        } else {
            layout.order[to..=from].rotate_right(1);
        }
        self.prefs_mut().layout = Some(layout);
    }
    pub fn change(&mut self, edit: Edit) {
        let b = self.effective();
        let o = b.resolve(self.panel.base);
        let local = self.local;
        match edit {
            Edit::Page(v) => self.arrangement = v,
            Edit::Scope(v) => self.local = v,
            Edit::Reset => self.prefs_mut().layout = None,
            Edit::Toggle(i) => {
                let mut l = b.arrangement();
                let p = l.order[i];
                if p == Part::Tabs {
                    return;
                }
                if l.shows(p) {
                    l.hidden.push(p)
                } else {
                    l.hidden.retain(|v| *v != p)
                }
                self.prefs_mut().layout = Some(l);
            }
            Edit::Value(i) | Edit::Clear(i) => {
                let set = matches!(edit, Edit::Value(_));
                let p = self.prefs_mut();
                match i {
                    0 => {
                        let next = cycle(b.mode(), &[Shelf::Shared, Shelf::Local, Shelf::Combined]);
                        if local {
                            p.mode = set.then_some(next)
                        } else {
                            self.settings.shelf = if set { next } else { Shelf::Shared };
                        }
                    }
                    1 => {
                        p.switcher = set.then(|| {
                            cycle(
                                b.switcher(),
                                &[
                                    Switcher::Hidden,
                                    Switcher::Icons,
                                    Switcher::Names,
                                    Switcher::List,
                                ],
                            )
                        })
                    }
                    2 => p.width = set.then(|| cycle(b.tab_width(), &[128, 160, 198, 240])),
                    3 => p.compact = set.then_some(!o.compact),
                    4 => p.favorites = set.then_some(o.hide_fav),
                    5 => p.activity = set.then_some(!o.unread),
                    6 => p.fit = set.then_some(!o.fit),
                    7 if local => {
                        if set && p.menus.is_none() {
                            p.menus = Some(b.menus.clone());
                        }
                        p.separate = set && !p.separate;
                    }
                    _ => {}
                }
            }
            Edit::Row(_) => {}
        }
    }
    pub fn tiles(&self, t: &[String], d: &Draft, w: f32, h: f32) -> Vec<Tile> {
        let mut out = vec![];
        let info = Op::Tool(Tool::Info);
        let mut tile = |x, y, width, height, op, text: &str, bg| {
            out.push(Tile {
                rect: [x, y, width, height],
                op,
                text: text.into(),
                bg,
            })
        };
        let active = 0x35395a;
        tile(12., 9., w - 184., 30., Op::Tool(Tool::Heading), &t[197], 0);
        tile(
            w - 168.,
            9.,
            75.,
            30.,
            Op::Cancel,
            &t[if d.confirm == Some(Op::Cancel) {
                66
            } else {
                22
            }],
            0,
        );
        tile(w - 89., 9., 77., 30., Op::Save, &t[21], ACCENT);
        let half = (w - 30.) / 2.;
        for (i, label) in [&t[198], &self.name].into_iter().enumerate() {
            tile(
                12. + i as f32 * (half + 6.),
                46.,
                half,
                29.,
                Op::Panel(Edit::Scope(i == 1)),
                label,
                if self.local == (i == 1) { active } else { TILE },
            );
        }
        tile(12., 84., w - 24., 38., info, "", 0x131519);
        let both = w >= 690.;
        if !both {
            for i in 0..2 {
                tile(
                    12. + i as f32 * (half + 6.),
                    129.,
                    half,
                    28.,
                    Op::Panel(Edit::Page(i == 1)),
                    &t[224 - i],
                    if self.arrangement == (i == 1) {
                        active
                    } else {
                        0
                    },
                );
            }
        }
        let area = if both { half - 6. } else { w - 24. };
        let top = if both { 163. } else { 166. };
        let pitch = ((h - top - 10.) / 9.).min(40.).floor();
        let p = self.prefs();
        let b = &self.preview;
        if both || !self.arrangement {
            if both {
                tile(12., 129., area, 27., info, &t[224], 0);
            }
            let mode = if self.local {
                p.mode.unwrap_or(self.settings.shelf)
            } else {
                self.settings.shelf
            };
            let switch = p
                .switcher
                .or(self.settings.global.switcher)
                .unwrap_or_default();
            let yn = |v: bool| t[if v { 211 } else { 212 }].clone();
            let settings = [
                (
                    182,
                    t[183 + mode as usize].clone(),
                    !self.local || p.mode.is_some(),
                ),
                (203, t[204 + switch as usize].clone(), p.switcher.is_some()),
                (201, format!("{} px", b.tab_width), p.width.is_some()),
                (202, yn(b.compact), p.compact.is_some()),
                (227, yn(!b.hide_fav), p.favorites.is_some()),
                (209, yn(b.activity), p.activity.is_some()),
                (208, yn(b.fit), p.fit.is_some()),
                (
                    210,
                    t[if p.separate { 213 } else { 230 }].clone(),
                    p.separate,
                ),
            ];
            for (i, (id, value, own)) in settings.into_iter().enumerate() {
                if i == 7 && !self.local {
                    continue;
                }
                let y = top + pitch * i as f32;
                let x = 12. + area * 0.47;
                tile(12., y, area * 0.47, pitch - 4., info, &t[id], 0);
                tile(
                    x,
                    y,
                    area * 0.53 - 31.,
                    pitch - 4.,
                    Op::Panel(Edit::Value(i)),
                    &value,
                    if own { active } else { TILE },
                );
                if own {
                    tile(
                        12. + area - 29.,
                        y,
                        29.,
                        pitch - 4.,
                        Op::Panel(Edit::Clear(i)),
                        "↶",
                        0,
                    );
                }
            }
            tile(
                12.,
                top + pitch * 8.,
                area,
                pitch - 2.,
                info,
                &format!("↶   {}", t[if self.local { 200 } else { 228 }]),
                0,
            );
        }
        if both || self.arrangement {
            let x = if both { w - 12. - area } else { 12. };
            if both {
                tile(x, 129., area - 98., 27., info, &t[226], 0);
            }
            let mut l = self.settings.global.layout.clone().unwrap_or_default();
            if self.local
                && let Some(local) = &p.layout
            {
                l = local.clone();
            }
            for (i, part) in l.order.iter().enumerate() {
                let y = top + i as f32 * pitch;
                let op = Op::Panel(Edit::Row(i));
                let dropping =
                    matches!(d.pressed, Some(Op::Panel(Edit::Row(_)))) && d.hover == Some(op);
                tile(
                    x,
                    y,
                    if !both && *part == Part::Tabs {
                        area - 116.
                    } else {
                        area - 39.
                    },
                    pitch - 3.,
                    op,
                    &format!("≡    {}", t[214 + *part as usize]),
                    if dropping {
                        ACCENT
                    } else if d.pressed == Some(op) {
                        active
                    } else {
                        0x272931
                    },
                );
                if *part == Part::Tabs {
                    tile(x + area - 36., y, 36., pitch - 3., info, "", 0);
                } else {
                    tile(
                        x + area - 36.,
                        y,
                        36.,
                        pitch - 3.,
                        Op::Panel(Edit::Toggle(i)),
                        if l.shows(*part) { "✓" } else { "○" },
                        if l.shows(*part) { active } else { TILE },
                    );
                }
            }
            if both {
                tile(
                    w - 108.,
                    129.,
                    96.,
                    27.,
                    Op::Panel(Edit::Reset),
                    &t[if self.local { 200 } else { 225 }],
                    0,
                );
            } else {
                tile(
                    x + area - 110.,
                    top + pitch * l.order.iter().position(|v| *v == Part::Tabs).unwrap() as f32,
                    98.,
                    pitch - 3.,
                    Op::Panel(Edit::Reset),
                    &t[225],
                    TILE,
                );
            }
        }
        out
    }
    pub unsafe fn paint(&self, b: &Builders, children: &mut Vec<Child>) -> Option<()> {
        // SAFETY: preview controls are passive. Consume one header for this render.
        let row = unsafe { draw::header(b, &self.preview) }.ok()?;
        let style = Style {
            inset: Some([Some(86.), None, None, Some(14.)]),
            width: Some(Length::Px(self.preview.viewport as f32 - 144.)),
            height: Some(Length::Px(34.)),
            clip: true,
            ..Default::default()
        };
        // SAFETY: the preview owns its only child.
        children.push(unsafe {
            draw::make(
                b,
                Block {
                    style,
                    children: &[row],
                    ..Default::default()
                },
            )
        }?);
        Some(())
    }
}
