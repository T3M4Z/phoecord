//! USRBG's "PhoeCord banner" page: set or remove your banner and profile background from inside
//! the client. The picture goes to PhoeCord's bot in a direct message from the user's own account
//! ([`BOT`]), which is how the bot knows who sent it: Discord itself names the author, and no id
//! the client says is trusted. The bot puts it in the same review queue as the panel in
//! `#banners`; nothing is shown before the team says yes. Nothing is sent but by a click on the
//! page, and only the one file the user picked in the system's dialog.

use crate::late::Alarm;
use crate::outside::{self, Pick, Toast, ToastKind};
use phoecord_core::plugin::{FilePart, HostResponse};
use phoecord_core::{ButtonTone, Host, Modal, ModalButton, ModalItem, Val};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// The sidebar page's entry and the window's id.
pub const PAGE: &str = "banner";
/// The i18n key of the page's name.
pub const PAGE_LABEL: &str = "usrbg-page";
/// The timer that collects the picked file.
pub const PICK_TAG: &str = "usrbg_pick";
/// PhoeCord's bot on our Discord server.
pub const BOT: &str = "1575717983341248562";
/// The most bytes of one picture: what the bot takes.
pub const MAX_BYTES: u64 = 10_000_000;
/// How often the timer looks for the picked file.
const POLL_MS: u64 = 500;
/// How long the dialog may stay open, in looks (10 minutes).
const MOST_POLLS: u32 = 1200;

const SET_BANNER: &str = "set_banner";
const SET_BACKGROUND: &str = "set_background";
const REMOVE_BANNER: &str = "remove_banner";
const REMOVE_BACKGROUND: &str = "remove_background";

/// What the bot reads in the message (its `src/banners.ts`): `[PhoeCord] <set|remove> <banner|background>`.
fn marker(verb: &str, what: &str) -> String {
    format!("[PhoeCord] {verb} {what}")
}

/// The extension of the picture `data` is, by its first bytes.
fn kind_of(data: &[u8]) -> Option<&'static str> {
    if data.starts_with(&[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]) {
        Some("png")
    } else if data.starts_with(&[0xff, 0xd8]) {
        Some("jpg")
    } else if data.starts_with(b"GIF87a") || data.starts_with(b"GIF89a") {
        Some("gif")
    } else {
        None
    }
}

struct Waiting {
    what: &'static str,
    picked: Arc<Mutex<Option<Pick>>>,
    polls: u32,
    timer: Alarm,
}

#[derive(Default)]
pub struct Sender(Mutex<Option<Waiting>>);

fn say(host: &mut dyn Host, kind: ToastKind, key: &str, args: &[(&str, &str)]) {
    let toast = Toast {
        kind,
        text: host.t(key, args),
        title: host.t(PAGE_LABEL, &[]),
    };
    outside::toast_or_notify(host, &toast);
}

fn tell(host: &mut dyn Host, key: &str, args: &[(&str, &str)]) {
    say(host, ToastKind::Critical, key, args);
}

/// The page as it is drawn.
fn page(host: &dyn Host) -> Modal {
    let mut page = Modal::new(PAGE, host.t(PAGE_LABEL, &[]))
        .with(ModalItem::Text(host.t("usrbg-page-about", &[])))
        .with(ModalItem::Text(host.t("usrbg-page-how", &[])))
        .with(ModalItem::Muted(host.t("usrbg-page-join", &[])));
    for (id, key, tone) in [
        (SET_BANNER, "usrbg-button-set-banner", ButtonTone::Primary),
        (
            SET_BACKGROUND,
            "usrbg-button-set-background",
            ButtonTone::Primary,
        ),
        (
            REMOVE_BANNER,
            "usrbg-button-remove-banner",
            ButtonTone::Plain,
        ),
        (
            REMOVE_BACKGROUND,
            "usrbg-button-remove-background",
            ButtonTone::Plain,
        ),
    ] {
        page = page.button(
            ModalButton::new(id, host.t(key, &[]))
                .tone(tone)
                .keep_open(),
        );
    }
    page
}

/// Sends `content` (with `file`) to the bot in a direct message from the signed-in account.
fn send(host: &mut dyn Host, content: String, file: Option<FilePart>) -> Result<(), SendError> {
    let mut body = Val::map();
    body.set("recipient_id", Val::Str(BOT.into()));
    let opened = host
        .rest("POST", "/users/@me/channels", Some(&body))
        .map_err(SendError::NoDm)?;
    let channel = opened
        .body
        .as_ref()
        .filter(|_| (200..300).contains(&opened.status))
        .and_then(|b| b.id_at(&["id"]))
        .ok_or_else(|| SendError::NoDm(format!("HTTP {}", opened.status)))?;
    let mut message = Val::map();
    message.set("content", Val::Str(content));
    let route = format!("/channels/{channel}/messages");
    let answer = match file {
        Some(file) => host.rest_files("POST", &route, Some(&message), &[file]),
        None => host.rest("POST", &route, Some(&message)),
    };
    match answer {
        Ok(HostResponse {
            status: 200..=299, ..
        }) => Ok(()),
        // Discord's refusal to message someone (no common server, or DMs closed).
        Ok(HostResponse { status: 403, .. }) => Err(SendError::NoDm("HTTP 403".into())),
        Ok(answer) => Err(SendError::Failed(format!("HTTP {}", answer.status))),
        Err(why) => Err(SendError::Failed(why)),
    }
}

enum SendError {
    NoDm(String),
    Failed(String),
}

fn report(host: &mut dyn Host, sent: Result<(), SendError>, done: &str) {
    match sent {
        Ok(()) => say(host, ToastKind::Success, done, &[]),
        Err(SendError::NoDm(why)) => tell(host, "usrbg-no-dm", &[("why", &why)]),
        Err(SendError::Failed(why)) => tell(host, "usrbg-failed", &[("why", &why)]),
    }
}

impl Sender {
    fn waiting(&self) -> MutexGuard<'_, Option<Waiting>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The sidebar page was opened.
    pub fn open(&self, host: &mut dyn Host) {
        let page = page(host);
        if let Err(e) = host.open_modal(page) {
            host.log(&format!("usrbg: the banner page: {e}"));
        }
    }

    /// A button of the page.
    pub fn press(&self, host: &mut dyn Host, action: &str) {
        match action {
            SET_BANNER => self.pick(host, "banner"),
            SET_BACKGROUND => self.pick(host, "background"),
            REMOVE_BANNER => {
                let sent = send(host, marker("remove", "banner"), None);
                report(host, sent, "usrbg-remove-asked");
            }
            REMOVE_BACKGROUND => {
                let sent = send(host, marker("remove", "background"), None);
                report(host, sent, "usrbg-remove-asked");
            }
            _ => {}
        }
    }

    fn pick(&self, host: &mut dyn Host, what: &'static str) {
        if self.waiting().as_ref().is_some_and(|w| w.timer.is_set()) {
            tell(host, "usrbg-busy", &[]);
            return;
        }
        let picked = Arc::new(Mutex::new(None));
        let slot = picked.clone();
        let title = host.t("usrbg-dialog", &[]);
        let shown = outside::pick(
            &title,
            MAX_BYTES,
            Box::new(move |pick| {
                *slot.lock().unwrap_or_else(PoisonError::into_inner) = Some(pick);
            }),
        );
        if !shown || host.schedule(POLL_MS, PICK_TAG).is_err() {
            tell(host, "usrbg-no-dialog", &[]);
            return;
        }
        let mut timer = Alarm::default();
        timer.set(POLL_MS);
        *self.waiting() = Some(Waiting {
            what,
            picked,
            polls: 0,
            timer,
        });
    }

    /// The timer: the picked file is sent, or the timer looks again later.
    pub fn look(&self, host: &mut dyn Host) {
        let Some(mut waiting) = self.waiting().take() else {
            return;
        };
        let pick = waiting
            .picked
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        match pick {
            None => {
                waiting.polls += 1;
                if waiting.polls < MOST_POLLS && host.schedule(POLL_MS, PICK_TAG).is_ok() {
                    waiting.timer.set(POLL_MS);
                    *self.waiting() = Some(waiting);
                }
            }
            Some(pick) => picked(host, waiting.what, pick),
        }
    }
}

/// What the dialog gave for `what`.
fn picked(host: &mut dyn Host, what: &str, pick: Pick) {
    let mb = (MAX_BYTES / 1_000_000).to_string();
    let (name, data) = match pick {
        Pick::Cancelled => return,
        Pick::TooLarge { name } => {
            return tell(host, "usrbg-too-large", &[("name", &name), ("mb", &mb)]);
        }
        Pick::TooLargeTogether => {
            return tell(host, "usrbg-too-large", &[("name", ""), ("mb", &mb)]);
        }
        Pick::Unreadable { name } => return tell(host, "usrbg-unreadable", &[("name", &name)]),
        // One picture at a time: the first of those picked.
        Pick::Files(files) => match files.into_iter().next() {
            Some(file) => file,
            None => return,
        },
    };
    let Some(ext) = kind_of(&data) else {
        return tell(host, "usrbg-not-picture", &[("name", &name)]);
    };
    say(host, ToastKind::Wait, "usrbg-sending", &[]);
    let file = FilePart {
        // The file's own name stays on this computer.
        filename: format!("{what}.{ext}"),
        content_type: format!("image/{}", if ext == "jpg" { "jpeg" } else { ext }),
        data,
    };
    let sent = send(host, marker("set", what), Some(file));
    report(host, sent, "usrbg-sent");
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::{Rec, j};

    const PNG: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];

    fn host() -> Rec {
        let mut h = Rec::default();
        let mut dm = HostResponse::new(200);
        dm.body = Some(j(r#"{"id":"42"}"#));
        h.rest_answers.insert("POST /users/@me/channels".into(), dm);
        h.rest_answers
            .insert("POST /channels/42/messages".into(), HostResponse::new(200));
        h
    }

    #[test]
    fn a_picture_goes_to_the_bot_in_a_dm_under_a_plain_name() {
        let mut h = host();
        picked(
            &mut h,
            "background",
            Pick::Files(vec![("my cat.jpeg".into(), PNG.to_vec())]),
        );
        assert_eq!(h.uploads.len(), 1);
        let (route, payload, files) = &h.uploads[0];
        assert_eq!(route, "POST /channels/42/messages");
        assert_eq!(
            payload.as_ref().unwrap().str_at(&["content"]),
            Some("[PhoeCord] set background")
        );
        assert_eq!(files[0].filename, "background.png");
        assert_eq!(files[0].content_type, "image/png");
    }

    #[test]
    fn what_is_no_picture_is_not_sent() {
        let mut h = host();
        picked(
            &mut h,
            "banner",
            Pick::Files(vec![("a.png".into(), b"hello".to_vec())]),
        );
        picked(&mut h, "banner", Pick::Cancelled);
        assert!(h.uploads.is_empty());
    }

    #[test]
    fn the_page_has_its_four_buttons_and_opening_it_sends_nothing() {
        let h = host();
        let p = page(&h);
        assert_eq!(p.buttons.len(), 4);
        assert!(p.buttons.iter().all(|b| b.keep_open));
        assert!(p.check().is_ok());
        assert!(h.uploads.is_empty());
    }

    #[test]
    fn kinds_are_told_by_the_first_bytes() {
        assert_eq!(kind_of(&[0xff, 0xd8, 0xff]), Some("jpg"));
        assert_eq!(kind_of(b"GIF89a.."), Some("gif"));
        assert_eq!(kind_of(b"RIFF"), None);
    }
}
