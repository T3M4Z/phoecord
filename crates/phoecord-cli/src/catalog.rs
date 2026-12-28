//! `phoecord install | update | remove | catalog | source`: community plugins from the catalog
//! and from the user's own sources (`phoecord_catalog::sources`), through the same staging and
//! rights check as the installer window. A download whose SHA-256 is not the listed one is refused
//! before anything is unpacked.

use crate::tf;
use anyhow::{Result, bail};
use phoecord_catalog::asks::plain;
use phoecord_catalog::catalog;
use phoecord_catalog::index::{Index, Mark};
use phoecord_catalog::sources::{self, Applied, Loaded, Origin, Place, SourceError};
use phoecord_catalog::store::{self, Candidate, Error, NewInUpdate, Store, Verify};
use phoecord_i18n::Localizer;
use phoecord_proxy::config::Paths;
use std::io::{BufRead, IsTerminal, Write};
use std::path::Path;

fn store(paths: &Paths) -> Store {
    Store::new(&paths.data, &paths.config)
}

/// The message for a package or catalog error, in the user's language.
fn explain(l: &Localizer, e: &Error) -> String {
    match e {
        Error::HashMismatch => l.t("cli-cat-err-hash"),
        Error::CatalogMismatch(why) => tf(l, "cli-cat-err-mismatch", &[("why", &plain(why))]),
        Error::Index(why) => tf(l, "cli-cat-err-index", &[("why", &plain(why))]),
        Error::NotInCatalog(id) => tf(l, "cli-cat-not-found", &[("id", id)]),
        Error::NotAPackage => l.t("gui-pkg-err-not-package"),
        Error::NoWasm => l.t("gui-pkg-err-no-wasm"),
        Error::TooBig => tf(
            l,
            "gui-pkg-err-too-big",
            &[("mb", &(store::MAX_BYTES / 1024 / 1024).to_string())],
        ),
        Error::UnsafePath(p) => tf(l, "gui-pkg-err-unsafe", &[("path", &plain(p))]),
        Error::Manifest(why) => tf(l, "gui-pkg-err-manifest", &[("why", &plain(why))]),
        Error::Broken(why) => tf(l, "gui-pkg-err-broken", &[("why", &plain(why))]),
        Error::NotHttps => l.t("gui-pkg-err-https"),
        Error::Download(why) => tf(l, "gui-pkg-err-download", &[("why", &plain(why))]),
        Error::Io(why) => tf(l, "gui-pkg-err-io", &[("why", why)]),
    }
}

fn fail<T>(l: &Localizer, e: &Error) -> Result<T> {
    bail!("{}", explain(l, e))
}

fn source_error(l: &Localizer, e: &SourceError) -> anyhow::Error {
    let (key, why) = e.message();
    anyhow::anyhow!("{}", tf(l, key, &[("why", why)]))
}

fn user_sources(paths: &Paths, l: &Localizer) -> Result<Vec<sources::CatalogSource>> {
    sources::list(&paths.config).map_err(|e| source_error(l, &e))
}

/// What a list is called: the official one by the user's language, a source by its name or link.
fn origin_name(l: &Localizer, origin: &Origin) -> String {
    origin
        .label()
        .map_or_else(|| l.t("gui-source-official"), plain)
}

fn place_name(l: &Localizer, sources: &[sources::CatalogSource], place: &Place) -> String {
    match place {
        Place::Hand => l.t("gui-source-hand"),
        Place::Official => l.t("gui-source-official"),
        Place::Source(link) => sources::find(sources, link)
            .and_then(|s| s.name.as_deref())
            .map_or_else(|| plain(link), plain),
    }
}

/// Why `list` could not be read, as a line.
fn list_failure(l: &Localizer, list: &Loaded, e: &Error) -> String {
    // The reason is already in words; "cannot read" frames it.
    let why = match e {
        Error::Index(_) => explain(l, e),
        e => tf(l, "cli-cat-failed", &[("why", &explain(l, e))]),
    };
    match list.origin.label() {
        Some(label) => format!("{}: {why}", plain(label)),
        None => why,
    }
}

/// Read the official list and every source, at the same time.
fn load_lists(l: &Localizer, sources: &[sources::CatalogSource]) -> Vec<Loaded> {
    eprintln!("{}", l.t("cli-cat-reading"));
    sources::load_all(sources::origins(sources))
}

/// What the confirm prompt says besides what the package asks for.
#[derive(Default)]
struct Shown {
    author: String,
    /// The source's name, for a package from one of the user's.
    source: Option<String>,
    /// Where the installed package is from and where this one is, when they differ.
    moved: Option<(String, String)>,
    repo: Option<String>,
    /// What an update brings that was not there before.
    new: NewInUpdate,
}

/// One event in words, as the confirm dialog of the window says it.
fn event_line(l: &Localizer, event: &str) -> String {
    let (kind, detail) = event.split_once(':').unwrap_or((event, ""));
    let what = l
        .try_t(&format!("gui-event-{}", kind.replace('_', "-")))
        .unwrap_or_else(|| kind.to_string());
    let which = if detail.is_empty() || detail == "*" {
        l.t("gui-event-all")
    } else {
        detail.to_string()
    };
    plain(&format!("{what}: {which}"))
}

fn right_line(l: &Localizer, right: &str) -> String {
    let text = l
        .try_t(&format!("gui-right-{}", right.replace('_', "-")))
        .unwrap_or_else(|| right.to_string());
    plain(&format!("{text} ({right})"))
}

fn hide_line(l: &Localizer, part: &str) -> String {
    let key = phoecord_catalog::asks::hide_key(part);
    plain(&tf(l, &key, &[("name", &plain(part))]))
}

/// What the package asks for, one line each, as the window's confirm dialog says it.
fn describe(l: &Localizer, c: &Candidate, shown: &Shown) -> Vec<String> {
    let m = &c.manifest.manifest;
    let mut out = vec![tf(
        l,
        "cli-install-title",
        &[
            ("name", &plain(&m.name)),
            ("version", &plain(&m.version)),
            ("author", &plain(&shown.author)),
        ],
    )];
    if let Some(old) = &c.replaces {
        out.push(tf(l, "cli-install-replaces", &[("version", &plain(old))]));
    }
    if let Some((from, to)) = &shown.moved {
        out.push(tf(
            l,
            "gui-source-moved",
            &[("name", &plain(&m.name)), ("from", from), ("to", to)],
        ));
    }
    // From a list: whether the team read it. A file or a link has its own warning.
    if let Some(mark) = &c.from_catalog {
        if let Some(source) = &shown.source {
            out.push(tf(l, "gui-source-from", &[("source", source)]));
        }
        if mark.checked {
            out.push(l.t("gui-catalog-checked"));
        } else {
            if mark.source.is_none() {
                out.push(l.t("gui-catalog-unchecked"));
            }
            out.push(l.t("gui-catalog-warning"));
        }
    }
    if let Some(repo) = &shown.repo {
        out.push(tf(l, "cli-cat-source", &[("link", &plain(repo))]));
    }
    out.push(format!("  {}", l.t("cli-install-sees")));
    if c.asks.events.is_empty() {
        out.push(format!("    - {}", l.t("gui-asks-sees-nothing")));
    }
    for e in &c.asks.events {
        out.push(format!("    - {}", event_line(l, e)));
    }
    out.push(format!("  {}", l.t("cli-install-can")));
    if c.asks.rights.is_empty() && c.asks.hide.is_empty() {
        out.push(format!("    - {}", l.t("gui-asks-can-nothing")));
    }
    for r in &c.asks.rights {
        out.push(format!("    - {}", right_line(l, r)));
    }
    for h in &c.asks.hide {
        out.push(format!("    - {}", hide_line(l, h)));
    }
    if !c.asks.fetch.is_empty() {
        out.push(format!("  {}", l.t("cli-install-connects")));
        for h in &c.asks.fetch {
            out.push(format!("    - {}", plain(h)));
        }
    }
    if !shown.new.is_empty() {
        out.push(format!("  {}", l.t("gui-source-new")));
        if shown.new.unchecked {
            out.push(format!("    - {}", l.t("gui-source-new-unchecked")));
        }
        let asks = &shown.new.asks;
        out.extend(
            asks.events
                .iter()
                .map(|e| format!("    - {}", event_line(l, e))),
        );
        out.extend(
            asks.rights
                .iter()
                .map(|r| format!("    - {}", right_line(l, r))),
        );
        out.extend(asks.fetch.iter().map(|h| format!("    - {}", plain(h))));
        out.extend(
            asks.hide
                .iter()
                .map(|h| format!("    - {}", hide_line(l, h))),
        );
    }
    out
}

/// Ask `question` (a string with `{ $name }`) on the terminal.
fn ask(l: &Localizer, question: &str, name: &str) -> Result<bool> {
    print!("{} ", tf(l, question, &[("name", &plain(name))]));
    std::io::stdout().flush()?;
    let mut line = String::new();
    std::io::stdin().lock().read_line(&mut line)?;
    Ok(is_yes(&line))
}

/// Show the rights, then ask. `--yes` skips the question; without a terminal and without `--yes`
/// the answer is no (a script must say yes on purpose).
fn confirm(l: &Localizer, c: &Candidate, shown: &Shown, yes: bool) -> Result<bool> {
    for line in describe(l, c, shown) {
        println!("{line}");
    }
    if yes {
        return Ok(true);
    }
    if !std::io::stdin().is_terminal() {
        bail!("{}", l.t("cli-install-needs-yes"));
    }
    ask(l, "cli-install-confirm", &c.manifest.manifest.name)
}

/// Whether an answer typed at a question is yes, in any of PhoeCord's languages.
pub fn is_yes(line: &str) -> bool {
    matches!(
        line.trim().to_lowercase().as_str(),
        "y" | "yes" | "д" | "да" | "t" | "tak" | "s" | "sí" | "si" | "e" | "evet" | "ya"
    )
}

/// The line after a package was installed or updated.
fn done(l: &Localizer, c: &Candidate) {
    let m = &c.manifest.manifest;
    // An update keeps the plugin on or off as it was.
    let key = if c.replaces.is_some() {
        "cli-update-done"
    } else {
        "cli-install-done"
    };
    println!(
        "{}",
        tf(
            l,
            key,
            &[("name", &plain(&m.name)), ("version", &plain(&m.version))]
        )
    );
}

fn commit(l: &Localizer, s: &Store, c: &Candidate) -> Result<()> {
    if let Err(e) = s.commit(c) {
        s.discard(c);
        return fail(l, &e);
    }
    done(l, c);
    Ok(())
}

/// Commit a staged package after the user's yes.
fn finish(l: &Localizer, s: &Store, c: Candidate, shown: &Shown, yes: bool) -> Result<()> {
    match confirm(l, &c, shown, yes) {
        Ok(true) => commit(l, s, &c),
        Ok(false) => {
            s.discard(&c);
            println!("{}", l.t("cli-install-declined"));
            Ok(())
        }
        Err(e) => {
            s.discard(&c);
            Err(e)
        }
    }
}

fn moved(
    l: &Localizer,
    s: &Store,
    sources: &[sources::CatalogSource],
    c: &Candidate,
) -> Option<(String, String)> {
    sources::moves(s, c)
        .map(|(from, to)| (place_name(l, sources, &from), place_name(l, sources, &to)))
}

/// The list to install `id` from: the one `--source` names, else the only one that has it.
fn pick<'a>(l: &Localizer, loaded: &'a [Loaded], id: &str, asked: bool) -> Result<&'a Loaded> {
    let has: Vec<&Loaded> = loaded
        .iter()
        .filter(|x| x.index.as_ref().is_ok_and(|i| i.find(id).is_some()))
        .collect();
    let official_failed = loaded
        .iter()
        .any(|x| x.origin == Origin::Official && x.index.is_err());
    for x in loaded {
        if let Err(e) = &x.index {
            if loaded.len() == 1 {
                bail!("{}", list_failure(l, x, e));
            }
            eprintln!("{}", list_failure(l, x, e));
        }
    }
    match has[..] {
        [] => fail(l, &Error::NotInCatalog(plain(id))),
        // An unreachable official list must not hand the id to a source nobody asked for.
        [one] if official_failed && !asked && one.origin != Origin::Official => bail!(
            "{}",
            tf(
                l,
                "cli-source-say-which",
                &[("id", id), ("source", &origin_name(l, &one.origin))]
            )
        ),
        [one] => Ok(one),
        _ => {
            let list: Vec<String> = has.iter().map(|x| origin_name(l, &x.origin)).collect();
            bail!(
                "{}",
                tf(
                    l,
                    "cli-source-ambiguous",
                    &[("id", id), ("list", &list.join(", "))]
                )
            )
        }
    }
}

/// `phoecord install <id|url|path> [--source <name|link>]`.
pub fn install(
    paths: &Paths,
    l: &Localizer,
    target: &str,
    source: Option<&str>,
    yes: bool,
) -> Result<()> {
    let s = store(paths);
    let checking = l.t("plugin-check-first-js");
    let verify = s.verifier(move || println!("{checking}"));
    let link = store::is_https(target);
    if link || Path::new(target).exists() {
        if source.is_some() {
            bail!("{}", l.t("cli-source-not-for-file"));
        }
        println!("{}", l.t("cli-install-link-warning"));
        let staged = if link {
            store::download(target).and_then(|b| s.stage_download(target, &b, &verify))
        } else {
            s.stage_path(Path::new(target), &verify)
        };
        return match staged {
            Ok(c) => {
                let shown = Shown {
                    author: "?".into(),
                    moved: moved(l, &s, &user_sources(paths, l)?, &c),
                    ..Shown::default()
                };
                finish(l, &s, c, &shown, yes)
            }
            Err(e) => fail(l, &e),
        };
    }
    let sources = user_sources(paths, l)?;
    let loaded = match source {
        None => load_lists(l, &sources),
        Some(which) => {
            let origin = if sources::is_official_name(which) {
                Origin::Official
            } else {
                match sources::find(&sources, which) {
                    Some(s) => Origin::Custom(s.clone()),
                    None => return Err(source_error(l, &SourceError::NotFound)),
                }
            };
            eprintln!("{}", l.t("cli-cat-reading"));
            sources::load_all(vec![origin])
        }
    };
    let list = pick(l, &loaded, target, source.is_some())?;
    // `pick` only returns a list that loaded and has the id.
    let Some(entry) = list.index.as_ref().ok().and_then(|i| i.find(target)) else {
        return fail(l, &Error::NotInCatalog(plain(target)));
    };
    match catalog::stage_entry(&s, entry, list.origin.link(), &verify) {
        Ok(c) => {
            let shown = Shown {
                author: entry.author.clone(),
                source: list.origin.label().map(plain),
                moved: moved(l, &s, &sources, &c),
                repo: entry.repo.clone(),
                new: s.new_in_update(&c),
            };
            finish(l, &s, c, &shown, yes)
        }
        Err(e) => fail(l, &e),
    }
}

/// `phoecord update [id]`: install the newer version of what is installed from a list, each from
/// the list it came from. One that brings something new is shown and asked for.
pub fn update(paths: &Paths, l: &Localizer, only: Option<&str>, yes: bool) -> Result<()> {
    let sources = user_sources(paths, l)?;
    let loaded = load_lists(l, &sources);
    let checking = l.t("plugin-check-first-js");
    let verify = store(paths).verifier(move || println!("{checking}"));
    update_from(paths, l, &sources, &loaded, &verify, only, yes)
}

fn update_from(
    paths: &Paths,
    l: &Localizer,
    sources: &[sources::CatalogSource],
    loaded: &[Loaded],
    verify: &Verify,
    only: Option<&str>,
    yes: bool,
) -> Result<()> {
    let s = store(paths);
    let mut failed = None;
    for x in loaded {
        if let Err(e) = &x.index {
            let line = list_failure(l, x, e);
            if x.origin == Origin::Official {
                failed = Some(line);
            } else {
                eprintln!("{line}");
            }
        }
    }
    if loaded.iter().all(|x| x.index.is_err())
        && let Some(line) = &failed
    {
        bail!("{line}");
    }
    let installed = s.list();
    let wanted = |id: &str| only.is_none_or(|o| o == id);
    let orphans: Vec<(String, String)> = sources::orphans(sources, &installed)
        .into_iter()
        .filter(|(id, _)| wanted(id))
        .collect();
    for (id, link) in &orphans {
        println!(
            "{}",
            tf(
                l,
                "gui-source-orphan",
                &[("name", id), ("source", &plain(link))]
            )
        );
    }
    let mut updates = sources::pending(loaded, &installed);
    updates.retain(|u| wanted(&u.entry.id));
    if updates.is_empty() {
        if let Some(line) = failed {
            bail!("{line}");
        }
        if orphans.is_empty() && loaded.iter().all(|x| x.index.is_ok()) {
            println!("{}", l.t("cli-update-none"));
        }
        return Ok(());
    }
    let mut held = false;
    for u in &updates {
        let mut line = tf(
            l,
            "cli-update-available",
            &[
                ("id", &u.entry.id),
                ("from", &plain(&u.from)),
                ("to", &plain(&u.entry.version)),
            ],
        );
        if let Some(label) = u.origin.label() {
            line = format!("{line}  ({})", plain(label));
        }
        println!("{line}");
        // One at a time, so that each answer follows its own lines.
        for applied in sources::apply(&s, std::slice::from_ref(u), verify) {
            match applied {
                Applied::Done(c) => done(l, &c),
                // One tampered or broken download must not hide the other updates' answer.
                Applied::Failed(_, e) => eprintln!("{}", explain(l, &e)),
                Applied::Ask(c, new) => {
                    let shown = Shown {
                        author: u.entry.author.clone(),
                        source: u.origin.label().map(plain),
                        moved: None,
                        repo: u.entry.repo.clone(),
                        new,
                    };
                    for line in describe(l, &c, &shown) {
                        println!("{line}");
                    }
                    let terminal = std::io::stdin().is_terminal();
                    if yes || (terminal && ask(l, "cli-update-confirm", &c.manifest.manifest.name)?)
                    {
                        commit(l, &s, &c)?;
                    } else {
                        s.discard(&c);
                        held |= !terminal;
                        println!("{}", l.t("cli-install-declined"));
                    }
                }
            }
        }
    }
    if held {
        bail!("{}", l.t("cli-update-needs-yes"));
    }
    if let Some(line) = failed {
        bail!("{line}");
    }
    Ok(())
}

/// `phoecord remove <id>`.
pub fn remove(paths: &Paths, l: &Localizer, id: &str) -> Result<()> {
    let s = store(paths);
    if !s.list().iter().any(|p| p.id == id) {
        bail!("{}", tf(l, "cli-remove-missing", &[("id", id)]));
    }
    match s.remove(id) {
        Ok(id) => {
            println!("{}", tf(l, "cli-remove-done", &[("id", &id)]));
            Ok(())
        }
        Err(e) => fail(l, &e),
    }
}

/// The lines of one list's entries in `phoecord catalog`.
fn entry_lines(
    l: &Localizer,
    s: &Store,
    sources: &[sources::CatalogSource],
    origin: &Origin,
    index: &Index,
) -> Vec<String> {
    let installed = s.list();
    let ups = index.updates(&installed, origin.link());
    let mut out = Vec::new();
    for e in &index.plugins {
        let have = installed.iter().find(|p| p.id == e.id);
        let state = if let Some(u) = ups.iter().find(|u| u.id == e.id) {
            tf(
                l,
                "cli-cat-state-update",
                &[("from", &plain(&u.from)), ("to", &plain(&u.to))],
            )
        } else if let Some(p) = have {
            match Mark::read(&p.dir) {
                Some(m) if m.source.as_deref() == origin.link() => l.t("cli-cat-state-installed"),
                mark => {
                    let place = match mark {
                        None => Place::Hand,
                        Some(Mark { source: None, .. }) => Place::Official,
                        Some(Mark {
                            source: Some(link), ..
                        }) => Place::Source(link),
                    };
                    tf(
                        l,
                        "cli-cat-state-from",
                        &[("source", &place_name(l, sources, &place))],
                    )
                }
            }
        } else {
            l.t("cli-cat-state-new")
        };
        out.push(tf(
            l,
            "cli-cat-line",
            &[
                ("id", &e.id),
                ("version", &plain(&e.version)),
                ("name", &plain(&e.name)),
                ("author", &plain(&e.author)),
                ("state", &state),
            ],
        ));
        out.push(format!("    {}", plain(&e.description)));
        // A source is marked as a whole, above its entries.
        if *origin == Origin::Official {
            out.push(format!(
                "    {}",
                l.t(if e.checked {
                    "gui-catalog-checked"
                } else {
                    "gui-catalog-unchecked"
                })
            ));
        }
        if let Some(repo) = &e.repo {
            out.push(format!(
                "    {}",
                tf(l, "cli-cat-source", &[("link", &plain(repo))])
            ));
        }
    }
    out
}

/// `phoecord catalog`: every entry of every list, and whether it is installed or has an update.
pub fn list(paths: &Paths, l: &Localizer) -> Result<()> {
    let s = store(paths);
    let sources = user_sources(paths, l)?;
    let loaded = load_lists(l, &sources);
    for x in &loaded {
        if !sources.is_empty() {
            match &x.origin {
                Origin::Official => println!("\n{}", l.t("cli-cat-official")),
                Origin::Custom(c) => println!(
                    "\n{}  {} - {}",
                    origin_name(l, &x.origin),
                    plain(&c.link),
                    l.t("gui-source-unchecked")
                ),
            }
        }
        match &x.index {
            Ok(index) if index.plugins.is_empty() => println!("{}", l.t("cli-cat-empty")),
            Ok(index) => {
                for line in entry_lines(l, &s, &sources, &x.origin, index) {
                    println!("{line}");
                }
            }
            Err(e) if sources.is_empty() => bail!("{}", list_failure(l, x, e)),
            Err(e) => eprintln!("{}", list_failure(l, x, e)),
        }
    }
    for (id, link) in sources::orphans(&sources, &s.list()) {
        println!(
            "{}",
            tf(
                l,
                "gui-source-orphan",
                &[("name", &id), ("source", &plain(&link))]
            )
        );
    }
    Ok(())
}

/// `phoecord source add <link> [--name <name>]`.
pub fn source_add(paths: &Paths, l: &Localizer, link: &str, name: Option<&str>) -> Result<()> {
    let added = sources::add(&paths.config, link, name).map_err(|e| source_error(l, &e))?;
    let origin = Origin::Custom(added);
    println!(
        "{}",
        tf(
            l,
            "cli-source-added",
            &[("source", &origin_name(l, &origin))]
        )
    );
    // Say at once when the list cannot be read; the source stays added.
    if let Err(e) = sources::fetch(&origin) {
        eprintln!(
            "{}",
            tf(l, "gui-source-failed", &[("why", &explain(l, &e))])
        );
    }
    Ok(())
}

/// `phoecord source list`.
pub fn source_list(paths: &Paths, l: &Localizer) -> Result<()> {
    let sources = user_sources(paths, l)?;
    let installed = store(paths).list();
    if sources.is_empty() {
        println!("{}", l.t("cli-source-none"));
    }
    for c in &sources {
        println!(
            "{}  {}",
            c.name.as_deref().map_or_else(|| "-".into(), plain),
            plain(&c.link)
        );
        let from: Vec<&str> = installed
            .iter()
            .filter(|p| Mark::read(&p.dir).is_some_and(|m| m.source.as_deref() == Some(&c.link)))
            .map(|p| p.id.as_str())
            .collect();
        if !from.is_empty() {
            println!(
                "    {}",
                tf(l, "cli-source-plugins", &[("list", &from.join(", "))])
            );
        }
    }
    for (id, link) in sources::orphans(&sources, &installed) {
        println!(
            "{}",
            tf(
                l,
                "gui-source-orphan",
                &[("name", &id), ("source", &plain(&link))]
            )
        );
    }
    Ok(())
}

/// `phoecord source remove <link or name>`: its plugins stay.
pub fn source_remove(paths: &Paths, l: &Localizer, which: &str) -> Result<()> {
    let gone = sources::remove(&paths.config, which).map_err(|e| source_error(l, &e))?;
    let link = gone.link.clone();
    println!(
        "{}",
        tf(
            l,
            "cli-source-removed",
            &[("source", &origin_name(l, &Origin::Custom(gone)))]
        )
    );
    for p in store(paths).list() {
        if Mark::read(&p.dir).is_some_and(|m| m.source.as_deref() == Some(&link)) {
            println!("    {}", p.id);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
