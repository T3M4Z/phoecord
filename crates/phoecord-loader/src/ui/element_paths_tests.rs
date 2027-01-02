//! The element rules some plugins write, against the containers of a real client
//! (`tests/data/element-paths.json`, recorded with `phoecord theme elements`): a rule whose
//! names match nothing would do nothing, with no word about it.

use crate::element_ids::UNNAMED;
use crate::theme::elements::selector::{Level, Selector};
use crate::ui::collapsible_ui::{Effect, Hidden, Look, Now};
use phoecord_plugins::collapsible_ui::Part;

const RECORDING: &str = include_str!("../../tests/data/element-paths.json");

#[derive(serde::Deserialize)]
struct Recording {
    paths: Vec<Vec<String>>,
}

fn level(name: &str) -> Level<'_> {
    if name.split(':').next() == Some(UNNAMED) && !name.contains("::") {
        return Level::EMPTY;
    }
    Level {
        name: name.as_bytes(),
        ..Level::EMPTY
    }
}

/// Whether `select` matches a container of the recording.
fn matches_one(recording: &Recording, select: &str) -> bool {
    let selector = Selector::parse(select).unwrap_or_else(|e| panic!("{e}"));
    recording.paths.iter().any(|path| {
        let path: Vec<Level> = path.iter().map(|name| level(name)).collect();
        // Each container above a recorded one is one of the client's too.
        (1..=path.len()).any(|end| selector.matches(&path[..end]))
    })
}

fn recording() -> Recording {
    serde_json::from_str(RECORDING).expect("the recording reads")
}

#[test]
fn what_collapsible_ui_hides_is_in_the_client() {
    let mut hidden = Hidden::default();
    for part in Part::ALL {
        hidden.set(part, true);
    }
    let now = Now {
        hidden,
        in_call: Some(false),
        ..Now::default()
    };
    let css = Effect::of(now, Look::default())
        .css
        .expect("everything is hidden");
    let recording = recording();
    // The member lists and the chat bar were not on the recorded screen.
    for select in [
        "#rail-nav",
        "#channel-sidebar-resize",
        "#sidebar-nav",
        "#user-panels-host",
        "#title-bar #nav-back",
        "#title-bar #nav-forward",
        "#title-bar #inbox",
        "#title-bar #bug-reporter",
    ] {
        assert!(css.contains(select), "no rule for {select} any more");
        assert!(matches_one(&recording, select), "{select} matches nothing");
    }
    assert!(!matches_one(&recording, "#sidebar-nav #rail-nav"));
}

#[test]
fn the_bookmark_bar_makes_room_at_a_container_of_the_client() {
    assert!(crate::ui::bookmark_bar::css().contains("#app-body {"));
    assert!(matches_one(&recording(), "#app-body"));
}
