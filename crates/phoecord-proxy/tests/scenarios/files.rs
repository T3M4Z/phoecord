//! FileUpload and ExportMessages: the file dialog, the file host and the Downloads folder are
//! stand-ins. The hooks are the process's, so each test looks only for what is its own.

use crate::harness::*;
use phoecord_core::UiEvent;
use phoecord_plugins::outside;
use phoecord_transport::menu::MenuClick;
use std::sync::{Mutex, Once};

/// What the stand-in file hosts got.
static UPLOADS: Mutex<Vec<outside::Upload>> = Mutex::new(Vec::new());
/// What was put into the chat box.
static PASTED: Mutex<Vec<String>> = Mutex::new(Vec::new());
/// The files written: name and content.
static SAVED: Mutex<Vec<(String, String)>> = Mutex::new(Vec::new());

struct Pages(Vec<String>);

impl outside::ExportFile for Pages {
    fn write(&mut self, page: &str) -> std::io::Result<()> {
        self.0.push(page.to_string());
        Ok(())
    }

    fn save(
        &mut self,
        name: &str,
        head: &str,
        between: &str,
        tail: &str,
    ) -> std::io::Result<String> {
        let pages: Vec<&str> = self.0.iter().rev().map(String::as_str).collect();
        let text = format!("{head}{}{tail}", pages.join(between));
        SAVED.lock().unwrap().push((name.to_string(), text));
        Ok(name.to_string())
    }
}

fn stand_ins() {
    static SET: Once = Once::new();
    SET.call_once(|| {
        outside::set_path_picker(|_, picked| {
            picked(Some(("clip.mp4".into(), "C:/v/clip.mp4".into(), 1000)));
            true
        });
        outside::set_uploader(|upload, done| {
            let link = if upload.url.contains("litterbox") {
                "https://litter.catbox.moe/abc.mp4"
            } else {
                "https://files.catbox.moe/abc.mp4"
            };
            UPLOADS.lock().unwrap().push(upload);
            done(Ok((200, link.to_string())));
            true
        });
        outside::set_paster(|text| {
            PASTED.lock().unwrap().push(text.to_string());
            true
        });
        outside::set_exporter(|| Ok(Box::new(Pages(Vec::new()))));
    });
}

fn uploads(host: &str) -> Vec<outside::Upload> {
    let mut all = UPLOADS.lock().unwrap().clone();
    all.retain(|u| u.url.contains(host));
    all
}

fn pasted(link: &str) -> bool {
    PASTED.lock().unwrap().iter().any(|t| t.contains(link))
}

#[tokio::test(flavor = "multi_thread")]
async fn a_picked_file_is_uploaded_after_a_yes_and_its_link_pasted() {
    stand_ins();
    let s = plugin("file_upload").start().await;
    s.click("file_upload", "file_upload", MenuClick::ChatBar)
        .await;
    s.until(|_| {
        let asked = s.windows.all();
        asked.iter().any(|(p, _)| p == "file_upload").then_some(())
    })
    .await;
    assert!(s.windows.last("file_upload").contains("clip.mp4"));
    assert!(uploads("litterbox").is_empty(), "nothing before a yes");
    let yes = UiEvent::ModalAction {
        modal: "file_upload",
        action: "upload",
    };
    s.modal("file_upload", yes).await;
    s.until(|_| pasted("litter.catbox.moe/abc.mp4").then_some(()))
        .await;
    let sent = uploads("litterbox");
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].path, "C:/v/clip.mp4");
    assert!(sent[0].fields.contains(&("time".into(), "24h".into())));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_chosen_host_gets_the_file_without_asking_when_told_to() {
    stand_ins();
    let s = plugin("file_upload")
        .set("host = \"catbox\"\naskEachTime = false")
        .start()
        .await;
    s.click("file_upload", "file_upload", MenuClick::ChatBar)
        .await;
    s.until(|_| pasted("files.catbox.moe/abc.mp4").then_some(()))
        .await;
    assert_eq!(uploads("//catbox.moe").len(), 1);
}

/// The saved file whose name has `id` in it.
fn saved(id: u64) -> Option<(String, String)> {
    let all = SAVED.lock().unwrap();
    all.iter()
        .find(|(name, text)| name.contains(&id.to_string()) || text.contains(&id.to_string()))
        .cloned()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_message_is_exported_to_a_file() {
    stand_ins();
    let (c, m) = (id(), id());
    let s = plugin("export_messages").start().await;
    s.discord
        .keep(c, &[message(c, m, id(), "keep this one for later")]);
    let click = MenuClick::Message {
        channel_id: c,
        message_id: m,
    };
    s.click("export_messages", "export_message", click).await;
    let (name, text) = s.until(|_| saved(m)).await;
    assert!(
        name.starts_with("message-") && name.ends_with(".txt"),
        "{name}"
    );
    assert!(text.contains("keep this one for later"), "{text}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_channel_is_exported_oldest_first() {
    stand_ins();
    let c = id();
    let s = plugin("export_messages").start().await;
    let (first, second) = (format!("first of {c}"), format!("second of {c}"));
    s.discord.keep(
        c,
        &[
            message(c, snowflake(2000), id(), &first),
            message(c, snowflake(1000), id(), &second),
        ],
    );
    s.command("export", &[], (id(), c)).await;
    let (_, text) = s.until(|_| saved(c)).await;
    let at = |needle: &str| text.find(needle).unwrap_or_else(|| panic!("{text}"));
    assert!(at(&first) < at(&second), "{text}");
}
