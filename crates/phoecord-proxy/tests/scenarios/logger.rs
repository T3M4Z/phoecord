//! MessageLogger through the proxy, where no row hook draws anything: a kept deletion or edit is
//! written into the message's text.

use crate::harness::*;
use phoecord_transport::menu::MenuClick;
use serde_json::{Value, json};

/// MessageLogger on, and a message by someone else it has seen: `(scenario, channel, message)`.
async fn seen(settings: &str) -> (Scenario, u64, u64) {
    let (c, m) = (id(), id());
    let mut s = plugin("message_logger").set(settings).start().await;
    s.gets("MESSAGE_CREATE", message(c, m, id(), "first words"))
        .await;
    (s, c, m)
}

fn gone(channel: u64, id: u64) -> Value {
    json!({"id": id.to_string(), "channel_id": channel.to_string()})
}

fn content(frame: &Value) -> &str {
    frame["d"]["content"].as_str().unwrap_or("")
}

#[tokio::test(flavor = "multi_thread")]
async fn a_deleted_message_stays_and_says_so() {
    let (mut s, c, m) = seen("").await;
    let got = s.told("MESSAGE_DELETE", gone(c, m)).await;
    assert!(got.iter().all(|f| f["t"] != "MESSAGE_DELETE"), "{got:?}");
    let kept = got
        .iter()
        .find(|f| f["t"] == "MESSAGE_UPDATE")
        .expect("kept");
    assert!(content(kept).starts_with("first words"), "{kept}");
    assert!(content(kept).contains("Deleted"), "{kept}");
}

#[tokio::test(flavor = "multi_thread")]
async fn an_edited_message_keeps_the_text_it_had() {
    let (mut s, c, m) = seen("").await;
    let edit = with(
        message(c, m, id(), "second words"),
        json!({"edited_timestamp": "2026-01-01T10:05:00.000000+00:00"}),
    );
    let got = s.gets("MESSAGE_UPDATE", edit).await;
    let text = got["content"].as_str().unwrap();
    assert!(text.starts_with("second words"), "{text}");
    assert!(text.contains("first words"), "{text}");
}

#[tokio::test(flavor = "multi_thread")]
async fn history_loaded_after_a_deletion_still_has_the_message() {
    let (mut s, c, m) = seen("").await;
    s.discord.keep(c, &[message(c, id(), id(), "later")]);
    s.told("MESSAGE_DELETE", gone(c, m)).await;
    let page = s.history(c, "limit=50").await;
    let ghost = page
        .iter()
        .find(|x| x["id"].as_str() == Some(m.to_string().as_str()))
        .expect("ghost");
    assert!(ghost["content"].as_str().unwrap().contains("first words"));
}

#[tokio::test(flavor = "multi_thread")]
async fn saving_an_edit_leaves_the_history_lines_out_of_what_is_sent() {
    let (mut s, c, m) = seen("").await;
    let edit = with(
        message(c, m, s.me, "second words"),
        json!({"edited_timestamp": "2026-01-01T10:05:00.000000+00:00"}),
    );
    let shown = s.gets("MESSAGE_UPDATE", edit).await;
    let shown = shown["content"].as_str().unwrap().to_string();
    let typed = shown.replacen("second words", "third words", 1);
    let path = format!("/channels/{c}/messages/{m}");
    s.request("PATCH", &path, Some(json!({"content": typed})))
        .await;
    assert_eq!(
        s.discord.got("PATCH", &path)[0].json()["content"],
        "third words"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_bots_message_is_deleted_as_usual() {
    let (c, m) = (id(), id());
    let mut s = plugin("message_logger").start().await;
    let bot = with(
        message(c, m, id(), "beep"),
        json!({"author": {"id": id().to_string(), "username": "b", "bot": true}}),
    );
    s.gets("MESSAGE_CREATE", bot).await;
    assert_eq!(s.gets("MESSAGE_DELETE", gone(c, m)).await, gone(c, m));
}

#[tokio::test(flavor = "multi_thread")]
async fn an_ignored_channel_is_not_logged() {
    let (c, m) = (id(), id());
    let mut s = plugin("message_logger")
        .set(format!("ignoreChannels = \"{c}\""))
        .start()
        .await;
    s.gets("MESSAGE_CREATE", message(c, m, id(), "quiet")).await;
    assert_eq!(s.gets("MESSAGE_DELETE", gone(c, m)).await, gone(c, m));
}

#[tokio::test(flavor = "multi_thread")]
async fn remove_deleted_message_takes_it_off_the_screen() {
    let (mut s, c, m) = seen("").await;
    s.told("MESSAGE_DELETE", gone(c, m)).await;
    let click = MenuClick::Message {
        channel_id: c,
        message_id: m,
    };
    s.click("message_logger", "remove_deleted_message", click)
        .await;
    let removed = s.frame(|f| f["t"] == "MESSAGE_DELETE").await;
    assert_eq!(removed["d"]["id"], m.to_string());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_purge_keeps_every_message_it_had_seen() {
    let (mut s, c, m) = seen("").await;
    let other = id();
    s.gets("MESSAGE_CREATE", message(c, other, id(), "and this"))
        .await;
    let purge = json!({"ids": [m.to_string(), other.to_string()], "channel_id": c.to_string()});
    let got = s.told("MESSAGE_DELETE_BULK", purge).await;
    let text = got.iter().map(Value::to_string).collect::<String>();
    assert!(!text.contains("MESSAGE_DELETE"), "{text}");
    assert!(
        got.iter().any(|f| content(f).contains("first words")),
        "{text}"
    );
    assert!(
        got.iter().any(|f| content(f).contains("and this")),
        "{text}"
    );
}
