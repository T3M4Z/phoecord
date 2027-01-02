//! OnePicker: one button for emoji, stickers and GIFs in the message box, with one search.
//!
//! Phoenix has this itself: its chat bar settings can put the emoji, GIF and sticker buttons
//! into one ("Expression picker format", "Condensed"), whose picker searches emoji, stickers and
//! GIFs at once. Those settings sit behind Discord's experiment [`EXPERIMENT`]. The plugin turns
//! the experiment on, the same rewrite of `READY` and `GET /experiments` the Experiments page
//! makes ([`crate::experiment_data`]), and the loader sets the format to "Condensed" in the
//! client's own preferences when it starts (`phoecord_loader::chat_bar`), keeping the format you
//! had to give it back when the plugin is turned off. An account Discord gave the experiment
//! keeps its variant; a variant picked on the Experiments page still wins.
//!
//! `[plugins.one_picker]`, off by default, no settings. The client reads both when it starts: a
//! change needs a restart, and the format the loader writes shows from the start after that.

use crate::experiment_data::{self as data, Overrides, Seen};
use crate::state::dispatch_data_mut;
use phoecord_core::{Event, EventKind, Host, Manifest, Plugin, Verdict};
use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};

pub const PLUGIN_ID: &str = "one_picker";
/// Discord's experiment for its chat bar settings.
pub const EXPERIMENT: &str = "2026-06-chat-bar-customization";
/// Its first variant with the settings.
const WITH_SETTINGS: i64 = 1;

fn hash() -> u32 {
    data::murmur3(EXPERIMENT.as_bytes())
}

/// Nothing to change where Discord gave the account the settings itself.
fn overrides(seen: &HashMap<u32, Seen>) -> Overrides {
    let assigned = seen.get(&hash()).and_then(|s| s.assigned);
    if assigned.is_some_and(|variant| variant >= WITH_SETTINGS) {
        return Overrides::new();
    }
    Overrides::from([(hash(), WITH_SETTINGS)])
}

fn is_experiments_route(method: &str, route: &str) -> bool {
    method == "GET" && route.trim_matches('/').split('?').next() == Some("experiments")
}

fn verdict(host: &mut dyn Host, changed: bool, place: &str) -> Verdict {
    if !changed {
        return Verdict::Pass;
    }
    host.log(&format!(
        "{PLUGIN_ID}: Discord's chat bar settings ({EXPERIMENT}) turned on in {place}"
    ));
    Verdict::Changed
}

/// What an account's `READY` said, for its `GET /experiments` later.
#[derive(Default)]
struct Known {
    seen: HashMap<u32, Seen>,
    guilds: Vec<phoecord_core::Val>,
}

pub struct OnePicker {
    manifest: Manifest,
    /// By account: two of them can share the process.
    known: Mutex<HashMap<Option<u64>, Known>>,
}

impl OnePicker {
    pub fn new() -> OnePicker {
        let mut m = Manifest::new(
            PLUGIN_ID,
            "OnePicker",
            env!("CARGO_PKG_VERSION"),
            "One button and one search for emoji, stickers and GIFs in the message box (Phoenix, restart needed)",
        );
        m.layers = vec![phoecord_core::Layer::Ui];
        m.authors = vec!["Cheterin Group".into()];
        OnePicker {
            manifest: m,
            known: Mutex::default(),
        }
    }

    fn known(&self) -> std::sync::MutexGuard<'_, HashMap<Option<u64>, Known>> {
        self.known.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Default for OnePicker {
    fn default() -> Self {
        Self::new()
    }
}

impl Plugin for OnePicker {
    fn manifest(&self) -> &Manifest {
        &self.manifest
    }

    fn wants(&self, event: &EventKind) -> bool {
        match event {
            EventKind::Dispatch { name } => *name == "READY",
            EventKind::RestResponse { method, route } => is_experiments_route(method, route),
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
            _ => Verdict::Pass,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::{Rec, j};
    use phoecord_core::Val;

    fn ready(p: &OnePicker, h: &mut Rec, payload: &mut Val) -> Verdict {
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

    #[test]
    fn the_settings_are_on_in_ready_and_the_rest_answer() {
        let p = OnePicker::new();
        let mut h = Rec {
            self_id: Some(5),
            ..Rec::default()
        };
        let mut d = payload(0);
        assert_eq!(ready(&p, &mut h, &mut d), Verdict::Changed);
        let list = d.at(&["d", "experiments"]).unwrap();
        assert_eq!(bucket(list, hash()), Some(WITH_SETTINGS));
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
        assert_eq!(bucket(list, hash()), Some(WITH_SETTINGS));
    }

    #[test]
    fn a_variant_from_discord_stays() {
        let mut h = Rec::default();
        let mut d = payload(1);
        let before = d.clone();
        assert_eq!(ready(&OnePicker::new(), &mut h, &mut d), Verdict::Pass);
        assert_eq!(d, before);
    }
}
