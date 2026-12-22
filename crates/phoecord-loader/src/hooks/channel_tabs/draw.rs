//! Translate a page of tabs to native GPUI elements during the pane's render.
//! Tabs share the available width. Their text clips before the close buttons
//! or the strip controls can shrink.

use super::KEYS;
use crate::hooks::{
    abi::Memory,
    element::{Block, Builders, Child, Click, Hover, holds_element, intern},
    style::{Align, Direction, Edges, Hsla, Justify, Length, Style},
};
use crate::ui::channel_tabs::{
    Action,
    bar::{Button, Control, Panel, advance},
};

fn row_style() -> Style {
    Style {
        flex: Some(Direction::Row),
        align: Some(Align::Center),
        width: Some(Length::Fraction(1.0)),
        min_width: Some(Length::Px(0.0)),
        gap: Some(0.0),
        text_color: Some(Hsla::rgb(0xdbdee1, 1.0)),
        shrink: Some(0.0),
        clip: true,
        ..Style::default()
    }
}

/// # Safety
/// All builders and their layout belong to this client. Called only inside
/// the current render on the UI thread, each child consumed once.
pub(super) unsafe fn make(builders: &Builders, block: Block<'_>) -> Option<Child> {
    #[cfg(test)]
    if let Some(result) = super::visual::capture(block) {
        return Some(result);
    }
    // SAFETY: the caller passes only this draw's children.
    let built = unsafe { builders.block(&block) }.ok()?;
    (built.styled && (block.click.is_none() || built.clickable)).then_some(built.element)
}

// Each cell uses the same logical width for GPUI and the window event adapter.
// Reserve room for the caption buttons, and clip the row before their area.
pub(super) fn cells(panel: &Panel) -> Vec<(&Button, f32)> {
    let mut n = 0;
    let mut fixed = 0.;
    let mut row = vec![];
    for b in panel.visible() {
        let size = match b.control {
            Control::Gap => 0.,
            Control::Rule => 10.,
            Control::Space(_) if panel.named_spaces => 116.,
            Control::Back | Control::Forward => 35.,
            Control::Edit(Action::Select(slot)) if panel.minimized.contains(&slot) => 32.,
            Control::Edit(Action::Select(_)) => {
                n += 1;
                0.
            }
            Control::CloseCurrent => 41.,
            Control::Divider(_) => 10.,
            Control::Edit(Action::Close(_) | Action::Unpin(_)) => 22.,
            Control::Edit(Action::Duplicate) => {
                if panel.compact {
                    18.
                } else {
                    24.
                }
            }
            _ => 32.,
        };
        fixed += size;
        row.push((b, size));
    }
    let available = if panel.viewport == 0 {
        680.
    } else {
        panel.viewport as f32 - 144.
    };
    let width = ((available - fixed) / n.max(1) as f32).floor().clamp(
        78.,
        if panel.tab_width == 0 {
            198.
        } else {
            panel.tab_width as f32
        },
    );
    for (b, w) in &mut row {
        if *w == 0. && b.control != Control::Gap {
            *w = if panel.fit {
                (b.label
                    .chars()
                    .map(|c| advance(c, panel.fav_font(b)))
                    .sum::<f32>()
                    + 40.)
                    .clamp(70., width)
            } else {
                width
            };
        }
    }
    let rest = (available - row.iter().map(|(_, w)| w).sum::<f32>()).max(0.);
    if let Some((_, w)) = row.iter_mut().find(|(b, _)| b.control == Control::Gap) {
        *w = rest;
    }
    row
}

pub(super) fn clipped(text: &str, room: f32, font: f32) -> String {
    let mut used = 0.;
    let mut result = String::new();
    for c in text.chars() {
        let w = advance(c, font);
        if used + w > room {
            while used + font > room {
                let Some(prev) = result.pop() else { break };
                used -= advance(prev, font);
            }
            result.push('…');
            break;
        }
        result.push(c);
        used += w;
    }
    result
}

type Symbol = (&'static str, &'static str);
/// Resolve late from the current snapshot. Never retain a GPUI element or a
/// transient CDN URL in a palette row, workspace or saved book.
#[derive(Default, Debug)]
pub(super) struct Face<'a> {
    pub color: Option<u32>,
    pub pixels: Option<&'a [u32]>,
    icon: Option<Symbol>,
    pub url: Option<&'a str>,
    fallback: Option<Symbol>,
}
impl<'a> Face<'a> {
    #[cfg(any(windows, test))]
    pub fn styled(style: &'a crate::ui::channel_tabs::Group, fallback: Option<Symbol>) -> Self {
        Self {
            color: style.tint(),
            pixels: (style.pixels.len() == 100).then_some(&style.pixels),
            icon: style
                .icon
                .checked_sub(1)
                .and_then(|i| crate::ui::channel_tabs::SYMBOLS.get(i as usize))
                .copied(),
            fallback,
            url: None,
        }
    }
    pub fn control(panel: &'a Panel, c: Control) -> Self {
        if panel.private {
            return Self::default();
        }
        let (color, icon) = panel.decoration(c);
        let mut face = Self {
            color,
            icon,
            pixels: panel.artwork(c),
            ..Self::default()
        };
        if matches!(c, Control::Folder(_)) {
            face.fallback = Some(("icons/Folder.svg", "▸"));
        }
        if let Some(&route) = panel.routes.get(&c.key()) {
            face = face.channel(panel, route);
        }
        face
    }
    pub fn channel(mut self, panel: &'a Panel, r: crate::ui::channel_tabs::Route) -> Self {
        if panel.private {
            return Self::default();
        }
        if self.icon.is_none() && self.pixels.is_none() {
            self.url = panel.icons.get(&r).map(String::as_str);
        }
        self.fallback = Some(if r.guild.is_some() {
            ("icons/Embed.svg", "◆")
        } else if panel.group_dms.contains(&r) {
            ("icons/UserSquare.svg", "▤")
        } else {
            ("icons/UserCircle.svg", "◎")
        });
        self
    }
    fn space(&self) -> f32 {
        if self.url.is_some() {
            26.
        } else if self.icon.is_some() || self.pixels.is_some() || self.fallback.is_some() {
            20.
        } else {
            0.
        }
    }
    pub unsafe fn render(&self, builders: &Builders, fg: u32) -> Option<Child> {
        if let Some(pixels) = self.pixels {
            // SAFETY: fixed dimensions and frame-local builders.
            return unsafe { artwork(builders, pixels) };
        }
        #[cfg(test)]
        if let Some(url @ ("fixture:avatar" | "fixture:server")) = self.url {
            let avatar = url == "fixture:avatar";
            let style = Style {
                width: Some(Length::Px(20.)),
                height: Some(Length::Px(20.)),
                radius: Some(10.),
                shrink: Some(0.),
                flex: Some(Direction::Row),
                align: Some(Align::Center),
                justify: Some(Justify::Center),
                text_color: Some(Hsla::rgb(0x191c24, 1.)),
                text_size: Some(11.),
                background: Some(Hsla::rgb(if avatar { 0xffb193 } else { 0x59dca9 }, 1.)),
                ..Default::default()
            };
            // SAFETY: synthetic image geometry, no network or native handles.
            return unsafe {
                make(
                    builders,
                    Block {
                        style,
                        children: &[Child::Text(if avatar { "A" } else { "S" })],
                        ..Default::default()
                    },
                )
            };
        }
        if let Some(url) = self.url
            && let Some(images) = super::IMAGES.get()
        {
            // SAFETY: the optional Phoenix constructor was validated for this image.
            if let Some(pic) = unsafe {
                images.image(
                    url,
                    crate::hooks::image::Size::Pixels {
                        width: 20.,
                        height: 20.,
                    },
                )
            }
            .filter(|p| p.sized)
            {
                let circle = Block {
                    style: Style {
                        width: Some(Length::Px(20.)),
                        height: Some(Length::Px(20.)),
                        shrink: Some(0.),
                        clip: true,
                        radius: Some(10.),
                        ..Style::default()
                    },
                    children: &[pic.element],
                    ..Block::default()
                };
                // SAFETY: the picture is consumed once on this render.
                return unsafe { make(builders, circle) };
            }
        }

        let (path, symbol) = self.icon.or(self.fallback)?;
        if path.is_empty() {
            return Some(Child::Text(symbol));
        }
        // SAFETY: only static bundled paths from the symbol table.
        Some(
            unsafe { builders.icon(path, 14., self.color.unwrap_or(fg)) }
                .unwrap_or(Child::Text(symbol)),
        )
    }
}

/// Shared tab, favourite, and dropdown content. Width includes 6px on each side.
pub(super) unsafe fn content(
    builders: &Builders,
    panel: &Panel,
    b: &Button,
    width: f32,
    font: f32,
    channel: bool,
    minimized: bool,
) -> Option<Vec<Child>> {
    let mut children = Vec::new();
    if matches!(b.control, Control::Divider(_) | Control::Rule) {
        let line = Block {
            style: Style {
                width: Some(Length::Px(1.)),
                height: Some(Length::Px(16.)),
                background: Some(Hsla::rgb(0x838895, 0.75)),
                ..Style::default()
            },
            ..Block::default()
        };
        // SAFETY: fresh line owned by this control.
        return Some(vec![unsafe { make(builders, line) }?]);
    }
    let face = Face::control(panel, b.control);
    let reserved = face.space();
    // SAFETY: fresh frame, only validated artwork and Phoenix metadata.
    if let Some(icon) = unsafe { face.render(builders, 0xdbdee1) } {
        children.push(icon);
    }
    if matches!(b.control, Control::Space(_)) && !panel.named_spaces && !children.is_empty() {
        if b.label.starts_with('•') {
            children.push(Child::Text("•"));
        }
        return Some(children);
    }
    if b.control == Control::Hub && !children.is_empty() {
        return Some(children);
    }
    if !minimized {
        let label = if channel {
            let space = width - 12. - reserved;
            clipped(&b.label, space, font)
        } else {
            b.label.clone()
        };
        children.push(Child::Text(intern(&label)?));
    } else if children.is_empty() {
        children.push(Child::Text(intern(
            &b.label.chars().take(2).collect::<String>(),
        )?));
    }
    Some(children)
}

// Preview overlays never change flex measurements or hit rectangles.
pub(super) unsafe fn feedback(
    builders: &Builders,
    c: Control,
    vertical: bool,
    children: &mut Vec<Child>,
    style: &mut Style,
) {
    #[cfg(not(any(windows, test)))]
    let _ = (builders, c, vertical, children, style);
    #[cfg(any(windows, test))]
    {
        use super::drag::{Cue, cue};
        if super::drag::selected(c) {
            style.background = Some(Hsla::rgb(0x5865f2, 0.58));
        }
        match cue(c) {
            Some(Cue::Source) => style.background = Some(Hsla::rgb(0x4752c4, 0.72)),
            Some(Cue::Inside) => style.background = Some(Hsla::rgb(0x237f63, 0.93)),
            Some(Cue::Edge(after)) => {
                let mut edges = [Some(2.); 4];
                let side = if vertical {
                    if after { 2 } else { 0 }
                } else if after {
                    1
                } else {
                    3
                };
                edges[side] = Some(0.);
                edges[(side + 2) % 4] = None;
                let line = Block {
                    style: Style {
                        inset: Some(edges),
                        width: (!vertical).then_some(Length::Px(3.)),
                        height: vertical.then_some(Length::Px(3.)),
                        radius: Some(1.),
                        background: Some(Hsla::rgb(0x9dacf9, 1.)),
                        ..Style::default()
                    },
                    ..Block::default()
                };
                // SAFETY: newly built absolute marker in the same render as its parent.
                if let Some(marker) = unsafe { make(builders, line) } {
                    children.push(marker);
                }
            }
            None => {}
        }
    }
}

unsafe fn button(
    builders: &Builders,
    b: &Button,
    tool: bool,
    panel: &Panel,
    width: f32,
) -> Option<Child> {
    let compact = panel.compact;
    let select = matches!(b.control, Control::Edit(Action::Select(_)));
    let favorite = matches!(b.control, Control::OpenFavorite(_) | Control::Folder(_));
    let close = matches!(
        b.control,
        Control::Edit(Action::Close(_) | Action::Unpin(_))
    );
    let id = intern(&format!("phoecord-tab-{}", b.control.key()))?;

    #[cfg(any(windows, test))]
    let expanded = matches!(b.control, Control::Folder(_)) && super::popup::expanded(b.control);
    #[cfg(not(any(windows, test)))]
    let expanded = false;
    let font = panel.fav_font(b);
    // SAFETY: fresh children of the current render.
    let mut children = unsafe {
        content(
            builders,
            panel,
            b,
            width,
            font,
            select || favorite || matches!(b.control, Control::Space(_)) && panel.named_spaces,
            select && width <= 32.,
        )
    }?;
    #[cfg(windows)]
    let hovered = panel.viewport > 0 && super::pointer::hovered(b.control);
    #[cfg(not(windows))]
    let hovered = false;
    let mut style = Style {
        flex: Some(Direction::Row),
        align: Some(Align::Center),
        justify: Some(if select || favorite {
            Justify::Start
        } else {
            Justify::Center
        }),
        width: (!tool).then_some(Length::Px(width)),
        height: Some(Length::Px(if close {
            16.
        } else if compact {
            22.
        } else if favorite || matches!(b.control, Control::Divider(_)) {
            28.
        } else {
            32.
        })),
        min_width: Some(Length::Px(0.)),
        shrink: Some(if panel.viewport == 0 && (select || favorite) {
            1.
        } else {
            0.
        }),
        clip: true,
        blocks_hits: true,
        gap: Some(6.),
        padding: Some(Edges::xy(
            if select || favorite || tool { 6. } else { 0. },
            0.,
        )),
        background: if select {
            None
        } else if close && hovered {
            Some(Hsla::rgb(0xed4245, 1.))
        } else if b.active || expanded {
            Some(Hsla::rgb(0x393c41, 1.))
        } else {
            hovered.then_some(Hsla::rgb(0x303238, 1.))
        },
        text_color: Some(Hsla::rgb(
            if matches!(b.control, Control::Edit(Action::Unpin(_))) {
                0xffcd70
            } else if let Some(color) = panel.decoration(b.control).0 {
                color
            } else if b.active || hovered || expanded {
                0xffffff
            } else {
                0xdbdee1
            },
            1.,
        )),
        radius: Some(4.),
        text_size: Some(if matches!(b.control, Control::Space(_)) {
            12.
        } else if select || favorite || tool {
            font
        } else if close {
            13.
        } else {
            18.
        }),
        ..Style::default()
    };
    if favorite || matches!(b.control, Control::Divider(_) | Control::Space(_)) {
        // SAFETY: current control owns the children and the optional overlay.
        unsafe { feedback(builders, b.control, false, &mut children, &mut style) };
    }
    let block = Block {
        style,
        click: (!panel.passive && !matches!(b.control, Control::Rule | Control::Gap)).then_some(
            Click {
                id,
                key: KEYS + b.control.key(),
            },
        ),
        hover: Hover::Lift {
            group: id,
            until: if b.active {
                1.0
            } else if close {
                0.68
            } else {
                0.86
            },
        },
        children: &children,
        ..Block::default()
    };
    // SAFETY: the button is new, its text interned and its click key bounded.
    unsafe { make(builders, block) }
}

pub(super) unsafe fn header(builders: &Builders, panel: &Panel) -> Result<Child, &'static str> {
    let tool = !panel.tools.is_empty();
    let mut children = Vec::new();
    let row = cells(panel);
    let mut it = row.into_iter();
    while let Some((b, width)) = it.next() {
        // SAFETY: only the current row consumes this child.
        let body =
            unsafe { button(builders, b, tool, panel, width) }.ok_or("button unavailable")?;
        if let Control::Edit(Action::Select(slot)) = b.control {
            let (end, space) = it.next().ok_or("missing tab end")?;
            if !matches!(end.control,Control::Edit(Action::Close(s)|Action::Unpin(s)) if s==slot) {
                return Err("invalid tab end");
            }
            // SAFETY: distinct close listener and element within the same container.
            let close =
                unsafe { button(builders, end, false, panel, 16.) }.ok_or("close unavailable")?;
            #[cfg(windows)]
            let over = super::pointer::hovered(b.control) || super::pointer::hovered(end.control);
            #[cfg(not(windows))]
            let over = false;
            let mut parts = vec![body, close];
            let mut style = Style {
                width: Some(Length::Px(width + space)),
                shrink: Some(if panel.viewport == 0 { 1. } else { 0. }),
                radius: Some(4.),
                blocks_hits: true,
                background: if matches!(end.control, Control::Edit(Action::Unpin(_))) && !over {
                    Some(Hsla::rgb(if b.active { 0x524739 } else { 0x332f2b }, 1.))
                } else if b.active {
                    Some(Hsla::rgb(0x393c41, 1.))
                } else {
                    over.then_some(Hsla::rgb(0x303238, 1.))
                },
                ..row_style()
            };
            // SAFETY: the tab and its preview share this render.
            unsafe { feedback(builders, b.control, false, &mut parts, &mut style) };
            let group = Block {
                style,
                children: &parts,
                ..Block::default()
            };
            // SAFETY: both controls have a single parent and the parent clips its children.
            children.push(unsafe { make(builders, group) }.ok_or("tab unavailable")?);
        } else {
            children.push(body);
        }
    }
    let block = Block {
        style: Style {
            wrap: tool,
            ..row_style()
        },
        children: &children,
        ..Block::default()
    };
    // SAFETY: the row takes each button exactly once.
    unsafe { make(builders, block) }.ok_or("row layout unavailable")
}
/// # Safety
/// Builders must belong to this draw. Use a start returned by favorite_rows.
pub(super) unsafe fn bookmark_row(
    builders: &Builders,
    panel: &Panel,
    start: usize,
) -> Result<Child, &'static str> {
    let mut children = Vec::new();
    for (b, width) in panel.cells(start) {
        // SAFETY: the worker assigns disjoint bounded keys to favorites.
        children.push(
            unsafe { button(builders, b, false, panel, width) }.ok_or("favorite unavailable")?,
        );
    }
    let row = Block {
        style: row_style(),
        children: &children,
        ..Block::default()
    };
    // SAFETY: every child is consumed exactly once by this row.
    unsafe { make(builders, row) }.ok_or("favorites layout unavailable")
}
/// # Safety
/// `out` is the writable result of the matched GPUI render closure. Builders
/// are the client's own, on the UI thread before returning the element.
pub(super) unsafe fn mount(
    builders: &Builders,
    memory: &dyn Memory,
    out: usize,
    panel: &Panel,
) -> Result<(), &'static str> {
    if !holds_element(memory, out) {
        return Err("unrecognized chat element");
    }
    let mut rows = Vec::new();
    if !panel.strip.is_empty() {
        // SAFETY: active builders, validated panel.
        rows.push(unsafe { header(builders, panel) }?);
    }
    #[cfg(any(windows, test))]
    if panel.favorites.is_empty() && !panel.hide_fav && super::drag::tab_drag() {
        let style = Style {
            height: Some(Length::Px(if panel.compact { 22. } else { 28. })),
            text_size: Some(12.),
            background: Some(Hsla::rgb(
                if super::drag::cue(Control::More).is_some() {
                    0x4752c4
                } else {
                    0x303238
                },
                0.9,
            )),
            justify: Some(Justify::Center),
            ..row_style()
        };
        let text = intern(&panel.menu[62]).ok_or("drop label unavailable")?;
        // SAFETY: passive temporary target owned by this render.
        rows.push(
            unsafe {
                make(
                    builders,
                    Block {
                        style,
                        children: &[Child::Text(text)],
                        ..Block::default()
                    },
                )
            }
            .ok_or("drop row unavailable")?,
        );
    }
    for start in panel.favorite_rows() {
        // SAFETY: active builders, validated page.
        rows.push(unsafe { bookmark_row(builders, panel, start) }?);
    }
    if let Some(notice) = &panel.notice {
        let block = Block {
            style: Style {
                text_size: Some(12.0),
                ..row_style()
            },
            children: &[Child::Text(intern(notice).ok_or("text table full")?)],
            ..Block::default()
        };
        // SAFETY: the notice only takes its own static text.
        rows.push(unsafe { make(builders, block) }.ok_or("notice layout unavailable")?);
    }
    if rows.is_empty() {
        return Ok(());
    }
    let root = Block {
        id: Some("phoecord-channel-tabs"),
        style: Style {
            flex: Some(Direction::Column),
            align: None,
            padding: Some(Edges::xy(3.0, 0.0)),
            gap: Some(4.),
            background: Some(Hsla::rgb(0x1e1f22, 1.0)),
            ..row_style()
        },
        children: &rows,
        ..Block::default()
    };
    // SAFETY: takes the rows once and moves the original into the remaining
    // space only once all checks on the root and pane have succeeded.
    let built = unsafe { make(builders, root) }.ok_or("strip layout unavailable")?;
    #[cfg(test)]
    if super::visual::place(built, 0., 0.) {
        return Ok(());
    }
    // SAFETY: out and the builders belong to this draw, and built is unconsumed.
    match unsafe { builders.above_pane(memory, out, built) } {
        Ok(true) => Ok(()),
        _ => Err("incompatible pane layout"),
    }
}

// Coalesce adjacent equal pixels. No arbitrary image URI enters Phoenix.
pub(super) unsafe fn artwork(builders: &Builders, pixels: &[u32]) -> Option<Child> {
    let mut children = vec![];
    for (y, row) in pixels.as_chunks::<10>().0.iter().take(10).enumerate() {
        let mut x = 0;
        while x < 10 {
            let px = row[x];
            let start = x;
            x += 1;
            while x < 10 && row[x] == px {
                x += 1
            }
            if px & 255 == 0 {
                continue;
            }
            let style = Style {
                inset: Some([Some(y as f32 * 1.5), None, None, Some(start as f32 * 1.5)]),
                width: Some(Length::Px((x - start) as f32 * 1.5)),
                height: Some(Length::Px(1.5)),
                background: Some(Hsla::rgb(px >> 8, (px & 255) as f32 / 255.)),
                ..Style::default()
            };
            // SAFETY: each run is new and attached only once.
            children.push(unsafe {
                make(
                    builders,
                    Block {
                        style,
                        ..Block::default()
                    },
                )
            }?);
        }
    }
    let style = Style {
        width: Some(Length::Px(15.)),
        height: Some(Length::Px(15.)),
        shrink: Some(0.),
        ..Style::default()
    };
    // SAFETY: runs belong to this build.
    unsafe {
        make(
            builders,
            Block {
                style,
                children: &children,
                ..Block::default()
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hooks::element::stand_in::{self, Call};
    struct Words(usize, [u64; 4]);
    impl Memory for Words {
        fn read(&self, addr: usize, buf: &mut [u8]) -> bool {
            let Some(word) = addr.checked_sub(self.0).and_then(|n| self.1.get(n / 8)) else {
                return false;
            };
            buf.copy_from_slice(&word.to_le_bytes());
            true
        }
    }

    #[test]
    fn native_tree_contains_the_pane_once_and_rejects_bad_results_before_building() {
        let original = [0x1234_u64, 0x3456, 0x4567, 0];
        let panel = Panel {
            strip: vec![
                Button {
                    label: "#general".into(),
                    control: Control::Edit(Action::Select(2)),
                    active: true,
                },
                Button {
                    label: "×".into(),
                    control: Control::Edit(Action::Close(2)),
                    active: false,
                },
            ],
            ..Panel::default()
        };
        for _ in 0..3 {
            let mut result = original;
            let out = (&raw mut result) as usize;
            stand_in::take();
            // SAFETY: the stand-in writes a four-word element into result.
            unsafe { mount(&stand_in::BUILDERS, &Words(out, original), out, &panel) }.unwrap();
            let calls = stand_in::take();
            assert_ne!(result, original);
            assert_eq!(
                calls
                    .iter()
                    .filter(|c| matches!(c,Call::Push{child,..} if child==&original))
                    .count(),
                1
            );
            assert_eq!(
                calls
                    .iter()
                    .filter(|c| matches!(c,Call::Text{text,..} if text=="#general"))
                    .count(),
                1
            );
            assert!(matches!(calls.last(),Some(Call::IntoAny{out:address,..}) if *address == out));
            // SAFETY: the same buffers, now reporting an unrecognizable slot.
            assert!(
                unsafe { mount(&stand_in::BUILDERS, &Words(out, [0; 4]), out, &panel) }.is_err()
            );
            assert!(stand_in::take().is_empty());
        }
    }
}
