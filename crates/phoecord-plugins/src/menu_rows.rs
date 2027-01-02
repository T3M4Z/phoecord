//! MenuRows: hide the client's own rows of the message, user, channel and server menus, or put
//! some first in their group, by the rows' ids (`copy-link`, `reply`, `user-profile`,
//! `mark-as-read`, ...).
//!
//! The loader does it, where it puts PhoeCord's own entries into a built menu
//! (`phoecord_loader::hooks::context_menu::rows`): this plugin is the switch and the settings,
//! and reacts to no traffic. Settings (`[plugins.menu_rows]`, off by default), per menu a list of
//! ids to hide and a list to put first: `messageHidden`, `messageFirst`, `userHidden`,
//! `userFirst`, `channelHidden`, `channelFirst`, `serverHidden`, `serverFirst`. An id the menu does
//! not have changes nothing, and a row nobody named stays where the client put it. The loader
//! writes each menu's ids to `loader.log` once (`menu rows: the message menu's rows: ...`), so
//! the ids of a newer client can be read there. Changes apply within a few seconds.

use phoecord_core::{Event, EventKind, Host, Manifest, Plugin, Verdict};

pub const PLUGIN_ID: &str = "menu_rows";

/// The settings, per menu: the ids to hide, the ids to put first.
pub const SETTINGS: [(&str, &str); 4] = [
    ("messageHidden", "messageFirst"),
    ("userHidden", "userFirst"),
    ("channelHidden", "channelFirst"),
    ("serverHidden", "serverFirst"),
];

pub struct MenuRows {
    manifest: Manifest,
}

impl MenuRows {
    pub fn new() -> MenuRows {
        let mut m = Manifest::new(
            PLUGIN_ID,
            "MenuRows",
            env!("CARGO_PKG_VERSION"),
            "Hide the client's own context menu rows or put some first (Phoenix)",
        );
        m.layers = vec![phoecord_core::Layer::Ui];
        m.authors = vec!["Cheterin Group".into()];
        MenuRows { manifest: m }
    }
}

impl Default for MenuRows {
    fn default() -> Self {
        Self::new()
    }
}

impl Plugin for MenuRows {
    fn manifest(&self) -> &Manifest {
        &self.manifest
    }

    /// The loader changes the menus; nothing in the traffic changes.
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
    fn it_is_a_switch_with_settings_only() {
        let p = MenuRows::new();
        assert_eq!(p.manifest().id, PLUGIN_ID);
        assert!(!p.wants(&EventKind::Dispatch { name: "READY" }));
        let specs = crate::settings::specs(PLUGIN_ID);
        let keys: Vec<&str> = specs.iter().map(|s| s.key.as_str()).collect();
        for (hidden, first) in SETTINGS {
            assert!(keys.contains(&hidden) && keys.contains(&first), "{keys:?}");
        }
    }
}
