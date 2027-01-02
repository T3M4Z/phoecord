//! ChannelTabs: tabs of channels above the chat, and a bar of bookmarks (4.5.1).
//!
//! After the idea of BetterDiscord's ChannelTabs; no code of it was used.
//!
//! **Tabs.** Phoenix has channel tabs of its own (opening, pinning, moving, reopening a closed one,
//! its keys), behind Discord's experiment [`EXPERIMENT`]. The plugin turns them on instead of
//! drawing others: the experiment's assignment in `READY` and `GET /experiments` becomes the
//! variant with the tabs, the same rewrite the Experiments page makes ([`crate::experiment_data`]).
//! An account Discord gave a variant with tabs keeps it. The Experiments plugin runs after this
//! one, so a variant the user picked there still wins. The client reads it when it signs in: a
//! change applies after a restart.
//!
//! **Bookmarks.** The client has none. They are kept in the setting `bookmarks`, one text per
//! bookmark: `<server or @me>/<channel>/<name>` or a Discord link ([`Bookmark`]). "Bookmark" in a
//! channel's menu adds the channel or takes it out; the bar's first button does the same for the
//! channel or direct message on screen. The loader draws the bar under the tabs; a click comes back
//! as the title bar entry [`OPEN_BOOKMARK`] with the bookmark's channel ID and opens it with
//! `Host::open_link_in_client`.
//!
//! `[plugins.channel_tabs]`, off by default; `bookmarkBar`, on; `bookmarks` and
//! `bookmarkGroups`, empty. `bookmarkGroupOnStart` can select an existing group on startup.

use crate::experiment_data::{self as data, Overrides, Seen};
use crate::state::dispatch_data_mut;
pub use phoecord_core::channel_bookmarks::{
    BOOKMARK_GROUPS, BOOKMARKS, Bookmark, GROUP_ON_START, MAX_BOOKMARKS, PLUGIN_ID, bookmarks_of,
};
use phoecord_core::channel_bookmarks::{EDIT_GROUPS, clean_name as clean};
use phoecord_core::{
    Event, EventKind, Host, Manifest, MenuEntry, MenuKind, Plugin, UiEvent, Val, Verdict,
};
use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};

mod groups;
/// Discord's experiment for its channel tabs.
pub const EXPERIMENT: &str = "2026-12-desktop-channel-tabs";
/// Its first variant with the tabs; every higher one has them too.
const WITH_TABS: i64 = 1;

/// The setting that shows the bar.
pub const BAR: &str = "bookmarkBar";

/// The entry of a channel's menu.
const MENU: &str = "bookmark";
/// The bar's button for the channel on screen.
pub const TOGGLE: &str = "bookmark_shown";
/// The title bar action whose channel ID identifies the bookmark to open.
pub const OPEN_BOOKMARK: &str = "bookmark_open";
/// Older loaders send the bookmark's position in their title bar entry.
const OPEN: &str = "bookmark_";

/// The title bar entry a click on the bookmark at `index` is delivered as.
pub fn entry_of(index: usize) -> String {
    format!("{OPEN}{index}")
}

fn index_of(entry: &str) -> Option<usize> {
    entry.strip_prefix(OPEN)?.parse().ok()
}

fn bookmarks(host: &dyn Host) -> Vec<Bookmark> {
    let kept = host.setting(BOOKMARKS);
    let texts = kept.as_ref().map(Val::as_list).unwrap_or(&[]);
    bookmarks_of(texts.iter().filter_map(Val::as_str))
}

/// What to call the channel object `c`: its own name, else the names of who is in it.
fn name_of(c: &Val) -> Option<String> {
    if let Some(name) = c.str_at(&["name"]).and_then(clean) {
        return Some(name);
    }
    let people: Vec<&str> = c
        .get("recipients")
        .map(Val::as_list)
        .unwrap_or(&[])
        .iter()
        .filter_map(|u| u.str_at(&["global_name"]).or(u.str_at(&["username"])))
        .collect();
    clean(&people.join(", "))
}

/// The bookmark for `channel`, its server and name as Discord has them.
fn ask(host: &mut dyn Host, channel: u64, guild: Option<u64>) -> Result<Bookmark, String> {
    let answer = host.rest("GET", &format!("/channels/{channel}"), None)?;
    let body = match (answer.status, &answer.body) {
        (200..=299, Some(body)) => body,
        (status, _) => return Err(format!("HTTP {status}")),
    };
    Ok(Bookmark {
        guild: body.id_at(&["guild_id"]).or(guild),
        channel,
        name: name_of(body).unwrap_or_else(|| channel.to_string()),
    })
}

/// Adds `channel` to the bookmarks, or takes it out when it is one.
fn toggle(host: &mut dyn Host, channel: u64, guild: Option<u64>) {
    let kept = host.setting(BOOKMARKS);
    let mut rows = kept.as_ref().map(Val::as_list).unwrap_or_default().to_vec();
    let before = rows.len();
    rows.retain(|row| {
        row.as_str()
            .and_then(Bookmark::parse)
            .is_none_or(|bookmark| bookmark.channel != channel)
    });
    if rows.len() == before {
        if bookmarks_of(rows.iter().filter_map(Val::as_str)).len() >= MAX_BOOKMARKS {
            let max = MAX_BOOKMARKS.to_string();
            return say(host, "channel_tabs-full", &[("max", &max)]);
        }
        match ask(host, channel, guild) {
            Ok(one) => rows.push(Val::Str(one.text())),
            Err(e) => return say(host, "channel_tabs-not-saved", &[("error", &e)]),
        }
    }
    if let Err(e) = host.set_setting(BOOKMARKS, Val::List(rows)) {
        say(host, "channel_tabs-not-saved", &[("error", &e)]);
    }
}

fn open(host: &mut dyn Host, bookmark: Option<Bookmark>) {
    if let Some(bookmark) = bookmark
        && let Err(e) = host.open_link_in_client(&bookmark.link())
    {
        say(host, "channel_tabs-not-opened", &[("error", &e)]);
    }
}

fn say(host: &mut dyn Host, key: &str, args: &[(&str, &str)]) {
    let title = host.t("channel_tabs-title", &[]);
    let text = host.t(key, args);
    host.notify(&title, &text);
}

fn hash() -> u32 {
    data::murmur3(EXPERIMENT.as_bytes())
}

/// Nothing to change where Discord gave the account tabs itself.
fn overrides(seen: &HashMap<u32, Seen>) -> Overrides {
    let assigned = seen.get(&hash()).and_then(|s| s.assigned);
    if assigned.is_some_and(|variant| variant >= WITH_TABS) {
        return Overrides::new();
    }
    Overrides::from([(hash(), WITH_TABS)])
}

fn is_experiments_route(method: &str, route: &str) -> bool {
    method == "GET" && route.trim_matches('/').split('?').next() == Some("experiments")
}

fn verdict(host: &mut dyn Host, changed: bool, place: &str) -> Verdict {
    if !changed {
        return Verdict::Pass;
    }
    host.log(&format!(
        "{PLUGIN_ID}: Discord's channel tabs ({EXPERIMENT}) turned on in {place}"
    ));
    Verdict::Changed
}

/// What an account's `READY` said, for its `GET /experiments` later.
#[derive(Default)]
struct Known {
    seen: HashMap<u32, Seen>,
    guilds: Vec<Val>,
}

pub struct ChannelTabs {
    manifest: Manifest,
    /// By account: two of them can share the process.
    known: Mutex<HashMap<Option<u64>, Known>>,
}

impl ChannelTabs {
    pub fn new() -> ChannelTabs {
        let mut m = Manifest::new(
            PLUGIN_ID,
            "ChannelTabs",
            env!("CARGO_PKG_VERSION"),
            "Tabs of channels above the chat and a bar of bookmarks (Phoenix, restart needed)",
        );
        m.layers = vec![phoecord_core::Layer::Ui];
        m.authors = vec!["ibryew".into()];
        m.menu = vec![
            MenuEntry::new(MENU, "channel_tabs-bookmark")
                .with_icon("Pin")
                .in_menu(MenuKind::Channel),
            MenuEntry::new(TOGGLE, "channel_tabs-bookmark").in_menu(MenuKind::TitleBar),
            MenuEntry::new(OPEN_BOOKMARK, "channel_tabs-bookmark").in_menu(MenuKind::TitleBar),
            MenuEntry::new(EDIT_GROUPS, "channel_tabs-groups-title").in_menu(MenuKind::TitleBar),
        ];
        m.menu.extend((0..MAX_BOOKMARKS).map(|i| {
            MenuEntry::new(entry_of(i), "channel_tabs-bookmark").in_menu(MenuKind::TitleBar)
        }));
        ChannelTabs {
            manifest: m,
            known: Mutex::default(),
        }
    }

    fn known(&self) -> std::sync::MutexGuard<'_, HashMap<Option<u64>, Known>> {
        self.known.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Default for ChannelTabs {
    fn default() -> Self {
        Self::new()
    }
}

impl Plugin for ChannelTabs {
    fn manifest(&self) -> &Manifest {
        &self.manifest
    }

    fn wants(&self, event: &EventKind) -> bool {
        match event {
            EventKind::Dispatch { name } => *name == "READY",
            EventKind::RestResponse { method, route } => is_experiments_route(method, route),
            EventKind::Ui { name } => {
                matches!(
                    *name,
                    "channel_menu_action" | "title_bar_action" | "modal_action" | "modal_closed"
                )
            }
            _ => false,
        }
    }

    fn wants_gateway(&self) -> bool {
        true
    }

    fn on_event(&self, host: &mut dyn Host, event: Event<'_>) -> Verdict {
        match event {
            Event::Dispatch {
                name: "READY",
                payload,
                ..
            } => {
                let d = dispatch_data_mut(payload);
                let seen = data::learn(d);
                let me = d.id_at(&["user", "id"]).or(host.self_id());
                let changed = data::apply_ready(d, &overrides(&seen), &seen, me);
                let guilds = data::guilds_of(d);
                self.known().insert(me, Known { seen, guilds });
                verdict(host, changed, "READY")
            }
            Event::RestResponse {
                method,
                route,
                status: 200,
                body,
            } if is_experiments_route(method, route) => {
                let me = host.self_id();
                let known = self.known();
                // Before `READY` nothing is known: then the answer alone says what is assigned.
                let none = Known::default();
                let k = known.get(&me).unwrap_or(&none);
                let changed = data::apply_rest(body, &overrides(&k.seen), &k.seen, &k.guilds);
                drop(known);
                verdict(host, changed, "GET /experiments")
            }
            Event::Ui(UiEvent::ChannelMenuAction {
                entry: MENU,
                channel_id,
                guild_id,
            }) => {
                toggle(host, channel_id, guild_id);
                Verdict::Pass
            }
            Event::Ui(UiEvent::TitleBarAction { entry, channel_id }) => {
                match (entry, channel_id) {
                    (TOGGLE, Some(channel)) => {
                        let guild = host.channel_guild(channel);
                        toggle(host, channel, guild);
                    }
                    (TOGGLE, None) => say(host, "channel_tabs-no-channel", &[]),
                    (EDIT_GROUPS, Some(channel)) => groups::show(host, channel),
                    (OPEN_BOOKMARK, Some(channel)) => {
                        let bookmark = bookmarks(host).into_iter().find(|b| b.channel == channel);
                        open(host, bookmark);
                    }
                    _ => {
                        if let Some(index) = index_of(entry) {
                            let bookmark = bookmarks(host).into_iter().nth(index);
                            open(host, bookmark);
                        }
                    }
                }
                Verdict::Pass
            }
            Event::Ui(UiEvent::ModalAction { modal, action }) => {
                groups::action(host, modal, action);
                Verdict::Pass
            }
            _ => Verdict::Pass,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::{Rec, j};
    use phoecord_core::channel_bookmarks::{
        CREATE_GROUP, RENAME_BOOKMARK, SAVE_BOOKMARK_NAME, modal_channel,
    };

    fn ready(p: &ChannelTabs, h: &mut Rec, payload: &mut Val) -> Verdict {
        p.on_event(
            h,
            Event::Dispatch {
                name: "READY",
                payload,
                extra: &mut Vec::new(),
            },
        )
    }

    fn payload(bucket: i64) -> Val {
        j(&format!(
            r#"{{"op":0,"t":"READY","d":{{"user":{{"id":"5"}},"experiments":[[{},0,{bucket},-1,0],[7,0,2,-1,0]]}}}}"#,
            hash()
        ))
    }

    fn bucket(list: &Val, hash: u32) -> Option<i64> {
        list.as_list()
            .iter()
            .map(Val::as_list)
            .find(|e| e[0].as_i64() == Some(hash.into()))
            .and_then(|e| e[2].as_i64())
    }

    fn click(h: &mut Rec, entry: &str, channel_id: Option<u64>) {
        ChannelTabs::new().on_event(h, Event::Ui(UiEvent::TitleBarAction { entry, channel_id }));
    }

    fn kept(texts: &[&str]) -> Val {
        Val::List(texts.iter().map(|t| Val::Str((*t).into())).collect())
    }

    #[test]
    fn the_tabs_are_on_in_ready_and_the_rest_answer() {
        let p = ChannelTabs::new();
        let mut h = Rec {
            self_id: Some(5),
            ..Rec::default()
        };
        let mut d = payload(0);
        assert_eq!(ready(&p, &mut h, &mut d), Verdict::Changed);
        let list = d.at(&["d", "experiments"]).unwrap();
        assert_eq!(bucket(list, hash()), Some(WITH_TABS));
        assert_eq!(bucket(list, 7), Some(2), "the other experiment stays");

        let route = "/experiments?with_guild_experiments=true";
        assert!(p.wants(&EventKind::RestResponse {
            method: "GET",
            route
        }));
        let mut body = j(&format!(r#"{{"assignments":[[{},0,0,-1,0]]}}"#, hash()));
        let v = p.on_event(
            &mut h,
            Event::RestResponse {
                method: "GET",
                route,
                status: 200,
                body: &mut body,
            },
        );
        assert_eq!(v, Verdict::Changed);
        let list = body.get("assignments").unwrap();
        assert_eq!(bucket(list, hash()), Some(WITH_TABS));
    }

    #[test]
    fn an_account_not_in_the_experiment_is_put_in_it() {
        let mut h = Rec::default();
        let mut d = j(r#"{"op":0,"t":"READY","d":{"user":{"id":"5"},"experiments":[]}}"#);
        assert_eq!(ready(&ChannelTabs::new(), &mut h, &mut d), Verdict::Changed);
        let list = d.at(&["d", "experiments"]).unwrap();
        assert_eq!(bucket(list, hash()), Some(WITH_TABS));
    }

    #[test]
    fn a_variant_with_tabs_from_discord_stays() {
        for variant in [1, 2] {
            let mut h = Rec::default();
            let mut d = payload(variant);
            let before = d.clone();
            assert_eq!(ready(&ChannelTabs::new(), &mut h, &mut d), Verdict::Pass);
            assert_eq!(d, before);
        }
    }

    #[test]
    fn a_bookmark_reads_back_as_written_with_any_name() {
        for one in [
            Bookmark {
                guild: Some(1),
                channel: 2,
                name: "a/b c".into(),
            },
            Bookmark {
                guild: None,
                channel: 3,
                name: "Ann, Bob".into(),
            },
        ] {
            assert_eq!(Bookmark::parse(&one.text()), Some(one));
        }
        assert_eq!(Bookmark::parse("1/2").unwrap().name, "2");
        for bad in ["", "x", "1", "1/x/n", "0/2/n", "1/0/n", "@you/2/n"] {
            assert_eq!(Bookmark::parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn a_channel_is_kept_once_and_the_list_has_an_end() {
        let all = bookmarks_of(["1/2/a", "nonsense", "1/2/b", "@me/3/c"]);
        let names: Vec<&str> = all.iter().map(|b| b.name.as_str()).collect();
        assert_eq!(names, ["a", "c"]);
        let many: Vec<String> = (1..=MAX_BOOKMARKS + 1)
            .map(|i| format!("1/{i}/n"))
            .collect();
        let all = bookmarks_of(many.iter().map(String::as_str));
        assert_eq!(all.len(), MAX_BOOKMARKS);
    }

    #[test]
    fn the_channel_menu_adds_a_channel_and_takes_it_out() {
        let p = ChannelTabs::new();
        let pasted = "https://discord.com/channels/@me/9/91 | Friend";
        let mut h = Rec::default().with(BOOKMARKS, kept(&[pasted])).answer(
            "GET",
            "/channels/2",
            200,
            r#"{"id":"2","guild_id":"1","name":"general"}"#,
        );
        let event = || {
            Event::Ui(UiEvent::ChannelMenuAction {
                entry: MENU,
                channel_id: 2,
                guild_id: Some(1),
            })
        };
        p.on_event(&mut h, event());
        assert_eq!(
            h.written,
            [(BOOKMARKS.to_string(), kept(&[pasted, "1/2/general"]))]
        );
        h = h.with(
            BOOKMARKS,
            kept(&[pasted, "1/2/general", "https://discord.com/channels/1/2"]),
        );
        p.on_event(&mut h, event());
        assert_eq!(h.written[1].1, kept(&[pasted]));
        assert_eq!(h.rest_calls.len(), 1, "taking out asks nothing");
    }

    #[test]
    fn the_button_keeps_the_channel_on_screen_and_a_dm_by_who_is_in_it() {
        let mut h = Rec::default().answer(
            "GET",
            "/channels/3",
            200,
            r#"{"id":"3","name":null,"recipients":[{"username":"ann","global_name":"Ann"},{"username":"bob","global_name":null}]}"#,
        );
        click(&mut h, TOGGLE, Some(3));
        assert_eq!(h.written[0].1, kept(&["@me/3/Ann, bob"]));
        click(&mut h, TOGGLE, None);
        assert_eq!(h.written.len(), 1);
        assert_eq!(h.notes.len(), 1, "no channel on screen is said");
    }

    #[test]
    fn nothing_is_written_when_discord_does_not_answer_or_the_bar_is_full() {
        let mut h = Rec::default();
        click(&mut h, TOGGLE, Some(3));
        let many: Vec<String> = (1..=MAX_BOOKMARKS).map(|i| format!("1/{i}/n")).collect();
        let many: Vec<&str> = many.iter().map(String::as_str).collect();
        h = h.with(BOOKMARKS, kept(&many));
        click(&mut h, TOGGLE, Some(300));
        assert!(h.written.is_empty());
        assert_eq!((h.notes.len(), h.rest_calls.len()), (2, 1));
    }

    #[test]
    fn a_click_on_a_bookmark_opens_its_channel() {
        let mut h = Rec::default().with(BOOKMARKS, kept(&["1/2/a", "@me/3/b"]));
        click(&mut h, &entry_of(0), Some(77));
        click(&mut h, &entry_of(1), None);
        click(&mut h, &entry_of(2), None);
        let urls: Vec<String> = h.client_links.iter().map(|l| l.app_url()).collect();
        assert_eq!(
            urls,
            ["discord://-/channels/1/2", "discord://-/channels/@me/3"]
        );
    }

    #[test]
    fn pasted_discord_links_open_the_channel_and_keep_optional_labels() {
        let links = [
            " https://ptb.discord.com/channels/1/2/99 | Release | Notes ",
            "discord://-/channels/@me/3",
            "https://discord.com.example.com/channels/1/4",
        ];
        let bookmarks = bookmarks_of(links);
        assert_eq!(bookmarks.len(), 2);
        assert_eq!(bookmarks[0].text(), "1/2/Release | Notes");
        assert_eq!(bookmarks[1].text(), "@me/3/3");
        let mut h = Rec::default().with(BOOKMARKS, kept(&links));
        click(&mut h, OPEN_BOOKMARK, Some(2));
        click(&mut h, OPEN_BOOKMARK, Some(3));
        let urls: Vec<_> = h.client_links.iter().map(|link| link.app_url()).collect();
        assert_eq!(
            urls,
            ["discord://-/channels/1/2", "discord://-/channels/@me/3"]
        );
    }

    #[test]
    fn the_bookmark_group_editor_marks_existing_memberships() {
        let mut h = Rec::default()
            .with(BOOKMARKS, kept(&["@me/3/Friend"]))
            .with(
                phoecord_core::channel_bookmarks::GROUPS_ALIAS,
                kept(&["Work = 2", "Friends = discord://-/channels/@me/3, 3"]),
            );
        h.draws_modals = true;
        click(&mut h, EDIT_GROUPS, Some(3));
        let modal = &h.modals[0];
        assert_eq!(modal_channel(&modal.id), Some(3));
        assert!(
            modal
                .buttons
                .iter()
                .any(|button| button.id == CREATE_GROUP && button.keep_open)
        );
        assert!(modal.body.iter().any(|item| matches!(
            item,
            phoecord_core::ModalItem::Entry { label, selected: true, action, .. }
                if label == "Friends" && action == "remove:Friends"
        )));
        assert!(modal.body.iter().any(|item| matches!(
            item,
            phoecord_core::ModalItem::Entry { label, selected: false, action, .. }
                if label == "Work" && action == "add:Work"
        )));
        assert!(
            modal
                .buttons
                .iter()
                .any(|button| button.id == RENAME_BOOKMARK)
        );
        let modal = modal.id.clone();
        ChannelTabs::new().on_event(
            &mut h,
            Event::Ui(UiEvent::ModalAction {
                modal: &modal,
                action: RENAME_BOOKMARK,
            }),
        );
        assert!(
            h.modals[1]
                .buttons
                .iter()
                .any(|button| button.id == SAVE_BOOKMARK_NAME)
        );
        assert!(h.written.is_empty());
    }

    #[test]
    fn the_bookmark_group_editor_accepts_the_full_group_capacity() {
        use phoecord_core::channel_bookmarks::MAX_GROUPS;

        let rows: Vec<Val> = (1..=MAX_GROUPS)
            .map(|index| Val::Str(format!("Group {index} = 3")))
            .collect();
        let mut h = Rec::default()
            .with(BOOKMARKS, kept(&["@me/3/Friend"]))
            .with(BOOKMARK_GROUPS, Val::List(rows));
        h.draws_modals = true;
        click(&mut h, EDIT_GROUPS, Some(3));
        let modal = &h.modals[0];
        modal.check().unwrap();
        assert_eq!(modal.item_actions().len(), MAX_GROUPS);
        assert!(modal.buttons.iter().all(|button| button.id != CREATE_GROUP));
    }

    #[test]
    fn the_bookmark_group_editor_picks_a_group_and_confirms_its_removal() {
        use phoecord_core::channel_bookmarks::{
            PICK_GROUP_TO_EDIT, REMOVE_GROUP, REQUEST_REMOVE_GROUP, SAVE_GROUP_NAME,
            group_edit_target, group_modal_id,
        };

        let plugin = ChannelTabs::new();
        let mut h = Rec::default()
            .with(BOOKMARKS, kept(&["@me/3/Friend"]))
            .with(BOOKMARK_GROUPS, kept(&["Work: Archive = 3", "Other = 2"]));
        h.draws_modals = true;
        let modal = group_modal_id(3);
        let mut event = |action| {
            plugin.on_event(
                &mut h,
                Event::Ui(UiEvent::ModalAction {
                    modal: &modal,
                    action,
                }),
            )
        };
        event(PICK_GROUP_TO_EDIT);
        event("edit-group:Work: Archive");
        assert_eq!(
            h.modals[0].item_actions(),
            ["edit-group:Work: Archive", "edit-group:Other"]
        );
        assert_eq!(
            group_edit_target(&h.modals[1].id),
            Some((3, "Work: Archive"))
        );
        assert!(
            h.modals[1]
                .buttons
                .iter()
                .any(|button| button.id == SAVE_GROUP_NAME)
        );
        assert!(
            h.modals[1]
                .buttons
                .iter()
                .any(|button| button.id == REQUEST_REMOVE_GROUP)
        );
        assert!(
            h.modals[1]
                .buttons
                .iter()
                .all(|button| button.id != REMOVE_GROUP)
        );
        let group = h.modals[1].id.clone();
        plugin.on_event(
            &mut h,
            Event::Ui(UiEvent::ModalAction {
                modal: &group,
                action: REQUEST_REMOVE_GROUP,
            }),
        );
        assert_eq!(h.modals[2].id, group);
        assert!(h.modals[2].buttons.iter().any(|button| {
            button.id == REMOVE_GROUP && button.tone == phoecord_core::ButtonTone::Danger
        }));
        assert!(h.written.is_empty());
    }

    #[test]
    fn every_place_has_its_entry() {
        let p = ChannelTabs::new();
        assert!(p.manifest().menu.iter().any(|e| e.id == OPEN_BOOKMARK));
        for i in 0..MAX_BOOKMARKS {
            let entry = entry_of(i);
            assert_eq!(index_of(&entry), Some(i));
            assert!(p.manifest().menu.iter().any(|e| e.id == entry));
        }
        assert_eq!(index_of(TOGGLE), None);
    }

    #[test]
    fn a_channel_click_survives_reordering_and_ignores_removed_bookmarks() {
        let mut h = Rec::default().with(BOOKMARKS, kept(&["@me/3/b", "1/2/a"]));
        click(&mut h, OPEN_BOOKMARK, Some(2));
        click(&mut h, OPEN_BOOKMARK, Some(3));
        h = h.with(BOOKMARKS, kept(&["@me/3/b"]));
        click(&mut h, OPEN_BOOKMARK, Some(2));
        click(&mut h, OPEN_BOOKMARK, None);
        let urls: Vec<_> = h.client_links.iter().map(|link| link.app_url()).collect();
        assert_eq!(
            urls,
            ["discord://-/channels/1/2", "discord://-/channels/@me/3"]
        );
    }
}
