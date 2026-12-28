//! The in-client editor for the current channel's bookmark groups.

use super::{bookmarks, clean, say};
use phoecord_core::channel_bookmarks::{
    BOOKMARK_GROUPS, CREATE_GROUP, GROUPS_ALIAS, MAX_GROUPS, NEW_GROUP_NAME, group_modal_id,
    groups_of,
};
use phoecord_core::{ButtonTone, Host, Modal, ModalButton, ModalItem, Val};

pub(super) fn show(host: &mut dyn Host, channel: u64) {
    let id = group_modal_id(channel);
    let Some(bookmark) = bookmarks(host)
        .into_iter()
        .find(|bookmark| bookmark.channel == channel)
    else {
        host.close_modal(&id);
        return say(host, "channel_tabs-bookmark-first", &[]);
    };
    let rows = host
        .setting(BOOKMARK_GROUPS)
        .or_else(|| host.setting(GROUPS_ALIAS));
    let rows = rows.as_ref().map(Val::as_list).unwrap_or_default();
    let groups = groups_of(rows.iter().filter_map(Val::as_str));
    let title = host.t("channel_tabs-groups-title", &[]);
    let name = clean(&bookmark.name).unwrap_or_else(|| channel.to_string());
    let mut modal = Modal::new(id, title).text(name);
    if groups.is_empty() {
        modal = modal.with(ModalItem::Muted(host.t("channel_tabs-groups-empty", &[])));
    } else {
        modal = modal.with(ModalItem::Muted(
            host.t("channel_tabs-groups-instructions", &[]),
        ));
    }
    if groups.len() < MAX_GROUPS {
        modal = modal.field(NEW_GROUP_NAME, host.t("channel_tabs-new-group-name", &[]));
        modal = modal.button(
            ModalButton::new(CREATE_GROUP, host.t("channel_tabs-create-group", &[]))
                .tone(ButtonTone::Primary)
                .keep_open(),
        );
    }
    for group in groups {
        let selected = group.channels.contains(&channel);
        let mode = if selected { "remove" } else { "add" };
        modal = modal.with(ModalItem::Entry {
            action: format!("{mode}:{}", group.name),
            label: group.name,
            color: None,
            icon: None,
            selected,
        });
    }
    modal = modal.button(ModalButton::new("close", host.t("channel_tabs-close", &[])));
    if host.open_modal(modal).is_err() {
        say(host, "channel_tabs-groups-no-window", &[]);
    }
}
