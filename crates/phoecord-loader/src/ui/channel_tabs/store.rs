//! Loader-owned session files. The proxy also has a plugin store, so its
//! kv.json is never written here. All I/O runs on the ChannelTabs worker.

use super::{Book, LIMIT, Route};
use serde::{Deserialize, Serialize};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

const MAX_BYTES: u64 = 768 * 1024;

#[derive(Deserialize, Serialize)]
struct SessionFile {
    version: u8,
    account: u64,
    #[serde(flatten)]
    book: Book,
}

#[derive(Deserialize)]
struct FileV1 {
    account: u64,
    channels: Vec<Route>,
    selected: Option<u64>,
}

fn invalid() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "invalid or incompatible channel tabs",
    )
}

fn decode(bytes: &[u8], account: u64) -> io::Result<Book> {
    let mut value: serde_json::Value = serde_json::from_slice(bytes)?;
    let book = match value["version"].as_u64() {
        Some(1) => {
            // The flat import format uses channel ids for selection. Format
            // 2 addresses individual copies of a channel with stable slots.
            let old: FileV1 = serde_json::from_value(value)?;
            if old.account != account || old.channels.len() > usize::from(LIMIT) {
                return Err(invalid());
            }
            let mut book = Book::default();
            for route in old.channels {
                let slot = book
                    .insert(route, book.tabs.len(), false)
                    .ok_or_else(invalid)?;
                if Some(route.channel) == old.selected && book.selected.is_none() {
                    book.selected = Some(slot);
                }
            }
            book
        }
        Some(2..=9) => {
            // RC8 displayed members by favourite order, independently of assignment order.
            if value["version"].as_u64() < Some(4) {
                let ids: Vec<_> = value["favorites"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|r| r["channel"].clone())
                    .collect();
                if let Some(groups) = value.get_mut("groups").and_then(|v| v.as_array_mut()) {
                    for g in groups {
                        let members = g
                            .get_mut("members")
                            .and_then(|v| v.as_array_mut())
                            .ok_or_else(invalid)?;
                        if members.len() > LIMIT as usize || members.iter().any(|m| !m.is_u64()) {
                            return Err(invalid());
                        }
                        members.sort_by_key(|c| ids.iter().position(|i| i == c));
                        for m in members {
                            *m = serde_json::json!({"Channel":m});
                        }
                    }
                }
            }
            if value["version"].as_u64() < Some(5) {
                // Legacy channel references are unique. Reject missing and ambiguous IDs.
                let mut ids = std::collections::HashMap::new();
                for (i, r) in value["favorites"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .enumerate()
                {
                    if i >= LIMIT as usize
                        || ids
                            .insert(r["channel"].as_u64().ok_or_else(invalid)?, i)
                            .is_some()
                    {
                        return Err(invalid());
                    }
                }
                let convert = |entries: &mut Vec<serde_json::Value>| -> io::Result<()> {
                    for e in entries {
                        if let Some(id) = e.get("Channel") {
                            if e.as_object().is_none_or(|o| o.len() != 1) {
                                return Err(invalid());
                            }
                            let i = ids
                                .get(&id.as_u64().ok_or_else(invalid)?)
                                .ok_or_else(invalid)?;
                            *e = serde_json::json!({"Bookmark":i});
                        } else if e.get("Bookmark").is_some() {
                            return Err(invalid());
                        }
                    }
                    Ok(())
                };
                if let Some(order) = value.get_mut("order").and_then(|v| v.as_array_mut()) {
                    convert(order)?;
                }
                if let Some(groups) = value.get_mut("groups").and_then(|v| v.as_array_mut()) {
                    for (i, g) in groups.iter_mut().enumerate() {
                        convert(
                            g.get_mut("members")
                                .and_then(|v| v.as_array_mut())
                                .ok_or_else(invalid)?,
                        )?;
                        g["uid"] = serde_json::json!(i + 1);
                    }
                }
            }
            let saved: SessionFile = serde_json::from_value(value.clone())?;
            if saved.account != account {
                return Err(invalid());
            }
            let mut book = saved.book;
            if saved.version < 9 {
                book.defaults = Default::default();
                book.prefs = Default::default();
                for s in &mut book.others {
                    s.prefs = Default::default();
                }
            }
            if saved.version < 8 {
                book.local.clear();
                book.shelf = super::Shelf::Shared;
            }
            if let Some(dividers) = value.get("dividers") {
                let legacy: Vec<u8> = serde_json::from_value(dividers.clone())?;
                if saved.version != 2
                    || !book.order.is_empty()
                    || legacy.len() > super::DIVIDERS
                    || legacy.iter().any(|i| *i > 2 * LIMIT)
                {
                    return Err(invalid());
                }
                book.migrate(&legacy);
            }
            book
        }
        _ => return Err(invalid()),
    };
    book.valid().then_some(book).ok_or_else(invalid)
}

fn path(root: &Path, account: u64) -> PathBuf {
    root.join(format!("{account}.json"))
}

pub fn load(root: &Path, account: u64) -> io::Result<Book> {
    let file = match File::open(path(root, account)) {
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(Book::default()),
        result => result?,
    };
    let mut bytes = Vec::new();
    file.take(MAX_BYTES + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err(invalid());
    }
    decode(&bytes, account)
}

pub fn save(root: &Path, account: u64, book: &Book) -> io::Result<()> {
    if !book.valid() {
        return Err(invalid());
    }
    let bytes = serde_json::to_vec(&SessionFile {
        version: 9,
        account,
        book: book.clone(),
    })?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err(invalid());
    }
    fs::create_dir_all(root)?;
    // Only rotate a validated previous generation, never a foreign or unreadable file.
    if path(root, account).exists() {
        let old = load(root, account)?;
        let backup = serde_json::to_vec(&SessionFile {
            version: 9,
            account,
            book: old,
        })?;
        atomic(
            root,
            account,
            root.join(format!("{account}.previous.json")),
            &backup,
        )?;
    }
    atomic(root, account, path(root, account), &bytes)
}
fn atomic(root: &Path, account: u64, target: PathBuf, bytes: &[u8]) -> io::Result<()> {
    let tmp = root.join(format!(".{account}.{}.tmp", std::process::id()));
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(&tmp)?;
    let written = file.write_all(bytes).and_then(|_| file.sync_all());
    drop(file);
    written
        .and_then(|_| fs::rename(&tmp, target))
        .inspect_err(|_| {
            let _ = fs::remove_file(&tmp);
        })
}

#[cfg(any(windows, test))]
pub fn export(root: &Path, account: u64, book: &Book) -> io::Result<()> {
    if !book.valid() {
        return Err(invalid());
    }
    let bytes = serde_json::to_vec(&SessionFile {
        version: 9,
        account,
        book: book.clone(),
    })?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err(invalid());
    }
    atomic(
        root,
        account,
        root.join(format!("{account}.export.json")),
        &bytes,
    )
}
#[cfg(any(windows, test))]
pub fn candidate(root: &Path, account: u64, previous: bool) -> io::Result<Book> {
    let label = if previous { "previous" } else { "import" };
    let file = root.join(format!("{account}.{label}.json"));
    if !file.symlink_metadata()?.is_file() {
        return Err(invalid());
    }
    let mut bytes = Vec::new();
    File::open(file)?
        .take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err(invalid());
    }
    decode(&bytes, account)
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const A: u64 = 1_000_000_000_000_000_001;
    const B: u64 = A + 1;

    #[test]
    fn migrate_flat_routes_and_round_trip_distinct_copies_per_account() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let old = json!({"version":1,"account":A,"channels":[
            {"channel":A, "guild":B}, {"channel":B,"guild":null}, {"channel":B,"guild":null}
        ],"selected":B});
        fs::write(path(root, A), old.to_string()).unwrap();
        let mut book = load(root, A).unwrap();
        assert_eq!(book.selected, Some(1));
        book.tabs[0].pinned = true;
        book.tabs.swap(1, 2);
        save(root, A, &book).unwrap();
        assert_eq!(load(root, A).unwrap(), book);
        assert_eq!(load(root, B).unwrap(), Book::default());
        fs::copy(path(root, A), path(root, B)).unwrap();
        assert!(load(root, B).is_err());
        let bytes = fs::read(path(root, A)).unwrap();
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&bytes).unwrap()["version"],
            9
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                fs::metadata(path(root, A)).unwrap().permissions().mode() & 0o077,
                0
            );
        }
        // A failed write does not truncate the previous session.
        fs::write(
            root.join(format!(".{A}.{}.tmp", std::process::id())),
            "busy",
        )
        .unwrap();
        assert!(save(root, A, &Book::default()).is_err());
        assert_eq!(load(root, A).unwrap(), book);
    }

    #[test]
    fn rc6_groups_migrate_without_decoration_and_invalid_styles_are_rejected() {
        let old = json!({"version":2,"account":A,"tabs":[],"selected":null,
            "favorites":[{"channel":A,"guild":null}],"groups":[{"name":"Original","members":[A]}]});
        let book = decode(&serde_json::to_vec(&old).unwrap(), A).unwrap();
        assert_eq!(book.group_of(A), Some(0));
        assert_eq!((book.groups[0].icon, book.groups[0].color), (0, 0));
        assert!(book.order.is_empty());
        for bad in ["icon", "color"] {
            let mut invalid = old.clone();
            invalid["groups"][0][bad] = json!(255);
            assert!(decode(&serde_json::to_vec(&invalid).unwrap(), A).is_err());
        }
    }

    #[test]
    fn reject_unknown_versions_malformed_routes_invalid_slots_and_large_files() {
        let dir = tempfile::tempdir().unwrap();
        let file = path(dir.path(), A);
        for bad in [
            json!({"version":10,"account":A,"tabs":[]}),
            json!({"version":2,"account":A,"tabs":[{"slot":1,"route":{"channel":A}}]}),
            json!({"version":2,"account":A,"tabs":[{"slot":32,"route":{"channel":A,"guild":null}}]}),
            json!({"version":1,"account":A,"channels":[{"channel":2,"guild":null}]}),
            json!({"version":1,"account":A,"channels":vec![json!({"channel":A,"guild":null});33]}),
            json!({"version":2,"account":A,"tabs":[],"selected":3}),
            json!({"version":2,"account":A,"tabs":[{"slot":1,"route":{"channel":A,"guild":null}},{"slot":1,"route":{"channel":B,"guild":null}}]}),
            json!({"version":2,"account":A,"tabs":[{"slot":1,"route":{"channel":A,"guild":null}},{"slot":2,"route":{"channel":A,"guild":B}}]}),
        ] {
            fs::write(&file, bad.to_string()).unwrap();
            assert!(load(dir.path(), A).is_err(), "{bad}");
        }
        fs::write(&file, b"{").unwrap();
        assert!(load(dir.path(), A).is_err());
        fs::write(&file, vec![b' '; MAX_BYTES as usize + 1]).unwrap();
        assert!(load(dir.path(), A).is_err());
    }
}

#[test]
fn folder_membership_survives_restart_rename_and_reorder() {
    use super::{Library::*, Tabs};
    let tmp = tempfile::tempdir().unwrap();
    let mut tabs = Tabs::default();
    for channel in [1000000000000000001, 1000000000000000002] {
        tabs.book.favorites.push(Route {
            channel,
            guild: None,
        });
    }
    tabs.book.name_group(None, "one");
    tabs.book.name_group(None, "two");
    tabs.library(Assign(0, Some(0)));
    tabs.library(Color(0, 4));
    tabs.library(Icon(0, 2));
    tabs.library(Divider(1));
    tabs.library(Place(super::bar::Control::Divider(0), 2));
    tabs.library(Place(super::bar::Control::Folder(0), 1));

    tabs.book.name_group(Some(0), "  Игры ");
    save(tmp.path(), 123, &tabs.book).unwrap();
    let mut loaded = Tabs::start(load(tmp.path(), 123).unwrap());
    assert_eq!(loaded.book, tabs.book);
    assert_eq!(loaded.book.groups[0].name, "Игры");
    assert_eq!(
        (loaded.book.groups[0].color, loaded.book.groups[0].icon),
        (4, 2)
    );
    assert_eq!(loaded.book.order[2], super::Entry::Divider(0));
    loaded.library(DeleteDivider(0));
    loaded.library(Color(0, 0));
    loaded.library(Icon(0, 0));
    assert_eq!(
        (loaded.book.groups[0].color, loaded.book.groups[0].icon),
        (0, 0)
    );
    assert!(!loaded.book.order.contains(&super::Entry::Divider(0)));
    loaded.library(OpenAll(0));
    assert_eq!(loaded.book.tabs[0].route, loaded.book.favorites[0]);
    assert_eq!(loaded.pending, None);
    loaded.library(Assign(0, Some(1)));
    assert!(loaded.book.groups[0].members.is_empty());
    loaded.library(RemoveGroup(0));
    assert_eq!(loaded.book.favorites.len(), 2);
    loaded.library(Assign(0, Some(0)));
    loaded.library(RemoveFavorite(0));
    assert!(loaded.book.groups[0].members.is_empty());
    loaded.book.groups[0]
        .members
        .push(super::Entry::Bookmark(100));
    assert!(!loaded.book.valid());
}

#[test]
fn legacy_order_migrates_and_mixed_neighbours_roundtrip() {
    use super::{Entry::*, Library, Tabs, bar::Control};
    let tmp = tempfile::tempdir().unwrap();
    let a = 1000000000000000001_u64;
    let b = a + 1;
    let old = serde_json::json!({"version":2,"account":42,"selected":null,"tabs":[],
        "groups":[{"name":"first","color":3,"icon":5,"members":[b]},{"name":"second","members":[]}],
        "favorites":[{"channel":a,"guild":null},{"channel":b,"guild":null}],"dividers":[1,2]});
    let mut t = Tabs::start(decode(&serde_json::to_vec(&old).unwrap(), 42).unwrap());
    assert_eq!(
        t.book.sequence(),
        [Group(0), Divider(0), Group(1), Divider(1), Bookmark(0)]
    );
    t.library(Library::Place(Control::OpenFavorite(0), 0));
    t.library(Library::Place(Control::Folder(1), 1));
    t.library(Library::Divider(3));
    assert_eq!(
        t.book.sequence(),
        [
            Bookmark(0),
            Group(1),
            Group(0),
            Divider(2),
            Divider(0),
            Divider(1)
        ]
    );
    t.library(Library::DeleteDivider(0));
    t.library(Library::RemoveGroup(1));
    assert_eq!(t.book.group_of(b), Some(0));
    assert_eq!(t.book.groups[0].icon, 5);
    assert_eq!(t.book.groups[0].color, 3);
    save(tmp.path(), 42, &t.book).unwrap();
    assert_eq!(load(tmp.path(), 42).unwrap(), t.book);
}

#[test]
fn custom_art_round_trip_and_invalid_payloads() {
    let tmp = tempfile::tempdir().unwrap();
    let mut b = Book::default();
    for _ in 0..LIMIT {
        b.name_group(None, &"g".repeat(96));
        let g = b.groups.last_mut().unwrap();
        g.rgb = Some(0xffffff);
        g.pixels = vec![u32::MAX; 100];
    }
    b.gallery = vec![vec![u32::MAX; 100]; super::GALLERY];
    for i in 0..super::BOOKMARKS {
        b.favorites.push(super::Route {
            channel: 1000000000000000001 + i as u64,
            guild: Some(1000000000000000000),
        });
        b.order.push(super::Entry::Bookmark(i as u8));
    }
    save(tmp.path(), 42, &b).unwrap();
    assert_eq!(load(tmp.path(), 42).unwrap(), b);
    b.gallery.push(vec![0; 100]);
    assert!(!b.valid());
    b.gallery.pop();
    b.gallery[0].pop();
    assert!(!b.valid());
    b.gallery[0].push(0);
    b.groups[0].rgb = Some(0x1000000);
    assert!(save(tmp.path(), 42, &b).is_err());
    b.groups[0].rgb = None;
    b.groups[0].pixels.push(0);
    assert!(!b.valid());
    assert_eq!(load(tmp.path(), 42).unwrap().groups[0].pixels.len(), 100);
}

#[test]
fn v3_visible_order_nested_rules_and_dissolve() {
    use super::Entry::*;
    let a = 1000000000000000001u64;
    let b = a + 1;
    let old = serde_json::json!({"version":3,"account":42,"selected":null,"tabs":[],
        "groups":[{"name":"A","members":[b,a],"icon":2}],
        "favorites":[{"channel":a,"guild":null},{"channel":b,"guild":null}]});
    let mut book = decode(&serde_json::to_vec(&old).unwrap(), 42).unwrap();
    assert_eq!(book.list(Some(0)), [Bookmark(0), Bookmark(1)]);
    book.subgroup(0, "B");
    book.subgroup(1, "C");
    book.relocate(&[Bookmark(0)], Some(2), 0);
    for i in 0..64 {
        book.relocate(&[Divider(i)], Some(1), i);
    }
    assert_eq!(book.next_divider(), None);
    let before = book.clone();
    book.relocate(&[Bookmark(1), Group(0)], Some(2), 0);
    assert_eq!(book, before);
    let tmp = tempfile::tempdir().unwrap();
    save(tmp.path(), 42, &book).unwrap();
    assert_eq!(load(tmp.path(), 42).unwrap(), book);
    book.dissolve(1);
    assert_eq!(book.list(Some(0))[65], Group(1));
    assert_eq!(book.group_of(a), Some(1));
    assert!(book.valid());
    book.groups[1].members.push(Divider(0));
    assert!(!book.valid());
    book.groups[1].members.pop();
    book.order.clear();
    book.groups[1].members.push(Group(0));
    assert!(!book.valid());
}

#[test]
fn rc9_bookmarks_migrate_and_copies_survive_renumbering() {
    use super::{Entry::*, Library, Tabs};
    let tmp = tempfile::tempdir().unwrap();
    let a = 1000000000000000001u64;
    let b = a + 1;
    let old = serde_json::json!({"version":4,"account":42,"selected":0,"tabs":[{"slot":0,"route":{"channel":a,"guild":null}}],
        "groups":[{"name":"A","members":[{"Group":1},{"Channel":a}]},{"name":"B","members":[]}],
        "favorites":[{"channel":a,"guild":null},{"channel":b,"guild":null}],"order":[{"Divider":3},{"Channel":b},{"Group":0}]});
    let mut t = Tabs::start(decode(&serde_json::to_vec(&old).unwrap(), 42).unwrap());
    assert_eq!(t.book.sequence(), [Divider(3), Bookmark(1), Group(0)]);
    assert_eq!(t.book.list(Some(0)), [Group(1), Bookmark(0)]);
    t.library(Library::CopyTo(0, Some(1)));
    t.library(Library::CopyTo(0, None));
    t.library(Library::SaveTab(0, 1));
    assert_eq!(t.book.favorites.len(), 4);
    t.library(Library::RemoveFavorite(0));
    assert_eq!(t.book.list(Some(1)), [Bookmark(1)]);
    t.book.gallery.push(vec![0x123456ff; 100]);
    save(tmp.path(), 42, &t.book).unwrap();
    assert_eq!(load(tmp.path(), 42).unwrap(), t.book);
    t.library(Library::RemoveAll(0));
    assert_eq!(t.book.sequence(), [Divider(3), Bookmark(0), Group(0)]);
    assert_eq!(t.book.favorites[0].channel, b);
    assert_eq!(t.book.tabs[0].route.channel, a);
    assert!(t.book.valid());
    let mut broken = old;
    broken["groups"][0]["members"][1]["Channel"] = serde_json::json!(b + 1);
    assert!(decode(&serde_json::to_vec(&broken).unwrap(), 42).is_err());
}

#[test]
fn v5_upgrade_rails_survive_closes_and_never_enter_navigation() {
    use super::{
        Action, Entry, Library, MenuLayout, MenuRow, Tabs,
        bar::{Bar, Control, Options},
    };
    let tmp = tempfile::tempdir().unwrap();
    let r = |i: u64| Route {
        channel: 1000000000000000001 + i,
        guild: None,
    };
    let mut t = Tabs::default();
    for i in 0..3 {
        t.observe(r(i), true);
    }
    t.book.name_group(None, "A");
    t.book.save_copies(&[r(0)], Some(0), 0);
    t.book.save_copies(&[r(0)], None, 0);
    t.book.gallery.push(vec![1; 100]);
    let v5 = serde_json::to_vec(&SessionFile {
        account: 42,
        version: 5,
        book: t.book.clone(),
    })
    .unwrap();
    let b = decode(&v5, 42).unwrap();
    assert_eq!(b, t.book);
    t.library(Library::Rail(1));
    t.library(Library::Rail(1));
    assert_eq!(t.book.rails, [(0, 1), (1, 1)]);
    assert_eq!(
        Bar::default().press(Control::Forward, &mut t, Options::default()),
        Some(r(0))
    );
    t.apply(Action::Close(1));
    t.apply(Action::Close(0));
    assert_eq!(t.book.rails, [(0, 0), (1, 0)]);
    t.book.relocate(&[Entry::Divider(0)], Some(0), 0);
    t.book.to_rail(0, 0, Some((1, false)));
    t.book.menus.push(MenuLayout {
        kind: 2,
        rows: vec![MenuRow {
            id: 47,
            hidden: true,
            ..Default::default()
        }],
    });
    save(tmp.path(), 42, &t.book).unwrap();
    assert_eq!(load(tmp.path(), 42).unwrap(), t.book);
    t.book.order.push(Entry::Divider(0));
    assert!(!t.book.valid());
    t.book.order.pop();
    t.book.menus[0].rows.push(MenuRow {
        id: 47,
        ..Default::default()
    });
    assert!(!t.book.valid());
}
#[test]
fn open_batch_checks_capacity_before_reordering() {
    let mut b = Book::default();
    let r = |i: u64| Route {
        channel: 1000000000000000001 + i,
        guild: None,
    };
    for i in 0..31 {
        b.insert(r(i), 0, true);
    }
    let old = b.clone();
    assert!(!b.open_routes(&[r(2), r(32), r(33)], 0, true));
    assert_eq!(old, b);
    assert!(b.open_routes(&[r(2), r(32), r(32)], 0, true));
    assert!(b.tabs[0].pinned && b.valid() && b.tabs.len() == 32);
}

#[test]
fn legacy_rc12_menu_and_rails_survive_upgrade_and_first_backup() {
    let dir = tempfile::tempdir().unwrap();
    let raw = br#"{"version":6,"account":42,"tabs":[],"selected":null,
      "rails":[[0,0]],"menus":[{"kind":0,"rows":[{"id":0,"title":"Copy","hidden":false,
       "line":false,"plain":false,"nested":true,"note":null}]}]}"#;
    fs::write(path(dir.path(), 42), raw).unwrap();
    let old = load(dir.path(), 42).unwrap();
    let mut next = old.clone();
    next.menus[0].rows[0].branch = "Tools".into();
    save(dir.path(), 42, &next).unwrap();
    assert_eq!(candidate(dir.path(), 42, true).unwrap(), old);
    assert_eq!(load(dir.path(), 42).unwrap(), next);
    assert_eq!(next.rails, [(0, 0)]);
    next.menus[0].rows[0].nested = false;
    assert!(!next.valid());
}

#[test]
fn rc14_profile_loads_as_shared_without_losing_order() {
    let bytes=br#"{"version":7,"account":42,"favorites":[{"channel":1000000000000000001,"guild":null}],"order":[{"Divider":1},{"Bookmark":0}],"tabs":[]}"#;
    let b = decode(bytes, 42).unwrap();
    assert_eq!(b.shelf, super::Shelf::Shared);
    assert_eq!(b.list(None), b.order);
    assert!(b.local.is_empty());
}

#[test]
fn rc15_scopes_and_rc16_layout_survive_rotation_and_backup() {
    use super::{Shelf, personal::*};
    let raw=br#"{"version":8,"account":42,"shelf":"Combined","tabs":[],"favorites":[{"channel":1000000000000000001,"guild":null}],"order":[{"Bookmark":0}]}"#;
    let mut b = decode(raw, 42).unwrap();
    assert_eq!(b.mode(), Shelf::Combined);
    assert_eq!(b.prefs, Prefs::default());
    let route = b.favorites[0];
    b.insert(route, 0, true).unwrap();
    b.defaults.width = Some(160);
    b.prefs.mode = Some(Shelf::Local);
    b.prefs.width = Some(240);
    b.prefs.separate = true;
    b.prefs.menus = Some(vec![]);
    assert!(b.create_space("B", false, route));
    assert_eq!(b.tab_width(), 160);
    assert_eq!(b.mode(), Shelf::Combined);
    assert!(b.rotate(0));
    assert!(b.create_space("C", true, route));
    assert_eq!(b.mode(), Shelf::Local);
    assert!(b.prefs.separate);
    b.prefs.width = None;
    b.defaults.width = Some(128);
    assert_eq!(b.tab_width(), 128);
    assert!(b.rotate(0));
    assert_eq!(b.tab_width(), 240);
    let dir = tempfile::tempdir().unwrap();
    fs::write(path(dir.path(), 42), raw).unwrap();
    save(dir.path(), 42, &b).unwrap();
    assert_eq!(load(dir.path(), 42).unwrap(), b);
    assert_eq!(
        candidate(dir.path(), 42, true).unwrap(),
        decode(raw, 42).unwrap()
    );
    b.prefs.layout.get_or_insert_default().order[1] = Part::Search;
    assert!(!b.valid());
}
