//! The parts of Discord's window that plugins hide (`hide` in `plugin.toml`,
//! [`phoecord_core::HidePart`]): element rules of PhoeCord's own over the theme's
//! ([`element_rules::set_own`]), as CollapsibleUI hides the message box's buttons. No hook or
//! locator of its own.
//!
//! One thread ([`start`]) asks which parts the running plugins hide, the engine of an in-process
//! launch or else the proxy, and puts the rules in or takes them out: a plugin switched on or off,
//! installed or removed counts without a restart. A part the built-in HideComposerButtons hides
//! stays hidden by its own patch whatever is asked here.

use crate::hooks::element_rules::{self, refresh};
use crate::log::Logger;
use crate::theme::elements::Elements;
use phoecord_core::HidePart;
use std::collections::BTreeMap;
use std::fmt::Write;
use std::sync::Arc;
use std::time::Duration;

/// How often the parts are asked for.
const EVERY: Duration = Duration::from_secs(2);

/// Discord's containers of `part`, as element rules' selectors.
fn selectors(part: HidePart) -> &'static str {
    match part {
        // On 2.0.102170 the button has no ID of its own: it is the container of the component
        // `GiftIcon`, alone or inside PhoeCord's row of buttons. The IDs are other builds'.
        HidePart::Gift => {
            "#composer-scroller GiftIcon > div, #composer-scroller #gift, \
             #composer-scroller #gift-button.wrap"
        }
        HidePart::Gif => "#composer-scroller #gif",
        HidePart::Stickers => "#composer-scroller #sticker",
        HidePart::Emoji => "#composer-scroller #emoji",
        HidePart::Apps => "#composer-scroller #apps",
        // A part this loader has no rule for yet.
        _ => "",
    }
}

/// The rules that hide `parts`; `None` for none.
fn css(parts: &[HidePart]) -> Option<String> {
    let mut css = String::new();
    for ids in parts
        .iter()
        .map(|p| selectors(*p))
        .filter(|s| !s.is_empty())
    {
        let _ = writeln!(css, "{ids} {{ display: none; }}");
    }
    (!css.is_empty()).then_some(css)
}

/// The names in words, for the log.
fn listed(parts: &[HidePart]) -> String {
    parts
        .iter()
        .map(|p| p.name())
        .collect::<Vec<_>>()
        .join(", ")
}

/// The parts the plugins hide now; `None` when nobody could be asked.
fn asked() -> Option<Vec<String>> {
    if let Some(transport) = crate::worker::in_process() {
        return Some(transport.hidden_parts());
    }
    let pipe = crate::pipe::current_pipe_name().ok()?;
    match crate::pipe::request(&pipe, &crate::ipc::Msg::PartsGet { id: 1 }) {
        Ok(crate::ipc::Msg::PartsHidden { parts, .. }) => Some(parts),
        _ => None,
    }
}

/// Starts the thread. Call once, after [`element_rules::start`].
pub fn start(log: &Logger) {
    let spawned = std::thread::Builder::new()
        .name("phoecord-plugin-parts".into())
        .spawn(run);
    if let Err(e) = spawned {
        log.log(&format!(
            "plugin parts: off, the thread did not start ({e})"
        ));
    }
}

fn run() {
    let log = Logger::from_env();
    let mut now: Vec<HidePart> = Vec::new();
    let mut said = false;
    loop {
        std::thread::sleep(EVERY);
        // No answer (the proxy is busy or restarting): what is hidden stays.
        let Some(names) = asked() else {
            continue;
        };
        let parts: Vec<HidePart> = names
            .iter()
            .filter_map(|n| HidePart::from_name(n))
            .collect();
        if parts == now {
            continue;
        }
        if let Some(why) = element_rules::unusable() {
            // `not started` passes: the locators may still be running.
            if why != "not started" && !said {
                log.log(&format!(
                    "plugin parts: {} cannot be hidden on this Discord ({why}); the plugins run",
                    listed(&parts)
                ));
                said = true;
            }
            continue;
        }
        let own = css(&parts).map(|css| {
            Arc::new(Elements::parse(
                std::slice::from_ref(&css),
                &BTreeMap::new(),
            ))
        });
        element_rules::set_own(element_rules::Owner::PluginParts, own, &log);
        refresh::want_frame();
        log.log(&match parts.as_slice() {
            [] => "plugin parts: no rules, nothing is asked to be hidden".to_string(),
            // Whether a rule meets anything shows only as Discord draws.
            parts => format!("plugin parts: rules in to hide {}", listed(parts)),
        });
        now = parts;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::elements::props::Prop;
    use crate::theme::elements::selector::{Level, Target};

    /// Whether the rules of `css` take away the container at the end of `path` (a line of a
    /// recorded `element-paths.txt`).
    fn hides(css: &Elements, path: &str) -> bool {
        let path: Vec<Level> = path
            .split(" > ")
            .map(|name| match name.split(":nth").next() {
                Some("div") | None => Level::EMPTY,
                Some(name) => Level {
                    name: name.as_bytes(),
                    ..Level::EMPTY
                },
            })
            .collect();
        css.dark.rules.iter().any(|rule| {
            rule.selector.target() == Target::Div
                && rule.selector.matches(&path)
                && rule.props.contains(&Prop::Hidden)
        })
    }

    fn parsed(parts: &[HidePart]) -> Elements {
        let css = css(parts).expect("rules");
        Elements::parse(&[css], &BTreeMap::new())
    }

    #[test]
    fn every_part_has_a_rule_of_its_own_and_none_reaches_another() {
        for part in HidePart::ALL {
            let rules = parsed(&[part]);
            assert!(!rules.dark.rules.is_empty(), "{part:?}");
            for other in HidePart::ALL {
                let id = match other {
                    HidePart::Stickers => "sticker",
                    other => other.name(),
                };
                assert_eq!(
                    hides(&rules, &format!("composer-scroller > div > {id}")),
                    other == part,
                    "{part:?} {other:?}"
                );
            }
        }
        assert!(hides(
            &parsed(&[HidePart::Gift]),
            "composer-scroller > div > gift-button.wrap"
        ));
        assert_eq!(css(&[]), None);
    }

    /// Paths recorded live on Windows Stable 2.0.102170, with PhoeCord's own buttons and without.
    #[test]
    fn the_gift_rule_meets_discords_button_and_none_of_ours() {
        const ROW: &str = "composer-scroller > div:nth-child(1) > div:nth-child(3)";
        const GIFT: &str = "discord_desktop_features_ui::gift_icon::GiftIcon > {}-{}";
        let rules = parsed(&[HidePart::Gift]);
        let ours = format!("{ROW} > phoecord-chat-bar-buttons");
        assert!(hides(&rules, &format!("{ROW} > {GIFT}")));
        assert!(hides(
            &rules,
            &format!("{ours} > div:nth-child(2) > {GIFT}")
        ));
        for kept in [
            ROW.to_string(),
            ours.clone(),
            format!("{ours} > div:nth-child(2)"),
            format!(
                "{ours} > div:nth-child(1) > div:nth-child(2) > div > \
                 chat-bar-silent_message_toggle-toggle"
            ),
            format!("{ROW} > {GIFT} > mana_foundation::leaf::Leaf"),
        ] {
            assert!(!hides(&rules, &kept), "{kept}");
        }
        for part in HidePart::ALL.into_iter().filter(|p| *p != HidePart::Gift) {
            assert!(
                !hides(&parsed(&[part]), &format!("{ROW} > {GIFT}")),
                "{part:?}"
            );
        }
    }

    /// Against paths recorded on 2.0.101989. The gift button is in none of them.
    #[test]
    fn the_rules_meet_discords_own_buttons() {
        let recorded = include_str!("../theme/modern_glass/element-paths.txt");
        for (part, id) in [
            (HidePart::Gif, "gif"),
            (HidePart::Stickers, "sticker"),
            (HidePart::Emoji, "emoji"),
            (HidePart::Apps, "apps"),
        ] {
            let rules = parsed(&[part]);
            let mut met = 0;
            for line in recorded.lines() {
                let path: Vec<&str> = line.split(" > ").collect();
                let Some(at) = path.iter().position(|name| *name == id) else {
                    continue;
                };
                assert!(hides(&rules, &path[..=at].join(" > ")), "{line}");
                met += 1;
            }
            assert!(met > 0, "{id} was never recorded");
        }
    }
}
