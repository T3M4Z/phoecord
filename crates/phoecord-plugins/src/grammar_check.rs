//! GrammarCheck: check the spelling and grammar of a message before sending it, or of one already
//! in the chat.
//!
//! PhoeCord's own plugin. The "Check Grammar" button at the message box hands over what is in the
//! box (Windows x64, `phoecord_loader::hooks::draft`, as PreviewMessage's button); with an empty
//! box, or where the draft is not read, it opens a window to paste or type the text in. "Check
//! Grammar" in a message's menu checks that message. The text goes to LanguageTool
//! (`api.languagetool.org`, its free public API) only on such a click: the service does not allow
//! automated requests, so nothing is checked or changed on send. The answer is a local message
//! only you see: the text with the first suggestion of every finding applied, the list of
//! findings, and a link to LanguageTool (which its terms ask for). Code, links, mentions and
//! emoji are left as they are.

use crate::commands::local_message;
use crate::preview_message::channel_of;
use phoecord_core::plugin::HostResponse;
use phoecord_core::{
    Event, EventKind, Host, Manifest, MenuEntry, MenuKind, Modal, ModalButton, ModalItem, Plugin,
    UiEvent, Val, Verdict,
};
use std::collections::HashMap;
use std::ops::Range;
use std::sync::Mutex;

pub const PLUGIN_ID: &str = "grammar_check";
/// The chat bar button.
pub const BUTTON: &str = "grammar_check";
/// The message menu entry.
const MENU_CHECK: &str = "check_grammar";
/// The window, its field and buttons.
const WINDOW: &str = "grammar_check";
/// The window that is never drawn: the loader's `ModalField` for it carries the message box's
/// text (`value`) and the channel on screen (`field`, an id; empty when unknown).
pub const DRAFT: &str = "draft";
const FIELD: &str = "message";
const CHECK: &str = "check";
const CLOSE: &str = "close";
/// The setting: a language code (`en-US`, `ru-RU`, ...) or `auto`.
pub const SETTING_LANGUAGE: &str = "language";

const HOST: &str = "api.languagetool.org";
const URL: &str = "https://api.languagetool.org/v2/check";
/// The service's limit of one request.
const MAX_BYTES: usize = 20_000;
/// The findings the answer lists.
const LISTED: usize = 15;
/// The most characters of the answer, so that the list cannot grow past a message.
const MAX_ANSWER: usize = 3800;

/// One thing LanguageTool found. `at` counts UTF-16 units, as the service does.
#[derive(Clone, Debug, PartialEq)]
pub struct Finding {
    pub at: Range<usize>,
    pub replacement: Option<String>,
    pub message: String,
}

/// The findings in the service's answer.
pub fn findings(answer: &Val) -> Vec<Finding> {
    let Some(matches) = answer.get("matches") else {
        return Vec::new();
    };
    matches
        .as_list()
        .iter()
        .filter_map(|m| {
            let at = m
                .get("offset")?
                .as_i64()
                .and_then(|n| usize::try_from(n).ok())?;
            let len = m
                .get("length")?
                .as_i64()
                .and_then(|n| usize::try_from(n).ok())?;
            let replacement = m
                .get("replacements")
                .and_then(|r| r.as_list().first())
                .and_then(|r| r.str_at(&["value"]))
                .map(str::to_string);
            Some(Finding {
                at: at..at.checked_add(len)?,
                replacement,
                message: m.str_at(&["message"]).unwrap_or("").to_string(),
            })
        })
        .collect()
}

/// The byte ranges of `text` that are not prose: code, `<...>` tokens (mentions, emoji,
/// timestamps), links and `:emoji:` names.
fn protected(text: &str) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    let mut at = 0;
    while at < text.len() {
        let rest = &text[at..];
        let len = token(rest);
        if let Some(len) = len {
            out.push(at..at + len);
            at += len;
        } else {
            at += rest.chars().next().map_or(1, char::len_utf8);
        }
    }
    out
}

/// The length of the token that is not prose at the start of `s`.
fn token(s: &str) -> Option<usize> {
    if let Some(r) = s.strip_prefix("```") {
        return Some(r.find("```").map_or(s.len(), |n| n + 6));
    }
    if let Some(r) = s.strip_prefix('`') {
        return r.find('`').map(|n| n + 2);
    }
    if s.starts_with("http://") || s.starts_with("https://") {
        return Some(s.find(char::is_whitespace).unwrap_or(s.len()));
    }
    if let Some(r) = s.strip_prefix('<') {
        let end = r.find('>')?;
        return (!r[..end].contains(char::is_whitespace)).then_some(end + 2);
    }
    if let Some(r) = s.strip_prefix(':') {
        let end = r.find(':')?;
        let name = &r[..end];
        let word = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '~';
        return (!name.is_empty() && name.chars().all(word)).then_some(end + 2);
    }
    None
}

/// What of `found` is about prose, with what stands there, and `text` with their first
/// suggestions applied. Findings that overlap an earlier one or a token are left out.
pub fn apply(text: &str, mut found: Vec<Finding>) -> (String, Vec<(String, Finding)>) {
    let units: Vec<u16> = text.encode_utf16().collect();
    let skip: Vec<Range<usize>> = protected(text)
        .into_iter()
        .map(|r| {
            let start = text[..r.start].encode_utf16().count();
            start..start + text[r].encode_utf16().count()
        })
        .collect();
    found.sort_by_key(|f| f.at.start);
    let mut kept: Vec<(String, Finding)> = Vec::new();
    let mut end = 0;
    for f in found {
        if f.at.start < end
            || f.at.end > units.len()
            || f.at.is_empty()
            || skip
                .iter()
                .any(|s| f.at.start < s.end && s.start < f.at.end)
        {
            continue;
        }
        end = f.at.end;
        let was = String::from_utf16_lossy(&units[f.at.clone()]);
        kept.push((was, f));
    }
    let mut fixed = units;
    for (_, f) in kept.iter().rev() {
        if let Some(r) = &f.replacement {
            fixed.splice(f.at.clone(), r.encode_utf16());
        }
    }
    (String::from_utf16_lossy(&fixed), kept)
}

/// `s` as inline code: without the backticks and line breaks that would end it.
fn code(s: &str) -> String {
    format!("`{}`", s.replace('`', "'").replace('\n', " "))
}

/// The form body of a request.
fn form(text: &str, language: &str) -> Vec<u8> {
    fn put(out: &mut Vec<u8>, key: &str, value: &str) {
        if !out.is_empty() {
            out.push(b'&');
        }
        out.extend_from_slice(key.as_bytes());
        out.push(b'=');
        for b in value.bytes() {
            if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
                out.push(b);
            } else {
                out.extend_from_slice(format!("%{b:02X}").as_bytes());
            }
        }
    }
    let mut out = Vec::new();
    put(&mut out, "text", text);
    put(&mut out, "language", language);
    // Which variant of a language the service detects without one.
    if language == "auto" {
        put(&mut out, "preferredVariants", "en-US,de-DE,pt-PT");
    }
    out
}

fn account(host: &dyn Host) -> u64 {
    host.self_id().unwrap_or(0)
}

#[derive(Default)]
struct State {
    /// The channel last typed in or opened, by account.
    channels: HashMap<u64, u64>,
    /// What the window's field held at the last button press.
    text: String,
}

pub struct GrammarCheck {
    manifest: Manifest,
    state: Mutex<State>,
}

impl GrammarCheck {
    pub fn new() -> GrammarCheck {
        let mut m = Manifest::new(
            PLUGIN_ID,
            "GrammarCheck",
            env!("CARGO_PKG_VERSION"),
            "Checks spelling and grammar with LanguageTool when you ask.",
        );
        m.layers = vec![phoecord_core::Layer::Network, phoecord_core::Layer::Ui];
        m.authors = vec!["PhoeCord".into()];
        m.fetch = vec![HOST.into()];
        m.menu = vec![
            MenuEntry::new(BUTTON, "grammar-check")
                .with_icon("Pencil")
                .in_menu(MenuKind::ChatBar),
            MenuEntry::new(MENU_CHECK, "grammar-check").with_icon("Pencil"),
        ];
        GrammarCheck {
            manifest: m,
            state: Mutex::new(State::default()),
        }
    }

    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn say(host: &mut dyn Host, key: &str, args: &[(&str, &str)]) {
        let title = host.t("grammar-check", &[]);
        let body = host.t(key, args);
        host.notify(&title, &body);
    }

    fn open(&self, host: &mut dyn Host) {
        self.state().text.clear();
        if let Some(channel) = crate::jump_to_top::on_screen() {
            self.state().channels.insert(account(host), channel);
        }
        let title = host.t("grammar-check", &[]);
        let window = Modal::new(WINDOW, title)
            .with(ModalItem::Muted(host.t("grammar-check-hint", &[])))
            .field(FIELD, host.t("grammar-check-field", &[]))
            .button(ModalButton::new(CHECK, host.t("grammar-check", &[])).keep_open())
            .button(ModalButton::new(CLOSE, host.t("grammar-check-close", &[])));
        if host.open_modal(window).is_err() {
            Self::say(host, "grammar-check-no-window", &[]);
        }
    }

    /// Asks the service about `text` and shows what it says in `channel` (none: the account's
    /// last one).
    fn check(&self, host: &mut dyn Host, channel: Option<u64>, text: &str) {
        if text.trim().is_empty() {
            return Self::say(host, "grammar-check-empty", &[]);
        }
        if text.len() > MAX_BYTES {
            return Self::say(host, "grammar-check-too-long", &[]);
        }
        let account = account(host);
        let Some(channel) = channel.or_else(|| self.state().channels.get(&account).copied()) else {
            return Self::say(host, "grammar-check-no-channel", &[]);
        };
        let language = host
            .setting(SETTING_LANGUAGE)
            .and_then(|v| v.as_str().map(str::trim).map(str::to_string))
            .filter(|l| !l.is_empty())
            .unwrap_or_else(|| "auto".into());
        let body = Val::Bin(form(text, &language));
        let answer = host.fetch_with(
            "POST",
            URL,
            &[("content-type", "application/x-www-form-urlencoded")],
            Some(&body),
        );
        let answer = match answer {
            Ok(HostResponse {
                status: 200..=299,
                body: Some(b),
                ..
            }) => b,
            Ok(HostResponse { status: 429, .. }) => {
                return Self::say(host, "grammar-check-too-often", &[]);
            }
            Ok(HostResponse { status, .. }) => {
                let why = format!("HTTP {status}");
                return Self::say(host, "grammar-check-failed", &[("why", &why)]);
            }
            Err(why) => return Self::say(host, "grammar-check-failed", &[("why", &why)]),
        };
        let shown = self.answer(host, text, findings(&answer));
        let mut frame = local_message(channel, &shown);
        if let (Some(d), Some(guild)) = (frame.get_mut("d"), host.channel_guild(channel)) {
            d.set("guild_id", Val::Str(guild.to_string()));
        }
        host.emit_dispatch(frame);
    }

    /// The local message about `text`.
    fn answer(&self, host: &mut dyn Host, text: &str, found: Vec<Finding>) -> String {
        let (fixed, found) = apply(text, found);
        let credit = host.t("grammar-check-by", &[]);
        let credit = format!("{credit} [LanguageTool](https://languagetool.org)");
        if found.is_empty() {
            return format!("{}\n{credit}", host.t("grammar-check-clean", &[]));
        }
        let mut out = String::new();
        if fixed != text {
            out.push_str(&host.t("grammar-check-fixed", &[]));
            // A zero width space keeps the text's own fences from ending the block.
            let block = fixed.replace("```", "`\u{200b}``");
            out.push_str(&format!("\n```\n{block}\n```\n"));
        }
        let count = found.len().to_string();
        out.push_str(&host.t("grammar-check-found", &[("count", &count)]));
        for (was, f) in found.iter().take(LISTED) {
            let line = match &f.replacement {
                Some(r) => format!("\n- {} → {}: {}", code(was), code(r), f.message),
                None => format!("\n- {}: {}", code(was), f.message),
            };
            if out.chars().count() + line.chars().count() > MAX_ANSWER {
                break;
            }
            out.push_str(&line);
        }
        out.push('\n');
        out.push_str(&credit);
        out
    }

    /// The text of message `id` in `channel`.
    fn message_text(host: &mut dyn Host, channel: u64, id: u64) -> Option<String> {
        let route = format!("/channels/{channel}/messages?limit=1&around={id}");
        match host.rest("GET", &route, None).ok()? {
            HostResponse {
                status: 200..=299,
                body: Some(page),
                ..
            } => page
                .as_list()
                .iter()
                .find(|m| m.id_at(&["id"]) == Some(id))
                .and_then(|m| m.str_at(&["content"]))
                .map(str::to_string),
            _ => None,
        }
    }
}

impl Default for GrammarCheck {
    fn default() -> Self {
        Self::new()
    }
}

impl Plugin for GrammarCheck {
    fn manifest(&self) -> &Manifest {
        &self.manifest
    }

    fn wants(&self, event: &EventKind) -> bool {
        match event {
            EventKind::RestRequest { method, route } => channel_of(method, route).is_some(),
            EventKind::Ui { name } => matches!(
                *name,
                "chat_bar_action" | "menu_action" | "modal_field" | "modal_action" | "modal_closed"
            ),
            _ => false,
        }
    }

    fn waits(&self, _host: &mut dyn Host, event: &Event<'_>) -> bool {
        matches!(
            event,
            Event::Ui(UiEvent::MenuAction {
                entry: MENU_CHECK,
                ..
            }) | Event::Ui(UiEvent::ModalField { modal: DRAFT, .. })
                | Event::Ui(UiEvent::ModalAction {
                    modal: WINDOW,
                    action: CHECK
                })
        )
    }

    fn on_event(&self, host: &mut dyn Host, event: Event<'_>) -> Verdict {
        match event {
            Event::RestRequest { method, route, .. } => {
                if let Some(c) = channel_of(method, route) {
                    self.state().channels.insert(account(host), c);
                }
            }
            Event::Ui(UiEvent::ChatBarAction { entry: BUTTON }) => self.open(host),
            Event::Ui(UiEvent::MenuAction {
                entry: MENU_CHECK,
                channel_id,
                message_id,
            }) => match Self::message_text(host, channel_id, message_id) {
                Some(text) => self.check(host, Some(channel_id), &text),
                None => Self::say(host, "grammar-check-no-message", &[]),
            },
            Event::Ui(UiEvent::ModalField {
                modal: DRAFT,
                field: channel,
                value,
            }) => self.check(host, channel.parse().ok(), value),
            Event::Ui(UiEvent::ModalField {
                modal: WINDOW,
                field: FIELD,
                value,
            }) => self.state().text = value.to_string(),
            Event::Ui(UiEvent::ModalAction {
                modal: WINDOW,
                action,
            }) => {
                // Taken: a field left empty sends no `ModalField`, so the last text must go.
                let text = std::mem::take(&mut self.state().text);
                if action == CHECK {
                    self.check(host, None, &text);
                }
            }
            Event::Ui(UiEvent::ModalClosed { modal: WINDOW, .. }) => self.state().text.clear(),
            _ => {}
        }
        Verdict::Pass
    }
}

#[cfg(test)]
#[path = "grammar_check_tests.rs"]
mod tests;
