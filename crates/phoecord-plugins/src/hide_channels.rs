//! HideChannels: take a single channel out of your channel list, for you alone, and bring it
//! back from the settings.
//!
//! PhoeCord's own plugin. "Hide Channel" in a channel's menu asks Discord for the channel
//! (`GET /channels/{id}`), keeps it in the plugin's store (`hidden`, across restarts) and sends
//! the client a `CHANNEL_DELETE` that only it sees, so the channel leaves the list at once. Nothing
//! is sent to Discord, and you stay in the channel: its messages and pings still come to you as
//! they did. From then on the client never learns of it: it is taken out of `READY` and
//! `GUILD_CREATE`, out of `GET /guilds/{id}/channels`, and its `CHANNEL_CREATE` and
//! `CHANNEL_UPDATE` are dropped (each still refreshes the copy in the store).
//!
//! The "Hidden Channels" page in PhoeCord's settings section lists them with their server. A
//! click on one shows it again, "Show All" every one: the client gets the channel as a
//! `CHANNEL_UPDATE` (a `CHANNEL_CREATE` would mark it as new), as Discord has it then, else as
//! the store has it. A channel shown again may come back marked unread.
//!
//! Categories and threads are not hidden: a category's channels would be left without it, and
//! threads come and go with their channel. When Discord deletes a hidden channel for real, it
//! leaves the store. Switching the plugin off brings hidden channels back at the next start of
//! Discord.

use crate::state::{dispatch_data, dispatch_data_mut, is_one_of};
use phoecord_core::plugin::HostResponse;
use phoecord_core::{
    ButtonTone, Event, EventKind, Host, Manifest, MenuEntry, MenuKind, Modal, ModalButton,
    ModalItem, Plugin, UiEvent, Val, Verdict,
};
use std::collections::HashMap;
use std::sync::Mutex;

pub const PLUGIN_ID: &str = "hide_channels";
/// The channel menu entry.
const MENU_HIDE: &str = "hide_channel";
/// The settings page and its modal; a row shows one, the button all.
const PAGE: &str = "hidden_channels";
const WINDOW: &str = "hidden_channels";
const SHOW: &str = "show:";
const SHOW_ALL: &str = "show_all";
/// The store's key: the hidden channels, in the order they were hidden.
const KEY: &str = "hidden";
/// The most channels kept hidden.
pub const MAX_HIDDEN: usize = 500;
const EVENTS: &[&str] = &[
    "READY",
    "GUILD_CREATE",
    "CHANNEL_CREATE",
    "CHANNEL_UPDATE",
    "CHANNEL_DELETE",
];
/// A category, and the three kinds of thread.
const CATEGORY: i64 = 4;
const THREADS: [i64; 3] = [10, 11, 12];

/// One hidden channel: its id, its server, the server's name when it was known, and the channel
/// as Discord last sent it.
#[derive(Clone, Debug, PartialEq)]
struct Hidden {
    id: u64,
    guild: u64,
    guild_name: String,
    channel: Val,
}

impl Hidden {
    fn from_val(v: &Val) -> Option<Hidden> {
        Some(Hidden {
            id: v.id_at(&["id"])?,
            guild: v.id_at(&["guild"])?,
            guild_name: v.str_at(&["guild_name"]).unwrap_or("").to_string(),
            channel: v.get("channel")?.clone(),
        })
    }

    fn to_val(&self) -> Val {
        let s = |t: &str| Val::Str(t.to_string());
        Val::Map(vec![
            (s("id"), s(&self.id.to_string())),
            (s("guild"), s(&self.guild.to_string())),
            (s("guild_name"), s(&self.guild_name)),
            (s("channel"), self.channel.clone()),
        ])
    }

    fn name(&self) -> &str {
        self.channel.str_at(&["name"]).unwrap_or("")
    }
}

#[derive(Default)]
struct State {
    /// The hidden channels, loaded from the store at the first need.
    hidden: Option<Vec<Hidden>>,
    /// Server names seen in `READY` and `GUILD_CREATE`.
    guilds: HashMap<u64, String>,
}

impl State {
    fn list(&mut self, host: &dyn Host) -> &mut Vec<Hidden> {
        self.hidden.get_or_insert_with(|| {
            host.kv_get(KEY)
                .map(|v| v.as_list().iter().filter_map(Hidden::from_val).collect())
                .unwrap_or_default()
        })
    }
}

fn save(host: &mut dyn Host, list: &[Hidden]) {
    host.kv_set(KEY, Val::List(list.iter().map(Hidden::to_val).collect()));
}

fn frame(name: &str, data: Val) -> Val {
    Val::Map(vec![
        (Val::Str("op".into()), Val::Int(0)),
        (Val::Str("t".into()), Val::Str(name.into())),
        (Val::Str("d".into()), data),
    ])
}

/// `channel` with its server's id, as a gateway event carries it.
fn with_guild(mut channel: Val, guild: u64) -> Val {
    if channel.get("guild_id").is_none() {
        channel.set("guild_id", Val::Str(guild.to_string()));
    }
    channel
}

/// A server's name in `READY` (`properties.name` on newer sessions) or `GUILD_CREATE`.
fn guild_name(guild: &Val) -> Option<&str> {
    guild
        .str_at(&["name"])
        .or_else(|| guild.str_at(&["properties", "name"]))
}

pub struct HideChannels {
    manifest: Manifest,
    state: Mutex<State>,
}

impl HideChannels {
    pub fn new() -> HideChannels {
        let mut m = Manifest::new(
            PLUGIN_ID,
            "HideChannels",
            env!("CARGO_PKG_VERSION"),
            "Hide single channels from your channel list, and bring them back from the settings",
        );
        m.layers = vec![phoecord_core::Layer::Network, phoecord_core::Layer::Ui];
        m.authors = vec!["Cheterin Group".into()];
        m.menu = vec![
            MenuEntry::new(MENU_HIDE, "menu-hide-channel")
                .with_icon("EyeSlash")
                .in_menu(MenuKind::Channel),
            MenuEntry::new(PAGE, "hide-channels-page").in_menu(MenuKind::SettingsPage),
        ];
        HideChannels {
            manifest: m,
            state: Mutex::default(),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn hides(&self, host: &dyn Host, id: Option<u64>) -> bool {
        id.is_some_and(|id| self.lock().list(host).iter().any(|h| h.id == id))
    }

    fn say(&self, host: &mut dyn Host, key: &str) {
        let title = host.t("menu-hide-channel", &[]);
        let body = host.t(key, &[]);
        host.notify(&title, &body);
    }

    /// "Hide Channel" on `channel`.
    fn hide(&self, host: &mut dyn Host, channel: u64, guild: Option<u64>) {
        if self.hides(host, Some(channel)) {
            return;
        }
        let Some(found) = fetch(host, channel) else {
            return self.say(host, "hide-channels-not-loaded");
        };
        let kind = found.get("type").and_then(Val::as_i64).unwrap_or(0);
        if kind == CATEGORY || THREADS.contains(&kind) {
            return self.say(host, "hide-channels-not-this-kind");
        }
        let Some(guild) = found
            .id_at(&["guild_id"])
            .or(guild)
            .or_else(|| host.channel_guild(channel))
        else {
            return self.say(host, "hide-channels-not-in-server");
        };
        let list = {
            let mut st = self.lock();
            let guild_name = st.guilds.get(&guild).cloned().unwrap_or_default();
            let list = st.list(host);
            list.push(Hidden {
                id: channel,
                guild,
                guild_name,
                channel: found.clone(),
            });
            if list.len() > MAX_HIDDEN {
                list.remove(0);
            }
            list.clone()
        };
        save(host, &list);
        host.emit_dispatch(frame("CHANNEL_DELETE", with_guild(found, guild)));
    }

    /// Shows `ids` again (all when `None`); how many.
    fn show(&self, host: &mut dyn Host, ids: Option<&[u64]>) -> usize {
        let (shown, list) = {
            let mut st = self.lock();
            let list = st.list(host);
            let (shown, kept): (Vec<Hidden>, Vec<Hidden>) = list
                .drain(..)
                .partition(|h| ids.is_none_or(|ids| ids.contains(&h.id)));
            *list = kept;
            (shown, list.clone())
        };
        if shown.is_empty() {
            return 0;
        }
        save(host, &list);
        for h in &shown {
            let channel = fetch(host, h.id).unwrap_or_else(|| h.channel.clone());
            host.emit_dispatch(frame("CHANNEL_UPDATE", with_guild(channel, h.guild)));
        }
        shown.len()
    }

    /// Takes the hidden channels out of a server's `channels`; whether any went. A copy of each
    /// refreshes the store.
    fn strip(&self, host: &dyn Host, guild: &mut Val) -> bool {
        let Some(id) = guild.id_at(&["id"]) else {
            return false;
        };
        let mut st = self.lock();
        if let Some(name) = guild_name(guild) {
            st.guilds.insert(id, name.to_string());
        }
        let Some(channels) = guild.get_mut("channels").and_then(Val::as_list_mut) else {
            return false;
        };
        let list = st.list(host);
        if !list.iter().any(|h| h.guild == id) {
            return false;
        }
        let before = channels.len();
        channels.retain(|c| {
            let Some(hidden) = c
                .id_at(&["id"])
                .and_then(|cid| list.iter_mut().find(|h| h.id == cid))
            else {
                return true;
            };
            hidden.channel = c.clone();
            false
        });
        channels.len() != before
    }

    fn dispatch(&self, host: &mut dyn Host, name: &str, payload: &mut Val) -> Verdict {
        match name {
            "READY" => {
                let mut changed = false;
                if let Some(guilds) = dispatch_data_mut(payload)
                    .get_mut("guilds")
                    .and_then(Val::as_list_mut)
                {
                    for g in guilds {
                        changed |= self.strip(host, g);
                    }
                }
                verdict(changed)
            }
            "GUILD_CREATE" => verdict(self.strip(host, dispatch_data_mut(payload))),
            _ => {
                let d = dispatch_data(payload);
                let id = d.id_at(&["id"]);
                if !self.hides(host, id) {
                    return Verdict::Pass;
                }
                if name == "CHANNEL_DELETE" {
                    if let Some(id) = id {
                        let list = {
                            let mut st = self.lock();
                            let list = st.list(host);
                            list.retain(|h| h.id != id);
                            list.clone()
                        };
                        save(host, &list);
                    }
                    return Verdict::Pass;
                }
                let fresh = d.clone();
                if let Some(h) = self.lock().list(host).iter_mut().find(|h| Some(h.id) == id) {
                    h.channel = fresh;
                }
                Verdict::Drop
            }
        }
    }

    /// The settings page.
    fn page(&self, host: &mut dyn Host, note: Option<String>) {
        let list = self.lock().list(host).clone();
        let title = host.t("hide-channels-page", &[]);
        let mut modal = Modal::new(WINDOW, title.clone());
        if let Some(note) = &note {
            modal = modal.with(ModalItem::Text(note.clone()));
        }
        if list.is_empty() {
            let none = host.t("hide-channels-none", &[]);
            modal = modal.with(ModalItem::Muted(none));
        } else {
            let tag = host.t("hide-channels-show", &[]);
            for h in list.iter().rev() {
                let server = if h.guild_name.is_empty() {
                    let id = h.guild.to_string();
                    host.t("hide-channels-server-id", &[("id", &id)])
                } else {
                    h.guild_name.clone()
                };
                modal = modal.with(ModalItem::Row {
                    action: format!("{SHOW}{}", h.id),
                    title: format!("#{}", h.name()),
                    detail: server,
                    tag: tag.clone(),
                });
            }
            let all = host.t("hide-channels-show-all", &[]);
            modal = modal.button(
                ModalButton::new(SHOW_ALL, all)
                    .tone(ButtonTone::Danger)
                    .keep_open(),
            );
        }
        if host.open_modal(modal).is_err() {
            let names: Vec<String> = list.iter().map(|h| format!("#{}", h.name())).collect();
            let body = note.unwrap_or_else(|| names.join(", "));
            host.notify(&title, &body);
        }
    }

    fn pressed(&self, host: &mut dyn Host, action: &str) {
        let shown = if action == SHOW_ALL {
            self.show(host, None)
        } else if let Some(id) = action.strip_prefix(SHOW).and_then(|i| i.parse().ok()) {
            self.show(host, Some(&[id]))
        } else {
            return;
        };
        let note = (shown > 0).then(|| {
            let count = shown.to_string();
            host.t("hide-channels-shown", &[("count", &count)])
        });
        self.page(host, note);
    }
}

fn verdict(changed: bool) -> Verdict {
    if changed {
        Verdict::Changed
    } else {
        Verdict::Pass
    }
}

/// Channel `id`, from Discord.
fn fetch(host: &mut dyn Host, id: u64) -> Option<Val> {
    match host.rest("GET", &format!("/channels/{id}"), None).ok()? {
        HostResponse {
            status: 200..=299,
            body: Some(channel),
            ..
        } if channel.id_at(&["id"]) == Some(id) => Some(channel),
        _ => None,
    }
}

/// `GET /guilds/{id}/channels`.
fn lists_channels(method: &str, route: &str) -> bool {
    let seg: Vec<&str> = route.trim_matches('/').split('/').collect();
    method == "GET" && matches!(seg.as_slice(), ["guilds", _, "channels"])
}

impl Default for HideChannels {
    fn default() -> Self {
        Self::new()
    }
}

impl Plugin for HideChannels {
    fn manifest(&self) -> &Manifest {
        &self.manifest
    }

    fn wants(&self, event: &EventKind) -> bool {
        match event {
            EventKind::Dispatch { name } => is_one_of(name, EVENTS),
            EventKind::RestResponse { method, route } => lists_channels(method, route),
            EventKind::Ui { name } => matches!(
                *name,
                "channel_menu_action" | "settings_page_action" | "modal_action"
            ),
            _ => false,
        }
    }

    fn wants_gateway(&self) -> bool {
        true
    }

    fn on_event(&self, host: &mut dyn Host, event: Event<'_>) -> Verdict {
        match event {
            Event::Ui(UiEvent::ChannelMenuAction {
                entry: MENU_HIDE,
                channel_id,
                guild_id,
            }) => {
                self.hide(host, channel_id, guild_id);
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
            Event::Dispatch { name, payload, .. } => self.dispatch(host, name, payload),
            Event::RestResponse {
                status: 200..=299,
                body,
                ..
            } => {
                let Some(channels) = body.as_list_mut() else {
                    return Verdict::Pass;
                };
                let before = channels.len();
                channels.retain(|c| !self.hides(host, c.id_at(&["id"])));
                verdict(channels.len() != before)
            }
            _ => Verdict::Pass,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::{Rec, j};

    const GUILD: u64 = 5;
    const CHANNEL: u64 = 10;
    const TEXT: &str = r#"{"id":"10","type":0,"guild_id":"5","name":"memes","position":3}"#;

    fn host() -> Rec {
        let mut h = Rec::default();
        let mut ok = HostResponse::new(200);
        ok.body = Some(j(TEXT));
        h.rest_answers
            .insert(format!("GET /channels/{CHANNEL}"), ok);
        h.draws_modals = true;
        h
    }

    fn hide(p: &HideChannels, h: &mut Rec) {
        p.on_event(
            h,
            Event::Ui(UiEvent::ChannelMenuAction {
                entry: MENU_HIDE,
                channel_id: CHANNEL,
                guild_id: Some(GUILD),
            }),
        );
    }

    fn dispatch(p: &HideChannels, h: &mut Rec, t: &str, d: &str) -> (Verdict, Val) {
        let mut payload = j(&format!(r#"{{"op":0,"t":"{t}","d":{d}}}"#));
        let v = p.on_event(
            h,
            Event::Dispatch {
                name: t,
                payload: &mut payload,
                extra: &mut Vec::new(),
            },
        );
        (v, payload)
    }

    fn ids(list: &Val) -> Vec<u64> {
        list.as_list()
            .iter()
            .filter_map(|c| c.id_at(&["id"]))
            .collect()
    }

    #[test]
    fn hiding_deletes_it_for_the_client_and_ready_comes_without_it() {
        let p = HideChannels::new();
        let mut h = host();
        hide(&p, &mut h);
        let f = &h.dispatched[0];
        assert_eq!(f.str_at(&["t"]), Some("CHANNEL_DELETE"));
        assert_eq!(f.str_at(&["d", "id"]), Some("10"));
        assert_eq!(f.str_at(&["d", "guild_id"]), Some("5"));

        // A restart: READY loses it, and its fresh copy goes into the store.
        let q = HideChannels::new();
        let ready = r#"{"guilds":[{"id":"5","name":"Fun","channels":[
            {"id":"10","type":0,"name":"memes-2"},{"id":"11","type":0,"name":"general"}]}]}"#;
        let (v, frame) = dispatch(&q, &mut h, "READY", ready);
        assert_eq!(v, Verdict::Changed);
        assert_eq!(
            ids(frame.get("d").unwrap().get("guilds").unwrap().as_list()[0]
                .get("channels")
                .unwrap()),
            [11]
        );
        assert_eq!(
            dispatch(&q, &mut h, "CHANNEL_UPDATE", TEXT).0,
            Verdict::Drop
        );
        assert_eq!(
            dispatch(&q, &mut h, "CHANNEL_UPDATE", r#"{"id":"11"}"#).0,
            Verdict::Pass
        );
        let mut page = j(r#"[{"id":"10"},{"id":"11"}]"#);
        let v = q.on_event(
            &mut h,
            Event::RestResponse {
                method: "GET",
                route: "/guilds/5/channels",
                status: 200,
                body: &mut page,
            },
        );
        assert_eq!(v, Verdict::Changed);
        assert_eq!(ids(&page), [11]);
    }

    #[test]
    fn the_page_lists_it_and_showing_sends_it_back() {
        let p = HideChannels::new();
        let mut h = host();
        dispatch(
            &p,
            &mut h,
            "GUILD_CREATE",
            r#"{"id":"5","name":"Fun","channels":[]}"#,
        );
        hide(&p, &mut h);
        p.on_event(
            &mut h,
            Event::Ui(UiEvent::SettingsPageAction { entry: PAGE }),
        );
        let rows: Vec<_> = h.modals[0]
            .body
            .iter()
            .filter_map(|i| match i {
                ModalItem::Row {
                    action,
                    title,
                    detail,
                    ..
                } => Some((action.clone(), title.clone(), detail.clone())),
                _ => None,
            })
            .collect();
        assert_eq!(rows, [("show:10".into(), "#memes".into(), "Fun".into())]);
        p.on_event(
            &mut h,
            Event::Ui(UiEvent::ModalAction {
                modal: WINDOW,
                action: "show:10",
            }),
        );
        let f = h.dispatched.last().unwrap();
        assert_eq!(f.str_at(&["t"]), Some("CHANNEL_UPDATE"));
        assert_eq!(f.str_at(&["d", "name"]), Some("memes"));
        assert_eq!(h.kv.get(KEY), Some(&Val::List(vec![])));
        assert_eq!(
            dispatch(&p, &mut h, "CHANNEL_UPDATE", TEXT).0,
            Verdict::Pass
        );
    }

    #[test]
    fn categories_threads_and_failures_are_said() {
        let p = HideChannels::new();
        let mut h = Rec::default();
        let mut ok = HostResponse::new(200);
        ok.body = Some(j(r#"{"id":"10","type":4,"guild_id":"5","name":"cat"}"#));
        h.rest_answers
            .insert(format!("GET /channels/{CHANNEL}"), ok);
        hide(&p, &mut h);
        assert!(h.dispatched.is_empty());
        assert_eq!(h.notes[0].1, "Categories and threads cannot be hidden.");
        let mut missing = Rec::default();
        hide(&p, &mut missing);
        assert_eq!(missing.notes[0].1, "The channel could not be loaded.");
    }

    #[test]
    fn a_real_deletion_forgets_it() {
        let p = HideChannels::new();
        let mut h = host();
        hide(&p, &mut h);
        assert_eq!(
            dispatch(&p, &mut h, "CHANNEL_DELETE", TEXT).0,
            Verdict::Pass
        );
        assert_eq!(h.kv.get(KEY), Some(&Val::List(vec![])));
    }
}
