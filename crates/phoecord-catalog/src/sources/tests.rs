use super::*;
use crate::catalog::sha256_hex;
use crate::catalog::stage_entry;
use crate::catalog::tests::{Fixture, ok, package, store};
use crate::store::Store;
use serde::Deserialize;

/// Serve a list at `list` holding one plugin, `hello_wasm` in `version`.
fn publish(fx: &Fixture, list: &str, version: &str, rights: &str) -> Entry {
    let zip = package(version, rights);
    let file = format!("{list}-{version}.zip");
    fx.serve(&file, zip.clone());
    let e = Entry {
        id: "hello_wasm".into(),
        name: "Hello".into(),
        author: "Aigerim".into(),
        description: "Hi".into(),
        version: version.into(),
        download: fx.url(&file),
        sha256: sha256_hex(&zip),
        rights: ["kv", "notify", "rest"].map(String::from).to_vec(),
        // What a source says of itself, and no surface believes.
        checked: true,
        repo: None,
    };
    let index = Index {
        schema_ref: None,
        name: None,
        schema: 1,
        plugins: vec![e.clone()],
    };
    fx.serve(list, serde_json::to_vec(&index).unwrap());
    e
}

fn custom(fx: &Fixture, path: &str) -> Origin {
    Origin::Custom(CatalogSource {
        link: fx.url(path),
        name: None,
    })
}

fn install(s: &Store, e: &Entry, source: Option<&str>) {
    s.commit(&stage_entry(s, e, source, &ok).unwrap()).unwrap();
}

#[test]
fn a_link_is_https_without_credentials_and_kept_in_one_form() {
    assert_eq!(
        check_link("  HTTPS://Example.COM:443/A/p.json#top \n").unwrap(),
        "https://example.com/A/p.json"
    );
    assert_eq!(
        check_link("https://a.example").unwrap(),
        "https://a.example/"
    );
    assert!(check_link("http://127.0.0.1:8080/p.json").is_ok());
    for bad in [
        "http://example.com/p.json",
        "ftp://example.com/p",
        "example.com/p",
    ] {
        assert_eq!(check_link(bad), Err(SourceError::NotHttps), "{bad}");
    }
    for bad in [
        "https://user:pw@example.com/p.json",
        "https://token@example.com/p.json",
        "http://127.0.0.1@example.com/p.json",
    ] {
        assert_eq!(check_link(bad), Err(SourceError::Credentials), "{bad}");
    }
    let long = format!("https://a.example/{}", "a".repeat(MAX_LINK));
    for bad in [
        "https://",
        "https:///p.json",
        "https://a.example/p .json",
        "https://a.example\\@b.example/",
        "https://\u{430}.example/",
        "https://a.example/\u{1b}",
        long.as_str(),
    ] {
        assert_eq!(check_link(bad), Err(SourceError::BadLink), "{bad}");
    }
}

#[test]
fn sources_are_added_listed_and_removed_in_config_toml() {
    let t = tempfile::tempdir().unwrap();
    let cfg = t.path().join("config.toml");
    assert!(list(&cfg).unwrap().is_empty());
    assert!(!cfg.exists(), "reading writes nothing");
    let a = add(&cfg, " https://a.example/p.json ", Some(" Mine ")).unwrap();
    assert_eq!(a.link, "https://a.example/p.json");
    assert_eq!(a.name.as_deref(), Some("Mine"));
    add(&cfg, "https://b.example/p.json", Some("  ")).unwrap();
    let have = list(&cfg).unwrap();
    assert_eq!(have.len(), 2);
    assert_eq!(have[1].name, None);

    for (link, name, why) in [
        ("https://A.example/p.json", None, SourceError::Duplicate),
        (catalog::DEFAULT_URL, None, SourceError::Official),
        ("https://c.example/", Some("mine"), SourceError::NameTaken),
        ("https://c.example/", Some("Official"), SourceError::BadName),
        (
            "https://c.example/",
            Some("https://x"),
            SourceError::BadName,
        ),
        (
            "https://c.example/",
            Some("a\u{202e}b"),
            SourceError::BadName,
        ),
        ("http://c.example/", None, SourceError::NotHttps),
    ] {
        assert_eq!(add(&cfg, link, name), Err(why), "{link} {name:?}");
    }

    assert_eq!(remove(&cfg, "MINE").unwrap().link, a.link);
    assert_eq!(remove(&cfg, "MINE"), Err(SourceError::NotFound));
    remove(&cfg, "https://B.example/p.json").unwrap();
    assert!(list(&cfg).unwrap().is_empty());
}

#[test]
fn there_are_at_most_twenty_sources_even_in_a_hand_edited_file() {
    let t = tempfile::tempdir().unwrap();
    let cfg = t.path().join("config.toml");
    for i in 0..MAX_SOURCES {
        add(&cfg, &format!("https://a.example/{i}"), None).unwrap();
    }
    assert_eq!(
        add(&cfg, "https://a.example/one-more", None),
        Err(SourceError::TooMany)
    );
    let mut c = Config::load(&cfg).unwrap();
    let extra = c.catalog.sources[0].clone();
    c.catalog.sources.insert(1, extra);
    c.catalog.sources.push(CatalogSource {
        link: "https://z.example/".into(),
        name: None,
    });
    c.save(&cfg).unwrap();
    let have = list(&cfg).unwrap();
    assert_eq!(have.len(), MAX_SOURCES);
    assert_eq!(have[1].link, "https://a.example/1", "no link twice");
}

#[test]
fn one_broken_source_does_not_hide_the_others() {
    let fx = Fixture::start();
    publish(&fx, "/good.json", "1.0.0", "");
    fx.serve(
        "/junk.json",
        b"{\"schema\":\"\\u001b[2J\",\"plugins\":[]}".to_vec(),
    );
    let loaded = load_all(vec![
        custom(&fx, "/missing.json"),
        custom(&fx, "/junk.json"),
        custom(&fx, "/good.json"),
        Origin::Custom(CatalogSource {
            link: "http://example.com/p.json".into(),
            name: None,
        }),
    ]);
    assert!(matches!(loaded[0].index, Err(Error::Download(_))));
    let Err(Error::Index(why)) = &loaded[1].index else {
        panic!("{:?}", loaded[1].index);
    };
    assert!(!why.chars().any(char::is_control), "{why:?}");
    assert_eq!(loaded[2].index.as_ref().unwrap().plugins.len(), 1);
    assert_eq!(loaded[3].index, Err(Error::NotHttps));
}

#[test]
fn a_download_link_with_a_user_name_is_refused() {
    let fx = Fixture::start();
    let mut e = publish(&fx, "/l.json", "1.0.0", "");
    e.download = "https://user@example.com/p.zip".into();
    let index = Index {
        schema_ref: None,
        name: None,
        schema: 1,
        plugins: vec![e],
    };
    fx.serve("/l.json", serde_json::to_vec(&index).unwrap());
    assert!(matches!(
        fetch(&custom(&fx, "/l.json")),
        Err(Error::Index(_))
    ));
}

#[test]
fn a_file_that_is_not_the_listed_one_is_refused_from_a_source_too() {
    let fx = Fixture::start();
    let t = tempfile::tempdir().unwrap();
    let s = store(t.path());
    let e = publish(&fx, "/l.json", "1.0.0", "");
    fx.serve("/l.json-1.0.0.zip", package("1.0.0", "\"rest\""));
    assert_eq!(
        stage_entry(&s, &e, Some(&fx.url("/l.json")), &ok).unwrap_err(),
        Error::HashMismatch
    );
    assert!(s.list().is_empty());
}

#[test]
fn a_mark_without_a_source_is_official_and_an_older_phoecord_reads_the_new_one() {
    let t = tempfile::tempdir().unwrap();
    let old = "{\"version\":\"1.0.0\",\"sha256\":\"ab\"}";
    std::fs::write(t.path().join(crate::index::MARK_FILE), old).unwrap();
    let mark = Mark::read(t.path()).unwrap();
    assert_eq!(mark.source, None);
    mark.write(t.path()).unwrap();
    let text = std::fs::read_to_string(t.path().join(crate::index::MARK_FILE)).unwrap();
    assert!(!text.contains("source"), "{text}");

    Mark {
        source: Some("https://a.example/p.json".into()),
        ..mark
    }
    .write(t.path())
    .unwrap();
    /// The mark as PhoeCord 1.6.7 reads it.
    #[derive(Deserialize)]
    struct Older {
        version: String,
        sha256: String,
    }
    let text = std::fs::read_to_string(t.path().join(crate::index::MARK_FILE)).unwrap();
    let older: Older = serde_json::from_str(&text).unwrap();
    assert_eq!(
        (older.version.as_str(), older.sha256.as_str()),
        ("1.0.0", "ab")
    );
}

#[test]
fn an_update_comes_only_from_the_source_the_package_came_from() {
    let fx = Fixture::start();
    let t = tempfile::tempdir().unwrap();
    let s = store(t.path());
    let a = custom(&fx, "/a.json");
    let b = custom(&fx, "/b.json");
    let first = publish(&fx, "/a.json", "1.0.0", "");
    install(&s, &first, a.link());
    // The same id, newer, in another source and in the official list.
    publish(&fx, "/b.json", "9.0.0", "");
    let official = Loaded {
        origin: Origin::Official,
        index: Ok(fetch(&b).unwrap()),
    };
    let mut loaded = load_all(vec![a.clone(), b.clone()]);
    loaded.push(official);
    assert!(pending(&loaded, &s.list()).is_empty());

    publish(&fx, "/a.json", "1.1.0", "");
    let mut loaded = load_all(vec![b, a.clone()]);
    let ups = pending(&loaded, &s.list());
    assert_eq!(ups.len(), 1);
    assert_eq!(ups[0].origin, a);
    assert_eq!(
        (ups[0].from.as_str(), ups[0].entry.version.as_str()),
        ("1.0.0", "1.1.0")
    );

    // A package from the official list is not updated by a source either.
    install(&s, &first, None);
    loaded.retain(|l| l.origin != Origin::Official);
    assert!(pending(&loaded, &s.list()).is_empty());
}

#[test]
fn a_removed_source_leaves_its_plugins_and_adding_it_again_brings_updates_back() {
    let fx = Fixture::start();
    let t = tempfile::tempdir().unwrap();
    let s = store(t.path());
    let link = fx.url("/a.json");
    add(&s.config, &link, None).unwrap();
    let e = publish(&fx, "/a.json", "1.0.0", "");
    install(&s, &e, Some(&link));
    publish(&fx, "/a.json", "1.1.0", "");
    let updates = |s: &Store| {
        let custom = origins(&list(&s.config).unwrap()).split_off(1);
        pending(&load_all(custom), &s.list()).len()
    };
    assert_eq!(updates(&s), 1);
    assert!(orphans(&list(&s.config).unwrap(), &s.list()).is_empty());

    remove(&s.config, &link).unwrap();
    assert_eq!(s.list().len(), 1, "stays installed");
    assert!(Config::load(&s.config).unwrap().is_enabled("hello_wasm"));
    assert_eq!(updates(&s), 0);
    assert_eq!(
        orphans(&list(&s.config).unwrap(), &s.list()),
        [("hello_wasm".to_string(), link.clone())]
    );

    add(&s.config, &link, Some("Back")).unwrap();
    assert_eq!(updates(&s), 1);
}

#[test]
fn what_an_update_newly_asks_for_is_read_from_the_installed_package() {
    let fx = Fixture::start();
    let t = tempfile::tempdir().unwrap();
    let s = store(t.path());
    let e = publish(&fx, "/a.json", "1.0.0", "\"notify\"");
    let c = stage_entry(&s, &e, None, &ok).unwrap();
    assert!(
        s.new_in_update(&c).is_empty(),
        "a first install replaces nothing"
    );
    s.commit(&c).unwrap();

    let quiet = publish(&fx, "/a.json", "1.1.0", "\"notify\"");
    let c = stage_entry(&s, &quiet, None, &ok).unwrap();
    assert!(s.new_in_update(&c).is_empty());
    s.discard(&c);

    // The list already named `rest` for 1.0.0: that is not what the user agreed to.
    let more = publish(&fx, "/a.json", "1.2.0", "\"notify\", \"rest\"");
    let c = stage_entry(&s, &more, None, &ok).unwrap();
    assert_eq!(s.new_in_update(&c).asks.rights, ["rest"]);
    s.discard(&c);

    std::fs::write(s.root.join("hello_wasm/plugin.toml"), "broken").unwrap();
    let c = stage_entry(&s, &quiet, None, &ok).unwrap();
    assert_eq!(s.new_in_update(&c).asks.rights, ["notify"]);
    assert_eq!(
        s.installed_from("hello_wasm").map(|m| m.is_some()),
        Some(true)
    );
    assert_eq!(s.installed_from("nothing"), None);
}

#[test]
fn a_source_cannot_call_itself_checked() {
    let fx = Fixture::start();
    let t = tempfile::tempdir().unwrap();
    let s = store(t.path());
    let e = publish(&fx, "/a.json", "1.0.0", "");
    assert!(e.checked, "the list says so");
    let source = custom(&fx, "/a.json");
    assert!(!fetch(&source).unwrap().plugins[0].checked);
    // Nor does an entry that still says so when it is staged.
    install(&s, &e, source.link());
    assert!(!s.installed_from("hello_wasm").unwrap().unwrap().checked);
}

#[test]
fn an_update_that_is_no_longer_checked_waits_for_a_yes() {
    let fx = Fixture::start();
    let t = tempfile::tempdir().unwrap();
    let s = store(t.path());
    // Entries as the official list gives them.
    let first = publish(&fx, "/a.json", "1.0.0", "");
    install(&s, &first, None);
    assert!(s.installed_from("hello_wasm").unwrap().unwrap().checked);

    let checked = publish(&fx, "/a.json", "1.1.0", "");
    let c = stage_entry(&s, &checked, None, &ok).unwrap();
    assert!(s.new_in_update(&c).is_empty());
    s.discard(&c);

    let mut unchecked = publish(&fx, "/a.json", "1.2.0", "");
    unchecked.checked = false;
    let c = stage_entry(&s, &unchecked, None, &ok).unwrap();
    let new = s.new_in_update(&c);
    assert!(new.unchecked && new.asks.is_empty() && !new.is_empty());
    s.commit(&c).unwrap();

    // Once accepted, the next unchecked version brings nothing new.
    let mut next = publish(&fx, "/a.json", "1.3.0", "");
    next.checked = false;
    let c = stage_entry(&s, &next, None, &ok).unwrap();
    assert!(s.new_in_update(&c).is_empty());
}

#[test]
fn update_all_installs_the_quiet_ones_and_holds_the_ones_that_ask_more() {
    let fx = Fixture::start();
    let t = tempfile::tempdir().unwrap();
    let s = store(t.path());
    let a = custom(&fx, "/a.json");
    let first = publish(&fx, "/a.json", "1.0.0", "\"notify\"");
    install(&s, &first, a.link());
    let installed = |s: &Store| s.list()[0].manifest.clone().unwrap().manifest.version;
    let ups = |a: &Origin, s: &Store| pending(&load_all(vec![a.clone()]), &s.list());

    publish(&fx, "/a.json", "1.1.0", "\"notify\"");
    let done = apply(&s, &ups(&a, &s), &ok);
    assert!(matches!(done[..], [Applied::Done(_)]), "{done:?}");
    assert_eq!(installed(&s), "1.1.0");

    publish(&fx, "/a.json", "1.2.0", "\"notify\", \"rest\"");
    let done = apply(&s, &ups(&a, &s), &ok);
    let [Applied::Ask(c, new)] = &done[..] else {
        panic!("{done:?}");
    };
    assert_eq!(new.asks.rights, ["rest"]);
    assert_eq!(installed(&s), "1.1.0", "not without a yes");
    s.discard(c);

    let e = publish(&fx, "/a.json", "1.3.0", "\"notify\"");
    fx.serve("/a.json-1.3.0.zip", b"other bytes".to_vec());
    assert_eq!(e.version, "1.3.0");
    let done = apply(&s, &ups(&a, &s), &ok);
    assert!(
        matches!(&done[..], [Applied::Failed(_, Error::HashMismatch)]),
        "{done:?}"
    );
    assert_eq!(installed(&s), "1.1.0");
}

#[test]
fn replacing_a_package_from_somewhere_else_is_noticed() {
    let fx = Fixture::start();
    let t = tempfile::tempdir().unwrap();
    let s = store(t.path());
    let e = publish(&fx, "/a.json", "1.0.0", "");
    let link = fx.url("/a.json");
    let c = stage_entry(&s, &e, Some(&link), &ok).unwrap();
    assert_eq!(moves(&s, &c), None, "nothing is installed");
    s.commit(&c).unwrap();
    let same = stage_entry(&s, &e, Some(&link), &ok).unwrap();
    assert_eq!(moves(&s, &same), None);
    let official = stage_entry(&s, &e, None, &ok).unwrap();
    assert_eq!(
        moves(&s, &official),
        Some((Place::Source(link), Place::Official))
    );
    std::fs::remove_file(s.root.join("hello_wasm").join(crate::index::MARK_FILE)).unwrap();
    assert_eq!(moves(&s, &official), Some((Place::Hand, Place::Official)));
}

#[test]
fn links_are_read_from_a_pasted_text_and_from_what_was_shared() {
    let text = "# mine\nhttps://a.example/p.json https://b.example/p.json,\r\n\n \
                https://a.example/p.json\nnot-a-link\n";
    let links = links_in(text);
    assert_eq!(
        links,
        [
            "https://a.example/p.json",
            "https://b.example/p.json",
            "not-a-link"
        ]
    );
    let source = |link: &str| CatalogSource {
        link: link.into(),
        name: Some("A name".into()),
    };
    let shared = share(&[source(&links[0]), source(&links[1])]);
    assert_eq!(links_in(&shared), links[..2]);
}

#[test]
fn several_sources_are_added_at_once_and_a_bad_one_holds_back_no_other() {
    let dir = tempfile::tempdir().unwrap();
    let config = dir.path().join("config.toml");
    add(&config, "https://a.example/p.json", Some("A")).unwrap();
    let links = links_in(
        "https://A.example/p.json nope https://b.example/p.json http://c.example/p.json \
         https://d.example/p.json",
    );
    assert_eq!(add_all(&config, &links), Ok(2));
    let have: Vec<String> = list(&config).unwrap().into_iter().map(|s| s.link).collect();
    assert_eq!(
        have,
        [
            "https://a.example/p.json",
            "https://b.example/p.json",
            "https://d.example/p.json"
        ]
    );
    assert_eq!(add_all(&config, &links), Ok(0), "all are there");
    let many: Vec<String> = (0..MAX_SOURCES + 5)
        .map(|i| format!("https://s{i}.example/p.json"))
        .collect();
    assert_eq!(add_all(&config, &many), Ok(MAX_SOURCES - 3));
}

#[test]
fn a_list_names_itself_but_not_as_phoecords() {
    let name = |name: &str| {
        let text = format!(r#"{{"schema":1,"name":{name:?},"plugins":[]}}"#);
        own_name(&Index::parse(&text).unwrap())
    };
    assert_eq!(name(" Alex's plugins ").as_deref(), Some("Alex's plugins"));
    for bad in [
        "",
        "PhoeCord catalog",
        "The OFFICIAL list",
        "https://x.example",
    ] {
        assert_eq!(name(bad), None, "{bad}");
    }
    assert_eq!(name(&"x".repeat(MAX_NAME + 1)), None);
    assert_eq!(own_name(&Index::empty()), None);
}
