use super::*;
use crate::testutil::{Rec, j};
use std::collections::VecDeque;
use std::sync::Arc;

/// The registry is one per process: tests that use it take turns.
static TURN: Mutex<()> = Mutex::new(());

fn turn() -> MutexGuard<'static, ()> {
    let g = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let mut r = registry();
    r.entries.clear();
    r.version += 1;
    g
}

/// One direction of an in-memory pipe.
type Line = Arc<Mutex<(VecDeque<u8>, bool)>>;

/// One end of an in-memory connection: reads `rx`, writes `tx`.
struct End {
    rx: Line,
    tx: Line,
}

impl Conn for End {
    fn read_now(&mut self, buf: &mut [u8]) -> io::Result<Option<usize>> {
        let mut l = self.rx.lock().unwrap();
        if l.0.is_empty() {
            return Ok(if l.1 { Some(0) } else { None });
        }
        let n = buf.len().min(l.0.len());
        for b in buf.iter_mut().take(n) {
            *b = l.0.pop_front().unwrap();
        }
        Ok(Some(n))
    }
    fn write_all(&mut self, data: &[u8]) -> io::Result<()> {
        let mut l = self.tx.lock().unwrap();
        if l.1 {
            return Err(io::ErrorKind::BrokenPipe.into());
        }
        l.0.extend(data);
        Ok(())
    }
}

impl Drop for End {
    fn drop(&mut self) {
        self.tx.lock().unwrap().1 = true;
        self.rx.lock().unwrap().1 = true;
    }
}

fn pair() -> (End, End) {
    let a: Line = Arc::default();
    let b: Line = Arc::default();
    (
        End {
            rx: a.clone(),
            tx: b.clone(),
        },
        End { rx: b, tx: a },
    )
}

fn frame(op: u32, v: Value) -> Vec<u8> {
    encode(op, v.to_string().as_bytes())
}

/// Reads one frame from `c`, waiting up to 2 s.
fn read(c: &mut End) -> Option<(u32, Value)> {
    let (op, body) = first_frame(c, &mut Frames::default(), Duration::from_secs(2))?;
    Some((op, serde_json::from_slice(&body).unwrap_or(Value::Null)))
}

fn activity_set() -> Value {
    json!({
        "cmd": "SET_ACTIVITY",
        "nonce": "n1",
        "args": {"pid": 42, "activity": {"details": "Level 3", "timestamps": {"start": 1_700_000_000}}}
    })
}

#[test]
fn frames_are_cut_where_their_header_says() {
    let mut f = Frames::default();
    let mut bytes = encode(OP_FRAME, b"{\"a\":1}");
    bytes.extend(encode(OP_PING, b"{}"));
    f.push(&bytes[..5]);
    assert_eq!(f.pop(), Ok(None));
    f.push(&bytes[5..]);
    assert_eq!(f.pop(), Ok(Some((OP_FRAME, b"{\"a\":1}".to_vec()))));
    assert_eq!(f.pop(), Ok(Some((OP_PING, b"{}".to_vec()))));
    assert_eq!(f.pop(), Ok(None));
    let mut big = Frames::default();
    big.push(&[1, 0, 0, 0, 0xff, 0xff, 0xff, 0x7f]);
    assert!(big.pop().is_err());
}

#[test]
fn a_handshake_names_a_snowflake_or_nothing() {
    assert_eq!(
        handshake_app(br#"{"v":1,"client_id":"383226320970055681"}"#).as_deref(),
        Some("383226320970055681")
    );
    assert_eq!(
        handshake_app(br#"{"v":1,"client_id":383226320970055681}"#).as_deref(),
        Some("383226320970055681")
    );
    assert_eq!(handshake_app(br#"{"v":1,"client_id":"../x"}"#), None);
    assert_eq!(handshake_app(br#"{"v":1}"#), None);
}

#[test]
fn an_app_is_relayed_and_its_activity_noted_until_it_goes() {
    let _t = turn();
    let (mut app, app_side) = pair();
    let (client_side, mut client) = pair();
    let worker = std::thread::spawn(move || serve(app_side, || Some(client_side), &|| true));
    app.write_all(&frame(OP_HANDSHAKE, json!({"v": 1, "client_id": "77"})))
        .unwrap();
    assert_eq!(
        read(&mut client),
        Some((OP_HANDSHAKE, json!({"v": 1, "client_id": "77"})))
    );
    let ready = json!({"cmd": "DISPATCH", "evt": "READY", "data": {"v": 1, "user": {"id": "5"}}});
    client.write_all(&frame(OP_FRAME, ready.clone())).unwrap();
    assert_eq!(
        read(&mut app),
        Some((OP_FRAME, ready)),
        "READY goes through"
    );
    app.write_all(&frame(OP_FRAME, activity_set())).unwrap();
    assert_eq!(
        read(&mut client),
        Some((OP_FRAME, activity_set())),
        "the command goes through as it is"
    );
    let (_, list) = shown();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].0, Some(5));
    assert_eq!(list[0].1, "77");
    // The client refuses it: the app hears what Discord's desktop app says.
    let refused = json!({"cmd": "SET_ACTIVITY", "evt": "ERROR", "nonce": "n1", "data": {"code": 4006, "message": "Command not available for this application"}});
    client.write_all(&frame(OP_FRAME, refused)).unwrap();
    let (_, answer) = read(&mut app).unwrap();
    assert_eq!(answer["evt"], Value::Null);
    assert_eq!(answer["nonce"], "n1");
    assert_eq!(answer["data"]["details"], "Level 3");
    // Ping and pong pass.
    app.write_all(&frame(OP_PING, json!({"x": 1}))).unwrap();
    assert_eq!(read(&mut client), Some((OP_PING, json!({"x": 1}))));
    drop(app);
    worker.join().unwrap();
    assert!(shown().1.is_empty(), "gone with the app");
}

#[test]
fn a_command_right_behind_the_handshake_is_not_lost() {
    let _t = turn();
    let (mut app, app_side) = pair();
    let (client_side, mut client) = pair();
    let worker = std::thread::spawn(move || serve(app_side, || Some(client_side), &|| true));
    let mut both = frame(OP_HANDSHAKE, json!({"v": 1, "client_id": "81"}));
    both.extend(frame(OP_FRAME, activity_set()));
    app.write_all(&both).unwrap();
    let mut from_client = Frames::default();
    let hello = first_frame(&mut client, &mut from_client, Duration::from_secs(2));
    assert_eq!(hello.map(|f| f.0), Some(OP_HANDSHAKE));
    let (op, body) = first_frame(&mut client, &mut from_client, Duration::from_secs(2)).unwrap();
    assert_eq!(op, OP_FRAME);
    assert_eq!(
        serde_json::from_slice::<Value>(&body).unwrap(),
        activity_set()
    );
    drop(app);
    worker.join().unwrap();
}

#[test]
fn a_cleared_activity_is_taken_off_and_a_good_answer_kept() {
    let _t = turn();
    let (mut app, app_side) = pair();
    let (client_side, mut client) = pair();
    let worker = std::thread::spawn(move || serve(app_side, || Some(client_side), &|| true));
    app.write_all(&frame(OP_HANDSHAKE, json!({"v": 1, "client_id": "78"})))
        .unwrap();
    read(&mut client).unwrap();
    app.write_all(&frame(OP_FRAME, activity_set())).unwrap();
    read(&mut client).unwrap();
    let ok = json!({"cmd": "SET_ACTIVITY", "evt": null, "nonce": "n1", "data": {"name": "X"}});
    client.write_all(&frame(OP_FRAME, ok.clone())).unwrap();
    assert_eq!(read(&mut app), Some((OP_FRAME, ok)));
    assert_eq!(shown().1.len(), 1);
    let clear = json!({"cmd": "SET_ACTIVITY", "nonce": "n2", "args": {"pid": 42}});
    app.write_all(&frame(OP_FRAME, clear)).unwrap();
    read(&mut client).unwrap();
    assert!(shown().1.is_empty());
    drop(client);
    worker.join().unwrap();
}

#[test]
fn while_off_nothing_is_noted_and_answers_pass_as_they_are() {
    let _t = turn();
    let (mut app, app_side) = pair();
    let (client_side, mut client) = pair();
    let worker = std::thread::spawn(move || serve(app_side, || Some(client_side), &|| false));
    app.write_all(&frame(OP_HANDSHAKE, json!({"v": 1, "client_id": "79"})))
        .unwrap();
    read(&mut client).unwrap();
    app.write_all(&frame(OP_FRAME, activity_set())).unwrap();
    read(&mut client).unwrap();
    let refused = json!({"cmd": "SET_ACTIVITY", "evt": "ERROR", "nonce": "n1", "data": {}});
    client.write_all(&frame(OP_FRAME, refused.clone())).unwrap();
    assert_eq!(read(&mut app), Some((OP_FRAME, refused)));
    assert!(shown().1.is_empty());
    drop(app);
    worker.join().unwrap();
}

#[test]
fn without_the_client_an_app_is_told_to_come_back() {
    let (mut app, app_side) = pair();
    let worker = std::thread::spawn(move || serve::<End, End>(app_side, || None, &|| true));
    app.write_all(&frame(OP_HANDSHAKE, json!({"v": 1, "client_id": "80"})))
        .unwrap();
    let (op, body) = read(&mut app).unwrap();
    assert_eq!(op, OP_CLOSE);
    assert_eq!(body["code"], 4000);
    worker.join().unwrap();
    let (mut app, app_side) = pair();
    let worker = std::thread::spawn(move || serve::<End, End>(app_side, || None, &|| true));
    app.write_all(&frame(OP_FRAME, json!({}))).unwrap();
    assert_eq!(read(&mut app).map(|f| f.0), Some(OP_CLOSE), "no handshake");
    worker.join().unwrap();
}

#[test]
fn the_gateway_gets_names_milliseconds_and_buttons_as_labels() {
    let rpc = json!({
        "details": "Ranked",
        "state": "In queue",
        "type": 3,
        "timestamps": {"start": 1_700_000_000, "end": 1_700_000_000_123_i64},
        "assets": {"large_image": "map", "large_text": "Ascent", "small_image": "https://x/y.png"},
        "party": {"id": "p", "size": [1, 5]},
        "buttons": [{"label": "Watch", "url": "https://a"}, {"label": "Join", "url": "https://b"}, {"label": "Three", "url": "https://c"}],
        "secrets": {"join": "s"},
        "instance": true
    });
    let a = gateway_activity("77", "Game X", &rpc);
    assert_eq!(a["name"], "Game X");
    assert_eq!(a["type"], 3);
    assert_eq!(a["application_id"], "77");
    assert_eq!(a["timestamps"]["start"], 1_700_000_000_000_i64);
    assert_eq!(a["timestamps"]["end"], 1_700_000_000_123_i64);
    assert_eq!(a["assets"]["large_text"], "Ascent");
    assert_eq!(a["party"]["size"], json!([1, 5]));
    assert_eq!(a["buttons"], json!(["Watch", "Join"]));
    assert_eq!(
        a["metadata"]["button_urls"],
        json!(["https://a", "https://b"])
    );
    assert!(a.get("secrets").is_none(), "nobody could answer a join");
    assert_eq!(a["flags"], 1);
    let plain = gateway_activity("77", "Game X", &json!({"type": 1}));
    assert_eq!(plain["type"], 0, "streaming is not an app's to set");
}

fn send(p: &RichPresenceBridge, h: &mut Rec, frame: &str) -> (Verdict, Val) {
    let mut f = j(frame);
    let op = f.get("op").and_then(Val::as_i64).unwrap();
    let v = p.on_event(
        h,
        Event::Send {
            op,
            payload: &mut f,
        },
    );
    (v, f)
}

fn tick(p: &RichPresenceBridge, h: &mut Rec) {
    let mut f = Rec::timer_frame(TAG);
    p.on_event(
        h,
        Event::Dispatch {
            name: TIMER_EVENT,
            payload: &mut f,
            extra: &mut Vec::new(),
        },
    );
}

fn host() -> Rec {
    let mut h = Rec::default()
        .answer(
            "GET",
            "/applications/90/rpc",
            200,
            r#"{"id":"90","name":"Some Game"}"#,
        )
        .answer(
            "GET",
            "/oauth2/applications/90/assets",
            200,
            r#"[{"id":"555","name":"logo"}]"#,
        );
    h.self_id = Some(5);
    h
}

const ONLINE: &str = r#"{"op":3,"d":{"status":"online","since":0,"afk":false,"activities":[{"type":4,"name":"Custom Status","state":"hi"}]}}"#;

#[test]
fn an_apps_activity_joins_the_presence_and_leaves_with_the_app() {
    let _t = turn();
    let p = RichPresenceBridge::new();
    let mut h = host();
    let (v, _) = send(&p, &mut h, ONLINE);
    assert_eq!(v, Verdict::Pass);
    assert_eq!(h.scheduled, vec![(TICK_MS, TAG.to_string())]);
    note_account(900, "90", 5);
    note_activity(
        900,
        "90",
        Some(json!({"details": "Menu", "assets": {"large_image": "logo"}})),
    );
    tick(&p, &mut h);
    let (op, again) = h.sent.pop().expect("sent again");
    assert_eq!(op, presence::PRESENCE);
    // The host frames it and passes it through the chain, where the activity is added.
    let (v, out) = send(
        &p,
        &mut h,
        &presence::update_frame(again).to_json().to_string(),
    );
    assert_eq!(v, Verdict::Changed);
    let list = out.at(&["d", "activities"]).unwrap().as_list();
    assert_eq!(list.len(), 2, "the custom status stays");
    assert_eq!(list[1].str_at(&["name"]), Some("Some Game"));
    assert_eq!(list[1].str_at(&["application_id"]), Some("90"));
    assert_eq!(list[1].str_at(&["assets", "large_image"]), Some("555"));
    // Another presence of the client keeps it, once.
    let (_, out) = send(&p, &mut h, ONLINE);
    assert_eq!(out.at(&["d", "activities"]).unwrap().as_list().len(), 2);
    // The app goes; after the pause between two presences it is taken off.
    forget(900);
    p.state.lock().last_sent = Instant::now().checked_sub(MIN_GAP);
    tick(&p, &mut h);
    let (_, again) = h.sent.pop().expect("sent again without it");
    assert_eq!(again.at(&["activities"]).unwrap().as_list().len(), 1);
}

#[test]
fn the_clients_own_activity_of_the_app_wins() {
    let _t = turn();
    let p = RichPresenceBridge::new();
    let mut h = host();
    send(&p, &mut h, ONLINE);
    note_account(901, "90", 5);
    note_activity(901, "90", Some(json!({"details": "Menu"})));
    tick(&p, &mut h);
    let own = r#"{"op":3,"d":{"status":"online","activities":[{"type":0,"name":"Some Game","application_id":"90"}]}}"#;
    let (v, out) = send(&p, &mut h, own);
    assert_eq!(v, Verdict::Pass);
    assert_eq!(out.at(&["d", "activities"]).unwrap().as_list().len(), 1);
    forget(901);
}

#[test]
fn another_accounts_activity_stays_off_this_presence() {
    let _t = turn();
    let p = RichPresenceBridge::new();
    let mut h = host();
    send(&p, &mut h, ONLINE);
    note_account(902, "90", 6);
    note_activity(902, "90", Some(json!({"details": "Menu"})));
    tick(&p, &mut h);
    let (_, again) = h.sent.pop().unwrap();
    let (v, out) = send(
        &p,
        &mut h,
        &presence::update_frame(again).to_json().to_string(),
    );
    assert_eq!(v, Verdict::Pass);
    assert_eq!(out.at(&["d", "activities"]).unwrap().as_list().len(), 1);
    h.self_id = Some(6);
    let (v, _) = send(&p, &mut h, ONLINE);
    assert_eq!(v, Verdict::Changed, "the account the client's READY named");
    forget(902);
}

#[test]
fn updates_wait_for_the_pause_between_presences() {
    let _t = turn();
    let p = RichPresenceBridge::new();
    let mut h = host();
    send(&p, &mut h, ONLINE);
    note_activity(903, "90", Some(json!({"details": "A"})));
    tick(&p, &mut h);
    assert_eq!(h.sent.len(), 1);
    note_activity(903, "90", Some(json!({"details": "B"})));
    tick(&p, &mut h);
    assert_eq!(h.sent.len(), 1, "too soon");
    p.state.lock().last_sent = Instant::now().checked_sub(MIN_GAP);
    tick(&p, &mut h);
    assert_eq!(h.sent.len(), 2);
    forget(903);
}

#[test]
fn an_unnamed_app_shows_as_a_game() {
    let _t = turn();
    let p = RichPresenceBridge::new();
    let mut h = host();
    assert_eq!(p.name_of(&mut h, "91"), FALLBACK_NAME);
    assert_eq!(p.name_of(&mut h, "90"), "Some Game");
    let asked = h.rest_calls.len();
    p.name_of(&mut h, "90");
    p.name_of(&mut h, "91");
    assert_eq!(h.rest_calls.len(), asked, "asked once");
}
