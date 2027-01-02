//! Where catalog lists come from: the official one and the ones the user added (4.5.9,
//! `[catalog] sources` in `config.toml`).
//!
//! A source of the user's own decides both the file and the hash it is checked against, so
//! nothing here makes it trustworthy: PhoeCord has not checked it, and every surface says so.
//! What a source cannot do is replace a package that came from somewhere else by itself: an
//! update is only ever taken from the source the package came from ([`Index::updates`]).

use crate::catalog::{self, index_url};
use crate::index::{Entry, Index, MAX_INDEX_BYTES, Mark};
use crate::net;
use crate::store::{Candidate, Error, Installed, NewInUpdate, Store, Verify};
pub use phoecord_transport::config::CatalogSource;
use phoecord_transport::config::Config;
use std::path::Path;

/// The most sources a user can have.
pub const MAX_SOURCES: usize = 20;
/// The longest name a source can be given.
pub const MAX_NAME: usize = 64;
const MAX_LINK: usize = 2048;
/// Names that mean the official list (`--source official`), so no source can take them.
const OFFICIAL_NAMES: &[&str] = &["official", "phoecord"];

/// Why a source could not be added, found or removed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SourceError {
    /// Not an `https://` link (plain `http://` only to this computer).
    NotHttps,
    /// Spaces, characters a link cannot have, no host, or too long.
    BadLink,
    /// `user:password@` in the link.
    Credentials,
    /// The name is too long, reserved, looks like a link or has control characters.
    BadName,
    NameTaken,
    /// The link is already added.
    Duplicate,
    /// The link is the official list.
    Official,
    TooMany,
    /// No source with this name or link.
    NotFound,
    /// `config.toml` could not be read or written.
    Config(String),
}

impl SourceError {
    /// The string that says it, and the value of its `{ $why }`.
    pub fn message(&self) -> (&'static str, &str) {
        match self {
            SourceError::NotHttps => ("gui-source-err-https", ""),
            SourceError::BadLink => ("gui-source-err-link", ""),
            SourceError::Credentials => ("gui-source-err-credentials", ""),
            SourceError::BadName => ("gui-source-err-name", ""),
            SourceError::NameTaken => ("gui-source-err-name-taken", ""),
            SourceError::Duplicate => ("gui-source-err-duplicate", ""),
            SourceError::Official => ("gui-source-err-official", ""),
            SourceError::TooMany => ("gui-source-err-too-many", ""),
            SourceError::NotFound => ("gui-source-err-not-found", ""),
            SourceError::Config(why) => ("gui-source-err-config", why),
        }
    }
}

/// `link` as it is kept and compared: trimmed, scheme and host in lower case, no default port
/// and no `#fragment`. Refused unless it is `https://` (or `http://` to this computer), plain
/// printable ASCII and without `user:password@`.
pub fn check_link(link: &str) -> Result<String, SourceError> {
    let l = link.trim();
    if l.len() > MAX_LINK || l.chars().any(|c| !c.is_ascii_graphic() || c == '\\') {
        return Err(SourceError::BadLink);
    }
    let (scheme, rest) = l.split_once("://").ok_or(SourceError::NotHttps)?;
    let scheme = scheme.to_ascii_lowercase();
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (host, tail) = rest.split_at(end);
    if host.contains('@') {
        return Err(SourceError::Credentials);
    }
    match scheme.as_str() {
        "https" => {}
        "http" if net::is_loopback_http(l) => {}
        _ => return Err(SourceError::NotHttps),
    }
    let mut host = host.to_ascii_lowercase();
    let default_port = if scheme == "https" { ":443" } else { ":80" };
    if let Some(bare) = host.strip_suffix(default_port) {
        host = bare.to_string();
    }
    if host.is_empty() || host.starts_with(':') {
        return Err(SourceError::BadLink);
    }
    let tail = tail.split('#').next().unwrap_or_default();
    let slash = if tail.starts_with('/') { "" } else { "/" };
    Ok(format!("{scheme}://{host}{slash}{tail}"))
}

/// Are two links the same source?
fn same_link(a: &str, b: &str) -> bool {
    match (check_link(a), check_link(b)) {
        (Ok(a), Ok(b)) => a == b,
        _ => a.trim() == b.trim(),
    }
}

/// Whether the official list is PhoeCord's own. With `PHOECORD_CATALOG_URL` another list takes
/// its place, and PhoeCord cannot claim to have checked that one.
pub fn official_is_checked() -> bool {
    index_url().trim() == catalog::DEFAULT_URL
}

fn name_key(name: &str) -> String {
    name.trim().to_lowercase()
}

fn check_name(name: Option<&str>) -> Result<Option<String>, SourceError> {
    let Some(name) = name.map(str::trim).filter(|n| !n.is_empty()) else {
        return Ok(None);
    };
    if name.chars().count() > MAX_NAME
        || crate::asks::plain(name) != name
        || name.contains("://")
        || OFFICIAL_NAMES.contains(&name_key(name).as_str())
    {
        return Err(SourceError::BadName);
    }
    Ok(Some(name.to_string()))
}

fn load(config: &Path) -> Result<Config, SourceError> {
    Config::load_or_init(config).map_err(|e| SourceError::Config(format!("{e:#}")))
}

/// The user's sources in the order they were added. A hand-edited file gets no more than a
/// link added here would: no link twice and at most [`MAX_SOURCES`]; a link that is refused
/// stays in the list, and fetching it says why.
pub fn list(config: &Path) -> Result<Vec<CatalogSource>, SourceError> {
    if !config.exists() {
        return Ok(Vec::new());
    }
    Ok(tidy(&load(config)?.catalog.sources))
}

fn tidy(sources: &[CatalogSource]) -> Vec<CatalogSource> {
    let mut out: Vec<CatalogSource> = Vec::new();
    for s in sources {
        let link = check_link(&s.link).unwrap_or_else(|_| s.link.trim().to_string());
        if out.iter().any(|o| o.link == link) || out.len() == MAX_SOURCES {
            continue;
        }
        let name = s
            .name
            .as_deref()
            .map(|n| crate::asks::plain(n).trim().to_string())
            .filter(|n| !n.is_empty());
        out.push(CatalogSource { link, name });
    }
    out
}

/// Add a source. The list behind the link is not fetched: that is the caller's.
pub fn add(config: &Path, link: &str, name: Option<&str>) -> Result<CatalogSource, SourceError> {
    // Before the file is read: what is wrong with the link itself.
    check_link(link)?;
    let name = check_name(name)?;
    let mut cfg = load(config)?;
    let have = tidy(&cfg.catalog.sources);
    let link = check_new(&have, link)?;
    if let Some(n) = &name
        && have.iter().any(|s| {
            s.name
                .as_deref()
                .is_some_and(|o| name_key(o) == name_key(n))
        })
    {
        return Err(SourceError::NameTaken);
    }
    let added = CatalogSource { link, name };
    cfg.catalog.sources.push(added.clone());
    save(&cfg, config)?;
    Ok(added)
}

/// Switch automatic plugin updates on or off ([`crate::auto`]).
pub fn set_auto_updates(config: &Path, on: bool) -> Result<(), SourceError> {
    let mut cfg = load(config)?;
    cfg.catalog.auto_update = (!on).then_some(false);
    save(&cfg, config)
}

/// `link` as it is kept, when it can be added to `have`.
pub fn check_new(have: &[CatalogSource], link: &str) -> Result<String, SourceError> {
    let link = check_link(link)?;
    if same_link(&link, &index_url()) || same_link(&link, catalog::DEFAULT_URL) {
        return Err(SourceError::Official);
    }
    if have.iter().any(|s| s.link == link) {
        return Err(SourceError::Duplicate);
    }
    if have.len() >= MAX_SOURCES {
        return Err(SourceError::TooMany);
    }
    Ok(link)
}

/// Add every one of `links` that can be ([`check_new`]), in one write, and say how many were. A
/// link that cannot does not hold back the others.
pub fn add_all(config: &Path, links: &[String]) -> Result<usize, SourceError> {
    let mut cfg = load(config)?;
    let mut have = tidy(&cfg.catalog.sources);
    let before = have.len();
    for link in links {
        if let Ok(link) = check_new(&have, link) {
            have.push(CatalogSource { link, name: None });
        }
    }
    let added = have.split_off(before);
    let count = added.len();
    if count > 0 {
        cfg.catalog.sources.extend(added);
        save(&cfg, config)?;
    }
    Ok(count)
}

/// The most links read from one text.
const MAX_LINKS: usize = 100;

/// The links of a pasted text or a file that [`share`] wrote: whatever stands between spaces and
/// line ends, each once. A line that starts with `#` is a note. Nothing is checked yet.
pub fn links_in(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let words = text
        .lines()
        .filter(|l| !l.trim_start().starts_with('#'))
        .flat_map(str::split_whitespace)
        .map(|w| w.trim_matches([',', ';', '"', '<', '>']))
        .filter(|w| !w.is_empty());
    for word in words {
        if out.len() == MAX_LINKS {
            break;
        }
        if !out.iter().any(|o| o == word) {
            out.push(word.to_string());
        }
    }
    out
}

/// The sources as a text for a friend or another computer: a link on each line.
pub fn share(sources: &[CatalogSource]) -> String {
    let mut out = String::from("# PhoeCord plugin sources\n");
    for s in sources {
        out.push_str(&s.link);
        out.push('\n');
    }
    out
}

/// The name a list gives itself, when it may have it: under the rules for a name the user gives,
/// and none that could pass for PhoeCord's own list.
pub fn own_name(index: &Index) -> Option<String> {
    let name = check_name(index.name.as_deref()).ok().flatten()?;
    let key = name_key(&name);
    (!OFFICIAL_NAMES.iter().any(|o| key.contains(o))).then_some(name)
}

/// The source `which` names: a link, or the name the user gave.
pub fn find<'a>(sources: &'a [CatalogSource], which: &str) -> Option<&'a CatalogSource> {
    sources
        .iter()
        .find(|s| same_link(&s.link, which))
        .or_else(|| {
            sources.iter().find(|s| {
                s.name
                    .as_deref()
                    .is_some_and(|n| name_key(n) == name_key(which))
            })
        })
}

/// Remove a source by link or name. Its plugins stay installed; they get no updates until the
/// same link is added again.
pub fn remove(config: &Path, which: &str) -> Result<CatalogSource, SourceError> {
    let mut cfg = load(config)?;
    let gone = find(&tidy(&cfg.catalog.sources), which)
        .cloned()
        .ok_or(SourceError::NotFound)?;
    cfg.catalog
        .sources
        .retain(|s| !same_link(&s.link, &gone.link));
    save(&cfg, config)?;
    Ok(gone)
}

fn save(cfg: &Config, path: &Path) -> Result<(), SourceError> {
    cfg.save(path)
        .map_err(|e| SourceError::Config(format!("{e:#}")))
}

/// One list: the official one, or one of the user's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Origin {
    Official,
    Custom(CatalogSource),
}

impl Origin {
    /// What [`Mark::source`] holds for a package from this list.
    pub fn link(&self) -> Option<&str> {
        match self {
            Origin::Official => None,
            Origin::Custom(s) => Some(&s.link),
        }
    }

    /// The name the user gave, else the link; `None` for the official list, which each surface
    /// names in its own language.
    pub fn label(&self) -> Option<&str> {
        match self {
            Origin::Official => None,
            Origin::Custom(s) => Some(s.name.as_deref().unwrap_or(&s.link)),
        }
    }
}

/// The official list first, then the user's.
pub fn origins(sources: &[CatalogSource]) -> Vec<Origin> {
    std::iter::once(Origin::Official)
        .chain(sources.iter().cloned().map(Origin::Custom))
        .collect()
}

/// Fetch and validate one list. A list of the user's passes the same checks as the official
/// one, and unless it is served by this computer its downloads must be `https://` links.
///
/// [`Entry::checked`] survives only from the official list: a source cannot call itself
/// checked, and neither can a list that `PHOECORD_CATALOG_URL` puts in the official one's place.
pub fn fetch(origin: &Origin) -> Result<Index, Error> {
    let Origin::Custom(source) = origin else {
        let mut index = catalog::fetch_index(&index_url())?;
        if !official_is_checked() {
            uncheck(&mut index);
        }
        return Ok(index);
    };
    let link = check_link(&source.link).map_err(|e| match e {
        SourceError::NotHttps => Error::NotHttps,
        _ => Error::Download("the link is not one a source can have".into()),
    })?;
    let bytes = net::get(&link, MAX_INDEX_BYTES, true)?;
    let text = std::str::from_utf8(&bytes).map_err(|_| Error::Index("not UTF-8 text".into()))?;
    let mut index = if net::is_loopback_http(&link) {
        Index::parse(text)
    } else {
        Index::parse_strict(text)
    }
    // The parser quotes what it could not read, and that text is the list's.
    .map_err(|e| Error::Index(crate::asks::plain(&e)))?;
    if let Some(e) = index.plugins.iter().find(|e| {
        e.download
            .split_once("://")
            .is_some_and(|(_, r)| r.split(['/', '?', '#']).next().unwrap_or("").contains('@'))
    }) {
        return Err(Error::Index(format!(
            "{}: download has a user name in the link",
            e.id
        )));
    }
    uncheck(&mut index);
    Ok(index)
}

fn uncheck(index: &mut Index) {
    for e in &mut index.plugins {
        e.checked = false;
    }
}

/// A list and what fetching it gave.
#[derive(Clone, Debug)]
pub struct Loaded {
    pub origin: Origin,
    pub index: Result<Index, Error>,
}

/// Fetch every list, at the same time: one that fails or is slow does not hide the others.
pub fn load_all(origins: Vec<Origin>) -> Vec<Loaded> {
    std::thread::scope(|s| {
        let jobs: Vec<_> = origins
            .into_iter()
            .map(|origin| {
                s.spawn(move || {
                    let index = fetch(&origin);
                    Loaded { origin, index }
                })
            })
            .collect();
        jobs.into_iter()
            .map(|j| j.join().unwrap_or_else(|e| std::panic::resume_unwind(e)))
            .collect()
    })
}

/// A newer version of an installed package, in the list it came from.
#[derive(Clone, Debug)]
pub struct Pending {
    pub origin: Origin,
    pub entry: Entry,
    /// The installed version.
    pub from: String,
}

/// Every update the loaded lists offer, each from the list its package came from and no other.
pub fn pending(loaded: &[Loaded], installed: &[Installed]) -> Vec<Pending> {
    let mut out: Vec<Pending> = loaded
        .iter()
        .filter_map(|l| Some((l, l.index.as_ref().ok()?)))
        .flat_map(|(l, index)| {
            index
                .updates(installed, l.origin.link())
                .into_iter()
                .filter_map(|u| {
                    Some(Pending {
                        origin: l.origin.clone(),
                        entry: index.find(&u.id)?.clone(),
                        from: u.from,
                    })
                })
        })
        .collect();
    out.sort_by(|a, b| a.entry.id.cmp(&b.entry.id));
    out
}

/// Installed packages whose source is no longer added, with its link: they run, and get no
/// updates.
pub fn orphans(sources: &[CatalogSource], installed: &[Installed]) -> Vec<(String, String)> {
    installed
        .iter()
        .filter_map(|p| {
            let link = Mark::read(&p.dir)?.source?;
            (!sources.iter().any(|s| same_link(&s.link, &link))).then(|| (p.id.clone(), link))
        })
        .collect()
}

/// What happened to one of the updates given to [`apply`].
#[derive(Clone, Debug)]
pub enum Applied {
    /// It brought nothing new and is installed.
    Done(Candidate),
    /// It waits in staging for the user's yes: [`Store::commit`] it, or [`Store::discard`].
    Ask(Candidate, NewInUpdate),
    /// Not installed; the others are not held back by it.
    Failed(String, Error),
}

/// "Update all": download each update and install the ones that bring nothing new
/// ([`Store::new_in_update`]). Called for a click or a command of the user's, and by
/// [`crate::auto`] for the official list when that is signed.
pub fn apply(store: &Store, updates: &[Pending], verify: &Verify) -> Vec<Applied> {
    updates
        .iter()
        .map(|u| {
            let failed = |e| Applied::Failed(u.entry.id.clone(), e);
            let c = match catalog::stage_entry(store, &u.entry, u.origin.link(), verify) {
                Ok(c) => c,
                Err(e) => return failed(e),
            };
            let new = store.new_in_update(&c);
            if !new.is_empty() {
                return Applied::Ask(c, new);
            }
            match store.commit(&c) {
                Ok(_) => Applied::Done(c),
                Err(e) => {
                    store.discard(&c);
                    failed(e)
                }
            }
        })
        .collect()
}

/// Whether `which` means the official list (`--source official`).
pub fn is_official_name(which: &str) -> bool {
    OFFICIAL_NAMES.contains(&name_key(which).as_str())
}

/// Where a package is from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Place {
    /// A file or a link the user gave.
    Hand,
    Official,
    /// The link of a source.
    Source(String),
}

fn place(mark: Option<&Mark>) -> Place {
    match mark {
        None => Place::Hand,
        Some(Mark { source: None, .. }) => Place::Official,
        Some(Mark {
            source: Some(link), ..
        }) => Place::Source(link.clone()),
    }
}

/// When `c` would replace a package from somewhere else: where that one is from, and where `c`
/// is. Every surface says it before asking.
pub fn moves(store: &Store, c: &Candidate) -> Option<(Place, Place)> {
    let old = place(store.installed_from(c.id())?.as_ref());
    let new = place(c.from_catalog.as_ref());
    (old != new).then_some((old, new))
}

#[cfg(test)]
mod tests;
