//! What a package may put on screen: its value tree for `open-modal` read into a [`Modal`], with
//! the rules a package (unlike a built-in plugin) is held to (`docs/plugins/ui.md`):
//!
//! - an unknown key, item type or button tone is an error, so a typo is not silently ignored;
//! - a picture comes from Discord's CDN or from a host of the package's `fetch` list, since the
//!   client loads it and the host would otherwise learn the user's address;
//! - a window carries the package's name, so it can't pass for Discord's or PhoeCord's own;
//! - a window that covers Discord opens only from something the user did, and no package opens
//!   more than [`OPENS_PER_WINDOW`] in [`OPEN_WINDOW`].

use phoecord_core::plugin::fetch_host_matches;
use phoecord_core::{ButtonTone, Manifest, Modal, ModalButton, ModalItem, Val};
use std::collections::VecDeque;
use std::time::{Duration, Instant};

/// Windows and cards one package may open within [`OPEN_WINDOW`].
pub const OPENS_PER_WINDOW: usize = 30;
/// How far back opens count.
pub const OPEN_WINDOW: Duration = Duration::from_secs(10);

/// Hosts whose pictures any package may show.
const DISCORD_IMAGES: [&str; 2] = ["cdn.discordapp.com", "media.discordapp.net"];

/// Whether the plugin may open one more window now; remembers it if so.
pub fn may_open(recent: &mut VecDeque<Instant>, now: Instant) -> bool {
    while recent
        .front()
        .is_some_and(|t| now.duration_since(*t) >= OPEN_WINDOW)
    {
        recent.pop_front();
    }
    if recent.len() >= OPENS_PER_WINDOW {
        return false;
    }
    recent.push_back(now);
    true
}

/// The window `tree` describes, for `manifest`'s package. `user_action`: the event being handled
/// is something the user did.
pub fn modal(tree: &Val, manifest: &Manifest, user_action: bool) -> Result<Modal, String> {
    let top = fields(
        tree,
        "window",
        &["id", "title", "card", "keep_typed", "body", "buttons"],
    )?;
    let id = top.text("id")?;
    let mut out = Modal::new(id, top.text("title")?);
    out.card = top.flag("card")?;
    out.keep_typed_on_redraw = top.flag("keep_typed")?;
    if !out.card && !user_action {
        return Err(
            "a window that covers Discord opens only from something the user did (a menu entry, \
             a button, a command); from other events open a card (card = true)"
                .into(),
        );
    }
    // Also on the settings page: whether this window will be drawn there is the loader's to say.
    out = out.with(ModalItem::Muted(format!(
        "PhoeCord \u{b7} {}",
        manifest.name
    )));
    for one in top.list("body")? {
        out = out.with(item(one, &manifest.fetch)?);
    }
    for one in top.list("buttons")? {
        out = out.button(button(one)?);
    }
    out.check().map_err(|e| e.to_string())?;
    Ok(out)
}

fn item(tree: &Val, fetch: &[String]) -> Result<ModalItem, String> {
    let kind = tree.str_at(&["type"]).ok_or("a body item has no `type`")?;
    let keys: &[&str] = match kind {
        "text" | "muted" | "alert" => &["type", "text"],
        "field" => &["type", "id", "label"],
        "image" => &["type", "url", "width", "height"],
        "entry" => &["type", "action", "label", "color", "icon", "selected"],
        "flag" => &["type", "label", "state", "info", "note"],
        "choice" => &["type", "action", "label", "open", "options", "picked"],
        "row" => &["type", "action", "title", "detail", "tag"],
        other => return Err(format!("unknown body item type {other:?}")),
    };
    let f = fields(tree, kind, keys)?;
    Ok(match kind {
        "text" => ModalItem::Text(f.text("text")?),
        "muted" => ModalItem::Muted(f.text("text")?),
        "alert" => ModalItem::Alert(f.text("text")?),
        "field" => ModalItem::Field {
            id: f.text("id")?,
            label: f.text("label")?,
        },
        "image" => ModalItem::Image {
            url: picture(&f.text("url")?, fetch)?,
            width: f.number("width")?,
            height: f.number("height")?,
        },
        "entry" => ModalItem::Entry {
            action: f.text("action")?,
            label: f.text("label")?,
            color: f.maybe_number("color")?,
            icon: f
                .maybe_text("icon")?
                .map(|url| picture(&url, fetch))
                .transpose()?,
            selected: f.flag("selected")?,
        },
        "flag" => ModalItem::Flag {
            label: f.text("label")?,
            state: f.maybe_flag("state")?,
            info: f.maybe_text("info")?,
            note: f.maybe_text("note")?,
        },
        "choice" => ModalItem::Choice {
            action: f.text("action")?,
            label: f.text("label")?,
            open: f.flag("open")?,
            options: f
                .list("options")?
                .iter()
                .map(|o| string(o).ok_or_else(|| "choice: an option is not a string".to_string()))
                .collect::<Result<_, _>>()?,
            picked: f.maybe_number("picked")?.map(|n| n as usize),
        },
        _ => ModalItem::Row {
            action: f.text("action")?,
            title: f.text("title")?,
            detail: f.maybe_text("detail")?.unwrap_or_default(),
            tag: f.maybe_text("tag")?.unwrap_or_default(),
        },
    })
}

fn button(tree: &Val) -> Result<ModalButton, String> {
    let f = fields(tree, "button", &["id", "label", "tone", "keep_open"])?;
    let mut out = ModalButton::new(f.text("id")?, f.text("label")?);
    out = out.tone(match f.maybe_text("tone")?.as_deref() {
        None | Some("plain") => ButtonTone::Plain,
        Some("primary") => ButtonTone::Primary,
        Some("danger") => ButtonTone::Danger,
        Some("corner") => ButtonTone::Corner,
        Some(other) => return Err(format!("button: unknown tone {other:?}")),
    });
    if f.flag("keep_open")? {
        out = out.keep_open();
    }
    Ok(out)
}

/// `url` if it is `https` on a host this package may show pictures from.
fn picture(url: &str, fetch: &[String]) -> Result<String, String> {
    let host = url
        .strip_prefix("https://")
        .and_then(|rest| rest.split(['/', '?', '#']).next())
        .unwrap_or("");
    // A port or a `user@` part would make the host read differently from where it goes.
    let plain = !host.is_empty()
        && host
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-');
    let allowed = plain
        && (DISCORD_IMAGES.iter().any(|h| h.eq_ignore_ascii_case(host))
            || fetch.iter().any(|entry| fetch_host_matches(entry, host)));
    if allowed && !url.contains('\\') {
        Ok(url.to_string())
    } else {
        Err(format!(
            "a picture must be https on {} or a host of the package's `fetch` list",
            DISCORD_IMAGES.join(", ")
        ))
    }
}

/// A map's values by key, with no key the caller does not know.
struct Fields<'a> {
    what: &'a str,
    map: &'a Val,
}

fn fields<'a>(map: &'a Val, what: &'a str, known: &[&str]) -> Result<Fields<'a>, String> {
    let Val::Map(pairs) = map else {
        return Err(format!("{what} is not an object"));
    };
    for (key, _) in pairs {
        match string(key) {
            Some(k) if known.contains(&k.as_str()) => {}
            k => {
                return Err(format!(
                    "{what}: unknown key {:?}",
                    k.unwrap_or_else(|| "<not a string>".into())
                ));
            }
        }
    }
    Ok(Fields { what, map })
}

/// A string in any shape: JSON string, ETF atom or binary.
fn string(v: &Val) -> Option<String> {
    match v {
        Val::Bin(b) | Val::Charlist(b) => String::from_utf8(b.clone()).ok(),
        v => v.as_str().map(str::to_string),
    }
}

impl<'a> Fields<'a> {
    /// The value under `key`; `null` (a JavaScript `undefined` too) is the same as no key.
    fn get(&self, key: &str) -> Option<&'a Val> {
        self.map.get(key).filter(|v| !matches!(v, Val::Null))
    }

    fn wrong(&self, key: &str, want: &str) -> String {
        format!("{}: `{key}` must be {want}", self.what)
    }

    fn maybe_text(&self, key: &str) -> Result<Option<String>, String> {
        self.get(key)
            .map(|v| string(v).ok_or_else(|| self.wrong(key, "a string")))
            .transpose()
    }

    fn text(&self, key: &str) -> Result<String, String> {
        self.maybe_text(key)?
            .ok_or_else(|| self.wrong(key, "a string"))
    }

    fn maybe_flag(&self, key: &str) -> Result<Option<bool>, String> {
        self.get(key)
            .map(|v| v.as_bool().ok_or_else(|| self.wrong(key, "true or false")))
            .transpose()
    }

    fn flag(&self, key: &str) -> Result<bool, String> {
        Ok(self.maybe_flag(key)?.unwrap_or(false))
    }

    fn maybe_number(&self, key: &str) -> Result<Option<u32>, String> {
        self.get(key)
            .map(|v| {
                let n = match v {
                    // JavaScript has one number type.
                    Val::Float(f) if f.fract() == 0.0 => Some(*f as i64),
                    v => v.as_i64(),
                };
                n.and_then(|n| u32::try_from(n).ok())
                    .ok_or_else(|| self.wrong(key, "a whole number of 0 or more"))
            })
            .transpose()
    }

    fn number(&self, key: &str) -> Result<u32, String> {
        self.maybe_number(key)?
            .ok_or_else(|| self.wrong(key, "a whole number of 0 or more"))
    }

    fn list(&self, key: &str) -> Result<&'a [Val], String> {
        match self.get(key) {
            None => Ok(&[]),
            Some(Val::List(items)) => Ok(items),
            Some(_) => Err(self.wrong(key, "a list")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manifest() -> Manifest {
        let mut m = Manifest::new("p", "My Plugin", "0.1.0", "");
        m.fetch = vec!["img.example.com".into()];
        m
    }

    fn j(text: &str) -> Val {
        Val::from_json(serde_json::from_str(text).unwrap())
    }

    #[test]
    fn every_item_and_button_is_read() {
        let m = modal(
            &j(r#"{"id":"w","title":"T","body":[
                {"type":"text","text":"a"},{"type":"muted","text":"b"},{"type":"alert","text":"c"},
                {"type":"field","id":"f","label":"F"},
                {"type":"image","url":"https://cdn.discordapp.com/a.png","width":10,"height":10},
                {"type":"entry","action":"e","label":"E","color":255,"selected":true,
                 "icon":"https://img.example.com/i.png"},
                {"type":"flag","label":"L","state":false,"info":"i","note":"n"},
                {"type":"choice","action":"c","label":"C","open":true,"options":["x","y"],"picked":1},
                {"type":"row","action":"r","title":"R"}],
              "buttons":[{"id":"ok","label":"OK","tone":"primary","keep_open":true}]}"#),
            &manifest(),
            true,
        )
        .unwrap();
        // The attribution line and the nine items.
        assert_eq!(m.body.len(), 10);
        assert_eq!(
            m.body[0],
            ModalItem::Muted("PhoeCord \u{b7} My Plugin".into())
        );
        assert!(m.buttons[0].keep_open);
    }

    #[test]
    fn typos_and_outside_pictures_are_errors() {
        let bad = [
            r#"{"title":"T"}"#,
            r#"{"id":"w","title":"T","colour":1}"#,
            r#"{"id":"w","title":"T","body":[{"type":"slider"}]}"#,
            r#"{"id":"w","title":"T","body":[{"type":"text","txt":"a"}]}"#,
            r#"{"id":"w","title":"T","buttons":[{"id":"a","label":"A","tone":"green"}]}"#,
            r#"{"id":"w","title":"T","body":[{"type":"image","url":"https://evil.example.org/a.png","width":1,"height":1}]}"#,
            r#"{"id":"w","title":"T","body":[{"type":"image","url":"https://img.example.com@evil.org/a.png","width":1,"height":1}]}"#,
            r#"{"id":"w","title":"T","body":[{"type":"image","url":"http://img.example.com/a.png","width":1,"height":1}]}"#,
            r#"{"id":"w","title":"T","body":[{"type":"entry","action":"a","label":"L","icon":"https://cdn.discordapp.com.evil.org/i"}]}"#,
        ];
        for text in bad {
            assert!(modal(&j(text), &manifest(), true).is_err(), "{text}");
        }
    }

    #[test]
    fn without_a_user_action_only_a_card_opens() {
        let window = j(r#"{"id":"w","title":"T"}"#);
        assert!(modal(&window, &manifest(), false).is_err());
        let card = j(r#"{"id":"w","title":"T","card":true}"#);
        assert!(modal(&card, &manifest(), false).unwrap().card);
    }

    #[test]
    fn opens_are_limited() {
        let mut recent = VecDeque::new();
        let now = Instant::now();
        assert!((0..OPENS_PER_WINDOW).all(|_| may_open(&mut recent, now)));
        assert!(!may_open(&mut recent, now));
        assert!(may_open(&mut recent, now + OPEN_WINDOW));
    }
}
