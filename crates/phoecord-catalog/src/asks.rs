//! How a package's asks read in a confirm dialog, shared by the installer window's Plugins tab and
//! the PhoeCord settings tab in Phoenix (2.3.3), so the two never disagree.

use crate::store::Asks;
use phoecord_core::HidePart;
use phoecord_core::plugin::fetch_host_matches;

/// Rights that act as the user on Discord: the dialogs mark them as a warning.
pub const STRONG_RIGHTS: &[&str] = &["rest", "emit_send"];

/// Whether right `name` acts as the user.
pub fn is_strong(name: &str) -> bool {
    STRONG_RIGHTS.contains(&name)
}

/// The string key for right `name` (`emit_send` → `gui-right-emit-send`).
pub fn right_key(name: &str) -> String {
    format!("gui-right-{}", name.replace('_', "-"))
}

/// The string key for a part a package hides (`hide` in `plugin.toml`). The string takes
/// `{ $name }`, which only the one for a part this PhoeCord does not know shows.
pub fn hide_key(name: &str) -> String {
    match HidePart::from_name(name) {
        Some(part) => format!("gui-hide-{}", part.name()),
        None => "gui-hide-unknown".into(),
    }
}

/// `text` without control characters and the ones that reorder or hide text. What a list or a
/// package says about itself is shown through this: a terminal would act on an escape sequence.
pub fn plain(text: &str) -> String {
    text.chars()
        .filter(|c| {
            !c.is_control()
                && !matches!(c, '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' | '\u{FEFF}')
        })
        .collect()
}

/// What `new` asks for that `old` did not: an update with any of it is not installed without the
/// user's yes. An event is old when the same pattern was there, or one for its whole kind; a host
/// when it, or a `*.` pattern over it, was there; a part it hides when it did before.
pub fn added(old: &Asks, new: &Asks) -> Asks {
    let whole_kind = |e: &str| {
        let kind = e.split(':').next().unwrap_or(e);
        old.events
            .iter()
            .any(|o| o == kind || o.strip_suffix(":*") == Some(kind))
    };
    let host = |h: &str| h.trim().to_ascii_lowercase();
    let old_hosts: Vec<String> = old.fetch.iter().map(|h| host(h)).collect();
    Asks {
        events: new
            .events
            .iter()
            .filter(|e| !old.events.contains(e) && !whole_kind(e))
            .cloned()
            .collect(),
        rights: new
            .rights
            .iter()
            .filter(|r| !old.rights.contains(r))
            .cloned()
            .collect(),
        fetch: new
            .fetch
            .iter()
            .filter(|h| {
                let h = host(h);
                !old_hosts.contains(&h)
                    && (h.starts_with("*.") || !old_hosts.iter().any(|o| fetch_host_matches(o, &h)))
            })
            .cloned()
            .collect(),
        hide: new
            .hide
            .iter()
            .filter(|p| !old.hide.contains(p))
            .cloned()
            .collect(),
    }
}

/// One event a package reads, in words: `rest_request:POST /channels/*/messages` →
/// "Requests your Discord sends: POST /channels/*/messages". `t` translates a `gui-*` key.
pub fn event_text(event: &str, t: impl Fn(&str) -> String) -> String {
    let (kind, detail) = event.split_once(':').unwrap_or((event, ""));
    let key = match kind {
        "rest_request" => "gui-event-rest-request",
        "rest_response" => "gui-event-rest-response",
        "dispatch" => "gui-event-dispatch",
        "send" => "gui-event-send",
        _ => "",
    };
    let what = if key.is_empty() {
        kind.to_string()
    } else {
        t(key)
    };
    let which = if detail.is_empty() || detail == "*" {
        t("gui-event-all")
    } else {
        detail.to_string()
    };
    format!("{what}: {which}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn events_and_rights_read_as_words() {
        let t = |k: &str| format!("<{k}>");
        assert_eq!(
            event_text("dispatch:MESSAGE_CREATE", t),
            "<gui-event-dispatch>: MESSAGE_CREATE"
        );
        assert_eq!(
            event_text("rest_request:*", t),
            "<gui-event-rest-request>: <gui-event-all>"
        );
        assert_eq!(event_text("ui", t), "ui: <gui-event-all>");
        assert_eq!(right_key("emit_send"), "gui-right-emit-send");
        assert!(is_strong("rest") && is_strong("emit_send") && !is_strong("kv"));
        assert_eq!(hide_key("gift"), "gui-hide-gift");
        assert_eq!(hide_key("wardrobe"), "gui-hide-unknown");
    }

    #[test]
    fn an_update_that_hides_more_is_new_and_one_that_hides_less_is_not() {
        let hides = |parts: &[&str]| Asks {
            hide: parts.iter().map(ToString::to_string).collect(),
            ..Asks::default()
        };
        let old = hides(&["gift", "gif"]);
        assert!(added(&old, &hides(&["gif"])).is_empty());
        assert_eq!(
            added(&old, &hides(&["gif", "apps", "wardrobe"])).hide,
            ["apps", "wardrobe"]
        );
        assert_eq!(added(&Asks::default(), &old).hide, ["gift", "gif"]);
    }

    #[test]
    fn only_what_the_old_version_did_not_ask_counts_as_new() {
        let asks = |events: &[&str], rights: &[&str], fetch: &[&str]| {
            let own = |v: &[&str]| v.iter().map(ToString::to_string).collect();
            Asks {
                events: own(events),
                rights: own(rights),
                fetch: own(fetch),
                hide: Vec::new(),
            }
        };
        let old = asks(
            &["dispatch:MESSAGE_CREATE", "send"],
            &["kv"],
            &["a.example.com", "*.cdn.net"],
        );
        let quiet = asks(
            &["dispatch:MESSAGE_CREATE", "send:3"],
            &["kv"],
            &["A.example.com", "x.cdn.net", "*.cdn.net"],
        );
        assert!(added(&old, &quiet).is_empty());
        let more = asks(
            &["dispatch:*", "rest_request:*"],
            &["kv", "rest"],
            &["b.example.com", "*.example.com", "a.b.cdn.net"],
        );
        let new = added(&old, &more);
        assert_eq!(new.events, ["dispatch:*", "rest_request:*"]);
        assert_eq!(new.rights, ["rest"]);
        assert_eq!(new.fetch, ["b.example.com", "*.example.com", "a.b.cdn.net"]);
    }

    #[test]
    fn shown_text_keeps_no_control_or_reordering_characters() {
        assert_eq!(plain("a\u{1b}[31mb\u{202e}c\nd Привет"), "a[31mbcd Привет");
    }
}
