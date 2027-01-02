//! OnePicker's part at the client's start: the chat bar's "Expression picker format" in the
//! client's own preferences.
//!
//! Phoenix keeps its chat bar settings in `roaming_prefs.json` of its roaming folder
//! (`%APPDATA%\DiscordPhoenix` on Windows, `LIBDISCORD_ROAMING_DIR` when that is set, as for a
//! portable PhoeCord), under `desktop.chat_bar`: a JSON text holding an object whose `picker` is
//! `flexible` (three buttons), `condensed` (one button) or `hidden`. With OnePicker on, the loader
//! makes it `condensed` and keeps what was there in PhoeCord's data folder; with OnePicker off
//! again it gives that back, unless you picked another format in Discord's settings meanwhile.
//! Nothing else of the file is changed, and a file it cannot read is left alone.
//!
//! Read and written once, when the loader starts. The client may have read the file already by
//! then: the format shows from the next start at the latest.

use crate::log::Logger;
use serde_json::{Map, Value};
use std::path::{Path, PathBuf};

/// The plugin's table in `config.toml`.
pub const ID: &str = phoecord_plugins::one_picker::PLUGIN_ID;
/// The client's preferences file.
const FILE: &str = "roaming_prefs.json";
/// Its key of the chat bar's settings.
const KEY: &str = "desktop.chat_bar";
/// The format with one button.
pub const CONDENSED: &str = "condensed";
/// The format the client starts with.
const FLEXIBLE: &str = "flexible";
/// What PhoeCord keeps in its data folder: the format before it wrote [`CONDENSED`].
const KEPT: &str = "one_picker_format.txt";
/// The largest preferences file read.
const MAX_FILE: u64 = 4 << 20;

/// What the file's `picker` is, or `None` when the file has no readable chat bar settings.
pub fn picker_of(text: &str) -> Option<String> {
    let all: Map<String, Value> = serde_json::from_str(text).ok()?;
    let bar = match all.get(KEY) {
        Some(Value::String(inner)) => serde_json::from_str::<Map<String, Value>>(inner).ok()?,
        Some(_) => return None,
        None => return Some(FLEXIBLE.to_owned()),
    };
    Some(
        bar.get("picker")
            .and_then(Value::as_str)
            .unwrap_or(FLEXIBLE)
            .to_owned(),
    )
}

/// The file's text with `picker` set to `to`; `None` when it does not read or is already so.
pub fn with_picker(text: &str, to: &str) -> Option<String> {
    let mut all: Map<String, Value> = serde_json::from_str(text).ok()?;
    let mut bar = match all.get(KEY) {
        Some(Value::String(inner)) => serde_json::from_str::<Map<String, Value>>(inner).ok()?,
        Some(_) => return None,
        None => Map::new(),
    };
    if bar.get("picker").and_then(Value::as_str) == Some(to) {
        return None;
    }
    bar.insert("picker".to_owned(), Value::String(to.to_owned()));
    let inner = serde_json::to_string(&Value::Object(bar)).ok()?;
    all.insert(KEY.to_owned(), Value::String(inner));
    serde_json::to_string(&Value::Object(all)).ok()
}

/// What to do at a start: the format to write, if any, and what to keep for later.
#[derive(Debug, PartialEq, Eq)]
pub enum Step {
    /// Nothing to change.
    Stay,
    /// Write [`CONDENSED`], keeping `was`.
    Condense { was: String },
    /// Give back `to`, which was kept.
    GiveBack { to: String },
    /// Forget what was kept: the user changed the format in Discord meanwhile.
    Forget,
}

/// The step for the plugin `on` or off, the file's format `now` and what was `kept`.
pub fn step(on: bool, now: &str, kept: Option<&str>) -> Step {
    match (on, kept) {
        (true, _) if now == CONDENSED => Step::Stay,
        (true, Some(_)) => Step::Condense {
            was: kept.unwrap_or(FLEXIBLE).to_owned(),
        },
        (true, None) => Step::Condense {
            was: now.to_owned(),
        },
        (false, Some(was)) if now == CONDENSED => Step::GiveBack { to: was.to_owned() },
        (false, Some(_)) => Step::Forget,
        (false, None) => Step::Stay,
    }
}

/// The client's roaming folder.
fn roaming() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("LIBDISCORD_ROAMING_DIR") {
        return Some(PathBuf::from(dir));
    }
    #[cfg(windows)]
    return std::env::var_os("APPDATA").map(|d| Path::new(&d).join("DiscordPhoenix"));
    #[cfg(target_os = "macos")]
    return std::env::var_os("HOME")
        .map(|h| Path::new(&h).join("Library/Application Support/DiscordPhoenix"));
    #[cfg(all(unix, not(target_os = "macos")))]
    return std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| Path::new(&h).join(".config")))
        .map(|c| c.join("DiscordPhoenix"));
}

fn read(path: &Path) -> Option<String> {
    use std::io::Read;
    let mut text = String::new();
    std::fs::File::open(path)
        .ok()?
        .take(MAX_FILE)
        .read_to_string(&mut text)
        .ok()?;
    Some(text)
}

/// Writes `text` to `path` through a file beside it, so the client never reads half a file.
fn write(path: &Path, text: &str) -> std::io::Result<()> {
    let next = path.with_extension("json.phoecord");
    std::fs::write(&next, text)?;
    std::fs::rename(&next, path)
}

/// Sets or gives back the format, as OnePicker is on or off. Once, when the loader starts.
pub fn apply(log: &Logger) {
    use phoecord_transport::config::{Config, Paths};
    let paths = Paths::resolve();
    let on = Config::load(&paths.config).is_ok_and(|c| c.is_enabled(ID));
    let kept_path = paths.data.join(KEPT);
    let kept = std::fs::read_to_string(&kept_path)
        .ok()
        .map(|k| k.trim().to_owned());
    if !on && kept.is_none() {
        return;
    }
    let Some(file) = roaming().map(|d| d.join(FILE)) else {
        return log.log("one picker: no folder of the client's preferences");
    };
    let Some(text) = read(&file) else {
        return log.log(&format!("one picker: {} not read", file.display()));
    };
    let Some(now) = picker_of(&text) else {
        return log.log("one picker: the client's chat bar settings do not read, left alone");
    };
    let done = match step(on, &now, kept.as_deref()) {
        Step::Stay => return,
        Step::Condense { was } => with_picker(&text, CONDENSED)
            .ok_or("not changed".to_owned())
            .and_then(|new| {
                std::fs::create_dir_all(&paths.data).map_err(|e| e.to_string())?;
                std::fs::write(&kept_path, &was).map_err(|e| e.to_string())?;
                write(&file, &new).map_err(|e| e.to_string())
            })
            .map(|()| format!("one button for emoji, stickers and GIFs (was {was})")),
        Step::GiveBack { to } => with_picker(&text, &to)
            .ok_or("not changed".to_owned())
            .and_then(|new| write(&file, &new).map_err(|e| e.to_string()))
            .map(|()| {
                let _ = std::fs::remove_file(&kept_path);
                format!("the chat bar's format is {to} again")
            }),
        Step::Forget => {
            let _ = std::fs::remove_file(&kept_path);
            Ok(format!("the format {now} you picked stays"))
        }
    };
    match done {
        Ok(what) => log.log(&format!("one picker: {what}")),
        Err(why) => log.log(&format!(
            "one picker: the client's preferences not written ({why})"
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE_TEXT: &str = r#"{"desktop.chat_bar":"{\"send_button\":false,\"apps\":true,\"picker\":\"flexible\",\"condense_when_narrow\":true,\"emoji\":true,\"gif\":true,\"sticker\":true}","desktop.voice":"{}","libdiscord.hour24":"true"}"#;

    #[test]
    fn the_format_is_read_and_set_and_the_rest_stays() {
        assert_eq!(picker_of(FILE_TEXT).as_deref(), Some("flexible"));
        let new = with_picker(FILE_TEXT, CONDENSED).unwrap();
        assert_eq!(picker_of(&new).as_deref(), Some(CONDENSED));
        let all: Map<String, Value> = serde_json::from_str(&new).unwrap();
        assert_eq!(all["desktop.voice"], "{}");
        assert_eq!(all["libdiscord.hour24"], "true");
        let bar: Map<String, Value> = serde_json::from_str(all[KEY].as_str().unwrap()).unwrap();
        assert_eq!(bar["send_button"], false);
        assert_eq!(bar["gif"], true);
        assert_eq!(with_picker(&new, CONDENSED), None, "already so");
    }

    #[test]
    fn a_file_without_chat_bar_settings_gets_them_and_a_broken_one_is_left() {
        assert_eq!(picker_of("{}").as_deref(), Some(FLEXIBLE));
        let new = with_picker("{}", CONDENSED).unwrap();
        assert_eq!(picker_of(&new).as_deref(), Some(CONDENSED));
        for broken in [
            "",
            "[]",
            r#"{"desktop.chat_bar":7}"#,
            r#"{"desktop.chat_bar":"{"}"#,
        ] {
            assert_eq!(picker_of(broken), None, "{broken}");
            assert_eq!(with_picker(broken, CONDENSED), None, "{broken}");
        }
    }

    #[test]
    fn the_format_is_kept_and_given_back() {
        assert_eq!(
            step(true, "flexible", None),
            Step::Condense {
                was: "flexible".into()
            }
        );
        assert_eq!(step(true, CONDENSED, Some("hidden")), Step::Stay);
        assert_eq!(step(true, CONDENSED, None), Step::Stay);
        // Changed back in Discord while on: condensed again, the first format still kept.
        assert_eq!(
            step(true, "flexible", Some("hidden")),
            Step::Condense {
                was: "hidden".into()
            }
        );
        assert_eq!(
            step(false, CONDENSED, Some("hidden")),
            Step::GiveBack {
                to: "hidden".into()
            }
        );
        assert_eq!(step(false, "flexible", Some("hidden")), Step::Forget);
        assert_eq!(step(false, CONDENSED, None), Step::Stay);
    }
}
