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
    bar::{Button, Control, Panel},
};

fn row_style() -> Style {
    Style {
        flex: Some(Direction::Row),
        align: Some(Align::Center),
        width: Some(Length::Fraction(1.0)),
        min_width: Some(Length::Px(0.0)),
        gap: Some(2.0),
        shrink: Some(0.0),
        clip: true,
        ..Style::default()
    }
}

/// # Safety
/// All builders and their layout belong to this client. Called only inside
/// the current render on the UI thread, each child consumed once.
unsafe fn make(builders: &Builders, block: Block<'_>) -> Option<Child> {
    // SAFETY: the caller passes only this draw's children.
    let built = unsafe { builders.block(&block) }.ok()?;
    (built.styled && (block.click.is_none() || built.clickable)).then_some(built.element)
}

unsafe fn button(builders: &Builders, b: &Button, tool: bool, compact: bool) -> Option<Child> {
    let select = matches!(b.control, Control::Edit(Action::Select(_)));
    let favorite = matches!(b.control, Control::OpenFavorite(_));
    let close = matches!(
        b.control,
        Control::Edit(Action::Close(_) | Action::Unpin(_))
    );
    let id = intern(&format!("phoecord-tab-{}", b.control.key()))?;
    let text = Child::Text(intern(&b.label)?);
    let background = if b.active {
        Some(Hsla::rgb(0x808080, 0.32))
    } else if favorite || close || (!select && !tool) {
        None
    } else {
        Some(Hsla::rgb(0x808080, 0.11))
    };
    let style = Style {
        flex: Some(Direction::Row),
        align: Some(Align::Center),
        justify: Some(if select || favorite {
            Justify::Start
        } else {
            Justify::Center
        }),
        width: if select {
            Some(Length::Px(if compact { 132.0 } else { 200.0 }))
        } else if tool || favorite {
            None
        } else {
            Some(Length::Px(if close { 24.0 } else { 30.0 }))
        },
        height: Some(Length::Px(if compact {
            22.0
        } else if favorite {
            28.0
        } else {
            32.0
        })),
        min_width: Some(Length::Px(0.0)),
        grow: None,
        shrink: Some(if select || favorite { 1.0 } else { 0.0 }),
        clip: true,
        padding: Some(Edges::xy(
            if tool {
                7.0
            } else if select {
                4.0
            } else {
                0.0
            },
            0.0,
        )),
        background,
        radius: Some(4.0),
        text_size: Some(if select || favorite || tool {
            if compact { 12.0 } else { 13.0 }
        } else {
            16.0
        }),
        ..Style::default()
    };
    let block = Block {
        style,
        click: Some(Click {
            id,
            key: KEYS + b.control.key(),
        }),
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
        children: &[text],
        ..Block::default()
    };
    // SAFETY: the button is new, its text interned and its click key bounded.
    unsafe { make(builders, block) }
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
        let tool = !panel.tools.is_empty();
        let mut children = Vec::new();
        for b in panel.visible() {
            // SAFETY: built on this thread during this render.
            children.push(
                unsafe { button(builders, b, tool, panel.compact) }
                    .ok_or("button, style or click unavailable")?,
            );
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
        rows.push(unsafe { make(builders, block) }.ok_or("row layout unavailable")?);
    }
    if !panel.favorites.is_empty() {
        let mut children = Vec::new();
        for b in &panel.favorites {
            // SAFETY: the worker assigns disjoint bounded keys to favorites.
            children.push(
                unsafe { button(builders, b, false, panel.compact) }
                    .ok_or("favorite unavailable")?,
            );
        }
        let row = Block {
            style: row_style(),
            children: &children,
            ..Block::default()
        };
        // SAFETY: every child is consumed exactly once by this row.
        rows.push(unsafe { make(builders, row) }.ok_or("favorites layout unavailable")?);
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
            padding: Some(Edges::xy(6.0, 1.0)),
            background: Some(Hsla::rgb(0x808080, 0.06)),
            ..row_style()
        },
        children: &rows,
        ..Block::default()
    };
    // SAFETY: takes the rows once and moves the original into the remaining
    // space only once all checks on the root and pane have succeeded.
    let built = unsafe { make(builders, root) }.ok_or("strip layout unavailable")?;
    // SAFETY: out and the builders belong to this draw, and built is unconsumed.
    match unsafe { builders.above_pane(memory, out, built) } {
        Ok(true) => Ok(()),
        _ => Err("incompatible pane layout"),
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
