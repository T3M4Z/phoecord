//! Channel bookmark settings and the actions of their group editor.

use crate::client_link::ClientLink;

pub const PLUGIN_ID: &str = "channel_tabs";
pub const BOOKMARKS: &str = "bookmarks";
pub const BOOKMARK_GROUPS: &str = "bookmarkGroups";
/// The group to select when the bookmark bar opens.
pub const GROUP_ON_START: &str = "bookmarkGroupOnStart";
pub const MAX_BOOKMARKS: usize = 96;
pub const MAX_BOOKMARK_NAME: usize = 100;
pub const RENAME_BOOKMARK: &str = "rename-bookmark";
pub const NEW_BOOKMARK_NAME: &str = "new-bookmark-name";
pub const SAVE_BOOKMARK_NAME: &str = "save-bookmark-name";
pub const SAVE_BOOKMARK_WITH_NAME: &str = "save-bookmark-name:";
pub const RENAME_BOOKMARK_FAILED: &str = "bookmark-rename-failed";

/// One bookmark.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bookmark {
    /// The server; `None` for a direct message.
    pub guild: Option<u64>,
    pub channel: u64,
    /// What the bar shows; the user may write another one in the settings.
    pub name: String,
}

impl Bookmark {
    /// Reads `<server or @me>/<channel>/<name>` or a Discord link with an optional `| label`.
    /// Without a name the channel's ID is shown.
    pub fn parse(text: &str) -> Option<Bookmark> {
        let text = text.trim();
        let (url, label) = text.split_once('|').unwrap_or((text, ""));
        if let Some(link) = ClientLink::parse(url.trim()) {
            return Some(Bookmark {
                guild: link.guild,
                channel: link.channel,
                name: clean_name(label).unwrap_or_else(|| link.channel.to_string()),
            });
        }
        let mut parts = text.splitn(3, '/');
        let guild = match parts.next()?.trim() {
            "@me" => None,
            id => Some(id.parse().ok().filter(|id| *id != 0)?),
        };
        let channel: u64 = parts.next()?.trim().parse().ok().filter(|id| *id != 0)?;
        let name = parts.next().map(str::trim).filter(|n| !n.is_empty());
        Some(Bookmark {
            guild,
            channel,
            name: name.map_or_else(|| channel.to_string(), str::to_owned),
        })
    }

    fn place(&self) -> String {
        let guild = self.guild.map_or_else(|| "@me".into(), |g| g.to_string());
        format!("{guild}/{}", self.channel)
    }

    /// As the setting keeps it.
    pub fn text(&self) -> String {
        format!("{}/{}", self.place(), self.name)
    }

    /// Replace the label while keeping the copied link or channel destination.
    pub fn rename(text: &str, name: &str) -> Option<String> {
        let name = name.trim();
        if name.is_empty()
            || name.chars().count() > MAX_BOOKMARK_NAME
            || name.chars().any(char::is_control)
        {
            return None;
        }
        let mut bookmark = Self::parse(text)?;
        if bookmark.name == name {
            return Some(text.to_owned());
        }
        let destination = text.split_once('|').map_or(text, |(url, _)| url).trim();
        if ClientLink::parse(destination).is_some() {
            return Some(format!("{destination} | {name}"));
        }
        bookmark.name = name.into();
        Some(bookmark.text())
    }

    /// The link that opens it.
    pub fn link(&self) -> String {
        format!("https://discord.com/channels/{}", self.place())
    }
}

/// Reads a channel ID or a Discord link in a bookmark group's member list.
pub fn group_channel(text: &str) -> Option<u64> {
    let text = text.trim();
    if let Some(link) = ClientLink::parse(text) {
        return Some(link.channel);
    }
    text.parse().ok().filter(|id| *id != 0)
}

/// The bookmarks of a `bookmarks` setting's texts: what does not read as one is left out, and so
/// is a channel that is there twice.
pub fn bookmarks_of<'a>(texts: impl IntoIterator<Item = &'a str>) -> Vec<Bookmark> {
    let mut all: Vec<Bookmark> = Vec::new();
    for one in texts.into_iter().filter_map(Bookmark::parse) {
        if all.len() < MAX_BOOKMARKS && all.iter().all(|b| b.channel != one.channel) {
            all.push(one);
        }
    }
    all
}

/// One line of at most [`MAX_BOOKMARK_NAME`] characters.
pub fn clean_name(name: &str) -> Option<String> {
    let line: String = name
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(MAX_BOOKMARK_NAME)
        .collect();
    let line = line.trim();
    (!line.is_empty()).then(|| line.to_owned())
}

pub const MAX_GROUPS: usize = 64;
pub const EDIT_GROUPS: &str = "bookmark_groups_editor";
pub const EDIT_FAILED: &str = "group-edit-failed";
pub const NEW_GROUP_NAME: &str = "new-group-name";
pub const CREATE_GROUP: &str = "create-group";
pub const CREATE_GROUP_WITH_NAME: &str = "create-group:";
pub const CREATE_FAILED: &str = "group-create-failed";
pub const PICK_GROUP_TO_EDIT: &str = "pick-group-to-edit";
pub const EDIT_GROUP_PREFIX: &str = "edit-group:";
pub const SAVE_GROUP_NAME: &str = "save-group-name";
pub const SAVE_GROUP_WITH_NAME: &str = "save-group-name:";
pub const RENAME_GROUP_FAILED: &str = "group-rename-failed";
pub const REQUEST_REMOVE_GROUP: &str = "request-remove-group";
pub const REMOVE_GROUP: &str = "remove-group";
pub const REMOVE_GROUP_FAILED: &str = "group-remove-failed";
pub const GROUPS_ALIAS: &str = "bookmark_groups";
pub const MAX_GROUP_NAME_BYTES: usize = 96;
const EDITOR: &str = "channel-tabs-groups:";
const GROUP_EDITOR: &str = "channel-tabs-edit-group:";

#[derive(Debug, PartialEq, Eq, Clone)]
pub struct BookmarkGroup {
    pub name: String,
    pub channels: Vec<u64>,
}

fn valid_name(name: &str) -> bool {
    !name.is_empty() && name.len() <= MAX_GROUP_NAME_BYTES && !name.chars().any(char::is_control)
}

fn indexed_groups<'a>(
    rows: impl IntoIterator<Item = &'a str>,
) -> Vec<(usize, &'a str, BookmarkGroup)> {
    let mut groups: Vec<(usize, &str, BookmarkGroup)> = Vec::new();
    for (index, row) in rows.into_iter().enumerate() {
        let Some((name, members)) = row.rsplit_once('=') else {
            continue;
        };
        let name = name.trim();
        if !valid_name(name) || groups.iter().any(|(_, _, group)| group.name == name) {
            continue;
        }
        let mut channels = Vec::new();
        for id in members.split(',').filter_map(group_channel) {
            if !channels.contains(&id) {
                channels.push(id);
                if channels.len() == MAX_BOOKMARKS {
                    break;
                }
            }
        }
        groups.push((
            index,
            members,
            BookmarkGroup {
                name: name.into(),
                channels,
            },
        ));
        if groups.len() == MAX_GROUPS {
            break;
        }
    }
    groups
}

pub fn groups_of<'a>(rows: impl IntoIterator<Item = &'a str>) -> Vec<BookmarkGroup> {
    indexed_groups(rows)
        .into_iter()
        .map(|(_, _, group)| group)
        .collect()
}

/// One new group containing the bookmarked channel. Repeating the same action is a no-op.
pub fn new_group_row<'a>(
    rows: impl IntoIterator<Item = &'a str>,
    name: &str,
    channel: u64,
) -> Result<Option<String>, &'static str> {
    let name = name.trim();
    if !valid_name(name) {
        return Err("invalid bookmark group name");
    }
    let groups = indexed_groups(rows);
    if let Some((_, _, group)) = groups.iter().find(|(_, _, group)| group.name == name) {
        return if group.channels.contains(&channel) {
            Ok(None)
        } else {
            Err("a bookmark group already uses that name")
        };
    }
    if groups.len() >= MAX_GROUPS {
        return Err("the bookmark bar has no room for another group");
    }
    Ok(Some(format!("{name} = {channel}")))
}

pub struct GroupEdit<'a> {
    pub channel: u64,
    group: &'a str,
    include: bool,
}

pub fn group_modal_id(channel: u64) -> String {
    format!("{EDITOR}{channel}")
}

pub fn modal_channel(modal: &str) -> Option<u64> {
    modal
        .strip_prefix(EDITOR)?
        .parse()
        .ok()
        .filter(|id| *id != 0)
}

pub fn group_edit_modal(channel: u64, group: &str) -> String {
    format!("{GROUP_EDITOR}{channel}:{group}")
}

pub fn group_edit_target(modal: &str) -> Option<(u64, &str)> {
    let (channel, group) = modal.strip_prefix(GROUP_EDITOR)?.split_once(':')?;
    let channel = channel.parse().ok().filter(|id| *id != 0)?;
    valid_name(group).then_some((channel, group))
}

pub fn group_row_name(text: &str) -> Option<&str> {
    text.rsplit_once('=').map(|(name, _)| name.trim())
}

/// Keep the current row's place and member spelling when changing its name.
pub fn rename_group_row<'a>(
    rows: impl Iterator<Item = &'a str> + Clone,
    old: &str,
    new: &str,
) -> Result<Option<(usize, String)>, &'static str> {
    let new = new.trim();
    if !valid_name(new) {
        return Err("invalid bookmark group name");
    }
    let (index, members, _) = indexed_groups(rows.clone())
        .into_iter()
        .find(|(_, _, group)| group.name == old)
        .ok_or("the bookmark group no longer exists")?;
    if new == old {
        return Ok(None);
    }
    if rows.filter_map(group_row_name).any(|name| name == new) {
        return Err("a bookmark group already uses that name");
    }
    Ok(Some((index, format!("{new} ={members}"))))
}

impl<'a> GroupEdit<'a> {
    pub fn from_action(modal: &str, action: &'a str) -> Option<Self> {
        let channel = modal_channel(modal)?;
        let (mode, group) = action.split_once(':')?;
        if !valid_name(group) {
            return None;
        }
        let include = match mode {
            "add" => true,
            "remove" => false,
            _ => return None,
        };
        Some(Self {
            channel,
            group,
            include,
        })
    }

    /// Replace only the named row. Repeating an add or removal leaves the row as it is.
    pub fn replacement<'b>(
        &self,
        rows: impl IntoIterator<Item = &'b str>,
    ) -> Result<Option<(usize, String)>, &'static str> {
        let (index, raw, current) = indexed_groups(rows)
            .into_iter()
            .find(|(_, _, group)| group.name == self.group)
            .ok_or("the bookmark group no longer exists")?;
        if current.channels.contains(&self.channel) == self.include {
            return Ok(None);
        }
        if self.include && current.channels.len() >= MAX_BOOKMARKS {
            return Err("the bookmark group is full");
        }
        let mut members: Vec<String> = raw
            .split(',')
            .map(str::trim)
            .filter(|text| !text.is_empty() && group_channel(text) != Some(self.channel))
            .map(str::to_owned)
            .collect();
        if self.include {
            members.push(self.channel.to_string());
        }
        Ok(Some((
            index,
            format!("{} = {}", current.name, members.join(", ")),
        )))
    }
}
