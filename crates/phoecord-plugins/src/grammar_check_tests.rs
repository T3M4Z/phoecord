use super::*;
use crate::testutil::Rec;

const POST: &str = "POST";

fn finding(at: Range<usize>, replacement: Option<&str>) -> Finding {
    Finding {
        at,
        replacement: replacement.map(str::to_string),
        message: "m".into(),
    }
}

fn ui(p: &GrammarCheck, host: &mut Rec, e: UiEvent<'_>) {
    p.on_event(host, Event::Ui(e));
}

fn draft(p: &GrammarCheck, host: &mut Rec, channel: &str, value: &str) {
    ui(
        p,
        host,
        UiEvent::ModalField {
            modal: DRAFT,
            field: channel,
            value,
        },
    );
}

fn content(host: &Rec) -> &str {
    host.dispatched[0].str_at(&["d", "content"]).unwrap()
}

#[test]
fn the_answers_offsets_are_utf16_and_findings_are_applied_from_the_end() {
    let text = "😀 helo wrld";
    let found = vec![finding(8..12, Some("world")), finding(3..7, Some("hello"))];
    let (fixed, kept) = apply(text, found);
    assert_eq!(fixed, "😀 hello world");
    assert_eq!(kept[0].0, "helo");
    assert_eq!(kept[1].0, "wrld");
}

#[test]
fn code_links_mentions_and_overlaps_are_left_alone() {
    let text = "`teh` <@12> https://a.example/teh :teh_1: teh";
    let at = |needle: &str, from: usize| {
        let i = text[from..].find(needle).unwrap() + from;
        i..i + needle.len()
    };
    let last = text.rfind("teh").unwrap();
    let found = vec![
        finding(at("teh", 0), Some("x")),
        finding(at("12", 0), Some("x")),
        finding(at("example", 0), Some("x")),
        finding(at("teh_1", 0), Some("x")),
        finding(last..last + 3, Some("the")),
        finding(last + 1..last + 3, Some("x")),
        finding(900..905, Some("x")),
    ];
    let (fixed, kept) = apply(text, found);
    assert_eq!(fixed, "`teh` <@12> https://a.example/teh :teh_1: the");
    assert_eq!(kept.len(), 1);
}

#[test]
fn the_body_is_a_form_with_the_language() {
    let b = String::from_utf8(form("a b&c=é", "auto")).unwrap();
    assert_eq!(
        b,
        "text=a%20b%26c%3D%C3%A9&language=auto&preferredVariants=en-US%2Cde-DE%2Cpt-PT"
    );
    assert_eq!(
        String::from_utf8(form("x", "ru-RU")).unwrap(),
        "text=x&language=ru-RU"
    );
}

#[test]
fn the_draft_is_checked_and_answered_only_to_you_with_the_link() {
    let p = GrammarCheck::new();
    let mut host = Rec::default().answer_fetch(
        POST,
        URL,
        200,
        r#"{"matches":[{"offset":0,"length":4,"message":"Spelling",
            "replacements":[{"value":"Hello"}]}]}"#,
    );
    host.channel_guilds.insert(5, 9);
    draft(&p, &mut host, "5", "Helo there");
    let frame = &host.dispatched[0];
    assert_eq!(frame.str_at(&["d", "channel_id"]), Some("5"));
    assert_eq!(frame.str_at(&["d", "guild_id"]), Some("9"));
    assert_eq!(
        frame.at(&["d", "flags"]).and_then(Val::as_i64),
        Some(1 << 6)
    );
    let said = content(&host);
    assert!(said.contains("```\nHello there\n```"), "{said}");
    assert!(said.contains("- `Helo` → `Hello`: Spelling"), "{said}");
    assert!(said.contains("(https://languagetool.org)"), "{said}");
    assert_eq!(host.fetch_calls.len(), 1);
    assert!(host.rest_calls.is_empty());
}

#[test]
fn a_clean_text_is_said_to_be_clean() {
    let p = GrammarCheck::new();
    let mut host = Rec::default().answer_fetch(POST, URL, 200, r#"{"matches":[]}"#);
    draft(&p, &mut host, "5", "Fine.");
    assert!(content(&host).starts_with("No mistakes found."));
}

#[test]
fn a_message_from_the_menu_is_checked_in_its_channel() {
    let p = GrammarCheck::new();
    let mut host = Rec::default()
        .answer(
            "GET",
            "/channels/10/messages?limit=1&around=20",
            200,
            r#"[{"id":"20","content":"hi"}]"#,
        )
        .answer_fetch(POST, URL, 200, r#"{"matches":[]}"#);
    ui(
        &p,
        &mut host,
        UiEvent::MenuAction {
            entry: MENU_CHECK,
            channel_id: 10,
            message_id: 20,
        },
    );
    assert_eq!(host.dispatched[0].str_at(&["d", "channel_id"]), Some("10"));
}

#[test]
fn the_window_checks_what_was_typed_once() {
    let p = GrammarCheck::new();
    let mut host = Rec {
        draws_modals: true,
        ..Rec::default()
    }
    .answer_fetch(POST, URL, 200, r#"{"matches":[]}"#);
    p.on_event(
        &mut host,
        Event::RestRequest {
            method: "POST",
            route: "/channels/5/typing",
            body: None,
        },
    );
    ui(&p, &mut host, UiEvent::ChatBarAction { entry: BUTTON });
    assert_eq!(host.modals[0].id, WINDOW);
    let press = UiEvent::ModalAction {
        modal: WINDOW,
        action: CHECK,
    };
    ui(
        &p,
        &mut host,
        UiEvent::ModalField {
            modal: WINDOW,
            field: FIELD,
            value: "text",
        },
    );
    ui(&p, &mut host, press);
    assert_eq!(host.fetch_calls.len(), 1);
    // An empty field sends no `ModalField`: the old text is not checked again.
    ui(
        &p,
        &mut host,
        UiEvent::ModalAction {
            modal: WINDOW,
            action: CHECK,
        },
    );
    assert_eq!(host.fetch_calls.len(), 1);
}

#[test]
fn nothing_leaves_for_an_empty_or_too_long_text_and_errors_are_said() {
    let p = GrammarCheck::new();
    let mut host = Rec::default();
    draft(&p, &mut host, "5", "  ");
    draft(&p, &mut host, "5", &"a".repeat(MAX_BYTES + 1));
    draft(&p, &mut host, "", "hi");
    assert!(host.fetch_calls.is_empty());
    assert_eq!(host.notes.len(), 3);

    let mut busy = Rec::default().answer_fetch(POST, URL, 429, "{}");
    draft(&p, &mut busy, "5", "hi");
    assert!(busy.notes[0].1.contains("minute"), "{}", busy.notes[0].1);
    let mut down = Rec::default();
    draft(&p, &mut down, "5", "hi");
    assert!(down.notes[0].1.contains("HTTP 404"), "{}", down.notes[0].1);
    assert!(busy.dispatched.is_empty() && down.dispatched.is_empty());
}
