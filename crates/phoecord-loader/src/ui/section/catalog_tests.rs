use super::*;
use crate::ui::section::{Effect, State, plugins, presses};
use crate::ui::settings::Source;
use phoecord_catalog::index::Index;
use phoecord_catalog::store::Store;
use phoecord_transport::config::Config;
use std::path::Path;

fn ui(key: &str, vars: &[(&str, &str)]) -> String {
    if vars.is_empty() {
        return key.to_string();
    }
    let args: Vec<String> = vars.iter().map(|(k, v)| format!("{k}={v}")).collect();
    format!("{key}[{}]", args.join(","))
}

const LINK: &str = "https://a.example/p.json";

fn source() -> CatalogSource {
    CatalogSource {
        link: LINK.into(),
        name: Some("Mine".into()),
    }
}

fn entry(id: &str, version: &str, extra: &str) -> String {
    format!(
        r#"{{"id":"{id}","name":"Name {id}","author":"Aigerim","description":"About {id}","version":"{version}","download":"https://example.com/{id}.zip","sha256":"{}","rights":["notify"]{extra}}}"#,
        "a".repeat(64)
    )
}

fn list(origin: Origin, entries: &[String]) -> Loaded {
    let text = format!(r#"{{"schema":1,"plugins":[{}]}}"#, entries.join(","));
    Loaded {
        origin,
        index: Ok(Index::parse(&text).unwrap()),
    }
}

fn read(lists: Vec<Loaded>) -> Catalog {
    Catalog {
        load: Load::Ready(Arc::new(lists)),
        ..Catalog::default()
    }
}

/// Every text of `nodes`, cards included.
fn words(nodes: &[Node]) -> Vec<String> {
    let mut out = Vec::new();
    for node in nodes {
        match node {
            Node::Heading(t) | Node::Text(t) | Node::Muted(t) | Node::Alert(t) => {
                out.push(t.clone())
            }
            Node::Buttons(b) => out.extend(b.iter().map(|b| b.label.clone())),
            Node::Card { children, .. } => out.extend(words(children)),
            Node::Listed { name, .. } => out.push(name.clone()),
            _ => {}
        }
    }
    out
}

fn installs(nodes: &[Node]) -> Vec<(String, Option<String>)> {
    presses(nodes)
        .into_iter()
        .filter_map(|p| match p {
            Press::CatalogInstall { id, source } => Some((id.clone(), source.clone())),
            _ => None,
        })
        .collect()
}

fn has(nodes: &[Node], text: &str) -> bool {
    words(nodes).iter().any(|w| w == text)
}

/// Package `id` of version 1.0.0 in `store`, marked as from `mark` when there is one.
fn package(store: &Store, id: &str, mark: Option<Option<&str>>) {
    let dir = store.root.join(id);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("plugin.toml"),
        format!("id = \"{id}\"\nname = \"Name {id}\"\nversion = \"1.0.0\"\napi = 1\n"),
    )
    .unwrap();
    std::fs::write(dir.join("plugin.wasm"), b"x").unwrap();
    if let Some(source) = mark {
        Mark {
            version: "1.0.0".into(),
            sha256: "a".repeat(64),
            source: source.map(str::to_string),
            checked: false,
        }
        .write(&dir)
        .unwrap();
    }
}

/// The community's part of the page, all of it.
fn community(state: &Catalog, local: &Local) -> Vec<Node> {
    found(state, local, "")
}

/// As [`community`], with `query` searched for.
fn found(state: &Catalog, local: &Local, query: &str) -> Vec<Node> {
    nodes(state, local, query, Show::All, &ui)
}

/// The whole page, with no built-in plugins.
fn whole(state: &State, local: &Local) -> Vec<Node> {
    let source = Source {
        manifests: &[],
        packages: &[],
        crashed: &Default::default(),
        config: &Config::default(),
        rights: &|_| Vec::new(),
        ui: &|key| key.to_string(),
        plugin_t: &|_, key| key.to_string(),
    };
    plugins(state, &source, true, local, &ui)
}

fn store(t: &Path) -> Store {
    Store::new(t, &t.join("config.toml"))
}

#[test]
fn loading_says_so_and_offers_nothing() {
    let state = Catalog {
        load: Load::Loading,
        ..Catalog::default()
    };
    let page = community(&state, &Local::default());
    assert!(has(&page, "gui-catalog-loading"));
    assert!(!has(&page, "gui-catalog-refresh"));
    assert!(installs(&page).is_empty());
}

#[test]
fn a_list_that_failed_has_a_retry_and_does_not_hide_the_others() {
    let failed = Loaded {
        origin: Origin::Official,
        index: Err(Error::Download("no\u{202e} network".into())),
    };
    let state = read(vec![
        failed,
        list(Origin::Custom(source()), &[entry("p1", "1.0.0", "")]),
    ]);
    let page = community(&state, &Local::default());
    assert!(has(
        &page,
        "gui-catalog-failed[why=gui-pkg-err-download[why=no network]]"
    ));
    assert!(has(&page, "gui-catalog-retry"));
    assert!(has(&page, "Mine"));
    assert!(has(&page, "gui-source-unchecked"));
    assert_eq!(installs(&page), [("p1".into(), Some(LINK.into()))]);
}

#[test]
fn an_empty_catalog_and_a_search_with_nothing_say_different_things() {
    let empty = read(vec![list(Origin::Official, &[])]);
    let page = community(&empty, &Local::default());
    assert!(has(&page, "gui-catalog-empty"));
    assert!(!has(&page, "phoenix-settings-no-match"));

    let state = read(vec![list(
        Origin::Official,
        &[entry("p1", "1.0.0", ""), entry("p2", "1.0.0", "")],
    )]);
    assert_eq!(
        installs(&found(&state, &Local::default(), "ABOUT P2")),
        [("p2".into(), None)]
    );
    assert!(found(&state, &Local::default(), "zzz").is_empty());
    let mut state = State {
        catalog: state,
        ..State::default()
    };
    state.view.query = "zzz".into();
    let page = whole(&state, &Local::default());
    assert!(has(&page, "phoenix-settings-no-match") && installs(&page).is_empty());
}

#[test]
fn checked_is_said_per_entry_of_the_official_list_only() {
    let state = read(vec![
        list(
            Origin::Official,
            &[
                entry("p1", "1.0.0", r#","checked":true"#),
                entry("p2", "1.0.0", ""),
            ],
        ),
        list(Origin::Custom(source()), &[entry("p3", "1.0.0", "")]),
    ]);
    let said = words(&community(&state, &Local::default()));
    let count = |w: &str| said.iter().filter(|s| *s == w).count();
    assert_eq!(count("gui-catalog-checked"), 1);
    assert_eq!(count("gui-catalog-unchecked"), 1);
    assert_eq!(count("gui-source-unchecked"), 1);
}

#[test]
fn installed_updates_and_another_place_are_told_apart() {
    let t = tempfile::tempdir().unwrap();
    let s = store(t.path());
    package(&s, "current", Some(None));
    package(&s, "old", Some(None));
    package(&s, "byhand", None);
    package(&s, "gone", Some(Some("https://gone.example/p.json")));
    let state = read(vec![list(
        Origin::Official,
        &[
            entry("current", "1.0.0", ""),
            entry("old", "2.0.0", ""),
            entry("byhand", "1.0.0", ""),
        ],
    )]);
    let local = local(Vec::new(), &s.list(), &state.load);
    assert_eq!(local.updates.len(), 1);
    // Installed ones are left to their package cards; the one with an update stays.
    let page = community(&state, &local);
    assert!(has(&page, "gui-catalog-update[version=2.0.0]"));
    assert_eq!(installs(&page), [("old".into(), None)]);
    let updates = nodes(&state, &local, "", Show::Updates, &ui);
    assert_eq!(installs(&updates), [("old".into(), None)]);
    // The count, "Update all" and the orphan are above the list.
    let state = State {
        catalog: state,
        ..State::default()
    };
    let page = whole(&state, &local);
    assert!(has(&page, "gui-catalog-updates[count=1]"));
    assert!(has(&page, "gui-catalog-update-all"));
    assert!(has(&page, "gui-catalog-refresh"));
    assert!(has(
        &page,
        "gui-source-orphan[name=Name gone,source=https://gone.example/p.json]"
    ));
}

#[test]
fn while_one_is_installing_nothing_else_can_be_clicked() {
    let mut state = read(vec![list(
        Origin::Official,
        &[entry("p1", "1.0.0", ""), entry("p2", "1.0.0", "")],
    )]);
    state.job = Some(Job::Install {
        id: "p1".into(),
        source: None,
    });
    let page = community(&state, &Local::default());
    assert!(has(&page, "phoenix-catalog-installing"));
    assert!(installs(&page).is_empty());
    state.job = Some(Job::UpdateAll);
    let page = community(&state, &Local::default());
    assert!(installs(&page).is_empty());
    let state = State {
        catalog: state,
        ..State::default()
    };
    assert!(has(
        &whole(&state, &Local::default()),
        "phoenix-catalog-updating"
    ));
}

#[test]
fn two_hundred_entries_are_all_there_and_the_search_cuts_them() {
    let entries: Vec<String> = (0..200)
        .map(|i| entry(&format!("p{i:03}"), "1.0.0", ""))
        .collect();
    let state = read(vec![list(Origin::Official, &entries)]);
    assert_eq!(installs(&community(&state, &Local::default())).len(), 200);
    assert_eq!(installs(&found(&state, &Local::default(), "p150")).len(), 1);
}

#[test]
fn lists_are_read_again_after_a_failure_or_another_set_of_sources() {
    assert!(Load::Idle.stale(&[]));
    assert!(!Load::Loading.stale(&[]));
    let ready = read(vec![list(Origin::Official, &[])]).load;
    assert!(!ready.stale(&[]));
    assert!(ready.stale(&[source()]));
    let failed = read(vec![Loaded {
        origin: Origin::Official,
        index: Err(Error::NotHttps),
    }])
    .load;
    assert!(failed.stale(&[]));
}

#[test]
fn an_entry_is_found_in_its_own_list_only() {
    let load = read(vec![
        list(Origin::Official, &[entry("p1", "1.0.0", "")]),
        list(Origin::Custom(source()), &[entry("p1", "3.0.0", "")]),
    ])
    .load;
    assert_eq!(load.find("p1", None).unwrap().0.version, "1.0.0");
    assert_eq!(load.find("p1", Some(LINK)).unwrap().0.version, "3.0.0");
    assert!(load.find("p1", Some("https://b.example/p.json")).is_none());
    assert!(load.find("p2", None).is_none());
}

#[test]
fn the_page_installs_through_presses() {
    let mut state = State::default();
    let press = Press::CatalogInstall {
        id: "p1".into(),
        source: None,
    };
    assert!(matches!(
        state.press(&press, false),
        Some(Effect::CatalogInstall { .. })
    ));
}

#[test]
fn the_page_has_its_title_and_the_entries() {
    let state = State {
        catalog: read(vec![list(Origin::Official, &[entry("p1", "1.0.0", "")])]),
        ..State::default()
    };
    let page = whole(&state, &Local::default());
    assert!(matches!(&page[0], Node::Title(t) if t == "phoenix-plugins-title"));
    assert_eq!(installs(&page), [("p1".into(), None)]);
}

#[test]
fn every_string_of_the_catalog_is_in_english_and_russian() {
    for lang in ["en", "ru"] {
        let tr = phoecord_i18n::Localizer::new(lang);
        for key in KEYS {
            assert!(tr.try_t(key).is_some(), "{lang}: {key} missing");
        }
    }
}
