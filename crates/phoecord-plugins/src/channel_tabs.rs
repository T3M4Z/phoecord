//! ChannelTabs (P.86). The loader owns the pane and handles this local menu
//! action on both transports. No dispatch subscription, REST call or WIT change.

use phoecord_core::{Event, EventKind, Host, Manifest, MenuEntry, MenuKind, Plugin, Verdict};

pub const BUILD: &str = env!("CHANNEL_TABS_BUILD");
pub const ID: &str = "channel_tabs";
pub const DM_MENU: &str = "dm_tabs";
pub const MENU: &str = "open_in_tab";

pub type Toggle = (&'static str, bool, &'static str);
pub const MENU_CLICK: &str = "activeMenuClick";
pub const MENU_CLICKS: [&str; 3] = ["Ctrl", "Ctrl+Shift", "Off"];
pub const OPEN_NEW: Toggle = ("newTabOnNavigate", false, "channel-tabs-auto");
pub const RESTORE: Toggle = ("restoreSelected", false, "channel-tabs-restore");
pub const UNREAD: Toggle = ("showUnread", true, "channel-tabs-unread");
pub const COMPACT_PINS: Toggle = ("compactPinned", false, "channel-tabs-compact-pins");
pub const COMPACT: Toggle = ("compact", false, "channel-tabs-compact");
pub const TRACE: Toggle = ("diagnostics", false, "channel-tabs-diagnostics");
pub const NAV: Toggle = ("showNavButtons", true, "channel-tabs-nav");
pub const FAV_BAR: Toggle = ("showFavBar", true, "channel-tabs-fav-bar");
pub const PRIVACY: Toggle = ("privacyMode", false, "channel-tabs-privacy");
pub const DRAG_LIST: Toggle = ("dragList", true, "channel-tabs-drag-list");
pub const QUICK_SAVE: Toggle = ("showSaveCurrent", false, "channel-tabs-quick-save");
pub const HUB: Toggle = ("showWorkspaceButton", true, "channel-tabs-show-hub");
pub const FIT: Toggle = ("fitTabWidths", false, "channel-tabs-fit");
pub const OPTIONS: &[Toggle] = &[
    HUB,
    FIT,
    OPEN_NEW,
    RESTORE,
    UNREAD,
    COMPACT,
    COMPACT_PINS,
    DRAG_LIST,
    QUICK_SAVE,
    NAV,
    FAV_BAR,
    PRIVACY,
    TRACE,
];

pub const SHORTCUTS: [(&str, &str, &str); 8] = [
    ("closeShortcut", "Ctrl+W", "channel-tabs-key-close"),
    ("nextShortcut", "Ctrl+E", "channel-tabs-key-next"),
    ("previousShortcut", "Ctrl+Q", "channel-tabs-key-prev"),
    ("newShortcut", "Ctrl+T", "channel-tabs-key-new"),
    ("searchShortcut", "Ctrl+Shift+P", "channel-tabs-key-hub"),
    (
        "nextSpaceShortcut",
        "Ctrl+Shift+PageDown",
        "channel-tabs-key-next-space",
    ),
    (
        "previousSpaceShortcut",
        "Ctrl+Shift+PageUp",
        "channel-tabs-key-prev-space",
    ),
    ("reopenShortcut", "Ctrl+Shift+T", "channel-tabs-key-reopen"),
];

pub struct ChannelTabs(Manifest);

impl Default for ChannelTabs {
    fn default() -> Self {
        let mut m = Manifest::new(
            ID,
            "ChannelTabs",
            BUILD,
            "Open channels and direct messages in tabs above the chat",
        );
        m.authors = vec!["PhoeCord contributors".into()];
        m.layers = vec![phoecord_core::Layer::Ui];
        m.menu = vec![
            MenuEntry::new(DM_MENU, "channel-tabs-dm-native")
                .with_icon("Copy")
                .in_menu(MenuKind::User),
            MenuEntry::new(MENU, "channel-tabs-native")
                .with_icon("Copy")
                .in_menu(MenuKind::Channel),
        ];
        Self(m)
    }
}

impl Plugin for ChannelTabs {
    fn manifest(&self) -> &Manifest {
        &self.0
    }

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
    fn native_only_and_no_unsolicited_navigation_by_default() {
        let tabs = ChannelTabs::default();
        assert_eq!(tabs.manifest().id, ID);
        assert_eq!(tabs.manifest().version, BUILD);
        assert_eq!(
            BUILD.split_once('+').unwrap().0,
            include_str!("../channel-tabs.version").trim()
        );

        assert!(!tabs.wants(&EventKind::Dispatch { name: "READY" }));
        let settings = crate::settings::specs(ID);
        assert_eq!(settings.len(), OPTIONS.len() + SHORTCUTS.len() + 1);
        assert_eq!(
            settings
                .iter()
                .find(|s| s.key == "restoreSelected")
                .unwrap()
                .default,
            phoecord_core::Val::Bool(false)
        );
    }
}
