//! VoiceRejoin and VoiceChannelLog.

use crate::harness::*;
use phoecord_transport::menu::MenuClick;
use serde_json::{Value, json};
use std::time::{SystemTime, UNIX_EPOCH};

const VOICE: i64 = 4;

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs()
}

fn voice_server(g: u64, c: u64, others: &[u64]) -> Value {
    let states: Vec<Value> = others
        .iter()
        .map(|u| json!({"user_id": u.to_string(), "channel_id": c.to_string(), "session_id": "x"}))
        .collect();
    let mut server = guild(
        g,
        "Server",
        &[json!({"id": c.to_string(), "type": 2, "name": "Lounge"})],
    );
    server["voice_states"] = json!(states);
    server
}

/// VoiceRejoin with a note that `me` was in `c` a moment before Discord restarted. The account is
/// not known before the scenario starts, so the note is put into the store by `me`.
async fn restarted(age: u64, settings: &str) -> (Scenario, u64, u64) {
    let (g, c, friend) = (id(), id(), id());
    let mut s = plugin("voice_rejoin")
        .set("rejoinDelay = 1")
        .set(settings)
        .ready(json!({"guilds": [voice_server(g, c, &[friend])]}))
        .start_signed_out()
        .await;
    let folder = s.dir.join("data/plugins/voice_rejoin");
    std::fs::create_dir_all(&folder).unwrap();
    let note = json!({"last": {"user": s.me.to_string(), "guild": g.to_string(),
        "channel": c.to_string(), "at": now() - age, "launch": "the-one-before",
        "session": "old", "mute": true, "deaf": false}});
    std::fs::write(folder.join("kv.json"), note.to_string()).unwrap();
    s.login().await;
    (s, g, c)
}

#[tokio::test(flavor = "multi_thread")]
async fn voice_rejoin_goes_back_to_the_call_after_a_restart() {
    let (s, g, c) = restarted(20, "").await;
    let joined = s.until(|d| d.heard(VOICE).pop()).await;
    let expected = json!({"guild_id": g.to_string(), "channel_id": c.to_string(),
        "self_mute": true, "self_deaf": false});
    assert_eq!(joined["d"], expected);
}

#[tokio::test(flavor = "multi_thread")]
async fn voice_rejoin_leaves_an_old_call_alone() {
    let (mut s, ..) = restarted(3_600, "").await;
    // Past the delay a rejoin would have waited.
    tokio::time::sleep(std::time::Duration::from_secs(3)).await;
    assert_eq!(s.upstream().await, Vec::<Value>::new());
}

#[tokio::test(flavor = "multi_thread")]
async fn voice_rejoin_does_not_follow_a_call_taken_to_another_device() {
    let (mut s, g, c) = restarted(20, "").await;
    let elsewhere = json!({"user_id": s.me.to_string(), "guild_id": g.to_string(),
        "channel_id": c.to_string(), "session_id": "phone"});
    s.gets("VOICE_STATE_UPDATE", elsewhere).await;
    tokio::time::sleep(std::time::Duration::from_secs(3)).await;
    assert_eq!(s.upstream().await, Vec::<Value>::new());
}

fn state(g: u64, c: Option<u64>, user: u64) -> Value {
    json!({"guild_id": g.to_string(), "channel_id": c.map(|c| c.to_string()),
        "user_id": user.to_string(), "session_id": "s", "self_mute": false,
        "member": {"user": {"id": user.to_string(), "username": "friend",
            "global_name": "Friendly"}}})
}

#[tokio::test(flavor = "multi_thread")]
async fn the_voice_log_lists_who_came_and_went() {
    let (g, c, friend) = (id(), id(), id());
    let mut s = plugin("voice_channel_log")
        .ready(json!({"guilds": [voice_server(g, c, &[])]}))
        .start()
        .await;
    s.gets("READY_SUPPLEMENTAL", json!({"guilds": []})).await;
    s.gets("VOICE_STATE_UPDATE", state(g, Some(c), friend))
        .await;
    s.gets("VOICE_STATE_UPDATE", state(g, None, friend)).await;
    let click = MenuClick::Channel {
        channel_id: c,
        guild_id: Some(g),
    };
    s.click("voice_channel_log", "voice_channel_log", click)
        .await;
    let window = s.windows.last("voice_channel_log");
    assert_eq!(window.matches("Friendly").count(), 2, "{window}");
}
