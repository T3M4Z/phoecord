//! The "Edit History" window: every text a message had, newest first, each with the time it was
//! written and a line that copies it, as Vencord's MessageLogger shows its history.
//!
//! It opens from the message menu, and from a click on the earlier versions PhoeCord draws under
//! a message. The "(edited)" mark itself is Discord's own element and takes no click from
//! PhoeCord.
//!
//! The window shows a copy of the history taken when it opens, so an edit that arrives while it is
//! open does not move the lines under the pointer.

use super::{Logged, MessageLogger, Settings, State, content_of};
use crate::export_messages::local_time;
use crate::outside;
use phoecord_core::modal::MAX_TEXT;
use phoecord_core::{Host, Modal, ModalButton, ModalItem};

/// The message menu's "Edit History".
pub const MENU_HISTORY: &str = "edit_history";
pub(super) const MODAL: &str = "edit_history";
/// Versions on one page: a window holds [`phoecord_core::modal::MAX_PARTS`] texts at most.
const PAGE: usize = 15;
const COPY: &str = "copy:";
const COPY_ALL: &str = "copy_all";
const NEWER: &str = "newer";
const OLDER: &str = "older";
const CLOSE: &str = "close";

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Entry {
    /// A text the message had; `at` is when it was written (Unix ms; `None` when not known).
    Text {
        at: Option<u64>,
        text: String,
        current: bool,
    },
    /// Attachments an edit took off.
    Removed { at: u64, files: String },
}

/// The window that is open.
pub(super) struct Open {
    pub(super) message: u64,
    /// Newest first.
    entries: Vec<Entry>,
    page: usize,
    deleted_at: Option<u64>,
}

/// Every version of `e`, newest first.
pub(super) fn entries(e: &Logged) -> Vec<Entry> {
    let mut since = e.first_at;
    let mut out = Vec::new();
    for change in &e.changes {
        if change.removed {
            out.push(Entry::Removed {
                at: change.at,
                files: change.text.clone(),
            });
        } else {
            out.push(Entry::Text {
                at: since,
                text: change.text.clone(),
                current: false,
            });
            since = Some(change.at);
        }
    }
    out.push(Entry::Text {
        at: since,
        text: content_of(&e.msg).unwrap_or_default(),
        current: true,
    });
    out.reverse();
    out
}

/// When the text `msg` has was written: its last edit, else when it was posted.
pub(super) fn written_at(msg: &phoecord_core::Val) -> Option<u64> {
    msg.str_at(&["edited_timestamp"])
        .or_else(|| msg.str_at(&["timestamp"]))
        .and_then(crate::quest_master::parse_iso)
        .and_then(|ms| u64::try_from(ms).ok())
        .or_else(|| msg.id_at(&["id"]).map(posted_ms))
}

/// When a message of this id was posted (Unix ms).
fn posted_ms(id: u64) -> u64 {
    (id >> 22) + 1_420_070_400_000
}

fn when(host: &dyn Host, at: Option<u64>) -> String {
    match at {
        Some(ms) => local_time(ms as i64),
        None => host.t("history-time-unknown", &[]),
    }
}

/// The line over a version: its time, and for the newest that it is the current text.
fn label(host: &dyn Host, entry: &Entry) -> String {
    match entry {
        Entry::Text {
            at, current: true, ..
        } => host.t("history-current", &[("time", &when(host, *at))]),
        Entry::Text { at, .. } => when(host, *at),
        Entry::Removed { at, files } => host.t(
            "note-removed",
            &[("files", files), ("time", &local_time(*at as i64))],
        ),
    }
}

/// What "Copy All" puts on the clipboard.
fn all_text(host: &dyn Host, entries: &[Entry]) -> String {
    entries
        .iter()
        .map(|entry| match entry {
            Entry::Text { text, .. } => format!("[{}]\n{text}", label(host, entry)),
            Entry::Removed { .. } => label(host, entry),
        })
        .collect::<Vec<_>>()
        .join("\n\n")
}

fn modal(host: &dyn Host, open: &Open) -> Modal {
    let pages = open.entries.len().div_ceil(PAGE).max(1);
    let mut title = host.t("history-title", &[]);
    if pages > 1 {
        title = format!("{title} ({}/{pages})", open.page + 1);
    }
    let mut modal = Modal::new(MODAL, title);
    if let Some(at) = open.deleted_at {
        modal = modal.with(ModalItem::Muted(
            host.t("note-deleted", &[("time", &local_time(at as i64))]),
        ));
    }
    let shown = open.entries.iter().enumerate();
    for (i, entry) in shown.skip(open.page * PAGE).take(PAGE) {
        match entry {
            Entry::Text { text, .. } => {
                let shown: String = if text.trim().is_empty() {
                    host.t("note-empty", &[])
                } else {
                    text.chars().take(MAX_TEXT).collect()
                };
                modal = modal
                    .with(ModalItem::Entry {
                        action: format!("{COPY}{i}"),
                        label: host.t("history-copy-line", &[("time", &label(host, entry))]),
                        color: None,
                        icon: None,
                        selected: false,
                    })
                    .with(ModalItem::Text(shown));
            }
            Entry::Removed { .. } => {
                modal = modal.with(ModalItem::Muted(label(host, entry)));
            }
        }
    }
    if open.page > 0 {
        modal = modal.button(ModalButton::new(NEWER, host.t("history-newer", &[])).keep_open());
    }
    if open.page + 1 < pages {
        modal = modal.button(ModalButton::new(OLDER, host.t("history-older", &[])).keep_open());
    }
    modal
        .button(ModalButton::new(COPY_ALL, host.t("history-copy-all", &[])).keep_open())
        .button(ModalButton::new(CLOSE, host.t("history-close", &[])))
}

impl MessageLogger {
    /// Opens the window for message `id`, if it has a history the settings show.
    pub(super) fn show_history(&self, host: &mut dyn Host, s: &Settings, st: &mut State, id: u64) {
        let Some(e) = st
            .logged
            .get(&id)
            .filter(|e| !e.changes.is_empty() && s.keep_edits)
            .filter(|e| Self::skip(host, s, &e.msg).is_none())
        else {
            host.log(&format!("message_logger: no edit history of message {id}"));
            return;
        };
        let open = Open {
            message: id,
            entries: entries(e),
            page: 0,
            deleted_at: e.deleted_at,
        };
        self.draw_history(host, st, open);
    }

    fn draw_history(&self, host: &mut dyn Host, st: &mut State, open: Open) {
        match host.open_modal(modal(host, &open)) {
            Ok(()) => st.history = Some(open),
            Err(e) => {
                host.log(&format!("message_logger: no edit history window ({e})"));
                st.history = None;
                let body = host.t("history-no-window", &[]);
                host.notify("MessageLogger", &body);
            }
        }
    }

    /// A click in the window.
    pub(super) fn history_action(&self, host: &mut dyn Host, st: &mut State, action: &str) {
        let Some(mut open) = st.history.take() else {
            return;
        };
        match action {
            CLOSE => return,
            NEWER | OLDER => {
                let last = open.entries.len().saturating_sub(1) / PAGE;
                open.page = if action == NEWER {
                    open.page.saturating_sub(1)
                } else {
                    (open.page + 1).min(last)
                };
                self.draw_history(host, st, open);
                return;
            }
            COPY_ALL => {
                let text = all_text(host, &open.entries);
                copy(host, &text);
            }
            _ => {
                let index = action.strip_prefix(COPY).and_then(|i| i.parse().ok());
                if let Some(Entry::Text { text, .. }) =
                    index.and_then(|i: usize| open.entries.get(i))
                {
                    copy(host, text);
                }
            }
        }
        st.history = Some(open);
    }

    /// The window of message `id` (any message with `None`) goes with what it showed.
    pub(super) fn close_history(&self, host: &mut dyn Host, st: &mut State, id: Option<u64>) {
        if st
            .history
            .as_ref()
            .is_some_and(|open| id.is_none_or(|id| open.message == id))
        {
            st.history = None;
            host.close_modal(MODAL);
        }
    }
}

fn copy(host: &mut dyn Host, text: &str) {
    let title = host.t("history-title", &[]);
    if outside::copy_or_tell(host, &title, text) {
        let body = host.t("history-copied", &[]);
        host.notify(&title, &body);
    }
}
