//! VoiceChatDoubleClick: a voice channel in the sidebar joins on a double click, not a single
//! one (Vencord: VoiceChatDoubleClick; third-party code, EUPL-1.2: see LICENSES/, supplies the hook point).
//!
//! Ported from Vencord `src/plugins/vcDoubleClick/index.ts` (GPL-3.0-or-later, Copyright (c)
//! 2022 Vendicated and contributors; authors Ven and D3SOX), whose idea is: two clicks on the
//! same channel within 500 ms join, one does not; and from a third-party plugin of the same name
//! (author BitokuSH, EUPL-1.2), which has the settings and the hook point. Vencord's own
//! exception is kept: a click on the voice channel you are already in runs at once (it opens the
//! channel as the client does), see [`own_channel`]. The loader puts a detour over the function a sidebar voice channel click reaches
//! (`phoecord_loader::hooks::voice_join`, found by `phoecord_sigs::locate::voice_join`, Windows
//! x64): the first click on a channel is dropped, a second click on the same channel inside
//! `windowMs` joins. The decision is made in the loader on the click itself, so there is nothing
//! for the engine or the proxy to decide; this plugin is the switch and the settings, and
//! only follows your own voice state (`VOICE_STATE_UPDATE`) to know your channel. A change needs a client restart. Vencord's invite change (an invite to
//! a voice channel does not auto-join) is not ported.
//!
//! `[plugins.voice_chat_double_click]`, off by default: `windowMs` (1 to 5000, default 500) and
//! `showHint` (a toast on an ignored single click, default off).

use crate::call_timer::{Call, CallTimer};
use phoecord_core::{Event, EventKind, Host, Manifest, Plugin, Verdict};
use std::sync::{Arc, OnceLock};

const PLUGIN_ID: &str = "voice_chat_double_click";

/// The note of this plugin's own voice state follower, which the loader's click hook reads.
fn own_call() -> Arc<Call> {
    static OWN: OnceLock<Arc<Call>> = OnceLock::new();
    OWN.get_or_init(Arc::default).clone()
}

/// The voice channel you are connected to now (this client's own call), `None` when you are in
/// none or it is not known yet. The loader lets a click on this channel through at once.
pub fn own_channel() -> Option<u64> {
    own_call().channel()
}

pub struct VoiceChatDoubleClick {
    manifest: Manifest,
    /// Follows your own voice state the way CallTimer does, into [`own_call`].
    follower: CallTimer,
}

impl VoiceChatDoubleClick {
    pub fn new() -> VoiceChatDoubleClick {
        let mut m = Manifest::new(
            PLUGIN_ID,
            "VoiceChatDoubleClick",
            env!("CARGO_PKG_VERSION"),
            "Join a voice channel with a double click instead of a single one (Phoenix)",
        );
        m.layers = vec![phoecord_core::Layer::Ui];
        m.authors = vec!["Vendicated".into(), "D3SOX".into(), "BitokuSH".into()];
        m.vencord = Some("VoiceChatDoubleClick".into());
        VoiceChatDoubleClick {
            manifest: m,
            follower: CallTimer::with_call(own_call()),
        }
    }
}

impl Default for VoiceChatDoubleClick {
    fn default() -> Self {
        Self::new()
    }
}

impl Plugin for VoiceChatDoubleClick {
    fn manifest(&self) -> &Manifest {
        &self.manifest
    }

    /// Only what the follower needs: your voice state and the lists that carry it.
    fn wants(&self, event: &EventKind) -> bool {
        self.follower.wants(event)
    }

    fn wants_gateway(&self) -> bool {
        true
    }

    fn on_event(&self, host: &mut dyn Host, event: Event<'_>) -> Verdict {
        self.follower.on_event(host, event)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_follows_voice_states_only() {
        let p = VoiceChatDoubleClick::new();
        assert_eq!(p.manifest().id, PLUGIN_ID);
        assert_eq!(
            p.manifest().vencord.as_deref(),
            Some("VoiceChatDoubleClick")
        );
        assert!(p.wants(&EventKind::Dispatch {
            name: "VOICE_STATE_UPDATE"
        }));
        assert!(!p.wants(&EventKind::Dispatch {
            name: "MESSAGE_CREATE"
        }));
    }

    /// The loader lets a click on the channel you are connected to through at once: this is where
    /// that channel comes from. One test only, as the note is shared by the process.
    #[test]
    fn your_own_voice_states_give_the_channel_you_are_in() {
        use crate::testutil::{Cfg, j};
        let p = VoiceChatDoubleClick::new();
        let mut h = Cfg {
            me: Some(77),
            ..Cfg::default()
        };
        let mut send = |name: &str, d: &str| {
            let mut payload = j(&format!(r#"{{"op":0,"t":"{name}","d":{d}}}"#));
            let verdict = p.on_event(
                &mut h,
                Event::Dispatch {
                    name,
                    payload: &mut payload,
                    extra: &mut Vec::new(),
                },
            );
            assert_eq!(verdict, Verdict::Pass, "traffic is never changed");
        };
        send(
            "READY",
            r#"{"session_id":"s1","user":{"id":"77"},"guilds":[]}"#,
        );
        assert_eq!(own_channel(), None);
        send(
            "VOICE_STATE_UPDATE",
            r#"{"user_id":"77","session_id":"s1","guild_id":"1","channel_id":"42"}"#,
        );
        assert_eq!(own_channel(), Some(42));
        send(
            "VOICE_STATE_UPDATE",
            r#"{"user_id":"77","session_id":"s1","guild_id":"1","channel_id":null}"#,
        );
        assert_eq!(own_channel(), None);
    }
}
