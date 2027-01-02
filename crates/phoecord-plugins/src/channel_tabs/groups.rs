//! The in-client editor for the current channel's bookmark groups.

use super::{bookmarks, clean, say};
use phoecord_core::channel_bookmarks::{
    BOOKMARK_GROUPS, BookmarkGroup, CREATE_FAILED, CREATE_GROUP, EDIT_FAILED, EDIT_GROUP_PREFIX,
    EDIT_GROUPS, GROUPS_ALIAS, GroupEdit, MAX_BOOKMARK_NAME, MAX_GROUPS, NEW_BOOKMARK_NAME,
    NEW_GROUP_NAME, PICK_GROUP_TO_EDIT, REMOVE_GROUP, REMOVE_GROUP_FAILED, RENAME_BOOKMARK,
    RENAME_BOOKMARK_FAILED, RENAME_GROUP_FAILED, REQUEST_REMOVE_GROUP, SAVE_BOOKMARK_NAME,
    SAVE_GROUP_NAME, group_edit_modal, group_edit_target, group_modal_id, groups_of, modal_channel,
};
use phoecord_core::{ButtonTone, Host, Modal, ModalButton, ModalItem, Val};

fn editor(host: &mut dyn Host, channel: u64, title: &str) -> Option<Modal> {
    let id = group_modal_id(channel);
    let bookmark = bookmarks(host)
        .into_iter()
        .find(|bookmark| bookmark.channel == channel)?;
    let name = clean(&bookmark.name).unwrap_or_else(|| channel.to_string());
    Some(Modal::new(id, host.t(title, &[])).text(name))
}

fn bookmark_first(host: &mut dyn Host, channel: u64) {
    host.close_modal(&group_modal_id(channel));
    say(host, "channel_tabs-bookmark-first", &[]);
}

fn open(host: &mut dyn Host, modal: Modal) {
    let modal = modal.button(ModalButton::new("close", host.t("channel_tabs-close", &[])));
    if host.open_modal(modal).is_err() {
        say(host, "channel_tabs-groups-no-window", &[]);
    }
}

pub(super) fn show(host: &mut dyn Host, channel: u64) {
    let groups = read_groups(host);
    let Some(mut modal) = editor(host, channel, "channel_tabs-groups-title") else {
        if groups.is_empty() {
            host.close_modal(&group_modal_id(channel));
        } else {
            choose_group(host, channel, groups, false);
        }
        return;
    };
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
    if !groups.is_empty() {
        let rename = ModalButton::new(PICK_GROUP_TO_EDIT, host.t("channel_tabs-edit-group", &[]));
        modal = modal.button(rename.keep_open());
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

fn read_groups(host: &dyn Host) -> Vec<BookmarkGroup> {
    let rows = host
        .setting(BOOKMARK_GROUPS)
        .or_else(|| host.setting(GROUPS_ALIAS));
    let rows = rows.as_ref().map(Val::as_list).unwrap_or_default();
    groups_of(rows.iter().filter_map(Val::as_str))
}

fn rename_bookmark(host: &mut dyn Host, channel: u64) {
    let Some(modal) = editor(host, channel, "channel_tabs-rename-bookmark") else {
        return bookmark_first(host, channel);
    };
    let modal = modal
        .field(
            NEW_BOOKMARK_NAME,
            host.t("channel_tabs-new-bookmark-name", &[]),
        )
        .button(
            ModalButton::new(SAVE_BOOKMARK_NAME, host.t("channel_tabs-save-name", &[]))
                .tone(ButtonTone::Primary)
                .keep_open(),
        )
        .button(
            ModalButton::new(EDIT_GROUPS, host.t("channel_tabs-groups-title", &[])).keep_open(),
        );
    open(host, modal);
}

fn choose_group(host: &mut dyn Host, channel: u64, groups: Vec<BookmarkGroup>, back: bool) {
    let mut modal = Modal::new(
        group_modal_id(channel),
        host.t("channel_tabs-choose-group-to-edit", &[]),
    );
    for group in groups {
        modal = modal.with(ModalItem::Entry {
            action: format!("{EDIT_GROUP_PREFIX}{}", group.name),
            label: group.name,
            color: None,
            icon: None,
            selected: false,
        });
    }
    if back {
        let back = ModalButton::new(EDIT_GROUPS, host.t("channel_tabs-groups-title", &[]));
        modal = modal.button(back.keep_open());
    }
    open(host, modal);
}

fn edit_group(host: &mut dyn Host, channel: u64, old: &str) {
    if !read_groups(host).iter().any(|group| group.name == old) {
        return say(host, "channel_tabs-group-not-renamed", &[]);
    }
    let modal = Modal::new(
        group_edit_modal(channel, old),
        host.t("channel_tabs-edit-group", &[]),
    )
    .text(old)
    .field(NEW_GROUP_NAME, host.t("channel_tabs-new-group-name", &[]))
    .button(
        ModalButton::new(SAVE_GROUP_NAME, host.t("channel_tabs-save-name", &[]))
            .tone(ButtonTone::Primary)
            .keep_open(),
    )
    .button(
        ModalButton::new(
            REQUEST_REMOVE_GROUP,
            host.t("channel_tabs-remove-group", &[]),
        )
        .tone(ButtonTone::Danger)
        .keep_open(),
    );
    open(host, modal);
}

fn confirm_group_removal(host: &mut dyn Host, channel: u64, group: &str) {
    let modal = Modal::new(
        group_edit_modal(channel, group),
        host.t("channel_tabs-remove-group-confirm", &[]),
    )
    .text(group)
    .button(
        ModalButton::new(REMOVE_GROUP, host.t("channel_tabs-remove-group", &[]))
            .tone(ButtonTone::Danger)
            .keep_open(),
    );
    open(host, modal);
}

pub(super) fn action(host: &mut dyn Host, modal: &str, action: &str) {
    if let Some((channel, group)) = group_edit_target(modal) {
        match action {
            SAVE_GROUP_NAME | REMOVE_GROUP => {
                host.close_modal(modal);
                show(host, channel);
            }
            REQUEST_REMOVE_GROUP => confirm_group_removal(host, channel, group),
            RENAME_GROUP_FAILED => say(host, "channel_tabs-group-not-renamed", &[]),
            REMOVE_GROUP_FAILED => say(host, "channel_tabs-group-not-removed", &[]),
            _ => {}
        }
        return;
    }
    let Some(channel) = modal_channel(modal) else {
        return;
    };
    match action {
        EDIT_FAILED => say(host, "channel_tabs-groups-not-saved", &[]),
        CREATE_FAILED => say(host, "channel_tabs-group-not-created", &[]),
        RENAME_BOOKMARK_FAILED => {
            let max = MAX_BOOKMARK_NAME.to_string();
            say(host, "channel_tabs-bookmark-not-renamed", &[("max", &max)]);
        }
        RENAME_BOOKMARK => rename_bookmark(host, channel),
        PICK_GROUP_TO_EDIT => {
            let groups = read_groups(host);
            choose_group(host, channel, groups, true);
        }
        CREATE_GROUP | SAVE_BOOKMARK_NAME | EDIT_GROUPS => show(host, channel),
        action if GroupEdit::from_action(modal, action).is_some() => show(host, channel),
        action => {
            if let Some(group) = action.strip_prefix(EDIT_GROUP_PREFIX) {
                edit_group(host, channel, group);
            }
        }
    }
}
