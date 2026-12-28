//! The Catalog tab: community plugins from the official list and from the user's own sources, install and update through the same staging and rights dialog as a file or
//! a link. The download is checked against the hash in its list (`phoecord-catalog`) before it is
//! even unpacked. The sources are managed at the bottom of the tab.

use crate::app::{App, Dialog, Tab};
use crate::packages::{self, Installed};
use crate::theme::{self, color};
use crate::widgets::{self, Button, Kind, Tone};
use eframe::egui::{self, Align, Layout, StrokeKind};
use egui_phosphor::regular as icon;
use phoecord_catalog::asks::plain;
use phoecord_catalog::catalog;
use phoecord_catalog::index::{Entry, Mark, is_newer};
use phoecord_catalog::sources::{self, Applied, CatalogSource, Loaded, Origin, Pending, Place};
use std::collections::{HashMap, VecDeque};

#[derive(Default)]
pub enum Load {
    /// Nothing fetched yet: the lists are only read when the user opens the tab, or when a
    /// package installed from one exists (to offer its updates).
    #[default]
    Idle,
    Loading,
    Ready(Vec<Loaded>),
}

#[derive(Default)]
pub struct State {
    /// What is typed into the search.
    query: String,
    pub load: Load,
    /// The user's sources, as `config.toml` has them.
    pub sources: Vec<CatalogSource>,
    /// Updates that ask for something new, waiting for their dialog one after another.
    pub asking: VecDeque<Box<packages::Candidate>>,
    /// Installed package id -> its mark; `None` for one from a file or a link.
    marks: HashMap<String, Option<Mark>>,
    updates: Vec<Pending>,
    /// Installed packages whose source is no longer added: id, link.
    pub orphans: Vec<(String, String)>,
    auto_checked: bool,
    link: String,
    name: String,
    error: Option<String>,
}

impl State {
    pub fn loaded(&mut self, lists: Vec<Loaded>, installed: &[Installed]) {
        // An answer for other sources than there are now is an old one: another is coming.
        let asked: Vec<Option<&str>> = lists.iter().skip(1).map(|l| l.origin.link()).collect();
        let have: Vec<Option<&str>> = self.sources.iter().map(|s| Some(s.link.as_str())).collect();
        if asked != have {
            return;
        }
        self.load = Load::Ready(lists);
        self.recount(installed);
    }

    /// Re-read what is installed from where (after the package list changed).
    pub fn refresh_marks(&mut self, packages: &[Installed]) {
        self.marks = packages
            .iter()
            .map(|p| (p.id.clone(), Mark::read(&p.dir)))
            .collect();
        self.orphans = sources::orphans(&self.sources, packages);
        self.recount(packages);
    }

    fn recount(&mut self, packages: &[Installed]) {
        self.updates = match &self.load {
            Load::Ready(lists) => sources::pending(lists, packages),
            _ => Vec::new(),
        };
    }

    fn any_listed(&self) -> bool {
        self.marks.values().any(Option::is_some)
    }

    /// The installed `e` is the one from `origin`.
    fn installed_from(&self, e: &Entry, origin: &Origin) -> bool {
        matches!(self.marks.get(&e.id), Some(Some(m)) if m.source.as_deref() == origin.link())
    }

    fn update_of(&self, e: &Entry, origin: &Origin) -> bool {
        self.updates
            .iter()
            .any(|u| u.entry.id == e.id && u.origin == *origin && is_newer(&e.version, &u.from))
    }
}

/// What was clicked in the list.
enum Act {
    Install(Box<Entry>, Origin),
    Refresh,
    UpdateAll,
    Add,
    Remove(String),
}

impl App {
    /// The tab was opened: read the lists if they are missing or one of them failed.
    pub(crate) fn open_catalog(&mut self) {
        let stale = match &self.catalog.load {
            Load::Idle => true,
            Load::Loading => false,
            Load::Ready(lists) => lists.iter().any(|l| l.index.is_err()),
        };
        if stale {
            self.load_catalog();
        }
    }

    /// Read `[catalog] sources` again.
    fn read_sources(&mut self) {
        match sources::list(&self.store.config) {
            Ok(list) => self.catalog.sources = list,
            Err(e) => self.catalog.error = Some(self.source_error(&e)),
        }
        self.catalog.orphans = sources::orphans(&self.catalog.sources, &self.packages);
    }

    fn load_catalog(&mut self) {
        self.read_sources();
        self.catalog.load = Load::Loading;
        self.catalog.updates.clear();
        let origins = sources::origins(&self.catalog.sources);
        self.backend.plugin_job("catalog", move || {
            packages::Msg::Lists(sources::load_all(origins))
        });
    }

    /// Download `entry` (hash-checked), stage it; the answer opens the rights dialog.
    fn install_from_catalog(&mut self, entry: Entry, origin: Origin) {
        self.plugin_busy = true;
        let store = self.store.clone();
        self.backend.plugin_job("catalog-install", move || {
            let verify = App::verifier(&store);
            packages::Msg::Staged(
                catalog::stage_entry(&store, &entry, origin.link(), &*verify).map(Box::new),
            )
        });
    }

    /// Install every update that brings nothing new; the others are asked for one by one.
    fn update_all(&mut self) {
        self.plugin_busy = true;
        let store = self.store.clone();
        let updates = self.catalog.updates.clone();
        self.backend.plugin_job("catalog-update", move || {
            let verify = App::verifier(&store);
            packages::Msg::Updated(sources::apply(&store, &updates, &*verify))
        });
    }

    /// The answer of "Update all".
    pub(crate) fn updated(&mut self, ctx: &egui::Context, done: Vec<Applied>) {
        let mut count = 0;
        for applied in done {
            match applied {
                Applied::Done(_) => count += 1,
                Applied::Ask(c, _) => self.catalog.asking.push_back(Box::new(c)),
                Applied::Failed(id, e) => {
                    let t = format!("{id}: {}", self.package_error(&e));
                    self.toast(ctx, t, Tone::Danger);
                }
            }
        }
        self.reload_plugins();
        if count > 0 {
            let t = self
                .tr
                .f("gui-catalog-updated", &[("count", &count.to_string())]);
            self.toast(ctx, t, Tone::Ok);
        }
    }

    /// Open the dialog of the next update that waits for a yes, once nothing else is going on.
    pub(crate) fn ask_next_update(&mut self) {
        if self.dialog.is_none()
            && !self.plugin_busy
            && let Some(c) = self.catalog.asking.pop_front()
        {
            self.open_dialog(Dialog::Plugin(c));
        }
    }

    fn source_error(&self, e: &sources::SourceError) -> String {
        let (key, why) = e.message();
        self.tr.f(key, &[("why", why)])
    }

    fn add_source(&mut self) {
        let name = Some(self.catalog.name.as_str());
        match sources::add(&self.store.config, &self.catalog.link, name) {
            Ok(_) => {
                self.catalog.link.clear();
                self.catalog.name.clear();
                self.catalog.error = None;
                self.reload_plugins();
                self.load_catalog();
            }
            Err(e) => self.catalog.error = Some(self.source_error(&e)),
        }
    }

    fn remove_source(&mut self, ctx: &egui::Context, link: &str) {
        match sources::remove(&self.store.config, link) {
            Ok(_) => {
                self.catalog.error = None;
                self.reload_plugins();
                self.load_catalog();
                let t = self.tr.t("gui-source-removed");
                self.toast(ctx, t, Tone::Neutral);
            }
            Err(e) => self.catalog.error = Some(self.source_error(&e)),
        }
    }

    /// The name of a place a package is from.
    pub(crate) fn place_name(&self, place: &Place) -> String {
        match place {
            Place::Hand => self.tr.t("gui-source-hand"),
            Place::Official => self.tr.t("gui-source-official"),
            Place::Source(link) => sources::find(&self.catalog.sources, link)
                .and_then(|s| s.name.as_deref())
                .map_or_else(|| plain(link), plain),
        }
    }

    /// Updates are offered without the user opening the catalog, but only when something from
    /// a list is installed: nobody who never used the catalog is contacted.
    fn check_for_updates(&mut self) {
        if !self.catalog.auto_checked {
            self.catalog.auto_checked = true;
            self.read_sources();
            if self.catalog.any_listed() && matches!(self.catalog.load, Load::Idle) {
                self.load_catalog();
            }
        }
    }

    /// The Plugins tab's line about updates, which opens the Catalog tab; nothing without one.
    pub(crate) fn catalog_updates_line(&mut self, ui: &mut egui::Ui) {
        self.check_for_updates();
        let count = self.catalog.updates.len();
        if count == 0 {
            return;
        }
        let text = self
            .tr
            .f("gui-catalog-updates", &[("count", &count.to_string())]);
        if Button::new(&text, Kind::Secondary)
            .icon(icon::STOREFRONT)
            .show(ui)
            .clicked()
        {
            let ctx = ui.ctx().clone();
            self.go(&ctx, Tab::Catalog);
        }
        ui.add_space(theme::S4);
    }

    pub(crate) fn catalog_tab(&mut self, ui: &mut egui::Ui) {
        self.check_for_updates();
        // A screenshot run starts on the tab without coming to it.
        if matches!(self.catalog.load, Load::Idle) {
            self.load_catalog();
        }
        widgets::h1(ui, self.tr.t("gui-catalog-title"));
        ui.add_space(theme::S1);
        ui.scope(|ui| {
            ui.set_max_width(560.0f32.min(ui.available_width()));
            widgets::muted(ui, self.tr.t("gui-catalog-sub"));
        });
        ui.add_space(theme::S4);

        let updates = self.catalog.updates.len();
        let mut act: Option<Act> = None;
        ui.horizontal(|ui| {
            let refresh = self.tr.t("gui-catalog-refresh");
            if Button::new(&refresh, Kind::Secondary)
                .icon(icon::ARROW_CLOCKWISE)
                .enabled(!matches!(self.catalog.load, Load::Loading))
                .show(ui)
                .clicked()
            {
                act = Some(Act::Refresh);
            }
            let all = self.tr.t("gui-catalog-update-all");
            if updates > 0
                && Button::new(&all, Kind::Primary)
                    .icon(icon::DOWNLOAD_SIMPLE)
                    .enabled(!self.plugin_busy)
                    .show(ui)
                    .clicked()
            {
                act = Some(Act::UpdateAll);
            }
            if updates > 0 {
                let text = self
                    .tr
                    .f("gui-catalog-updates", &[("count", &updates.to_string())]);
                widgets::pill(ui, egui::Id::new("catalog-updates"), &text, Tone::Warn);
            }
        });
        ui.add_space(theme::S3);

        let hint = format!(
            "{}  {}",
            icon::MAGNIFYING_GLASS,
            self.tr.t("gui-plugins-search")
        );
        let resp = ui.add(
            egui::TextEdit::singleline(&mut self.catalog.query)
                .hint_text(egui::RichText::new(hint).color(color::FAINT))
                .font(theme::regular(theme::T_BODY))
                .margin(egui::Margin::symmetric(12, 9))
                .desired_width(ui.available_width()),
        );
        if resp.has_focus() {
            ui.painter().rect_stroke(
                resp.rect,
                theme::radius(theme::R_CONTROL),
                theme::stroke(1.5, color::ROSE),
                StrokeKind::Inside,
            );
        }
        ui.add_space(theme::S4);

        match &self.catalog.load {
            Load::Idle | Load::Loading => {
                widgets::caption(ui, self.tr.t("gui-catalog-loading"));
            }
            Load::Ready(lists) => {
                for list in lists {
                    if let Some((e, origin)) = self.catalog_list(ui, list) {
                        act = Some(Act::Install(Box::new(e), origin));
                    }
                }
                if nothing_found(lists, &self.catalog.query) {
                    widgets::muted(ui, self.tr.t("gui-plugins-no-match"));
                }
            }
        }
        for (id, link) in &self.catalog.orphans {
            let text = self.tr.f(
                "gui-source-orphan",
                &[("name", &self.package_name(id)), ("source", &plain(link))],
            );
            widgets::caption(ui, text);
        }
        ui.add_space(theme::S5);
        self.sources_section(ui, &mut act);

        let ctx = ui.ctx().clone();
        match act {
            Some(Act::Install(e, origin)) => self.install_from_catalog(*e, origin),
            Some(Act::Refresh) => self.load_catalog(),
            Some(Act::UpdateAll) => self.update_all(),
            Some(Act::Add) => self.add_source(),
            Some(Act::Remove(link)) => self.remove_source(&ctx, &link),
            None => {}
        }
    }

    /// One list: a header for a source of the user's, then its entries or why it could not be
    /// read. The entry whose button was clicked.
    fn catalog_list(&self, ui: &mut egui::Ui, list: &Loaded) -> Option<(Entry, Origin)> {
        if let Some(label) = list.origin.label() {
            ui.add_space(theme::S2);
            ui.horizontal(|ui| {
                widgets::text(
                    ui,
                    plain(label),
                    theme::semibold(theme::T_BODY),
                    color::TEXT,
                );
                widgets::pill(
                    ui,
                    egui::Id::new(("unchecked-source", list.origin.link())),
                    &self.tr.t("gui-source-unchecked"),
                    Tone::Warn,
                );
            });
            ui.add_space(theme::S1);
        }
        let mut clicked = None;
        match &list.index {
            Err(e) => {
                let key = if list.origin == Origin::Official {
                    "gui-catalog-failed"
                } else {
                    "gui-source-failed"
                };
                widgets::text(
                    ui,
                    self.tr.f(key, &[("why", &plain(&self.package_error(e)))]),
                    theme::regular(theme::T_CAPTION),
                    color::DANGER,
                );
                ui.add_space(theme::S2);
            }
            Ok(index) if index.plugins.is_empty() => {
                widgets::muted(ui, self.tr.t("gui-catalog-empty"));
                ui.add_space(theme::S2);
            }
            Ok(index) => {
                for e in index
                    .plugins
                    .iter()
                    .filter(|e| matches(e, &self.catalog.query))
                {
                    if self.catalog_row(ui, e, &list.origin) {
                        clicked = Some((e.clone(), list.origin.clone()));
                    }
                }
            }
        }
        clicked
    }

    /// One entry; true when its button was clicked. Everything a list says is shown as plain
    /// text.
    fn catalog_row(&self, ui: &mut egui::Ui, e: &Entry, origin: &Origin) -> bool {
        let update = self.catalog.update_of(e, origin);
        let installed = self.catalog.installed_from(e, origin);
        let mut clicked = false;
        egui::Frame::new()
            .stroke(theme::stroke(1.0, color::LINE))
            .fill(color::SURFACE)
            .corner_radius(theme::radius(theme::R_TILE))
            .inner_margin(egui::Margin::symmetric(16, 12))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal_top(|ui| {
                    let text_w = (ui.available_width() - 150.0).max(120.0);
                    ui.vertical(|ui| {
                        ui.set_width(text_w);
                        self.catalog_text(ui, e, origin, installed);
                    });
                    ui.with_layout(Layout::top_down(Align::Max), |ui| {
                        let (label, kind, enabled) = if update {
                            (
                                self.tr.f("gui-catalog-update", &[("version", &e.version)]),
                                Kind::Primary,
                                true,
                            )
                        } else if installed {
                            (self.tr.t("gui-catalog-installed"), Kind::Ghost, false)
                        } else {
                            (self.tr.t("gui-catalog-install"), Kind::Primary, true)
                        };
                        let b = Button::new(&label, kind)
                            .icon(icon::DOWNLOAD_SIMPLE)
                            .enabled(enabled && !self.plugin_busy)
                            .busy(self.plugin_busy && enabled);
                        clicked = b.show(ui).clicked();
                    });
                });
            });
        ui.add_space(theme::S2);
        clicked
    }

    /// The left side of an entry's row.
    fn catalog_text(&self, ui: &mut egui::Ui, e: &Entry, origin: &Origin, installed: bool) {
        widgets::text(
            ui,
            plain(&e.name),
            theme::semibold(theme::T_BODY),
            color::TEXT,
        );
        widgets::caption(ui, self.by_line(&e.version, &[plain(&e.author)]));
        widgets::muted(ui, plain(&e.description));
        let rights = if e.rights.is_empty() {
            self.tr.t("gui-catalog-rights-none")
        } else {
            self.tr
                .f("gui-catalog-rights", &[("list", &e.rights.join(", "))])
        };
        widgets::caption(ui, rights);
        // A source is marked as a whole, above its entries.
        if *origin == Origin::Official {
            let (key, col) = if e.checked {
                ("gui-catalog-checked", color::OK)
            } else {
                ("gui-catalog-unchecked", color::WARN)
            };
            widgets::text(ui, self.tr.t(key), theme::regular(theme::T_CAPTION), col);
        }
        if !installed && let Some(mark) = self.catalog.marks.get(&e.id) {
            let place = match mark {
                None => Place::Hand,
                Some(m) => m.source.clone().map_or(Place::Official, Place::Source),
            };
            let source = self.place_name(&place);
            widgets::caption(ui, self.tr.f("cli-cat-state-from", &[("source", &source)]));
        }
        if let Some(repo) = &e.repo {
            let label = self.tr.t("gui-source-repo");
            if Button::new(&label, Kind::Ghost)
                .icon(icon::ARROW_SQUARE_OUT)
                .show(ui)
                .on_hover_text(repo)
                .clicked()
            {
                ui.ctx().open_url(egui::OpenUrl::new_tab(repo));
            }
        }
    }

    /// The user's own sources: the list, a link to add and "Remove".
    fn sources_section(&mut self, ui: &mut egui::Ui, act: &mut Option<Act>) {
        widgets::text(
            ui,
            self.tr.t("gui-source-title"),
            theme::semibold(theme::T_BODY),
            color::TEXT,
        );
        widgets::caption(ui, self.tr.t("gui-source-sub"));
        ui.add_space(theme::S2);
        for s in &self.catalog.sources {
            ui.horizontal(|ui| {
                let remove = self.tr.t("gui-source-remove");
                if Button::new(&remove, Kind::Ghost)
                    .icon(icon::TRASH)
                    .show(ui)
                    .clicked()
                {
                    *act = Some(Act::Remove(s.link.clone()));
                }
                let text = match &s.name {
                    Some(n) => format!("{}  {}", plain(n), plain(&s.link)),
                    None => plain(&s.link),
                };
                widgets::caption(ui, text);
            });
        }
        ui.add_space(theme::S2);
        let link = self.tr.t("gui-source-link");
        widgets::field(ui, &link, &mut self.catalog.link, "https://…/plugins.json");
        ui.add_space(theme::S2);
        let name = self.tr.t("gui-source-name");
        widgets::field(ui, &name, &mut self.catalog.name, "");
        if let Some(e) = &self.catalog.error {
            ui.add_space(theme::S1);
            widgets::text(
                ui,
                e.clone(),
                theme::regular(theme::T_CAPTION),
                color::DANGER,
            );
        }
        ui.add_space(theme::S2);
        let add = self.tr.t("gui-source-add");
        if Button::new(&add, Kind::Secondary)
            .icon(icon::PLUS)
            .enabled(!self.catalog.link.trim().is_empty())
            .show(ui)
            .clicked()
        {
            *act = Some(Act::Add);
        }
    }
}

/// Whether `e` has `query` in its name, author or description, ignoring case.
fn matches(e: &Entry, query: &str) -> bool {
    let q = phoecord_i18n::fold(query.trim());
    q.is_empty()
        || [&e.name, &e.author, &e.description]
            .iter()
            .any(|s| phoecord_i18n::fold(s).contains(&q))
}

/// The lists have entries, and the search leaves none of them.
fn nothing_found(lists: &[Loaded], query: &str) -> bool {
    let mut entries = lists
        .iter()
        .filter_map(|l| l.index.as_ref().ok())
        .flat_map(|i| &i.plugins)
        .peekable();
    entries.peek().is_some() && !entries.any(|e| matches(e, query))
}

#[cfg(test)]
mod tests {
    use super::*;
    use phoecord_catalog::index::Index;

    fn list(origin: Origin, version: &str) -> Loaded {
        let text = format!(
            r#"{{"schema":1,"plugins":[{{"id":"p1","name":"N","author":"A","description":"D","version":"{version}","download":"https://example.com/p.zip","sha256":"{}","rights":[]}}]}}"#,
            "a".repeat(64)
        );
        Loaded {
            origin,
            index: Ok(Index::parse(&text).unwrap()),
        }
    }

    #[test]
    fn the_search_looks_at_name_author_and_description() {
        let lists = [list(Origin::Official, "1.0.0")];
        let e = &lists[0].index.as_ref().unwrap().plugins[0];
        for q in ["", " n ", "a", "d"] {
            assert!(matches(e, q), "{q:?}");
        }
        assert!(!matches(e, "p1"), "not the id");
        assert!(nothing_found(&lists, "zzz"));
        assert!(!nothing_found(&lists, "n"));
        assert!(!nothing_found(&[], "zzz"), "nothing to search");
    }

    #[test]
    fn updates_are_counted_per_source_and_an_old_answer_is_dropped() {
        let t = tempfile::tempdir().unwrap();
        let dir = t.path().join("p1");
        std::fs::create_dir(&dir).unwrap();
        std::fs::write(
            dir.join("plugin.toml"),
            "id = \"p1\"\nname = \"N\"\nversion = \"1.0.0\"\napi = 1\n",
        )
        .unwrap();
        let link = "https://a.example/p.json";
        Mark {
            version: "1.0.0".into(),
            sha256: "a".repeat(64),
            source: Some(link.into()),
            checked: false,
        }
        .write(&dir)
        .unwrap();
        std::fs::write(dir.join("plugin.wasm"), b"x").unwrap();
        let installed = packages::Store::new(t.path(), &t.path().join("config.toml"));
        std::fs::create_dir(&installed.root).unwrap();
        std::fs::rename(&dir, installed.root.join("p1")).unwrap();
        let installed = installed.list();
        let source = CatalogSource {
            link: link.into(),
            name: None,
        };
        let mine = Origin::Custom(source.clone());
        let mut state = State {
            sources: vec![source],
            ..State::default()
        };
        state.refresh_marks(&installed);
        assert!(state.orphans.is_empty() && state.any_listed());

        // Asked before the source was added.
        state.loaded(vec![list(Origin::Official, "2.0.0")], &installed);
        assert!(matches!(state.load, Load::Idle));

        state.loaded(
            vec![list(Origin::Official, "3.0.0"), list(mine.clone(), "1.1.0")],
            &installed,
        );
        assert_eq!(state.updates.len(), 1);
        assert_eq!(state.updates[0].entry.version, "1.1.0");

        state.sources.clear();
        state.refresh_marks(&installed);
        assert_eq!(state.orphans, [("p1".to_string(), link.to_string())]);
    }
}
