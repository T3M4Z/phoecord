//! Loader-owned session files. The proxy also has a plugin store, so its
//! kv.json is never written here. All I/O runs on the ChannelTabs worker.

use super::{Book, LIMIT, Route};
use serde::{Deserialize, Serialize};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

const MAX_BYTES: u64 = 32 * 1024;

#[derive(Deserialize, Serialize)]
struct FileV2 {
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
    let value: serde_json::Value = serde_json::from_slice(bytes)?;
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
        Some(2) => {
            let saved: FileV2 = serde_json::from_value(value)?;
            if saved.account != account {
                return Err(invalid());
            }
            saved.book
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
    let bytes = serde_json::to_vec(&FileV2 {
        version: 2,
        account,
        book: book.clone(),
    })?;
    fs::create_dir_all(root)?;
    let tmp = root.join(format!(".{account}.{}.tmp", std::process::id()));
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(&tmp)?;
    let written = file.write_all(&bytes).and_then(|_| file.sync_all());
    drop(file);
    written
        .and_then(|_| fs::rename(&tmp, path(root, account)))
        .inspect_err(|_| {
            let _ = fs::remove_file(&tmp);
        })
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
            2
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
        assert!(book.dividers.is_empty());
        for bad in ["icon", "color"] {
            let mut invalid = old.clone();
            invalid["groups"][0][bad] = json!(7);
            assert!(decode(&serde_json::to_vec(&invalid).unwrap(), A).is_err());
        }
    }

    #[test]
    fn reject_unknown_versions_malformed_routes_invalid_slots_and_large_files() {
        let dir = tempfile::tempdir().unwrap();
        let file = path(dir.path(), A);
        for bad in [
            json!({"version":3,"account":A,"tabs":[]}),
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
    tabs.library(Divider(None, 1));
    tabs.library(Divider(Some(0), 2));
    tabs.library(MoveGroup(0, 1));
    tabs.library(MoveFavorite(0, 1));
    tabs.book.name_group(Some(1), "  Игры ");
    save(tmp.path(), 123, &tabs.book).unwrap();
    let mut loaded = Tabs::start(load(tmp.path(), 123).unwrap());
    assert_eq!(loaded.book, tabs.book);
    assert_eq!(loaded.book.groups[1].name, "Игры");
    assert_eq!(
        (loaded.book.groups[1].color, loaded.book.groups[1].icon),
        (4, 2)
    );
    assert_eq!(loaded.book.dividers, [2]);
    loaded.library(DeleteDivider(0));
    loaded.library(Color(1, 0));
    loaded.library(Icon(1, 0));
    assert_eq!(
        (loaded.book.groups[1].color, loaded.book.groups[1].icon),
        (0, 0)
    );
    assert!(loaded.book.dividers.is_empty());
    loaded.library(OpenAll(1));
    assert_eq!(loaded.book.tabs[0].route, loaded.book.favorites[1]);
    assert_eq!(loaded.pending, None);
    loaded.library(Assign(1, Some(0)));
    assert!(loaded.book.groups[1].members.is_empty());
    loaded.library(RemoveGroup(0));
    assert_eq!(loaded.book.favorites.len(), 2);
    loaded.library(Assign(1, Some(0)));
    loaded.library(RemoveFavorite(1));
    assert!(loaded.book.groups[0].members.is_empty());
    loaded.book.groups[0].members.push(10);
    assert!(!loaded.book.valid());
}
