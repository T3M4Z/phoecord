//! What the client is told: experiments, alt texts, latencies, receipts and reactions.

use crate::harness::*;
use phoecord_plugins::experiment_data::murmur3;
use phoecord_proxy::ipc::UiHost;
use serde_json::{Value, json};

/// The variant of experiment `name` in `READY`'s list.
fn variant(experiments: &Value, name: &str) -> Value {
    let hash = u64::from(murmur3(name.as_bytes()));
    experiments
        .as_array()
        .and_then(|list| list.iter().find(|e| e[0].as_u64() == Some(hash)))
        .map_or(Value::Null, |e| e[2].clone())
}

fn assigned(name: &str) -> Value {
    json!([[murmur3(name.as_bytes()), 0, 0, -1, 0], [7, 0, 2, -1, 0]])
}

const HDR: &str = "2026-02-go-live-hdr";
const PICKER: &str = "2026-06-chat-bar-customization";

#[tokio::test(flavor = "multi_thread")]
async fn hdr_streams_asks_for_hdr_capture_in_ready() {
    let mut s = plugin("hdr_streams")
        .ready(json!({"experiments": assigned(HDR)}))
        .start_signed_out()
        .await;
    let ready = s.login().await;
    let list = &ready["d"]["experiments"];
    assert_eq!(variant(list, HDR), 1, "{list}");
    assert_eq!(list[1], json!([7, 0, 2, -1, 0]), "the rest stays");
}

#[tokio::test(flavor = "multi_thread")]
async fn hdr_streams_keeps_it_when_the_client_asks_again() {
    let s = plugin("hdr_streams")
        .ready(json!({"experiments": assigned(HDR)}))
        .start()
        .await;
    s.discord.answer(
        "GET",
        "/experiments",
        200,
        json!({"assignments": assigned(HDR), "guild_experiments": []}),
    );
    let got = s.get("/experiments").await;
    assert_eq!(variant(&got["assignments"], HDR), 1, "{got}");
}

#[tokio::test(flavor = "multi_thread")]
async fn one_picker_turns_the_chat_bar_settings_on() {
    let mut s = plugin("one_picker")
        .ready(json!({"experiments": assigned(PICKER)}))
        .start_signed_out()
        .await;
    let ready = s.login().await;
    let got = variant(&ready["d"]["experiments"], PICKER);
    assert!(got.as_i64().is_some_and(|v| v > 0), "{got}");
}

fn gif(channel: u64, file: &str) -> Value {
    with(
        message(channel, id(), id(), ""),
        json!({"attachments": [{
            "id": "1",
            "filename": file,
            "content_type": "image/gif",
            "url": format!("https://cdn.discordapp.com/attachments/1/2/{file}?ex=1"),
        }]}),
    )
}

#[tokio::test(flavor = "multi_thread")]
async fn a_gif_without_alt_text_gets_its_file_name() {
    let mut s = plugin("better_gif_alt_text").start().await;
    let got = s
        .gets("MESSAGE_CREATE", gif(id(), "happy-cat_42.gif"))
        .await;
    assert_eq!(got["attachments"][0]["description"], "GIF - happy cat");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_gif_in_loaded_history_gets_it_too() {
    let s = plugin("better_gif_alt_text").start().await;
    let c = id();
    s.discord.keep(c, &[gif(c, "image0.gif")]);
    let page = s.history(c, "limit=50").await;
    assert_eq!(page[0]["attachments"][0]["description"], "GIF - image0.gif");
}

/// A message that took `ms` to be sent.
fn late(channel: u64, ms: u64) -> Value {
    with(
        message(channel, snowflake(0), id(), "finally"),
        json!({"nonce": snowflake(ms).to_string()}),
    )
}

#[tokio::test(flavor = "multi_thread")]
async fn a_slow_message_is_marked_when_asked() {
    let mut s = plugin("message_latency")
        .set("markSlow = true")
        .start()
        .await;
    let got = s.gets("MESSAGE_CREATE", late(id(), 9_000)).await;
    let text = got["content"].as_str().unwrap();
    assert!(text.starts_with("finally\n-# took 9."), "{text}");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_latency_command_lists_slow_messages() {
    let c = id();
    let mut s = plugin("message_latency").start().await;
    let sent = late(c, 9_000);
    assert_eq!(s.gets("MESSAGE_CREATE", sent.clone()).await, sent);
    s.command("latency", &[], (id(), c)).await;
    let answer = s
        .frame(|f| f["d"]["content"].to_string().contains("slow messages"))
        .await;
    assert!(
        answer["d"]["content"]
            .as_str()
            .unwrap()
            .contains("9 seconds")
    );
}

fn dm(channel: u64, other: u64) -> Value {
    json!({"id": channel.to_string(), "type": 1,
        "recipients": [{"id": other.to_string(), "username": "pal"}]})
}

#[tokio::test(flavor = "multi_thread")]
async fn a_read_receipt_goes_from_sent_to_seen() {
    let (c, other, mine) = (id(), id(), id());
    let mut s = plugin("read_receipts")
        .ready(json!({"private_channels": [dm(c, other)]}))
        .start()
        .await;
    let receipts = phoecord_plugins::read_receipts::shared_receipts();
    let sent = message(c, mine, s.me, "are you there?");
    assert_eq!(s.gets("MESSAGE_CREATE", sent.clone()).await, sent);
    assert!(!receipts.of_message(mine).expect("sent").seen);
    let typing = json!({"channel_id": c.to_string(), "user_id": other.to_string()});
    s.gets("TYPING_START", typing).await;
    assert!(receipts.of_message(mine).expect("seen").seen);
    assert!(s.discord.requests().iter().all(|r| r.method == "GET"));
}

const THUMB: &str = "%F0%9F%91%8D";

/// WhoReacted, and a message with a reaction by `The Fan`.
async fn reacted() -> (Scenario, u64, u64, u64) {
    let (g, c, m, fan) = (id(), id(), id(), id());
    let s = plugin("who_reacted").start().await;
    let users = json!([{"id": fan.to_string(), "username": "fan", "global_name": "The Fan"}]);
    let route = format!("/channels/{c}/messages/{m}/reactions/{THUMB}");
    s.discord.answer("GET", route, 200, users);
    let vote = with(
        guild_message(g, c, m, id(), "vote"),
        json!({"reactions": [{"count": 1, "me": false,
            "emoji": {"id": null, "name": "\u{1F44D}"}}]}),
    );
    s.discord.keep(c, &[vote]);
    (s, g, c, m)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_row_with_reactions_asks_who_reacted() {
    let (s, _, c, m) = reacted().await;
    s.history(c, "limit=50").await;
    assert!(
        s.discord
            .requests()
            .iter()
            .all(|r| !r.path.contains("/reactions/"))
    );
    // What the row hook asks while it draws the message.
    let faces = s
        .until(|_| {
            let (shown, _) = UiHost::reactions(&*s.app, m)?;
            (!shown.is_empty()).then_some(shown)
        })
        .await;
    assert_eq!(faces[0].avatars.len(), 1);
    assert_eq!(
        s.discord
            .requests()
            .iter()
            .filter(|r| r.path.contains(THUMB))
            .count(),
        1
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn the_reactions_command_names_who_reacted() {
    let (mut s, g, c, m) = reacted().await;
    let (channel, message) = (c.to_string(), m.to_string());
    let options = [
        ("channel_id", channel.as_str()),
        ("message_id", message.as_str()),
        ("emoji", "\u{1F44D}"),
    ];
    s.command("reactions", &options, (g, c)).await;
    let answer = s
        .frame(|f| f["d"]["content"].to_string().contains("The Fan"))
        .await;
    assert_eq!(answer["d"]["channel_id"], c.to_string());
}
