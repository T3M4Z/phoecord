//! GameActivityToggle: your status does not show the game you are playing
//! (Vencord: GameActivityToggle), while the plugin is on and [`HIDE_GAME`] is not `false`. From what is sent it strips the "Playing" activities alone: the
//! other types (Listening, Watching, Streaming, Competing, the custom status) stay, what other
//! PhoeCord plugins add among them. Which of those the client itself still puts in while its own
//! setting (below) is off is up to the client, and has not been checked.
//!
//! The client says who you are in two gateway frames, identify (`op 2`, `d.presence`) and
//! presence update (`op 3`, `d`), see [`crate::presence`]. Both lose their `type 0` ("Playing")
//! activities here. The proxy keeps the newest presence the client sent, as the client made it,
//! and sends it again through the chain whenever the set of enabled plugins or [`HIDE_GAME`]
//! changes, so `phoecord toggle game_activity_toggle`, the settings page's switches, the account
//! panel's quick toggle (`[plugins.quick_toggles]`, task 2.3.17) and the controller button left
//! of the account panel's mute button (the loader's `hooks::panel_buttons`, #1159; there while
//! the plugin is on, unless `showButton = false`) hide the game, and show it again, at once.
//!
//! The gateway never tells a client its own presence, so to your own client that alone changed
//! nothing: it went on showing you the game. Hiding the game therefore also turns off
//! Discord's own setting, as Vencord's button does ("Share my activity",
//! `PreloadedUserSettings.status.show_current_game`), and the client follows it ([`sync`], called
//! by the proxy, on a switch and after each `READY`). That setting covers every detected activity,
//! not games alone. It is turned on again when the game is shown again only if the plugin turned it off
//! ([`KV_HID`]): someone who shares nothing anyway keeps it so.

use crate::outside::{self, Toast, ToastKind};
use crate::presence::{self, PLAYING, carries_presence};
use crate::status_presets::{ROUTE, STATUS, data_version, message, settings_of};
use crate::volume_booster::{base64, proto};
use phoecord_core::{Event, EventKind, Host, Manifest, Plugin, Val, Verdict};

pub const PLUGIN_ID: &str = "game_activity_toggle";
/// The setting the account panel's button flips: whether the game is hidden now. On unless set
/// to `false`, so switching the plugin on hides the game at once.
pub const HIDE_GAME: &str = "hideGame";
/// `StatusSettings.show_current_game`, a `BoolValue`; left out it is on.
const SHOW_CURRENT_GAME: u64 = 3;
/// The accounts whose setting this plugin turned off: this and the account's id.
const KV_HID: &str = "hid-";
/// Tries when the settings changed between the read and the write.
const TRIES: usize = 3;

/// Whether a `StatusSettings` shares the activity; `None` if it does not parse.
fn shares(status: &[u8]) -> Option<bool> {
    let sent = proto::fields(status)?
        .iter()
        .any(|f| f.number == SHOW_CURRENT_GAME && f.wire == proto::LEN);
    let value = message(status, SHOW_CURRENT_GAME)?;
    let on = proto::fields(&value)?
        .iter()
        .rfind(|f| f.number == 1 && f.wire == proto::VARINT)
        .is_some_and(|f| f.data != [0]);
    Some(!sent || on)
}

/// `status` sharing the activity or not, everything else in it as it was.
fn with_sharing(status: &[u8], on: bool) -> Option<Vec<u8>> {
    let mut out: Vec<u8> = proto::fields(status)?
        .iter()
        .filter(|f| f.number != SHOW_CURRENT_GAME)
        .flat_map(|f| f.raw)
        .copied()
        .collect();
    // proto3 leaves a `false` out of its message.
    let value: &[u8] = if on { &[1 << 3, 1] } else { &[] };
    proto::put_message(&mut out, SHOW_CURRENT_GAME, value);
    Some(out)
}

/// Sets the account's setting; whether it was the other way before.
fn set_sharing(host: &mut dyn Host, on: bool) -> Result<bool, String> {
    let answer = |r: Result<phoecord_core::HostResponse, String>| match r {
        Ok(r) if (200..300).contains(&r.status) => Ok(r.body),
        Ok(r) => Err(format!("HTTP {}", r.status)),
        Err(e) => Err(e),
    };
    let unreadable = || "the settings do not read".to_string();
    for _ in 0..TRIES {
        let body = answer(host.rest("GET", ROUTE, None))?;
        let settings = settings_of(body.as_ref()).ok_or_else(unreadable)?;
        let version = data_version(&settings).ok_or_else(unreadable)?;
        let status = message(&settings, STATUS).ok_or_else(unreadable)?;
        if shares(&status).ok_or_else(unreadable)? == on {
            return Ok(false);
        }
        // Only the status: Discord keeps every top-level field an upload leaves out.
        let mut upload = Vec::new();
        let new = with_sharing(&status, on).ok_or_else(unreadable)?;
        proto::put_message(&mut upload, STATUS, &new);
        let mut body = Val::map();
        body.set("settings", Val::Str(base64::encode(&upload)));
        body.set("required_data_version", Val::Int(version as i64));
        let done = answer(host.rest("PATCH", ROUTE, Some(&body)))?;
        let stale = done.as_ref().and_then(|b| b.get("out_of_date"));
        if stale.and_then(Val::as_bool) != Some(true) {
            return Ok(true);
        }
    }
    Err("the settings keep changing".into())
}

/// [`HIDE_GAME`] as `host`, acting for this plugin, has it.
fn hide_game(host: &dyn Host) -> bool {
    host.setting(HIDE_GAME).and_then(|v| v.as_bool()) != Some(false)
}

/// Brings Discord's setting in line with the plugin's switch and [`HIDE_GAME`], for the account
/// of `host`. Called when either changed, also to off, which the plugin itself is not told, and after each
/// `READY`: the switch may have changed while the account was not connected. Calls have to come
/// one at a time, each with a host that reads the switch as it is by then. A plugin that is off and
/// hid nothing for the account makes no request.
pub fn sync(host: &mut dyn Host) {
    let (Some(me), Some(on)) = (host.self_id(), host.plugin_enabled(PLUGIN_ID)) else {
        return;
    };
    let hide = on && hide_game(host);
    let key = format!("{KV_HID}{me}");
    let hid = host.kv_get(&key).and_then(|v| v.as_bool()) == Some(true);
    if !hide && !hid {
        return;
    }
    match set_sharing(host, !hide) {
        Ok(changed) => {
            host.kv_set(&key, Val::Bool(hide && (changed || hid)));
            host.log(if hide {
                "activity hidden"
            } else {
                "activity shown"
            });
        }
        Err(e) => {
            host.log(&format!("Discord's activity setting was not changed: {e}"));
            let toast = Toast {
                kind: ToastKind::Critical,
                text: host.t("game-activity-failed", &[("error", &e)]),
                title: "GameActivityToggle".into(),
            };
            outside::toast_or_notify(host, &toast);
        }
    }
}

pub struct GameActivityToggle {
    manifest: Manifest,
}

impl GameActivityToggle {
    pub fn new() -> GameActivityToggle {
        GameActivityToggle {
            manifest: {
                let mut m = Manifest::new(
                    PLUGIN_ID,
                    "GameActivityToggle",
                    env!("CARGO_PKG_VERSION"),
                    "Hide the game you're playing from your status, switched by a button beside mute or the plugin's settings",
                );
                m.authors = vec!["Cheterin Group".into()];
                m.vencord = Some("GameActivityToggle".into());
                m
            },
        }
    }
}

impl Default for GameActivityToggle {
    fn default() -> Self {
        Self::new()
    }
}

/// Remove "Playing" activities from a send frame (identify or presence update). Returns whether
/// anything was removed. A frame without activities, or any other opcode, is left alone.
fn strip_games(frame: &mut Val) -> bool {
    let Some(list) = presence::presence_mut(frame)
        .and_then(|p| p.get_mut("activities"))
        .and_then(Val::as_list_mut)
    else {
        return false;
    };
    let before = list.len();
    list.retain(|a| presence::activity_type(a) != Some(PLAYING));
    list.len() != before
}

impl Plugin for GameActivityToggle {
    fn manifest(&self) -> &Manifest {
        &self.manifest
    }

    fn wants(&self, event: &EventKind) -> bool {
        matches!(event, EventKind::Send { op } if carries_presence(*op))
    }

    fn wants_gateway(&self) -> bool {
        true
    }

    fn on_event(&self, host: &mut dyn Host, event: Event<'_>) -> Verdict {
        match event {
            Event::Send { op, payload } if carries_presence(op) && hide_game(host) => {
                if strip_games(payload) {
                    Verdict::Changed
                } else {
                    Verdict::Pass
                }
            }
            _ => Verdict::Pass,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use phoecord_plugin_runtime::{Chain, NullHost, Outcome};

    fn json(s: &str) -> Val {
        Val::from_json(serde_json::from_str(s).unwrap())
    }

    /// A presence update as the client sends it while a game runs (Discord's gateway shape).
    const UPDATE: &str = r#"{"op":3,"d":{"since":0,"status":"online","afk":false,"activities":[
        {"type":0,"name":"CS2","application_id":"730","timestamps":{"start":1}},
        {"type":2,"name":"Spotify","id":"spotify:1"},
        {"type":4,"name":"Custom Status","state":"hi","id":"custom"}]}}"#;

    /// Identify with the same presence in `d.presence`.
    const IDENTIFY: &str = r#"{"op":2,"d":{"token":"t","properties":{"os":"Windows"},"compress":false,"presence":{"since":0,"status":"online","afk":false,"activities":[
        {"type":0,"name":"CS2","application_id":"730"},
        {"type":4,"name":"Custom Status","state":"hi","id":"custom"}]}}}"#;

    fn names(frame: &Val, at: &[&str]) -> Vec<String> {
        frame
            .at(at)
            .unwrap()
            .as_list()
            .iter()
            .map(|a| a.str_at(&["name"]).unwrap().to_string())
            .collect()
    }

    #[test]
    fn presence_update_loses_only_the_game() {
        let mut p = json(UPDATE);
        assert!(strip_games(&mut p));
        assert_eq!(
            names(&p, &["d", "activities"]),
            ["Spotify", "Custom Status"]
        );
        assert_eq!(p.str_at(&["d", "status"]), Some("online"));
        assert!(!strip_games(&mut p), "nothing left to strip");
    }

    #[test]
    fn identify_loses_the_game_in_its_presence() {
        let mut p = json(IDENTIFY);
        assert!(strip_games(&mut p));
        assert_eq!(
            names(&p, &["d", "presence", "activities"]),
            ["Custom Status"]
        );
        assert_eq!(p.str_at(&["d", "token"]), Some("t"));
    }

    #[test]
    fn other_frames_and_presences_without_a_game_are_left_alone() {
        let mut hb = json(r#"{"op":1,"d":5}"#);
        assert!(!strip_games(&mut hb));
        let mut voice = json(r#"{"op":4,"d":{"activities":[{"type":0,"name":"x"}]}}"#);
        assert!(!strip_games(&mut voice));
        let mut bare = json(r#"{"op":2,"d":{"token":"t"}}"#);
        assert!(!strip_games(&mut bare), "identify without a presence");
        let mut idle = json(r#"{"op":3,"d":{"status":"idle","activities":[]}}"#);
        assert!(!strip_games(&mut idle));
    }

    #[test]
    fn chain_removes_the_game_from_both_frames() {
        let chain = Chain::new(vec![Box::new(GameActivityToggle::new())]);
        let mut host = NullHost::default();
        let mut p = json(UPDATE);
        assert_eq!(chain.send(&mut host, 3, &mut p), Outcome::Changed);
        assert_eq!(p.at(&["d", "activities"]).unwrap().as_list().len(), 2);
        let mut id = json(IDENTIFY);
        assert_eq!(chain.send(&mut host, 2, &mut id), Outcome::Changed);
        assert_eq!(
            id.at(&["d", "presence", "activities"])
                .unwrap()
                .as_list()
                .len(),
            1
        );
        let mut hb = json(r#"{"op":1,"d":5}"#);
        assert_eq!(chain.send(&mut host, 1, &mut hb), Outcome::Untouched);
        let mut clean = json(r#"{"op":3,"d":{"status":"idle","activities":[]}}"#);
        assert_eq!(chain.send(&mut host, 3, &mut clean), Outcome::Untouched);
    }

    /// `versions { data_version: 7 }` and `status`, as Discord answers.
    fn settings(status: &[u8]) -> String {
        let mut all = Vec::new();
        proto::put_message(&mut all, 1, &[3 << 3, 7]);
        proto::put_message(&mut all, STATUS, status);
        format!(r#"{{"settings":"{}"}}"#, base64::encode(&all))
    }

    #[test]
    fn a_switch_turns_discords_setting_off_and_on_again() {
        use crate::testutil::Rec;
        // The online state (field 1) has to survive.
        let mut status = Vec::new();
        proto::put_message(&mut status, 1, b"\x0a\x03dnd");
        let hidden = with_sharing(&status, false).unwrap();
        assert_eq!(
            (shares(&status), shares(&hidden)),
            (Some(true), Some(false))
        );
        assert!(hidden.starts_with(&status));

        let mut h = Rec {
            self_id: Some(5),
            ..Rec::default()
        }
        .answer("GET", ROUTE, 200, &settings(&status))
        .answer("PATCH", ROUTE, 200, "{}");
        h.plugins.insert(PLUGIN_ID.into(), true);
        sync(&mut h);
        let sent = |h: &Rec| {
            let (what, body) = h.rest_calls.last().unwrap().clone();
            assert_eq!(what, format!("PATCH {ROUTE}"));
            let body = body.unwrap();
            assert_eq!(body.get("required_data_version"), Some(&Val::Int(7)));
            message(&settings_of(Some(&body)).unwrap(), STATUS).unwrap()
        };
        assert_eq!(sent(&h), hidden);

        let mut h = h.answer("GET", ROUTE, 200, &settings(&hidden));
        h.plugins.insert(PLUGIN_ID.into(), false);
        sync(&mut h);
        assert_eq!(shares(&sent(&h)), Some(true));
        // Off already, and not by this plugin: the switch back leaves it off.
        let calls = h.rest_calls.len();
        h.plugins.insert(PLUGIN_ID.into(), true);
        sync(&mut h);
        h.plugins.insert(PLUGIN_ID.into(), false);
        sync(&mut h);
        assert_eq!(h.rest_calls.len(), calls + 1, "one read, no write");
    }

    #[test]
    fn a_game_shown_by_the_button_stays_in_the_presence_and_in_discords_setting() {
        use crate::testutil::Rec;
        let chain = Chain::new(vec![Box::new(GameActivityToggle::new())]);
        let mut h = Rec {
            self_id: Some(5),
            ..Rec::default()
        };
        h.settings.insert(HIDE_GAME.into(), Val::Bool(false));
        let mut p = json(UPDATE);
        assert_eq!(chain.send(&mut h, 3, &mut p), Outcome::Untouched);
        assert_eq!(p, json(UPDATE));
        // On, and showing: Discord's setting is not touched.
        h.plugins.insert(PLUGIN_ID.into(), true);
        sync(&mut h);
        assert!(h.rest_calls.is_empty());

        // Hidden, then shown by the button: the setting goes off and comes back.
        let mut status = Vec::new();
        proto::put_message(&mut status, 1, b"\x0a\x03dnd");
        let hidden = with_sharing(&status, false).unwrap();
        let mut h = h
            .answer("GET", ROUTE, 200, &settings(&status))
            .answer("PATCH", ROUTE, 200, "{}");
        h.settings.insert(HIDE_GAME.into(), Val::Bool(true));
        sync(&mut h);
        let mut h = h.answer("GET", ROUTE, 200, &settings(&hidden));
        h.settings.insert(HIDE_GAME.into(), Val::Bool(false));
        sync(&mut h);
        let body = h.rest_calls.last().unwrap().1.clone().unwrap();
        let sent = message(&settings_of(Some(&body)).unwrap(), STATUS).unwrap();
        assert_eq!(shares(&sent), Some(true));
    }

    #[test]
    fn a_replay_of_the_clients_own_presence_shows_the_game_again_once_off() {
        // The proxy keeps the client's presence as sent and replays it through the chain: with
        // the plugin in the chain the game is gone, with an empty chain it is back.
        let original = json(UPDATE);
        let mut host = NullHost::default();
        let on = Chain::new(vec![Box::new(GameActivityToggle::new())]);
        let mut hidden = original.clone();
        on.send(&mut host, 3, &mut hidden);
        assert_eq!(hidden.at(&["d", "activities"]).unwrap().as_list().len(), 2);
        let off = Chain::new(vec![]);
        let mut shown = original.clone();
        assert_eq!(off.send(&mut host, 3, &mut shown), Outcome::Untouched);
        assert_eq!(shown, original);
    }
}
