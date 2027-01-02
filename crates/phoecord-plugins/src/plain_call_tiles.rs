//! PlainCallTiles: the coloured tiles of a call, and what is behind them, in one plain colour.
//!
//! This plugin is the switch and its settings. The loader lays [`rules`], element rules, over the
//! theme (`phoecord-loader` `worker.rs`, the theme's live reload), so it follows `config.toml`
//! without a restart. The user's own Quick CSS comes after and wins.

use phoecord_core::{Event, EventKind, Host, Manifest, Plugin, Verdict};

pub const PLUGIN_ID: &str = "plain_call_tiles";
/// The colour, `#rgb` or `#rrggbb`.
pub const SETTING_COLOR: &str = "color";
/// Whether the call's background behind the tiles takes it too.
pub const SETTING_BACKGROUND: &str = "callBackground";
pub const BLACK: &str = "#000000";

/// `text` when it is `#rgb` or `#rrggbb`, else black: nothing else goes into the CSS.
pub fn colour(text: &str) -> &str {
    let text = text.trim();
    let digits = text.strip_prefix('#').unwrap_or_default();
    if matches!(digits.len(), 3 | 6) && digits.bytes().all(|b| b.is_ascii_hexdigit()) {
        text
    } else {
        BLACK
    }
}

/// The element rules: a tile's own box (its element id is `call-tile-…-focus-…`), and with
/// `background` the box that holds the tiles.
pub fn rules(color: &str, background: bool) -> String {
    let color = colour(color);
    let mut css = format!("#call-tile-*-focus-* {{ background: {color}; }}\n");
    if background {
        css.push_str(&format!("#call-tiles {{ background: {color}; }}\n"));
    }
    css
}

pub struct PlainCallTiles {
    manifest: Manifest,
}

impl PlainCallTiles {
    pub fn new() -> PlainCallTiles {
        let mut m = Manifest::new(
            PLUGIN_ID,
            "PlainCallTiles",
            env!("CARGO_PKG_VERSION"),
            "Call tiles in one plain colour",
        );
        m.layers = vec![phoecord_core::Layer::Ui];
        m.authors = vec!["Cheterin Group".into()];
        PlainCallTiles { manifest: m }
    }
}

impl Default for PlainCallTiles {
    fn default() -> Self {
        Self::new()
    }
}

impl Plugin for PlainCallTiles {
    fn manifest(&self) -> &Manifest {
        &self.manifest
    }

    /// The loader paints; nothing in the traffic changes.
    fn wants(&self, _: &EventKind) -> bool {
        false
    }

    fn on_event(&self, _: &mut dyn Host, _: Event<'_>) -> Verdict {
        Verdict::Pass
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_hex_colour_reaches_the_rules() {
        assert_eq!(colour(" #1a2B3c "), "#1a2B3c");
        assert_eq!(colour("#000"), "#000");
        for bad in ["red", "#12", "#12345g", "#000; } #x { display: none", "💥"] {
            assert_eq!(colour(bad), BLACK, "{bad}");
        }
    }

    #[test]
    fn the_background_is_optional() {
        assert_eq!(
            rules("#111111", false),
            "#call-tile-*-focus-* { background: #111111; }\n"
        );
        assert!(rules("", true).contains("#call-tiles { background: #000000; }"));
        assert!(!PlainCallTiles::new().wants(&EventKind::Dispatch { name: "READY" }));
    }
}
