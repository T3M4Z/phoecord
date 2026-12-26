//! Exercise the real built-in chain and IPC replies without a Phoenix session.
use phoecord_loader::ipc::{Msg, decode_line, encode_line, plugins_lines};
use phoecord_plugin_runtime::Chain;
use phoecord_plugins::channel_tabs::{DM_MENU, ID, MENU, MENU_CLICK};
use phoecord_proxy::Proxy;
use phoecord_proxy::config::{Config, Paths};
use phoecord_proxy::ipc::UiHost;

fn round_trip(msg: Msg) -> Msg {
    decode_line(&encode_line(&msg).unwrap()).unwrap()
}

#[test]
fn channel_tabs_menu_and_settings_depend_on_the_serving_chain() {
    let dir = std::env::temp_dir().join(format!("phoecord-tabs-ui-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let paths = || Paths {
        config: dir.join("config.toml"),
        data: dir.join("data"),
    };
    let mut cfg = Config {
        language: Some("ru".into()),
        ..Config::default()
    };
    cfg.set_enabled(ID, true).unwrap();
    let proxy = Proxy::new(
        paths(),
        cfg.clone(),
        Chain::new(phoecord_plugins::builtin()),
        false,
    )
    .unwrap();
    phoecord_plugins::register_strings(&proxy.shared.strings);

    let Msg::MenuItems { items, .. } = round_trip(Msg::MenuItems {
        id: 1,
        items: proxy.menu_items(),
    }) else {
        unreachable!()
    };
    for (kind, entry) in [("channel", MENU), ("user", DM_MENU)] {
        assert!(items.iter().any(|i| i.plugin == ID
            && i.entry == entry
            && i.menu == kind
            && i.label.starts_with("ChannelTabs")));
    }

    let (lines, dropped) = plugins_lines(2, proxy.plugins());
    assert!(!dropped.iter().any(|id| id == ID));
    let mut infos = Vec::new();
    for line in lines {
        let Msg::PluginsList { plugins, .. } = round_trip(line) else {
            unreachable!()
        };
        infos.extend(plugins);
    }
    let plugin = infos.iter().find(|p| p.id == ID).unwrap();
    assert_eq!(plugin.name, "ChannelTabs");
    let field = plugin
        .settings
        .iter()
        .find(|f| f.key == MENU_CLICK)
        .unwrap();
    assert_eq!(field.default, "Ctrl");
    assert_eq!(field.options, ["Ctrl", "Ctrl+Shift", "Off"]);
    assert!(field.label.contains("ЛКМ"));

    // A disabled plugin still has a settings card.
    cfg.set_enabled(ID, false).unwrap();
    proxy.apply(cfg.clone());
    assert!(!proxy.menu_items().iter().any(|i| i.plugin == ID));
    assert!(proxy.plugins().iter().any(|p| p.id == ID));

    drop(proxy);
    cfg.set_enabled(ID, true).unwrap();
    // A proxy without this built-in can answer both requests successfully.
    let mut other = phoecord_plugins::builtin();
    other.retain(|p| p.manifest().id != ID);
    let stale = Proxy::new(paths(), cfg, Chain::new(other), false).unwrap();
    assert!(!stale.menu_items().iter().any(|i| i.plugin == ID));
    assert!(!stale.plugins().iter().any(|p| p.id == ID));
    assert!(!stale.plugins().is_empty());
    drop(stale);
    std::fs::remove_dir_all(dir).unwrap();
}
