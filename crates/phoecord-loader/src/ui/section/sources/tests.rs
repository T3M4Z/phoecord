use super::super::catalog::{self, Job};
use super::super::tests::{as_saved, has, list_with, modal_of, ui, words};
use super::super::{Effect, State};
use super::*;
use phoecord_catalog::index::{Index, Mark};
use phoecord_catalog::store::Store;
use phoecord_transport::config::Config;
use std::sync::Arc;

const LINK: &str = "https://example.com/plugins.json";

fn index(entries: &[(&str, &str)]) -> Index {
    let entries: Vec<String> = entries
        .iter()
        .map(|(id, version)| {
            format!(
                r#"{{"id":"{id}","name":"{id} name","author":"Me","description":"About {id}",
                "version":"{version}","download":"https://example.com/{id}.js",
                "sha256":"{}","rights":[]}}"#,
                "a".repeat(64)
            )
        })
        .collect();
    Index::parse(&format!(
        r#"{{"schema":1,"plugins":[{}]}}"#,
        entries.join(",")
    ))
    .unwrap()
}

fn source() -> CatalogSource {
    CatalogSource {
        link: LINK.into(),
        name: Some("Mine".into()),
    }
}

/// What this computer holds: one source.
fn local() -> Local {
    Local {
        sources: vec![source()],
        ..Local::default()
    }
}

/// A page with one source that lists `entries`.
fn state(entries: &[(&str, &str)]) -> State {
    let mut state = State::default();
    state.sources.have = vec![source()];
    state.catalog.load = ready(vec![Loaded {
        origin: Origin::Custom(source()),
        index: Ok(index(entries)),
    }]);
    state
}

fn ready(lists: Vec<Loaded>) -> Load {
    Load::Ready(Arc::new(lists))
}

fn get(id: &str) -> Press {
    Press::CatalogInstall {
        id: id.into(),
        source: Some(LINK.into()),
    }
}

/// The Catalog page.
fn page(state: &State, local: &Local) -> Vec<Node> {
    as_saved(state, &Config::default(), 0, local)
}

/// The Plugins page.
fn plugins(state: &State, local: &Local) -> Vec<Node> {
    list_with(state, &Config::default(), 0, local)
}

/// An installed package `id` in `store`, from the source.
fn install(store: &Store, id: &str, version: &str) {
    let dir = store.root.join(id);
    std::fs::create_dir_all(&dir).unwrap();
    let toml = format!(
        "id = \"{id}\"\nname = \"{id}\"\nversion = \"{version}\"\ndescription = \"x\"\n\
         api = 1\nevents = []\n"
    );
    std::fs::write(dir.join("plugin.toml"), toml).unwrap();
    std::fs::write(dir.join("plugin.wasm"), b"\0asm").unwrap();
    Mark::of(&index(&[(id, version)]).plugins[0], Some(LINK))
        .write(&dir)
        .unwrap();
}

#[test]
fn the_window_opens_from_both_pages_and_installs_one_at_a_time() {
    let (mut state, local) = (state(&[("one", "1.0.0")]), local());
    assert!(has(&page(&state, &local), &Press::Sources));
    assert!(has(&plugins(&state, &local), &Press::Sources));
    state.press(&Press::SourceOpen(Some(LINK.into())), true);
    for nodes in [page(&state, &local), plugins(&state, &local)] {
        assert!(has(&modal_of(&nodes).unwrap().children, &get("one")));
    }
    state.catalog.job = Some(Job::UpdateAll);
    let nodes = page(&state, &local);
    assert!(!has(&modal_of(&nodes).unwrap().children, &get("one")));
    // A source removed since the lists were read offers nothing.
    state.catalog.job = None;
    let nodes = page(&state, &Local::default());
    assert!(!has(&modal_of(&nodes).unwrap().children, &get("one")));
}

#[test]
fn the_window_lists_searches_adds_and_deletes_sources() {
    let (mut state, local) = (state(&[("one", "1.0.0")]), local());
    assert!(state.press(&Press::Sources, true).is_none());
    let shown = |state: &State| words(&modal_of(&page(state, &local)).unwrap().children);
    let official = "phoenix-sources-official".to_string();
    let said = shown(&state);
    assert!(said.contains(&official) && said.contains(&"Mine".to_string()));
    assert!(said.contains(&"phoenix-sources-count[count=1]".to_string()));
    assert!(state.typed(&FieldId::SourceSearch, "mine").is_none());
    let said = shown(&state);
    assert!(!said.contains(&official) && said.contains(&"Mine".to_string()));
    state.typed(&FieldId::SourceSearch, "zzz");
    assert!(shown(&state).contains(&"phoenix-sources-no-match".to_string()));

    // The form, from the button at the top.
    assert!(has(&page(&state, &local), &Press::SourceNew));
    let opening = state.opening();
    assert!(state.press(&Press::SourceNew, true).is_none());
    assert!(state.opening() > opening, "the fields start empty");
    assert!(state.press(&Press::SourceAdd, true).is_none(), "no link");
    // Several at once; what cannot be added says why and is left out.
    let typed = format!("https://b.example/p.json\nnope\n{LINK}\nhttps://c.example/p.json");
    state.typed(&FieldId::SourceLinks, &typed);
    let said = shown(&state);
    for word in [
        "phoenix-sources-ready",
        "phoenix-sources-add-count[count=2]",
        "gui-source-err-https[why=]",
        "gui-source-err-duplicate[why=]",
    ] {
        assert!(said.contains(&word.to_string()), "{word}: {said:?}");
    }
    let file = ["https://c.example/p.json", "https://d.example/p.json"].map(String::from);
    state.sources.import(&file);
    match state.press(&Press::SourceAdd, true) {
        Some(Effect::SourceAdd(links)) => assert_eq!(
            links,
            [
                "https://b.example/p.json",
                "https://c.example/p.json",
                "https://d.example/p.json"
            ]
        ),
        other => panic!("{other:?}"),
    }
    state.sources.error = Some("why not".into());
    assert!(shown(&state).contains(&"why not".to_string()));
    state.source_added();
    assert_eq!(state.sources.at, Some(At::List), "back to the list");

    // Delete asks on its row; the official catalog has no such button.
    state.typed(&FieldId::SourceSearch, "");
    let (ask, remove) = (
        Press::SourceDelete(LINK.into()),
        Press::SourceRemove(LINK.into()),
    );
    assert!(has(&page(&state, &local), &ask) && !has(&page(&state, &local), &remove));
    assert!(state.press(&ask, true).is_none());
    assert!(has(&page(&state, &local), &remove));
    state.press(&Press::SourceKeep, true);
    assert!(!has(&page(&state, &local), &remove));
    assert!(matches!(state.press(&remove, true), Some(Effect::SourceRemove(l)) if l == LINK));
    assert!(state.modal_open() && state.escape() && !state.modal_open());
}

#[test]
fn a_long_link_leaves_room_for_the_question() {
    let link = format!("https://example.com/{}/plugins.json", "a".repeat(200));
    let source = CatalogSource {
        link: link.clone(),
        name: None,
    };
    let mut state = state(&[]);
    state.sources.have = vec![source.clone()];
    state.catalog.load = ready(vec![Loaded {
        origin: Origin::Custom(source.clone()),
        index: Ok(index(&[("one", "1.0.0")])),
    }]);
    let local = Local {
        sources: vec![source],
        ..Local::default()
    };
    state.press(&Press::Sources, true);
    // Found by the end of its link, which the row does not show while it asks.
    state.typed(&FieldId::SourceSearch, "plugins.json");
    let shown = |state: &State| words(&modal_of(&page(state, &local)).unwrap().children);
    let count = "phoenix-sources-count[count=1]".to_string();
    assert!(shown(&state).contains(&link) && shown(&state).contains(&count));
    state.press(&Press::SourceDelete(link.clone()), true);
    let said = shown(&state);
    assert!(said.contains(&"phoenix-sources-delete-yes".to_string()));
    assert!(!said.contains(&count) && !said.contains(&link), "{said:?}");
    assert!(
        said.iter()
            .filter(|s| s.starts_with("https://example.com/a"))
            .all(|s| s.chars().count() <= LABEL_ASKING),
        "{said:?}"
    );
    state.press(&Press::SourceKeep, true);
    assert!(shown(&state).contains(&link));
}

#[test]
fn the_links_are_given_away_as_text() {
    let (mut state, mut local) = (state(&[]), local());
    state.press(&Press::Sources, true);
    assert!(has(&page(&state, &local), &Press::SourceExport));
    state.press(&Press::SourceExport, true);
    let nodes = page(&state, &local);
    assert!(words(&modal_of(&nodes).unwrap().children).contains(&LINK.to_string()));
    for press in [Press::SourceCopy, Press::SourceSave] {
        assert!(has(&nodes, &press));
        match state.press(&press, true) {
            Some(Effect::SourceCopy(text) | Effect::SourceSave(text)) => {
                assert_eq!(sources::links_in(&text), [LINK]);
            }
            other => panic!("{other:?}"),
        }
    }
    local.sources.clear();
    state.press(&Press::Sources, true);
    assert!(
        !has(&page(&state, &local), &Press::SourceExport),
        "nothing to give"
    );
}

#[test]
fn a_source_is_called_what_the_user_then_the_list_calls_it() {
    let (mut state, mut local) = (state(&[]), local());
    let unnamed = CatalogSource {
        name: None,
        ..source()
    };
    let title = |state: &State, local: &Local| state.seen(local).name_of(LINK);
    let mut named = index(&[]);
    named.name = Some("Its own".into());
    state.catalog.load = ready(vec![Loaded {
        origin: Origin::Custom(unnamed.clone()),
        index: Ok(named),
    }]);
    assert_eq!(title(&state, &local), "Mine");
    local.sources = vec![unnamed];
    assert_eq!(title(&state, &local), "Its own");
    state.catalog.load = Load::Idle;
    assert_eq!(title(&state, &local), LINK);
}

#[test]
fn a_source_opens_its_plugins_and_a_plugin_its_source() {
    let (mut state, mut local) = (state(&[("one", "1.0.0"), ("hello_wasm", "1.0.0")]), local());
    let open = Press::SourceOpen(Some(LINK.into()));
    let mark = Mark::of(&index(&[("hello_wasm", "1.0.0")]).plugins[0], Some(LINK));
    local.marks.insert("hello_wasm".into(), Some(mark));
    state.press(&Press::Cog("hello_wasm".into()), true);
    let nodes = plugins(&state, &local);
    assert!(has(&modal_of(&nodes).unwrap().children, &open));
    state.press(&open, true);
    let nodes = page(&state, &local);
    let modal = modal_of(&nodes).unwrap();
    assert_eq!(modal.title, "Mine");
    assert!(has(&modal.children, &get("one")));
    assert!(!has(&modal.children, &get("hello_wasm")), "installed");
    assert!(words(&modal.children).contains(&"gui-catalog-installed".to_string()));
    // Its search, which starts empty at the next source.
    state.typed(&FieldId::SourceFind, "HELLO");
    let nodes = page(&state, &local);
    assert!(!has(&modal_of(&nodes).unwrap().children, &get("one")));
    state.typed(&FieldId::SourceFind, "about one");
    let nodes = page(&state, &local);
    assert!(has(&modal_of(&nodes).unwrap().children, &get("one")));
    state.typed(&FieldId::SourceFind, "zzz");
    state.press(&Press::Sources, true);
    assert_eq!(state.sources.at, Some(At::List));
    state.press(&Press::SourceAll, true);
    assert!(has(
        &modal_of(&page(&state, &local)).unwrap().children,
        &get("one")
    ));
}

#[test]
fn a_plugin_that_is_not_installed_has_a_window_too() {
    let (mut state, local) = (state(&[("one", "1.0.0"), ("two", "1.0.0")]), local());
    let info = Press::SourcePlugin {
        id: "one".into(),
        source: Some(LINK.into()),
    };
    let open = Press::SourceOpen(Some(LINK.into()));
    assert!(has(&page(&state, &local), &info), "on its card");
    state.press(&info, true);
    let nodes = page(&state, &local);
    let modal = modal_of(&nodes).unwrap();
    assert_eq!(modal.title, "one name");
    let said = words(&modal.children);
    for word in [
        "About one",
        "gui-plugins-meta[version=1.0.0,authors=Me]",
        "gui-catalog-rights-none",
        "Mine",
        LINK,
    ] {
        assert!(said.contains(&word.to_string()), "{word}: {said:?}");
    }
    assert!(has(&modal.children, &get("one")));
    assert!(!has(&modal.children, &get("two")));
    assert!(has(&modal.children, &open), "its source");
    assert!(modal.links.is_empty(), "nothing to go back to");
    // From the source's list there is a way back to it.
    state.press(&open, true);
    assert!(has(
        &modal_of(&page(&state, &local)).unwrap().children,
        &info
    ));
    state.press(&info, true);
    let nodes = page(&state, &local);
    assert_eq!(modal_of(&nodes).unwrap().links[0].press, open);
    // Read again, the list has it no more.
    state.catalog.load = ready(Vec::new());
    let nodes = page(&state, &local);
    let said = words(&modal_of(&nodes).unwrap().children);
    assert_eq!(said, ["phoenix-sources-gone"]);
}

#[test]
fn only_built_in_plugins_and_those_the_team_read_have_the_tick() {
    let (state, mut local) = (state(&[]), local());
    let entry = index(&[("hello_wasm", "1.0.0")]).plugins.remove(0);
    let checked = Entry {
        checked: true,
        ..entry.clone()
    };
    let ticks = |local: &Local| -> Vec<(String, bool)> {
        let tiles = plugins(&state, local).into_iter().flat_map(|n| match n {
            Node::Columns(cells) => cells,
            _ => Vec::new(),
        });
        let tiles = tiles.filter_map(|n| match n {
            Node::Plugin(t) => Some((t.name, t.verified)),
            _ => None,
        });
        tiles.collect()
    };
    for (mark, tick) in [
        (Some(Mark::of(&checked, None)), true),
        (Some(Mark::of(&entry, None)), false),
        (Some(Mark::of(&checked, Some(LINK))), false),
        (None, false),
    ] {
        local.marks.insert("hello_wasm".into(), mark);
        let ticks = ticks(&local);
        assert!(ticks.contains(&("Hello".to_string(), tick)), "{ticks:?}");
        assert!(ticks.contains(&("Every".to_string(), true)), "{ticks:?}");
    }
}

#[test]
fn an_update_comes_from_the_source_the_package_is_from() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path(), &dir.path().join("config.toml"));
    install(&store, "one", "1.0.0");
    let mut state = state(&[("one", "1.1.0")]);
    let read = |sources| catalog::local(sources, &store.list(), &state.catalog.load);
    let without = read(Vec::new());
    let local = read(vec![source()]);
    assert_eq!(local.updates.len(), 1);
    state.press(&Press::SourceOpen(Some(LINK.into())), true);
    let nodes = page(&state, &local);
    let modal = modal_of(&nodes).unwrap();
    assert!(words(&modal.children).contains(&"gui-catalog-update[version=1.1.0]".to_string()));
    assert!(has(&modal.children, &get("one")));
    assert!(!has(
        &modal_of(&page(&state, &without)).unwrap().children,
        &get("one")
    ));
}

#[test]
fn a_list_that_fails_says_why() {
    let (mut state, local) = (state(&[]), local());
    state.catalog.load = ready(vec![Loaded {
        origin: Origin::Custom(source()),
        index: Err(phoecord_catalog::store::Error::Download("offline".into())),
    }]);
    state.press(&Press::Sources, true);
    let said = |state: &State| words(&modal_of(&page(state, &local)).unwrap().children);
    assert!(said(&state).contains(&"phoenix-sources-failed".to_string()));
    state.press(&Press::SourceOpen(Some(LINK.into())), true);
    assert!(
        said(&state)
            .iter()
            .any(|w| w.starts_with("Mine: gui-source-failed"))
    );
}

#[test]
fn every_string_is_in_english_and_russian() {
    for lang in ["en", "ru"] {
        let tr = phoecord_i18n::Localizer::new(lang);
        for key in KEYS {
            assert!(tr.try_t(key).is_some(), "{lang}: {key} missing");
        }
    }
    assert_eq!(ui("k", &[]), "k");
}
