//! RichPresenceBridge: Rich Presence of games and apps on the native client (PhoeCord's own
//! plugin).
//!
//! Games and apps find Discord through its local RPC endpoint: the named pipe
//! `\\.\pipe\discord-ipc-N` on Windows, the socket `discord-ipc-N` in the runtime folder on Linux
//! and macOS, the lowest `N` that answers. Phoenix serves one per signed-in account (its log says
//! `rpc: an account listens on a socket` with `discord-ipc-0`, `discord-ipc-1`) and apps connect
//! (`rpc: a connection opened`), yet their `SET_ACTIVITY` does not show on the profile.
//!
//! What this does, when the plugin is on as the client starts:
//!
//! - the host (the loader in the client, or the proxy of a proxy launch) takes `discord-ipc-0`
//!   before the client does, so the client takes the next free names for its accounts;
//! - each app that connects is relayed, frame by frame, to the client's own endpoint (the lowest
//!   other name that answers): handshake, `READY`, every command and its answer go through as
//!   they are, so whatever the client does for apps still works;
//! - on the way, a `SET_ACTIVITY` is noted with the app's id and the account the client's `READY`
//!   named, and an error the client answers to it becomes the answer Discord's desktop app gives
//!   (the activity back);
//! - this plugin adds the noted activities to that account's presence (`op 3`), as the client's
//!   own activities are sent, unless the client already sends one of the same app itself;
//! - an app that disconnects or clears its activity takes it off.
//!
//! The relay itself is [`serve`]; the host provides the pipe ([`Conn`]). Nothing goes to any host
//! but Discord: the app's name comes from `GET /applications/{id}/rpc` and its images from the
//! routes [`presence::asset_id`] uses.
//!
//! `[plugins.rich_presence_bridge]`, off by default: the endpoint is taken when the client starts,
//! so switching it on needs a client restart. Switched off later, the relay goes on (apps keep
//! reaching the client) and no activity is added.

// DISCORD-BUG: the client accepts apps at its own `discord-ipc-N` but an app's SET_ACTIVITY never shows on the profile; remove when a game's Rich Presence shows with this plugin off (docs/DISCORD-BUGS.md).

use crate::presence::{self, IDENTIFY};
use crate::state::{Shared, dispatch_data};
use phoecord_core::plugin::TIMER_EVENT;
use phoecord_core::{Event, EventKind, Host, Manifest, Plugin, Val, Verdict};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};
use std::io;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

pub const PLUGIN_ID: &str = "rich_presence_bridge";
const TAG: &str = "rpc";
/// How often the plugin looks for changed activities.
const TICK_MS: u64 = 1_000;
/// The least time between two presences this plugin sends (Discord's desktop app holds an app to
/// 5 activity updates in 20 seconds).
const MIN_GAP: Duration = Duration::from_secs(4);
/// The name shown when Discord does not tell the app's.
const FALLBACK_NAME: &str = "Game";

// ---- The wire: an 8-byte header (opcode, length, both little-endian u32) and JSON. ----

pub const OP_HANDSHAKE: u32 = 0;
pub const OP_FRAME: u32 = 1;
pub const OP_CLOSE: u32 = 2;
pub const OP_PING: u32 = 3;
pub const OP_PONG: u32 = 4;
/// The largest frame relayed. The client's answers (a server's channel list) can be long.
pub const MAX_FRAME: usize = 16 * 1024 * 1024;

/// One frame as bytes on the wire.
pub fn encode(op: u32, body: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(8 + body.len());
    out.extend_from_slice(&op.to_le_bytes());
    out.extend_from_slice(&(body.len() as u32).to_le_bytes());
    out.extend_from_slice(body);
    out
}

/// Bytes read so far from one side, cut into frames.
#[derive(Default)]
pub struct Frames {
    buf: Vec<u8>,
}

impl Frames {
    pub fn push(&mut self, data: &[u8]) {
        self.buf.extend_from_slice(data);
    }

    /// The next whole frame, `Ok(None)` until it has all come; `Err` for a frame over
    /// [`MAX_FRAME`].
    pub fn pop(&mut self) -> Result<Option<(u32, Vec<u8>)>, String> {
        if self.buf.len() < 8 {
            return Ok(None);
        }
        let op = u32::from_le_bytes(self.buf[0..4].try_into().expect("4 bytes"));
        let len = u32::from_le_bytes(self.buf[4..8].try_into().expect("4 bytes")) as usize;
        if len > MAX_FRAME {
            return Err(format!("a frame of {len} bytes"));
        }
        if self.buf.len() < 8 + len {
            return Ok(None);
        }
        let body = self.buf[8..8 + len].to_vec();
        self.buf.drain(..8 + len);
        Ok(Some((op, body)))
    }
}

// ---- What the relay saw: the activities of the apps connected now. ----

struct Entry {
    app: String,
    /// The account the client's `READY` named on this connection.
    account: Option<u64>,
    /// The activity as the app sent it (`SET_ACTIVITY`'s `args.activity`).
    activity: Option<Value>,
    /// When it was set, so the newest of an app's connections wins.
    at: u64,
}

#[derive(Default)]
struct Registry {
    entries: BTreeMap<u64, Entry>,
    /// Bumped on every change.
    version: u64,
    clock: u64,
}

static REGISTRY: Mutex<Registry> = Mutex::new(Registry {
    entries: BTreeMap::new(),
    version: 0,
    clock: 0,
});
static NEXT_CONN: AtomicU64 = AtomicU64::new(1);

fn registry() -> MutexGuard<'static, Registry> {
    REGISTRY.lock().unwrap_or_else(|e| e.into_inner())
}

fn note_account(conn: u64, app: &str, account: u64) {
    let mut r = registry();
    let e = r.entries.entry(conn).or_insert_with(|| Entry {
        app: app.to_string(),
        account: None,
        activity: None,
        at: 0,
    });
    if e.account != Some(account) {
        e.account = Some(account);
        if e.activity.is_some() {
            r.version += 1;
        }
    }
}

fn note_activity(conn: u64, app: &str, activity: Option<Value>) {
    let mut r = registry();
    r.clock += 1;
    let at = r.clock;
    let e = r.entries.entry(conn).or_insert_with(|| Entry {
        app: app.to_string(),
        account: None,
        activity: None,
        at,
    });
    if e.activity != activity {
        e.activity = activity;
        e.at = at;
        r.version += 1;
    }
}

fn forget(conn: u64) {
    let mut r = registry();
    if r.entries
        .remove(&conn)
        .is_some_and(|e| e.activity.is_some())
    {
        r.version += 1;
    }
}

/// The activities to show now: per account and app, the newest one set. `(version, list)`.
fn shown() -> (u64, Vec<(Option<u64>, String, Value)>) {
    let r = registry();
    let mut newest: HashMap<(Option<u64>, &str), (u64, &Value)> = HashMap::new();
    for e in r.entries.values() {
        let Some(a) = &e.activity else { continue };
        let key = (e.account, e.app.as_str());
        if newest.get(&key).is_none_or(|(at, _)| *at < e.at) {
            newest.insert(key, (e.at, a));
        }
    }
    let mut list: Vec<_> = newest
        .into_iter()
        .map(|((account, app), (_, a))| (account, app.to_string(), a.clone()))
        .collect();
    list.sort_by(|a, b| (a.0, &a.1).cmp(&(b.0, &b.1)));
    (r.version, list)
}

// ---- The relay. ----

/// One end of a local RPC connection, as the host's pipe gives it. Reads never wait.
pub trait Conn {
    /// What has come: `Ok(Some(n))` with `n > 0` bytes read into `buf`, `Ok(Some(0))` once the
    /// other end closed, `Ok(None)` when nothing is there yet.
    fn read_now(&mut self, buf: &mut [u8]) -> io::Result<Option<usize>>;
    /// Writes all of `data`, waiting while the other end is full.
    fn write_all(&mut self, data: &[u8]) -> io::Result<()>;
}

/// How long an app may take to say hello.
const HANDSHAKE_WITHIN: Duration = Duration::from_secs(10);

/// Waits for one whole frame from `c` (`None` on close, error or after `within`). What came after
/// it stays in `frames`.
fn first_frame(c: &mut dyn Conn, frames: &mut Frames, within: Duration) -> Option<(u32, Vec<u8>)> {
    let until = Instant::now() + within;
    let mut buf = [0u8; 4096];
    loop {
        match frames.pop() {
            Ok(Some(f)) => return Some(f),
            Ok(None) => {}
            Err(_) => return None,
        }
        match c.read_now(&mut buf) {
            Ok(Some(0)) | Err(_) => return None,
            Ok(Some(n)) => frames.push(&buf[..n]),
            Ok(None) if Instant::now() >= until => return None,
            Ok(None) => std::thread::sleep(Duration::from_millis(5)),
        }
    }
}

fn close_frame(code: u32, message: &str) -> Vec<u8> {
    encode(
        OP_CLOSE,
        json!({ "code": code, "message": message })
            .to_string()
            .as_bytes(),
    )
}

/// The id an app's handshake names, if it is a snowflake.
fn handshake_app(body: &[u8]) -> Option<String> {
    let v: Value = serde_json::from_slice(body).ok()?;
    let id = match v.get("client_id")? {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        _ => return None,
    };
    (!id.is_empty() && id.len() <= 20 && id.bytes().all(|b| b.is_ascii_digit())).then_some(id)
}

/// What one connection keeps between its frames.
struct Relay {
    conn: u64,
    app: String,
    /// `SET_ACTIVITY` nonces waiting for the client's answer, with the activity sent.
    pending: HashMap<String, Value>,
}

impl Relay {
    /// A frame from the app, on its way to the client. Returns the bytes to pass on.
    fn upstream(&mut self, op: u32, body: Vec<u8>, wanted: bool) -> Vec<u8> {
        if op == OP_FRAME
            && let Ok(v) = serde_json::from_slice::<Value>(&body)
            && v.get("cmd").and_then(Value::as_str) == Some("SET_ACTIVITY")
        {
            let activity = v
                .pointer("/args/activity")
                .filter(|a| a.is_object())
                .cloned();
            if wanted {
                note_activity(self.conn, &self.app, activity.clone());
                if let Some(nonce) = v.get("nonce").and_then(Value::as_str) {
                    self.pending
                        .insert(nonce.to_string(), activity.unwrap_or(Value::Null));
                }
            }
        }
        encode(op, &body)
    }

    /// A frame from the client, on its way to the app. Returns the bytes to pass on.
    fn downstream(&mut self, op: u32, body: Vec<u8>, wanted: bool) -> Vec<u8> {
        if op != OP_FRAME {
            return encode(op, &body);
        }
        let Ok(v) = serde_json::from_slice::<Value>(&body) else {
            return encode(op, &body);
        };
        if v.get("evt").and_then(Value::as_str) == Some("READY")
            && let Some(id) = v
                .pointer("/data/user/id")
                .and_then(Value::as_str)
                .and_then(|s| s.parse::<u64>().ok())
        {
            note_account(self.conn, &self.app, id);
        }
        if let Some(nonce) = v.get("nonce").and_then(Value::as_str)
            && let Some(activity) = self.pending.remove(nonce)
            && wanted
            && v.get("evt").and_then(Value::as_str) == Some("ERROR")
        {
            let ok = json!({
                "cmd": "SET_ACTIVITY",
                "data": activity,
                "evt": null,
                "nonce": nonce,
            });
            return encode(OP_FRAME, ok.to_string().as_bytes());
        }
        encode(op, &body)
    }
}

/// Serves one app connected to the endpoint the host took: relays it to the client's own
/// endpoint (`connect_client`) and notes its activity while `wanted` says the plugin runs.
/// Returns once either side closes.
pub fn serve<A: Conn, C: Conn>(
    mut app: A,
    connect_client: impl FnOnce() -> Option<C>,
    wanted: &dyn Fn() -> bool,
) {
    let mut up = Frames::default();
    let Some((OP_HANDSHAKE, hello)) = first_frame(&mut app, &mut up, HANDSHAKE_WITHIN) else {
        let _ = app.write_all(&close_frame(4000, "expected a handshake"));
        return;
    };
    let Some(app_id) = handshake_app(&hello) else {
        let _ = app.write_all(&close_frame(4000, "invalid client id"));
        return;
    };
    let Some(mut client) = connect_client() else {
        let _ = app.write_all(&close_frame(4000, "Discord is not ready yet"));
        return;
    };
    if client.write_all(&encode(OP_HANDSHAKE, &hello)).is_err() {
        return;
    }
    let conn = NEXT_CONN.fetch_add(1, Ordering::Relaxed);
    let mut relay = Relay {
        conn,
        app: app_id,
        pending: HashMap::new(),
    };
    pump(&mut app, &mut client, up, &mut relay, wanted);
    forget(conn);
}

fn pump(
    app: &mut dyn Conn,
    client: &mut dyn Conn,
    mut up: Frames,
    relay: &mut Relay,
    wanted: &dyn Fn() -> bool,
) {
    let mut down = Frames::default();
    let mut buf = vec![0u8; 64 * 1024];
    let mut idle = 0u32;
    loop {
        let mut moved = false;
        match app.read_now(&mut buf) {
            Ok(Some(0)) | Err(_) => return,
            Ok(Some(n)) => {
                up.push(&buf[..n]);
                moved = true;
            }
            Ok(None) => {}
        }
        loop {
            match up.pop() {
                Ok(Some((op, body))) => {
                    let close = op == OP_CLOSE;
                    let out = relay.upstream(op, body, wanted());
                    if client.write_all(&out).is_err() || close {
                        return;
                    }
                }
                Ok(None) => break,
                Err(_) => return,
            }
        }
        match client.read_now(&mut buf) {
            Ok(Some(0)) | Err(_) => return,
            Ok(Some(n)) => {
                down.push(&buf[..n]);
                moved = true;
            }
            Ok(None) => {}
        }
        loop {
            match down.pop() {
                Ok(Some((op, body))) => {
                    let out = relay.downstream(op, body, wanted());
                    if app.write_all(&out).is_err() {
                        return;
                    }
                }
                Ok(None) => break,
                Err(_) => return,
            }
        }
        if moved {
            idle = 0;
        } else {
            // 2 ms right after traffic, up to 25 ms on a quiet connection.
            idle = (idle + 1).min(12);
            std::thread::sleep(Duration::from_millis(u64::from(1 + idle * 2)));
        }
    }
}

// ---- From what an app sends to what the gateway takes. ----

/// A timestamp in milliseconds; apps send seconds or milliseconds.
fn millis(v: &Value) -> Option<i64> {
    let n = v.as_i64().or_else(|| v.as_f64().map(|f| f as i64))?;
    (n > 0).then(|| if n < 100_000_000_000 { n * 1000 } else { n })
}

fn copy_str(from: &Value, to: &mut serde_json::Map<String, Value>, key: &str, max: usize) {
    if let Some(s) = from
        .get(key)
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
    {
        to.insert(key.into(), Value::String(s.chars().take(max).collect()));
    }
}

/// The gateway activity for what app `app` (named `name`) sent. Image keys stay as they came;
/// [`resolve_images`] turns them into asset ids.
pub fn gateway_activity(app: &str, name: &str, rpc: &Value) -> Value {
    let mut out = serde_json::Map::new();
    out.insert("name".into(), Value::String(name.into()));
    let kind = rpc
        .get("type")
        .and_then(Value::as_i64)
        .filter(|t| matches!(*t, 0 | 2 | 3 | 5))
        .unwrap_or(presence::PLAYING);
    out.insert("type".into(), kind.into());
    out.insert("application_id".into(), Value::String(app.into()));
    for key in ["details", "state", "details_url", "state_url"] {
        copy_str(rpc, &mut out, key, 128);
    }
    if let Some(t) = rpc.get("status_display_type").and_then(Value::as_i64) {
        out.insert("status_display_type".into(), t.into());
    }
    if let Some(ts) = rpc.get("timestamps") {
        let mut t = serde_json::Map::new();
        for key in ["start", "end"] {
            if let Some(ms) = ts.get(key).and_then(millis) {
                t.insert(key.into(), ms.into());
            }
        }
        if !t.is_empty() {
            out.insert("timestamps".into(), Value::Object(t));
        }
    }
    if let Some(a) = rpc.get("assets") {
        let mut assets = serde_json::Map::new();
        for key in [
            "large_image",
            "large_text",
            "large_url",
            "small_image",
            "small_text",
            "small_url",
        ] {
            copy_str(a, &mut assets, key, 256);
        }
        if !assets.is_empty() {
            out.insert("assets".into(), Value::Object(assets));
        }
    }
    if let Some(p) = rpc.get("party") {
        let mut party = serde_json::Map::new();
        if let Some(id) = p.get("id").and_then(Value::as_str) {
            party.insert("id".into(), Value::String(id.into()));
        }
        if let Some(size) = p.get("size").and_then(Value::as_array)
            && size.len() == 2
            && size.iter().all(Value::is_i64)
        {
            party.insert("size".into(), Value::Array(size.clone()));
        }
        if !party.is_empty() {
            out.insert("party".into(), Value::Object(party));
        }
    }
    if let Some(buttons) = rpc.get("buttons").and_then(Value::as_array) {
        let (mut labels, mut urls) = (Vec::new(), Vec::new());
        for b in buttons.iter().take(2) {
            if let (Some(l), Some(u)) = (
                b.get("label").and_then(Value::as_str),
                b.get("url").and_then(Value::as_str),
            ) {
                labels.push(Value::String(l.chars().take(32).collect()));
                urls.push(Value::String(u.into()));
            }
        }
        if !labels.is_empty() {
            out.insert("buttons".into(), Value::Array(labels));
            out.insert("metadata".into(), json!({ "button_urls": urls }));
        }
    }
    if rpc.get("instance").and_then(Value::as_bool) == Some(true) {
        out.insert("instance".into(), Value::Bool(true));
        out.insert("flags".into(), 1.into());
    }
    Value::Object(out)
}

/// Whether an image key is already what the gateway takes: an asset id or an `mp:` path.
fn is_resolved(key: &str) -> bool {
    key.starts_with("mp:") || key.bytes().all(|b| b.is_ascii_digit())
}

fn resolve_images(
    host: &mut dyn Host,
    cache: &mut HashMap<String, String>,
    app: &str,
    a: &mut Value,
) {
    for key in ["large_image", "small_image"] {
        let Some(image) = a.pointer(&format!("/assets/{key}")).and_then(Value::as_str) else {
            continue;
        };
        if is_resolved(image) {
            continue;
        }
        let image = image.to_string();
        let assets = a.get_mut("assets").and_then(Value::as_object_mut);
        match presence::asset_id(host, cache, app, &image) {
            Some(id) => {
                if let Some(assets) = assets {
                    assets.insert(key.into(), Value::String(id));
                }
            }
            None => {
                if let Some(assets) = assets {
                    assets.remove(key);
                }
            }
        }
    }
}

// ---- The plugin. ----

#[derive(Default)]
struct State {
    /// The registry version the activities below were built from (`None`: never built).
    built_from: Option<u64>,
    /// The gateway activities to add, with the account each is for (`None`: not known yet).
    built: Vec<(Option<u64>, String, Val)>,
    /// What was added to each account's last presence.
    added: HashMap<Option<u64>, Vec<Val>>,
    /// Each account's last presence without what this plugin added: what to send again.
    bases: HashMap<Option<u64>, Val>,
    /// When the next tick is due; `None` while none is set. A tick that came due while the
    /// plugin was off never comes, so one long overdue is set again.
    next_tick: Option<Instant>,
    last_sent: Option<Instant>,
}

#[derive(Default)]
struct Kept {
    /// App names by id ("" when Discord did not tell).
    names: HashMap<String, String>,
    assets: HashMap<String, String>,
}

pub struct RichPresenceBridge {
    manifest: Manifest,
    state: Shared<State>,
    kept: Shared<Kept>,
}

impl RichPresenceBridge {
    pub fn new() -> RichPresenceBridge {
        let mut m = Manifest::new(
            PLUGIN_ID,
            "RichPresenceBridge",
            env!("CARGO_PKG_VERSION"),
            "Shows the Rich Presence of games and apps that talk to Discord on your PC (needs a client restart)",
        );
        m.authors = vec!["Cheterin Group".into()];
        RichPresenceBridge {
            manifest: m,
            state: Shared::default(),
            kept: Shared::default(),
        }
    }

    /// The app's name, asked once.
    fn name_of(&self, host: &mut dyn Host, app: &str) -> String {
        if let Some(n) = self.kept.lock().names.get(app) {
            return if n.is_empty() {
                FALLBACK_NAME.into()
            } else {
                n.clone()
            };
        }
        let name = match host.rest("GET", &format!("/applications/{app}/rpc"), None) {
            Ok(r) if (200..300).contains(&r.status) => r
                .body
                .as_ref()
                .and_then(|b| b.str_at(&["name"]).map(str::to_string))
                .unwrap_or_default(),
            // Asked too early or too often: ask again next time.
            Ok(r) if r.status == 429 => return FALLBACK_NAME.into(),
            Err(e) if e.starts_with("rate limited") || e.starts_with("client not signed in") => {
                return FALLBACK_NAME.into();
            }
            _ => String::new(),
        };
        self.kept.lock().names.insert(app.to_string(), name.clone());
        if name.is_empty() {
            FALLBACK_NAME.into()
        } else {
            name
        }
    }

    /// The activities of the registry, as the gateway takes them. Network calls happen here,
    /// with no lock of the state held.
    fn build(
        &self,
        host: &mut dyn Host,
        list: Vec<(Option<u64>, String, Value)>,
    ) -> Vec<(Option<u64>, String, Val)> {
        let mut out = Vec::new();
        for (account, app, rpc) in list {
            let name = self.name_of(host, &app);
            let mut a = gateway_activity(&app, &name, &rpc);
            let mut cache = std::mem::take(&mut self.kept.lock().assets);
            resolve_images(host, &mut cache, &app, &mut a);
            self.kept.lock().assets = cache;
            out.push((account, app, Val::from_json(a)));
        }
        out
    }

    fn tick(&self, host: &mut dyn Host) {
        let (version, list) = shown();
        let due = {
            let st = self.state.lock();
            st.built_from != Some(version) && st.last_sent.is_none_or(|t| t.elapsed() >= MIN_GAP)
        };
        if due {
            let built = self.build(host, list);
            let mut st = self.state.lock();
            st.built = built;
            st.built_from = Some(version);
            st.last_sent = Some(Instant::now());
            let base = st
                .bases
                .get(&host.self_id())
                .or_else(|| st.bases.get(&None))
                .cloned();
            drop(st);
            if let Some(base) = base {
                host.emit_send(presence::PRESENCE, base);
            }
        }
        let next = schedule(host);
        self.state.lock().next_tick = next;
    }
}

impl Default for RichPresenceBridge {
    fn default() -> Self {
        Self::new()
    }
}

/// Sets the next tick; when it is due.
fn schedule(host: &mut dyn Host) -> Option<Instant> {
    host.schedule_as_event(TICK_MS, TAG)
        .ok()
        .map(|()| Instant::now() + Duration::from_millis(TICK_MS))
}

/// Whether an activity built for `account` belongs in a presence `host` sends as `op`.
fn for_this(host: &dyn Host, op: i64, account: Option<u64>) -> bool {
    match account {
        None => true,
        Some(a) if op == IDENTIFY => host.self_id() == Some(a) || host.self_ids().len() <= 1,
        Some(a) => host.self_id() == Some(a),
    }
}

/// Rewrites one presence: takes out what was added last time, keeps the rest as the account's
/// base and adds the built activities whose app the client does not show itself.
fn apply(st: &mut State, host: &dyn Host, op: i64, p: &mut Val) -> bool {
    let account = host.self_id().filter(|_| op != IDENTIFY);
    let Some(list) = presence::activities_mut(p) else {
        return false;
    };
    let before = list.len();
    if let Some(old) = st.added.get(&account) {
        list.retain(|a| !old.contains(a));
    }
    let removed = list.len() != before;
    let own: Vec<String> = list
        .iter()
        .filter_map(|a| presence::text(a, "application_id"))
        .collect();
    st.bases.insert(account, p.clone());
    let mut added = Vec::new();
    for (target, app, a) in &st.built {
        if for_this(host, op, *target) && !own.contains(app) {
            added.push(a.clone());
        }
    }
    let list = presence::activities_mut(p).expect("created above");
    list.extend(added.iter().cloned());
    let changed = removed || !added.is_empty();
    st.added.insert(account, added);
    changed
}

impl Plugin for RichPresenceBridge {
    fn manifest(&self) -> &Manifest {
        &self.manifest
    }

    fn wants(&self, event: &EventKind) -> bool {
        match event {
            EventKind::Send { op } => presence::carries_presence(*op),
            EventKind::Dispatch { name } => *name == TIMER_EVENT,
            _ => false,
        }
    }

    fn wants_gateway(&self) -> bool {
        true
    }

    fn on_event(&self, host: &mut dyn Host, event: Event<'_>) -> Verdict {
        match event {
            Event::Send { op, payload } if presence::carries_presence(op) => {
                let mut st = self.state.lock();
                let changed =
                    presence::presence_mut(payload).is_some_and(|p| apply(&mut st, &*host, op, p));
                let lost = st
                    .next_tick
                    .is_none_or(|t| t.elapsed() > Duration::from_millis(5 * TICK_MS));
                if lost {
                    st.next_tick = schedule(host);
                }
                if changed {
                    Verdict::Changed
                } else {
                    Verdict::Pass
                }
            }
            Event::Dispatch { name, payload, .. } if name == TIMER_EVENT => {
                if dispatch_data(payload).str_at(&["tag"]) == Some(TAG) {
                    self.tick(host);
                }
                Verdict::Pass
            }
            _ => Verdict::Pass,
        }
    }
}

#[cfg(test)]
mod tests;
