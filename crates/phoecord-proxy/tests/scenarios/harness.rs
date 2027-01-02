//! The stand-in Discord, the stand-in client and the proxy between them.
//!
//! Traffic takes the same way as on a real machine: the client sends `CONNECT` to the proxy's
//! listener and speaks TLS with the certificate of its CA; the proxy reaches Discord through the
//! `upstream` HTTP proxy of `config.toml`, which here is the fake. The plugins' own requests
//! (`Host::rest`, `Host::fetch`) go to a second, plain HTTP port of the fake
//! (`Net::set_test_target`), so no test can reach the internet.

#![allow(dead_code)]

use bytes::Bytes;
use futures_util::{SinkExt, StreamExt};
use http_body_util::{BodyExt, Full};
use hyper::body::Incoming;
use hyper::service::service_fn;
use hyper::{Request, Response};
use hyper_util::rt::TokioIo;
use phoecord_core::Modal;
use phoecord_plugin_runtime::Chain;
use phoecord_proxy::config::{Config, Paths};
use phoecord_proxy::hostnet::Target;
use phoecord_proxy::ipc::UiHost;
use phoecord_proxy::{Proxy, server};
use phoecord_transport::menu::MenuClick;
use phoecord_transport::modal::ModalSink;
use rustls::pki_types::ServerName;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::convert::Infallible;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::Message;

/// How long a frame or a request may take before the test fails.
pub const WAIT: Duration = Duration::from_secs(20);
/// The dispatch and the op that mark "everything before this has arrived".
const MARK: &str = "SCENARIO_MARK";
const MARK_OP: i64 = 99;
const DISCORD_EPOCH_MS: u64 = 1_420_070_400_000;

/// A snowflake of its own, for this moment. Tests share the process, and some plugins keep state
/// in it by id, so no two tests may use one.
pub fn id() -> u64 {
    snowflake(0)
}

/// A snowflake of its own, made `ago_ms` before now.
pub fn snowflake(ago_ms: u64) -> u64 {
    static N: AtomicU64 = AtomicU64::new(1);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64;
    ((now - ago_ms - DISCORD_EPOCH_MS) << 22) | (N.fetch_add(1, Ordering::Relaxed) & 0x3f_ffff)
}

/// A token that names `account` the way Discord's do: its id in base64 before the first dot.
fn token(account: u64) -> String {
    const ABC: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::new();
    for chunk in account.to_string().as_bytes().chunks(3) {
        let n = chunk
            .iter()
            .enumerate()
            .fold(0u32, |n, (i, b)| n | u32::from(*b) << (16 - 8 * i));
        for i in 0..=chunk.len() {
            out.push(ABC[(n >> (18 - 6 * i) & 63) as usize] as char);
        }
    }
    format!("{out}.not.real")
}

/// A message as Discord sends it.
pub fn message(channel: u64, id: u64, author: u64, content: &str) -> Value {
    json!({
        "id": id.to_string(),
        "channel_id": channel.to_string(),
        "type": 0,
        "content": content,
        "timestamp": "2026-01-01T10:00:00.000000+00:00",
        "edited_timestamp": null,
        "author": {"id": author.to_string(), "username": format!("u{}", author % 1000)},
        "attachments": [],
        "embeds": [],
        "mentions": [],
        "mention_roles": [],
        "mention_everyone": false,
        "flags": 0,
    })
}

/// [`message`] in a server.
pub fn guild_message(guild: u64, channel: u64, id: u64, author: u64, content: &str) -> Value {
    with(
        message(channel, id, author, content),
        json!({"guild_id": guild.to_string()}),
    )
}

/// `base` with the keys of `more` on top.
pub fn with(mut base: Value, more: Value) -> Value {
    for (k, v) in more.as_object().expect("an object") {
        base[k] = v.clone();
    }
    base
}

/// A text channel of a server.
pub fn channel(guild: u64, id: u64, name: &str) -> Value {
    json!({"id": id.to_string(), "guild_id": guild.to_string(), "type": 0, "name": name})
}

/// A server with its channels, as in `READY` and `GUILD_CREATE`.
pub fn guild(id: u64, name: &str, channels: &[Value]) -> Value {
    json!({"id": id.to_string(), "name": name, "channels": channels, "voice_states": []})
}

/// One request the fake Discord (or one of the outside services it stands for) got.
#[derive(Clone, Debug)]
pub struct Seen {
    /// The `Host` it was sent to.
    pub host: String,
    pub method: String,
    /// Without `/api/v9`.
    pub path: String,
    pub query: String,
    pub auth: Option<String>,
    pub headers: HashMap<String, String>,
    pub body: Vec<u8>,
}

impl Seen {
    pub fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or(Value::Null)
    }
}

type Reply = (u16, &'static str, Vec<u8>);

/// What the fake answers on one route instead of its own answer.
struct Rule {
    method: &'static str,
    path: String,
    reply: Reply,
}

#[derive(Default)]
pub struct Discord {
    requests: Mutex<Vec<Seen>>,
    rules: Mutex<Vec<Rule>>,
    /// The messages of each channel, oldest first.
    channels: Mutex<HashMap<u64, Vec<Value>>>,
    to_client: Mutex<HashMap<String, mpsc::UnboundedSender<Value>>>,
    heard: Mutex<Vec<Value>>,
    ready: Mutex<HashMap<String, Value>>,
}

fn id_of(v: &Value) -> u64 {
    v["id"].as_str().and_then(|s| s.parse().ok()).unwrap_or(0)
}

impl Discord {
    /// Put messages into a channel's history.
    pub fn keep(&self, channel: u64, messages: &[Value]) {
        let mut all = self.channels.lock().unwrap();
        let of = all.entry(channel).or_default();
        of.extend_from_slice(messages);
        of.sort_by_key(id_of);
    }

    /// Answer `method path` (without `/api/v9`, the query left out) with `body` as JSON.
    pub fn answer(&self, method: &'static str, path: impl Into<String>, status: u16, body: Value) {
        let body = serde_json::to_vec(&body).unwrap();
        self.answer_raw(method, path, status, "application/json", body);
    }

    pub fn answer_raw(
        &self,
        method: &'static str,
        path: impl Into<String>,
        status: u16,
        kind: &'static str,
        body: impl Into<Vec<u8>>,
    ) {
        self.rules.lock().unwrap().insert(
            0,
            Rule {
                method,
                path: path.into(),
                reply: (status, kind, body.into()),
            },
        );
    }

    pub fn requests(&self) -> Vec<Seen> {
        self.requests.lock().unwrap().clone()
    }

    /// The gateway frames of `op` the client's side has sent.
    pub fn heard(&self, op: i64) -> Vec<Value> {
        let mut all = self.heard.lock().unwrap().clone();
        all.retain(|f| f["op"] == op);
        all
    }

    /// The requests of `method` whose path is `path`.
    pub fn got(&self, method: &str, path: &str) -> Vec<Seen> {
        let mut all = self.requests();
        all.retain(|r| r.method == method && r.path == path);
        all
    }

    /// The requests sent to `host`.
    pub fn to_host(&self, host: &str) -> Vec<Seen> {
        let mut all = self.requests();
        all.retain(|r| r.host == host);
        all
    }

    /// The history page `query` asks for, newest first, as Discord gives it.
    fn page(&self, channel: u64, query: &str) -> Vec<Value> {
        let all = self.channels.lock().unwrap();
        let of = all.get(&channel).map(Vec::as_slice).unwrap_or_default();
        let ask = |key: &str| -> Option<u64> {
            query
                .split('&')
                .find_map(|p| p.strip_prefix(key)?.strip_prefix('='))
                .and_then(|v| v.parse().ok())
        };
        let limit = ask("limit").unwrap_or(50) as usize;
        let mut page: Vec<Value> = if let Some(around) = ask("around") {
            let at = of
                .iter()
                .position(|m| id_of(m) >= around)
                .unwrap_or(of.len());
            let from = at.saturating_sub(limit / 2);
            of.iter().skip(from).take(limit).cloned().collect()
        } else if let Some(after) = ask("after") {
            of.iter()
                .filter(|m| id_of(m) > after)
                .take(limit)
                .cloned()
                .collect()
        } else {
            let before = ask("before").unwrap_or(u64::MAX);
            let older: Vec<&Value> = of.iter().filter(|m| id_of(m) < before).collect();
            let from = older.len().saturating_sub(limit);
            older[from..].iter().map(|m| (*m).clone()).collect()
        };
        page.reverse();
        page
    }

    fn reply(&self, seen: &Seen) -> Reply {
        let rule = self
            .rules
            .lock()
            .unwrap()
            .iter()
            .find(|r| r.method == seen.method && r.path == seen.path)
            .map(|r| r.reply.clone());
        if let Some(reply) = rule {
            return reply;
        }
        let parts: Vec<&str> = seen.path.trim_matches('/').split('/').collect();
        let body = match (seen.method.as_str(), parts.as_slice()) {
            ("GET", ["channels", c, "messages"]) => {
                json!(self.page(c.parse().unwrap_or(0), &seen.query))
            }
            ("POST", ["channels", c, "messages"]) => {
                let sent = seen.json();
                let author = seen.auth.as_deref().and_then(account_of).unwrap_or(0);
                message(
                    c.parse().unwrap_or(0),
                    id(),
                    author,
                    sent["content"].as_str().unwrap_or(""),
                )
            }
            ("GET", ["users", "@me", "channels"]) => json!([]),
            _ => json!({}),
        };
        (200, "application/json", serde_json::to_vec(&body).unwrap())
    }

    async fn http<S>(self: Arc<Self>, io: S)
    where
        S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send + 'static,
    {
        let svc = service_fn(move |req: Request<Incoming>| {
            let this = self.clone();
            async move {
                let (parts, body) = req.into_parts();
                let body = body
                    .collect()
                    .await
                    .map(|b| b.to_bytes())
                    .unwrap_or_default();
                let headers: HashMap<String, String> = parts
                    .headers
                    .iter()
                    .map(|(n, v)| {
                        let v = String::from_utf8_lossy(v.as_bytes()).into_owned();
                        (n.as_str().to_string(), v)
                    })
                    .collect();
                let path = parts.uri.path();
                let path = path.strip_prefix("/api/v9").unwrap_or(path).to_string();
                let seen = Seen {
                    host: headers.get("host").cloned().unwrap_or_default(),
                    method: parts.method.to_string(),
                    path,
                    query: parts.uri.query().unwrap_or("").to_string(),
                    auth: headers.get("authorization").cloned(),
                    headers,
                    body: body.to_vec(),
                };
                let (status, kind, body) = this.reply(&seen);
                this.requests.lock().unwrap().push(seen);
                let mut r = Response::new(Full::new(Bytes::from(body)));
                *r.status_mut() = hyper::StatusCode::from_u16(status).unwrap();
                r.headers_mut()
                    .insert("content-type", kind.parse().unwrap());
                Ok::<_, Infallible>(r)
            }
        });
        let _ = hyper::server::conn::http1::Builder::new()
            .serve_connection(TokioIo::new(io), svc)
            .await;
    }

    async fn gateway(self: Arc<Self>, tls: tokio_rustls::server::TlsStream<TcpStream>) {
        let Ok(mut ws) = tokio_tungstenite::accept_async(tls).await else {
            return;
        };
        let Some(Ok(first)) = ws.next().await else {
            return;
        };
        let identify = parse(&first);
        let token = identify["d"]["token"].as_str().unwrap_or("").to_string();
        self.heard.lock().unwrap().push(identify);
        let (tx, mut rx) = mpsc::unbounded_channel();
        let ready = self.ready.lock().unwrap().get(&token).cloned();
        if let Some(ready) = ready {
            tx.send(ready).unwrap();
        }
        self.to_client.lock().unwrap().insert(token, tx);
        loop {
            tokio::select! {
                Some(frame) = rx.recv() => {
                    if ws.send(Message::text(frame.to_string())).await.is_err() { return }
                }
                m = ws.next() => match m {
                    Some(Ok(m @ Message::Text(_))) => self.heard.lock().unwrap().push(parse(&m)),
                    Some(Ok(Message::Close(_)) | Err(_)) | None => return,
                    Some(Ok(_)) => {}
                },
            }
        }
    }

    /// The `upstream` HTTP proxy the PhoeCord proxy goes out through, which is Discord itself.
    async fn upstream(self: Arc<Self>, l: TcpListener, tls: Arc<rustls::ServerConfig>) {
        while let Ok((mut s, _)) = l.accept().await {
            let (tls, this) = (tokio_rustls::TlsAcceptor::from(tls.clone()), self.clone());
            tokio::spawn(async move {
                let head = head(&mut s).await;
                if s.write_all(b"HTTP/1.1 200 OK\r\n\r\n").await.is_err() {
                    return;
                }
                // A connection warmed up and dropped before its handshake is no failure.
                let Ok(s) = tls.accept(s).await else { return };
                if head.starts_with("CONNECT gateway") {
                    this.gateway(s).await;
                } else {
                    this.http(s).await;
                }
            });
        }
    }

    /// The plain HTTP port `Host::rest` and `Host::fetch` are sent to.
    async fn plain(self: Arc<Self>, l: TcpListener) {
        while let Ok((s, _)) = l.accept().await {
            tokio::spawn(self.clone().http(s));
        }
    }
}

fn account_of(token: &str) -> Option<u64> {
    phoecord_transport::account::token_user_id(token)
}

fn parse(m: &Message) -> Value {
    serde_json::from_str(m.to_text().unwrap()).unwrap()
}

async fn head(s: &mut TcpStream) -> String {
    let mut head = Vec::new();
    while !head.ends_with(b"\r\n\r\n") {
        let Ok(byte) = s.read_u8().await else { break };
        head.push(byte);
    }
    String::from_utf8_lossy(&head).into_owned()
}

/// The plugin windows the proxy asked the client to draw, in order.
#[derive(Default)]
pub struct Windows(Mutex<Vec<(String, Modal)>>);

impl ModalSink for Windows {
    fn open(&self, plugin: &str, modal: Modal) -> Result<(), String> {
        self.0.lock().unwrap().push((plugin.to_string(), modal));
        Ok(())
    }

    fn close(&self, _: &str, _: &str) {}
}

impl Windows {
    pub fn all(&self) -> Vec<(String, Modal)> {
        self.0.lock().unwrap().clone()
    }

    /// The newest window of `plugin`, as text to look into.
    pub fn last(&self, plugin: &str) -> String {
        let all = self.all();
        let (_, modal) = all
            .iter()
            .rev()
            .find(|(p, _)| p == plugin)
            .unwrap_or_else(|| panic!("{plugin} opened no window"));
        format!("{modal:?}")
    }
}

/// A desktop notification: title, body and where a click goes.
pub type Note = (String, String, Option<String>);

type Tls = tokio_rustls::client::TlsStream<TcpStream>;

/// The proxy with its plugins, the fake Discord behind it and one client signed in through it.
pub struct Scenario {
    pub app: Arc<Proxy>,
    pub addr: SocketAddr,
    pub discord: Arc<Discord>,
    pub windows: Arc<Windows>,
    notes: Arc<Mutex<Vec<Note>>>,
    pub me: u64,
    pub dir: PathBuf,
    ws: Option<WebSocketStream<Tls>>,
}

/// What to start a [`Scenario`] with.
#[derive(Default)]
pub struct Setup {
    plugins: Vec<(String, String)>,
    ready: Value,
    keep: Vec<(&'static str, String, Value)>,
}

/// A setup with `plugin` on. Only the plugins named run, plus `/phoecord` itself.
pub fn plugin(plugin: &str) -> Setup {
    Setup::default().and(plugin)
}

impl Setup {
    /// Turn another plugin on.
    pub fn and(mut self, plugin: &str) -> Setup {
        self.plugins.push((plugin.to_string(), String::new()));
        self
    }

    /// Settings of the plugin named last, as lines of TOML.
    pub fn set(mut self, toml: impl AsRef<str>) -> Setup {
        let last = &mut self.plugins.last_mut().expect("a plugin").1;
        last.push_str(toml.as_ref());
        last.push('\n');
        self
    }

    /// Keys on top of the usual `READY` data (`guilds`, `relationships`, `experiments`...).
    pub fn ready(mut self, more: Value) -> Setup {
        self.ready = more;
        self
    }

    /// Something a plugin already kept in its store (`data/plugins/<id>/kv.json`).
    pub fn kv(mut self, plugin: &'static str, key: &str, value: Value) -> Setup {
        self.keep.push((plugin, key.to_string(), value));
        self
    }

    /// The proxy and the fake up, and the client signed in: `READY` has arrived and the proxy has
    /// seen one of its requests.
    pub async fn start(self) -> Scenario {
        let mut s = self.start_signed_out().await;
        s.login().await;
        s
    }

    /// [`Setup::start`] without the client, for a test that wants to see its first frames.
    pub async fn start_signed_out(self) -> Scenario {
        let me = id();
        let dir = std::env::temp_dir().join(format!("phoecord-scenario-{me}"));
        let _ = std::fs::remove_dir_all(&dir);
        for (plugin, key, value) in &self.keep {
            let folder = dir.join("data/plugins").join(plugin);
            std::fs::create_dir_all(&folder).unwrap();
            let file = folder.join("kv.json");
            let mut all: Value = std::fs::read(&file)
                .ok()
                .and_then(|b| serde_json::from_slice(&b).ok())
                .unwrap_or_else(|| json!({}));
            all[key] = value.clone();
            std::fs::write(&file, all.to_string()).unwrap();
        }
        let upstream = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let plain = TcpListener::bind("127.0.0.1:0").await.unwrap();

        let chain = Chain::new(phoecord_plugins::builtin());
        let mut cfg = Config {
            upstream: Some(format!("http://{}", upstream.local_addr().unwrap())),
            language: Some("en".into()),
            ..Config::default()
        };
        for id in chain.ids() {
            cfg.set_enabled(&id, false).unwrap();
        }
        cfg.set_enabled("commands", true).unwrap();
        for (plugin, settings) in &self.plugins {
            assert!(
                chain.ids().iter().any(|i| i == plugin),
                "no plugin {plugin}"
            );
            cfg.set_enabled(plugin, true).unwrap();
            let table: toml::Table = toml::from_str(settings).expect("settings");
            cfg.plugins.get_mut(plugin).unwrap().extend(table);
        }
        let paths = Paths {
            config: dir.join("config.toml"),
            data: dir.join("data"),
        };
        std::fs::create_dir_all(&dir).unwrap();
        cfg.save(&paths.config).unwrap();

        let notes: Arc<Mutex<Vec<Note>>> = Arc::default();
        let windows: Arc<Windows> = Arc::default();
        let discord: Arc<Discord> = Arc::default();
        let mut app = Proxy::new(paths, cfg, chain, false).unwrap();
        {
            let app = Arc::get_mut(&mut app).expect("not shared yet");
            app.upstream_tls = phoecord_proxy::upstream_tls(Some(app.ca.ca_der.clone()));
            let shared = &mut app.engine.shared;
            let kept = notes.clone();
            shared.set_notifier(Box::new(move |title, body| {
                kept.lock().unwrap().push((title.into(), body.into(), None));
            }));
            shared.click_notifier = None;
            shared.modals = windows.clone();
        }
        phoecord_plugins::register_strings(&app.shared.strings);
        app.net.set_test_target(Target::Test {
            addr: plain.local_addr().unwrap(),
            tls: None,
        });
        tokio::spawn(discord.clone().upstream(upstream, app.server_tls.clone()));
        tokio::spawn(discord.clone().plain(plain));
        let listener = server::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(server::serve(app.clone(), listener));

        let mut data = json!({
            "v": 9,
            "session_id": "session",
            "user": {"id": me.to_string(), "username": "me"},
            "users": [],
            "guilds": [],
            "relationships": [],
            "private_channels": [],
        });
        if self.ready.is_object() {
            data = with(data, self.ready);
        }
        discord
            .ready
            .lock()
            .unwrap()
            .insert(token(me), json!({"op": 0, "s": 1, "t": "READY", "d": data}));
        Scenario {
            app,
            addr,
            discord,
            windows,
            notes,
            me,
            dir,
            ws: None,
        }
    }
}

impl Drop for Scenario {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl Scenario {
    pub fn token(&self) -> String {
        token(self.me)
    }

    async fn connect(&self, host: &'static str) -> Tls {
        let mut s = TcpStream::connect(self.addr).await.unwrap();
        s.write_all(format!("CONNECT {host}:443 HTTP/1.1\r\nHost: {host}:443\r\n\r\n").as_bytes())
            .await
            .unwrap();
        assert!(head(&mut s).await.starts_with("HTTP/1.1 200"));
        tokio_rustls::TlsConnector::from(self.app.upstream_tls.clone())
            .connect(ServerName::try_from(host).unwrap(), s)
            .await
            .unwrap()
    }

    /// Sign the client in and return the `READY` it got.
    pub async fn login(&mut self) -> Value {
        // As the client does it: a REST request first, which the proxy learns the session from.
        self.get("/users/@me").await;
        let tls = self.connect("gateway.discord.gg").await;
        let url = "wss://gateway.discord.gg/?v=9&encoding=json";
        let (ws, _) = tokio_tungstenite::client_async(url, tls).await.unwrap();
        self.ws = Some(ws);
        let identify = json!({"op": 2, "d": {"token": self.token(), "properties":
            {"client_launch_id": format!("launch-{}", self.me)}}});
        self.send(identify).await;
        let ready = self.next().await;
        assert_eq!(ready["t"], "READY", "{ready}");
        ready
    }

    /// A frame from the client to the gateway.
    pub async fn send(&mut self, frame: Value) {
        let ws = self.ws.as_mut().expect("signed in");
        ws.send(Message::text(frame.to_string())).await.unwrap();
    }

    /// The next frame the client gets.
    pub async fn next(&mut self) -> Value {
        let ws = self.ws.as_mut().expect("signed in");
        let m = tokio::time::timeout(WAIT, ws.next()).await;
        parse(&m.expect("no frame in time").expect("closed").unwrap())
    }

    /// Discord sends a dispatch.
    pub fn dispatch(&self, name: &str, data: Value) {
        let frame = json!({"op": 0, "s": 2, "t": name, "d": data});
        self.discord.to_client.lock().unwrap()[&self.token()]
            .send(frame)
            .unwrap();
    }

    /// Every frame the client has got or will get for what was done before this call, the
    /// plugins' own ones included.
    pub async fn drain(&mut self) -> Vec<Value> {
        self.dispatch(MARK, json!({}));
        let mut all = Vec::new();
        loop {
            let frame = self.next().await;
            if frame["t"] == MARK {
                return all;
            }
            all.push(frame);
        }
    }

    /// Discord sends a dispatch; what the client gets for it.
    pub async fn told(&mut self, name: &str, data: Value) -> Vec<Value> {
        self.dispatch(name, data);
        self.drain().await
    }

    /// Discord sends a dispatch the client must get exactly once: its data as it arrived.
    pub async fn gets(&mut self, name: &str, data: Value) -> Value {
        let mut got = self.told(name, data).await;
        got.retain(|f| f["t"] == name);
        assert_eq!(got.len(), 1, "{name}: {got:?}");
        got.remove(0)["d"].take()
    }

    /// Wait for a frame the client gets that `wanted` accepts.
    pub async fn frame(&mut self, wanted: impl Fn(&Value) -> bool) -> Value {
        let looking = async {
            loop {
                let frame = self.next().await;
                if wanted(&frame) {
                    return frame;
                }
            }
        };
        tokio::time::timeout(WAIT, looking)
            .await
            .expect("no such frame")
    }

    /// Every frame the gateway has got from the client's side since the sign-in, the identify
    /// left out: what the client sent before this call and what the plugins added.
    pub async fn upstream(&mut self) -> Vec<Value> {
        self.send(json!({"op": MARK_OP, "d": self.me.to_string()}))
            .await;
        let me = self.me.to_string();
        let mut all = self
            .until(|d| {
                let heard = d.heard.lock().unwrap().clone();
                let done = heard
                    .iter()
                    .any(|f| f["op"] == MARK_OP && f["d"] == me.as_str());
                done.then_some(heard)
            })
            .await;
        all.retain(|f| f["op"] != MARK_OP && f["op"] != 2);
        all
    }

    /// Wait until the fake Discord has seen what `find` looks for.
    pub async fn until<T>(&self, find: impl Fn(&Discord) -> Option<T>) -> T {
        let looking = async {
            loop {
                if let Some(found) = find(&self.discord) {
                    return found;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        };
        tokio::time::timeout(WAIT, looking)
            .await
            .unwrap_or_else(|_| panic!("not seen in time; got: {:?}", self.discord.requests()))
    }

    pub fn notes(&self) -> Vec<Note> {
        self.notes.lock().unwrap().clone()
    }

    /// Wait for a notification.
    pub async fn note(&self) -> Note {
        self.until(|_| self.notes().first().cloned()).await
    }

    /// A REST request of the client through the proxy: the status and the answer.
    pub async fn request(&self, method: &str, path: &str, body: Option<Value>) -> (u16, Value) {
        let tls = self.connect("discord.com").await;
        let (mut c, conn) = hyper::client::conn::http1::handshake(TokioIo::new(tls))
            .await
            .unwrap();
        tokio::spawn(conn);
        let mut req = Request::builder()
            .method(method)
            .uri(format!("/api/v9{path}"))
            .header("host", "discord.com")
            .header("authorization", self.token());
        if body.is_some() {
            req = req.header("content-type", "application/json");
        }
        let body = body.map(|b| b.to_string()).unwrap_or_default();
        let req = req.body(Full::new(Bytes::from(body))).unwrap();
        let r = tokio::time::timeout(WAIT, c.send_request(req))
            .await
            .expect("no answer in time")
            .unwrap();
        let status = r.status().as_u16();
        let body = r.into_body().collect().await.unwrap().to_bytes();
        (status, serde_json::from_slice(&body).unwrap_or(Value::Null))
    }

    pub async fn get(&self, path: &str) -> Value {
        self.request("GET", path, None).await.1
    }

    /// The client sends a message: what reached Discord.
    pub async fn says(&self, channel: u64, body: Value) -> Value {
        let path = format!("/channels/{channel}/messages");
        let before = self.discord.got("POST", &path).len();
        let (status, _) = self.request("POST", &path, Some(body)).await;
        assert_eq!(status, 200);
        self.discord.got("POST", &path)[before].json()
    }

    /// The client's history page of `channel`, as the client gets it.
    pub async fn history(&self, channel: u64, query: &str) -> Vec<Value> {
        let path = format!("/channels/{channel}/messages?{query}");
        self.get(&path).await.as_array().expect("a page").clone()
    }

    /// The user runs `/phoecord <sub>`.
    pub async fn command(&self, sub: &str, options: &[(&str, &str)], at: (u64, u64)) {
        let options: Vec<Value> = options
            .iter()
            .map(|(k, v)| json!({"type": 3, "name": k, "value": v}))
            .collect();
        let body = json!({
            "type": 2,
            "application_id": "0",
            "guild_id": at.0.to_string(),
            "channel_id": at.1.to_string(),
            "nonce": id().to_string(),
            "data": {"name": "phoecord", "options": [{"type": 1, "name": sub, "options": options}]},
        });
        self.request("POST", "/interactions", Some(body)).await;
    }

    /// The user clicks a plugin's menu entry or button.
    pub async fn click(&self, plugin: &str, entry: &str, click: MenuClick) {
        let app = self.app.clone();
        let (plugin, entry) = (plugin.to_string(), entry.to_string());
        tokio::task::spawn_blocking(move || app.menu_action(&plugin, &entry, click))
            .await
            .unwrap()
            .unwrap();
    }

    /// The user types into or presses something in a plugin's window.
    pub async fn modal(&self, plugin: &str, event: phoecord_core::UiEvent<'static>) {
        let app = self.app.clone();
        let plugin = plugin.to_string();
        tokio::task::spawn_blocking(move || UiHost::modal_event(&*app, &plugin, event))
            .await
            .unwrap()
            .unwrap();
    }
}
