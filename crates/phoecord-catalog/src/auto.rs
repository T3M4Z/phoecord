//! Plugins that update on their own (docs/plugin-updates.md): at start and every few hours, the
//! plugin data bundle and the installed packages of the official catalog. Switched off with
//! `[catalog] auto_update = false`.
//!
//! A package is replaced without a question only when the official list is signed with a release
//! key (`plugins.json.minisig`, trusted comment `phoecord-catalog`), the download matches the
//! list's SHA-256 and the new version asks for nothing new. Anything else waits for the user on
//! the Catalog page. Packages from the user's own sources are never updated on their own.

use crate::data::Bundles;
use crate::index::{Index, MAX_INDEX_BYTES, Mark};
use crate::sources::{self, Applied, Loaded, Origin};
use crate::store::{Error, Store};
use crate::{catalog, net, signed};
use phoecord_transport::config::{Config, Paths};
use std::path::PathBuf;
use std::time::Duration;

/// Between two looks.
pub const EVERY: Duration = Duration::from_secs(4 * 60 * 60);
/// The start of the client comes first.
const FIRST: Duration = Duration::from_secs(30);

/// Something was updated, for a notice.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Notice {
    /// Plugin data arrived; it is used from the next start.
    Data,
    Plugin {
        name: String,
        version: String,
    },
}

impl Notice {
    /// The notice's title and text in `lang`.
    pub fn words(&self, lang: &str) -> (String, String) {
        let tr = phoecord_i18n::Localizer::new(lang);
        let body = match self {
            Notice::Data => tr.t("plugin-update-data"),
            Notice::Plugin { name, version } => {
                let mut args = phoecord_i18n::Args::new();
                args.set("name", name.clone());
                args.set("version", version.clone());
                tr.t_args("plugin-update-done", &args)
            }
        };
        (tr.t("plugin-update-title"), body)
    }
}

pub struct Updater {
    pub paths: Paths,
    /// The loader's signature folder.
    pub signatures: Option<PathBuf>,
    pub data_url: String,
    pub catalog_url: String,
    keys: Vec<String>,
}

impl Updater {
    pub fn new(paths: Paths, signatures: Option<PathBuf>) -> Updater {
        Updater {
            paths,
            signatures,
            data_url: crate::data::url(),
            catalog_url: catalog::index_url(),
            keys: signed::RELEASE_KEYS.map(str::to_string).to_vec(),
        }
    }

    /// The official list, only when a release key signed it.
    fn signed_index(&self) -> Result<Index, Error> {
        let bytes = net::get(&self.catalog_url, MAX_INDEX_BYTES, true)?;
        let sig = net::get(&format!("{}.minisig", self.catalog_url), 4 * 1024, true)?;
        let keys: Vec<&str> = self.keys.iter().map(String::as_str).collect();
        if signed::trusted_comment(&keys, &bytes, &sig).as_deref() != Some("phoecord-catalog") {
            return Err(Error::Index("the list's signature does not verify".into()));
        }
        let text = std::str::from_utf8(&bytes).map_err(|_| Error::Index("not UTF-8".into()))?;
        let mut index = Index::parse(text).map_err(Error::Index)?;
        if !sources::official_is_checked() {
            index.plugins.iter_mut().for_each(|e| e.checked = false);
        }
        Ok(index)
    }

    /// One look: what was updated, and lines for the log.
    pub fn round(&self) -> (Vec<Notice>, Vec<String>) {
        let (mut done, mut log) = (Vec::new(), Vec::new());
        // A config that does not read is not taken for consent.
        if !Config::load(&self.paths.config).is_ok_and(|c| c.catalog.auto_updates()) {
            return (done, log);
        }
        let bundles = Bundles::with(
            &self.paths.data,
            self.keys.clone(),
            env!("CARGO_PKG_VERSION"),
        );
        match bundles.sync(&self.data_url) {
            Ok(Some(serial)) => {
                if let Some(dir) = &self.signatures
                    && let Err(e) = bundles.signatures_ready(dir)
                {
                    log.push(format!("plugin data: signature table not written: {e}"));
                }
                log.push(format!(
                    "plugin data {serial} downloaded, for the next start"
                ));
                done.push(Notice::Data);
            }
            Ok(None) => {}
            Err(e) => log.push(format!("plugin data not checked: {e:?}")),
        }

        let store = Store::new(&self.paths.data, &self.paths.config);
        let installed = store.list();
        let official =
            |p: &crate::store::Installed| Mark::read(&p.dir).is_some_and(|m| m.source.is_none());
        if !installed.iter().any(official) {
            return (done, log);
        }
        let index = match self.signed_index() {
            Ok(index) => index,
            Err(e) => {
                log.push(format!("plugin updates not checked: {e:?}"));
                return (done, log);
            }
        };
        let loaded = [Loaded {
            origin: Origin::Official,
            index: Ok(index),
        }];
        let pending = sources::pending(&loaded, &installed);
        if pending.is_empty() {
            return (done, log);
        }
        let verify = store.verifier(|| {});
        for applied in sources::apply(&store, &pending, &verify) {
            match applied {
                Applied::Done(c) => {
                    let m = &c.manifest.manifest;
                    log.push(format!("plugin {} updated to {}", m.id, m.version));
                    done.push(Notice::Plugin {
                        name: crate::asks::plain(&m.name),
                        version: m.version.clone(),
                    });
                }
                Applied::Ask(c, _) => {
                    log.push(format!(
                        "plugin {}: the update asks for more, it waits on the Catalog page",
                        c.id()
                    ));
                    store.discard(&c);
                }
                Applied::Failed(id, e) => log.push(format!("plugin {id} not updated: {e:?}")),
            }
        }
        (done, log)
    }

    /// [`Self::round`] on a thread of its own, at start and every [`EVERY`].
    pub fn spawn(
        self,
        notify: impl Fn(Notice) + Send + 'static,
        log: impl Fn(&str) + Send + 'static,
    ) {
        let spawned = std::thread::Builder::new()
            .name("phoecord-updates".into())
            .spawn(move || {
                std::thread::sleep(FIRST);
                loop {
                    let (done, lines) = self.round();
                    lines.iter().for_each(|l| log(l));
                    done.into_iter().for_each(&notify);
                    std::thread::sleep(EVERY);
                }
            });
        drop(spawned);
    }
}

#[cfg(test)]
mod tests;
