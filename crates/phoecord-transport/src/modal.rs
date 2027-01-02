//! Plugin modals (task 2.3.12): the way from `Host::open_modal` to the client's window and the
//! answers back.
//!
//! A host that can draw the client's UI (an in-process launch on Phoenix) puts its own
//! [`ModalSink`] into [`Shared::modals`](crate::host::Shared::modals); every other host keeps
//! [`NoModals`], which refuses. What the user does with a modal comes back through
//! [`Engine::modal_event`], which runs the `UiEvent` for the opening plugin only.

use crate::config::Config;
use crate::{Effects, Engine};
use phoecord_core::channel_bookmarks as bookmarks;
use phoecord_core::{CloseReason, Modal, UiEvent};

/// Where a plugin's modal is shown. `plugin` is the opening plugin's id: it names the modal
/// together with its id, and is who the answers go back to.
pub trait ModalSink: Send + Sync {
    /// Shows `modal`, replacing the plugin's open modal of that id. The modal has passed
    /// [`Modal::check`].
    fn open(&self, plugin: &str, modal: Modal) -> Result<(), String>;
    /// [`ModalSink::open`] for an event of `account`, where several clients may show it.
    fn open_as(&self, account: Option<u64>, plugin: &str, modal: Modal) -> Result<(), String> {
        let _ = account;
        self.open(plugin, modal)
    }
    /// Closes the plugin's modal `id` without telling the plugin.
    fn close(&self, plugin: &str, id: &str);
}

/// The sink of a host that shows no modals.
pub struct NoModals;

impl ModalSink for NoModals {
    fn open(&self, _: &str, _: Modal) -> Result<(), String> {
        Err("Host::open_modal needs the loader's UI (an in-process launch)".into())
    }

    fn close(&self, _: &str, _: &str) {}
}

/// The window an event is about.
pub(crate) fn modal_of<'a>(event: &UiEvent<'a>) -> Option<&'a str> {
    match *event {
        UiEvent::ModalField { modal, .. }
        | UiEvent::ModalAction { modal, .. }
        | UiEvent::ModalClosed { modal, .. } => Some(modal),
        _ => None,
    }
}

impl Engine {
    /// A modal event (`ModalField`, `ModalAction`, `ModalClosed`) for `plugin` alone. What the
    /// plugin queues is returned for the transport to deliver at once. A plugin that is off or
    /// does not listen to it runs nothing (`Err` says why, for the log).
    pub fn modal_event(&self, plugin: &str, event: UiEvent<'_>) -> Result<Effects, String> {
        let account = self.ui_session(plugin, &event);
        if plugin == bookmarks::PLUGIN_ID
            && let UiEvent::ModalAction { modal, action } = event
            && let Some(result) = self.bookmark_editor_action(account, modal, action)
        {
            return result;
        }
        if let UiEvent::ModalClosed { modal, reason } = event
            // Replaced: the window that took its place is open, and its account was noted.
            && reason != CloseReason::Replaced
        {
            // Before the plugin runs: it may open the window again.
            self.shared.forget_modal(plugin, modal);
        }
        self.ui_event_as(account, plugin, event)
    }

    fn bookmark_editor_action(
        &self,
        account: Option<u64>,
        modal: &str,
        action: &str,
    ) -> Option<Result<Effects, String>> {
        let group_target = bookmarks::group_edit_target(modal);
        let channel = group_target
            .map(|(channel, _)| channel)
            .or_else(|| bookmarks::modal_channel(modal))?;
        let (saved, action, failure) = if let Some((_, group)) = group_target {
            if action == bookmarks::REMOVE_GROUP {
                let saved = self.remove_bookmark_group(group);
                (saved, action, bookmarks::REMOVE_GROUP_FAILED)
            } else {
                let name = action.strip_prefix(bookmarks::SAVE_GROUP_WITH_NAME)?;
                let saved = self.persist_group_name(group, name);
                (
                    saved,
                    bookmarks::SAVE_GROUP_NAME,
                    bookmarks::RENAME_GROUP_FAILED,
                )
            }
        } else if let Some(name) = action.strip_prefix(bookmarks::SAVE_BOOKMARK_WITH_NAME) {
            let saved = self.persist_bookmark_name(channel, name);
            (
                saved,
                bookmarks::SAVE_BOOKMARK_NAME,
                bookmarks::RENAME_BOOKMARK_FAILED,
            )
        } else if let Some(name) = action.strip_prefix(bookmarks::CREATE_GROUP_WITH_NAME) {
            let saved = self.persist_bookmark_groups(Some(channel), |_, rows| {
                let texts = rows.iter().map(|value| value.as_str().unwrap_or_default());
                if let Some(row) = bookmarks::new_group_row(texts, name, channel)? {
                    rows.push(row.into());
                    return Ok(true);
                }
                Ok(false)
            });
            (saved, bookmarks::CREATE_GROUP, bookmarks::CREATE_FAILED)
        } else {
            let edit = bookmarks::GroupEdit::from_action(modal, action)?;
            let saved = self.persist_bookmark_groups(Some(channel), |_, rows| {
                let texts = rows.iter().map(|value| value.as_str().unwrap_or_default());
                if let Some((index, row)) = edit.replacement(texts)? {
                    rows[index] = row.into();
                    return Ok(true);
                }
                Ok(false)
            });
            (saved, action, bookmarks::EDIT_FAILED)
        };
        Some(match saved {
            Ok(()) => self.ui_event_as(
                account,
                bookmarks::PLUGIN_ID,
                UiEvent::ModalAction { modal, action },
            ),
            Err(error) => {
                let failed = UiEvent::ModalAction {
                    modal,
                    action: failure,
                };
                let _ = self.ui_event_as(account, bookmarks::PLUGIN_ID, failed);
                Err(error)
            }
        })
    }

    fn persist_bookmark_name(&self, channel: u64, name: &str) -> Result<(), String> {
        use bookmarks::{BOOKMARKS, Bookmark, PLUGIN_ID};

        self.shared.persist_plugin_settings(|cfg| {
            if !cfg.is_enabled(PLUGIN_ID) {
                return Err("ChannelTabs is disabled".into());
            }
            let mut rows = cfg
                .plugins
                .get(PLUGIN_ID)
                .and_then(|table| table.get(BOOKMARKS))
                .and_then(toml::Value::as_array)
                .cloned()
                .ok_or("no bookmarks")?;
            let row = rows
                .iter_mut()
                .find(|row| {
                    row.as_str()
                        .and_then(Bookmark::parse)
                        .is_some_and(|bookmark| bookmark.channel == channel)
                })
                .ok_or("the channel is no longer bookmarked")?;
            let renamed = row
                .as_str()
                .and_then(|text| Bookmark::rename(text, name))
                .ok_or("invalid bookmark name")?;
            *row = renamed.into();
            cfg.set_plugin_setting(PLUGIN_ID, BOOKMARKS, rows.into())
                .map_err(|error| error.to_string())
        })
    }

    fn persist_group_name(&self, group: &str, name: &str) -> Result<(), String> {
        self.persist_bookmark_groups(None, |cfg, rows| {
            let texts = rows.iter().map(|value| value.as_str().unwrap_or_default());
            let Some((index, renamed)) = bookmarks::rename_group_row(texts, group, name)? else {
                return Ok(false);
            };
            rows[index] = renamed.into();
            replace_startup_bookmark_group(cfg, group, name.trim())?;
            Ok(true)
        })
    }

    fn remove_bookmark_group(&self, group: &str) -> Result<(), String> {
        self.persist_bookmark_groups(None, |cfg, rows| {
            let before = rows.len();
            rows.retain(|row| row.as_str().and_then(bookmarks::group_row_name) != Some(group));
            if rows.len() == before {
                return Ok(false);
            }
            replace_startup_bookmark_group(cfg, group, "")?;
            Ok(true)
        })
    }

    fn persist_bookmark_groups(
        &self,
        bookmark_channel: Option<u64>,
        edit: impl FnOnce(&mut Config, &mut Vec<toml::Value>) -> Result<bool, String>,
    ) -> Result<(), String> {
        use bookmarks::{BOOKMARK_GROUPS, BOOKMARKS, GROUPS_ALIAS, PLUGIN_ID, bookmarks_of};
        // Compute the change against the file under the same lock as other plugin settings.
        // The modal only carries the affected group and channel, so edits to other rows survive.
        self.shared.persist_plugin_settings(|cfg| {
            if !cfg.is_enabled(PLUGIN_ID) {
                return Err("ChannelTabs is disabled".into());
            }
            let table = cfg
                .plugins
                .get(PLUGIN_ID)
                .ok_or("no ChannelTabs settings")?;
            if let Some(channel) = bookmark_channel {
                let bookmarks = table
                    .get(BOOKMARKS)
                    .and_then(toml::Value::as_array)
                    .ok_or("no bookmarks")?;
                let bookmarks = bookmarks_of(bookmarks.iter().filter_map(toml::Value::as_str));
                if !bookmarks.iter().any(|bookmark| bookmark.channel == channel) {
                    return Err("the channel is no longer bookmarked".into());
                }
            }
            let mut rows = match table
                .get(BOOKMARK_GROUPS)
                .or_else(|| table.get(GROUPS_ALIAS))
            {
                Some(toml::Value::Array(items)) => items.clone(),
                Some(_) => return Err("bookmark groups are not a list".into()),
                None => Vec::new(),
            };
            if edit(cfg, &mut rows)? {
                cfg.set_plugin_setting(PLUGIN_ID, BOOKMARK_GROUPS, rows.into())
                    .map_err(|error| error.to_string())?;
            }
            Ok(())
        })
    }

    /// A click on a message's row for `plugin` alone, as [`Engine::modal_event`]. The event names
    /// only the message; `channel` is where the plugin saw it, which says whose click it is.
    pub fn message_click(
        &self,
        plugin: &str,
        channel: Option<u64>,
        event: UiEvent<'_>,
    ) -> Result<Effects, String> {
        self.ui_event_as(self.place_account(channel, None), plugin, event)
    }

    fn ui_event_as(
        &self,
        account: Option<u64>,
        plugin: &str,
        event: UiEvent<'_>,
    ) -> Result<Effects, String> {
        let cfg = self.cfg();
        let mut host = crate::host::ProxyHost::new(&self.shared, &cfg).acting_as(account);
        if self.chain.ui_to(&mut host, plugin, event).is_none() {
            return Err(format!(
                "{plugin} is off or does not listen to {}",
                event.name()
            ));
        }
        Ok(self.finish(host))
    }
}

fn replace_startup_bookmark_group(
    cfg: &mut Config,
    old: &str,
    replacement: &str,
) -> Result<(), String> {
    use crate::config::snake_of;
    use bookmarks::{GROUP_ON_START, PLUGIN_ID};

    let startup = cfg.plugins.get(PLUGIN_ID).and_then(|table| {
        table
            .get(GROUP_ON_START)
            .or_else(|| table.get(&snake_of(GROUP_ON_START)))
            .and_then(toml::Value::as_str)
    });
    if startup.is_some_and(|name| name.trim() == old) {
        cfg.set_plugin_setting(PLUGIN_ID, GROUP_ON_START, replacement.into())
            .map_err(|error| error.to_string())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::{ProxyHost, Shared};
    use phoecord_core::{Event, EventKind, Host, Manifest, Plugin, Val, Verdict};
    use phoecord_plugin_runtime::Chain;
    use std::sync::{Arc, Mutex};

    #[derive(Default)]
    struct Recorder(Mutex<Vec<String>>);

    impl ModalSink for Recorder {
        fn open(&self, plugin: &str, modal: Modal) -> Result<(), String> {
            self.0
                .lock()
                .unwrap()
                .push(format!("open {plugin} {}", modal.id));
            Ok(())
        }

        fn close(&self, plugin: &str, id: &str) {
            self.0.lock().unwrap().push(format!("close {plugin} {id}"));
        }
    }

    /// Answers a modal's action with a local payload.
    struct Asker(Manifest);

    impl Plugin for Asker {
        fn manifest(&self) -> &Manifest {
            &self.0
        }
        fn wants(&self, e: &EventKind) -> bool {
            matches!(e, EventKind::Ui { name } if name.starts_with("modal_"))
        }
        fn on_event(&self, host: &mut dyn Host, e: Event<'_>) -> Verdict {
            if let Event::Ui(UiEvent::ModalAction { modal, action }) = e {
                host.emit_dispatch(Val::Str(format!("{modal}/{action}")));
            }
            Verdict::Pass
        }
    }

    fn dir(name: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!("phoecord-test-modal-{}-{name}", std::process::id()))
    }

    #[test]
    fn channel_tabs_edits_only_one_group_using_the_current_file() {
        use crate::menu::MenuClick;
        use phoecord_core::channel_bookmarks::{
            BOOKMARK_GROUPS, EDIT_GROUPS, GROUPS_ALIAS, PLUGIN_ID,
        };
        use phoecord_plugins::channel_tabs::ChannelTabs;

        let root = dir("channel-tabs-groups");
        std::fs::create_dir_all(&root).unwrap();
        let config_path = root.join("config.toml");
        let cfg: Config = toml::from_str(
            r#"
            [plugins.channel_tabs]
            enabled = true
            bookmarks = ["1/2/general", "@me/3/friend"]
            bookmark_groups = ["Work = discord://-/channels/@me/3"]
        "#,
        )
        .unwrap();
        cfg.save(&config_path).unwrap();
        let recorder = Arc::new(Recorder::default());
        let mut shared = Shared::with_notifier(root.join("plugins"), Box::new(|_, _| {}));
        shared.config_path = config_path.clone();
        shared.modals = recorder.clone();
        let engine = Engine::new(Chain::new(vec![Box::new(ChannelTabs::new())]), shared, cfg);
        engine
            .menu_action(
                PLUGIN_ID,
                EDIT_GROUPS,
                MenuClick::TitleBar {
                    channel_id: Some(2),
                },
            )
            .unwrap();
        let modal = "channel-tabs-groups:2";
        assert_eq!(
            *recorder.0.lock().unwrap(),
            [format!("open {PLUGIN_ID} {modal}")]
        );

        // A settings editor added another group after the modal's rows were drawn.
        let mut concurrent = Config::load(&config_path).unwrap();
        concurrent
            .set_plugin_setting(
                PLUGIN_ID,
                GROUPS_ALIAS,
                vec![
                    toml::Value::from("Work = discord://-/channels/@me/3"),
                    "Other = 99".into(),
                    "an unrecognized row".into(),
                ]
                .into(),
            )
            .unwrap();
        concurrent.save(&config_path).unwrap();
        let apply = |action| engine.modal_event(PLUGIN_ID, UiEvent::ModalAction { modal, action });
        apply("add:Work").unwrap();
        apply("add:Work").unwrap();
        let saved = Config::load(&config_path).unwrap();
        assert_eq!(
            saved.plugins[PLUGIN_ID][BOOKMARK_GROUPS],
            toml::Value::from(vec![
                "Work = discord://-/channels/@me/3, 2",
                "Other = 99",
                "an unrecognized row",
            ])
        );
        assert!(!saved.plugins[PLUGIN_ID].contains_key(GROUPS_ALIAS));
        assert!(apply("add:Missing group").is_err());
        apply("remove:Work").unwrap();
        assert_eq!(
            Config::load(&config_path).unwrap().plugins[PLUGIN_ID][BOOKMARK_GROUPS],
            toml::Value::from(vec![
                "Work = discord://-/channels/@me/3",
                "Other = 99",
                "an unrecognized row"
            ])
        );

        // Two windows can change different groups before either has a chance to redraw.
        std::thread::scope(|scope| {
            scope.spawn(|| apply("add:Work").unwrap());
            scope.spawn(|| apply("add:Other").unwrap());
        });
        let saved = Config::load(&config_path).unwrap();
        assert_eq!(
            saved.plugins[PLUGIN_ID][BOOKMARK_GROUPS],
            toml::Value::from(vec![
                "Work = discord://-/channels/@me/3, 2",
                "Other = 99, 2",
                "an unrecognized row",
            ])
        );
        assert_eq!(engine.cfg().plugins[PLUGIN_ID], saved.plugins[PLUGIN_ID]);
    }

    #[test]
    fn channel_tabs_creates_the_first_group_from_the_submitted_name() {
        use phoecord_core::channel_bookmarks::{
            BOOKMARK_GROUPS, CREATE_GROUP_WITH_NAME, PLUGIN_ID, group_modal_id,
        };
        use phoecord_plugins::channel_tabs::ChannelTabs;

        let root = dir("channel-tabs-create-group");
        std::fs::create_dir_all(&root).unwrap();
        let config_path = root.join("config.toml");
        let cfg: Config = toml::from_str(
            r#"
            [plugins.channel_tabs]
            enabled = true
            bookmarks = ["1/2/general", "@me/3/friend"]
        "#,
        )
        .unwrap();
        cfg.save(&config_path).unwrap();
        let mut shared = Shared::with_notifier(root.join("plugins"), Box::new(|_, _| {}));
        shared.config_path = config_path.clone();
        shared.modals = Arc::new(Recorder::default());
        let engine = Engine::new(Chain::new(vec![Box::new(ChannelTabs::new())]), shared, cfg);
        let modal = group_modal_id(2);
        let create = |modal: &str, name: &str| {
            let action = format!("{CREATE_GROUP_WITH_NAME}{name}");
            engine.modal_event(
                PLUGIN_ID,
                UiEvent::ModalAction {
                    modal,
                    action: &action,
                },
            )
        };
        assert!(create(&group_modal_id(77), "Unstarred channel").is_err());
        assert!(create(&modal, " ").is_err());
        for _ in 0..2 {
            create(&modal, "  Work: Проект = Design  ").unwrap();
        }
        assert!(create(&modal, "").is_err());
        let saved = Config::load(&config_path).unwrap();
        assert_eq!(
            saved.plugins[PLUGIN_ID][BOOKMARK_GROUPS],
            toml::Value::from(vec!["Work: Проект = Design = 2"]),
        );
        assert_eq!(engine.cfg().plugins[PLUGIN_ID], saved.plugins[PLUGIN_ID]);
    }

    #[test]
    fn channel_tabs_renames_only_the_current_bookmark() {
        use phoecord_core::channel_bookmarks::{
            BOOKMARK_GROUPS, BOOKMARKS, MAX_BOOKMARK_NAME, PLUGIN_ID, SAVE_BOOKMARK_WITH_NAME,
            group_modal_id,
        };
        use phoecord_plugins::channel_tabs::ChannelTabs;

        let root = dir("channel-tabs-rename-bookmark");
        std::fs::create_dir_all(&root).unwrap();
        let config_path = root.join("config.toml");
        let mut cfg: Config = toml::from_str(
            r#"
            [plugins.channel_tabs]
            enabled = true
            bookmarks = ["https://discord.com/channels/1/2/9 | Старое", "@me/3/friend"]
            bookmarkGroups = ["Work = 2, 3"]
        "#,
        )
        .unwrap();
        cfg.save(&config_path).unwrap();
        let mut shared = Shared::with_notifier(root.join("plugins"), Box::new(|_, _| {}));
        shared.config_path = config_path.clone();
        shared.modals = Arc::new(Recorder::default());
        let engine = Engine::new(
            Chain::new(vec![Box::new(ChannelTabs::new())]),
            shared,
            cfg.clone(),
        );
        cfg.set_plugin_setting(
            PLUGIN_ID,
            BOOKMARKS,
            toml::Value::from(vec![
                "https://discord.com/channels/1/2/9 | Старое",
                "@me/3/Updated friend",
            ]),
        )
        .unwrap();
        cfg.save(&config_path).unwrap();

        let modal = group_modal_id(2);
        let save = |name: &str| {
            let action = format!("{SAVE_BOOKMARK_WITH_NAME}{name}");
            engine.modal_event(
                PLUGIN_ID,
                UiEvent::ModalAction {
                    modal: &modal,
                    action: &action,
                },
            )
        };
        save("Релизы | Work").unwrap();
        let saved = Config::load(&config_path).unwrap();
        assert_eq!(
            saved.plugins[PLUGIN_ID][BOOKMARKS],
            toml::Value::from(vec![
                "https://discord.com/channels/1/2/9 | Релизы | Work",
                "@me/3/Updated friend",
            ])
        );
        assert_eq!(
            saved.plugins[PLUGIN_ID][BOOKMARK_GROUPS],
            cfg.plugins[PLUGIN_ID][BOOKMARK_GROUPS]
        );
        assert_eq!(engine.cfg().plugins[PLUGIN_ID], saved.plugins[PLUGIN_ID]);
        let bytes = std::fs::read(&config_path).unwrap();
        assert!(save(" ").is_err());
        assert!(save(&"Я".repeat(MAX_BOOKMARK_NAME + 1)).is_err());
        assert_eq!(std::fs::read(&config_path).unwrap(), bytes);
    }

    #[test]
    fn channel_tabs_updates_the_startup_setting_when_editing_a_group() {
        use phoecord_core::channel_bookmarks::{
            BOOKMARK_GROUPS, BOOKMARKS, PLUGIN_ID, REMOVE_GROUP, SAVE_GROUP_WITH_NAME,
            group_edit_modal,
        };
        use phoecord_plugins::channel_tabs::{ChannelTabs, GROUP_ON_START};

        let root = dir("channel-tabs-rename-group");
        std::fs::create_dir_all(&root).unwrap();
        let config_path = root.join("config.toml");
        let mut cfg: Config = toml::from_str(
            r#"
            [plugins.channel_tabs]
            enabled = true
            bookmarks = ["1/2/general", "@me/3/friend"]
            bookmark_group_on_start = " Work: Archive "
            bookmark_groups = ["Work: Archive = https://discord.com/channels/1/2", "Friends = 3"]
        "#,
        )
        .unwrap();
        cfg.save(&config_path).unwrap();
        let mut shared = Shared::with_notifier(root.join("plugins"), Box::new(|_, _| {}));
        shared.config_path = config_path.clone();
        shared.modals = Arc::new(Recorder::default());
        let engine = Engine::new(
            Chain::new(vec![Box::new(ChannelTabs::new())]),
            shared,
            cfg.clone(),
        );
        cfg.set_plugin_setting(
            PLUGIN_ID,
            BOOKMARK_GROUPS,
            toml::Value::from(vec![
                "Work: Archive = https://discord.com/channels/1/2,  3",
                "Friends = 3",
            ]),
        )
        .unwrap();
        cfg.save(&config_path).unwrap();
        let modal = group_edit_modal(8, "Work: Archive");
        let save = |name: &str| {
            let action = format!("{SAVE_GROUP_WITH_NAME}{name}");
            engine.modal_event(
                PLUGIN_ID,
                UiEvent::ModalAction {
                    modal: &modal,
                    action: &action,
                },
            )
        };
        let bytes = std::fs::read(&config_path).unwrap();
        assert!(save("Friends").is_err());
        assert_eq!(std::fs::read(&config_path).unwrap(), bytes);
        save("  Релизы = Work  ").unwrap();
        let saved = Config::load(&config_path).unwrap();
        let settings = &saved.plugins[PLUGIN_ID];
        assert_eq!(
            settings[BOOKMARK_GROUPS],
            toml::Value::from(vec![
                "Релизы = Work = https://discord.com/channels/1/2,  3",
                "Friends = 3",
            ])
        );
        assert_eq!(settings[GROUP_ON_START].as_str(), Some("Релизы = Work"));
        assert!(!settings.contains_key("bookmark_group_on_start"));
        assert_eq!(&engine.cfg().plugins[PLUGIN_ID], settings);

        let modal = group_edit_modal(8, "Релизы = Work");
        for _ in 0..2 {
            engine
                .modal_event(
                    PLUGIN_ID,
                    UiEvent::ModalAction {
                        modal: &modal,
                        action: REMOVE_GROUP,
                    },
                )
                .unwrap();
        }
        let after_removal = Config::load(&config_path).unwrap();
        let remaining = &after_removal.plugins[PLUGIN_ID];
        assert_eq!(
            remaining[BOOKMARK_GROUPS],
            toml::Value::from(vec!["Friends = 3"])
        );
        assert_eq!(remaining[BOOKMARKS], settings[BOOKMARKS]);
        assert_eq!(remaining[GROUP_ON_START].as_str(), Some(""));
        assert_eq!(&engine.cfg().plugins[PLUGIN_ID], remaining);
    }

    #[test]
    fn a_host_without_a_sink_refuses_and_one_with_a_sink_is_told() {
        let shared = Shared::new(dir("sink"));
        let cfg = Config::default();
        let mut host = ProxyHost::new(&shared, &cfg);
        phoecord_core::ChainHost::begin_plugin(&mut host, "raw");
        let refused = host.open_modal(Modal::new("m", "t"));
        assert!(refused.unwrap_err().contains("in-process"));

        let mut shared = Shared::new(dir("sink2"));
        let recorder = Arc::new(Recorder::default());
        shared.modals = recorder.clone();
        let mut host = ProxyHost::new(&shared, &cfg);
        phoecord_core::ChainHost::begin_plugin(&mut host, "raw");
        assert_eq!(host.open_modal(Modal::new("m", "t")), Ok(()));
        assert!(
            host.open_modal(Modal::new("", "t")).is_err(),
            "checked first"
        );
        host.close_modal("m");
        assert_eq!(*recorder.0.lock().unwrap(), ["open raw m", "close raw m"]);
    }

    #[test]
    fn an_event_goes_to_the_opening_plugin_alone() {
        let plugins: Vec<Box<dyn Plugin>> = ["a", "b"]
            .iter()
            .map(|id| Box::new(Asker(Manifest::new(*id, *id, "0", ""))) as Box<dyn Plugin>)
            .collect();
        let engine = Engine::new(
            Chain::new(plugins),
            Shared::new(dir("event")),
            Config::default(),
        );
        engine.chain.set_enabled(["a".to_string(), "b".to_string()]);
        let effects = engine
            .modal_event(
                "a",
                UiEvent::ModalAction {
                    modal: "m",
                    action: "ok",
                },
            )
            .unwrap();
        assert_eq!(effects.locals, [Val::Str("m/ok".into())]);
        engine.chain.set_enabled(["b".to_string()]);
        assert!(
            engine
                .modal_event(
                    "a",
                    UiEvent::ModalAction {
                        modal: "m",
                        action: "ok"
                    }
                )
                .is_err()
        );
        let off = engine.modal_event(
            "nobody",
            UiEvent::ModalClosed {
                modal: "m",
                reason: phoecord_core::CloseReason::Escape,
            },
        );
        assert!(off.is_err());
    }
}
