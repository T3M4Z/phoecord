//! The Plugins tab, the one list of every plugin: the installed packages with a switch each, the
//! community's ([`super::catalog`]) and the built-in ones with "Turn on" / "Turn off", filtered
//! by what to show, the source, the tags and the search. Install from a file, a dropped file or
//! an HTTPS link (rights shown first), remove with a confirm.

use crate::app::{App, Dialog, button_row};
use crate::motion::{self, dur};
use crate::packages::{self, Asks};
use crate::theme::{self, color};
use crate::widgets::{self, Button, Kind, Tone};
use eframe::egui::{self, Align2, Id, Rect, Sense, StrokeKind, pos2, vec2};
use egui_phosphor::regular as icon;
use phoecord_catalog::asks as words;
use phoecord_core::Layer;
use phoecord_loader::ui::plugin_marks::{self, Marks};
use std::collections::BTreeSet;

/// What to show, after the client's Plugins page (and Vencord's).
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Show {
    #[default]
    All,
    Favorites,
    On,
    Off,
    New,
    User,
    Api,
}

impl Show {
    const ALL: [(Show, &str); 7] = [
        (Show::All, "phoenix-plugins-filter-all"),
        (Show::Favorites, "phoenix-plugins-filter-favorites"),
        (Show::On, "phoenix-plugins-filter-on"),
        (Show::Off, "phoenix-plugins-filter-off"),
        (Show::New, "phoenix-plugins-filter-new"),
        (Show::User, "phoenix-plugins-filter-user"),
        (Show::Api, "phoenix-plugins-filter-api"),
    ];
}

/// Where a plugin is from: PhoeCord itself, or the community.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Source {
    #[default]
    All,
    BuiltIn,
    Community,
}

impl Source {
    const ALL: [(Source, &str); 3] = [
        (Source::All, "phoenix-plugins-source-all"),
        (Source::BuiltIn, "phoenix-plugins-source-builtin"),
        (Source::Community, "phoenix-plugins-source-community"),
    ];
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Tag {
    Layer(Layer),
    FixesDiscord,
}

/// The tags to filter by. Themes have a tab of their own, so there is no tag for them.
const TAGS: [(Tag, &str); 3] = [
    (Tag::Layer(Layer::Network), "phoenix-plugins-tag-network"),
    (Tag::Layer(Layer::Ui), "phoenix-plugins-tag-ui"),
    (Tag::FixesDiscord, "phoenix-plugins-tag-fixes-discord"),
];

/// The picks of the tab, and what the client's page remembers of the plugins: the starred ones
/// and the new ones. This window only reads it.
#[derive(Default)]
pub struct Filters {
    show: Show,
    source: Source,
    tags: Vec<Tag>,
    favorites: BTreeSet<String>,
    new: BTreeSet<String>,
}

impl Filters {
    fn keeps(&self, r: &Row) -> bool {
        let shown = match self.show {
            Show::All => true,
            Show::Favorites => self.favorites.contains(&r.id),
            Show::On => r.on,
            Show::Off => !r.on,
            Show::New => self.new.contains(&r.id),
            Show::User => r.package,
            Show::Api => r.name.ends_with("API"),
        };
        let from = match self.source {
            Source::All => true,
            Source::BuiltIn => !r.package,
            Source::Community => r.package,
        };
        shown
            && from
            && self.tags.iter().all(|t| match t {
                Tag::Layer(layer) => r.layers.contains(layer),
                Tag::FixesDiscord => phoecord_plugins::FIXES_DISCORD.contains(&r.id.as_str()),
            })
    }

    /// Whether the community's lists have a part in what is picked, and if so whether only their
    /// updates: a list's entry has no tags, star or switch.
    fn community(&self) -> Option<bool> {
        match self.show {
            _ if !self.tags.is_empty() || self.source == Source::BuiltIn => None,
            Show::All => Some(false),
            Show::User => Some(true),
            _ => None,
        }
    }
}

/// A row of a list of plugins.
pub(crate) struct Row {
    id: String,
    name: String,
    desc: String,
    meta: String,
    on: bool,
    /// An installed package: a switch and "Remove". A built-in has "Turn on" / "Turn off".
    package: bool,
    layers: Vec<Layer>,
    problem: Option<String>,
}

impl App {
    pub(crate) fn plugins_tab(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        // A screenshot run starts on the tab without coming to it.
        if matches!(self.catalog.load, super::catalog::Load::Idle) {
            self.open_catalog();
        }
        widgets::h1(ui, self.tr.t("gui-plugins-title"));
        ui.add_space(theme::S1);
        ui.scope(|ui| {
            ui.set_max_width(560.0f32.min(ui.available_width()));
            widgets::muted(ui, self.tr.t("gui-plugins-sub"));
        });
        ui.add_space(theme::S4);
        let from_file = self.tr.t("gui-plugins-from-file");
        let from_link = self.tr.t("gui-plugins-from-link");
        let vencord = self.tr.t("gui-plugins-vencord");
        let export = self.tr.t("gui-plugins-export");
        let import = self.tr.t("gui-plugins-import");
        match button_row(
            ui,
            vec![
                Button::new(&from_file, Kind::Primary)
                    .icon(icon::FILE_ZIP)
                    .busy(self.plugin_busy),
                Button::new(&from_link, Kind::Secondary)
                    .icon(icon::LINK)
                    .enabled(!self.plugin_busy),
                Button::new(&vencord, Kind::Secondary).icon(icon::DOWNLOAD_SIMPLE),
                Button::new(&export, Kind::Secondary).icon(icon::EXPORT),
                Button::new(&import, Kind::Secondary).icon(icon::FILE_ARROW_DOWN),
            ],
        ) {
            Some(0) => {
                if let Some(path) = rfd::FileDialog::new()
                    .set_title(self.tr.t("gui-plugins-pick-title"))
                    .add_filter(
                        self.tr.t("gui-plugins-pick-filter"),
                        &["zip", "js", "toml", "wasm"],
                    )
                    .pick_file()
                {
                    self.stage_path(path);
                }
            }
            Some(1) => self.open_dialog(Dialog::Link {
                url: String::new(),
                error: None,
                busy: false,
            }),
            Some(2) => self.import_from_vencord(&ctx, None),
            Some(3) => self.export_plugin_list(&ctx),
            Some(4) => self.import_plugin_list(&ctx),
            _ => {}
        }
        ui.add_space(theme::S1);
        widgets::caption(
            ui,
            self.tr.t(if self.plugin_busy {
                "plugin-check-first-js"
            } else {
                "gui-plugins-drop-hint"
            }),
        );
        ui.add_space(theme::S4);
        let mut act = self.catalog_controls(ui);
        ui.add_space(theme::S5);

        // Search.
        let hint = format!(
            "{}  {}",
            icon::MAGNIFYING_GLASS,
            self.tr.t("gui-plugins-search")
        );
        let resp = ui.add(
            egui::TextEdit::singleline(&mut self.search)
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
        ui.add_space(theme::S2);
        self.filter_row(ui);
        ui.add_space(theme::S4);

        let q = self.search.trim().to_string();
        let mut packages = self.package_rows(&q);
        packages.retain(|r| self.filters.keeps(r));
        let mut builtin = self.builtin_rows(&q);
        builtin.retain(|r| self.filters.keeps(r));
        let community = self.filters.community();
        let listed = community.map_or(0, |updates| self.catalog.count(&q, updates));

        if !packages.is_empty() {
            self.section_title(ui, &self.tr.t("gui-plugins-yours"), packages.len());
            for (i, r) in packages.iter().enumerate() {
                self.plugin_row(ui, r, i);
            }
            ui.add_space(theme::S4);
        }
        if let Some(updates) = community {
            if !updates || listed > 0 {
                let title = self.tr.t("phoenix-plugins-source-community");
                self.section_title(ui, &title, listed);
            }
            act = self.community_list(ui, &q, updates).or(act);
            ui.add_space(theme::S4);
        }
        if !builtin.is_empty() {
            self.section_title(ui, &self.tr.t("gui-plugins-builtin"), builtin.len());
            for (i, r) in builtin.iter().enumerate() {
                self.plugin_row(ui, r, packages.len() + i);
            }
        }
        if packages.is_empty() && builtin.is_empty() && listed == 0 {
            let none_added =
                self.filters.show == Show::User && self.filters.tags.is_empty() && q.is_empty();
            widgets::muted(
                ui,
                self.tr.t(if none_added {
                    "gui-plugins-none"
                } else {
                    "gui-plugins-no-match"
                }),
            );
        }
        if let Some(act) = act {
            self.catalog_act(&ctx, act);
        }
    }

    /// The starred and the new plugins, as the client's Plugins page keeps them.
    pub(crate) fn read_plugin_marks(&mut self) {
        let Some(data) = self.store.root.parent() else {
            return;
        };
        let marks = Marks::load(&plugin_marks::path(data)).unwrap_or_default();
        let ids = || {
            let packages = self.packages.iter().map(|p| p.id.as_str());
            self.builtin.iter().map(|m| m.id.as_str()).chain(packages)
        };
        // As there: new since the last visit, or with a recent release.
        let mut new: BTreeSet<String> =
            plugin_marks::shipped_recently(ids(), env!("CARGO_PKG_VERSION"));
        if !marks.seen.is_empty() {
            new.extend(
                ids()
                    .filter(|id| !marks.seen.contains(*id))
                    .map(String::from),
            );
        }
        self.filters.favorites = marks.favorites;
        self.filters.new = new;
    }

    /// What to show, the source and the tags, a list each.
    fn filter_row(&mut self, ui: &mut egui::Ui) {
        let tr = &self.tr;
        let filters = &mut self.filters;
        // From the top: centred in the row, each box sat lower than the one before it.
        ui.horizontal_top(|ui| {
            let name = |key: &str| tr.t(key);
            let show = Show::ALL.iter().find(|(s, _)| *s == filters.show);
            egui::ComboBox::from_id_salt("plugins-show")
                .selected_text(show.map_or_else(String::new, |(_, k)| name(k)))
                .width(180.0)
                .show_ui(ui, |ui| {
                    for (value, key) in Show::ALL {
                        ui.selectable_value(&mut filters.show, value, name(key));
                    }
                });
            let source = Source::ALL.iter().find(|(s, _)| *s == filters.source);
            egui::ComboBox::from_id_salt("plugins-source")
                .selected_text(source.map_or_else(String::new, |(_, k)| name(k)))
                .width(180.0)
                .show_ui(ui, |ui| {
                    for (value, key) in Source::ALL {
                        ui.selectable_value(&mut filters.source, value, name(key));
                    }
                });
            let every = name("phoenix-plugins-tag-all");
            let picked: Vec<String> = TAGS
                .iter()
                .filter(|(t, _)| filters.tags.contains(t))
                .map(|(_, k)| name(k))
                .collect();
            egui::ComboBox::from_id_salt("plugins-tags")
                .selected_text(if picked.is_empty() {
                    every.clone()
                } else {
                    picked.join(", ")
                })
                .width(220.0)
                // Several are picked one after another.
                .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                .show_ui(ui, |ui| {
                    if ui
                        .selectable_label(filters.tags.is_empty(), every)
                        .clicked()
                    {
                        filters.tags.clear();
                    }
                    for (tag, key) in TAGS {
                        let on = filters.tags.contains(&tag);
                        if ui.selectable_label(on, name(key)).clicked() {
                            if on {
                                filters.tags.retain(|t| *t != tag);
                            } else {
                                filters.tags.push(tag);
                            }
                        }
                    }
                });
        });
    }

    /// The installed packages that `query` finds.
    pub(crate) fn package_rows(&self, query: &str) -> Vec<Row> {
        self.packages
            .iter()
            .map(|p| match &p.manifest {
                Some(m) => Row {
                    id: p.id.clone(),
                    name: m.manifest.name.clone(),
                    desc: m.manifest.description.clone(),
                    meta: {
                        let by = self.by_line(&m.manifest.version, &m.manifest.authors);
                        if self.catalog.orphans.iter().any(|(id, _)| *id == p.id) {
                            format!("{by} · {}", self.tr.t("gui-source-orphan-short"))
                        } else {
                            by
                        }
                    },
                    on: self.config.is_enabled(&p.id),
                    package: true,
                    layers: m.manifest.layers.clone(),
                    problem: None,
                },
                None => Row {
                    id: p.id.clone(),
                    name: p.id.clone(),
                    desc: String::new(),
                    meta: String::new(),
                    on: false,
                    package: true,
                    layers: Vec::new(),
                    problem: p.problem.clone(),
                },
            })
            .filter(|r| r.matches(query))
            .collect()
    }

    /// The built-in plugins that `query` finds.
    fn builtin_rows(&self, query: &str) -> Vec<Row> {
        self.builtin
            .iter()
            .map(|m| Row {
                id: m.id.clone(),
                name: m.name.clone(),
                desc: self.tr.plugin_desc(&m.id, &m.description),
                // The section title already says "Built in".
                meta: String::new(),
                on: self.config.is_enabled(&m.id),
                package: false,
                layers: m.layers.clone(),
                problem: None,
            })
            .filter(|r| r.matches(query))
            .collect()
    }

    pub(crate) fn by_line(&self, version: &str, authors: &[String]) -> String {
        if authors.is_empty() {
            self.tr
                .f("gui-plugins-meta-version", &[("version", version)])
        } else {
            self.tr.f(
                "gui-plugins-meta",
                &[("version", version), ("authors", &authors.join(", "))],
            )
        }
    }

    pub(crate) fn section_title(&self, ui: &mut egui::Ui, title: &str, count: usize) {
        ui.horizontal(|ui| {
            widgets::title(ui, title);
            widgets::text(
                ui,
                count.to_string(),
                theme::regular(theme::T_TITLE),
                color::FAINT,
            );
        });
        ui.add_space(theme::S2);
    }

    /// A plugin row. It grows in when it first appears and collapses before its package is
    /// removed.
    /// One plugin. `i` is its place in the tab, for the staggered entrance when the tab opens.
    pub(crate) fn plugin_row(&mut self, ui: &mut egui::Ui, r: &Row, i: usize) {
        let ctx = ui.ctx().clone();
        let id = Id::new(("plugin-row", r.package, &r.id));
        let leaving = self.leaving.contains(&r.id) && r.package;
        let t = motion::presence(&ctx, id.with("in"), !leaving, dur::ROW, dur::EXIT);
        if leaving && t <= 0.001 {
            return;
        }
        let full_h = 64.0;
        let h = (full_h + theme::S2) * t;
        let w = ui.available_width();
        let (slot, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
        // Rows come in one after another when the tab opens (the first eight; the rest with
        // the eighth), rising a little; leaving rows collapse as before.
        let s = motion::stagger_in(&ctx, Id::new(crate::app::TAB_AGE), i);
        let rise = 6.0 * (1.0 - t) + 8.0 * (1.0 - s);
        let rect = Rect::from_min_size(slot.min + vec2(0.0, rise), vec2(w, full_h));
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).id_salt(id));
        child.set_clip_rect(slot.intersect(ui.clip_rect()));
        child.set_opacity(t * s);
        let ui = &mut child;
        let hover = ui.rect_contains_pointer(rect);
        let hv = motion::tween(
            &ctx,
            id.with("h"),
            hover as u8 as f32,
            dur::HOVER,
            motion::out_cubic,
        );
        ui.painter().rect(
            rect,
            theme::radius(theme::R_TILE),
            theme::lerp_color(color::SURFACE, color::RAISED, hv * 0.55),
            theme::stroke(1.0, theme::lerp_color(color::LINE, color::LINE_STRONG, hv)),
            StrokeKind::Inside,
        );
        let inner = rect.shrink2(vec2(16.0, 12.0));
        // Right side: a built-in's button, or a package's switch and remove button.
        let sw = Rect::from_min_size(
            pos2(inner.right() - 40.0, inner.center().y - 12.0),
            vec2(40.0, 24.0),
        );
        let mut text_right = sw.left() - theme::S4;
        if !r.package {
            let area = Rect::from_min_max(pos2(inner.right() - 140.0, inner.top()), inner.max);
            let mut c = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(area)
                    .layout(egui::Layout::right_to_left(egui::Align::Center)),
            );
            let (key, kind) = match r.on {
                true => ("gui-turn-off", Kind::Secondary),
                false => ("gui-turn-on", Kind::Primary),
            };
            let label = self.tr.t(key);
            let button = Button::new(&label, kind).show(&mut c);
            if button.clicked() {
                self.toggle(&ctx, &r.id, !r.on);
            }
            text_right = button.rect.left() - theme::S3;
        } else if r.problem.is_none() {
            let mut c = ui.new_child(egui::UiBuilder::new().max_rect(sw));
            if widgets::switch(&mut c, r.on, &r.name).clicked() {
                self.toggle(&ctx, &r.id, !r.on);
            }
        } else {
            text_right = inner.right();
        }
        if r.package {
            let b = Rect::from_min_size(
                pos2(text_right - 32.0, inner.center().y - 16.0),
                vec2(32.0, 32.0),
            );
            let mut c = ui.new_child(egui::UiBuilder::new().max_rect(b));
            let label = self.tr.f("gui-plugins-remove-label", &[("name", &r.name)]);
            if widgets::icon_button(&mut c, icon::TRASH, &label, true).clicked() {
                self.open_dialog(Dialog::RemovePlugin {
                    id: r.id.clone(),
                    name: r.name.clone(),
                });
            }
            text_right = b.left() - theme::S2;
        }
        // Left side: name and meta on one line, description below (one line, cut with an
        // ellipsis; the full text is in the tooltip).
        let p = ui.painter();
        let name_g = p.layout_no_wrap(r.name.clone(), theme::semibold(theme::T_BODY), color::TEXT);
        let name_w = name_g.size().x;
        let kind = if r.package {
            icon::GLOBE
        } else {
            icon::PUZZLE_PIECE
        };
        p.text(
            inner.left_top() + vec2(0.0, 1.0),
            Align2::LEFT_TOP,
            kind,
            theme::icon(15.0),
            color::MUTED,
        );
        p.galley(inner.left_top() + vec2(ICON_W, 0.0), name_g, color::TEXT);
        let mut x = inner.left() + ICON_W + name_w + theme::S2;
        if r.problem.is_some() {
            let mut c = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(
                pos2(x, inner.top() - 2.0),
                vec2(200.0, 22.0),
            )));
            widgets::pill(
                &mut c,
                id.with("bad"),
                &self.tr.t("gui-plugins-broken"),
                Tone::Warn,
            );
        } else if !r.meta.is_empty() {
            let meta = elide(
                ui,
                &r.meta,
                theme::regular(theme::T_CAPTION),
                text_right - x,
            );
            ui.painter().text(
                pos2(x, inner.top() + 1.5),
                Align2::LEFT_TOP,
                meta,
                theme::regular(theme::T_CAPTION),
                color::FAINT,
            );
            x = 0.0;
        }
        let _ = x;
        let desc = r.problem.clone().unwrap_or_else(|| r.desc.clone());
        let shown = elide(
            ui,
            &desc,
            theme::regular(theme::T_CAPTION),
            text_right - inner.left(),
        );
        let truncated = shown != desc;
        ui.painter().text(
            pos2(inner.left(), inner.bottom()),
            Align2::LEFT_BOTTOM,
            shown,
            theme::regular(theme::T_CAPTION),
            color::MUTED,
        );
        if truncated {
            let area = Rect::from_x_y_ranges(inner.left()..=text_right, inner.y_range());
            ui.interact(area, id.with("tip"), Sense::hover())
                .on_hover_text(desc);
        }
    }

    fn toggle(&mut self, ctx: &egui::Context, id: &str, on: bool) {
        match self.store.set_enabled(id, on) {
            Ok(()) => {
                self.reload_plugins();
                if on && self.gateway.contains(id) {
                    let t = self.tr.t("gui-toast-gateway");
                    self.toast(ctx, t, Tone::Neutral);
                }
            }
            Err(e) => {
                let t = self.package_error(&e);
                self.toast(ctx, t, Tone::Danger);
            }
        }
    }

    // -----------------------------------------------------------------------------------------
    // Dialogs
    // -----------------------------------------------------------------------------------------

    /// Draw the open dialog; false when it should close.
    pub(crate) fn dialog_body(&mut self, ui: &mut egui::Ui, d: &mut Dialog) -> bool {
        let ctx = ui.ctx().clone();
        match d {
            Dialog::Plugin(c) => {
                let m = &c.manifest.manifest;
                let name = words::plain(&m.name);
                widgets::title(
                    ui,
                    self.tr.f("gui-confirm-plugin-title", &[("name", &name)]),
                );
                let authors: Vec<String> = m.authors.iter().map(|a| words::plain(a)).collect();
                widgets::caption(ui, self.by_line(&words::plain(&m.version), &authors));
                if let Some(old) = &c.replaces {
                    widgets::caption(
                        ui,
                        self.tr
                            .f("gui-confirm-plugin-replaces", &[("version", old)]),
                    );
                }
                if !m.description.is_empty() {
                    ui.add_space(theme::S2);
                    widgets::body(ui, words::plain(&m.description));
                }
                self.origin_view(ui, c, &name);
                ui.add_space(theme::S4);
                self.asks_view(ui, &c.asks);
                ui.add_space(theme::S3);
                widgets::caption(ui, self.tr.t("gui-confirm-plugin-trust"));
                ui.add_space(theme::S4);
                let install = self.tr.t("gui-confirm-install");
                let cancel = self.tr.t("gui-cancel");
                match button_row(
                    ui,
                    vec![
                        Button::new(&install, Kind::Primary).icon(icon::DOWNLOAD_SIMPLE),
                        Button::new(&cancel, Kind::Ghost),
                    ],
                ) {
                    Some(0) => {
                        let (store, c) = (self.store.clone(), (**c).clone());
                        self.plugin_busy = true;
                        self.backend.plugin_job("install-plugin", move || {
                            packages::Msg::Installed(store.commit(&c))
                        });
                        false
                    }
                    Some(1) => {
                        self.store.discard(c);
                        false
                    }
                    _ => true,
                }
            }
            Dialog::Link { url, error, busy } => {
                widgets::title(ui, self.tr.t("gui-link-title"));
                widgets::caption(ui, self.tr.t("gui-link-sub"));
                ui.add_space(theme::S4);
                let resp = widgets::field(
                    ui,
                    &self.tr.t("gui-link-label"),
                    url,
                    "https://…/plugin.zip",
                );
                if !*busy && ui.memory(|m| m.focused().is_none()) {
                    resp.request_focus();
                }
                if let Some(e) = error {
                    ui.add_space(theme::S1);
                    widgets::text(
                        ui,
                        e.clone(),
                        theme::regular(theme::T_CAPTION),
                        color::DANGER,
                    );
                }
                ui.add_space(theme::S4);
                let go = self.tr.t("gui-link-download");
                let cancel = self.tr.t("gui-cancel");
                let enter = resp.lost_focus() && ctx.input(|i| i.key_pressed(egui::Key::Enter));
                let hit = button_row(
                    ui,
                    vec![
                        Button::new(&go, Kind::Primary)
                            .icon(icon::DOWNLOAD_SIMPLE)
                            .busy(*busy),
                        Button::new(&cancel, Kind::Ghost),
                    ],
                );
                if (hit == Some(0) || enter) && !*busy {
                    if packages::is_https(url) {
                        *busy = true;
                        *error = None;
                        let u = url.clone();
                        self.stage_url(u);
                    } else {
                        *error = Some(self.tr.t("gui-pkg-err-https"));
                    }
                }
                if *busy {
                    ui.add_space(theme::S2);
                    widgets::caption(ui, self.tr.t("plugin-check-first-js"));
                }
                // A staged package replaces this dialog with the confirm one.
                hit != Some(1)
            }
            Dialog::RemovePlugin { id, name } => {
                widgets::title(ui, self.tr.f("gui-remove-title", &[("name", name)]));
                ui.add_space(theme::S2);
                widgets::muted(ui, self.tr.t("gui-remove-body"));
                ui.add_space(theme::S5);
                let rm = self.tr.t("gui-remove");
                let cancel = self.tr.t("gui-cancel");
                match button_row(
                    ui,
                    vec![
                        Button::new(&rm, Kind::Primary).icon(icon::TRASH),
                        Button::new(&cancel, Kind::Ghost),
                    ],
                ) {
                    Some(0) => {
                        self.leaving.insert(id.clone());
                        let (store, id) = (self.store.clone(), id.clone());
                        self.backend.plugin_job("remove-plugin", move || {
                            // Let the row collapse first.
                            std::thread::sleep(std::time::Duration::from_millis(160));
                            packages::Msg::Removed(store.remove(&id))
                        });
                        false
                    }
                    Some(1) => false,
                    _ => true,
                }
            }
            Dialog::Uninstall => {
                widgets::title(ui, self.tr.t("gui-uninstall-title"));
                ui.add_space(theme::S2);
                widgets::muted(ui, self.tr.t("gui-uninstall-body"));
                if let Some(key) = crate::tabs::install::app_stays_key() {
                    ui.add_space(theme::S2);
                    widgets::muted(ui, self.tr.t(key));
                }
                ui.add_space(theme::S5);
                let un = self.tr.t("gui-uninstall");
                let cancel = self.tr.t("gui-cancel");
                match button_row(
                    ui,
                    vec![
                        Button::new(&un, Kind::Primary).icon(icon::TRASH),
                        Button::new(&cancel, Kind::Ghost),
                    ],
                ) {
                    Some(0) => {
                        self.confirm_uninstall();
                        false
                    }
                    Some(1) => false,
                    _ => true,
                }
            }
            Dialog::AndroidReplace => self.android_replace_dialog(ui),
            Dialog::FlowInstall => self.flow_install_dialog(ui),
            Dialog::ResetTheme => self.reset_theme_dialog(ui),
            Dialog::ThemeLink(state) => self.theme_link_dialog(ui, state),
            Dialog::DeleteTheme { id, name } => self.delete_theme_dialog(ui, id, name),
            Dialog::VencordDone(_) | Dialog::VencordNone => self.vencord_dialog(ui, d),
            Dialog::PluginList { plan, lines } => {
                let (plan, lines) = (plan.clone(), lines.clone());
                self.plugin_list_dialog(ui, &plan, &lines)
            }
            Dialog::StartFailed(f) => {
                widgets::title(ui, self.tr.t("gui-start-failed-title"));
                ui.add_space(theme::S2);
                if f.said.is_empty() {
                    widgets::muted(ui, self.tr.t("gui-start-failed-silent"));
                } else {
                    widgets::muted(ui, self.tr.t("gui-start-failed-body"));
                    ui.add_space(theme::S2);
                    widgets::text(
                        ui,
                        f.said.clone(),
                        egui::FontId::monospace(theme::T_CAPTION),
                        color::DANGER,
                    );
                }
                if let Some(log) = &f.log {
                    ui.add_space(theme::S2);
                    widgets::caption(
                        ui,
                        self.tr.f(
                            "gui-start-failed-log",
                            &[("path", &log.display().to_string())],
                        ),
                    );
                }
                ui.add_space(theme::S5);
                let open = self.tr.t("gui-open-log");
                let close = self.tr.t("gui-close");
                let mut buttons = Vec::new();
                if f.log.is_some() {
                    buttons.push(Button::new(&open, Kind::Ghost).icon(icon::FILE_TEXT));
                }
                buttons.push(Button::new(&close, Kind::Primary));
                let hit = button_row(ui, buttons);
                match (hit, &f.log) {
                    (Some(0), Some(log)) => {
                        if let Err(e) = crate::backend::open_path(log) {
                            let t = self.tr.f("gui-open-failed", &[("why", &format!("{e:#}"))]);
                            self.toast(ui.ctx(), t, Tone::Danger);
                        }
                        true
                    }
                    (Some(_), _) => false,
                    (None, _) => true,
                }
            }
        }
    }

    /// Where a staged package is from, whether the team read it, and what is new in it.
    fn origin_view(&self, ui: &mut egui::Ui, c: &packages::Candidate, name: &str) {
        let caption = |ui: &mut egui::Ui, text: String, col: egui::Color32| {
            widgets::text(ui, text, theme::regular(theme::T_CAPTION), col);
        };
        if let Some((from, to)) = phoecord_catalog::sources::moves(&self.store, c) {
            let (from, to) = (self.place_name(&from), self.place_name(&to));
            let text = self.tr.f(
                "gui-source-moved",
                &[("name", name), ("from", &from), ("to", &to)],
            );
            caption(ui, text, color::WARN);
        }
        // A file or a link has no mark: the line under the asks covers it.
        if let Some(mark) = &c.from_catalog {
            ui.add_space(theme::S2);
            if let Some(link) = &mark.source {
                let source = self.place_name(&packages::Place::Source(link.clone()));
                let text = self.tr.f("gui-source-from", &[("source", &source)]);
                caption(ui, text, color::MUTED);
            }
            if mark.checked {
                caption(ui, self.tr.t("gui-catalog-checked"), color::OK);
            } else {
                if mark.source.is_none() {
                    caption(ui, self.tr.t("gui-catalog-unchecked"), color::WARN);
                }
                caption(ui, self.tr.t("gui-catalog-warning"), color::WARN);
            }
        }
        let new = self.store.new_in_update(c);
        if new.is_empty() {
            return;
        }
        ui.add_space(theme::S3);
        widgets::text(
            ui,
            self.tr.t("gui-source-new"),
            theme::semibold(theme::T_CAPTION + 0.5),
            color::TEXT,
        );
        ui.add_space(theme::S1);
        if new.unchecked {
            let text = self.tr.t("gui-source-new-unchecked");
            self.ask_line(ui, icon::WARNING, &text, color::WARN);
        }
        for e in &new.asks.events {
            let text = words::event_text(e, |k| self.tr.t(k));
            self.ask_line(ui, icon::EYE, &text, color::WARN);
        }
        for r in &new.asks.rights {
            let text = self
                .tr_opt(&words::right_key(r))
                .unwrap_or_else(|| r.clone());
            self.ask_line(ui, icon::WARNING, &text, color::WARN);
        }
        for h in &new.asks.fetch {
            self.ask_line(ui, icon::GLOBE, &words::plain(h), color::WARN);
        }
        for h in &new.asks.hide {
            let text = self.hide_text(h);
            self.ask_line(ui, icon::WARNING, &text, color::WARN);
        }
    }

    /// What a plugin will see and may do, in plain words.
    fn asks_view(&self, ui: &mut egui::Ui, asks: &Asks) {
        widgets::text(
            ui,
            self.tr.t("gui-asks-sees"),
            theme::semibold(theme::T_CAPTION + 0.5),
            color::TEXT,
        );
        ui.add_space(theme::S1);
        if asks.events.is_empty() {
            self.ask_line(
                ui,
                icon::INFO,
                &self.tr.t("gui-asks-sees-nothing"),
                color::MUTED,
            );
        }
        for e in &asks.events {
            let text = words::event_text(e, |k| self.tr.t(k));
            self.ask_line(ui, icon::EYE, &text, color::MUTED);
        }
        ui.add_space(theme::S3);
        widgets::text(
            ui,
            self.tr.t("gui-asks-can"),
            theme::semibold(theme::T_CAPTION + 0.5),
            color::TEXT,
        );
        ui.add_space(theme::S1);
        if asks.rights.is_empty() && asks.hide.is_empty() {
            self.ask_line(
                ui,
                icon::SHIELD_CHECK,
                &self.tr.t("gui-asks-can-nothing"),
                color::OK,
            );
        }
        for r in &asks.rights {
            let text = self
                .tr_opt(&words::right_key(r))
                .unwrap_or_else(|| r.clone());
            let strong = words::is_strong(r);
            self.ask_line(
                ui,
                if strong { icon::WARNING } else { icon::CHECK },
                &text,
                if strong { color::WARN } else { color::MUTED },
            );
        }
        for h in &asks.hide {
            let text = self.hide_text(h);
            self.ask_line(ui, icon::CHECK, &text, color::MUTED);
        }
        if !asks.fetch.is_empty() {
            ui.add_space(theme::S3);
            widgets::text(
                ui,
                self.tr.t("gui-asks-connects"),
                theme::semibold(theme::T_CAPTION + 0.5),
                color::TEXT,
            );
            ui.add_space(theme::S1);
            for h in &asks.fetch {
                self.ask_line(ui, icon::GLOBE, h, color::MUTED);
            }
        }
    }

    fn ask_line(&self, ui: &mut egui::Ui, glyph: &str, text: &str, col: egui::Color32) {
        ui.horizontal_top(|ui| {
            ui.label(
                egui::RichText::new(glyph)
                    .font(theme::icon(15.0))
                    .color(col),
            );
            ui.add_space(2.0);
            widgets::text(
                ui,
                text,
                theme::regular(theme::T_CAPTION + 0.5),
                if col == color::MUTED {
                    color::TEXT
                } else {
                    col
                },
            );
        });
    }

    /// The words for a part a package hides.
    fn hide_text(&self, part: &str) -> String {
        let name = words::plain(part);
        self.tr.f(&words::hide_key(part), &[("name", &name)])
    }

    fn tr_opt(&self, key: &str) -> Option<String> {
        self.tr.try_t(key)
    }
}

impl Row {
    /// Whether `query` is in the name, the id or the description, ignoring case.
    fn matches(&self, query: &str) -> bool {
        let q = phoecord_i18n::fold(query.trim());
        q.is_empty()
            || phoecord_i18n::fold(&self.name).contains(&q)
            || self.id.contains(&q)
            || phoecord_i18n::fold(&self.desc).contains(&q)
    }
}

/// The room of the icon before a plugin's name.
const ICON_W: f32 = 22.0;

/// `s` cut to fit `width`, with an ellipsis.
fn elide(ui: &egui::Ui, s: &str, font: egui::FontId, width: f32) -> String {
    elide_text(ui.painter(), s, font, width)
}

/// [`elide`] with a painter (the sidebar's labels).
pub(crate) fn elide_text(p: &egui::Painter, s: &str, font: egui::FontId, width: f32) -> String {
    let fits = |t: &str| {
        p.layout_no_wrap(t.to_string(), font.clone(), color::TEXT)
            .size()
            .x
            <= width
    };
    if fits(s) {
        return s.to_string();
    }
    let chars: Vec<char> = s.chars().collect();
    let (mut lo, mut hi) = (0, chars.len());
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        let t: String = chars[..mid].iter().collect::<String>() + "…";
        if fits(&t) {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    chars[..lo]
        .iter()
        .collect::<String>()
        .trim_end()
        .to_string()
        + "…"
}
