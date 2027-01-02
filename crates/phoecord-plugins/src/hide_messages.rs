//! HideMessages: take a single message off your screen only, as "delete for me" does in
//! messengers, without the right to manage messages and without blocking its author.
//!
//! PhoeCord's own plugin. "Hide for Me" in a message's menu keeps the message's id in the plugin's
//! store (`hidden`, across restarts, at most [`MAX_HIDDEN`]: past that the one hidden longest ago
//! comes back) and sends the client a `MESSAGE_DELETE` that only it sees, so the row goes at once.
//! Nothing is sent to Discord. From then on the message never reaches the client: a
//! `MESSAGE_CREATE` or `MESSAGE_UPDATE` of it is dropped, and the history pages of
//! `GET /channels/{id}/messages` come without it, topped up from the next page as BlockKeywords
//! does (`crate::history::refill`), so scrolling back does not stop early.
//!
//! The "Hidden Messages" page in PhoeCord's settings section lists them, newest first, with
//! author, time and the start of the text as they were when hidden. A click on one shows it
//! again, and "Show All" shows every one. The client gets nothing for that: it has thrown the
//! message away, and a `MESSAGE_CREATE` would make it new (an alert, an unread mark). So a message
//! comes back the next time the client loads that channel's messages, at the latest after a
//! restart; the page says so.
//!
//! When Discord deletes a hidden message for real, its id leaves the store.

use crate::state::{dispatch_data, is_one_of};
use phoecord_core::plugin::HostResponse;
use phoecord_core::route::{is_history, lists_messages};
use phoecord_core::{
    ButtonTone, Event, EventKind, Host, Manifest, MenuEntry, MenuKind, Modal, ModalButton,
    ModalItem, Plugin, UiEvent, Val, Verdict,
};
use std::collections::VecDeque;
use std::sync::Mutex;

pub const PLUGIN_ID: &str = "hide_messages";
/// The message menu entry.
const MENU_HIDE: &str = "hide_message";
/// The settings page.
const PAGE: &str = "hidden_messages";
/// The page's modal, and its actions: a row shows one, the button all.
const WINDOW: &str = "hidden_messages";
const SHOW: &str = "show:";
const SHOW_ALL: &str = "show_all";
/// The store's key: the hidden messages, oldest first.
const KEY: &str = "hidden";
/// The most messages kept hidden.
pub const MAX_HIDDEN: usize = 2000;
/// The rows the page lists.
const LISTED: usize = 200;
/// How much of the text the store keeps.
const PREVIEW: usize = 80;
const EVENTS: &[&str] = &["MESSAGE_CREATE", "MESSAGE_UPDATE", "MESSAGE_DELETE"];

/// One hidden message, and what the page tells of it.
#[derive(Clone, Debug, PartialEq)]
struct Hidden {
    id: u64,
    channel: u64,
    guild: Option<u64>,
    author: String,
    text: String,
    /// The message's `timestamp` as Discord sent it.
    sent: String,
}

impl Hidden {
    fn from_val(v: &Val) -> Option<Hidden> {
        Some(Hidden {
            id: v.id_at(&["id"])?,
            channel: v.id_at(&["channel"])?,
            guild: v.id_at(&["guild"]),
            author: v.str_at(&["author"]).unwrap_or("").to_string(),
            text: v.str_at(&["text"]).unwrap_or("").to_string(),
            sent: v.str_at(&["sent"]).unwrap_or("").to_string(),
        })
    }

    fn to_val(&self) -> Val {
        let s = |t: &str| Val::Str(t.to_string());
        let mut m = vec![
            (s("id"), s(&self.id.to_string())),
            (s("channel"), s(&self.channel.to_string())),
        ];
        if let Some(g) = self.guild {
            m.push((s("guild"), s(&g.to_string())));
        }
        m.push((s("author"), s(&self.author)));
        m.push((s("text"), s(&self.text)));
        m.push((s("sent"), s(&self.sent)));
        Val::Map(m)
    }

    /// What the store keeps of `message`, hidden from `channel`.
    fn of(id: u64, channel: u64, guild: Option<u64>, message: Option<&Val>) -> Hidden {
        let author = message
            .and_then(|m| {
                m.str_at(&["author", "global_name"])
                    .or_else(|| m.str_at(&["author", "username"]))
            })
            .unwrap_or("")
            .to_string();
        let text = message
            .and_then(|m| m.str_at(&["content"]))
            .map(|t| {
                let line = t.split_whitespace().collect::<Vec<_>>().join(" ");
                match line.char_indices().nth(PREVIEW) {
                    Some((at, _)) => format!("{}...", &line[..at]),
                    None => line,
                }
            })
            .unwrap_or_default();
        let sent = message
            .and_then(|m| m.str_at(&["timestamp"]))
            .unwrap_or("")
            .to_string();
        Hidden {
            id,
            channel,
            guild,
            author,
            text,
            sent,
        }
    }
}

/// The hidden messages, oldest first, loaded from the store at the first need.
#[derive(Default)]
struct Store(Option<VecDeque<Hidden>>);

impl Store {
    fn get(&mut self, host: &dyn Host) -> &mut VecDeque<Hidden> {
        self.0.get_or_insert_with(|| {
            host.kv_get(KEY)
                .map(|v| v.as_list().iter().filter_map(Hidden::from_val).collect())
                .unwrap_or_default()
        })
    }
}

fn save(host: &mut dyn Host, list: &VecDeque<Hidden>) {
    host.kv_set(KEY, Val::List(list.iter().map(Hidden::to_val).collect()));
}

fn frame(name: &str, data: Val) -> Val {
    Val::Map(vec![
        (Val::Str("op".into()), Val::Int(0)),
        (Val::Str("t".into()), Val::Str(name.into())),
        (Val::Str("d".into()), data),
    ])
}

/// `2026-12-30T10:05:00.000+00:00` as `2026-12-30 10:05`.
fn when(sent: &str) -> String {
    sent.get(..16).unwrap_or(sent).replacen('T', " ", 1)
}

pub struct HideMessages {
    manifest: Manifest,
    store: Mutex<Store>,
}

impl HideMessages {
    pub fn new() -> HideMessages {
        let mut m = Manifest::new(
            PLUGIN_ID,
            "HideMessages",
            env!("CARGO_PKG_VERSION"),
            "Hide single messages for yourself, and bring them back from the settings",
        );
        m.layers = vec![phoecord_core::Layer::Network, phoecord_core::Layer::Ui];
        m.authors = vec!["Cheterin Group".into()];
        m.menu = vec![
            MenuEntry::new(MENU_HIDE, "menu-hide-message").with_icon("EyeSlash"),
            MenuEntry::new(PAGE, "hide-messages-page").in_menu(MenuKind::SettingsPage),
        ];
        HideMessages {
            manifest: m,
            store: Mutex::default(),
        }
    }

    fn with<R>(&self, host: &dyn Host, f: impl FnOnce(&mut VecDeque<Hidden>) -> R) -> R {
        let mut store = self.store.lock().unwrap_or_else(|e| e.into_inner());
        f(store.get(host))
    }

    fn hides(&self, host: &dyn Host, id: Option<u64>) -> bool {
        id.is_some_and(|id| self.with(host, |l| l.iter().any(|h| h.id == id)))
    }

    /// "Hide for Me" on message `id` of `channel`.
    fn hide(&self, host: &mut dyn Host, channel: u64, id: u64) {
        if self.hides(host, Some(id)) {
            return;
        }
        let guild = host.channel_guild(channel);
        let message = host
            .phoenix_message(channel, id)
            .or_else(|| fetch(host, channel, id));
        let hidden = Hidden::of(id, channel, guild, message.as_ref());
        let list = self.with(host, |l| {
            l.push_back(hidden);
            while l.len() > MAX_HIDDEN {
                l.pop_front();
            }
            l.clone()
        });
        save(host, &list);
        let s = |t: String| Val::Str(t);
        let mut d = vec![
            (s("id".into()), s(id.to_string())),
            (s("channel_id".into()), s(channel.to_string())),
        ];
        if let Some(g) = guild {
            d.push((s("guild_id".into()), s(g.to_string())));
        }
        host.emit_dispatch(frame("MESSAGE_DELETE", Val::Map(d)));
    }

    /// Takes `ids` out of the store (all when `None`); how many went.
    fn show(&self, host: &mut dyn Host, ids: Option<&[u64]>) -> usize {
        let (gone, list) = self.with(host, |l| {
            let before = l.len();
            l.retain(|h| ids.is_some_and(|ids| !ids.contains(&h.id)));
            (before - l.len(), l.clone())
        });
        if gone > 0 {
            save(host, &list);
        }
        gone
    }

    /// The settings page: the hidden messages, newest first.
    fn page(&self, host: &mut dyn Host, note: Option<String>) {
        let list = self.with(host, |l| l.clone());
        let title = host.t("hide-messages-page", &[]);
        let mut modal = Modal::new(WINDOW, title.clone());
        if let Some(note) = &note {
            modal = modal.with(ModalItem::Text(note.clone()));
        }
        if list.is_empty() {
            let none = host.t("hide-messages-none", &[]);
            modal = modal.with(ModalItem::Muted(none));
        } else {
            let count = list.len().to_string();
            let heading = host.t("hide-messages-heading", &[("count", &count)]);
            modal = modal.with(ModalItem::Muted(heading));
            let tag = host.t("hide-messages-show", &[]);
            let nobody = host.t("hide-messages-unknown-author", &[]);
            for h in list.iter().rev().take(LISTED) {
                let author = if h.author.is_empty() {
                    nobody.clone()
                } else {
                    h.author.clone()
                };
                let title = if h.sent.is_empty() {
                    author
                } else {
                    format!("{author} \u{b7} {}", when(&h.sent))
                };
                modal = modal.with(ModalItem::Row {
                    action: format!("{SHOW}{}", h.id),
                    title,
                    detail: h.text.clone(),
                    tag: tag.clone(),
                });
            }
            let all = host.t("hide-messages-show-all", &[]);
            modal = modal.button(
                ModalButton::new(SHOW_ALL, all)
                    .tone(ButtonTone::Danger)
                    .keep_open(),
            );
        }
        if host.open_modal(modal).is_err() {
            let body = note.unwrap_or_else(|| {
                let count = list.len().to_string();
                host.t("hide-messages-heading", &[("count", &count)])
            });
            host.notify(&title, &body);
        }
    }

    fn pressed(&self, host: &mut dyn Host, action: &str) {
        let gone = if action == SHOW_ALL {
            self.show(host, None)
        } else if let Some(id) = action.strip_prefix(SHOW).and_then(|i| i.parse().ok()) {
            self.show(host, Some(&[id]))
        } else {
            return;
        };
        let note = (gone > 0).then(|| {
            let count = gone.to_string();
            host.t("hide-messages-shown", &[("count", &count)])
        });
        self.page(host, note);
    }
}

/// Message `id` of `channel`, from Discord.
fn fetch(host: &mut dyn Host, channel: u64, id: u64) -> Option<Val> {
    let route = format!("/channels/{channel}/messages?limit=1&around={id}");
    match host.rest("GET", &route, None).ok()? {
        HostResponse {
            status: 200..=299,
            body: Some(page),
            ..
        } => page
            .as_list()
            .iter()
            .find(|m| m.id_at(&["id"]) == Some(id))
            .cloned(),
        _ => None,
    }
}

impl Default for HideMessages {
    fn default() -> Self {
        Self::new()
    }
}

impl Plugin for HideMessages {
    fn manifest(&self) -> &Manifest {
        &self.manifest
    }

    fn wants(&self, event: &EventKind) -> bool {
        match event {
            EventKind::Dispatch { name } => is_one_of(name, EVENTS),
            EventKind::RestResponse { method, route } => lists_messages(method, route),
            EventKind::Ui { name } => matches!(
                *name,
                "menu_action" | "settings_page_action" | "modal_action"
            ),
            _ => false,
        }
    }

    fn wants_gateway(&self) -> bool {
        true
    }

    fn waits(&self, host: &mut dyn Host, event: &Event<'_>) -> bool {
        let Event::RestResponse {
            method,
            route,
            status: 200..=299,
            body,
        } = event
        else {
            return false;
        };
        if !is_history(method, route) {
            return false;
        }
        let page = body.as_list();
        let kept = page
            .iter()
            .filter(|m| !self.hides(host, m.id_at(&["id"])))
            .count();
        crate::history::is_short(host.request_query().as_deref(), page.len(), kept)
    }

    fn on_event(&self, host: &mut dyn Host, event: Event<'_>) -> Verdict {
        match event {
            Event::Ui(UiEvent::MenuAction {
                entry: MENU_HIDE,
                channel_id,
                message_id,
            }) => {
                self.hide(host, channel_id, message_id);
                Verdict::Pass
            }
            Event::Ui(UiEvent::SettingsPageAction { entry: PAGE }) => {
                self.page(host, None);
                Verdict::Pass
            }
            Event::Ui(UiEvent::ModalAction {
                modal: WINDOW,
                action,
            }) => {
                self.pressed(host, action);
                Verdict::Pass
            }
            Event::Dispatch { name, payload, .. } => {
                let id = dispatch_data(payload).id_at(&["id"]);
                if !self.hides(host, id) {
                    return Verdict::Pass;
                }
                if name == "MESSAGE_DELETE" {
                    // Gone for good: nothing is left to hide.
                    if let Some(id) = id {
                        self.show(host, Some(&[id]));
                    }
                    return Verdict::Pass;
                }
                Verdict::Drop
            }
            Event::RestResponse {
                route,
                status: 200..=299,
                body,
                ..
            } => {
                let Some(list) = body.as_list_mut() else {
                    return Verdict::Pass;
                };
                let kept: Vec<Val> = list
                    .iter()
                    .filter(|m| !self.hides(host, m.id_at(&["id"])))
                    .cloned()
                    .collect();
                if kept.len() == list.len() {
                    return Verdict::Pass;
                }
                let query = host.request_query();
                let ids: Vec<u64> = self.with(host, |l| l.iter().map(|h| h.id).collect());
                let mut hide = |m: &Val| m.id_at(&["id"]).is_some_and(|id| ids.contains(&id));
                *list =
                    crate::history::refill(host, route, query.as_deref(), list, kept, &mut hide);
                Verdict::Changed
            }
            _ => Verdict::Pass,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::{Rec, j};

    const CHANNEL: u64 = 10;
    const ID: u64 = 20;
    const MESSAGE: &str = r#"{"id":"20","channel_id":"10","content":"spam   line\nhere",
        "timestamp":"2026-12-30T10:05:00.000000+00:00","author":{"id":"3","username":"bot"}}"#;

    fn host() -> Rec {
        let mut h = Rec::default();
        let mut ok = HostResponse::new(200);
        ok.body = Some(j(&format!("[{MESSAGE}]")));
        h.rest_answers.insert(
            format!("GET /channels/{CHANNEL}/messages?limit=1&around={ID}"),
            ok,
        );
        h.channel_guilds.insert(CHANNEL, 5);
        h.draws_modals = true;
        h
    }

    fn hide(p: &HideMessages, h: &mut Rec) {
        p.on_event(
            h,
            Event::Ui(UiEvent::MenuAction {
                entry: MENU_HIDE,
                channel_id: CHANNEL,
                message_id: ID,
            }),
        );
    }

    fn dispatch(p: &HideMessages, h: &mut Rec, t: &str, d: &str) -> Verdict {
        let mut payload = j(&format!(r#"{{"op":0,"t":"{t}","d":{d}}}"#));
        p.on_event(
            h,
            Event::Dispatch {
                name: t,
                payload: &mut payload,
                extra: &mut Vec::new(),
            },
        )
    }

    #[test]
    fn hiding_takes_the_row_away_and_keeps_it_across_restarts() {
        let p = HideMessages::new();
        let mut h = host();
        hide(&p, &mut h);
        let f = &h.dispatched[0];
        assert_eq!(f.str_at(&["t"]), Some("MESSAGE_DELETE"));
        assert_eq!(f.str_at(&["d", "id"]), Some("20"));
        assert_eq!(f.str_at(&["d", "guild_id"]), Some("5"));
        let stored = h.kv.get(KEY).unwrap().as_list()[0].clone();
        assert_eq!(stored.str_at(&["author"]), Some("bot"));
        assert_eq!(stored.str_at(&["text"]), Some("spam line here"));
        // Hiding it twice changes nothing.
        hide(&p, &mut h);
        assert_eq!(h.dispatched.len(), 1);

        // A new instance (a restart) reads the store.
        let q = HideMessages::new();
        assert_eq!(
            dispatch(&q, &mut h, "MESSAGE_UPDATE", MESSAGE),
            Verdict::Drop
        );
        assert_eq!(
            dispatch(&q, &mut h, "MESSAGE_CREATE", MESSAGE),
            Verdict::Drop
        );
        let other = r#"{"id":"21","channel_id":"10"}"#;
        assert_eq!(dispatch(&q, &mut h, "MESSAGE_CREATE", other), Verdict::Pass);
    }

    #[test]
    fn history_comes_without_it() {
        let p = HideMessages::new();
        let mut h = host();
        hide(&p, &mut h);
        let mut page = j(&format!(r#"[{{"id":"21"}},{MESSAGE},{{"id":"19"}}]"#));
        h.query = Some("limit=50".into());
        let v = p.on_event(
            &mut h,
            Event::RestResponse {
                method: "GET",
                route: "/channels/10/messages",
                status: 200,
                body: &mut page,
            },
        );
        assert_eq!(v, Verdict::Changed);
        let ids: Vec<u64> = page
            .as_list()
            .iter()
            .filter_map(|m| m.id_at(&["id"]))
            .collect();
        assert_eq!(ids, [21, 19]);
    }

    #[test]
    fn the_page_lists_them_and_shows_one_or_all_again() {
        let p = HideMessages::new();
        let mut h = host();
        hide(&p, &mut h);
        p.on_event(
            &mut h,
            Event::Ui(UiEvent::SettingsPageAction { entry: PAGE }),
        );
        let page = h.modals.last().unwrap();
        let rows: Vec<_> = page
            .body
            .iter()
            .filter_map(|i| match i {
                ModalItem::Row { action, title, .. } => Some((action.clone(), title.clone())),
                _ => None,
            })
            .collect();
        assert_eq!(
            rows,
            [("show:20".into(), "bot \u{b7} 2026-12-30 10:05".into())]
        );
        p.on_event(
            &mut h,
            Event::Ui(UiEvent::ModalAction {
                modal: WINDOW,
                action: "show:20",
            }),
        );
        assert_eq!(h.kv.get(KEY), Some(&Val::List(vec![])));
        assert_eq!(
            dispatch(&p, &mut h, "MESSAGE_CREATE", MESSAGE),
            Verdict::Pass
        );
        assert!(format!("{:?}", h.modals.last().unwrap()).contains("Shown again: 1"));

        hide(&p, &mut h);
        p.on_event(
            &mut h,
            Event::Ui(UiEvent::ModalAction {
                modal: WINDOW,
                action: SHOW_ALL,
            }),
        );
        assert_eq!(h.kv.get(KEY), Some(&Val::List(vec![])));
    }

    #[test]
    fn a_real_deletion_forgets_it_and_a_full_store_drops_the_oldest() {
        let p = HideMessages::new();
        let mut h = host();
        hide(&p, &mut h);
        let gone = r#"{"id":"20","channel_id":"10"}"#;
        assert_eq!(dispatch(&p, &mut h, "MESSAGE_DELETE", gone), Verdict::Pass);
        assert_eq!(h.kv.get(KEY), Some(&Val::List(vec![])));

        let mut h = Rec::default();
        let full: Vec<Val> = (1000..1000 + MAX_HIDDEN as u64)
            .map(|i| Hidden::of(i, CHANNEL, None, None).to_val())
            .collect();
        h.kv.insert(KEY.into(), Val::List(full));
        let p = HideMessages::new();
        hide(&p, &mut h);
        let list = h.kv.get(KEY).unwrap().as_list();
        assert_eq!(list.len(), MAX_HIDDEN);
        assert_eq!(list[0].str_at(&["id"]), Some("1001"));
        assert_eq!(list.last().unwrap().str_at(&["text"]), Some(""));
    }

    #[test]
    fn a_long_text_is_cut() {
        let long = format!(r#"{{"content":"{}"}}"#, "a".repeat(200));
        let h = Hidden::of(1, 2, None, Some(&j(&long)));
        assert_eq!(h.text.len(), PREVIEW + 3);
        assert!(h.text.ends_with("..."));
    }
}
