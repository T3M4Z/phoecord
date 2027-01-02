//! MuteMassMentions, KeywordNotify, RelationshipNotifier and NoReplyMention.

use crate::harness::*;
use phoecord_transport::menu::MenuClick;
use serde_json::{Value, json};

/// A message that pings everyone, a role and `me` by name.
fn loud(guild: u64, channel: u64, me: u64, content: &str) -> Value {
    with(
        guild_message(guild, channel, id(), id(), content),
        json!({
            "mention_everyone": true,
            "mention_roles": [id().to_string()],
            "mentions": [{"id": me.to_string(), "username": "me"}],
        }),
    )
}

#[track_caller]
fn assert_muted(m: &Value) {
    assert_eq!(m["mention_everyone"], false, "{m}");
    assert_eq!(m["mention_roles"], json!([]), "{m}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_new_message_stops_pinging_everyone_and_roles() {
    let mut s = plugin("mute_mass_mentions").start().await;
    let (g, c) = (id(), id());
    let sent = loud(g, c, s.me, "@everyone look, <@1>");
    let got = s.gets("MESSAGE_CREATE", sent.clone()).await;
    assert_muted(&got);
    assert_eq!(got["content"], sent["content"], "the text stays");
    assert_eq!(got["mentions"], sent["mentions"], "a ping by name stays");
}

#[tokio::test(flavor = "multi_thread")]
async fn here_keeps_pinging_when_only_everyone_is_muted() {
    let mut s = plugin("mute_mass_mentions")
        .set("here = false")
        .start()
        .await;
    let (g, c) = (id(), id());
    let got = s
        .gets("MESSAGE_CREATE", loud(g, c, s.me, "@here now"))
        .await;
    assert_eq!(got["mention_everyone"], true);
    let got = s
        .gets("MESSAGE_CREATE", loud(g, c, s.me, "@everyone"))
        .await;
    assert_eq!(got["mention_everyone"], false);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_excepted_server_still_pings() {
    let (g, c) = (id(), id());
    let mut s = plugin("mute_mass_mentions")
        .set(format!("exceptServers = [\"{g}\"]"))
        .start()
        .await;
    let sent = loud(g, c, s.me, "@everyone");
    assert_eq!(s.gets("MESSAGE_CREATE", sent.clone()).await, sent);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_direct_message_is_left_alone() {
    let mut s = plugin("mute_mass_mentions").start().await;
    let sent = with(
        message(id(), id(), id(), "@everyone"),
        json!({"mention_everyone": true}),
    );
    assert_eq!(s.gets("MESSAGE_CREATE", sent.clone()).await, sent);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_edit_does_not_ping_either() {
    let mut s = plugin("mute_mass_mentions").start().await;
    let (g, c) = (id(), id());
    let got = s
        .gets("MESSAGE_UPDATE", loud(g, c, s.me, "@everyone edited"))
        .await;
    assert_muted(&got);
}

#[tokio::test(flavor = "multi_thread")]
async fn loaded_history_has_no_mass_mentions() {
    let (g, c) = (id(), id());
    let mut s = plugin("mute_mass_mentions")
        .ready(json!({"guilds": [guild(g, "Server", &[channel(g, c, "general")])]}))
        .start()
        .await;
    // As Discord's REST sends it: a page has no `guild_id`.
    let mut old = loud(g, c, s.me, "@everyone old");
    old.as_object_mut().unwrap().remove("guild_id");
    s.discord.keep(c, &[old]);
    s.drain().await;
    assert_muted(&s.history(c, "limit=50").await[0]);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_server_menu_lets_a_server_ping_again() {
    let (g, c) = (id(), id());
    let mut s = plugin("mute_mass_mentions").start().await;
    let server = MenuClick::Server { guild_id: g };
    s.click("mute_mass_mentions", "mute_mass_mentions_server", server)
        .await;
    let sent = loud(g, c, s.me, "@everyone");
    assert_eq!(s.gets("MESSAGE_CREATE", sent.clone()).await, sent);
    let saved = std::fs::read_to_string(s.dir.join("config.toml")).unwrap();
    assert!(saved.contains(&g.to_string()), "{saved}");
    // And a second click mutes it again.
    s.click("mute_mass_mentions", "mute_mass_mentions_server", server)
        .await;
    assert_muted(
        &s.gets("MESSAGE_CREATE", loud(g, c, s.me, "@everyone"))
            .await,
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn with_the_plugin_off_mentions_pass_untouched() {
    let mut s = plugin("keyword_notify").start().await;
    let (g, c) = (id(), id());
    let sent = loud(g, c, s.me, "@everyone");
    assert_eq!(s.gets("MESSAGE_CREATE", sent.clone()).await, sent);
}

/// KeywordNotify watching `g`, which it has seen with the channel `c`.
async fn watching(g: u64, c: u64) -> Scenario {
    plugin("keyword_notify")
        .set(format!("keywords = [\"rust\"]\nservers = [\"{g}\"]"))
        .ready(json!({"guilds": [guild(g, "Crab Cove", &[channel(g, c, "general")])]}))
        .start()
        .await
}

#[tokio::test(flavor = "multi_thread")]
async fn a_keyword_notifies_with_a_link_to_the_message() {
    let (g, c, m) = (id(), id(), id());
    let mut s = watching(g, c).await;
    let sent = guild_message(g, c, m, id(), "who writes Rust here?");
    assert_eq!(s.gets("MESSAGE_CREATE", sent.clone()).await, sent);
    let (title, body, _) = s.note().await;
    assert!(
        title.contains("Rust") && title.contains("Crab Cove"),
        "{title}"
    );
    assert!(body.contains("who writes Rust here?"), "{body}");
}

#[tokio::test(flavor = "multi_thread")]
async fn own_bot_and_unwatched_messages_do_not_notify() {
    let (g, c) = (id(), id());
    let mut s = watching(g, c).await;
    let mine = guild_message(g, c, id(), s.me, "rust");
    s.gets("MESSAGE_CREATE", mine).await;
    let bot = with(
        guild_message(g, c, id(), id(), "rust"),
        json!({"author": {"id": id().to_string(), "username": "b", "bot": true}}),
    );
    s.gets("MESSAGE_CREATE", bot).await;
    let elsewhere = guild_message(id(), id(), id(), id(), "rust");
    s.gets("MESSAGE_CREATE", elsewhere).await;
    let part = guild_message(g, c, id(), id(), "trusty");
    s.gets("MESSAGE_CREATE", part).await;
    assert_eq!(s.notes(), vec![]);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_keywords_command_lists_the_matches_to_you_alone() {
    let (g, c, m) = (id(), id(), id());
    let mut s = watching(g, c).await;
    s.gets("MESSAGE_CREATE", guild_message(g, c, m, id(), "rust!"))
        .await;
    s.command("keywords", &[], (g, c)).await;
    let answer = s
        .frame(|f| f["t"] == "MESSAGE_CREATE" && f["d"].to_string().contains(&m.to_string()))
        .await;
    assert_eq!(answer["d"]["channel_id"], c.to_string());
    assert_eq!(answer["d"]["flags"].as_u64().unwrap() & 64, 64, "only you");
    assert!(
        s.discord.got("POST", "/interactions").is_empty(),
        "kept here"
    );
}

/// RelationshipNotifier signed in with one friend, one server and one group.
async fn with_friends(friend: u64, server: u64, group: u64) -> Scenario {
    let me_in_group = json!({"id": friend.to_string(), "username": "pal", "global_name": "Pal"});
    plugin("relationship_notifier")
        .ready(json!({
            "relationships": [{"id": friend.to_string(), "type": 1, "user": me_in_group}],
            "guilds": [guild(server, "Old Town", &[])],
            "private_channels": [{"id": group.to_string(), "type": 3, "name": "Trio",
                "recipients": []}],
        }))
        .start()
        .await
}

#[tokio::test(flavor = "multi_thread")]
async fn being_unfriended_notifies() {
    let (f, g, gr) = (id(), id(), id());
    let mut s = with_friends(f, g, gr).await;
    s.gets(
        "RELATIONSHIP_REMOVE",
        json!({"id": f.to_string(), "type": 1}),
    )
    .await;
    assert!(s.note().await.1.contains("Pal"));
}

#[tokio::test(flavor = "multi_thread")]
async fn removing_a_friend_yourself_is_silent() {
    let (f, g, gr) = (id(), id(), id());
    let mut s = with_friends(f, g, gr).await;
    let path = format!("/users/@me/relationships/{f}");
    s.request("DELETE", &path, None).await;
    s.gets(
        "RELATIONSHIP_REMOVE",
        json!({"id": f.to_string(), "type": 1}),
    )
    .await;
    assert_eq!(s.notes(), vec![]);
    assert_eq!(s.discord.got("DELETE", &path).len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn being_removed_from_a_server_notifies() {
    let (f, g, gr) = (id(), id(), id());
    let mut s = with_friends(f, g, gr).await;
    s.gets("GUILD_DELETE", json!({"id": g.to_string()})).await;
    assert!(s.note().await.1.contains("Old Town"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_server_outage_is_not_a_removal() {
    let (f, g, gr) = (id(), id(), id());
    let mut s = with_friends(f, g, gr).await;
    s.gets(
        "GUILD_DELETE",
        json!({"id": g.to_string(), "unavailable": true}),
    )
    .await;
    assert_eq!(s.notes(), vec![]);
}

#[tokio::test(flavor = "multi_thread")]
async fn being_removed_from_a_group_notifies() {
    let (f, g, gr) = (id(), id(), id());
    let mut s = with_friends(f, g, gr).await;
    let gone = json!({"channel_id": gr.to_string(), "user": {"id": s.me.to_string()}});
    s.gets("CHANNEL_RECIPIENT_REMOVE", gone).await;
    assert!(s.note().await.1.contains("Trio"));
}

/// The client has seen `target` by `author`, then answers it: what Discord got.
async fn reply(settings: &str, author: u64) -> Value {
    let (g, c, target) = (id(), id(), id());
    let mut s = plugin("no_reply_mention").set(settings).start().await;
    s.gets("MESSAGE_CREATE", guild_message(g, c, target, author, "hi"))
        .await;
    let reference = json!({"channel_id": c.to_string(), "message_id": target.to_string()});
    s.says(
        c,
        json!({"content": "hello", "message_reference": reference}),
    )
    .await
}

#[tokio::test(flavor = "multi_thread")]
async fn a_reply_does_not_ping() {
    let sent = reply("", id()).await;
    assert_eq!(sent["allowed_mentions"]["replied_user"], false, "{sent}");
    assert_eq!(
        sent["allowed_mentions"]["parse"],
        json!(["users", "roles", "everyone"]),
        "the message's own mentions still ping"
    );
    assert_eq!(sent["content"], "hello");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_reply_to_a_listed_person_still_pings() {
    let author = id();
    let sent = reply(&format!("user_list = \"{author}\""), author).await;
    assert_eq!(sent.get("allowed_mentions"), None, "{sent}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_message_that_answers_nothing_is_sent_as_typed() {
    let s = plugin("no_reply_mention").start().await;
    let body = json!({"content": "hello", "nonce": "1"});
    assert_eq!(s.says(id(), body.clone()).await, body);
}
