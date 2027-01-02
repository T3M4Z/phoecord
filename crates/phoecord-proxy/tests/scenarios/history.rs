//! HideMessages and HideChannels: what you hid stays off the screen and Discord hears nothing.

use crate::harness::*;
use phoecord_core::UiEvent;
use phoecord_transport::menu::MenuClick;
use serde_json::{Value, json};

fn ids(page: &[Value]) -> Vec<String> {
    page.iter()
        .map(|m| m["id"].as_str().unwrap().to_string())
        .collect()
}

/// A channel with three messages; the middle one is hidden through its menu.
async fn hid_one() -> (Scenario, u64, u64, [u64; 3]) {
    let (g, c) = (id(), id());
    let m = [snowflake(3000), snowflake(2000), snowflake(1000)];
    let mut s = plugin("hide_messages")
        .ready(json!({"guilds": [guild(g, "Server", &[channel(g, c, "general")])]}))
        .start()
        .await;
    s.discord.keep(c, &m.map(|i| message(c, i, id(), "text")));
    s.history(c, "limit=50").await;
    s.drain().await;
    let click = MenuClick::Message {
        channel_id: c,
        message_id: m[1],
    };
    s.click("hide_messages", "hide_message", click).await;
    (s, g, c, m)
}

#[tokio::test(flavor = "multi_thread")]
async fn hiding_a_message_takes_it_off_the_screen_at_once() {
    let (mut s, g, c, m) = hid_one().await;
    let gone = s.frame(|f| f["t"] == "MESSAGE_DELETE").await;
    let expected = json!({"id": m[1].to_string(), "channel_id": c.to_string(),
        "guild_id": g.to_string()});
    assert_eq!(gone["d"], expected);
}

#[tokio::test(flavor = "multi_thread")]
async fn hiding_a_message_sends_discord_no_delete() {
    let (s, ..) = hid_one().await;
    assert!(s.discord.requests().iter().all(|r| r.method != "DELETE"));
}

#[tokio::test(flavor = "multi_thread")]
async fn loaded_history_comes_without_the_hidden_message() {
    let (s, _, c, m) = hid_one().await;
    let page = s.history(c, "limit=50").await;
    assert_eq!(ids(&page), [m[2].to_string(), m[0].to_string()]);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_edit_of_a_hidden_message_never_reaches_the_client() {
    let (mut s, _, c, m) = hid_one().await;
    s.drain().await;
    let got = s
        .told("MESSAGE_UPDATE", message(c, m[1], id(), "edited"))
        .await;
    assert_eq!(got, Vec::<Value>::new());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_message_hidden_earlier_stays_hidden_after_a_restart() {
    let (c, m) = (id(), id());
    let hidden = json!([{"id": m.to_string(), "channel": c.to_string(), "author": "a",
        "text": "t", "sent": ""}]);
    let mut s = plugin("hide_messages")
        .kv("hide_messages", "hidden", hidden)
        .start()
        .await;
    s.discord.keep(
        c,
        &[message(c, m, id(), "old"), message(c, id(), id(), "new")],
    );
    assert_eq!(s.history(c, "limit=50").await.len(), 1);
    assert_eq!(
        s.told("MESSAGE_CREATE", message(c, m, id(), "old")).await,
        Vec::<Value>::new()
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn show_all_brings_hidden_messages_back() {
    let (s, _, c, _) = hid_one().await;
    s.click("hide_messages", "hidden_messages", MenuClick::SettingsPage)
        .await;
    assert!(s.windows.last("hide_messages").contains("show_all"));
    let all = UiEvent::ModalAction {
        modal: "hidden_messages",
        action: "show_all",
    };
    s.modal("hide_messages", all).await;
    assert_eq!(s.history(c, "limit=50").await.len(), 3);
}

/// A server with two channels; one is hidden through its menu.
async fn hid_channel() -> (Scenario, u64, u64, u64) {
    let (g, a, b) = (id(), id(), id());
    let mut s = plugin("hide_channels")
        .ready(json!({"guilds": [guild(g, "Server",
            &[channel(g, a, "general"), channel(g, b, "noise")])]}))
        .start()
        .await;
    s.discord
        .answer("GET", format!("/channels/{b}"), 200, channel(g, b, "noise"));
    s.drain().await;
    let click = MenuClick::Channel {
        channel_id: b,
        guild_id: Some(g),
    };
    s.click("hide_channels", "hide_channel", click).await;
    (s, g, a, b)
}

fn channel_ids(guild: &Value) -> Vec<String> {
    ids(guild["channels"].as_array().unwrap())
}

#[tokio::test(flavor = "multi_thread")]
async fn hiding_a_channel_takes_it_out_of_the_list_at_once() {
    let (mut s, g, _, b) = hid_channel().await;
    let gone = s.frame(|f| f["t"] == "CHANNEL_DELETE").await;
    assert_eq!(gone["d"]["id"], b.to_string());
    assert_eq!(gone["d"]["guild_id"], g.to_string());
    let writes = s.discord.requests();
    assert!(writes.iter().all(|r| r.method == "GET"), "{writes:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_hidden_channel_is_left_out_of_ready_after_a_restart() {
    let (g, a, b) = (id(), id(), id());
    let hidden = json!([{"id": b.to_string(), "guild": g.to_string(), "guild_name": "Server",
        "channel": channel(g, b, "noise")}]);
    let mut s = plugin("hide_channels")
        .kv("hide_channels", "hidden", hidden)
        .ready(json!({"guilds": [guild(g, "Server",
            &[channel(g, a, "general"), channel(g, b, "noise")])]}))
        .start_signed_out()
        .await;
    let ready = s.login().await;
    assert_eq!(channel_ids(&ready["d"]["guilds"][0]), [a.to_string()]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_hidden_channel_is_left_out_of_a_server_loaded_later() {
    let (mut s, g, a, b) = hid_channel().await;
    s.drain().await;
    let server = guild(
        g,
        "Server",
        &[channel(g, a, "general"), channel(g, b, "noise")],
    );
    let got = s.gets("GUILD_CREATE", server).await;
    assert_eq!(channel_ids(&got), [a.to_string()]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_change_of_a_hidden_channel_does_not_bring_it_back() {
    let (mut s, g, _, b) = hid_channel().await;
    s.drain().await;
    let got = s.told("CHANNEL_UPDATE", channel(g, b, "renamed")).await;
    assert_eq!(got, Vec::<Value>::new());
}

#[tokio::test(flavor = "multi_thread")]
async fn the_servers_channel_list_over_rest_comes_without_it() {
    let (s, g, a, b) = hid_channel().await;
    let path = format!("/guilds/{g}/channels");
    let both = json!([channel(g, a, "general"), channel(g, b, "noise")]);
    s.discord.answer("GET", path.clone(), 200, both);
    let list = s.get(&path).await;
    assert_eq!(ids(list.as_array().unwrap()), [a.to_string()]);
}

#[tokio::test(flavor = "multi_thread")]
async fn showing_a_channel_again_puts_it_back() {
    let (mut s, _, _, b) = hid_channel().await;
    s.drain().await;
    let show = UiEvent::ModalAction {
        modal: "hidden_channels",
        action: "show_all",
    };
    s.modal("hide_channels", show).await;
    let back = s.frame(|f| f["t"] == "CHANNEL_UPDATE").await;
    assert_eq!(back["d"]["id"], b.to_string());
    assert_eq!(back["d"]["name"], "noise");
}
