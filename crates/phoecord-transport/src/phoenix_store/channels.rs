//! Account-specific, read-only lookups for the native channel tabs. An id from
//! the rendered pane is authoritative. The cache supplies its route and label,
//! never a guess about which channel, account or server the user is viewing.

use rusqlite::{Connection, OpenFlags};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// A text destination as last cached by Phoenix. Names stay in memory.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Channel {
    pub guild: Option<u64>,
    pub group_dm: bool,
    pub icon: Option<String>,
    pub guild_name: Option<String>,
    pub name: Option<String>,
    pub unread: bool,
    pub mentions: u32,
}

pub struct Channels {
    db: Connection,
    account: u64,
}

/// Phoenix 2.0.x may move the switcher's preference to roaming storage.
/// Only PhoeCord's own default Windows install uses the shared roaming
/// folder. Kept builds and portable installs can specify their own pair.
fn roaming_dir(
    files: &Path,
    explicit: Option<PathBuf>,
    local: Option<PathBuf>,
    appdata: Option<PathBuf>,
) -> Option<PathBuf> {
    explicit.or_else(|| {
        (files == local?.join("DiscordPhoenix")).then_some(appdata?.join("DiscordPhoenix"))
    })
}

fn preference(files: &Path, roaming: Option<&Path>) -> Option<u64> {
    // Read only preferences, never credentials, sessions or the most
    // recently used cache. An old device preference can survive migration.
    ["roaming_prefs.json", "device_prefs.json"]
        .into_iter()
        .flat_map(|name| {
            [Some(files), roaming]
                .into_iter()
                .flatten()
                .map(move |d| d.join(name))
        })
        .find_map(|path| super::account_in(&path)?.parse().ok())
}

pub fn preferred_account(files: &Path) -> Option<u64> {
    let env = |name| {
        std::env::var_os(name)
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
    };
    let roaming = roaming_dir(
        files,
        env("LIBDISCORD_ROAMING_DIR"),
        cfg!(windows).then(|| env("LOCALAPPDATA")).flatten(),
        cfg!(windows).then(|| env("APPDATA")).flatten(),
    );
    preference(files, roaming.as_deref())
}

fn id(value: &Value) -> Option<u64> {
    value
        .as_u64()
        .or_else(|| value.as_str()?.parse().ok())
        .filter(|&v| v != 0)
}

/// Native controls are single-line. Keep names short and remove direction
/// overrides so a name cannot visually move badges or the close button.
fn label(value: &Value) -> Option<String> {
    let name: String = value
        .as_str()?
        .chars()
        .filter(|c| {
            !c.is_control() && !matches!(*c, '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
        .take(80)
        .collect();
    let name = name.trim();
    (!name.is_empty()).then(|| name.to_owned())
}

fn cdn(kind: &str, owner: u64, hash: &Value) -> Option<String> {
    let hash = hash.as_str()?;
    let digits = hash.strip_prefix("a_").unwrap_or(hash);
    (digits.len() == 32 && digits.bytes().all(|b| b.is_ascii_hexdigit()))
        .then(|| format!("https://cdn.discordapp.com/{kind}/{owner}/{hash}.png?size=64"))
}

impl Channels {
    /// Only the specified account. Do not use the most recently modified
    /// database, even if this one is missing or busy. Call off the UI thread.
    pub fn open(files: &Path, account: u64) -> Option<Self> {
        let path = files
            .join("store")
            .join(account.to_string())
            .join("cache.sqlite");
        let db = Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )
        .ok()?;
        db.busy_timeout(Duration::from_millis(30)).ok()?;
        Some(Self { db, account })
    }

    fn row(&self, sql: &str, key: &str) -> Option<Value> {
        let text: String = self
            .db
            .prepare_cached(sql)
            .ok()?
            .query_row([key], |r| r.get(0))
            .ok()?;
        serde_json::from_str(&text).ok()
    }

    /// A user menu can carry the active chat, unrelated to this recipient.
    /// Only accept a unique one-to-one DM in this account's bounded cache scan.
    pub fn dm_for(&self, user: u64) -> Option<u64> {
        if user == self.account || user == 0 {
            return None;
        }
        let mut query=self.db.prepare("SELECT k, CAST(v AS TEXT) FROM channels WHERE k >= '00000000000000000000:' AND k < '00000000000000000000;' AND length(v)<=65536 LIMIT 1025").ok()?;
        let mut rows = query.query([]).ok()?;
        let mut found = None;
        for _ in 0..=1024 {
            let Some(row) = rows.next().ok()? else {
                return found;
            };
            let text: String = row.get(1).ok()?;
            let Ok(v) = serde_json::from_str::<Value>(&text) else {
                continue;
            };
            if v["type"] != 1 {
                continue;
            }
            let mut peers = ["recipient_ids", "recipients"]
                .iter()
                .filter_map(|k| v[*k].as_array())
                .flatten()
                .filter_map(|v| id(v).or_else(|| id(&v["id"])))
                .filter(|p| *p != self.account);
            if peers.next() != Some(user) || peers.any(|p| p != user) {
                continue;
            }
            let channel = id(&v["id"])?;
            if row.get::<_, String>(0).ok()? != format!("00000000000000000000:{channel:020}")
                || found.replace(channel).is_some()
            {
                return None;
            }
        }
        None
    }

    fn guild(&self, guild: u64) -> Option<Value> {
        let data = self.row(
            "SELECT CAST(v AS TEXT) FROM guilds WHERE k = ?1 AND length(v) <= 262144",
            &format!("{guild:020}"),
        )?;
        (data["id"].is_null() || id(&data["id"]) == Some(guild)).then_some(data)
    }

    // Phoenix can keep IDs and embedded recipients simultaneously. Join by
    // validated user ID, never by position, and prefer explicit channel names.
    fn direct(&self, channel: u64, data: &Value) -> (Option<String>, Option<String>) {
        let group = data["type"].as_u64() == Some(3);
        let name = label(&data["name"]);
        let mut icon = group
            .then(|| cdn("channel-icons", channel, &data["icon"]))
            .flatten();
        if group && name.is_some() {
            return (name, icon);
        }
        let embedded = data["recipients"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default();
        let mut seen = Vec::new();
        let mut names = Vec::new();
        let user_id = |v: &Value| id(v).or_else(|| id(&v["id"]));
        for entry in data["recipient_ids"]
            .as_array()
            .into_iter()
            .flatten()
            .take(10)
            .chain(embedded.iter().take(10))
        {
            let Some(user) = user_id(entry) else { continue };
            if user == self.account || seen.contains(&user) {
                continue;
            }
            seen.push(user);
            let peer = embedded
                .iter()
                .take(10)
                .find(|v| user_id(v) == Some(user))
                .unwrap_or(entry);
            let cached = self
                .row(
                    "SELECT CAST(v AS TEXT) FROM users WHERE k = ?1 AND length(v) <= 65536",
                    &format!("{user:020}"),
                )
                .filter(|v| id(&v["id"]) == Some(user))
                .unwrap_or_default();
            if let Some(display) = label(&peer["global_name"])
                .or_else(|| label(&cached["global_name"]))
                .or_else(|| label(&peer["username"]))
                .or_else(|| label(&cached["username"]))
            {
                names.push(display);
            }
            if !group {
                // Embedded recipients may predate the current user record.
                let avatar = cached.get("avatar").unwrap_or(&peer["avatar"]);
                icon = cdn("avatars", user, avatar).or_else(|| {
                    Some(format!(
                        "https://cdn.discordapp.com/embed/avatars/{}.png",
                        (user >> 22) % 6
                    ))
                });
                break;
            }
            if names.len() == 3 {
                break;
            }
        }
        (
            name.or_else(|| (!names.is_empty()).then(|| names.join(", "))),
            icon,
        )
    }

    /// Phoenix keys channels by two zero-padded snowflakes. Use a direct key
    /// for known routes (zero server for DMs). A new pane without a server
    /// hint needs one suffix lookup. Validate both the key and its payload.
    pub fn get(&self, channel: u64, server: Option<u64>) -> Option<Channel> {
        let (sql, key) = match server {
            Some(guild) => (
                "SELECT k, CAST(v AS TEXT) FROM channels WHERE k = ?1 AND length(v) <= 262144",
                format!("{guild:020}:{channel:020}"),
            ),
            None => (
                "SELECT k, CAST(v AS TEXT) FROM channels WHERE k LIKE ?1 AND length(v) <= 262144 LIMIT 1",
                format!("%:{channel:020}"),
            ),
        };
        let (found, text): (String, String) = self
            .db
            .prepare_cached(sql)
            .ok()?
            .query_row([key], |r| Ok((r.get(0)?, r.get(1)?)))
            .ok()?;
        let data: Value = serde_json::from_str(&text).ok()?;
        let (prefix, suffix) = found.split_once(':')?;
        let guild = prefix.parse::<u64>().ok()?;
        if id(&data["id"]) != Some(channel)
            || suffix.parse::<u64>().ok() != Some(channel)
            || (!data["guild_id"].is_null() && id(&data["guild_id"]) != Some(guild))
        {
            return None;
        }
        let guild = match (guild, data["type"].as_u64()?) {
            (0, 1 | 3) => None,
            (1.., 0 | 5 | 10..=12) => Some(guild),
            _ => return None,
        };
        let (name, dm_icon) = if guild.is_some() {
            (label(&data["name"]), None)
        } else {
            self.direct(channel, &data)
        };
        let read = self
            .row(
                "SELECT CAST(v AS TEXT) FROM read_states WHERE k = ?1 AND length(v) <= 65536",
                &format!("{channel:020}"),
            )
            .unwrap_or_default();
        let latest = id(&read["last_message_id"]).max(id(&data["last_message_id"]));
        let unread = id(&read["ack_message_id"])
            .zip(latest)
            .is_some_and(|(ack, last)| last > ack);
        let mentions = read["mention_count"].as_u64().unwrap_or_default().min(100) as u32;
        let server = guild.and_then(|g| self.guild(g));
        let icon = match guild {
            Some(g) => server.as_ref().and_then(|v| {
                cdn("icons", g, &v["icon"]).or_else(|| cdn("icons", g, &v["properties"]["icon"]))
            }),
            None => dm_icon,
        };
        Some(Channel {
            group_dm: data["type"].as_u64() == Some(3),
            icon,
            guild,
            guild_name: server
                .as_ref()
                .and_then(|v| label(&v["name"]).or_else(|| label(&v["properties"]["name"]))),
            name,
            unread,
            mentions,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn roaming_switcher_wins_over_stale_device_prefs_only_for_its_own_install() {
        let local = super::super::tests::folder("tabs-prefs");
        let files = local.join("DiscordPhoenix");
        let appdata = local.join("AppData");
        let roaming = appdata.join("DiscordPhoenix");
        let other = local.join("DiscordCanary/phoenix");
        let dirs = |files, explicit| {
            roaming_dir(files, explicit, Some(local.clone()), Some(appdata.clone()))
        };
        assert_eq!(dirs(&other, None), None);
        assert_eq!(dirs(&files, None), Some(roaming.clone()));
        assert_eq!(dirs(&other, Some(other.clone())), Some(other.clone()));
        std::fs::create_dir_all(&files).unwrap();
        std::fs::create_dir_all(&roaming).unwrap();
        std::fs::write(
            files.join("device_prefs.json"),
            br#"{"desktop.main_account":"1"}"#,
        )
        .unwrap();
        let prefs = roaming.join("roaming_prefs.json");
        std::fs::write(&prefs, br#"{"desktop.main_account":"2"}"#).unwrap();
        assert_eq!(preference(&files, None), Some(1));
        assert_eq!(preference(&files, Some(&roaming)), Some(2));
        std::fs::write(&prefs, br#"{"desktop.main_account":"../2"}"#).unwrap();
        assert_eq!(preference(&files, Some(&roaming)), Some(1));
        std::fs::remove_dir_all(local).unwrap();
    }

    #[test]
    fn exact_account_and_validated_routes_with_optional_names_and_badges() {
        let files = super::super::tests::folder("tabs");
        let store = files.join("store/42");
        std::fs::create_dir_all(&store).unwrap();
        let db = Connection::open(store.join("cache.sqlite")).unwrap();
        let write = |table, key: String, data: Value| {
            db.execute(
                &format!("INSERT OR REPLACE INTO {table} VALUES (?1, ?2)"),
                rusqlite::params![key, data.to_string().as_bytes()],
            )
            .unwrap();
        };
        for table in ["channels", "users", "read_states", "guilds"] {
            db.execute(
                &format!(
                    "CREATE TABLE {table} (k TEXT PRIMARY KEY, v BLOB NOT NULL) WITHOUT ROWID"
                ),
                [],
            )
            .unwrap();
        }
        let insert =
            |guild, channel, data| write("channels", format!("{guild:020}:{channel:020}"), data);
        insert(
            7,
            9,
            json!({"id":"9","guild_id":"7","type":0,"name":"  gen\n\u{202e}eral  ","last_message_id":"15"}),
        );
        insert(0, 5, json!({"id":5,"type":1,"recipient_ids":["42","3"]}));
        insert(
            0,
            6,
            json!({"id":6,"type":3,"recipients":[{"id":"4","username":"J"},{"id":"3"}]}),
        );
        insert(0, 7, json!({"id":7,"type":3,"name":"Our DM"}));
        write(
            "read_states",
            format!("{:020}", 9),
            json!({"ack_message_id":"12","mention_count":3}),
        );
        assert!(Channels::open(&files, 43).is_none());
        assert!(!files.join("store/43").exists());
        let cache = Channels::open(&files, 42).unwrap();
        assert_eq!(cache.get(9, None).unwrap().guild_name, None);
        write(
            "guilds",
            format!("{:020}", 7),
            json!({"id":"8","name":"wrong"}),
        );
        assert_eq!(cache.get(9, None).unwrap().guild_name, None);
        write(
            "guilds",
            format!("{:020}", 7),
            json!({"id":"7","properties":{"name":"PhoeCord"}}),
        );
        let general = Channel {
            group_dm: false,
            guild: Some(7),
            icon: None,
            guild_name: Some("PhoeCord".into()),
            name: Some("general".into()),
            unread: true,
            mentions: 3,
        };
        assert_eq!(cache.get(9, None), Some(general.clone()));
        assert_eq!(cache.get(9, Some(7)), Some(general));
        assert!(cache.get(9, Some(0)).is_none());
        assert_eq!(cache.get(5, Some(0)).unwrap().name, None);
        write(
            "users",
            format!("{:020}", 3),
            json!({"id":"3","username":"test","global_name":"Вася"}),
        );
        assert_eq!(cache.get(5, None).unwrap().name.as_deref(), Some("Вася"));
        assert_eq!(cache.get(6, None).unwrap().name.as_deref(), Some("J, Вася"));
        assert_eq!(cache.get(7, None).unwrap().name.as_deref(), Some("Our DM"));
        insert(
            0,
            11,
            json!({"id":11, "type":1, "recipient_ids":["42","19"],
            "recipients":[{"id":19,"global_name":"Ира","avatar":"0123456789abcdef0123456789abcdef"}]}),
        );
        assert_eq!(cache.dm_for(19), Some(11));
        assert_eq!(cache.dm_for(42), None);
        let peer = cache.get(11, None).unwrap();
        assert_eq!(peer.name.as_deref(), Some("Ира"));
        assert!(peer.icon.unwrap().contains("/avatars/19/"));
        write(
            "users",
            format!("{:020}", 19),
            json!({"id":19,"avatar":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"}),
        );
        assert!(
            cache
                .get(11, None)
                .unwrap()
                .icon
                .unwrap()
                .contains("/aaaaaaaa")
        );
        write(
            "users",
            format!("{:020}", 19),
            json!({"id":19,"avatar":null}),
        );
        assert!(
            cache
                .get(11, None)
                .unwrap()
                .icon
                .unwrap()
                .contains("/embed/avatars/")
        );
        assert!(cache.get(6, None).unwrap().group_dm);
        insert(
            0,
            12,
            json!({"id":12, "type":3,"recipient_ids":["42","3","19"],
            "recipients":[{"id":19,"username":"Ann"},{"id":3,"username":"Other"}]}),
        );
        assert_eq!(
            cache.get(12, None).unwrap().name.as_deref(),
            Some("Вася, Ann")
        );
        insert(
            0,
            13,
            json!({"id":13, "type":3,"recipient_ids":[], "recipients":[{"id":19,"username":"Ann"}]}),
        );
        assert_eq!(cache.get(13, None).unwrap().name.as_deref(), Some("Ann"));
        for bad in [
            json!({"id":"8","guild_id":"7","type":0}),
            json!({"id":"9","guild_id":"8","type":0}),
            json!({"id":"9","guild_id":"7","type":2}),
            json!({"id":"9","type":1}),
            json!(null),
        ] {
            insert(7, 9, bad);
            assert!(cache.get(9, None).is_none());
        }
        drop((db, cache));
        std::fs::remove_dir_all(files).unwrap();
    }
}

#[test]
fn icon_paths_accept_only_discord_asset_hashes() {
    assert_eq!(
        cdn(
            "icons",
            17,
            &Value::from("a_0123456789abcdef0123456789abcdef")
        )
        .unwrap(),
        "https://cdn.discordapp.com/icons/17/a_0123456789abcdef0123456789abcdef.png?size=64"
    );
    for invalid in [
        "",
        "../bad",
        "https://example.com/avatar",
        "0000000000000000000000000000000/",
    ] {
        assert_eq!(cdn("avatars", 17, &Value::from(invalid)), None);
    }
}
