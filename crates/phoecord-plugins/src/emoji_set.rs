//! EmojiSet: your own pictures for Discord's standard emoji.
//!
//! You pick a ZIP of SVG or PNG files named by the emoji's code points, the way the free emoji
//! sets name them (`1f600.svg`, `1F600.png`, `emoji_u1f600.png`, `1f468-1f3fd-200d-1f4bb.svg`,
//! `-` or `_` between code points, in any folder of the ZIP). The loader answers the client's own
//! reading of a standard emoji's picture from the ZIP (`phoecord_loader::hooks::emoji_set`), so
//! the set shows in messages, reactions, the picker, the autocomplete and the message box. An
//! emoji the ZIP lacks keeps Discord's picture. This plugin is the switch and its setting; it
//! reacts to no traffic.
//!
//! `[plugins.emoji_set]`, off by default: `zip`, the path of the ZIP (empty: Discord's pictures).
//! Read when the client starts: a change needs a client restart. Windows and Linux x86-64.

use phoecord_core::{Event, EventKind, Host, Manifest, Plugin, Verdict};

pub const PLUGIN_ID: &str = "emoji_set";
/// The setting with the ZIP's path.
pub const ZIP: &str = "zip";

pub struct EmojiSet {
    manifest: Manifest,
}

impl EmojiSet {
    pub fn new() -> EmojiSet {
        let mut m = Manifest::new(
            PLUGIN_ID,
            "EmojiSet",
            env!("CARGO_PKG_VERSION"),
            "Standard emoji drawn from a ZIP of pictures you pick (Phoenix, restart needed)",
        );
        m.layers = vec![phoecord_core::Layer::Ui];
        m.authors = vec!["Cheterin Group".into()];
        EmojiSet { manifest: m }
    }
}

impl Default for EmojiSet {
    fn default() -> Self {
        Self::new()
    }
}

impl Plugin for EmojiSet {
    fn manifest(&self) -> &Manifest {
        &self.manifest
    }

    fn wants(&self, _event: &EventKind) -> bool {
        false
    }

    fn on_event(&self, _host: &mut dyn Host, _event: Event<'_>) -> Verdict {
        Verdict::Pass
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_a_switch_that_wants_no_traffic() {
        let p = EmojiSet::new();
        assert_eq!(p.manifest().id, PLUGIN_ID);
        assert!(!p.wants(&EventKind::Dispatch { name: "READY" }));
    }
}
