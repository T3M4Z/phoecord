//! KeepBluetoothQuality (Android only): a Bluetooth headset keeps its media quality while you are
//! in no call.
//!
//! On Android, Discord can put the phone's audio into call mode (`MODE_IN_COMMUNICATION`, or a
//! Bluetooth headset as the communication device) while it is only open. A headset then leaves
//! its stereo media profile for the mono call one, and music and the rest of the phone sound like
//! a phone call. The loader (`phoecord-loader-android/src/bluetooth.rs`) looks at the phone's
//! audio mode now and then and sets it back to normal while this plugin says that none of your
//! accounts is in a voice channel or a call. In a call nothing is changed, unless the setting
//! `inCalls` is on: then the headset stays in its media profile in a call too, and the call's
//! microphone is the phone's own, because a Bluetooth headset has no stereo mode with a
//! microphone.
//!
//! This plugin only follows your own voice state in the gateway: `READY` (and the voice states of
//! its servers), `VOICE_STATE_UPDATE` and its batch, and `CALL_CREATE`. It changes nothing in the
//! traffic.

use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::Instant;

use phoecord_core::{Event, EventKind, Host, Manifest, Plugin, Val, Verdict};

use crate::state::dispatch_data;

pub const PLUGIN_ID: &str = "keep_bluetooth_quality";
/// The setting that also keeps the headset in media quality during a call; off by default.
pub const IN_CALLS: &str = "inCalls";

const EVENTS: &[&str] = &[
    "READY",
    "VOICE_STATE_UPDATE",
    "VOICE_STATE_UPDATE_BATCH",
    "CALL_CREATE",
];

/// Which of your accounts are in a voice channel or a call, and since when nobody is.
#[derive(Debug)]
pub struct VoiceState {
    inner: Mutex<Inner>,
    /// The `inCalls` setting, as it was at the last event.
    in_calls: AtomicBool,
}

#[derive(Debug)]
struct Inner {
    in_voice: HashSet<u64>,
    /// When the last account left; the start counts as a leave.
    left: Instant,
}

impl VoiceState {
    fn new() -> Self {
        VoiceState {
            inner: Mutex::new(Inner {
                in_voice: HashSet::new(),
                left: Instant::now(),
            }),
            in_calls: AtomicBool::new(false),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// `None` while one of your accounts is in voice; else since when none is.
    pub fn free_since(&self) -> Option<Instant> {
        let inner = self.lock();
        inner.in_voice.is_empty().then_some(inner.left)
    }

    /// Whether the headset is kept in media quality in calls too.
    pub fn in_calls(&self) -> bool {
        self.in_calls.load(Ordering::Relaxed)
    }

    fn set(&self, user: u64, in_voice: bool) {
        let mut inner = self.lock();
        let was = !inner.in_voice.is_empty();
        if in_voice {
            inner.in_voice.insert(user);
        } else {
            inner.in_voice.remove(&user);
        }
        if was && inner.in_voice.is_empty() {
            inner.left = Instant::now();
        }
    }
}

/// The one state of this process, which the loader reads.
pub fn voice_state() -> &'static VoiceState {
    static STATE: OnceLock<VoiceState> = OnceLock::new();
    STATE.get_or_init(VoiceState::new)
}

pub struct KeepBluetoothQuality {
    manifest: Manifest,
    state: &'static VoiceState,
}

impl KeepBluetoothQuality {
    pub fn new() -> KeepBluetoothQuality {
        Self::with_state(voice_state())
    }

    fn with_state(state: &'static VoiceState) -> KeepBluetoothQuality {
        let mut m = Manifest::new(
            PLUGIN_ID,
            "KeepBluetoothQuality",
            env!("CARGO_PKG_VERSION"),
            "Keeps a Bluetooth headset in media quality while you are in no call (Android)",
        );
        m.authors = vec!["Cheterin Group".into()];
        KeepBluetoothQuality { manifest: m, state }
    }

    /// One voice state: whether `user`, if it is one of `own`, is in a channel now.
    fn see(&self, own: &[u64], state: &Val) {
        let Some(user) = state
            .id_at(&["user_id"])
            .or_else(|| state.id_at(&["member", "user", "id"]))
        else {
            return;
        };
        if own.contains(&user) {
            self.state.set(user, state.id_at(&["channel_id"]).is_some());
        }
    }

    fn see_list(&self, own: &[u64], of: &Val) {
        for state in of.get("voice_states").map(Val::as_list).unwrap_or(&[]) {
            self.see(own, state);
        }
    }
}

impl Default for KeepBluetoothQuality {
    fn default() -> Self {
        Self::new()
    }
}

impl Plugin for KeepBluetoothQuality {
    fn manifest(&self) -> &Manifest {
        &self.manifest
    }

    fn wants(&self, event: &EventKind) -> bool {
        matches!(event, EventKind::Dispatch { name } if EVENTS.contains(name))
    }

    fn wants_gateway(&self) -> bool {
        true
    }

    fn on_event(&self, host: &mut dyn Host, event: Event<'_>) -> Verdict {
        let Event::Dispatch { name, payload, .. } = event else {
            return Verdict::Pass;
        };
        let d = dispatch_data(payload);
        // Read here, so that joining a call brings the setting up to date.
        let in_calls = host.setting(IN_CALLS).and_then(|v| v.as_bool());
        self.state
            .in_calls
            .store(in_calls.unwrap_or(false), Ordering::Relaxed);
        let mut own = host.self_ids();
        match name {
            "READY" => {
                // A new session of this account: in voice only if its servers say so.
                if let Some(user) = d.id_at(&["user", "id"]) {
                    own.push(user);
                    self.state.set(user, false);
                }
                for guild in d.get("guilds").map(Val::as_list).unwrap_or(&[]) {
                    self.see_list(&own, guild);
                }
            }
            "VOICE_STATE_UPDATE" => self.see(&own, d),
            "VOICE_STATE_UPDATE_BATCH" | "CALL_CREATE" => self.see_list(&own, d),
            _ => {}
        }
        Verdict::Pass
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::{Rec, j};

    fn plugin() -> KeepBluetoothQuality {
        // Each test its own state.
        KeepBluetoothQuality::with_state(Box::leak(Box::new(VoiceState::new())))
    }

    fn dispatch(p: &KeepBluetoothQuality, h: &mut Rec, name: &str, d: &str) {
        let mut payload = j(&format!(r#"{{"op":0,"t":"{name}","d":{d}}}"#));
        assert!(p.wants(&EventKind::Dispatch { name }));
        let verdict = p.on_event(
            h,
            Event::Dispatch {
                name,
                payload: &mut payload,
                extra: &mut Vec::new(),
            },
        );
        assert_eq!(verdict, Verdict::Pass);
    }

    fn host() -> Rec {
        Rec {
            self_id: Some(7),
            ..Rec::default()
        }
    }

    #[test]
    fn joining_and_leaving_a_channel_is_followed() {
        let p = plugin();
        let mut h = host();
        assert!(p.state.free_since().is_some());
        dispatch(
            &p,
            &mut h,
            "VOICE_STATE_UPDATE",
            r#"{"guild_id":"1","channel_id":"20","user_id":"7"}"#,
        );
        assert!(p.state.free_since().is_none());
        let before = Instant::now();
        dispatch(
            &p,
            &mut h,
            "VOICE_STATE_UPDATE",
            r#"{"guild_id":"1","channel_id":null,"user_id":"7"}"#,
        );
        assert!(p.state.free_since().is_some_and(|at| at >= before));
    }

    #[test]
    fn other_peoples_states_change_nothing() {
        let p = plugin();
        let mut h = host();
        dispatch(
            &p,
            &mut h,
            "VOICE_STATE_UPDATE",
            r#"{"guild_id":"1","channel_id":"20","user_id":"8"}"#,
        );
        assert!(p.state.free_since().is_some());
    }

    #[test]
    fn ready_and_calls_tell_it_too() {
        let p = plugin();
        let mut h = Rec::default();
        dispatch(
            &p,
            &mut h,
            "READY",
            r#"{"user":{"id":"7"},"guilds":[{"id":"1","voice_states":[{"channel_id":"20","user_id":"7"}]}]}"#,
        );
        assert!(p.state.free_since().is_none());
        dispatch(&p, &mut h, "READY", r#"{"user":{"id":"7"},"guilds":[]}"#);
        assert!(p.state.free_since().is_some());

        let mut h = host();
        dispatch(
            &p,
            &mut h,
            "CALL_CREATE",
            r#"{"channel_id":"5","voice_states":[{"channel_id":"5","user_id":"7"}]}"#,
        );
        assert!(p.state.free_since().is_none());
    }

    #[test]
    fn a_second_account_in_a_call_keeps_it_a_call() {
        let p = plugin();
        let mut h = host();
        h.other_accounts = vec![9];
        dispatch(
            &p,
            &mut h,
            "VOICE_STATE_UPDATE",
            r#"{"channel_id":"5","user_id":"9"}"#,
        );
        dispatch(
            &p,
            &mut h,
            "VOICE_STATE_UPDATE",
            r#"{"channel_id":null,"user_id":"7"}"#,
        );
        assert!(p.state.free_since().is_none());
    }
}
