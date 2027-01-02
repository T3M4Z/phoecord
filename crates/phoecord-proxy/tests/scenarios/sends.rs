//! What the client sends: the plugins that change it on its way to Discord, or keep it here.

use crate::harness::*;
use serde_json::{Value, json};

/// What Discord got for `content` sent with `plugin` on.
async fn sent(setup: Setup, content: &str) -> Value {
    let s = setup.start().await;
    s.says(id(), json!({"content": content})).await["content"].clone()
}

#[tokio::test(flavor = "multi_thread")]
async fn clear_urls_takes_the_tracking_off_a_link() {
    let got = sent(
        plugin("clear_urls"),
        "see https://example.com/a?id=7&utm_source=x&fbclid=y",
    )
    .await;
    assert_eq!(got, "see https://example.com/a?id=7");
}

#[tokio::test(flavor = "multi_thread")]
async fn unindent_strips_the_shared_indentation_of_a_code_block() {
    let got = sent(plugin("unindent"), "```py\n    a\n      b\n```").await;
    assert_eq!(got, "```py\na\n  b\n```");
}

#[tokio::test(flavor = "multi_thread")]
async fn write_uppercase_starts_sentences_with_a_capital() {
    let got = sent(plugin("write_uppercase"), "hello there. how are you").await;
    assert_eq!(got, "Hello there. How are you");
}

#[tokio::test(flavor = "multi_thread")]
async fn text_replace_applies_your_rule_before_the_others() {
    let setup = plugin("text_replace")
        .set("string_rules = [{ find = \"brb\", replace = \"be right back\" }]")
        .and("write_uppercase");
    assert_eq!(sent(setup, "brb").await, "Be right back");
}

#[tokio::test(flavor = "multi_thread")]
async fn silent_typing_keeps_the_typing_to_itself() {
    let s = plugin("silent_typing").start().await;
    let path = format!("/channels/{}/typing", id());
    let (status, _) = s.request("POST", &path, None).await;
    assert!(status < 300, "{status}");
    assert!(s.discord.got("POST", &path).is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn typing_goes_out_with_the_plugin_off() {
    let s = plugin("clear_urls").start().await;
    let path = format!("/channels/{}/typing", id());
    s.request("POST", &path, None).await;
    assert_eq!(s.discord.got("POST", &path).len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn no_track_answers_analytics_here() {
    let s = plugin("no_track").start().await;
    let (status, _) = s
        .request("POST", "/science", Some(json!({"events": []})))
        .await;
    assert!(status < 300, "{status}");
    assert!(s.discord.got("POST", "/science").is_empty());
}

/// FakeNitro for an account without Nitro: two servers, the emoji `crab` in the first.
async fn without_nitro() -> (Scenario, u64, u64, u64) {
    let (home, away) = (id(), id());
    let (here, there, emoji) = (id(), id(), id());
    let mut first = guild(home, "Home", &[channel(home, here, "general")]);
    first["emojis"] = json!([{"id": emoji.to_string(), "name": "crab", "animated": false}]);
    let second = guild(away, "Away", &[channel(away, there, "general")]);
    let s = plugin("fake_nitro")
        .ready(json!({"guilds": [first, second]}))
        .start()
        .await;
    (s, here, there, emoji)
}

#[tokio::test(flavor = "multi_thread")]
async fn fake_nitro_sends_another_servers_emoji_as_a_link() {
    let (s, _, there, emoji) = without_nitro().await;
    let sent = s
        .says(there, json!({"content": format!("<:crab:{emoji}>")}))
        .await;
    let text = sent["content"].as_str().unwrap();
    assert!(
        text.starts_with("[crab](https://cdn.discordapp.com/emojis/"),
        "{text}"
    );
    assert!(text.contains(&emoji.to_string()), "{text}");
}

#[tokio::test(flavor = "multi_thread")]
async fn fake_nitro_leaves_the_servers_own_emoji_as_it_is() {
    let (s, here, _, emoji) = without_nitro().await;
    let body = json!({"content": format!("<:crab:{emoji}>")});
    assert_eq!(s.says(here, body.clone()).await, body);
}
