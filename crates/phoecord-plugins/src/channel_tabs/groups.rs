//! The in-client editor for the current channel's bookmark groups.

use super::{bookmarks, clean, say};
use phoecord_core::channel_bookmarks::{
    BOOKMARK_GROUPS, CREATE_GROUP, EDIT_GROUPS, GROUPS_ALIAS, MAX_GROUPS, NEW_BOOKMARK_NAME,
    NEW_GROUP_NAME, RENAME_BOOKMARK, SAVE_BOOKMARK_NAME, group_modal_id, groups_of,
};
use phoecord_core::{ButtonTone, Host, Modal, ModalButton, ModalItem, Val};

fn editor(host: &mut dyn Host, channel: u64, title: &str) -> Option<Modal> {
    let id = group_modal_id(channel);
    let Some(bookmark) = bookmarks(host)
        .into_iter()
        .find(|bookmark| bookmark.channel == channel)
    else {
        host.close_modal(&id);
        say(host, "channel_tabs-bookmark-first", &[]);
        return None;
    };
    let name = clean(&bookmark.name).unwrap_or_else(|| channel.to_string());
    Some(Modal::new(id, host.t(title, &[])).text(name))
}

fn open(host: &mut dyn Host, modal: Modal) {
    let modal = modal.button(ModalButton::new("close", host.t("channel_tabs-close", &[])));
    if host.open_modal(modal).is_err() {
        say(host, "channel_tabs-groups-no-window", &[]);
    }
}

pub(super) fn show(host: &mut dyn Host, channel: u64) {
    let Some(mut modal) = editor(host, channel, "channel_tabs-groups-title") else {
        return;
    };
    let rows = host
        .setting(BOOKMARK_GROUPS)
        .or_else(|| host.setting(GROUPS_ALIAS));
    let rows = rows.as_ref().map(Val::as_list).unwrap_or_default();
    let groups = groups_of(rows.iter().filter_map(Val::as_str));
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
    let rename = ModalButton::new(RENAME_BOOKMARK, host.t("channel_tabs-rename-bookmark", &[]));
    open(host, modal.button(rename.keep_open()));
}

pub(super) fn rename_bookmark(host: &mut dyn Host, channel: u64) {
    let Some(modal) = editor(host, channel, "channel_tabs-rename-bookmark") else {
        return;
    };
    let modal = modal
        .field(
            NEW_BOOKMARK_NAME,
            host.t("channel_tabs-new-bookmark-name", &[]),
        )
        .button(
            ModalButton::new(
                SAVE_BOOKMARK_NAME,
                host.t("channel_tabs-save-bookmark-name", &[]),
            )
            .tone(ButtonTone::Primary)
            .keep_open(),
        )
        .button(
            ModalButton::new(EDIT_GROUPS, host.t("channel_tabs-groups-title", &[])).keep_open(),
        );
    open(host, modal);
}
