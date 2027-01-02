//! Plugin sources in PhoeCord's settings inside Discord: a window, laid out as Cydia's Sources tab,
//! that lists them, adds several at once, deletes, imports and exports them, and shows the plugins
//! of one; and where each plugin is from.
//!
//! Plain data, as the rest of [`super`]. The lists, what is installed and every install are the
//! Catalog page's ([`super::catalog`]): [`Seen`] puts them beside what the window remembers
//! ([`Sources`]). Everything a list says is shown as plain text.

use super::super::packages::{self, Ui};
use super::catalog::{Catalog, Load, Local};
use super::{Button, ButtonTone, FieldId, ListRow, Modal, Node, Notice, Press};
use super::{CARD_DESCRIPTION, button, card, clamp};
use phoecord_catalog::asks::plain;
use phoecord_catalog::index::Entry;
use phoecord_catalog::sources::{self, CatalogSource, Loaded, Origin, Pending, SourceError};

/// The keys only this part of the page uses, so a test can check both languages have them.
pub const KEYS: &[&str] = &[
    "phoenix-sources-about",
    "phoenix-sources-manage",
    "phoenix-sources-browse",
    "phoenix-sources-count",
    "phoenix-sources-window",
    "phoenix-sources-search",
    "phoenix-sources-no-match",
    "phoenix-sources-all",
    "phoenix-sources-all-about",
    "phoenix-sources-individual",
    "phoenix-sources-official",
    "phoenix-sources-official-about",
    "phoenix-sources-builtin-about",
    "phoenix-sources-failed",
    "phoenix-sources-back",
    "phoenix-sources-add",
    "phoenix-sources-add-about",
    "phoenix-sources-add-count",
    "phoenix-sources-added",
    "phoenix-sources-ready",
    "phoenix-sources-gone",
    "phoenix-sources-import",
    "phoenix-sources-import-pick",
    "phoenix-sources-import-none",
    "phoenix-sources-export",
    "phoenix-sources-export-title",
    "phoenix-sources-export-about",
    "phoenix-sources-copy",
    "phoenix-sources-copied",
    "phoenix-sources-save",
    "phoenix-sources-saved",
    "phoenix-sources-delete-yes",
    "phoenix-sources-of-plugin",
    "phoenix-sources-code",
    "phoenix-plugins-from-official",
    "phoenix-plugins-from-builtin",
    "phoenix-plugins-from-checked",
    "phoenix-plugins-from-unchecked",
    "phoenix-plugins-from-hand",
];

/// The most characters of a source's name or link on a card.
const LABEL: usize = 48;
/// The same beside "Delete source" and "Cancel", which leave a row less room (#1557).
const LABEL_ASKING: usize = 32;

/// A source's row as it is shown: while it asks about deleting, the two buttons take the place of
/// the count, and the name and the link are cut short.
fn asking(row: ListRow) -> ListRow {
    if row.buttons.is_empty() {
        return row;
    }
    ListRow {
        title: clamp(&row.title, LABEL_ASKING),
        subtitle: clamp(&row.subtitle, LABEL_ASKING),
        note: String::new(),
        ..row
    }
}

/// What the sources window remembers.
#[derive(Default)]
pub struct Sources {
    /// The window, and what it shows.
    pub at: Option<At>,
    /// The source whose bin was pressed once.
    pub(super) deleting: Option<String>,
    /// Why the last source was not added or removed: shown in the window.
    pub error: Option<String>,
    /// The user's sources, as last read from the disk.
    pub have: Vec<CatalogSource>,
    /// What is typed or read from a file as the sources to add.
    pub links: String,
    /// What is typed in the search of the sources, and of a source's plugins.
    pub(super) query: String,
    pub(super) find: String,
}

/// [`Sources`] beside the lists and what is installed: all that the window is drawn from.
#[derive(Clone, Copy)]
pub struct Seen<'a> {
    pub state: &'a Sources,
    pub catalog: &'a Catalog,
    pub local: &'a Local,
}

/// What the sources window shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum At {
    List,
    Add,
    Export,
    /// The plugins of every source.
    All,
    /// Those of the source with this link; `None` is the official catalog.
    One(Option<String>),
    /// What the list of `source` says of its plugin `id`, installed or not. `back` is the list
    /// it was opened from, `None` from its card.
    Plugin {
        id: String,
        source: Option<String>,
        back: Option<Box<At>>,
    },
}

impl Sources {
    /// The typed links, each with whether it can be added: the ones before it count as added.
    pub(super) fn typed(&self) -> Vec<(String, Result<String, SourceError>)> {
        let mut have = self.have.clone();
        sources::links_in(&self.links)
            .into_iter()
            .map(|typed| {
                let checked = sources::check_new(&have, &typed);
                if let Ok(link) = &checked {
                    have.push(CatalogSource {
                        link: link.clone(),
                        name: None,
                    });
                }
                (typed, checked)
            })
            .collect()
    }

    /// Those of the typed links that can be added.
    pub(super) fn ready(&self) -> Vec<String> {
        self.typed()
            .into_iter()
            .filter_map(|(_, l)| l.ok())
            .collect()
    }

    /// Links read from a file, after the ones already typed.
    pub fn import(&mut self, links: &[String]) {
        let mut all = sources::links_in(&self.links);
        all.extend(links.iter().cloned());
        self.links = sources::links_in(&all.join("\n")).join("\n");
        self.error = None;
    }

    /// The user's sources as a text to give away.
    pub(super) fn shared(&self) -> String {
        sources::share(&self.have)
    }

    /// Sources were added or removed: the form is empty again.
    pub fn added(&mut self) {
        self.links.clear();
        self.error = None;
        self.deleting = None;
        if self.at.is_some() {
            self.at = Some(At::List);
        }
    }

    pub(super) fn show(&mut self, at: At) {
        self.at = Some(at);
        self.find.clear();
        self.deleting = None;
        self.error = None;
    }

    pub(super) fn close(&mut self) {
        self.at = None;
        self.query.clear();
        self.find.clear();
        self.deleting = None;
        self.error = None;
    }

    /// Shows what a list says of its plugin.
    pub(super) fn show_plugin(&mut self, id: &str, source: Option<&str>) {
        let back = self.at.take();
        self.show(At::Plugin {
            id: id.to_string(),
            source: source.map(str::to_string),
            back: back
                .filter(|at| matches!(at, At::All | At::One(_)))
                .map(Box::new),
        });
    }
}

impl<'a> Seen<'a> {
    /// The lists read, without those of a source removed since.
    fn listed(&self) -> impl Iterator<Item = &'a Loaded> + use<'a> {
        let lists: &'a [Loaded] = match &self.catalog.load {
            Load::Ready(lists) => lists,
            _ => &[],
        };
        let sources = &self.local.sources;
        lists.iter().filter(move |l| match &l.origin {
            Origin::Official => true,
            Origin::Custom(s) => sources.iter().any(|o| o.link == s.link),
        })
    }

    fn reading(&self) -> bool {
        matches!(self.catalog.load, Load::Loading)
    }

    /// The update of an installed package, from the list it came from.
    pub(super) fn update(&self, id: &str) -> Option<&'a Pending> {
        self.local.updates.iter().find(|u| u.entry.id == id)
    }

    fn name_of(&self, link: &str) -> String {
        // The user's own name for it, then the list's, then its link.
        let given = sources::find(&self.local.sources, link).and_then(|s| s.name.clone());
        let name = given.or_else(|| {
            let list = self.listed().find(|l| l.origin.link() == Some(link))?;
            sources::own_name(list.index.as_ref().ok()?)
        });
        clamp(&plain(name.as_deref().unwrap_or(link)), LABEL)
    }

    /// Where a plugin of the list is from, for its card.
    pub(super) fn from(&self, id: &str, package: bool, ui: Ui<'_>) -> String {
        if !package {
            return ui("phoenix-plugins-from-builtin", &[]);
        }
        match self.local.marks.get(id) {
            Some(Some(mark)) => self.origin_words(mark.source.as_deref(), mark.checked, ui),
            _ => ui("phoenix-plugins-from-hand", &[]),
        }
    }

    fn origin_words(&self, source: Option<&str>, checked: bool, ui: Ui<'_>) -> String {
        let Some(source) = source else {
            let key = match checked {
                true => "phoenix-plugins-from-checked",
                false => "phoenix-plugins-from-official",
            };
            return ui(key, &[]);
        };
        let source = self.name_of(source);
        ui("phoenix-plugins-from-unchecked", &[("source", &source)])
    }

    /// Why a list could not be read.
    fn failure(&self, list: &Loaded, ui: Ui<'_>) -> Option<Node> {
        let why = plain(&packages::error_text(list.index.as_ref().err()?, ui));
        Some(Node::Alert(match list.origin.label() {
            None => ui("gui-catalog-failed", &[("why", &why)]),
            Some(label) => format!(
                "{}: {}",
                clamp(&plain(label), LABEL),
                ui("gui-source-failed", &[("why", &why)])
            ),
        }))
    }

    /// The sources window, laid out as Cydia's Sources tab: a slim row per source that opens its
    /// plugins, a search over them, and what is done with the lists at the top. `notice` is how
    /// the last install went: the page it is on lies under the window.
    pub(super) fn modal(&self, at: &At, notice: Option<&Notice>, ui: Ui<'_>) -> Node {
        let words = |key: &str| ui(key, &[]);
        let back = button(
            words("phoenix-sources-back"),
            ButtonTone::Plain,
            Press::Sources,
        );
        let mut children: Vec<Node> = Vec::new();
        if let Some(notice) = notice {
            let line: fn(String) -> Node = if notice.failed {
                Node::Alert
            } else {
                Node::Text
            };
            children.extend(notice.lines.iter().cloned().map(line));
        }
        children.extend(self.state.error.clone().map(Node::Alert));
        let (title, links) = match at {
            At::List => {
                self.index(&mut children, ui);
                let mut links = Vec::new();
                if !self.reading() {
                    links.push(button(
                        words("gui-catalog-refresh"),
                        ButtonTone::Plain,
                        Press::CatalogRefresh,
                    ));
                }
                if !self.local.sources.is_empty() {
                    links.push(button(
                        words("phoenix-sources-export"),
                        ButtonTone::Plain,
                        Press::SourceExport,
                    ));
                }
                let add = format!("+ {}", words("phoenix-sources-add"));
                links.push(button(add, ButtonTone::Primary, Press::SourceNew));
                (words("phoenix-sources-window"), links)
            }
            At::Add => {
                self.form(&mut children, ui);
                (words("phoenix-sources-add"), vec![back])
            }
            At::Plugin { id, source, back } => {
                let title = self.listing(id, source.as_deref(), &mut children, ui);
                let back = back.as_deref().and_then(|at| {
                    let (label, press) = match at {
                        At::All => (words("phoenix-sources-all"), Press::SourceAll),
                        At::One(link) => (
                            self.title(link.as_deref(), ui),
                            Press::SourceOpen(link.clone()),
                        ),
                        _ => return None,
                    };
                    Some(button(format!("‹ {label}"), ButtonTone::Plain, press))
                });
                (title, back.into_iter().collect())
            }
            At::Export => {
                children.push(Node::Muted(words("phoenix-sources-export-about")));
                let links = self.local.sources.iter();
                children.push(card(links.map(|s| Node::Text(plain(&s.link))).collect()));
                children.push(Node::Buttons(vec![
                    button(
                        words("phoenix-sources-copy"),
                        ButtonTone::Primary,
                        Press::SourceCopy,
                    ),
                    button(
                        words("phoenix-sources-save"),
                        ButtonTone::Plain,
                        Press::SourceSave,
                    ),
                ]));
                (words("phoenix-sources-export-title"), vec![back])
            }
            At::All => {
                self.plugins(self.listed(), &mut children, ui);
                (words("phoenix-sources-all"), vec![back])
            }
            At::One(link) => {
                if let Some(link) = link {
                    children.push(Node::Muted(plain(link)));
                    children.push(Node::Muted(words("gui-catalog-warning")));
                } else {
                    children.push(Node::Muted(words("phoenix-sources-official-about")));
                }
                let of = |l: &&Loaded| l.origin.link() == link.as_deref();
                let list = self.listed().find(of);
                match list.map(|l| self.failure(l, ui)) {
                    Some(Some(failed)) => children.push(failed),
                    Some(None) => self.plugins(list.into_iter(), &mut children, ui),
                    // The official catalog is not read before the user asks for it.
                    None if !self.reading() => children.push(Node::Buttons(vec![button(
                        words("phoenix-sources-browse"),
                        ButtonTone::Primary,
                        Press::CatalogRefresh,
                    )])),
                    None => children.push(Node::Muted(words("gui-catalog-loading"))),
                }
                (self.title(link.as_deref(), ui), vec![back])
            }
        };
        Node::Modal(Modal {
            title,
            close: Press::Close,
            links,
            children,
        })
    }

    fn title(&self, link: Option<&str>, ui: Ui<'_>) -> String {
        match link {
            Some(link) => self.name_of(link),
            None => ui("phoenix-sources-official", &[]),
        }
    }

    /// Every source: search, "All sources", then each one, the official catalog first.
    fn index(&self, out: &mut Vec<Node>, ui: Ui<'_>) {
        let words = |key: &str| ui(key, &[]);
        out.push(Node::Field {
            id: FieldId::SourceSearch,
            shown: if self.state.query.is_empty() {
                words("phoenix-sources-search")
            } else {
                self.state.query.clone()
            },
            value: self.state.query.clone(),
        });
        out.push(Node::List(vec![ListRow {
            badge: "≡".into(),
            title: words("phoenix-sources-all"),
            subtitle: words("phoenix-sources-all-about"),
            press: Some(Press::SourceAll),
            ..ListRow::default()
        }]));
        out.push(Node::Heading(words("phoenix-sources-individual")));
        let query = phoecord_i18n::fold(self.state.query.trim());
        let links = self.local.sources.iter().map(|s| Some(s.link.as_str()));
        let rows: Vec<ListRow> = std::iter::once(None)
            .chain(links)
            .map(|link| self.source(link, ui))
            .filter(|r| {
                [&r.title, &r.subtitle]
                    .iter()
                    .any(|s| phoecord_i18n::fold(s).contains(&query))
            })
            .map(asking)
            .collect();
        out.push(if rows.is_empty() {
            Node::Muted(words("phoenix-sources-no-match"))
        } else {
            Node::List(rows)
        });
    }

    /// The row of the source with this link; `None` is the official catalog.
    fn source(&self, link: Option<&str>, ui: Ui<'_>) -> ListRow {
        let words = |key: &str| ui(key, &[]);
        let list = self.listed().find(|l| l.origin.link() == link);
        let note = match list.map(|l| &l.index) {
            Some(Ok(index)) => {
                let count = index.plugins.len().to_string();
                ui("phoenix-sources-count", &[("count", &count)])
            }
            Some(Err(_)) => words("phoenix-sources-failed"),
            None => String::new(),
        };
        let (mut buttons, mut delete) = (Vec::new(), None);
        if let Some(link) = link {
            if self.state.deleting.as_deref() == Some(link) {
                buttons.push(button(
                    words("phoenix-sources-delete-yes"),
                    ButtonTone::Danger,
                    Press::SourceRemove(link.to_string()),
                ));
                buttons.push(button(
                    words("gui-cancel"),
                    ButtonTone::Plain,
                    Press::SourceKeep,
                ));
            } else {
                delete = Some(Press::SourceDelete(link.to_string()));
            }
        }
        ListRow {
            badge: self.title(link, ui),
            title: self.title(link, ui),
            verified: link.is_none() && sources::official_is_checked(),
            subtitle: link.map_or_else(|| words("phoenix-sources-official-about"), plain),
            note,
            press: Some(Press::SourceOpen(link.map(str::to_string))),
            buttons,
            delete,
        }
    }

    /// Where sources are added: one box for all the links, and under it what each one is.
    fn form(&self, out: &mut Vec<Node>, ui: Ui<'_>) {
        let words = |key: &str| ui(key, &[]);
        out.push(Node::Muted(words("phoenix-sources-add-about")));
        out.push(Node::Field {
            id: FieldId::SourceLinks,
            shown: if self.state.links.is_empty() {
                "https://example.com/plugins.json".into()
            } else {
                self.state.links.clone()
            },
            value: self.state.links.clone(),
        });
        let typed = self.state.typed();
        let ready = typed.iter().filter(|(_, l)| l.is_ok()).count();
        if !typed.is_empty() {
            let rows = typed.into_iter().map(|(link, checked)| ListRow {
                title: clamp(&plain(&link), LABEL),
                subtitle: match checked {
                    Ok(_) => words("phoenix-sources-ready"),
                    Err(e) => {
                        let (key, why) = e.message();
                        ui(key, &[("why", why)])
                    }
                },
                ..ListRow::default()
            });
            out.push(Node::List(rows.collect()));
        }
        let label = match ready {
            0 | 1 => words("gui-source-add"),
            _ => ui(
                "phoenix-sources-add-count",
                &[("count", &ready.to_string())],
            ),
        };
        out.push(Node::Buttons(vec![
            button(label, ButtonTone::Primary, Press::SourceAdd),
            button(
                words("phoenix-sources-import"),
                ButtonTone::Plain,
                Press::SourceImport,
            ),
        ]));
        out.push(Node::NoInput(words("phoenix-section-read-only")));
    }

    /// The plugins of `lists` under a search over them, each with what can be done with it.
    fn plugins<'l>(
        &self,
        lists: impl Iterator<Item = &'l Loaded>,
        out: &mut Vec<Node>,
        ui: Ui<'_>,
    ) {
        let updates = &self.local.updates;
        let mut rows: Vec<ListRow> = lists
            .filter_map(|l| Some((l.origin.link(), l.index.as_ref().ok()?)))
            .flat_map(|(source, index)| index.plugins.iter().map(move |e| (source, e)))
            .map(|(source, e)| {
                let update = updates
                    .iter()
                    .any(|u| u.entry.id == e.id && u.origin.link() == source);
                let mut row = ListRow {
                    badge: plain(&e.name),
                    title: plain(&e.name),
                    verified: source.is_none() && e.checked,
                    subtitle: clamp(&plain(&e.description), CARD_DESCRIPTION),
                    press: Some(Press::SourcePlugin {
                        id: e.id.clone(),
                        source: source.map(str::to_string),
                    }),
                    ..ListRow::default()
                };
                match self.offer(e, source, update, ui) {
                    Ok(button) => row.buttons.push(button),
                    Err(note) => row.note = note,
                }
                row
            })
            .collect();
        rows.sort_by_cached_key(|r| phoecord_i18n::fold(&r.title));
        if rows.is_empty() {
            out.push(Node::Muted(ui("gui-catalog-empty", &[])));
            return;
        }
        out.push(Node::Field {
            id: FieldId::SourceFind,
            shown: if self.state.find.is_empty() {
                ui("phoenix-plugins-search", &[])
            } else {
                self.state.find.clone()
            },
            value: self.state.find.clone(),
        });
        let query = phoecord_i18n::fold(self.state.find.trim());
        rows.retain(|r| {
            [&r.title, &r.subtitle]
                .iter()
                .any(|s| phoecord_i18n::fold(s).contains(&query))
        });
        out.push(if rows.is_empty() {
            Node::Muted(ui("phoenix-settings-no-match", &[]))
        } else {
            Node::List(rows)
        });
    }

    /// The button that installs or updates a listed plugin, or what is said in its place.
    fn offer(
        &self,
        e: &Entry,
        source: Option<&str>,
        update: bool,
        ui: Ui<'_>,
    ) -> Result<Button, String> {
        if self.catalog.job.is_some() {
            return Err(ui("phoenix-catalog-installing", &[]));
        }
        if update {
            let version = plain(&e.version);
            return Ok(button(
                ui("gui-catalog-update", &[("version", &version)]),
                ButtonTone::Primary,
                Press::CatalogInstall {
                    id: e.id.clone(),
                    source: source.map(str::to_string),
                },
            ));
        }
        if self.has(&e.id, source) {
            return Err(ui("gui-catalog-installed", &[]));
        }
        Ok(button(
            ui("gui-catalog-install", &[]),
            ButtonTone::Primary,
            Press::CatalogInstall {
                id: e.id.clone(),
                source: source.map(str::to_string),
            },
        ))
    }

    /// The window of a listed plugin: what it is, who made it, what it asks for, where it is from,
    /// and the button to install it. Its name is the title.
    fn listing(&self, id: &str, source: Option<&str>, out: &mut Vec<Node>, ui: Ui<'_>) -> String {
        let list = self.listed().find(|l| l.origin.link() == source);
        let entry = list.and_then(|l| l.index.as_ref().ok()?.find(id));
        let Some(e) = entry else {
            // The list was read again since, and has it no more.
            out.push(Node::Muted(ui("phoenix-sources-gone", &[])));
            return plain(id);
        };
        let (version, authors) = (plain(&e.version), plain(&e.author));
        let byline = [("version", version.as_str()), ("authors", &authors)];
        out.push(Node::Text(plain(&e.description)));
        out.push(Node::Muted(ui("gui-plugins-meta", &byline)));
        let rights: Vec<String> = e
            .rights
            .iter()
            .map(|r| packages::right_text(ui, r))
            .collect();
        out.push(Node::Muted(match rights.is_empty() {
            true => ui("gui-catalog-rights-none", &[]),
            false => ui("gui-catalog-rights", &[("list", &rights.join(", "))]),
        }));
        out.extend(self.came_from(id, source, e.checked, ui));
        if !(e.checked && source.is_none()) {
            out.push(Node::Muted(ui("gui-catalog-warning", &[])));
        }
        let update = self.update(id).is_some_and(|u| u.origin.link() == source);
        out.push(match self.offer(e, source, update, ui) {
            Ok(button) => Node::Buttons(vec![button]),
            Err(note) => Node::Muted(note),
        });
        plain(&e.name)
    }

    /// Whether the plugin `id` is installed from the list with this link.
    fn has(&self, id: &str, source: Option<&str>) -> bool {
        let mark = self.local.marks.get(id).and_then(Option::as_ref);
        mark.is_some_and(|m| m.source.as_deref() == source)
    }

    /// Whether a plugin has the green tick: PhoeCord's own, or read by its team.
    pub(super) fn verified(&self, id: &str, package: bool) -> bool {
        let mark = self.local.marks.get(id).and_then(Option::as_ref);
        !package || mark.is_some_and(|m| m.source.is_none() && m.checked)
    }

    /// The source of an installed plugin on its window: a row that opens it, and a link to its
    /// code when its list names one.
    pub(super) fn of_plugin(&self, id: &str, package: bool, ui: Ui<'_>) -> Vec<Node> {
        let words = |key: &str| ui(key, &[]);
        let mark = self.local.marks.get(id).and_then(Option::as_ref);
        if package && let Some(mark) = mark {
            return self.came_from(id, mark.source.as_deref(), mark.checked, ui);
        }
        let mut row = ListRow {
            verified: self.verified(id, package),
            ..ListRow::default()
        };
        if package {
            row.title = words("phoenix-plugins-from-hand");
        } else {
            row.title = words("phoenix-plugins-from-builtin");
            row.subtitle = words("phoenix-sources-builtin-about");
        }
        row.badge.clone_from(&row.title);
        vec![
            Node::Heading(words("phoenix-sources-of-plugin")),
            Node::List(vec![row]),
        ]
    }

    /// The source with this link (`None`: the official catalog) as a row that opens it, and a
    /// link to the code of its plugin `id` when the list names one.
    fn came_from(&self, id: &str, link: Option<&str>, checked: bool, ui: Ui<'_>) -> Vec<Node> {
        let words = |key: &str| ui(key, &[]);
        let title = self.title(link, ui);
        // A source that was removed has nothing to open.
        let known = link.is_none_or(|l| sources::find(&self.local.sources, l).is_some());
        let row = ListRow {
            badge: title.clone(),
            title,
            verified: link.is_none() && sources::official_is_checked(),
            subtitle: match link {
                Some(link) => plain(link),
                None => self.origin_words(None, checked, ui),
            },
            press: known.then(|| Press::SourceOpen(link.map(str::to_string))),
            ..ListRow::default()
        };
        let code = self
            .listed()
            .find(|l| l.origin.link() == link)
            .and_then(|l| l.index.as_ref().ok()?.find(id)?.repo.clone())
            .filter(|url| phoecord_catalog::store::is_https(url));
        let mut out = vec![
            Node::Heading(words("phoenix-sources-of-plugin")),
            Node::List(vec![row]),
        ];
        out.extend(code.map(|url| {
            Node::Buttons(vec![button(
                words("phoenix-sources-code"),
                ButtonTone::Plain,
                Press::Link(url),
            )])
        }));
        out
    }
}

#[cfg(test)]
mod tests;
