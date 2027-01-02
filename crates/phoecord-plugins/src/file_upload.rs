//! FileUpload: a file too large for Discord goes to a file host, and its link into the message box.
//!
//! PhoeCord's own plugin. A click on its chat bar button opens the system's dialog for one file
//! (`outside::pick_path`: only its name, path and size are read here). Then a window asks before
//! anything leaves the PC: which file, how large, which host, that anyone with the link can open
//! it and how long the host keeps it. Only "Upload" sends it; closing the window sends nothing.
//! With `askEachTime` off (the user's explicit "always") it goes at once. The file is streamed
//! from disk by the process that runs the plugins (`outside::upload`, the loader's `file_host`),
//! never with Discord's credentials, and only to the hosts of [`HOSTS`]. The link the host answers
//! goes into the message box (`outside::paste`), so the user still sends it; where that cannot be
//! done it goes to the clipboard, else into a notification.
//!
//! The hosts need no account and are run by the same people: Litterbox keeps a file for 1, 12, 24
//! or 72 hours (`keep`), up to 1 GB; Catbox keeps it until its operators remove it, up to 200 MB.
//! Neither encrypts the files.
//!
//! Off by default. Desktop only, where the loader sets the dialog and the uploader.

use crate::late::Alarm;
use crate::outside::{self, PickedPath, Toast, ToastKind, Upload};
use phoecord_core::plugin::TIMER_EVENT;
use phoecord_core::{
    Event, EventKind, Host, Manifest, MenuEntry, MenuKind, Modal, ModalButton, ModalItem, Plugin,
    UiEvent, Val, Verdict,
};
use std::sync::{Arc, Mutex, PoisonError};

pub const PLUGIN_ID: &str = "file_upload";
/// The chat bar button.
pub const BUTTON: &str = "file_upload";
/// The window that asks before an upload, and its buttons.
pub const WINDOW: &str = "file_upload";
pub const YES: &str = "upload";
pub const NO: &str = "cancel";
/// The timer that looks for the picked file and the host's answer.
pub const TIMER_TAG: &str = "file_upload_wait";
const POLL_MS: u64 = 500;
/// How long the dialog may stay open, in looks (10 minutes).
const MOST_PICK_POLLS: u32 = 1200;
/// How long an upload is waited for, in looks (31 minutes: the uploader gives up after 30).
const MOST_UPLOAD_POLLS: u32 = 3720;

/// The setting: which host.
pub const SETTING_HOST: &str = "host";
/// The setting: how long Litterbox keeps a file.
pub const SETTING_KEEP: &str = "keep";
/// The setting: ask before each upload (off is the user's "always upload").
pub const SETTING_ASK: &str = "askEachTime";
/// Litterbox's choices of `time`, the first the default.
pub const KEEPS: [&str; 4] = ["24h", "1h", "12h", "72h"];

/// A file host that takes files without an account.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FileHost {
    /// The value of [`SETTING_HOST`].
    pub id: &'static str,
    pub name: &'static str,
    /// Where the form goes.
    pub url: &'static str,
    /// The form's part with the file.
    pub field: &'static str,
    /// The largest file it takes, in bytes.
    pub max: u64,
    /// What each link it answers starts with.
    pub links: &'static str,
    /// Whether it keeps files only for [`SETTING_KEEP`].
    pub expires: bool,
}

/// The hosts, the first the default.
pub const HOSTS: [FileHost; 2] = [
    FileHost {
        id: "litterbox",
        name: "Litterbox",
        url: "https://litterbox.catbox.moe/resources/internals/api.php",
        field: "fileToUpload",
        max: 1_000_000_000,
        links: "https://litter.catbox.moe/",
        expires: true,
    },
    FileHost {
        id: "catbox",
        name: "Catbox",
        url: "https://catbox.moe/user/api.php",
        field: "fileToUpload",
        max: 200_000_000,
        links: "https://files.catbox.moe/",
        expires: false,
    },
];

/// The largest file of any host: what the uploader sends at most.
pub const MOST_BYTES: u64 = 1_000_000_000;

/// Whether `url` is where one of [`HOSTS`] takes files: the uploader sends nowhere else.
pub fn is_upload_url(url: &str) -> bool {
    HOSTS.iter().any(|h| h.url == url)
}

/// The host a setting names; the default for anything else.
pub fn host_of(setting: Option<&str>) -> FileHost {
    HOSTS
        .iter()
        .find(|h| Some(h.id) == setting)
        .copied()
        .unwrap_or(HOSTS[0])
}

/// The keep time a setting names; the default for anything else.
pub fn keep_of(setting: Option<&str>) -> &'static str {
    KEEPS
        .iter()
        .find(|k| Some(**k) == setting)
        .copied()
        .unwrap_or(KEEPS[0])
}

/// What is sent for the file at `path`, called `name`, to `host`.
pub fn form(host: FileHost, keep: &str, path: &str, name: &str) -> Upload {
    let mut fields = vec![("reqtype".to_owned(), "fileupload".to_owned())];
    if host.expires {
        fields.push(("time".to_owned(), keep.to_owned()));
    }
    Upload {
        url: host.url.to_owned(),
        fields,
        field: host.field.to_owned(),
        path: path.to_owned(),
        name: name.to_owned(),
    }
}

/// The link in a host's answer: a success whose text is one link of the host.
pub fn link_of(host: FileHost, status: u16, text: &str) -> Option<String> {
    let link = text.trim();
    ((200..300).contains(&status)
        && link.starts_with(host.links)
        && link.len() > host.links.len()
        && !link.chars().any(|c| c.is_whitespace() || c.is_control()))
    .then(|| link.to_owned())
}

/// `bytes` for people: `1.5 MB`, `730 KB`.
pub fn size_text(bytes: u64) -> String {
    const UNITS: [(&str, u64); 3] = [("GB", 1_000_000_000), ("MB", 1_000_000), ("KB", 1_000)];
    for (unit, size) in UNITS {
        if bytes >= size {
            let n = bytes as f64 / size as f64;
            return if n < 10.0 {
                format!("{n:.1} {unit}")
            } else {
                format!("{n:.0} {unit}")
            };
        }
    }
    format!("{bytes} B")
}

/// A file picked, waiting for the user's yes.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Picked {
    name: String,
    path: String,
    size: u64,
}

type Answer = Result<(u16, String), String>;

enum Step {
    /// The dialog is open.
    Picking(Arc<Mutex<Option<PickedPath>>>),
    /// The window asks.
    Asking(Picked),
    /// The file is on its way.
    Sending {
        host: FileHost,
        name: String,
        answer: Arc<Mutex<Option<Answer>>>,
    },
}

struct Job {
    step: Step,
    polls: u32,
    timer: Alarm,
}

pub struct FileUpload {
    manifest: Manifest,
    job: Mutex<Option<Job>>,
}

impl FileUpload {
    pub fn new() -> FileUpload {
        let mut m = Manifest::new(
            PLUGIN_ID,
            "FileUpload",
            env!("CARGO_PKG_VERSION"),
            "Upload a file too large for Discord to a file host and put its link in the message box",
        );
        m.layers = vec![phoecord_core::Layer::Ui, phoecord_core::Layer::Network];
        m.authors = vec!["Cheterin Group".into()];
        m.menu = vec![
            MenuEntry::new(BUTTON, "file-upload")
                .with_icon("CloudUpload")
                .in_menu(MenuKind::ChatBar),
        ];
        FileUpload {
            manifest: m,
            job: Mutex::new(None),
        }
    }

    fn job(&self) -> std::sync::MutexGuard<'_, Option<Job>> {
        self.job.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn host(host: &dyn Host) -> FileHost {
        host_of(host.setting(SETTING_HOST).as_ref().and_then(Val::as_str))
    }

    fn keep(host: &dyn Host) -> &'static str {
        keep_of(host.setting(SETTING_KEEP).as_ref().and_then(Val::as_str))
    }

    fn asks(host: &dyn Host) -> bool {
        host.setting(SETTING_ASK)
            .and_then(|v| v.as_bool())
            .unwrap_or(true)
    }

    fn say(host: &mut dyn Host, kind: ToastKind, key: &str, args: &[(&str, &str)]) {
        let toast = Toast {
            kind,
            text: host.t(key, args),
            title: host.t("file-upload", &[]),
        };
        outside::toast_or_notify(host, &toast);
    }

    fn tell(host: &mut dyn Host, key: &str, args: &[(&str, &str)]) {
        Self::say(host, ToastKind::Critical, key, args);
    }

    /// Looks again in `POLL_MS`; `false` when no timer can be set.
    fn wait(host: &mut dyn Host, job: &mut Job) -> bool {
        if host.schedule(POLL_MS, TIMER_TAG).is_err() {
            return false;
        }
        job.timer.set(POLL_MS);
        true
    }

    /// The button: the dialog for one file.
    fn start(&self, host: &mut dyn Host) {
        let busy = self
            .job()
            .as_ref()
            .is_some_and(|j| !matches!(j.step, Step::Asking(_)) && j.timer.is_set());
        if busy {
            Self::tell(host, "file-upload-busy", &[]);
            return;
        }
        // A window still asking about another file is given up.
        host.close_modal(WINDOW);
        let slot = Arc::new(Mutex::new(None));
        let into = slot.clone();
        let title = host.t("file-upload-dialog", &[]);
        let shown = outside::pick_path(
            &title,
            Box::new(move |picked| {
                *into.lock().unwrap_or_else(PoisonError::into_inner) = Some(picked);
            }),
        );
        let mut job = Job {
            step: Step::Picking(slot),
            polls: 0,
            timer: Alarm::default(),
        };
        if !shown || !Self::wait(host, &mut job) {
            *self.job() = None;
            Self::tell(host, "file-upload-no-dialog", &[]);
            return;
        }
        *self.job() = Some(job);
    }

    /// A file was picked: checked, then asked about or sent.
    fn picked(&self, host: &mut dyn Host, picked: Picked) {
        let to = Self::host(host);
        if picked.size == 0 {
            return Self::tell(host, "file-upload-empty", &[("name", &picked.name)]);
        }
        let most = to.max.min(MOST_BYTES);
        if picked.size > most {
            let most = size_text(most);
            let args = [("name", &*picked.name), ("host", to.name), ("most", &*most)];
            return Self::tell(host, "file-upload-too-large", &args);
        }
        if !Self::asks(host) {
            return self.send(host, picked);
        }
        let size = size_text(picked.size);
        let args = [("name", &*picked.name), ("size", &*size), ("host", to.name)];
        let title = host.t("file-upload", &[]);
        let keep = if to.expires {
            let keep = host.t(
                &format!("setting-file-upload-keep-option-{}", Self::keep(host)),
                &[],
            );
            host.t(
                "file-upload-ask-keep",
                &[("host", to.name), ("keep", &keep)],
            )
        } else {
            host.t("file-upload-ask-forever", &[("host", to.name)])
        };
        let window = Modal::new(WINDOW, title)
            .with(ModalItem::Text(host.t("file-upload-ask", &args)))
            .with(ModalItem::Alert(host.t("file-upload-ask-public", &[])))
            .with(ModalItem::Muted(keep))
            .button(ModalButton::new(YES, host.t("file-upload-yes", &[])))
            .button(ModalButton::new(NO, host.t("file-upload-no", &[])));
        if host.open_modal(window).is_err() {
            // Nothing leaves without a yes: no window, no upload.
            return Self::tell(host, "file-upload-no-window", &[]);
        }
        *self.job() = Some(Job {
            step: Step::Asking(picked),
            polls: 0,
            timer: Alarm::default(),
        });
    }

    /// Sends the file the user said yes to.
    fn send(&self, host: &mut dyn Host, picked: Picked) {
        let to = Self::host(host);
        let upload = form(to, Self::keep(host), &picked.path, &picked.name);
        let answer = Arc::new(Mutex::new(None));
        let into = answer.clone();
        let started = outside::upload(
            upload,
            Box::new(move |a| *into.lock().unwrap_or_else(PoisonError::into_inner) = Some(a)),
        );
        if !started {
            return Self::tell(host, "file-upload-no-uploader", &[]);
        }
        // Its size only: the name is the user's.
        host.log(&format!(
            "file upload: {} bytes to {} started",
            picked.size, to.name
        ));
        let size = size_text(picked.size);
        let args = [("name", &*picked.name), ("size", &*size), ("host", to.name)];
        Self::say(host, ToastKind::Wait, "file-upload-sending", &args);
        let mut job = Job {
            step: Step::Sending {
                host: to,
                name: picked.name,
                answer,
            },
            polls: 0,
            timer: Alarm::default(),
        };
        // Without a timer the answer is not looked for, but the file still goes.
        let _ = Self::wait(host, &mut job);
        *self.job() = Some(job);
    }

    /// The host answered.
    fn answered(host: &mut dyn Host, to: FileHost, name: &str, answer: Answer) {
        let (status, text) = match answer {
            Ok(a) => a,
            Err(why) => {
                host.log(&format!("file upload: not sent ({why})"));
                return Self::tell(host, "file-upload-failed", &[("name", name), ("why", &why)]);
            }
        };
        let Some(link) = link_of(to, status, &text) else {
            host.log(&format!("file upload: {} answered {status}", to.name));
            let why = status.to_string();
            return Self::tell(host, "file-upload-failed", &[("name", name), ("why", &why)]);
        };
        host.log(&format!("file upload: sent to {}", to.name));
        if outside::paste(&link) {
            Self::say(
                host,
                ToastKind::Success,
                "file-upload-done",
                &[("name", name)],
            );
        } else if outside::copy(&link) {
            Self::say(
                host,
                ToastKind::Success,
                "file-upload-copied",
                &[("name", name)],
            );
        } else {
            let title = host.t("file-upload", &[]);
            host.notify(&title, &link);
        }
    }

    /// The timer: what the dialog or the host gave, or another look later.
    fn look(&self, host: &mut dyn Host) {
        let Some(mut job) = self.job().take() else {
            return;
        };
        job.timer.clear();
        match &job.step {
            Step::Asking(_) => *self.job() = Some(job),
            Step::Picking(slot) => {
                let got = slot.lock().unwrap_or_else(PoisonError::into_inner).take();
                match got {
                    Some(Some((name, path, size))) => {
                        self.picked(host, Picked { name, path, size })
                    }
                    Some(None) => {}
                    None => {
                        job.polls += 1;
                        if job.polls < MOST_PICK_POLLS && Self::wait(host, &mut job) {
                            *self.job() = Some(job);
                        }
                    }
                }
            }
            Step::Sending {
                host: to,
                name,
                answer,
            } => {
                let got = answer.lock().unwrap_or_else(PoisonError::into_inner).take();
                match got {
                    Some(answer) => Self::answered(host, *to, name, answer),
                    None => {
                        job.polls += 1;
                        if job.polls < MOST_UPLOAD_POLLS && Self::wait(host, &mut job) {
                            *self.job() = Some(job);
                        }
                    }
                }
            }
        }
    }

    /// A button of the window.
    fn chose(&self, host: &mut dyn Host, action: &str) {
        let picked = match self.job().take() {
            Some(Job {
                step: Step::Asking(picked),
                ..
            }) => picked,
            other => {
                *self.job() = other;
                return;
            }
        };
        host.close_modal(WINDOW);
        if action == YES {
            self.send(host, picked);
        }
    }

    /// The window was closed without a button: nothing is sent.
    fn closed(&self) {
        let mut job = self.job();
        if matches!(job.as_ref().map(|j| &j.step), Some(Step::Asking(_))) {
            *job = None;
        }
    }
}

impl Default for FileUpload {
    fn default() -> Self {
        Self::new()
    }
}

impl Plugin for FileUpload {
    fn manifest(&self) -> &Manifest {
        &self.manifest
    }

    fn wants(&self, event: &EventKind) -> bool {
        match event {
            EventKind::Ui { name } => {
                matches!(*name, "chat_bar_action" | "modal_action" | "modal_closed")
            }
            EventKind::Dispatch { name } => *name == TIMER_EVENT,
            _ => false,
        }
    }

    fn on_event(&self, host: &mut dyn Host, event: Event<'_>) -> Verdict {
        match event {
            Event::Ui(UiEvent::ChatBarAction { entry: BUTTON }) => self.start(host),
            Event::Ui(UiEvent::ModalAction {
                modal: WINDOW,
                action,
            }) => self.chose(host, action),
            Event::Ui(UiEvent::ModalClosed { modal: WINDOW, .. }) => self.closed(),
            Event::Dispatch { name, payload, .. }
                if name == TIMER_EVENT
                    && payload
                        .str_at(&["d", "tag"])
                        .or_else(|| payload.str_at(&["tag"]))
                        == Some(TIMER_TAG) =>
            {
                self.look(host)
            }
            _ => {}
        }
        Verdict::Pass
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_settings_name_a_host_and_a_keep_time_or_get_the_defaults() {
        assert_eq!(host_of(Some("catbox")).name, "Catbox");
        assert_eq!(host_of(Some("other")).id, "litterbox");
        assert_eq!(host_of(None).id, "litterbox");
        assert_eq!(keep_of(Some("72h")), "72h");
        assert_eq!(keep_of(Some("9h")), "24h");
        assert!(HOSTS.iter().all(|h| is_upload_url(h.url)));
        assert!(!is_upload_url("https://catbox.moe/other.php"));
        assert!(HOSTS.iter().all(|h| h.max <= MOST_BYTES));
    }

    #[test]
    fn litterbox_is_told_how_long_and_catbox_is_not() {
        let up = form(HOSTS[0], "12h", "C:/a/b.zip", "b.zip");
        assert_eq!(up.url, HOSTS[0].url);
        assert_eq!(up.field, "fileToUpload");
        assert_eq!(
            up.fields,
            [
                ("reqtype".to_owned(), "fileupload".to_owned()),
                ("time".to_owned(), "12h".to_owned())
            ]
        );
        let up = form(HOSTS[1], "12h", "C:/a/b.zip", "b.zip");
        assert_eq!(up.fields.len(), 1);
        assert_eq!(
            (up.path.as_str(), up.name.as_str()),
            ("C:/a/b.zip", "b.zip")
        );
    }

    #[test]
    fn only_a_link_of_the_host_is_taken_from_its_answer() {
        let lb = HOSTS[0];
        assert_eq!(
            link_of(lb, 200, "https://litter.catbox.moe/abc123.zip\n").as_deref(),
            Some("https://litter.catbox.moe/abc123.zip")
        );
        assert_eq!(link_of(lb, 500, "https://litter.catbox.moe/abc.zip"), None);
        assert_eq!(link_of(lb, 200, "https://files.catbox.moe/abc.zip"), None);
        assert_eq!(link_of(lb, 200, "https://litter.catbox.moe/"), None);
        assert_eq!(link_of(lb, 200, "https://litter.catbox.moe/a b"), None);
        assert_eq!(link_of(lb, 200, "File too large"), None);
    }

    #[test]
    fn sizes_read_as_people_write_them() {
        assert_eq!(size_text(999), "999 B");
        assert_eq!(size_text(1_500), "1.5 KB");
        assert_eq!(size_text(25_000_000), "25 MB");
        assert_eq!(size_text(1_000_000_000), "1.0 GB");
    }

    #[test]
    fn without_a_dialog_nothing_waits_and_the_user_is_told() {
        let p = FileUpload::new();
        let mut h = crate::testutil::Rec::default();
        p.on_event(&mut h, Event::Ui(UiEvent::ChatBarAction { entry: BUTTON }));
        assert!(p.job().is_none());
        assert!(!h.notes.is_empty());
    }

    #[test]
    fn a_picked_file_is_asked_about_and_sent_only_after_a_yes() {
        let p = FileUpload::new();
        let mut h = crate::testutil::Rec {
            draws_modals: true,
            ..Default::default()
        };
        let picked = Picked {
            name: "clip.mp4".into(),
            path: "C:/v/clip.mp4".into(),
            size: 30_000_000,
        };
        p.picked(&mut h, picked.clone());
        assert_eq!(h.modals.len(), 1, "the window asks");
        assert!(matches!(
            p.job().as_ref().map(|j| &j.step),
            Some(Step::Asking(_))
        ));
        // Closed without a button: nothing goes.
        p.on_event(
            &mut h,
            Event::Ui(UiEvent::ModalClosed {
                modal: WINDOW,
                reason: phoecord_core::CloseReason::Escape,
            }),
        );
        assert!(p.job().is_none());
        // A no sends nothing either.
        p.picked(&mut h, picked.clone());
        p.on_event(
            &mut h,
            Event::Ui(UiEvent::ModalAction {
                modal: WINDOW,
                action: NO,
            }),
        );
        assert!(p.job().is_none());
        // Too large for the host: refused before any window.
        let big = Picked {
            size: HOSTS[0].max + 1,
            ..picked
        };
        p.picked(&mut h, big);
        assert_eq!(h.modals.len(), 2, "no third window");
        assert!(p.job().is_none());
    }
}
