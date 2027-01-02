//! BetterRoleContext: more entries in a role's right-click menu (Vencord: BetterRoleContext).
//!
//! Ported from Vencord `src/plugins/betterRoleContext/index.tsx` (GPL-3.0-or-later, Copyright (c)
//! 2024 Vendicated and contributors; authors Ven, goodbee, nightmaresan). Around "Copy Role ID"
//! it puts "Edit Role" (for who may manage roles), "Copy Role Color" (for a role with a colour)
//! and "View Role Icon" (for a role with a picture, in the format of `roleIconFileFormat`).
//!
//! The entries are drawn and answered by the loader, in the client's own role menus
//! (`phoecord_loader::hooks::role_menu`, Windows with Discord 2.0.x). This plugin feeds the names
//! model they read ([`crate::names::Names::role`]) and opens a role's picture in the browser when
//! the picture's window asks for it.
//!
//! Two other plugins have an entry in the same menus ([`Entry::plugins`]): BetterRoleDot the role's
//! colour, PermissionsViewer the role's permissions.
//!
//! Not ported: "View Role Members" (its list needs a request of its own), and a menu on the member
//! list's role headers, where the client has none.

use crate::names::{EVENTS, Names, RoleFacts, plausible_hash, shared_names};
use crate::state::is_one_of;
use crate::{better_role_dot, outside, permissions_viewer};
use phoecord_core::{
    ButtonTone, Event, EventKind, Host, Manifest, Modal, ModalButton, ModalItem, Plugin, UiEvent,
    Verdict,
};
use std::sync::Arc;

pub const PLUGIN_ID: &str = "better_role_context";
/// The setting for the picture's format.
pub const KEY_FORMAT: &str = "roleIconFileFormat";
/// The formats it offers, the first being the default.
pub const FORMATS: [&str; 3] = ["png", "webp", "jpg"];

/// The window of a role's picture, its buttons, and the picture's side in it, as Vencord's.
const WINDOW: &str = "role_icon";
const OPEN: &str = "open:";
const CLOSE: &str = "close";
pub const SIDE: u32 = 128;

/// An entry added to a role's menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Entry {
    EditRole,
    CopyColor,
    ViewPermissions,
    ViewIcon,
    ViewMembers,
}

impl Entry {
    pub const ALL: [Entry; 5] = [
        Entry::EditRole,
        Entry::CopyColor,
        Entry::ViewPermissions,
        Entry::ViewIcon,
        Entry::ViewMembers,
    ];

    /// The plugins that ask for it, one being on is enough. The first has its label.
    pub fn plugins(self) -> &'static [&'static str] {
        match self {
            Entry::CopyColor => &[PLUGIN_ID, better_role_dot::ID],
            Entry::ViewPermissions => &[permissions_viewer::PLUGIN_ID],
            Entry::EditRole | Entry::ViewIcon | Entry::ViewMembers => &[PLUGIN_ID],
        }
    }

    /// The label's key in the strings of the first of [`Entry::plugins`].
    pub fn label(self) -> &'static str {
        match self {
            Entry::EditRole => "menu-edit-role",
            Entry::CopyColor => "menu-copy-role-color",
            Entry::ViewPermissions => "menu-view-permissions",
            Entry::ViewIcon => "menu-view-role-icon",
            Entry::ViewMembers => "menu-view-role-members",
        }
    }

    /// The client's icon beside it: a pencil, a palette and a picture, as Vencord draws them, and the
    /// shield of PermissionsViewer's other entries.
    pub fn icon(self) -> &'static str {
        match self {
            Entry::EditRole => "Pencil",
            Entry::CopyColor => "PaintPalette",
            Entry::ViewPermissions => "ShieldLock",
            Entry::ViewIcon => "Image",
            Entry::ViewMembers => "Group",
        }
    }
}

/// The entries before and after "Copy Role ID" for `role`, in Vencord's order, of the plugins that
/// are `on`. `permissions`: the role's permissions are known. `editable`: the menu has no entry of
/// its own that opens the role's settings.
pub fn entries(
    role: Option<&RoleFacts>,
    permissions: bool,
    editable: bool,
    on: impl Fn(&str) -> bool,
) -> (Vec<Entry>, Vec<Entry>) {
    let applies = |entry: &Entry| {
        entry.plugins().iter().any(|plugin| on(plugin))
            && match entry {
                Entry::EditRole => editable && role.is_some_and(|r| r.can_edit),
                Entry::CopyColor => role.is_some_and(|r| r.color != 0),
                Entry::ViewPermissions => permissions,
                Entry::ViewIcon => role.is_some_and(|r| r.icon.is_some()),
                Entry::ViewMembers => role.is_some(),
            }
    };
    Entry::ALL
        .into_iter()
        .filter(applies)
        .partition(|entry| !matches!(entry, Entry::ViewIcon | Entry::ViewMembers))
}

/// The format `value` names; anything else is the default.
pub fn format_of(value: Option<&str>) -> &'static str {
    FORMATS
        .into_iter()
        .find(|format| value == Some(*format))
        .unwrap_or(FORMATS[0])
}

/// The link of a role's picture.
pub fn icon_url(role: u64, hash: &str, format: &str) -> String {
    format!("https://cdn.discordapp.com/role-icons/{role}/{hash}.{format}")
}

/// The most members the window lists.
const MEMBERS_SHOWN: usize = 100;
const MEMBERS_WINDOW: &str = "role_members";

/// The window of the members seen with a role; `t` looks a string of this plugin up, with its
/// `{ $count }`.
pub fn members_window(t: impl Fn(&str, &[(&str, &str)]) -> String, names: &[String]) -> Modal {
    let count = names.len().to_string();
    let mut modal = Modal::new(MEMBERS_WINDOW, t(Entry::ViewMembers.label(), &[])).with(
        ModalItem::Muted(t("window-members-seen", &[("count", &count)])),
    );
    let shown: Vec<&str> = names
        .iter()
        .take(MEMBERS_SHOWN)
        .map(String::as_str)
        .collect();
    if !shown.is_empty() {
        modal = modal.text(shown.join("\n"));
    }
    if names.len() > MEMBERS_SHOWN {
        let more = (names.len() - MEMBERS_SHOWN).to_string();
        modal = modal.with(ModalItem::Muted(t(
            "window-members-more",
            &[("count", &more)],
        )));
    }
    modal.button(ModalButton::new(CLOSE, t("window-close", &[])))
}

/// The window with a role's picture; `t` looks a string of this plugin up.
pub fn window(t: impl Fn(&str) -> String, role: u64, hash: &str, format: &str) -> Modal {
    let url = icon_url(role, hash, format);
    Modal::new(WINDOW, t(Entry::ViewIcon.label()))
        .image(url.clone(), SIDE, SIDE)
        .with(ModalItem::Muted(url))
        .button(
            ModalButton::new(format!("{OPEN}{role}/{hash}.{format}"), t("window-open"))
                .tone(ButtonTone::Primary)
                .keep_open(),
        )
        .button(ModalButton::new(CLOSE, t("window-close")))
}

/// The link the window's button `action` opens; `None` for any other action. The window is drawn
/// in another process than the one that answers it, so the button names the picture.
fn asked(action: &str) -> Option<String> {
    let (role, file) = action.strip_prefix(OPEN)?.split_once('/')?;
    let (hash, format) = file.split_once('.')?;
    let format = FORMATS.into_iter().find(|known| *known == format)?;
    plausible_hash(hash).then_some(())?;
    Some(icon_url(role.parse().ok()?, hash, format))
}

pub struct BetterRoleContext {
    manifest: Manifest,
    names: Arc<Names>,
}

impl BetterRoleContext {
    pub fn new() -> BetterRoleContext {
        BetterRoleContext::with_model(shared_names())
    }

    pub fn with_model(names: Arc<Names>) -> BetterRoleContext {
        let mut m = Manifest::new(
            PLUGIN_ID,
            "BetterRoleContext",
            env!("CARGO_PKG_VERSION"),
            "Adds options to copy role color / edit role / view role icon when right clicking roles in the user profile",
        );
        m.layers = vec![phoecord_core::Layer::Ui];
        m.authors = vec!["Ven".into(), "goodbee".into(), "nightmaresan".into()];
        m.vencord = Some("BetterRoleContext".into());
        BetterRoleContext { manifest: m, names }
    }
}

impl Default for BetterRoleContext {
    fn default() -> Self {
        Self::new()
    }
}

impl Plugin for BetterRoleContext {
    fn manifest(&self) -> &Manifest {
        &self.manifest
    }

    fn wants_gateway(&self) -> bool {
        true
    }

    fn wants(&self, event: &EventKind) -> bool {
        match event {
            EventKind::Dispatch { name } => is_one_of(name, EVENTS),
            EventKind::Ui { name } => *name == "modal_action",
            _ => false,
        }
    }

    fn on_event(&self, host: &mut dyn Host, event: Event<'_>) -> Verdict {
        match event {
            Event::Dispatch { name, payload, .. } => self.names.observe(name, payload),
            Event::Ui(UiEvent::ModalAction {
                modal: WINDOW,
                action,
            }) => {
                if let Some(url) = asked(action) {
                    let title = host.t(Entry::ViewIcon.label(), &[]);
                    outside::open_or_tell(host, &title, &url);
                }
            }
            _ => {}
        }
        Verdict::Pass
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HASH: &str = "0123456789abcdef0123456789abcdef";

    fn role(color: u32, icon: bool, can_edit: bool) -> RoleFacts {
        RoleFacts {
            guild: 10,
            color,
            icon: icon.then(|| HASH.to_string()),
            can_edit,
            me: Some(1),
        }
    }

    #[test]
    fn the_entries_are_those_that_apply_in_vencords_order() {
        let own = |role, editable| entries(Some(&role), true, editable, |id| id == PLUGIN_ID);
        assert_eq!(
            own(role(255, true, true), true),
            (
                vec![Entry::EditRole, Entry::CopyColor],
                vec![Entry::ViewIcon, Entry::ViewMembers]
            )
        );
        assert_eq!(
            own(role(0, false, false), true),
            (vec![], vec![Entry::ViewMembers])
        );
        // The mention's menu has "Open in Server Settings" already.
        assert_eq!(
            own(role(255, false, true), false),
            (vec![Entry::CopyColor], vec![Entry::ViewMembers])
        );
    }

    #[test]
    fn the_other_plugins_have_their_entry_without_this_one() {
        let known = role(255, true, true);
        let of = |id: &'static str, role, permissions| {
            entries(role, permissions, true, move |on| on == id).0
        };
        let dot = better_role_dot::ID;
        let viewer = permissions_viewer::PLUGIN_ID;
        assert_eq!(of(dot, Some(&known), true), [Entry::CopyColor]);
        assert_eq!(of(viewer, Some(&known), true), [Entry::ViewPermissions]);
        // PermissionsViewer knows the role from its own model.
        assert_eq!(of(viewer, None, true), [Entry::ViewPermissions]);
        assert_eq!(of(viewer, Some(&known), false), []);
        // With both colour plugins on there is one entry.
        let (before, _) = entries(Some(&known), true, false, |_| true);
        assert_eq!(before, [Entry::CopyColor, Entry::ViewPermissions]);
    }

    #[test]
    fn an_unknown_format_is_png() {
        assert_eq!(format_of(Some("jpg")), "jpg");
        assert_eq!(format_of(Some("gif")), "png");
        assert_eq!(format_of(None), "png");
    }

    #[test]
    fn the_windows_button_opens_the_picture_it_shows() {
        let modal = window(|key| key.to_string(), 301, HASH, "webp");
        assert_eq!(modal.check(), Ok(()));
        let url = format!("https://cdn.discordapp.com/role-icons/301/{HASH}.webp");
        assert_eq!(asked(&modal.buttons[0].id), Some(url));
        assert_eq!(asked(&modal.buttons[1].id), None);
    }

    #[test]
    fn a_button_that_names_no_picture_opens_nothing() {
        for bad in [
            format!("open:x/{HASH}.png"),
            format!("open:1/{HASH}.exe"),
            "open:1/../../evil.png".to_string(),
            format!("open:1/{HASH}"),
        ] {
            assert_eq!(asked(&bad), None, "{bad}");
        }
    }
}
