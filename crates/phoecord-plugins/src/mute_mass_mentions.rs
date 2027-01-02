//! MuteMassMentions: `@everyone`, `@here` and role mentions stop pinging you in every server at
//! once, without going through each server's notification settings.
//!
//! PhoeCord's own plugin. Discord marks a message that pings many people with
//! `mention_everyone` (for `@everyone` and `@here` alike) and lists the roles it pings in
//! `mention_roles`; the client decides from those two fields whether the message is a mention of
//! yours (the badge, the sound, the highlighted row). So on the way in, `MESSAGE_CREATE`,
//! `MESSAGE_UPDATE` and the history pages of `GET /channels/{id}/messages` lose them:
//! `mention_everyone` becomes `false` and `mention_roles` empty. The text stays as it is, and so
//! do pings of you by name and replies to you.
//!
//! Settings (`[plugins.mute_mass_mentions]`, off by default):
//! - `everyone`, `here`, `roles` (all on): which kinds are muted. `@everyone` and `@here` share
//!   one flag, so which of them a message has is read from its text; a message whose text names
//!   neither (only an edit time came) goes by `everyone`.
//! - `exceptServers` (a list of server ids): servers where these mentions still ping. The
//!   server's menu has "Mute or Allow Mass Mentions Here", which adds or takes off the server it
//!   was opened on.
//!
//! Direct messages and group chats have no such mentions and are left alone. Mention counts
//! Discord itself keeps (the number on a server's icon after a restart) come from Discord's read
//! state, which this plugin does not change.

use crate::state::{dispatch_data_mut, is_one_of};
use phoecord_core::route::{lists_messages, message_route_channel};
use phoecord_core::{
    Event, EventKind, Host, Manifest, MenuEntry, MenuKind, Plugin, UiEvent, Val, Verdict,
};

pub const PLUGIN_ID: &str = "mute_mass_mentions";
/// The server menu entry that adds or takes off the server in `exceptServers`.
const MENU_TOGGLE: &str = "mute_mass_mentions_server";
const EVENTS: &[&str] = &["MESSAGE_CREATE", "MESSAGE_UPDATE"];
pub const EXCEPT: &str = "exceptServers";

/// What is muted, read from the settings for each message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Mute {
    everyone: bool,
    here: bool,
    roles: bool,
}

impl Mute {
    fn read(host: &dyn Host) -> Mute {
        let on = |key| host.setting(key).and_then(|v| v.as_bool()).unwrap_or(true);
        Mute {
            everyone: on("everyone"),
            here: on("here"),
            roles: on("roles"),
        }
    }
}

/// The ids in `text`: separated by commas or blanks, anything else skipped.
fn ids_in(text: &str) -> Vec<u64> {
    text.split(|c: char| c == ',' || c.is_whitespace())
        .filter_map(|w| w.parse().ok())
        .collect()
}

/// The servers of `exceptServers`.
fn excepted(host: &dyn Host) -> Vec<u64> {
    match host.setting(EXCEPT) {
        Some(Val::Str(s)) => ids_in(&s),
        Some(Val::List(items)) => items
            .iter()
            .filter_map(Val::as_str)
            .flat_map(ids_in)
            .collect(),
        _ => Vec::new(),
    }
}

/// Whether the text has `word` as a mention: not right after a letter, digit or `_`, as Discord
/// reads `@everyone`. Code is not looked at more closely: Discord sets no flag for a mention in a
/// code block in the first place.
fn names(text: &str, word: &str) -> bool {
    text.match_indices(word).any(|(at, _)| {
        !text[..at]
            .chars()
            .next_back()
            .is_some_and(|c| c.is_alphanumeric() || c == '_')
    })
}

/// Takes the muted mentions off `message`; whether anything changed.
fn mute(message: &mut Val, mute: Mute) -> bool {
    let mut changed = false;
    if message.get("mention_everyone").and_then(Val::as_bool) == Some(true) {
        let text = message.str_at(&["content"]).unwrap_or("");
        let (everyone, here) = (names(text, "@everyone"), names(text, "@here"));
        let keeps = if everyone || here {
            (everyone && !mute.everyone) || (here && !mute.here)
        } else {
            !mute.everyone
        };
        if !keeps {
            message.set("mention_everyone", Val::Bool(false));
            changed = true;
        }
    }
    if mute.roles
        && message
            .get("mention_roles")
            .is_some_and(|r| !r.as_list().is_empty())
    {
        message.set("mention_roles", Val::List(Vec::new()));
        changed = true;
    }
    changed
}

pub struct MuteMassMentions {
    manifest: Manifest,
}

impl MuteMassMentions {
    pub fn new() -> MuteMassMentions {
        let mut m = Manifest::new(
            PLUGIN_ID,
            "MuteMassMentions",
            env!("CARGO_PKG_VERSION"),
            "Mute @everyone, @here and role mentions in every server, with servers to leave out",
        );
        m.authors = vec!["Cheterin Group".into()];
        m.layers = vec![phoecord_core::Layer::Network, phoecord_core::Layer::Ui];
        m.menu = vec![
            MenuEntry::new(MENU_TOGGLE, "menu-mute-mass-mentions")
                .with_icon("BellSlash")
                .in_menu(MenuKind::Server),
        ];
        MuteMassMentions { manifest: m }
    }

    /// The server of `message`, from the message or the channel it is in.
    fn guild_of(host: &dyn Host, message: &Val, channel: Option<u64>) -> Option<u64> {
        message.id_at(&["guild_id"]).or_else(|| {
            channel
                .or_else(|| message.id_at(&["channel_id"]))
                .and_then(|c| host.channel_guild(c))
        })
    }

    fn apply(&self, host: &dyn Host, message: &mut Val, channel: Option<u64>) -> bool {
        let Some(guild) = Self::guild_of(host, message, channel) else {
            return false;
        };
        if excepted(host).contains(&guild) {
            return false;
        }
        mute(message, Mute::read(host))
    }

    /// The server menu's entry: `guild` goes into `exceptServers`, or out of it.
    fn toggle(&self, host: &mut dyn Host, guild: u64) {
        let mut list = excepted(host);
        let allowed = if let Some(at) = list.iter().position(|&g| g == guild) {
            list.remove(at);
            false
        } else {
            list.push(guild);
            true
        };
        let value = Val::List(list.iter().map(|g| Val::Str(g.to_string())).collect());
        let title = host.t("menu-mute-mass-mentions", &[]);
        let body = match host.set_setting(EXCEPT, value) {
            Ok(()) if allowed => host.t("mute-mass-mentions-allowed", &[]),
            Ok(()) => host.t("mute-mass-mentions-muted", &[]),
            Err(e) => host.t("mute-mass-mentions-not-saved", &[("error", &e)]),
        };
        host.notify(&title, &body);
    }
}

impl Default for MuteMassMentions {
    fn default() -> Self {
        Self::new()
    }
}

impl Plugin for MuteMassMentions {
    fn manifest(&self) -> &Manifest {
        &self.manifest
    }

    fn wants(&self, event: &EventKind) -> bool {
        match event {
            EventKind::Dispatch { name } => is_one_of(name, EVENTS),
            EventKind::RestResponse { method, route } => lists_messages(method, route),
            EventKind::Ui { name } => *name == "server_menu_action",
            _ => false,
        }
    }

    fn wants_gateway(&self) -> bool {
        true
    }

    fn on_event(&self, host: &mut dyn Host, event: Event<'_>) -> Verdict {
        let changed = match event {
            Event::Ui(UiEvent::ServerMenuAction {
                entry: MENU_TOGGLE,
                guild_id,
            }) => {
                self.toggle(host, guild_id);
                false
            }
            Event::Dispatch { name, payload, .. } if is_one_of(name, EVENTS) => {
                self.apply(host, dispatch_data_mut(payload), None)
            }
            Event::RestResponse {
                route,
                status: 200..=299,
                body,
                ..
            } => {
                let channel = message_route_channel(route);
                let mut changed = false;
                if let Some(list) = body.as_list_mut() {
                    for m in list {
                        changed |= self.apply(host, m, channel);
                    }
                }
                changed
            }
            _ => false,
        };
        if changed {
            Verdict::Changed
        } else {
            Verdict::Pass
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::{Rec, j};

    const GUILD: u64 = 5;
    const CHANNEL: u64 = 10;

    fn host() -> Rec {
        let mut h = Rec::default();
        h.channel_guilds.insert(CHANNEL, GUILD);
        h
    }

    fn create(p: &MuteMassMentions, h: &mut Rec, d: &str) -> (Verdict, Val) {
        let mut payload = j(&format!(r#"{{"op":0,"t":"MESSAGE_CREATE","d":{d}}}"#));
        let v = p.on_event(
            h,
            Event::Dispatch {
                name: "MESSAGE_CREATE",
                payload: &mut payload,
                extra: &mut Vec::new(),
            },
        );
        (v, payload.get("d").unwrap().clone())
    }

    fn flags(d: &Val) -> (bool, usize) {
        (
            d.get("mention_everyone").and_then(Val::as_bool).unwrap(),
            d.get("mention_roles").unwrap().as_list().len(),
        )
    }

    const EVERYONE: &str = r#"{"id":"1","channel_id":"10","content":"hey @everyone",
        "mention_everyone":true,"mention_roles":["7"],"mentions":[{"id":"3"}]}"#;

    #[test]
    fn everyone_and_roles_go_and_the_rest_stays() {
        let p = MuteMassMentions::new();
        let mut h = host();
        let (v, d) = create(&p, &mut h, EVERYONE);
        assert_eq!(v, Verdict::Changed);
        assert_eq!(flags(&d), (false, 0));
        assert_eq!(d.str_at(&["content"]), Some("hey @everyone"));
        assert_eq!(d.get("mentions").unwrap().as_list().len(), 1);
    }

    #[test]
    fn each_kind_has_its_switch() {
        let p = MuteMassMentions::new();
        let mut h = host();
        h.settings.insert("everyone".into(), Val::Bool(false));
        let (_, d) = create(&p, &mut h, EVERYONE);
        assert_eq!(flags(&d), (true, 0), "@everyone stays, the role goes");

        let here = r#"{"id":"2","channel_id":"10","content":"@here look","mention_everyone":true,
            "mention_roles":[]}"#;
        let (v, d) = create(&p, &mut h, here);
        assert_eq!(v, Verdict::Changed);
        assert_eq!(flags(&d), (false, 0), "@here is muted with everyone off");

        h.settings.insert("here".into(), Val::Bool(false));
        h.settings.insert("roles".into(), Val::Bool(false));
        let (v, d) = create(&p, &mut h, EVERYONE);
        assert_eq!(v, Verdict::Pass);
        assert_eq!(flags(&d), (true, 1));
    }

    #[test]
    fn a_word_that_only_ends_in_it_is_no_mention() {
        assert!(names("@everyone", "@everyone"));
        assert!(names("hi, @here!", "@here"));
        assert!(!names("mail@here.com", "@here"));
        assert!(!names("hi", "@here"));
    }

    #[test]
    fn excepted_servers_and_dms_are_left_alone() {
        let p = MuteMassMentions::new();
        let mut h = host();
        h.settings
            .insert(EXCEPT.into(), Val::List(vec![Val::Str(GUILD.to_string())]));
        let (v, d) = create(&p, &mut h, EVERYONE);
        assert_eq!(v, Verdict::Pass);
        assert_eq!(flags(&d), (true, 1));

        let mut h = Rec::default();
        let dm = r#"{"id":"1","channel_id":"99","content":"@everyone","mention_everyone":true,
            "mention_roles":[]}"#;
        assert_eq!(create(&p, &mut h, dm).0, Verdict::Pass);
    }

    #[test]
    fn history_pages_lose_them_too() {
        let p = MuteMassMentions::new();
        let mut h = host();
        let mut page = j(&format!("[{EVERYONE}]"));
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
        assert_eq!(flags(&page.as_list()[0]), (false, 0));
    }

    #[test]
    fn the_server_menu_adds_and_takes_off_the_server() {
        let p = MuteMassMentions::new();
        assert_eq!(p.manifest().menu[0].menu, MenuKind::Server);
        let mut h = host();
        let click = |p: &MuteMassMentions, h: &mut Rec| {
            p.on_event(
                h,
                Event::Ui(UiEvent::ServerMenuAction {
                    entry: MENU_TOGGLE,
                    guild_id: GUILD,
                }),
            )
        };
        click(&p, &mut h);
        assert_eq!(h.written[0], (EXCEPT.into(), j(r#"["5"]"#)));
        assert!(h.notes[0].1.contains("ping"), "{:?}", h.notes);
        h.settings.insert(EXCEPT.into(), j(r#"["5","6"]"#));
        click(&p, &mut h);
        assert_eq!(h.written[1], (EXCEPT.into(), j(r#"["6"]"#)));
    }
}
