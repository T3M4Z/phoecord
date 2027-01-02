//! NoReplyMention: replies do not ping the author by default (Vencord: NoReplyMention).
//!
//! Ported from Vencord `src/plugins/NoReplyMention/index.tsx` (GPL-3.0-or-later, Copyright (c)
//! Vendicated, DustyAngel47, rae, pylix, outfoxxed and contributors). Vencord decides in
//! `shouldMention(message, isHoldingShift)` how the reply's ping switch starts; the user's own
//! click on the switch (or Shift with the reply button) still wins.
//!
//! On desktop the loader does the same: it hooks what starts a reply (`hooks::reply_ping`),
//! asks [`reply_started`] whether this reply should ping and starts the switch accordingly. The
//! send of such a reply is left as the client wrote it. Where nothing hooks the client (Android,
//! or a build the hook is not found on) the send cannot tell the default from the user's own
//! choice, and this plugin sets `allowed_mentions.replied_user = false` of
//! `POST /channels/{id}/messages` with a `message_reference` when the rule says "do not ping".
//!
//! The author of the replied-to message is not in the request, so the plugin remembers the author
//! (and, in servers, the member's roles) of messages it saw in `MESSAGE_CREATE`, `MESSAGE_UPDATE`
//! and message history. An unknown message counts as "not listed".
//!
//! Settings (`[plugins.no_reply_mention]`), names as Vencord's in snake_case:
//! - `user_list`: user ids, separated by commas or spaces (a string, or a list). Default empty.
//! - `role_list`: role ids, same format. Default empty. Roles are known only for authors seen in a
//!   server message event; history answers carry no member data.
//! - `should_ping_listed` (default `true`): `true` pings only the listed users and roles, `false`
//!   pings everyone except them.
//!
//! Live diagnosis (Stable 2.0.101321, proxy transport): the plugin writes one `phoecord.log` line
//! per reply it decided on (`no_reply_mention: reply to <id>: replied_user set to false (was
//! ...)`), and, once per run, the key names of the first message send that is no reply, so a
//! send of another shape than `message_reference` shows in the log. No line at all for a reply
//! means the proxy never handed the body to the plugin (it logs that itself: `message write body
//! not read`).
//!
//! Not ported: `inverseShiftReply`. With the hook Shift does what Vencord's default does (turns
//! the start around); without it the request does not say whether it was held.

use phoecord_core::route::lists_messages;
use phoecord_core::{Event, EventKind, Host, Manifest, Plugin, Val, Verdict};
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{LazyLock, Mutex, MutexGuard, PoisonError};

/// How many messages' authors are remembered.
const CACHE: usize = 5000;
/// How many replies started by the loader's hook are remembered.
const HOOKED: usize = 100;

/// One per process: the loader's hook asks it outside of any plugin chain.
static SEEN: LazyLock<Mutex<Seen>> = LazyLock::new(Mutex::default);

fn seen() -> MutexGuard<'static, Seen> {
    SEEN.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The settings' lists, as the plugin last read them.
#[derive(Clone)]
struct Lists {
    users: HashSet<u64>,
    roles: HashSet<u64>,
    ping_listed: bool,
}

impl Lists {
    fn read(host: &dyn Host) -> Lists {
        Lists {
            users: id_set(host, "user_list"),
            roles: id_set(host, "role_list"),
            ping_listed: host
                .setting("should_ping_listed")
                .and_then(|v| v.as_bool())
                .unwrap_or(true),
        }
    }
}

#[derive(Default)]
struct Seen {
    /// message id -> author id, oldest first in `order`.
    authors: HashMap<u64, u64>,
    order: VecDeque<u64>,
    /// author id -> role ids from the latest server message.
    roles: HashMap<u64, Vec<u64>>,
    /// The settings, once the plugin ran; `None` while it has not (off, or no event yet).
    lists: Option<Lists>,
    /// Messages whose reply the loader's hook started, oldest first.
    hooked: VecDeque<u64>,
}

impl Seen {
    fn remember(&mut self, msg: &Val) {
        let (Some(id), Some(author)) = (msg.id_at(&["id"]), msg.id_at(&["author", "id"])) else {
            return;
        };
        if self.authors.insert(id, author).is_none() {
            self.order.push_back(id);
            if self.order.len() > CACHE
                && let Some(old) = self.order.pop_front()
            {
                self.authors.remove(&old);
            }
        }
        if let Some(roles) = msg.at(&["member", "roles"]) {
            if self.roles.len() > CACHE {
                self.roles.clear();
            }
            self.roles.insert(
                author,
                roles.as_list().iter().filter_map(Val::snowflake).collect(),
            );
        }
    }

    /// Whether the author of `message` is in the lists; an unknown message is not.
    fn listed(&self, lists: &Lists, message: u64) -> bool {
        self.authors.get(&message).is_some_and(|author| {
            lists.users.contains(author)
                || self
                    .roles
                    .get(author)
                    .is_some_and(|rs| rs.iter().any(|r| lists.roles.contains(r)))
        })
    }
}

/// The loader's hook is starting a reply to `message`: whether it should ping, `None` when the
/// plugin has not run (then the client's own start is kept). The send of this reply is not
/// rewritten afterwards: what its switch says is the user's choice.
pub fn reply_started(message: u64) -> Option<bool> {
    let mut seen = seen();
    let lists = seen.lists.as_ref()?;
    let ping = should_mention(seen.listed(lists, message), lists.ping_listed);
    if !seen.hooked.contains(&message) {
        seen.hooked.push_back(message);
        if seen.hooked.len() > HOOKED {
            seen.hooked.pop_front();
        }
    }
    Some(ping)
}

pub struct NoReplyMention {
    manifest: Manifest,
    /// Whether the shape of a send without a reference was logged already.
    shape_logged: AtomicBool,
}

impl NoReplyMention {
    pub fn new() -> NoReplyMention {
        NoReplyMention {
            manifest: {
                let mut m = Manifest::new(
                    "no_reply_mention",
                    "NoReplyMention",
                    env!("CARGO_PKG_VERSION"),
                    "Disables reply pings by default",
                );
                m.authors = vec!["Cheterin Group".into()];
                m.vencord = Some("NoReplyMention".into());
                m
            },
            shape_logged: AtomicBool::new(false),
        }
    }
}

impl Default for NoReplyMention {
    fn default() -> Self {
        Self::new()
    }
}

/// `POST /channels/{id}/messages`.
fn is_send(method: &str, route: &str) -> bool {
    let seg: Vec<&str> = route.trim_matches('/').split('/').collect();
    method == "POST" && matches!(seg.as_slice(), ["channels", _, "messages"])
}

fn dispatch_matches(name: &str) -> bool {
    matches!(name, "MESSAGE_CREATE" | "MESSAGE_UPDATE")
}

/// A setting holding ids: a string separated by commas or spaces, or a list of strings/integers.
fn id_set(host: &dyn Host, key: &str) -> HashSet<u64> {
    match host.setting(key) {
        Some(Val::Str(s)) => s
            .split(|c: char| c == ',' || c.is_whitespace())
            .filter_map(|t| t.parse().ok())
            .collect(),
        Some(v) => v.as_list().iter().filter_map(Val::snowflake).collect(),
        None => HashSet::new(),
    }
}

/// Vencord's `shouldMention` without Shift: should this reply ping the author?
fn should_mention(listed: bool, ping_listed: bool) -> bool {
    if ping_listed { listed } else { !listed }
}

impl Plugin for NoReplyMention {
    fn manifest(&self) -> &Manifest {
        &self.manifest
    }

    fn wants(&self, event: &EventKind) -> bool {
        match event {
            EventKind::RestRequest { method, route } => is_send(method, route),
            EventKind::RestResponse { method, route } => lists_messages(method, route),
            EventKind::Dispatch { name } => dispatch_matches(name),
            _ => false,
        }
    }

    fn wants_gateway(&self) -> bool {
        true
    }

    fn on_event(&self, host: &mut dyn Host, event: Event<'_>) -> Verdict {
        let lists = Lists::read(host);
        seen().lists = Some(lists.clone());
        match event {
            Event::Dispatch { name, payload, .. } if dispatch_matches(name) => {
                if let Some(m) = payload.get("d") {
                    seen().remember(m);
                }
                Verdict::Pass
            }
            Event::RestResponse {
                method,
                route,
                body,
                ..
            } if lists_messages(method, route) => {
                let mut seen = seen();
                for m in body.as_list() {
                    seen.remember(m);
                }
                Verdict::Pass
            }
            Event::RestRequest {
                method,
                route,
                body: Some(body),
            } if is_send(method, route) => {
                // A forward (`message_reference.type` 1) is not a reply.
                let Some(reference) = body.get("message_reference") else {
                    if !self.shape_logged.swap(true, Ordering::Relaxed) {
                        host.log(&format!(
                            "no_reply_mention: first send without message_reference, keys: {}",
                            key_names(body)
                        ));
                    }
                    return Verdict::Pass;
                };
                if reference.at(&["type"]).and_then(Val::as_i64) == Some(1) {
                    return Verdict::Pass;
                }
                let Some(target) = reference.id_at(&["message_id"]) else {
                    host.log(&format!(
                        "no_reply_mention: message_reference without message_id, keys: {}",
                        key_names(reference)
                    ));
                    return Verdict::Pass;
                };
                let ping_listed = lists.ping_listed;
                let listed = {
                    let seen = seen();
                    if seen.hooked.contains(&target) {
                        host.log(&format!(
                            "no_reply_mention: reply to {target}: its switch started by the rule, sent as it is"
                        ));
                        return Verdict::Pass;
                    }
                    seen.listed(&lists, target)
                };
                if should_mention(listed, ping_listed) {
                    host.log(&format!(
                        "no_reply_mention: reply to {target}: ping kept (listed: {listed})"
                    ));
                    return Verdict::Pass;
                }
                let was = body
                    .at(&["allowed_mentions", "replied_user"])
                    .and_then(Val::as_bool);
                let verdict = set_replied_user_false(body);
                host.log(&format!(
                    "no_reply_mention: reply to {target}: replied_user set to false (was {was:?})"
                ));
                verdict
            }
            _ => Verdict::Pass,
        }
    }
}

/// The key names of a map, for the log (never values: they hold message text).
fn key_names(v: &Val) -> String {
    match v {
        Val::Map(pairs) => pairs
            .iter()
            .map(|(k, _)| match k {
                Val::Str(s) | Val::Atom(s) => s.clone(),
                _ => "?".into(),
            })
            .collect::<Vec<_>>()
            .join(", "),
        _ => "not a map".into(),
    }
}

/// `allowed_mentions.replied_user = false`, creating `allowed_mentions` the way the client
/// writes it (parse everything) when the message has none.
fn set_replied_user_false(body: &mut Val) -> Verdict {
    match body.get_mut("allowed_mentions") {
        Some(am @ Val::Map(_)) => {
            if am.at(&["replied_user"]).and_then(Val::as_bool) == Some(false) {
                return Verdict::Pass;
            }
            am.set("replied_user", Val::Bool(false));
        }
        _ => {
            let mut am = Val::map();
            am.set(
                "parse",
                Val::List(
                    ["users", "roles", "everyone"]
                        .iter()
                        .map(|s| Val::Str((*s).into()))
                        .collect(),
                ),
            );
            am.set("replied_user", Val::Bool(false));
            body.set("allowed_mentions", am);
        }
    }
    Verdict::Changed
}

#[cfg(test)]
mod tests {
    use super::*;
    use phoecord_plugin_runtime::{Chain, Outcome};

    fn j(s: &str) -> Val {
        Val::from_json(serde_json::from_str(s).unwrap())
    }

    #[derive(Default)]
    struct Cfg(HashMap<String, Val>);

    impl Host for Cfg {
        fn setting(&self, key: &str) -> Option<Val> {
            self.0.get(key).cloned()
        }
        fn kv_get(&self, _: &str) -> Option<Val> {
            None
        }
        fn kv_set(&mut self, _: &str, _: Val) {}
        fn self_id(&self) -> Option<u64> {
            None
        }
        fn notify(&mut self, _: &str, _: &str) {}
        fn log(&mut self, _: &str) {}
        fn emit_send(&mut self, _: i64, _: Val) {}
        fn guild_emojis(&self, _: u64) -> Vec<u64> {
            Vec::new()
        }
        fn channel_guild(&self, _: u64) -> Option<u64> {
            None
        }
    }

    impl phoecord_core::ChainHost for Cfg {}

    fn reply(chain: &Chain, host: &mut Cfg, body: &mut Val) -> Outcome {
        chain.rest_request(host, "POST", "/channels/9/messages", Some(body))
    }

    fn seen_message(chain: &Chain, host: &mut Cfg, json: &str) {
        let mut frame = j(json);
        chain.dispatch(host, "MESSAGE_CREATE", &mut frame, &mut Vec::new());
    }

    #[test]
    fn a_reply_started_by_the_hook_keeps_the_users_choice() {
        let chain = Chain::new(vec![Box::new(NoReplyMention::new())]);
        let mut h = Cfg::default();
        // Any event: the plugin reads its settings.
        seen_message(
            &chain,
            &mut h,
            r#"{"op":0,"t":"MESSAGE_CREATE","d":{"id":"700","author":{"id":"8"}}}"#,
        );
        // What it answers is `should_mention`'s (tested below; the lists are the process's).
        assert!(reply_started(700).is_some());
        // The user switched the ping on: the client's own send stands.
        let mut body = j(
            r#"{"message_reference":{"message_id":"700"},"allowed_mentions":{"replied_user":true}}"#,
        );
        assert_eq!(reply(&chain, &mut h, &mut body), Outcome::Untouched);
        // A reply the hook never saw (QuickReply's own) still follows the rule.
        let mut body = j(r#"{"message_reference":{"message_id":"701"}}"#);
        assert_eq!(reply(&chain, &mut h, &mut body), Outcome::Changed);
    }

    #[test]
    fn matching_rules() {
        assert!(is_send("POST", "/channels/9/messages"));
        assert!(!is_send("POST", "/channels/9/messages/1"));
        assert!(!is_send("GET", "/channels/9/messages"));
        assert!(lists_messages("GET", "/channels/9/messages"));
        assert!(dispatch_matches("MESSAGE_UPDATE"));
        assert!(!dispatch_matches("MESSAGE_DELETE"));
        let p = NoReplyMention::new();
        assert!(p.wants(&EventKind::RestRequest {
            method: "POST",
            route: "/channels/9/messages"
        }));
        assert!(!p.wants(&EventKind::RestRequest {
            method: "PATCH",
            route: "/channels/9/messages/1"
        }));
    }

    #[test]
    fn vencord_rule_without_shift() {
        // shouldPingListed = true: ping only the listed.
        assert!(should_mention(true, true));
        assert!(!should_mention(false, true));
        // shouldPingListed = false: ping everyone but the listed.
        assert!(!should_mention(true, false));
        assert!(should_mention(false, false));
    }

    #[test]
    fn reply_does_not_ping_by_default() {
        let chain = Chain::new(vec![Box::new(NoReplyMention::new())]);
        let mut h = Cfg::default();
        let mut body = j(r#"{"content":"hi","message_reference":{"message_id":"50"}}"#);
        assert_eq!(reply(&chain, &mut h, &mut body), Outcome::Changed);
        assert_eq!(
            body.at(&["allowed_mentions", "replied_user"])
                .and_then(Val::as_bool),
            Some(false)
        );
        assert_eq!(
            body.at(&["allowed_mentions", "parse"])
                .unwrap()
                .as_list()
                .len(),
            3
        );
    }

    #[test]
    fn keeps_existing_allowed_mentions() {
        let chain = Chain::new(vec![Box::new(NoReplyMention::new())]);
        let mut h = Cfg::default();
        let mut body = j(
            r#"{"message_reference":{"message_id":"50"},"allowed_mentions":{"parse":["users"],"replied_user":true}}"#,
        );
        assert_eq!(reply(&chain, &mut h, &mut body), Outcome::Changed);
        assert_eq!(
            body.at(&["allowed_mentions", "replied_user"])
                .and_then(Val::as_bool),
            Some(false)
        );
        assert_eq!(
            body.at(&["allowed_mentions", "parse"])
                .unwrap()
                .as_list()
                .len(),
            1
        );
    }

    #[test]
    fn listed_users_and_roles_still_get_pinged() {
        let chain = Chain::new(vec![Box::new(NoReplyMention::new())]);
        let mut h = Cfg::default();
        h.0.insert("user_list".into(), Val::Str("7, 8".into()));
        h.0.insert("role_list".into(), Val::Str("300".into()));
        seen_message(
            &chain,
            &mut h,
            r#"{"op":0,"t":"MESSAGE_CREATE","d":{"id":"50","author":{"id":"8"}}}"#,
        );
        seen_message(
            &chain,
            &mut h,
            r#"{"op":0,"t":"MESSAGE_CREATE","d":{"id":"51","author":{"id":"20"},"member":{"roles":["300"]}}}"#,
        );
        seen_message(
            &chain,
            &mut h,
            r#"{"op":0,"t":"MESSAGE_CREATE","d":{"id":"52","author":{"id":"21"}}}"#,
        );
        for (id, expected) in [
            ("50", Outcome::Untouched),
            ("51", Outcome::Untouched),
            ("52", Outcome::Changed),
            ("99", Outcome::Changed),
        ] {
            let mut body = j(&format!(
                r#"{{"message_reference":{{"message_id":"{id}"}}}}"#
            ));
            assert_eq!(reply(&chain, &mut h, &mut body), expected, "reply to {id}");
        }
    }

    #[test]
    fn inverted_behaviour_exempts_listed_users_from_not_pinging() {
        let chain = Chain::new(vec![Box::new(NoReplyMention::new())]);
        let mut h = Cfg::default();
        h.0.insert("should_ping_listed".into(), Val::Bool(false));
        h.0.insert("user_list".into(), Val::List(vec![Val::Str("8".into())]));
        seen_message(
            &chain,
            &mut h,
            r#"{"op":0,"t":"MESSAGE_CREATE","d":{"id":"50","author":{"id":"8"}}}"#,
        );
        // Listed + shouldPingListed=false: listed users are not pinged.
        let mut body = j(r#"{"message_reference":{"message_id":"50"}}"#);
        assert_eq!(reply(&chain, &mut h, &mut body), Outcome::Changed);
        // Unlisted users are pinged.
        let mut body = j(r#"{"message_reference":{"message_id":"99"}}"#);
        assert_eq!(reply(&chain, &mut h, &mut body), Outcome::Untouched);
    }

    #[test]
    fn learns_authors_from_history_and_handles_etf_ids() {
        let chain = Chain::new(vec![Box::new(NoReplyMention::new())]);
        let mut h = Cfg::default();
        h.0.insert("user_list".into(), Val::Str("8".into()));
        let mut history = j(r#"[{"id":"60","author":{"id":"8"}}]"#);
        chain.rest_response(&mut h, "GET", "/channels/9/messages", 200, &mut history);
        // ETF request: atom keys, integer ids.
        let k = |s: &str| Val::Atom(s.into());
        let refr = Val::Map(vec![(k("message_id"), Val::Int(60))]);
        let mut body = Val::Map(vec![(k("message_reference"), refr)]);
        assert_eq!(reply(&chain, &mut h, &mut body), Outcome::Untouched);
        let refr = Val::Map(vec![(k("message_id"), Val::Int(61))]);
        let mut body = Val::Map(vec![(k("message_reference"), refr)]);
        assert_eq!(reply(&chain, &mut h, &mut body), Outcome::Changed);
        assert_eq!(
            body.at(&["allowed_mentions", "replied_user"])
                .and_then(Val::as_bool),
            Some(false)
        );
    }

    #[test]
    fn a_full_client_reply_body_is_handled() {
        // The shape of a reply as Discord's clients send it: reference with channel and guild,
        // `fail_if_not_exists`, an `allowed_mentions` that pings the replied user, nonce, flags.
        let chain = Chain::new(vec![Box::new(NoReplyMention::new())]);
        let mut h = Cfg::default();
        let mut body = j(
            r#"{"content":"ok","nonce":"1234567890123","tts":false,"flags":0,
                "message_reference":{"type":0,"channel_id":"9","guild_id":"5","message_id":"50"},
                "allowed_mentions":{"parse":["users","roles","everyone"],"replied_user":true},
                "mobile_network_type":"unknown"}"#,
        );
        assert_eq!(reply(&chain, &mut h, &mut body), Outcome::Changed);
        assert_eq!(
            body.at(&["allowed_mentions", "replied_user"])
                .and_then(Val::as_bool),
            Some(false)
        );
        assert_eq!(body.str_at(&["content"]), Some("ok"));
        // A body whose `allowed_mentions` is null, as some clients write it.
        let mut nul = j(r#"{"message_reference":{"message_id":"50"},"allowed_mentions":null}"#);
        assert_eq!(reply(&chain, &mut h, &mut nul), Outcome::Changed);
        assert_eq!(
            nul.at(&["allowed_mentions", "replied_user"])
                .and_then(Val::as_bool),
            Some(false)
        );
    }

    #[test]
    fn log_lines_name_keys_never_values() {
        let body = j(r#"{"content":"secret text","nonce":"1"}"#);
        assert_eq!(key_names(&body), "content, nonce");
        assert_eq!(key_names(&Val::Bool(true)), "not a map");
    }

    #[test]
    fn plain_messages_and_forwards_are_left_alone() {
        let chain = Chain::new(vec![Box::new(NoReplyMention::new())]);
        let mut h = Cfg::default();
        let mut body = j(r#"{"content":"hi"}"#);
        assert_eq!(reply(&chain, &mut h, &mut body), Outcome::Untouched);
        let mut fwd = j(r#"{"message_reference":{"type":1,"message_id":"50","channel_id":"3"}}"#);
        assert_eq!(reply(&chain, &mut h, &mut fwd), Outcome::Untouched);
        let mut edit = j(r#"{"message_reference":{"message_id":"50"}}"#);
        let out = chain.rest_request(&mut h, "PATCH", "/channels/9/messages/1", Some(&mut edit));
        assert_eq!(out, Outcome::Untouched);
    }
}
