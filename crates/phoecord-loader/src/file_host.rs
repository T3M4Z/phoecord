//! FileUpload's way out: one file streamed from disk to a file host, on a thread of its own, so a
//! large file does not hold the plugin chain (`phoecord_plugins::file_upload`).
//!
//! Only the hosts' upload addresses of `phoecord_plugins::file_upload::HOSTS` are taken, over
//! `https`. The request carries no Discord credentials and no cookies, follows no redirects and
//! goes to no upstream proxy: with `upstream` set in `config.toml` it is refused, as the loader's
//! downloads are. The form is written around the file as it is read, with its length known
//! first, so the file is never held in memory whole. An answer is read up to [`MAX_ANSWER`] bytes.
//! The file's name and path are never logged.

use phoecord_plugins::file_upload::{MOST_BYTES, is_upload_url};
use phoecord_plugins::outside::{PathPicked, Upload, Uploaded};
use phoecord_transport::config::Paths;
use std::fs::File;
use std::io::{Cursor, Read};
use std::time::Duration;

/// The most of a host's answer read: a link, or a short error.
const MAX_ANSWER: u64 = 64 * 1024;
/// No upload takes longer: a large file on a slow line.
const MOST_TIME: Duration = Duration::from_secs(30 * 60);

/// The dialog for one file, on a thread of its own: `done` gets its name, path and size, or
/// `None`. The file is not read.
#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
pub fn pick(title: &str, done: PathPicked) -> bool {
    let title = title.to_string();
    std::thread::Builder::new()
        .name("phoecord-pick-upload".into())
        .spawn(move || {
            let path = crate::ui::file_dialog::open(&title, ("All files", "*.*"));
            done(path.and_then(|p| picked(&p)));
        })
        .is_ok()
}

/// What [`pick`] hands on for the file at `path`: none for one that is gone or is no file.
pub fn picked(path: &std::path::Path) -> Option<(String, String, u64)> {
    let meta = std::fs::metadata(path).ok().filter(|m| m.is_file())?;
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "file".into());
    Some((name, path.to_string_lossy().into_owned(), meta.len()))
}

/// One line of a form, with nothing that ends it early.
fn form_text(s: &str) -> String {
    s.chars()
        .map(|c| {
            if matches!(c, '"' | '\r' | '\n') {
                '_'
            } else {
                c
            }
        })
        .collect()
}

/// The form's text before the file and after it, for `upload` under `boundary`.
pub fn form_parts(upload: &Upload, boundary: &str) -> (Vec<u8>, Vec<u8>) {
    let mut head = String::new();
    for (name, value) in &upload.fields {
        head.push_str(&format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"{}\"\r\n\r\n{}\r\n",
            form_text(name),
            form_text(value)
        ));
    }
    head.push_str(&format!(
        "--{boundary}\r\nContent-Disposition: form-data; name=\"{}\"; filename=\"{}\"\r\nContent-Type: application/octet-stream\r\n\r\n",
        form_text(&upload.field),
        form_text(&upload.name)
    ));
    (
        head.into_bytes(),
        format!("\r\n--{boundary}--\r\n").into_bytes(),
    )
}

/// Why `upload` is not sent at all; `None` when it may go.
pub fn refusal(upload: &Upload, size: u64, upstream: bool) -> Option<&'static str> {
    if !is_upload_url(&upload.url) {
        Some("not one of the file hosts")
    } else if upstream {
        Some("an upstream proxy is set, and uploads do not go through it yet")
    } else if size == 0 || size > MOST_BYTES {
        Some("the file is empty or too large")
    } else {
        None
    }
}

/// Starts sending `upload`; `done` gets the host's status and text. `false` when it is refused
/// at once: then `done` is never called.
pub fn start(upload: Upload, done: Uploaded) -> bool {
    let size = std::fs::metadata(&upload.path)
        .map(|m| m.len())
        .unwrap_or(0);
    let upstream = crate::download::upstream_set(&Paths::resolve().config);
    if let Some(why) = refusal(&upload, size, upstream) {
        crate::log::Logger::from_env().log(&format!("FileUpload: refused ({why})"));
        return false;
    }
    std::thread::Builder::new()
        .name("phoecord-file-upload".into())
        .spawn(move || done(send(&upload, &boundary())))
        .is_ok()
}

fn boundary() -> String {
    let t = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!("phoecord-upload-{t:x}")
}

fn send(upload: &Upload, boundary: &str) -> Result<(u16, String), String> {
    let file = File::open(&upload.path).map_err(|e| format!("the file cannot be read: {e}"))?;
    let size = file.metadata().map_err(|e| e.to_string())?.len();
    let (head, tail) = form_parts(upload, boundary);
    let length = head.len() as u64 + size + tail.len() as u64;
    let body = Cursor::new(head)
        .chain(file.take(size))
        .chain(Cursor::new(tail));
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_resolve(Some(Duration::from_secs(10)))
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_global(Some(MOST_TIME))
        .http_status_as_error(false)
        .max_redirects(0)
        .proxy(None)
        .build()
        .into();
    let resp = agent
        .post(&upload.url)
        .header(
            "Content-Type",
            format!("multipart/form-data; boundary={boundary}"),
        )
        .header("Content-Length", length.to_string())
        .send(ureq::SendBody::from_owned_reader(body))
        .map_err(|e| match e {
            ureq::Error::Timeout(t) => format!("timed out: {t}"),
            e => e.to_string(),
        })?;
    let status = resp.status().as_u16();
    let mut text = String::new();
    resp.into_body()
        .into_with_config()
        .limit(MAX_ANSWER)
        .reader()
        .read_to_string(&mut text)
        .map_err(|e| e.to_string())?;
    Ok((status, text))
}

#[cfg(test)]
mod tests {
    use super::*;
    use phoecord_plugins::file_upload::{HOSTS, form};

    #[test]
    fn the_form_has_its_fields_then_the_file() {
        let up = form(HOSTS[0], "1h", "C:/x/a.zip", "a\"b.zip");
        let (head, tail) = form_parts(&up, "B");
        assert_eq!(
            String::from_utf8(head).unwrap(),
            "--B\r\nContent-Disposition: form-data; name=\"reqtype\"\r\n\r\nfileupload\r\n\
             --B\r\nContent-Disposition: form-data; name=\"time\"\r\n\r\n1h\r\n\
             --B\r\nContent-Disposition: form-data; name=\"fileToUpload\"; filename=\"a_b.zip\"\r\n\
             Content-Type: application/octet-stream\r\n\r\n"
        );
        assert_eq!(tail, b"\r\n--B--\r\n");
    }

    #[test]
    fn only_the_hosts_and_never_through_an_upstream() {
        let up = form(HOSTS[1], "1h", "C:/x/a.zip", "a.zip");
        assert_eq!(refusal(&up, 10, false), None);
        assert!(refusal(&up, 10, true).is_some(), "upstream");
        assert!(refusal(&up, 0, false).is_some(), "empty");
        assert!(refusal(&up, MOST_BYTES + 1, false).is_some(), "too large");
        let other = Upload {
            url: "https://example.com/up".into(),
            ..up
        };
        assert!(refusal(&other, 10, false).is_some(), "not a host");
    }

    #[test]
    fn a_picked_path_is_a_file_with_its_size() {
        let dir = std::env::temp_dir().join(format!("phoecord-fu-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("clip.bin");
        std::fs::write(&file, [1u8; 42]).unwrap();
        let (name, path, size) = picked(&file).unwrap();
        assert_eq!((name.as_str(), size), ("clip.bin", 42));
        assert!(path.ends_with("clip.bin"));
        assert_eq!(picked(&dir), None, "a folder");
        assert_eq!(picked(&dir.join("gone")), None);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
