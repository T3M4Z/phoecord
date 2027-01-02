use super::*;
use crate::catalog::sha256_hex;
use crate::catalog::tests::{Fixture, ok, package};
use crate::index::Entry;
use crate::signed::tests::{public, sign};

fn publish(fx: &Fixture, version: &str, rights: &str, signed_by: Option<u8>) -> Entry {
    let zip = package(version, rights);
    fx.serve("/hello.zip", zip.clone());
    let entry = Entry {
        id: "hello_wasm".into(),
        name: "Hello".into(),
        author: "Aigerim".into(),
        description: "Hi".into(),
        version: version.into(),
        download: fx.url("/hello.zip"),
        sha256: sha256_hex(&zip),
        rights: vec!["kv".into(), "notify".into()],
        checked: false,
        repo: None,
    };
    let index = serde_json::to_vec(&Index {
        schema_ref: None,
        name: None,
        schema: 1,
        plugins: vec![entry.clone()],
    })
    .unwrap();
    let sig = signed_by.map_or_else(Vec::new, |seed| sign(seed, &index, "phoecord-catalog"));
    fx.serve("/plugins.json", index);
    fx.serve("/plugins.json.minisig", sig);
    entry
}

/// An updater over temporary folders with 0.1.0 of the package installed from the official list.
fn installed(fx: &Fixture, dir: &std::path::Path) -> (Updater, Store) {
    let paths = Paths {
        config: dir.join("config.toml"),
        data: dir.join("data"),
    };
    let store = Store::new(&paths.data, &paths.config);
    let entry = publish(fx, "0.1.0", "\"kv\"", Some(1));
    let c = catalog::stage_entry(&store, &entry, None, &ok).unwrap();
    store.commit(&c).unwrap();
    let updater = Updater {
        data_url: fx.url("/data.json"),
        catalog_url: fx.url("/plugins.json"),
        keys: vec![public(1)],
        ..Updater::new(paths, None)
    };
    (updater, store)
}

fn version(store: &Store) -> String {
    store.list()[0]
        .manifest
        .as_ref()
        .unwrap()
        .manifest
        .version
        .clone()
}

#[test]
fn only_a_signed_list_updates_on_its_own_and_only_with_nothing_new() {
    let fx = Fixture::start();
    let tmp = tempfile::tempdir().unwrap();
    let (updater, store) = installed(&fx, tmp.path());

    for unsigned in [None, Some(2)] {
        publish(&fx, "0.2.0", "\"kv\"", unsigned);
        let (done, log) = updater.round();
        assert_eq!((done, version(&store)), (vec![], "0.1.0".into()), "{log:?}");
    }
    // A new right waits for the user.
    publish(&fx, "0.2.0", "\"kv\", \"notify\"", Some(1));
    assert_eq!(updater.round().0, vec![]);
    assert_eq!(version(&store), "0.1.0");
    assert!(!store.staging.exists());

    // Switched off.
    publish(&fx, "0.2.0", "\"kv\"", Some(1));
    let mut cfg = Config::load(&updater.paths.config).unwrap();
    cfg.catalog.auto_update = Some(false);
    cfg.save(&updater.paths.config).unwrap();
    assert_eq!(updater.round().0, vec![]);
    assert_eq!(version(&store), "0.1.0");
}
