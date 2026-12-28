//! Installing and removing packages from the PhoeCord settings tab in Phoenix (task 2.3.3), from a
//! file or from the community catalog (4.5.10).
//!
//! Ruling 2026-11-27 (issue #206, a1): the tab links `phoecord-catalog::Store`. The user picks a
//! `.zip` or a package folder ([`stage`] checks it into `plugins-staging/`), or an entry of the
//! catalog ([`super::section::catalog`], a2; `phoecord-catalog` downloads, checks the hash and
//! stages it). Either way [`confirm`] turns what it asks for into plain words, [`add_origin`] says
//! where it is from, and on the user's yes the package is committed in this process.
//!
//! Like [`super::settings`], everything is plain data: the native page draws a [`Confirm`] or a
//! [`RemoveConfirm`] and calls back; the words come from the same strings as the installer's
//! Plugins tab (`gui-confirm-*`, `gui-asks-*`, `gui-remove-*`, `gui-pkg-err-*`).
//!
//! In an in-process launch [`engine_install`] / [`engine_remove`] also load or unload the package
//! in the loader's own engine. On the proxy transport the proxy watches `data/plugins/` and
//! `config.toml`, so [`Store::commit`] and [`Store::remove`] are all the tab has to call.

use phoecord_catalog::asks::{self, plain};
use phoecord_catalog::sources::{self, CatalogSource, Place};
use phoecord_catalog::store::{Candidate, Error, Store};
use phoecord_transport::config::Config;
use std::path::Path;

/// Words for the tab: a key and its Fluent arguments.
pub type Ui<'a> = &'a dyn Fn(&str, &[(&str, &str)]) -> String;

/// One line of the confirm dialog; `strong` lines are drawn as a warning.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub text: String,
    pub strong: bool,
}

/// The dialog shown before a staged package is installed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Confirm {
    pub id: String,
    /// "Install <name>?"
    pub title: String,
    pub description: String,
    /// Version and authors.
    pub byline: String,
    /// "Replaces the installed version <v>." on an update.
    pub replaces: Option<String>,
    /// Where it is from, whether it was checked, and what an update newly asks for.
    pub origin: Vec<Line>,
    pub sees_title: String,
    /// The events it reads; one "nothing" line when it reads none.
    pub sees: Vec<Line>,
    pub can_title: String,
    /// What it may do, in plain words; one "nothing beyond reading" line when it asks no rights.
    pub can: Vec<Line>,
    pub connects_title: String,
    /// The hosts it may `fetch`; empty when it connects nowhere.
    pub connects: Vec<String>,
    pub trust: String,
    pub yes: String,
    pub no: String,
}

/// The dialog shown before a package is removed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemoveConfirm {
    pub id: String,
    pub title: String,
    pub body: String,
    pub yes: String,
    pub no: String,
}

/// The package store over the data folder and `config.toml`.
pub fn store(data: &Path, config: &Path) -> Store {
    Store::new(data, config)
}

/// Stage the package at `path` (a `.zip`, a package folder, or its `plugin.toml` /
/// `plugin.wasm`, or a `.js` plugin), checking that its code loads. Takes a while (the WASM is compiled), so the
/// native page calls it off the client's UI thread.
/// `first_js`: see [`Store::verifier`].
pub fn stage(
    store: &Store,
    path: &Path,
    first_js: impl Fn() + Send + Sync + 'static,
) -> Result<Candidate, Error> {
    store.stage_path(path, &store.verifier(first_js))
}

/// What the user is asked before `c` is installed.
pub fn confirm(c: &Candidate, ui: Ui<'_>) -> Confirm {
    let m = &c.manifest.manifest;
    let byline = if m.authors.is_empty() {
        ui(
            "gui-plugins-meta-version",
            &[("version", &plain(&m.version))],
        )
    } else {
        let authors: Vec<String> = m.authors.iter().map(|a| plain(a)).collect();
        ui(
            "gui-plugins-meta",
            &[
                ("version", &plain(&m.version)),
                ("authors", &authors.join(", ")),
            ],
        )
    };
    let mut sees: Vec<Line> = c
        .asks
        .events
        .iter()
        .map(|e| Line {
            text: asks::event_text(e, |k| ui(k, &[])),
            strong: false,
        })
        .collect();
    if sees.is_empty() {
        sees.push(Line {
            text: ui("gui-asks-sees-nothing", &[]),
            strong: false,
        });
    }
    let mut can: Vec<Line> = c
        .asks
        .rights
        .iter()
        .map(|r| Line {
            text: right_text(ui, r),
            strong: asks::is_strong(r),
        })
        .collect();
    can.extend(c.asks.hide.iter().map(|h| Line {
        text: hide_text(ui, h),
        strong: false,
    }));
    if can.is_empty() {
        can.push(Line {
            text: ui("gui-asks-can-nothing", &[]),
            strong: false,
        });
    }
    Confirm {
        id: m.id.clone(),
        title: ui("gui-confirm-plugin-title", &[("name", &plain(&m.name))]),
        description: plain(&m.description),
        byline,
        replaces: c
            .replaces
            .as_ref()
            .map(|v| ui("gui-confirm-plugin-replaces", &[("version", v)])),
        origin: Vec::new(),
        sees_title: ui("gui-asks-sees", &[]),
        sees,
        can_title: ui("gui-asks-can", &[]),
        can,
        connects_title: ui("gui-asks-connects", &[]),
        connects: c.asks.fetch.iter().map(|h| plain(h)).collect(),
        trust: ui("gui-confirm-plugin-trust", &[]),
        yes: ui("gui-confirm-install", &[]),
        no: ui("gui-cancel", &[]),
    }
}

/// Says in `confirm` where `c` is from, as the window's dialog does: that it moves from another
/// place, its source, whether it was checked, and what this version newly asks for. A file or a
/// link has no list to speak of.
pub fn add_origin(
    confirm: &mut Confirm,
    store: &Store,
    sources: &[CatalogSource],
    c: &Candidate,
    ui: Ui<'_>,
) {
    let line = |text: String, strong: bool| Line { text, strong };
    let word = |key: &str, strong: bool| line(ui(key, &[]), strong);
    let out = &mut confirm.origin;
    if let Some((from, to)) = sources::moves(store, c) {
        let from = place_name(&from, sources, ui);
        let to = place_name(&to, sources, ui);
        let name = plain(&c.manifest.manifest.name);
        let args = [("name", name.as_str()), ("from", &from), ("to", &to)];
        out.push(line(ui("gui-source-moved", &args), true));
    }
    if let Some(mark) = &c.from_catalog {
        if let Some(link) = &mark.source {
            let source = place_name(&Place::Source(link.clone()), sources, ui);
            out.push(line(ui("gui-source-from", &[("source", &source)]), false));
        }
        if mark.checked {
            out.push(word("gui-catalog-checked", false));
        } else {
            if mark.source.is_none() {
                out.push(word("gui-catalog-unchecked", true));
            }
            out.push(word("gui-catalog-warning", true));
        }
    }
    let new = store.new_in_update(c);
    if new.is_empty() {
        return;
    }
    out.push(word("gui-source-new", true));
    if new.unchecked {
        out.push(word("gui-source-new-unchecked", true));
    }
    let events = new.asks.events.iter();
    out.extend(events.map(|e| line(asks::event_text(e, |k| ui(k, &[])), true)));
    let rights = new.asks.rights.iter();
    out.extend(rights.map(|r| line(right_text(ui, r), true)));
    out.extend(new.asks.fetch.iter().map(|h| line(plain(h), true)));
    out.extend(new.asks.hide.iter().map(|h| line(hide_text(ui, h), true)));
}

/// The name of a place a package is from.
pub fn place_name(place: &Place, sources: &[CatalogSource], ui: Ui<'_>) -> String {
    match place {
        Place::Hand => ui("gui-source-hand", &[]),
        Place::Official => ui("gui-source-official", &[]),
        Place::Source(link) => sources::find(sources, link)
            .and_then(|s| s.name.as_deref())
            .map_or_else(|| plain(link), plain),
    }
}

/// The words for right `name`, the name itself when the bundle lacks them.
pub(super) fn right_text(ui: Ui<'_>, name: &str) -> String {
    let key = asks::right_key(name);
    let text = ui(&key, &[]);
    if text == key { name.to_string() } else { text }
}

/// The words for a part a package hides.
fn hide_text(ui: Ui<'_>, name: &str) -> String {
    ui(&asks::hide_key(name), &[("name", &plain(name))])
}

/// What the user is asked before package `id` (shown as `name`) is removed.
pub fn remove_confirm(id: &str, name: &str, ui: Ui<'_>) -> RemoveConfirm {
    RemoveConfirm {
        id: id.to_string(),
        title: ui("gui-remove-title", &[("name", name)]),
        body: ui("gui-remove-body", &[]),
        yes: ui("gui-remove", &[]),
        no: ui("gui-cancel", &[]),
    }
}

/// Plain words for a package error, with what to do next.
pub fn error_text(e: &Error, ui: Ui<'_>) -> String {
    match e {
        Error::NotAPackage => ui("gui-pkg-err-not-package", &[]),
        Error::NoWasm => ui("gui-pkg-err-no-wasm", &[]),
        Error::TooBig => ui(
            "gui-pkg-err-too-big",
            &[(
                "mb",
                &(phoecord_catalog::store::MAX_BYTES / 1024 / 1024).to_string(),
            )],
        ),
        Error::UnsafePath(p) => ui("gui-pkg-err-unsafe", &[("path", p)]),
        Error::Manifest(why) => ui("gui-pkg-err-manifest", &[("why", why)]),
        Error::Broken(why) => ui("gui-pkg-err-broken", &[("why", why)]),
        Error::NotHttps => ui("gui-pkg-err-https", &[]),
        Error::Download(why) => ui("gui-pkg-err-download", &[("why", why)]),
        Error::Io(why) => ui("gui-pkg-err-io", &[("why", why)]),
        Error::Index(why) => ui("gui-pkg-err-index", &[("why", why)]),
        Error::NotInCatalog(_) => ui("gui-pkg-err-not-in-catalog", &[]),
        Error::HashMismatch => ui("gui-pkg-err-hash", &[]),
        Error::CatalogMismatch(why) => ui("gui-pkg-err-catalog-mismatch", &[("why", why)]),
    }
}

/// [`Ui`] over a localizer.
pub fn localized(tr: &phoecord_i18n::Localizer) -> impl Fn(&str, &[(&str, &str)]) -> String + '_ {
    move |key, vars| {
        let mut a = phoecord_i18n::Args::new();
        for (k, v) in vars {
            a.set(*k, v.to_string());
        }
        tr.t_args(key, &a)
    }
}

/// Install staged `c` and load it into the running `engine`: a first install is switched on, an
/// update keeps its data and switch. Compiles the WASM, so call it off the client's UI thread.
/// The store writes `config.toml` under the engine's config lock, so a settings edit or a
/// plugin's `set_plugin_enabled` at the same moment cannot overwrite it.
pub fn engine_install(
    engine: &phoecord_transport::Engine,
    store: &Store,
    c: &Candidate,
) -> Result<String, Error> {
    let id = engine.shared.with_config_lock(|| store.commit(c))?;
    reload(engine, store)?;
    engine.sync_packages();
    Ok(id)
}

/// Remove package `id` (its folder, its data and its config entry) and unload it from `engine`.
/// The plugin is switched off in the engine first, so it gets no more events (and writes no more
/// data) while its folder is deleted.
pub fn engine_remove(
    engine: &phoecord_transport::Engine,
    store: &Store,
    id: &str,
) -> Result<String, Error> {
    engine
        .shared
        .with_config_lock(|| store.set_enabled(id, false))?;
    reload(engine, store)?;
    let id = engine.shared.with_config_lock(|| store.remove(id))?;
    reload(engine, store)?;
    engine.sync_packages();
    Ok(id)
}

/// After the store changed packages on its own ("Update all"): hand the engine the new config and
/// have it load them.
pub fn engine_refresh(engine: &phoecord_transport::Engine, store: &Store) -> Result<(), Error> {
    reload(engine, store)?;
    engine.sync_packages();
    Ok(())
}

/// `change` of `config.toml` that is no install (a source added), under the engine's config lock;
/// the engine then has what it left.
pub fn engine_change<R>(
    engine: &phoecord_transport::Engine,
    store: &Store,
    change: impl FnOnce() -> R,
) -> Result<R, Error> {
    let done = engine.shared.with_config_lock(change);
    reload(engine, store)?;
    Ok(done)
}

/// Hand the engine `config.toml` as the store left it.
fn reload(engine: &phoecord_transport::Engine, store: &Store) -> Result<(), Error> {
    let cfg = engine
        .shared
        .with_config_lock(|| Config::load_or_init(&store.config))
        .map_err(|e| Error::Io(format!("{e:#}")))?;
    engine.apply(cfg);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOML: &str = r#"
id = "hello_wasm"
name = "Hello"
version = "1.2.0"
description = "Says hello"
authors = ["Aigerim"]
api = 1
events = ["dispatch:MESSAGE_CREATE", "rest_request:*"]
rights = ["kv", "rest"]
fetch = ["api.example.com"]
"#;

    /// Keys come back as `key{arg=value,…}`, so a test sees which string and arguments were used.
    fn ui(key: &str, vars: &[(&str, &str)]) -> String {
        if vars.is_empty() {
            return key.to_string();
        }
        let args: Vec<String> = vars.iter().map(|(k, v)| format!("{k}={v}")).collect();
        format!("{key}{{{}}}", args.join(","))
    }

    fn package(dir: &Path, toml: &str) -> std::path::PathBuf {
        let p = dir.join("src-pkg");
        std::fs::create_dir_all(&p).unwrap();
        std::fs::write(p.join("plugin.toml"), toml).unwrap();
        std::fs::write(p.join("plugin.wasm"), b"\0asm").unwrap();
        p
    }

    fn staged(store: &Store, dir: &Path, toml: &str) -> Candidate {
        store
            .stage_path(&package(dir, toml), &|_: &Path| Ok(()))
            .unwrap()
    }

    fn fixture() -> (tempfile::TempDir, Store) {
        let t = tempfile::tempdir().unwrap();
        let s = store(&t.path().join("data"), &t.path().join("config.toml"));
        (t, s)
    }

    #[test]
    fn confirm_says_what_the_package_asks_for() {
        let (t, s) = fixture();
        let c = staged(&s, t.path(), TOML);
        let d = confirm(&c, &ui);
        assert_eq!(d.id, "hello_wasm");
        assert_eq!(d.title, "gui-confirm-plugin-title{name=Hello}");
        assert_eq!(d.byline, "gui-plugins-meta{version=1.2.0,authors=Aigerim}");
        assert_eq!(d.replaces, None);
        let sees: Vec<&str> = d.sees.iter().map(|l| l.text.as_str()).collect();
        assert_eq!(
            sees,
            [
                "gui-event-dispatch: MESSAGE_CREATE",
                "gui-event-rest-request: gui-event-all"
            ]
        );
        let can: Vec<(&str, bool)> = d.can.iter().map(|l| (l.text.as_str(), l.strong)).collect();
        assert_eq!(can, [("kv", false), ("rest", true)]);
        assert_eq!(d.connects, ["api.example.com"]);
        assert_eq!(
            (d.yes.as_str(), d.no.as_str()),
            ("gui-confirm-install", "gui-cancel")
        );
    }

    #[test]
    fn confirm_of_a_quiet_package_says_nothing_is_asked() {
        let (t, s) = fixture();
        let quiet = "id = \"quiet\"\nname = \"Quiet\"\nversion = \"0.1.0\"\napi = 1\n";
        let d = confirm(&staged(&s, t.path(), quiet), &ui);
        assert_eq!(d.byline, "gui-plugins-meta-version{version=0.1.0}");
        assert_eq!(d.sees.len(), 1);
        assert_eq!(d.sees[0].text, "gui-asks-sees-nothing");
        assert_eq!(d.can.len(), 1);
        assert_eq!(d.can[0].text, "gui-asks-can-nothing");
        assert!(d.connects.is_empty());
    }

    #[test]
    fn the_dialog_says_what_a_package_hides_and_what_an_update_hides_more() {
        let (t, s) = fixture();
        let toml = |version: &str, hide: &str| {
            format!(
                "id = \"quiet\"\nname = \"Quiet\"\nversion = \"{version}\"\napi = 1\nhide = [{hide}]\n"
            )
        };
        let c = staged(&s, t.path(), &toml("0.1.0", "\"gift\""));
        let d = confirm(&c, &ui);
        let can: Vec<&str> = d.can.iter().map(|l| l.text.as_str()).collect();
        assert_eq!(can, ["gui-hide-gift{name=gift}"]);
        s.commit(&c).unwrap();

        std::fs::remove_dir_all(t.path().join("src-pkg")).unwrap();
        let c = staged(&s, t.path(), &toml("0.2.0", "\"gift\", \"wardrobe\""));
        let mut d = confirm(&c, &ui);
        add_origin(&mut d, &s, &[], &c, &ui);
        let said: Vec<(&str, bool)> = d
            .origin
            .iter()
            .map(|l| (l.text.as_str(), l.strong))
            .collect();
        assert_eq!(
            said,
            [
                ("gui-source-new", true),
                ("gui-hide-unknown{name=wardrobe}", true)
            ]
        );
    }

    #[test]
    fn install_switches_on_and_an_update_says_what_it_replaces() {
        let (t, s) = fixture();
        let c = staged(&s, t.path(), TOML);
        assert_eq!(s.commit(&c).unwrap(), "hello_wasm");
        let cfg = phoecord_transport::config::Config::load(&s.config).unwrap();
        assert!(cfg.is_enabled("hello_wasm"));
        assert!(s.root.join("hello_wasm/plugin.wasm").is_file());

        std::fs::remove_dir_all(t.path().join("src-pkg")).unwrap();
        let newer = TOML.replace("1.2.0", "1.3.0");
        let d = confirm(&staged(&s, t.path(), &newer), &ui);
        assert_eq!(
            d.replaces.as_deref(),
            Some("gui-confirm-plugin-replaces{version=1.2.0}")
        );
    }

    #[test]
    fn the_dialog_says_where_a_catalog_entry_is_from() {
        use phoecord_catalog::index::Mark;
        let (t, s) = fixture();
        let link = "https://a.example/p.json";
        let sources = [CatalogSource {
            link: link.into(),
            name: Some("Mine".into()),
        }];
        let said = |c: &Candidate| -> Vec<(String, bool)> {
            let mut d = confirm(c, &ui);
            add_origin(&mut d, &s, &sources, c, &ui);
            d.origin.into_iter().map(|l| (l.text, l.strong)).collect()
        };
        let line = |text: &str, strong| (text.to_string(), strong);
        let mut c = staged(&s, t.path(), TOML);
        assert!(said(&c).is_empty(), "a file has no list to speak of");
        let mark = |source: Option<&str>, checked| Mark {
            version: "1.2.0".into(),
            sha256: "a".repeat(64),
            source: source.map(str::to_string),
            checked,
        };
        c.from_catalog = Some(mark(None, true));
        assert_eq!(said(&c), [line("gui-catalog-checked", false)]);
        c.from_catalog = Some(mark(None, false));
        assert_eq!(
            said(&c),
            [
                line("gui-catalog-unchecked", true),
                line("gui-catalog-warning", true)
            ]
        );
        c.from_catalog = Some(mark(Some(link), false));
        assert_eq!(
            said(&c),
            [
                line("gui-source-from{source=Mine}", false),
                line("gui-catalog-warning", true)
            ]
        );
    }

    #[test]
    fn a_staged_package_said_no_to_leaves_nothing() {
        let (t, s) = fixture();
        let c = staged(&s, t.path(), TOML);
        s.discard(&c);
        assert!(!s.staging.exists());
        assert!(s.list().is_empty());
    }

    #[test]
    fn remove_deletes_the_package_and_its_switch() {
        let (t, s) = fixture();
        s.commit(&staged(&s, t.path(), TOML)).unwrap();
        let d = remove_confirm("hello_wasm", "Hello", &ui);
        assert_eq!(d.title, "gui-remove-title{name=Hello}");
        assert_eq!(s.remove(&d.id).unwrap(), "hello_wasm");
        assert!(!s.root.join("hello_wasm").exists());
        let cfg = phoecord_transport::config::Config::load(&s.config).unwrap();
        assert!(!cfg.plugins.contains_key("hello_wasm"));
    }

    #[test]
    fn not_a_package_is_refused_with_what_to_do() {
        let (t, s) = fixture();
        let file = t.path().join("notes.txt");
        std::fs::write(&file, "hi").unwrap();
        let e = stage(&s, &file, || {}).unwrap_err();
        assert_eq!(e, Error::NotAPackage);
        assert_eq!(error_text(&e, &ui), "gui-pkg-err-not-package");
        assert_eq!(
            error_text(&Error::TooBig, &ui),
            format!(
                "gui-pkg-err-too-big{{mb={}}}",
                phoecord_catalog::store::MAX_BYTES / 1024 / 1024
            )
        );
    }

    #[test]
    fn every_string_the_dialogs_use_exists_in_both_languages() {
        let keys = [
            "gui-confirm-plugin-title",
            "gui-confirm-plugin-replaces",
            "gui-confirm-plugin-trust",
            "gui-confirm-install",
            "gui-cancel",
            "gui-plugins-meta",
            "gui-plugins-meta-version",
            "gui-asks-sees",
            "gui-asks-sees-nothing",
            "gui-asks-can",
            "gui-asks-can-nothing",
            "gui-asks-connects",
            "gui-hide-gift",
            "gui-hide-gif",
            "gui-hide-stickers",
            "gui-hide-emoji",
            "gui-hide-apps",
            "gui-hide-unknown",
            "gui-event-rest-request",
            "gui-event-rest-response",
            "gui-event-dispatch",
            "gui-event-send",
            "gui-event-all",
            "gui-remove-title",
            "gui-remove-body",
            "gui-remove",
            "gui-pkg-err-not-package",
            "gui-pkg-err-no-wasm",
            "gui-pkg-err-too-big",
            "gui-pkg-err-unsafe",
            "gui-pkg-err-manifest",
            "gui-pkg-err-broken",
            "gui-pkg-err-https",
            "gui-pkg-err-download",
            "gui-pkg-err-io",
            "gui-pkg-err-index",
            "gui-pkg-err-not-in-catalog",
            "gui-pkg-err-hash",
            "gui-pkg-err-catalog-mismatch",
        ];
        for lang in ["en", "ru"] {
            let tr = phoecord_i18n::Localizer::new(lang);
            for k in keys {
                assert!(tr.try_t(k).is_some(), "{lang} lacks {k}");
            }
        }
    }
}
