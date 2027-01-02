//! Plugins that talk to someone else: LanguageTool, Google Fonts, Discord's settings, and a game
//! on the Rich Presence pipe.

use crate::harness::*;
use phoecord_core::UiEvent;
use phoecord_plugins::rich_presence_bridge as bridge;
use phoecord_transport::menu::MenuClick;
use serde_json::{Value, json};
use std::collections::VecDeque;
use std::io;
use std::sync::{Arc, Mutex};

const LANGUAGETOOL: &str = "api.languagetool.org";

/// GrammarCheck, and a message in a channel with one mistake that LanguageTool finds.
async fn grammar(answer: (u16, Value)) -> (Scenario, u64, u64) {
    let (c, m) = (id(), id());
    let s = plugin("grammar_check").start().await;
    s.discord.keep(c, &[message(c, m, id(), "I has a crab.")]);
    s.discord.answer("POST", "/v2/check", answer.0, answer.1);
    let click = MenuClick::Message {
        channel_id: c,
        message_id: m,
    };
    s.click("grammar_check", "check_grammar", click).await;
    (s, c, m)
}

fn one_mistake() -> Value {
    json!({"matches": [{"offset": 2, "length": 3, "message": "Wrong verb.",
        "replacements": [{"value": "have"}]}]})
}

#[tokio::test(flavor = "multi_thread")]
async fn grammar_check_asks_language_tool_about_the_text() {
    let (s, ..) = grammar((200, one_mistake())).await;
    let asked = s.discord.to_host(LANGUAGETOOL);
    assert_eq!(asked.len(), 1);
    let form = String::from_utf8(asked[0].body.clone()).unwrap();
    assert!(
        form.contains("text=I+has+a+crab") || form.contains("text=I%20has"),
        "{form}"
    );
    assert!(form.contains("language=auto"), "{form}");
    assert_eq!(asked[0].auth, None, "the token stays at home");
}

#[tokio::test(flavor = "multi_thread")]
async fn grammar_check_shows_the_correction_to_you_alone() {
    let (mut s, c, _) = grammar((200, one_mistake())).await;
    let shown = s
        .frame(|f| f["d"]["content"].to_string().contains("I have a crab"))
        .await;
    assert_eq!(shown["d"]["channel_id"], c.to_string());
    assert_eq!(shown["d"]["flags"].as_u64().unwrap() & 64, 64);
    let sends = s.discord.requests();
    assert!(
        !sends
            .iter()
            .any(|r| r.method == "POST" && r.path.contains("/messages"))
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn grammar_check_says_when_language_tool_wants_a_break() {
    let (s, ..) = grammar((429, json!({}))).await;
    let (_, body, _) = s.note().await;
    assert!(!body.is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn font_loader_searches_google_fonts_and_lists_what_it_found() {
    let s = plugin("font_loader").start().await;
    let found = json!([null, [[null, ["Lobster", "Lobster"]]]]);
    let route = "/$rpc/fonts.fe.catalog.actions.metadata.MetadataService/FontSearch";
    s.discord.answer("POST", route, 200, found);
    s.click("font_loader", "page", MenuClick::SettingsPage)
        .await;
    let typed = UiEvent::ModalField {
        modal: "font_loader",
        field: "query",
        value: "lobst",
    };
    s.modal("font_loader", typed).await;
    let search = UiEvent::ModalAction {
        modal: "font_loader",
        action: "search",
    };
    s.modal("font_loader", search).await;
    let asked = s.discord.to_host("fonts.google.com");
    assert!(String::from_utf8_lossy(&asked[0].body).contains("lobst"));
    assert_eq!(asked[0].auth, None, "the token stays at home");
    assert!(s.windows.last("font_loader").contains("Lobster"));
}

/// A protobuf with data version 7 and an empty status, as `settings-proto/1` answers it.
const SETTINGS: &str = "CgIYB1oA";

fn base64(text: &str) -> Vec<u8> {
    const ABC: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let (mut out, mut held, mut bits) = (Vec::new(), 0u32, 0);
    for c in text.chars().filter_map(|c| ABC.find(c)) {
        held = held << 6 | c as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((held >> bits) as u8);
        }
    }
    out
}

#[tokio::test(flavor = "multi_thread")]
async fn a_saved_status_preset_is_set_through_discords_settings() {
    let s = plugin("status_presets").start().await;
    let route = "/users/@me/settings-proto/1";
    s.discord
        .answer("GET", route, 200, json!({"settings": SETTINGS}));
    s.discord
        .answer("PATCH", route, 200, json!({"settings": SETTINGS}));
    let at = (id(), id());
    let save = [
        ("action", "save"),
        ("name", "work"),
        ("text", "Fixing crabs"),
    ];
    s.command("status", &save, at).await;
    s.command("status", &[("action", "set"), ("name", "work")], at)
        .await;
    let patch = s.until(|d| d.got("PATCH", route).pop()).await.json();
    assert_eq!(patch["required_data_version"], 7);
    let upload = base64(patch["settings"].as_str().unwrap());
    let text = b"Fixing crabs";
    assert!(upload.windows(text.len()).any(|w| w == text), "{upload:?}");
}

/// One direction of an in-memory pipe.
#[derive(Clone, Default)]
struct Bytes(Arc<Mutex<VecDeque<u8>>>);

struct End {
    rx: Bytes,
    tx: Bytes,
}

impl bridge::Conn for End {
    fn read_now(&mut self, buf: &mut [u8]) -> io::Result<Option<usize>> {
        let mut rx = self.rx.0.lock().unwrap();
        if rx.is_empty() {
            return Ok(None);
        }
        let n = buf.len().min(rx.len());
        for b in &mut buf[..n] {
            *b = rx.pop_front().unwrap();
        }
        Ok(Some(n))
    }

    fn write_all(&mut self, data: &[u8]) -> io::Result<()> {
        self.tx.0.lock().unwrap().extend(data);
        Ok(())
    }
}

/// A game connects to the pipe and says what it is doing; the relay runs until it closes.
fn game(activity: Value) -> End {
    let (to_relay, from_relay) = (Bytes::default(), Bytes::default());
    let relay = End {
        rx: to_relay.clone(),
        tx: from_relay.clone(),
    };
    let mut game = End {
        rx: from_relay,
        tx: to_relay,
    };
    std::thread::spawn(move || {
        let client = End {
            rx: Bytes::default(),
            tx: Bytes::default(),
        };
        bridge::serve(relay, || Some(client), &|| true);
    });
    use bridge::Conn as _;
    let hello = json!({"v": 1, "client_id": "123"}).to_string();
    game.write_all(&bridge::encode(bridge::OP_HANDSHAKE, hello.as_bytes()))
        .unwrap();
    let set = json!({"cmd": "SET_ACTIVITY", "nonce": "1",
        "args": {"pid": 1, "activity": activity}})
    .to_string();
    game.write_all(&bridge::encode(bridge::OP_FRAME, set.as_bytes()))
        .unwrap();
    game
}

#[tokio::test(flavor = "multi_thread")]
async fn a_games_rich_presence_goes_out_with_your_own() {
    let mut s = plugin("rich_presence_bridge").start().await;
    let own = json!({"status": "online", "since": 0, "afk": false, "activities": []});
    s.send(json!({"op": 3, "d": own})).await;
    let _game = game(json!({"details": "Deep in the cove", "state": "Level 3"}));
    let sent = s
        .until(|d| {
            d.heard(3).into_iter().find(|f| {
                f["d"]["activities"]
                    .to_string()
                    .contains("Deep in the cove")
            })
        })
        .await;
    assert_eq!(sent["d"]["status"], "online", "{sent}");
}
