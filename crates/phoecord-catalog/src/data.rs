//! The plugin data bundle (docs/plugin-updates.md): data lists, texts, signature tables and
//! hotfix packages of built-in plugins that arrive without a PhoeCord release.
//!
//! `data.json` names every file with its SHA-256 and is signed with a release key (trusted comment
//! `phoecord-data <serial>`). [`Bundles::sync`] downloads a newer one into `<data>/signed/current`;
//! [`Bundles::activate`] checks the signature and every hash again each time before anything is
//! used. Nothing that fails a check is used; the copy compiled into PhoeCord stays.

use crate::net;
use crate::signed;
use crate::store::{Error, Store};
use phoecord_core::plugin::Plugin;
use phoecord_i18n::PluginStrings;
use phoecord_plugin_runtime::package::PackagePlugin;
use phoecord_plugin_runtime::wasm::WasmRuntime;
use serde::Deserialize;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

/// The manifest, served from `main` of the PhoeCord repository.
pub const DEFAULT_URL: &str =
    "https://raw.githubusercontent.com/nanda070/phoecord/main/plugin-data/data.json";
/// Overrides [`DEFAULT_URL`] (a test server). The signature is checked all the same.
pub const URL_ENV: &str = "PHOECORD_DATA_URL";
/// The file name of the prefix of the signature tables the loader reads:
/// `phoecord_loader::signatures::DATA_PREFIX`.
pub const SIGNATURES_PREFIX: &str = "00-data-";

const SCHEMA: u32 = 1;
const MANIFEST: &str = "data.json";
const SIGNATURE: &str = "data.json.minisig";
const MAX_MANIFEST: u64 = 256 * 1024;
const MAX_FILE: u64 = 4 * 1024 * 1024;
const MAX_ENTRIES: usize = 64;

pub fn url() -> String {
    std::env::var(URL_ENV)
        .ok()
        .filter(|u| !u.trim().is_empty())
        .unwrap_or_else(|| DEFAULT_URL.to_string())
}

#[derive(Clone, Debug, Deserialize)]
pub struct Manifest {
    pub schema: u32,
    /// Grows with every publication; an older one is never taken.
    pub serial: u64,
    #[serde(default)]
    pub files: Vec<Item>,
    #[serde(default)]
    pub hotfixes: Vec<Item>,
}

/// One file of the bundle: in `files` a `kind` of data, in `hotfixes` a plugin package.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Item {
    /// `signatures`, `list` or `strings`; an unknown kind is left alone.
    pub kind: String,
    /// The list's name, or the plugin whose strings these are (`app` for PhoeCord's own).
    pub name: String,
    /// The language of strings.
    pub lang: String,
    /// A hotfix's plugin id.
    pub id: String,
    /// A hotfix's version, the same as in its `plugin.toml`.
    pub version: String,
    /// Where the file is, beside the manifest.
    pub path: String,
    pub sha256: String,
    /// The PhoeCord versions it is for, both ends included.
    pub min_app: String,
    pub max_app: String,
}

impl Item {
    fn suits(&self, app: &semver::Version) -> bool {
        let at_least = self.min_app.is_empty()
            || semver::Version::parse(&self.min_app).is_ok_and(|v| *app >= v);
        let at_most = self.max_app.is_empty()
            || semver::Version::parse(&self.max_app).is_ok_and(|v| *app <= v);
        at_least && at_most
    }
}

impl Manifest {
    fn parse(bytes: &[u8]) -> Result<Manifest, Error> {
        let bad = |why: &str| Err(Error::Index(why.to_string()));
        let m: Manifest = serde_json::from_slice(bytes).map_err(|e| Error::Index(e.to_string()))?;
        if m.schema != SCHEMA {
            return bad("unknown schema");
        }
        if m.files.len() + m.hotfixes.len() > MAX_ENTRIES {
            return bad("too many entries");
        }
        for item in m.files.iter().chain(&m.hotfixes) {
            let plain = |part: &str| {
                !part.is_empty()
                    && !part.starts_with('.')
                    && part
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || "._-".contains(c))
            };
            if !item.path.split('/').all(plain) {
                return bad("a path that is not a plain file beside the manifest");
            }
            if item.sha256.len() != 64 || !item.sha256.bytes().all(|b| b.is_ascii_hexdigit()) {
                return bad("a sha256 that is not one");
            }
        }
        // What must not outlive the release it was made for.
        let open = |i: &Item| semver::Version::parse(&i.max_app).is_err();
        if m.hotfixes.iter().any(open) || m.files.iter().any(|f| f.kind == "signatures" && open(f))
        {
            return bad("a hotfix or signature table without max_app");
        }
        Ok(m)
    }

    /// The manifest of `bytes` when `signature` is a release key's signature of this manifest.
    fn verified(keys: &[&str], bytes: &[u8], signature: &[u8]) -> Result<Manifest, Error> {
        let comment = signed::trusted_comment(keys, bytes, signature)
            .ok_or_else(|| Error::Index("the signature does not verify".into()))?;
        let m = Manifest::parse(bytes)?;
        if comment != format!("phoecord-data {}", m.serial) {
            return Err(Error::Index("the signature is for something else".into()));
        }
        Ok(m)
    }
}

/// A built-in plugin's replacement, hash-checked.
pub struct Hotfix {
    pub id: String,
    pub version: String,
    pub zip: Vec<u8>,
}

/// What a checked bundle brings to this PhoeCord.
#[derive(Default)]
pub struct Active {
    pub serial: u64,
    /// `(plugin id, language, ftl)`.
    pub plugin_strings: Vec<(String, String, String)>,
    pub hotfixes: Vec<Hotfix>,
    /// Lines for the log.
    pub log: Vec<String>,
}

/// The bundles on disk.
pub struct Bundles {
    /// `<data>/signed`.
    dir: PathBuf,
    keys: Vec<String>,
    app: semver::Version,
}

fn keys_of(keys: &[String]) -> Vec<&str> {
    keys.iter().map(String::as_str).collect()
}

impl Bundles {
    pub fn new(data: &Path) -> Bundles {
        Bundles::with(
            data,
            signed::RELEASE_KEYS.map(str::to_string).to_vec(),
            env!("CARGO_PKG_VERSION"),
        )
    }

    pub(crate) fn with(data: &Path, keys: Vec<String>, app: &str) -> Bundles {
        Bundles {
            dir: data.join("signed"),
            keys,
            app: semver::Version::parse(app).expect("the crate version is semver"),
        }
    }

    fn current(&self) -> PathBuf {
        self.dir.join("current")
    }

    /// The stored manifest, its signature checked now.
    fn stored(&self) -> Option<Result<Manifest, Error>> {
        let bytes = std::fs::read(self.current().join(MANIFEST)).ok()?;
        let sig = std::fs::read(self.current().join(SIGNATURE)).unwrap_or_default();
        Some(Manifest::verified(&keys_of(&self.keys), &bytes, &sig))
    }

    /// Download the bundle at `url` when its serial is higher than the stored one. `Some(serial)`
    /// when a new one is in place.
    pub fn sync(&self, url: &str) -> Result<Option<u64>, Error> {
        let bytes = net::get(url, MAX_MANIFEST, true)?;
        let sig = net::get(&format!("{url}.minisig"), 4 * 1024, true)?;
        let m = Manifest::verified(&keys_of(&self.keys), &bytes, &sig)?;
        if let Some(Ok(have)) = self.stored()
            && m.serial <= have.serial
        {
            return Ok(None);
        }
        let base = url.rsplit_once('/').map_or(url, |(b, _)| b);
        let next = self.dir.join(format!("next-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&next);
        std::fs::create_dir_all(next.join("files"))?;
        let done = (|| {
            for item in m.files.iter().chain(&m.hotfixes) {
                let body = net::get(&format!("{base}/{}", item.path), MAX_FILE, true)?;
                if !crate::catalog::sha256_hex(&body).eq_ignore_ascii_case(&item.sha256) {
                    return Err(Error::HashMismatch);
                }
                std::fs::write(
                    next.join("files").join(item.sha256.to_ascii_lowercase()),
                    body,
                )?;
            }
            std::fs::write(next.join(MANIFEST), &bytes)?;
            std::fs::write(next.join(SIGNATURE), &sig)?;
            let old = self.dir.join(format!("old-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&old);
            if self.current().exists() {
                std::fs::rename(self.current(), &old)?;
            }
            if let Err(e) = std::fs::rename(&next, self.current()) {
                let _ = std::fs::rename(&old, self.current());
                return Err(e.into());
            }
            let _ = std::fs::remove_dir_all(&old);
            Ok(Some(m.serial))
        })();
        if done.is_err() {
            let _ = std::fs::remove_dir_all(&next);
        }
        done
    }

    fn file(&self, item: &Item) -> Option<Vec<u8>> {
        let path = self
            .current()
            .join("files")
            .join(item.sha256.to_ascii_lowercase());
        let body = std::fs::read(path).ok()?;
        crate::catalog::sha256_hex(&body)
            .eq_ignore_ascii_case(&item.sha256)
            .then_some(body)
    }

    /// Put the stored bundle into effect: data lists, PhoeCord's own strings and, into
    /// `signatures` (the loader's folder), the signature tables; plugin strings and hotfixes are
    /// handed back for [`replace_builtins`] and [`Active::patch_strings`]. With `on` false (the
    /// user switched updates off), or no valid bundle, everything from a bundle is taken out.
    pub fn activate(&self, signatures: Option<&Path>, on: bool) -> Active {
        let mut active = Active::default();
        let manifest = match self.stored().filter(|_| on) {
            Some(Ok(m)) => Some(m),
            Some(Err(e)) => {
                active.log.push(format!("plugin data not used: {e:?}"));
                None
            }
            None => None,
        };
        let mut lists: HashMap<String, Arc<str>> = HashMap::new();
        let mut app_strings = Vec::new();
        if let Some(m) = &manifest {
            active.serial = m.serial;
            let hotfixes = m.hotfixes.iter().map(|h| (h, true));
            for (item, hotfix) in m.files.iter().map(|f| (f, false)).chain(hotfixes) {
                if !item.suits(&self.app) {
                    continue;
                }
                let Some(body) = self.file(item) else {
                    active
                        .log
                        .push(format!("plugin data: {} is missing or changed", item.path));
                    continue;
                };
                if hotfix {
                    active.hotfixes.push(Hotfix {
                        id: item.id.clone(),
                        version: item.version.clone(),
                        zip: body,
                    });
                    continue;
                }
                let Ok(text) = String::from_utf8(body) else {
                    active
                        .log
                        .push(format!("plugin data: {} is not text", item.path));
                    continue;
                };
                match item.kind.as_str() {
                    "list" => {
                        lists.insert(item.name.clone(), text.into());
                    }
                    "strings" if item.name == "app" => {
                        app_strings.push((item.lang.clone(), text));
                    }
                    "strings" => {
                        active
                            .plugin_strings
                            .push((item.name.clone(), item.lang.clone(), text));
                    }
                    _ => {}
                }
            }
        }
        phoecord_core::plugin_data::replace(lists);
        phoecord_i18n::set_overrides(app_strings);
        if let Some(dir) = signatures
            && let Err(e) = self.place_signatures(dir, manifest.as_ref())
        {
            active
                .log
                .push(format!("plugin data: signature table not written: {e}"));
        }
        if manifest.is_some() {
            active
                .log
                .push(format!("plugin data {} in use", active.serial));
        }
        active
    }

    /// Write the signature table of the stored bundle into `dir`, for the next start of the
    /// client: the loader reads the folder before it looks at the bundle.
    pub fn signatures_ready(&self, dir: &Path) -> std::io::Result<()> {
        let manifest = self.stored().and_then(Result::ok);
        self.place_signatures(dir, manifest.as_ref())
    }

    /// Keep among the bundle's signature files of `dir` exactly the one `manifest` has for this
    /// PhoeCord.
    fn place_signatures(&self, dir: &Path, manifest: Option<&Manifest>) -> std::io::Result<()> {
        let table = manifest
            .and_then(|m| {
                m.files
                    .iter()
                    .find(|f| f.kind == "signatures" && f.suits(&self.app))
            })
            .and_then(|item| self.file(item))
            .and_then(|body| String::from_utf8(body).ok());
        let name = format!("{SIGNATURES_PREFIX}{}.toml", self.app);
        for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let file = entry.file_name();
            let file = file.to_string_lossy();
            if file.starts_with(SIGNATURES_PREFIX) && (table.is_none() || file != name.as_str()) {
                std::fs::remove_file(entry.path())?;
            }
        }
        if let Some(table) = table
            && std::fs::read_to_string(dir.join(&name)).ok().as_ref() != Some(&table)
        {
            std::fs::create_dir_all(dir)?;
            phoecord_core::atomic::write(&dir.join(name), table.as_bytes())?;
        }
        Ok(())
    }
}

impl Active {
    /// Put the bundle's plugin strings on top of the ones `strings` holds. After the built-in and
    /// hotfix strings are in.
    pub fn patch_strings(&self, strings: &PluginStrings) {
        for (plugin, lang, ftl) in &self.plugin_strings {
            strings.patch(plugin, lang, ftl);
        }
    }

    /// `builtins` with each one a hotfix of this bundle is newer than replaced by it. A hotfix
    /// that does not load leaves the built-in in place. The hotfix's own strings are added to
    /// [`Self::plugin_strings`].
    pub fn replace_builtins(
        &mut self,
        data: &Path,
        mut builtins: Vec<Box<dyn Plugin>>,
    ) -> Vec<Box<dyn Plugin>> {
        if self.hotfixes.is_empty() {
            return builtins;
        }
        let unpacked = data.join("signed").join("unpacked");
        let _ = std::fs::remove_dir_all(&unpacked);
        let store = Store::for_hotfixes(unpacked);
        let mut strings = Vec::new();
        for hotfix in std::mem::take(&mut self.hotfixes) {
            let id = hotfix.id.as_str();
            let Some(at) = builtins.iter().position(|p| p.manifest().id == id) else {
                self.log
                    .push(format!("hotfix {id}: no built-in plugin of this id"));
                continue;
            };
            let have = builtins[at].manifest().version.clone();
            if !crate::index::is_newer(&hotfix.version, &have) {
                continue;
            }
            match load(&store, &hotfix) {
                Ok((plugin, mut own)) => {
                    self.log.push(format!(
                        "hotfix {id} {} replaces the built-in {have}",
                        hotfix.version
                    ));
                    builtins[at] = Box::new(plugin);
                    strings.append(&mut own);
                }
                Err(e) => self
                    .log
                    .push(format!("hotfix {id} not loaded, the built-in runs: {e}")),
            }
        }
        // The bundle's own strings go on top of the package's.
        strings.append(&mut self.plugin_strings);
        self.plugin_strings = strings;
        builtins
    }
}

type Strings = Vec<(String, String, String)>;

fn load(store: &Store, hotfix: &Hotfix) -> Result<(PackagePlugin, Strings), String> {
    let staged = store
        .stage_zip(&hotfix.zip, &|_| Ok(()))
        .map_err(|e| format!("{e:?}"))?;
    let m = &staged.manifest.manifest;
    if m.id != hotfix.id || m.version != hotfix.version {
        return Err(format!("the package is {} {}", m.id, m.version));
    }
    let runtime = WasmRuntime::shared()?;
    let plugin = PackagePlugin::load(&runtime, &staged.dir)?;
    // Checked at every start: the files are not watched for changes.
    plugin.set_check_interval(Duration::MAX);
    let strings = std::fs::read_dir(staged.dir.join("i18n"))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|f| {
            let path = f.path();
            let lang = path.file_stem()?.to_str()?.to_string();
            Some((hotfix.id.clone(), lang, std::fs::read_to_string(path).ok()?))
        })
        .collect();
    Ok((plugin, strings))
}

#[cfg(test)]
mod tests;
