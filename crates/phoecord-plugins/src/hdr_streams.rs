//! HdrStreams: a screen share from an HDR monitor keeps its colours for the viewers.
//!
//! Discord's media engine can capture an HDR screen and tone map it to SDR on the graphics card,
//! but the client asks for it only for accounts in its experiment `2026-02-go-live-hdr`. The
//! client turns the experiment's variant into `hdr_capture_mode` of its screen capture settings:
//! 0 `never` (also an account without the experiment), 1 `always`, 2 `permitted_devices_only`
//! (read from the Windows builds Stable 2.0.102170 and Canary 2.0.102280). This plugin rewrites
//! the assignment in `READY` (and `GET /experiments`) to variant 1, the way the Experiments page
//! sets one ([`crate::experiment_data`]). Nothing else is changed and nothing is sent.
//!
//! It takes effect when the client starts: the assignments come with `READY`. The client's log
//! (`libdiscord.log`) then says `hdr_capture_mode=always` when a stream starts.
//!
//! `[plugins.hdr_streams]`, off by default, no settings.

use crate::experiment_data::{self as data, Overrides, Seen, apply_ready, apply_rest, murmur3};
use crate::state::Shared;
use phoecord_core::{Event, EventKind, Host, Manifest, Plugin, Val, Verdict};
use std::collections::HashMap;

pub const PLUGIN_ID: &str = "hdr_streams";
/// Discord's experiment for HDR capture of a stream.
pub const EXPERIMENT: &str = "2026-02-go-live-hdr";
/// Its variant that captures in HDR whenever the screen is HDR.
const ALWAYS: i64 = 1;

fn overrides() -> Overrides {
    Overrides::from([(murmur3(EXPERIMENT.as_bytes()), ALWAYS)])
}

/// What `READY` said, kept for a later `GET /experiments`.
#[derive(Default)]
struct State {
    seen: HashMap<u32, Seen>,
    servers: Vec<Val>,
}

pub struct HdrStreams {
    manifest: Manifest,
    state: Shared<State>,
}

impl HdrStreams {
    pub fn new() -> HdrStreams {
        let mut manifest = Manifest::new(
            PLUGIN_ID,
            "HdrStreams",
            env!("CARGO_PKG_VERSION"),
            "Share an HDR screen with its colours tone mapped to SDR",
        );
        manifest.layers = vec![phoecord_core::Layer::Network];
        manifest.authors = vec!["Cheterin Group".into()];
        HdrStreams {
            manifest,
            state: Shared::default(),
        }
    }
}

impl Default for HdrStreams {
    fn default() -> Self {
        Self::new()
    }
}

impl Plugin for HdrStreams {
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
                let Some(d) = payload.get_mut("d") else {
                    return Verdict::Pass;
                };
                let me = d.id_at(&["user", "id"]).or_else(|| host.self_id());
                let mut st = self.state.lock();
                st.seen = data::learn(d);
                st.servers = data::guilds_of(d);
                if apply_ready(d, &overrides(), &st.seen, me) {
                    host.log("hdr_streams: asked the client for HDR capture of streams");
                    Verdict::Changed
                } else {
                    host.log("hdr_streams: READY has no experiments to change, nothing done");
                    Verdict::Pass
                }
            }
            Event::RestResponse {
                method,
                route,
                status: 200,
                body,
            } if is_experiments_route(method, route) => {
                let st = self.state.lock();
                if apply_rest(body, &overrides(), &st.seen, &st.servers) {
                    Verdict::Changed
                } else {
                    Verdict::Pass
                }
            }
            _ => Verdict::Pass,
        }
    }
}

fn is_experiments_route(method: &str, route: &str) -> bool {
    method == "GET" && route.trim_matches('/').split('?').next() == Some("experiments")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::{Cfg, j};

    fn ready(payload: &str) -> (Val, Vec<String>) {
        let mut host = Cfg::default();
        let mut payload = j(payload);
        HdrStreams::new().on_event(
            &mut host,
            Event::Dispatch {
                name: "READY",
                payload: &mut payload,
                extra: &mut Vec::new(),
            },
        );
        (payload, host.logs)
    }

    fn assignments(payload: &Val) -> &Val {
        payload
            .at(&["d", "apex_experiments", "assignments", "1", "5"])
            .and_then(|u| u.get("assignments"))
            .unwrap()
    }

    #[test]
    fn hash_is_discords() {
        assert_eq!(murmur3(EXPERIMENT.as_bytes()), 0xb3d9_6551);
    }

    #[test]
    fn an_account_without_the_experiment_gets_it() {
        let (p, logs) = ready(
            r#"{"op":0,"t":"READY","d":{"user":{"id":"5"},"apex_experiments":{"assignments":{
                "1":{"5":{"evaluation_id":"e","assignments":[[30,2,0,1]]}}}}}}"#,
        );
        assert_eq!(*assignments(&p), j("[[30,2,0,1],[3017368913,1,0,0]]"));
        assert_eq!(logs.len(), 1);
    }

    #[test]
    fn an_assigned_variant_becomes_always() {
        let (p, _) = ready(
            r#"{"op":0,"t":"READY","d":{"user":{"id":"5"},"apex_experiments":{"assignments":{
                "1":{"5":{"evaluation_id":"e","assignments":[[3017368913,0,0,1]]}}}}}}"#,
        );
        assert_eq!(*assignments(&p), j("[[3017368913,1,0,1]]"));
    }

    #[test]
    fn a_ready_without_experiments_is_left_alone() {
        let text = r#"{"op":0,"t":"READY","d":{"user":{"id":"5"}}}"#;
        assert_eq!(ready(text).0, j(text));
    }

    #[test]
    fn a_later_refresh_keeps_it() {
        let mut host = Cfg::default();
        let mut body = j(r#"{"assignments":[[3017368913,3,0,-1]]}"#);
        HdrStreams::new().on_event(
            &mut host,
            Event::RestResponse {
                method: "GET",
                route: "/experiments?with_guild_experiments=true",
                status: 200,
                body: &mut body,
            },
        );
        assert_eq!(body, j(r#"{"assignments":[[3017368913,3,1,1]]}"#));
    }
}
