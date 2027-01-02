//! ChannelTabs' bar of bookmarks (4.5.1) as plain data: what `config.toml` says, and the buttons
//! [`crate::hooks::title_bar`] draws. The tabs themselves are Discord's own, in the title bar.
//!
//! The bar is a line of its own under the title bar: [`css`] moves the window's body down by its
//! height. It is drawn with the title bar, before the body, so Discord's windows and menus lie
//! over it.
//!
//! A bookmark's click goes to the plugin with the bookmark's channel ID. The first button
//! keeps the channel on screen, or takes it out: a filled star says it is a bookmark.

use crate::ui::kit::{Node, Press, Tone};
use phoecord_core::channel_bookmarks::{BookmarkGroup, MAX_GROUPS, groups_of};
use phoecord_plugins::channel_tabs::{
    BAR, BOOKMARK_GROUPS, BOOKMARKS, Bookmark, GROUP_ON_START, MAX_BOOKMARKS, PLUGIN_ID,
    bookmarks_of,
};
use phoecord_transport::config::{Config, snake_of};
use std::borrow::Cow;
use std::io::ErrorKind;
use std::path::PathBuf;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime};

/// The bar's element ID (element rules: `#phoecord-bookmark-bar`).
pub const ID: &str = "phoecord-bookmark-bar";
/// How tall Discord's title bar is at 100% zoom: the bar begins under it.
pub const TOP: f32 = 40.0;
/// How tall the bar is.
pub const HEIGHT: f32 = 32.0;
/// The room at its left and right.
pub const SIDE: f32 = 8.0;

/// The rules that make room for the bar and end it at the window's right edge.
pub fn css() -> String {
    format!("#app-body {{ margin-top: {HEIGHT}px; }}\n#{ID} {{ right: {SIDE}px; }}\n")
}

/// The longest name on a button, in characters: many bookmarks have to fit.
const LABEL: usize = 18;
const GROUP_KEYS: usize = MAX_BOOKMARKS + 1;
pub const EDITOR_KEY: usize = GROUP_KEYS + MAX_GROUPS;
/// One range of keys for a loaded bar, including its star and group buttons.
pub const CLICK_SLOTS: usize = EDITOR_KEY + 1;

#[derive(Debug, Default, PartialEq, Eq, Clone)]
pub struct Bar {
    bookmarks: Vec<Bookmark>,
    groups: Vec<BookmarkGroup>,
    initial_group: Option<String>,
}

impl Bar {
    pub fn group_at(&self, key: usize) -> Option<&str> {
        let index = key.checked_sub(GROUP_KEYS)?;
        self.groups.get(index).map(|group| group.name.as_str())
    }

    pub fn has_group(&self, name: &str) -> bool {
        self.groups.iter().any(|group| group.name == name)
    }

    pub fn has_bookmark(&self, channel: u64) -> bool {
        self.bookmarks
            .iter()
            .any(|bookmark| bookmark.channel == channel)
    }

    pub fn can_edit_groups(&self, channel: u64) -> bool {
        !self.groups.is_empty() || self.has_bookmark(channel)
    }

    pub fn initial_group(&self) -> Option<&str> {
        self.initial_group.as_deref()
    }

    /// Recognize a single name change when the groups keep their order and members.
    pub fn renamed_group<'old, 'new>(
        &'old self,
        next: &'new Self,
    ) -> Option<(&'old str, &'new str)> {
        if self.groups.len() != next.groups.len() {
            return None;
        }
        let mut changed = self
            .groups
            .iter()
            .zip(&next.groups)
            .filter(|(old, new)| old != new);
        let (old, new) = changed.next()?;
        if old.name == new.name || old.channels != new.channels || changed.next().is_some() {
            return None;
        }
        Some((&old.name, &new.name))
    }

    /// Keep each bookmark's click key tied to its place in the full list, even
    /// when a group shows only some bookmarks or shows them in a different order.
    fn visible(&self, selected: Option<&str>) -> Vec<(usize, &Bookmark)> {
        if let Some(group) = self
            .groups
            .iter()
            .find(|group| Some(group.name.as_str()) == selected)
        {
            return group
                .channels
                .iter()
                .filter_map(|channel| {
                    self.bookmarks
                        .iter()
                        .enumerate()
                        .find(|(_, b)| b.channel == *channel)
                })
                .collect();
        }
        self.bookmarks.iter().enumerate().collect()
    }

    pub fn channel_at(&self, key: usize, selected: Option<&str>) -> Option<u64> {
        self.visible(selected)
            .into_iter()
            .find_map(|(i, b)| (i + 1 == key).then_some(b.channel))
    }
}

/// The bar as the config has it: `None` while the plugin or the bar is off.
pub fn bar_of(config: &Config) -> Option<Bar> {
    if !config.is_enabled(PLUGIN_ID) {
        return None;
    }
    let table = config.plugins.get(PLUGIN_ID);
    let get = |key: &str| table.and_then(|t| t.get(key).or_else(|| t.get(&snake_of(key))));
    if get(BAR).and_then(toml::Value::as_bool) == Some(false) {
        return None;
    }
    let texts = |key| {
        get(key)
            .and_then(toml::Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(toml::Value::as_str)
    };
    let groups = groups_of(texts(BOOKMARK_GROUPS));
    let initial_group = get(GROUP_ON_START)
        .and_then(toml::Value::as_str)
        .map(str::trim)
        .filter(|name| groups.iter().any(|group| group.name == *name))
        .map(str::to_owned);
    Some(Bar {
        bookmarks: bookmarks_of(texts(BOOKMARKS)),
        groups,
        initial_group,
    })
}

fn label(name: &str) -> String {
    if name.chars().count() <= LABEL {
        return name.to_owned();
    }
    let cut: String = name.chars().take(LABEL - 1).collect();
    format!("{}\u{2026}", cut.trim_end())
}

/// Keep both ends of a long group path when it must fit in the title bar.
fn group_label(name: &str, full: bool) -> Cow<'_, str> {
    let len = name.chars().count();
    if full || len <= LABEL {
        return Cow::Borrowed(name);
    }
    let suffix = LABEL / 2;
    let prefix = LABEL - suffix - 1;
    let head_end = name.char_indices().nth(prefix).map_or(0, |(at, _)| at);
    let tail_start = name
        .char_indices()
        .nth(len - suffix)
        .map_or(0, |(at, _)| at);
    Cow::Owned(format!(
        "{}…{}",
        name[..head_end].trim_end(),
        name[tail_start..].trim_start()
    ))
}

/// The bar's buttons with `shown` on screen; the clicks are `first` for the star and the places
/// after it for the bookmarks. The scrolling line has room for full group names.
pub fn nodes(
    bar: &Bar,
    selected: Option<&str>,
    shown: Option<u64>,
    first: usize,
    full_group_names: bool,
    editor_label: Option<&str>,
) -> Vec<Node> {
    let is_shown = |b: &Bookmark| Some(b.channel) == shown;
    let is_bookmarked = shown.is_some_and(|channel| bar.has_bookmark(channel));
    let star = if is_bookmarked {
        "\u{2605}"
    } else {
        "\u{2606}"
    };
    let button = |text: String, tone, key: usize| {
        Node::button(
            text,
            tone,
            Press {
                id: format!("bookmark-{key}"),
                key: first + key,
            },
        )
    };
    let tone = |b| {
        if is_shown(b) {
            Tone::Accent
        } else {
            Tone::Text
        }
    };
    std::iter::once(button(star.into(), Tone::Text, 0))
        .chain(
            editor_label
                .filter(|_| shown.is_some_and(|channel| bar.can_edit_groups(channel)))
                .map(|name| button(name.into(), Tone::Text, EDITOR_KEY)),
        )
        .chain(bar.groups.iter().enumerate().map(|(i, group)| {
            let active = Some(group.name.as_str()) == selected;
            let text = format!(
                "{} {}",
                if active { "▾" } else { "▸" },
                group_label(&group.name, full_group_names)
            );
            button(
                text,
                if active { Tone::Accent } else { Tone::Text },
                GROUP_KEYS + i,
            )
        }))
        .chain(
            bar.visible(selected)
                .into_iter()
                .map(|(i, b)| button(label(&b.name), tone(b), i + 1)),
        )
        .collect()
}

/// Coarse filesystem clocks can give two equal-sized configs the same modification time.
const CONFIG_RECHECK: Duration = Duration::from_secs(3);

#[derive(Default)]
struct Kept {
    stamp: Option<(SystemTime, u64)>,
    bar: Option<Bar>,
    checked: Option<Instant>,
}

/// Follows a `config.toml`; without one there is no bar.
#[derive(Default)]
pub struct Follower {
    path: Option<PathBuf>,
    kept: Mutex<Kept>,
}

impl Follower {
    pub fn of(path: PathBuf) -> Follower {
        Follower {
            path: Some(path),
            kept: Mutex::default(),
        }
    }

    /// Whether the plugin is on in the file now, with or without its bar.
    pub fn tabs(&self) -> bool {
        let config = self.path.as_ref().and_then(|p| Config::load(p).ok());
        config.is_some_and(|c| c.is_enabled(PLUGIN_ID))
    }

    /// The last readable config while the file exists.
    pub fn look(&self) -> Option<Bar> {
        self.look_at(Instant::now())
    }

    fn look_at(&self, now: Instant) -> Option<Bar> {
        let path = self.path.as_ref()?;
        let mut kept = self.kept.lock().unwrap_or_else(PoisonError::into_inner);
        let metadata = match std::fs::metadata(path) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == ErrorKind::NotFound => {
                *kept = Kept::default();
                return None;
            }
            Err(_) => return kept.bar.clone(),
        };
        let stamp = metadata.modified().ok().map(|time| (time, metadata.len()));
        let recheck = kept.bar.is_some()
            && kept
                .checked
                .is_some_and(|checked| now.saturating_duration_since(checked) >= CONFIG_RECHECK);
        if stamp.is_none() || stamp != kept.stamp || recheck {
            kept.checked = Some(now);
            if let Ok(config) = Config::load(path) {
                kept.stamp = stamp;
                kept.bar = bar_of(&config);
            }
        }
        kept.bar.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config(text: &str) -> Config {
        toml::from_str(text).unwrap()
    }

    fn ungrouped(texts: &[&str]) -> Bar {
        Bar {
            bookmarks: bookmarks_of(texts.iter().copied()),
            ..Bar::default()
        }
    }

    #[test]
    fn the_bar_is_there_while_the_plugin_and_its_setting_are_on() {
        assert_eq!(bar_of(&config("")), None);
        let on = "[plugins.channel_tabs]\nenabled = true\n";
        assert_eq!(bar_of(&config(on)), Some(Bar::default()));
        assert_eq!(bar_of(&config(&format!("{on}bookmarkBar = false"))), None);
        let kept = bar_of(&config(&format!(
            "{on}bookmarks = [\"1/2/general\", \"no\", \"@me/3/Ann\"]"
        )));
        let names: Vec<String> = kept
            .unwrap()
            .bookmarks
            .into_iter()
            .map(|b| b.name)
            .collect();
        assert_eq!(names, ["general", "Ann"]);
    }

    #[test]
    fn the_rules_are_read_whole() {
        use crate::theme::elements::Elements;
        let read = Elements::parse(&[css()], &std::collections::BTreeMap::new());
        assert!(read.problems.is_empty(), "{:?}", read.problems);
        assert_eq!(read.dark.rules.len(), 2);
    }

    #[test]
    fn the_bar_follows_writes_and_removal_and_keeps_the_last_readable_config() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let write = |text: &str, secs: u64| {
            std::fs::write(&path, text).unwrap();
            let file = std::fs::File::options().write(true).open(&path).unwrap();
            file.set_modified(SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(secs))
                .unwrap();
        };
        assert_eq!(Follower::default().look(), None);
        let bar = Follower::of(path.clone());
        assert_eq!(bar.look(), None);
        let on = "[plugins.channel_tabs]\nenabled = true\nbookmarks = [\"1/2/a\"]\n";
        write(on, 1_000);
        assert_eq!(bar.look(), Some(ungrouped(&["1/2/a"])));
        write("[plugins", 2_000);
        assert_eq!(bar.look(), Some(ungrouped(&["1/2/a"])));
        write(&on.replace("1/2/a", "1/3/b"), 3_000);
        assert_eq!(bar.look(), Some(ungrouped(&["1/3/b"])));
        write(&on.replace("1/2/a", "1/4/Longer name"), 3_000);
        assert_eq!(bar.look(), Some(ungrouped(&["1/4/Longer name"])));
        std::fs::remove_file(&path).unwrap();
        assert_eq!(bar.look(), None);
        write(&on.replace("1/2/a", "1/5/Another one"), 3_000);
        assert_eq!(bar.look(), Some(ungrouped(&["1/5/Another one"])));
    }

    #[test]
    fn the_active_bar_rechecks_equal_sized_writes_with_the_same_timestamp() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let stamp = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000);
        let write = |name| {
            std::fs::write(
                &path,
                format!("[plugins.channel_tabs]\nenabled = true\nbookmarks = [\"1/2/{name}\"]\n"),
            )
            .unwrap();
            let file = std::fs::File::options().write(true).open(&path).unwrap();
            file.set_modified(stamp).unwrap();
        };
        let now = Instant::now();
        let follower = Follower::of(path.clone());
        write("old");
        assert_eq!(follower.look_at(now), Some(ungrouped(&["1/2/old"])));
        write("new");
        assert_eq!(follower.look_at(now), Some(ungrouped(&["1/2/old"])));
        assert_eq!(
            follower.look_at(now + CONFIG_RECHECK),
            Some(ungrouped(&["1/2/new"]))
        );
    }

    #[test]
    fn the_star_and_the_bookmark_say_what_is_on_screen() {
        let bar = ungrouped(&["1/2/general", "@me/3/a very long name of a channel"]);
        let texts = |shown| -> Vec<String> {
            nodes(&bar, None, shown, 0, true, None)
                .iter()
                .flat_map(Node::texts)
                .map(str::to_owned)
                .collect()
        };
        assert_eq!(texts(None)[0], "\u{2606}");
        assert_eq!(texts(Some(9))[0], "\u{2606}");
        assert_eq!(texts(Some(3))[0], "\u{2605}");
        assert_eq!(texts(None)[1], "general");
        assert!(texts(None)[2].chars().count() <= LABEL);
        assert!(texts(None)[2].ends_with('\u{2026}'));
    }

    #[test]
    fn each_button_has_a_key_and_each_bookmark_has_a_channel() {
        let bar = ungrouped(&["1/2/a", "1/3/b"]);
        let nodes = nodes(&bar, None, None, 40, true, None);
        let keys: Vec<usize> = nodes
            .iter()
            .flat_map(Node::presses)
            .map(|p| p.key)
            .collect();
        assert_eq!(keys, [40, 41, 42]);
        assert_eq!(bar.channel_at(0, None), None);
        assert_eq!(bar.channel_at(1, None), Some(2));
        assert_eq!(bar.channel_at(2, None), Some(3));
        assert_eq!(bar.channel_at(3, None), None);
    }

    #[test]
    fn the_editor_button_is_available_for_a_bookmark_or_an_existing_group() {
        let has_editor = |bar: &Bar, shown, label| {
            nodes(bar, None, shown, 0, true, label)
                .iter()
                .flat_map(Node::presses)
                .any(|press| press.key == EDITOR_KEY)
        };
        let bar = ungrouped(&["1/2/general"]);
        assert!(has_editor(&bar, Some(2), Some("Bookmark groups")));
        assert!(!has_editor(&bar, Some(3), Some("Bookmark groups")));
        assert!(!has_editor(&bar, Some(2), None));

        let bar = bar_of(&config(
            "[plugins.channel_tabs]\nenabled = true\nbookmarkGroups = ['Empty = ']",
        ))
        .unwrap();
        assert!(has_editor(&bar, Some(3), Some("Bookmark groups")));
    }

    #[test]
    fn bookmark_groups_use_channel_ids_and_keep_the_original_click_keys() {
        let bar = bar_of(&config(
            r#"
            [plugins.channel_tabs]
            enabled = true
            bookmarks = ["1/2/general", "https://discord.com/channels/1/3 | releases", "@me/4/Friend"]
            bookmark_groups = ["Work = https://discord.com/channels/1/3, 2, 3, 0", "DMs = discord://-/channels/@me/4, 99", "Work = 4", "bad"]
        "#,
        ))
        .unwrap();
        let keys = |group| {
            nodes(&bar, group, None, 0, true, None)
                .iter()
                .flat_map(Node::presses)
                .map(|p| p.key)
                .collect::<Vec<_>>()
        };
        assert_eq!(bar.group_at(GROUP_KEYS), Some("Work"));
        assert_eq!(bar.group_at(GROUP_KEYS + 1), Some("DMs"));
        assert_eq!(keys(Some("Work")), [0, GROUP_KEYS, GROUP_KEYS + 1, 2, 1]);
        assert_eq!(keys(Some("DMs")), [0, GROUP_KEYS, GROUP_KEYS + 1, 3]);
        assert_eq!(keys(None), [0, GROUP_KEYS, GROUP_KEYS + 1, 1, 2, 3]);
        assert_eq!(bar.channel_at(3, Some("DMs")), Some(4));
        assert_eq!(bar.channel_at(1, Some("DMs")), None);
    }

    #[test]
    fn nested_group_names_remain_distinguishable() {
        let bar = bar_of(&config(r#"
            [plugins.channel_tabs]
            enabled = true
            bookmarkGroups = ["Длинное название проекта / Design = 2", "Длинное название проекта / Releases = 3"]
        "#)).unwrap();
        let labels = |full| {
            nodes(&bar, None, None, 0, full, None)
                .iter()
                .flat_map(Node::texts)
                .map(str::to_owned)
                .collect::<Vec<_>>()
        };
        assert_eq!(
            &labels(true)[1..],
            [
                "▸ Длинное название проекта / Design",
                "▸ Длинное название проекта / Releases",
            ]
        );
        let short = labels(false);
        assert!(short[1].ends_with("Design"));
        assert!(short[2].ends_with("Releases"));
        assert!(
            short[1..]
                .iter()
                .all(|text| text.chars().count() <= LABEL + 2)
        );
    }
}
