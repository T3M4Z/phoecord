//! The Catalog page of PhoeCord's settings section (4.5.10), as plain data: the same lists, marks and
//! rules as the window's Catalog (`phoecord-installer-gui`, `tabs/catalog.rs`), laid out as
//! [`Node`]s. Fetching, staging and committing are `phoecord-catalog`'s and run on a thread of the
//! host's; nothing here touches the network.
//!
//! Sources are added and removed in a window over the page ([`super::sources`]). Everything a list says is shown as plain text.

use super::{Button, ButtonTone, CardTone, FieldId, Node, Press, button, card, toned};
use crate::ui::packages::{self, Ui};
use phoecord_catalog::asks::plain;
use phoecord_catalog::index::{Entry, Mark, is_newer};
use phoecord_catalog::sources::{self, CatalogSource, Loaded, Origin, Pending, Place};
use phoecord_catalog::store::{Error, Installed};
use std::collections::HashMap;
use std::sync::Arc;

/// The strings only this view uses, so a test can check both languages have them.
pub const KEYS: &[&str] = &[
    "phoenix-catalog-installing",
    "phoenix-catalog-updating",
    "gui-catalog-title",
    "gui-catalog-sub",
    "gui-catalog-loading",
    "gui-catalog-failed",
    "gui-catalog-empty",
    "gui-catalog-retry",
    "gui-catalog-install",
    "gui-catalog-update",
    "gui-catalog-installed",
    "gui-catalog-updates",
    "gui-catalog-rights",
    "gui-catalog-rights-none",
    "gui-catalog-refresh",
    "gui-catalog-update-all",
    "gui-catalog-updated",
    "gui-catalog-checked",
    "gui-catalog-unchecked",
    "gui-source-unchecked",
    "gui-source-failed",
    "gui-source-orphan",
    "gui-source-repo",
    "cli-cat-state-from",
];

/// The lists, as far as they have been read.
#[derive(Clone, Default)]
pub enum Load {
    /// Nothing fetched yet: the lists are only read when the user opens the catalog, or when a
    /// package installed from one exists (to offer its updates).
    #[default]
    Idle,
    Loading,
    Ready(Arc<Vec<Loaded>>),
}

impl Load {
    /// Whether opening the catalog has to read the lists (again): never read, one failed, or the
    /// user's sources are not the ones that were asked.
    pub fn stale(&self, sources: &[CatalogSource]) -> bool {
        match self {
            Load::Idle => true,
            Load::Loading => false,
            Load::Ready(lists) => {
                lists.iter().any(|l| l.index.is_err())
                    || !lists
                        .iter()
                        .skip(1)
                        .map(|l| l.origin.link())
                        .eq(sources.iter().map(|s| Some(s.link.as_str())))
            }
        }
    }

    /// The entry `id` of the list `source` (`None`: the official one).
    pub fn find(&self, id: &str, source: Option<&str>) -> Option<(Entry, Origin)> {
        let Load::Ready(lists) = self else {
            return None;
        };
        let list = lists.iter().find(|l| l.origin.link() == source)?;
        let entry = list.index.as_ref().ok()?.find(id)?;
        Some((entry.clone(), list.origin.clone()))
    }
}

/// What is running.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Job {
    Install { id: String, source: Option<String> },
    UpdateAll,
}

/// What the page remembers of the catalog.
#[derive(Default)]
pub struct Catalog {
    pub query: String,
    pub load: Load,
    pub job: Option<Job>,
}

/// What is installed, and what the loaded lists offer for it.
#[derive(Default)]
pub struct Local {
    pub sources: Vec<CatalogSource>,
    /// Installed package id -> its mark; `None` for one from a file or a link.
    pub marks: HashMap<String, Option<Mark>>,
    pub updates: Vec<Pending>,
    /// Installed packages whose source is no longer added: name, link.
    pub orphans: Vec<(String, String)>,
}

/// [`Local`] of `installed` and the lists of `load`. Reads each package's mark file.
pub fn local(sources: Vec<CatalogSource>, installed: &[Installed], load: &Load) -> Local {
    let marks = installed
        .iter()
        .map(|p| (p.id.clone(), Mark::read(&p.dir)))
        .collect();
    let updates = match load {
        Load::Ready(lists) => sources::pending(lists, installed),
        _ => Vec::new(),
    };
    let orphans = sources::orphans(&sources, installed)
        .into_iter()
        .map(|(id, link)| {
            let name = installed
                .iter()
                .find(|p| p.id == id)
                .and_then(|p| p.manifest.as_ref())
                .map_or_else(|| id.clone(), |m| m.manifest.name.clone());
            (name, link)
        })
        .collect();
    Local {
        sources,
        marks,
        updates,
        orphans,
    }
}

/// Whether `entry` has `query` in its name, author or description, ignoring case.
fn matches(entry: &Entry, query: &str) -> bool {
    let q = phoecord_i18n::fold(query.trim());
    q.is_empty()
        || [&entry.name, &entry.author, &entry.description]
            .iter()
            .any(|s| phoecord_i18n::fold(s).contains(&q))
}

/// The page under its title.
pub fn nodes(state: &Catalog, local: &Local, ui: Ui<'_>) -> Vec<Node> {
    let word = |key: &str| ui(key, &[]);
    let mut head = vec![Node::Muted(word("phoenix-sources-about"))];
    let mut buttons = Vec::new();
    if matches!(state.load, Load::Ready(_)) {
        buttons.push(button(
            word("gui-catalog-refresh"),
            ButtonTone::Plain,
            Press::CatalogRefresh,
        ));
    }
    if !local.updates.is_empty() {
        let count = local.updates.len().to_string();
        head.push(Node::Text(ui("gui-catalog-updates", &[("count", &count)])));
        if state.job.is_none() {
            buttons.push(button(
                word("gui-catalog-update-all"),
                ButtonTone::Primary,
                Press::CatalogUpdateAll,
            ));
        }
    }
    if state.job == Some(Job::UpdateAll) {
        head.push(Node::Muted(word("phoenix-catalog-updating")));
    }
    buttons.push(button(
        word("phoenix-sources-manage"),
        ButtonTone::Plain,
        Press::Sources,
    ));
    head.push(Node::Buttons(buttons));
    let mut out = vec![card(head)];
    out.push(Node::Heading(word("phoenix-plugins-search")));
    out.push(Node::Field {
        id: FieldId::CatalogSearch,
        value: state.query.clone(),
        shown: String::new(),
    });

    match &state.load {
        Load::Idle | Load::Loading => out.push(Node::Muted(word("gui-catalog-loading"))),
        Load::Ready(lists) => {
            let mut left_out = false;
            let mut shown = false;
            for list in lists.iter() {
                let entries: Vec<&Entry> = list.index.as_ref().map_or_else(
                    |_| Vec::new(),
                    |i| {
                        i.plugins
                            .iter()
                            .filter(|e| matches(e, &state.query))
                            .collect()
                    },
                );
                left_out |= list
                    .index
                    .as_ref()
                    .is_ok_and(|i| i.plugins.len() > entries.len());
                shown |= !entries.is_empty();
                if let Some(label) = list.origin.label() {
                    out.push(Node::Heading(plain(label)));
                    out.push(Node::Alert(word("gui-source-unchecked")));
                }
                match &list.index {
                    Err(e) => out.extend(failed(&list.origin, e, ui)),
                    Ok(index) if index.plugins.is_empty() => {
                        out.push(Node::Muted(word("gui-catalog-empty")));
                    }
                    Ok(_) => out.extend(
                        entries
                            .into_iter()
                            .map(|e| entry_card(state, local, e, &list.origin, ui)),
                    ),
                }
            }
            if left_out && !shown {
                out.push(Node::Muted(word("phoenix-settings-no-match")));
            }
        }
    }
    for (name, link) in &local.orphans {
        out.push(Node::Muted(ui(
            "gui-source-orphan",
            &[("name", &plain(name)), ("source", &plain(link))],
        )));
    }
    out
}

/// Why a list could not be read, and "Try again".
fn failed(origin: &Origin, e: &Error, ui: Ui<'_>) -> [Node; 2] {
    let key = if *origin == Origin::Official {
        "gui-catalog-failed"
    } else {
        "gui-source-failed"
    };
    let why = plain(&packages::error_text(e, ui));
    [
        Node::Alert(ui(key, &[("why", &why)])),
        Node::Buttons(vec![button(
            ui("gui-catalog-retry", &[]),
            ButtonTone::Primary,
            Press::CatalogRefresh,
        )]),
    ]
}

/// One entry: what it is, what it asks for, whether it was checked, and its button.
fn entry_card(state: &Catalog, local: &Local, e: &Entry, origin: &Origin, ui: Ui<'_>) -> Node {
    let word = |key: &str| ui(key, &[]);
    let mark = local.marks.get(&e.id);
    let installed = matches!(mark, Some(Some(m)) if m.source.as_deref() == origin.link());
    let update = local
        .updates
        .iter()
        .any(|u| u.entry.id == e.id && u.origin == *origin && is_newer(&e.version, &u.from));
    let mut children = vec![
        Node::Listed {
            name: plain(&e.name),
            verified: *origin == Origin::Official && e.checked,
            open: Press::SourcePlugin {
                id: e.id.clone(),
                source: origin.link().map(str::to_string),
            },
        },
        Node::Muted(ui(
            "gui-plugins-meta",
            &[
                ("version", &plain(&e.version)),
                ("authors", &plain(&e.author)),
            ],
        )),
        Node::Text(plain(&e.description)),
        Node::Muted(if e.rights.is_empty() {
            word("gui-catalog-rights-none")
        } else {
            ui("gui-catalog-rights", &[("list", &e.rights.join(", "))])
        }),
    ];
    // A source is marked as a whole, above its entries.
    if *origin == Origin::Official {
        children.push(if e.checked {
            Node::Muted(word("gui-catalog-checked"))
        } else {
            Node::Alert(word("gui-catalog-unchecked"))
        });
    }
    if !installed && let Some(mark) = mark {
        let place = match mark {
            None => Place::Hand,
            Some(m) => m.source.clone().map_or(Place::Official, Place::Source),
        };
        let source = packages::place_name(&place, &local.sources, ui);
        children.push(Node::Muted(ui(
            "cli-cat-state-from",
            &[("source", &source)],
        )));
    }
    let mut buttons: Vec<Button> = Vec::new();
    let press = Press::CatalogInstall {
        id: e.id.clone(),
        source: origin.link().map(str::to_string),
    };
    let running = matches!(&state.job, Some(Job::Install { id, source })
        if *id == e.id && source.as_deref() == origin.link());
    if running {
        children.push(Node::Text(word("phoenix-catalog-installing")));
    } else if installed && !update {
        children.push(Node::Text(word("gui-catalog-installed")));
    } else if state.job.is_none() {
        let label = if update {
            ui("gui-catalog-update", &[("version", &e.version)])
        } else {
            word("gui-catalog-install")
        };
        buttons.push(button(label, ButtonTone::Primary, press));
    }
    if let Some(repo) = &e.repo {
        buttons.push(button(
            word("gui-source-repo"),
            ButtonTone::Plain,
            Press::Link(repo.clone()),
        ));
    }
    if !buttons.is_empty() {
        children.push(Node::Buttons(buttons));
    }
    let tone = if update {
        CardTone::Active
    } else {
        CardTone::Plain
    };
    toned(tone, children)
}

#[cfg(test)]
#[path = "catalog_tests.rs"]
mod tests;
