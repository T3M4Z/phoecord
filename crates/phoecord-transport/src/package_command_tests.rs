//! `/phoecord` subcommands of packages: listed with the built-in ones, run by their owner alone,
//! answered to the user only.

use crate::config::Config;
use crate::host::Shared;
use crate::{Engine, RequestOutcome};
use phoecord_core::{CommandSpec, Event, EventKind, Host, Manifest, Plugin, UiEvent, Val, Verdict};
use phoecord_plugin_runtime::Chain;
use phoecord_plugins::commands::Commands;
use serde_json::json;
use std::sync::{Arc, Mutex};

type Heard = Arc<Mutex<Vec<String>>>;

struct Package(Manifest, Heard);

impl Plugin for Package {
    fn manifest(&self) -> &Manifest {
        &self.0
    }

    fn wants(&self, event: &EventKind) -> bool {
        matches!(event, EventKind::Ui { .. })
    }

    fn on_event(&self, host: &mut dyn Host, event: Event<'_>) -> Verdict {
        if let Event::Ui(UiEvent::SlashCommand {
            command, options, ..
        }) = event
        {
            self.1.lock().unwrap().push(command.to_string());
            if command == "hello" {
                let who = options.first().map_or("", |(_, v)| v.as_str());
                host.command_reply(&format!("hi {who}")).unwrap();
            }
        }
        Verdict::Pass
    }
}

fn engine(name: &str) -> (Engine, Heard) {
    let dir = std::env::temp_dir().join(format!("phoecord-cmd-{name}-{}", std::process::id()));
    let heard = Heard::default();
    let mut m = Manifest::new("pack", "Pack", "0", "");
    for command in ["hello", "quiet", "toggle"] {
        m.commands
            .push(CommandSpec::new(command, "d").option("who", "w", false));
    }
    let chain = Chain::new(vec![Box::new(Commands::new(Vec::new()))]);
    chain.replace_dynamic(vec![Arc::new(Package(m, heard.clone()))]);
    let engine = Engine::new(chain, Shared::new(dir), Config::default());
    // Making the engine reads the (empty) config; switch both on after it.
    engine
        .chain
        .set_enabled(["commands".to_string(), "pack".to_string()]);
    (engine, heard)
}

fn run(engine: &Engine, sub: &str) -> (RequestOutcome, Vec<Val>) {
    let mut body = Some(Val::from_json(json!({
        "type": 2, "channel_id": "9", "nonce": "5",
        "data": {"name": "phoecord", "options": [
            {"type": 1, "name": sub, "options": [{"type": 3, "name": "who", "value": "you"}]}
        ]}
    })));
    let (outcome, effects) = engine.on_request_as(None, "POST", "/interactions", None, &mut body);
    (outcome, effects.locals)
}

fn shown(frames: &[Val]) -> Vec<&str> {
    frames
        .iter()
        .filter_map(|f| f.str_at(&["d", "content"]))
        .collect()
}

#[test]
fn a_packages_command_is_answered_by_it_and_never_reaches_discord() {
    let (engine, heard) = engine("run");
    let (outcome, frames) = run(&engine, "hello");
    assert!(matches!(outcome, RequestOutcome::Reply { status: 204, .. }));
    assert_eq!(shown(&frames), ["hi you"]);
    // No reply: the interaction ends with nothing shown.
    let (outcome, frames) = run(&engine, "quiet");
    assert!(matches!(outcome, RequestOutcome::Reply { status: 204, .. }));
    assert!(shown(&frames).is_empty());
    assert_eq!(*heard.lock().unwrap(), ["hello", "quiet"]);
}

#[test]
fn a_built_in_name_and_a_disabled_package_are_not_the_packages() {
    let (engine, heard) = engine("taken");
    run(&engine, "toggle");
    engine.chain.set_enabled(["commands".to_string()]);
    run(&engine, "hello");
    assert!(heard.lock().unwrap().is_empty());
}

#[test]
fn the_command_list_has_the_packages_commands_after_the_built_in_ones() {
    let (engine, _) = engine("list");
    let mut body = Val::from_json(json!({"application_commands": [], "applications": []}));
    let route = "/channels/9/application-command-index";
    let (changed, _) = engine.on_response_as(None, "GET", route, None, 200, &mut body);
    assert!(changed);
    let command = &body.get("application_commands").unwrap().as_list()[0];
    let names: Vec<_> = command
        .get("options")
        .unwrap()
        .as_list()
        .iter()
        .filter_map(|o| o.str_at(&["name"]))
        .collect();
    assert_eq!(names, ["plugins", "toggle", "hello", "quiet"]);
}
