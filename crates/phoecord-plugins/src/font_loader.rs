//! FontLoader: loads Google Fonts into Phoenix's font slots (Equicord: FontLoader).
//!
//! Ported from Equicord `src/equicordplugins/fontLoader/index.tsx` (GPL-3.0-or-later,
//! Copyright (c) 2025 Vendicated and contributors; author vmohammad).

use phoecord_core::{
    ButtonTone, CloseReason, Event, EventKind, FontFile, FontPack, FontUpdate, Host, Layer,
    Manifest, MenuEntry, MenuKind, Modal, ModalButton, ModalItem, Plugin, UiEvent, Val, Verdict,
};
use std::collections::HashSet;
use std::sync::{Mutex, MutexGuard};

pub const PLUGIN_ID: &str = "font_loader";
pub const WEIGHTS: &str = "300;400;500;600;700";
pub const MAX_RESULTS: usize = 12;

const MAX_FONT_FILES: usize = 16;
const MAX_SLUG_LEN: usize = 96;
const MAX_FILENAME_STEM_LEN: usize = 100;
const SLUG_SUFFIX: &str = "-reg-v1";
const MAX_STATUS_TEXT: usize = 500;
const SEARCH_URL: &str =
    "https://fonts.google.com/$rpc/fonts.fe.catalog.actions.metadata.MetadataService/FontSearch";
const CSS2_BASE: &str = "https://fonts.googleapis.com/css2?family=";
const GSTATIC_PREFIX: &str = "https://fonts.gstatic.com/";
const CSS2_USER_AGENT: &str = "PhoeCord-FontLoader/1";
pub(crate) const SETTING_SELECTED: &str = "selectedFont";
pub(crate) const SETTING_MONO: &str = "monoFont";
pub(crate) const SETTING_APPLY_CODE: &str = "applyOnCodeBlocks";
const PAGE_ENTRY: &str = "page";
const PAGE_LABEL: &str = "menu-page";
const WINDOW: &str = "font_loader";
const FIELD_QUERY: &str = "query";
const ACTION_TARGET: &str = "target";
const ACTION_TARGET_UI: &str = "target:0";
const ACTION_TARGET_CODE: &str = "target:1";
const ACTION_SEARCH: &str = "search";
const ACTION_APPLY_EXACT: &str = "apply_exact";
const ACTION_TOGGLE_CODE: &str = "toggle_code";
const ACTION_RESET_UI: &str = "reset_ui";
const ACTION_RESET_CODE: &str = "reset_code";
const ACTION_RESET_ALL: &str = "reset_all";
const ACTION_PICK_PREFIX: &str = "pick:";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FontResult {
    pub family: String,
    pub display_name: String,
    pub authors: Vec<String>,
    pub category: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Css2Error {
    Empty,
    OnlyWoff2,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Target {
    #[default]
    Ui,
    Code,
}

#[derive(Default)]
struct WindowState {
    selected: String,
    mono: String,
    apply_code: bool,
    target: Target,
    target_open: bool,
    typed: Option<String>,
    results: Vec<FontResult>,
    status: Option<String>,
    alert: Option<String>,
}

enum ResetKind {
    Ui,
    Code,
    All,
}

/// The last applied settings beside the toggle number it was applied under.
type ReadyTuple = ((String, String, bool), u64);

pub struct FontLoader {
    manifest: Manifest,
    ready_state: Mutex<Option<ReadyTuple>>,
    ui: Mutex<WindowState>,
    /// Bumped on every reset: a download started before a disable must not apply after it.
    generation: Mutex<u64>,
}

impl FontLoader {
    pub fn new() -> FontLoader {
        let mut m = Manifest::new(
            PLUGIN_ID,
            "FontLoader",
            env!("CARGO_PKG_VERSION"),
            "Loads fonts from Google Fonts into Phoenix. Switching it on again brings the font back on the next Discord connection; until then it is the theme default.",
        );
        m.authors = vec!["vmohammad".into(), "geetcr4ck".into()];
        m.vencord = None;
        m.layers = vec![Layer::Network, Layer::Ui];
        m.fetch = vec![
            "fonts.google.com".into(),
            "fonts.googleapis.com".into(),
            "fonts.gstatic.com".into(),
        ];
        m.menu = vec![MenuEntry::new(PAGE_ENTRY, PAGE_LABEL).in_menu(MenuKind::SettingsPage)];
        FontLoader {
            manifest: m,
            ready_state: Mutex::new(None),
            ui: Mutex::new(WindowState::default()),
            generation: Mutex::new(0),
        }
    }
    fn lock_ready(&self) -> MutexGuard<'_, Option<ReadyTuple>> {
        self.ready_state
            .lock()
            .unwrap_or_else(|err| err.into_inner())
    }

    fn lock_ui(&self) -> MutexGuard<'_, WindowState> {
        self.ui.lock().unwrap_or_else(|err| err.into_inner())
    }

    fn sync_ready(&self, host: &dyn Host, selected: &str, mono: &str, apply_code: bool) {
        let tuple = (
            selected.trim().to_string(),
            mono.trim().to_string(),
            apply_code,
        );
        let (main, mono_role) = effective_roles(&tuple.0, &tuple.1, tuple.2);
        *self.lock_ready() =
            (main.is_some() || mono_role.is_some()).then(|| (tuple, host.font_plugin_toggle().0));
    }

    fn draw(&self, host: &dyn Host) -> Modal {
        let st = self.lock_ui();
        let default_label = host.t("font_loader-value-default", &[]);
        let ui_font = if st.selected.is_empty() {
            default_label.as_str()
        } else {
            st.selected.as_str()
        };
        let code_font = if st.mono.is_empty() {
            if st.apply_code && !st.selected.is_empty() {
                st.selected.as_str()
            } else {
                default_label.as_str()
            }
        } else {
            st.mono.as_str()
        };
        let code_state = host.t(
            if st.apply_code {
                "font_loader-value-on"
            } else {
                "font_loader-value-off"
            },
            &[],
        );
        let ui_opt = host.t("font_loader-target-ui", &[]);
        let code_opt = host.t("font_loader-target-code", &[]);
        let picked_index = match st.target {
            Target::Ui => 0,
            Target::Code => 1,
        };
        let picked_label = if picked_index == 0 {
            ui_opt.as_str()
        } else {
            code_opt.as_str()
        };

        let mut modal = Modal::new(WINDOW, host.t("font_loader-window-title", &[]))
            .keep_typed_on_redraw()
            .with(ModalItem::Muted(host.t(
                "font_loader-active-ui",
                &[("font", &clip_text(ui_font, MAX_STATUS_TEXT))],
            )))
            .with(ModalItem::Muted(host.t(
                "font_loader-active-code",
                &[("font", &clip_text(code_font, MAX_STATUS_TEXT))],
            )))
            .with(ModalItem::Muted(host.t(
                "font_loader-code-blocks-state",
                &[("state", &code_state)],
            )))
            .with(ModalItem::Choice {
                action: ACTION_TARGET.into(),
                label: host.t("font_loader-target-label", &[("target", picked_label)]),
                open: st.target_open,
                options: vec![ui_opt, code_opt],
                picked: Some(picked_index),
            })
            .with(ModalItem::Field {
                id: FIELD_QUERY.into(),
                label: host.t("font_loader-query-field", &[]),
            });

        if let Some(alert) = &st.alert {
            modal = modal.with(ModalItem::Alert(clip_text(alert, MAX_STATUS_TEXT)));
        }
        if let Some(status) = &st.status {
            modal = modal.with(ModalItem::Muted(clip_text(status, MAX_STATUS_TEXT)));
        }

        modal = modal
            .with(ModalItem::Muted(host.t("font_loader-privacy-note", &[])))
            .button(
                ModalButton::new(ACTION_SEARCH, host.t("font_loader-btn-search", &[]))
                    .tone(ButtonTone::Primary)
                    .keep_open(),
            )
            .button(
                ModalButton::new(
                    ACTION_APPLY_EXACT,
                    host.t("font_loader-btn-apply-exact", &[]),
                )
                .keep_open(),
            )
            .button(
                ModalButton::new(
                    ACTION_TOGGLE_CODE,
                    host.t("font_loader-btn-toggle-code", &[]),
                )
                .keep_open(),
            )
            .button(
                ModalButton::new(ACTION_RESET_UI, host.t("font_loader-btn-reset-ui", &[]))
                    .keep_open(),
            )
            .button(
                ModalButton::new(ACTION_RESET_CODE, host.t("font_loader-btn-reset-code", &[]))
                    .keep_open(),
            )
            .button(
                ModalButton::new(ACTION_RESET_ALL, host.t("font_loader-btn-reset-all", &[]))
                    .tone(ButtonTone::Danger)
                    .keep_open(),
            );

        for (i, entry) in st.results.iter().take(MAX_RESULTS).enumerate() {
            let detail = if entry.authors.is_empty() {
                String::new()
            } else {
                let authors = entry.authors.join(", ");
                clip_text(
                    &host.t("font_loader-by-authors", &[("authors", &authors)]),
                    MAX_STATUS_TEXT,
                )
            };
            let tag = entry.category.map_or_else(String::new, |id| {
                host.t("font_loader-category-id", &[("id", &id.to_string())])
            });
            modal = modal.with_side(ModalItem::Row {
                action: format!("{ACTION_PICK_PREFIX}{i}"),
                title: clip_text(&entry.display_name, MAX_STATUS_TEXT),
                detail,
                tag,
            });
        }
        modal
    }

    fn show(&self, host: &mut dyn Host) {
        let modal = self.draw(host);
        if let Err(err) = host.open_modal(modal) {
            host.log(&format!("FontLoader: failed to open modal: {err}"));
        }
    }

    fn open_page(&self, host: &mut dyn Host) {
        let selected = setting_str(host, SETTING_SELECTED).trim().to_string();
        let mono = setting_str(host, SETTING_MONO).trim().to_string();
        let apply_code = host
            .setting(SETTING_APPLY_CODE)
            .and_then(|val| val.as_bool())
            .unwrap_or(false);
        {
            let mut st = self.lock_ui();
            st.selected = selected;
            st.mono = mono;
            st.apply_code = apply_code;
            st.target_open = false;
            st.typed = None;
            st.status = None;
            st.alert = None;
        }
        self.show(host);
    }

    fn handle_search(&self, host: &mut dyn Host) {
        // Keep `typed` in the window state: the field still shows the query, and
        // Apply Exact after Search applies it instead of finding the field empty.
        let query = self.lock_ui().typed.clone();
        let Some(query) = query else {
            let mut st = self.lock_ui();
            st.alert = Some(host.t("font_loader-err-empty-query", &[]));
            st.status = None;
            return;
        };
        match search_fonts(host, &query) {
            Ok(results) => {
                let count = results.len().to_string();
                let mut st = self.lock_ui();
                st.alert = None;
                st.status = Some(if results.is_empty() {
                    host.t("font_loader-status-no-results", &[("query", &query)])
                } else {
                    host.t("font_loader-status-found", &[("count", &count)])
                });
                st.results = results;
            }
            Err(err) => {
                let mut st = self.lock_ui();
                st.status = None;
                st.alert = Some(host.t(
                    "font_loader-err-search",
                    &[("error", &clip_text(&err, MAX_STATUS_TEXT))],
                ));
            }
        }
    }

    fn missing_cache_alert(&self, host: &dyn Host, missing: &[String]) {
        let families = missing.join(", ");
        let mut st = self.lock_ui();
        st.status = None;
        st.alert = Some(host.t(
            "font_loader-err-missing-cached",
            &[("families", &clip_text(&families, MAX_STATUS_TEXT))],
        ));
    }

    fn apply_family(&self, host: &mut dyn Host, family: &str, target: Target) {
        let family = family.trim().to_string();
        if family.is_empty() {
            let mut st = self.lock_ui();
            st.alert = Some(host.t("font_loader-err-empty-query", &[]));
            st.status = None;
            return;
        }
        let generation = *self.lock_generation();
        let (selected, mono, apply_code) = {
            let st = self.lock_ui();
            let (selected, mono) = match target {
                Target::Ui => (family.clone(), st.mono.clone()),
                Target::Code => (st.selected.clone(), family.clone()),
            };
            (selected, mono, st.apply_code)
        };
        let (main_name, mono_name) = effective_roles(&selected, &mono, apply_code);
        let slug = slug_for(&family);
        // Check kept slots before fetching so missing cache fails without a wasted download.
        let missing = missing_roles(
            host,
            main_name.as_deref(),
            mono_name.as_deref(),
            Some(&slug),
        );
        if !missing.is_empty() {
            self.missing_cache_alert(host, &missing);
            return;
        }
        let pack = if host.font_cache_has(&slug) {
            cached_pack(slug)
        } else {
            match download_family(host, &family) {
                Ok(pack) => pack,
                Err(err) => {
                    let mut st = self.lock_ui();
                    st.status = None;
                    st.alert = Some(host.t(
                        "font_loader-err-apply",
                        &[
                            ("family", &family),
                            ("error", &clip_text(&err, MAX_STATUS_TEXT)),
                        ],
                    ));
                    return;
                }
            }
        };
        if *self.lock_generation() != generation {
            // Switched off (and possibly back on with a different selection) while
            // downloading: drop the stale pack instead of applying it over the
            // current selection or after `clear`.
            return;
        }

        let update = match resolve_roles(
            host,
            main_name.as_deref(),
            mono_name.as_deref(),
            Some(&pack),
        ) {
            Ok(update) => update,
            Err(missing) => {
                self.missing_cache_alert(host, &missing);
                return;
            }
        };

        if let Err(err) = host.apply_fonts(update) {
            let mut st = self.lock_ui();
            st.status = None;
            st.alert = Some(host.t(
                "font_loader-err-apply",
                &[
                    ("family", &family),
                    ("error", &clip_text(&err, MAX_STATUS_TEXT)),
                ],
            ));
            return;
        }

        let (setting_key, target_key) = match target {
            Target::Ui => (SETTING_SELECTED, "font_loader-target-ui"),
            Target::Code => (SETTING_MONO, "font_loader-target-code"),
        };
        let save_err = host
            .set_setting(setting_key, Val::Str(family.clone()))
            .err();
        self.sync_ready(host, &selected, &mono, apply_code);
        let target_label = host.t(target_key, &[]);
        let mut st = self.lock_ui();
        st.selected = selected;
        st.mono = mono;
        if let Some(err) = save_err {
            st.status = None;
            st.alert = Some(host.t(
                "font_loader-err-save-setting",
                &[("error", &clip_text(&err, MAX_STATUS_TEXT))],
            ));
        } else {
            st.alert = None;
            st.status = Some(host.t(
                "font_loader-status-applied",
                &[("family", &family), ("target", &target_label)],
            ));
        }
    }

    fn handle_toggle_code(&self, host: &mut dyn Host) {
        let (selected, mono, prev_apply) = {
            let st = self.lock_ui();
            (st.selected.clone(), st.mono.clone(), st.apply_code)
        };
        let next_apply = !prev_apply;
        let before = effective_roles(&selected, &mono, prev_apply);
        let after = effective_roles(&selected, &mono, next_apply);
        if before != after {
            let update = match resolve_roles(host, after.0.as_deref(), after.1.as_deref(), None) {
                Ok(update) => update,
                Err(missing) => {
                    self.missing_cache_alert(host, &missing);
                    return;
                }
            };
            if let Err(err) = host.apply_fonts(update) {
                let mut st = self.lock_ui();
                st.status = None;
                st.alert = Some(host.t(
                    "font_loader-err-toggle",
                    &[("error", &clip_text(&err, MAX_STATUS_TEXT))],
                ));
                return;
            }
        }
        let save_err = host
            .set_setting(SETTING_APPLY_CODE, Val::Bool(next_apply))
            .err();
        self.sync_ready(host, &selected, &mono, next_apply);
        let state = host.t(
            if next_apply {
                "font_loader-value-on"
            } else {
                "font_loader-value-off"
            },
            &[],
        );
        let mut st = self.lock_ui();
        st.apply_code = next_apply;
        if let Some(err) = save_err {
            st.status = None;
            st.alert = Some(host.t(
                "font_loader-err-save-setting",
                &[("error", &clip_text(&err, MAX_STATUS_TEXT))],
            ));
        } else {
            st.alert = None;
            st.status = Some(host.t("font_loader-status-code-toggled", &[("state", &state)]));
        }
    }

    fn handle_reset(&self, host: &mut dyn Host, kind: ResetKind) {
        let (prev_selected, prev_mono, prev_apply) = {
            let st = self.lock_ui();
            (st.selected.clone(), st.mono.clone(), st.apply_code)
        };
        let (next_selected, next_mono, next_apply, status_key) = match kind {
            ResetKind::Ui => (
                String::new(),
                prev_mono,
                prev_apply,
                "font_loader-status-reset-ui",
            ),
            // Clearing applyOnCodeBlocks prevents selectedFont from repopulating mono after reset.
            ResetKind::Code => (
                prev_selected,
                String::new(),
                false,
                "font_loader-status-reset-code",
            ),
            ResetKind::All => (
                String::new(),
                String::new(),
                false,
                "font_loader-status-reset-all",
            ),
        };
        let (main_name, mono_name) = effective_roles(&next_selected, &next_mono, next_apply);
        // Refuse instead of clearing a configured slot whose cache is missing; Reset All clears both.
        let update = match resolve_roles(host, main_name.as_deref(), mono_name.as_deref(), None) {
            Ok(update) => update,
            Err(missing) => {
                self.missing_cache_alert(host, &missing);
                return;
            }
        };
        if let Err(err) = host.apply_fonts(update) {
            let mut st = self.lock_ui();
            st.status = None;
            st.alert = Some(host.t(
                "font_loader-err-reset",
                &[("error", &clip_text(&err, MAX_STATUS_TEXT))],
            ));
            return;
        }

        let mut save_err = None;
        let mut save = |key: &str, val: Val| {
            if let Err(err) = host.set_setting(key, val)
                && save_err.is_none()
            {
                save_err = Some(err);
            }
        };
        match kind {
            ResetKind::Ui => save(SETTING_SELECTED, Val::Str(String::new())),
            ResetKind::Code => {
                save(SETTING_MONO, Val::Str(String::new()));
                if prev_apply {
                    save(SETTING_APPLY_CODE, Val::Bool(false));
                }
            }
            ResetKind::All => {
                save(SETTING_SELECTED, Val::Str(String::new()));
                save(SETTING_MONO, Val::Str(String::new()));
                save(SETTING_APPLY_CODE, Val::Bool(false));
            }
        }

        self.sync_ready(host, &next_selected, &next_mono, next_apply);
        let mut st = self.lock_ui();
        st.selected = next_selected;
        st.mono = next_mono;
        st.apply_code = next_apply;
        if let Some(err) = save_err {
            st.status = None;
            st.alert = Some(host.t(
                "font_loader-err-save-setting",
                &[("error", &clip_text(&err, MAX_STATUS_TEXT))],
            ));
        } else {
            st.alert = None;
            st.status = Some(host.t(status_key, &[]));
        }
    }

    fn handle_action(&self, host: &mut dyn Host, action: &str) -> bool {
        if let Some(index) = action.strip_prefix(ACTION_PICK_PREFIX) {
            let Ok(index) = index.parse::<usize>() else {
                return false;
            };
            let picked = {
                let st = self.lock_ui();
                st.results.get(index).map(|r| (r.family.clone(), st.target))
            };
            let Some((family, target)) = picked else {
                return false;
            };
            self.apply_family(host, &family, target);
            return true;
        }
        match action {
            ACTION_TARGET => {
                let mut st = self.lock_ui();
                st.target_open = !st.target_open;
            }
            ACTION_TARGET_UI => {
                let mut st = self.lock_ui();
                st.target = Target::Ui;
                st.target_open = false;
            }
            ACTION_TARGET_CODE => {
                let mut st = self.lock_ui();
                st.target = Target::Code;
                st.target_open = false;
            }
            ACTION_SEARCH => self.handle_search(host),
            ACTION_APPLY_EXACT => {
                let (typed, target) = {
                    let st = self.lock_ui();
                    (st.typed.clone(), st.target)
                };
                match typed {
                    Some(query) => self.apply_family(host, &query, target),
                    None => {
                        let mut st = self.lock_ui();
                        st.status = None;
                        st.alert = Some(host.t("font_loader-err-empty-query", &[]));
                    }
                }
            }
            ACTION_TOGGLE_CODE => self.handle_toggle_code(host),
            ACTION_RESET_UI => self.handle_reset(host, ResetKind::Ui),
            ACTION_RESET_CODE => self.handle_reset(host, ResetKind::Code),
            ACTION_RESET_ALL => self.handle_reset(host, ResetKind::All),
            _ => return false,
        }
        true
    }

    fn on_ui(&self, host: &mut dyn Host, ui: UiEvent<'_>) {
        match ui {
            UiEvent::SettingsPageAction { entry: PAGE_ENTRY } => self.open_page(host),
            UiEvent::ModalField {
                modal: WINDOW,
                field: FIELD_QUERY,
                value,
            } => {
                let trimmed = value.trim();
                self.lock_ui().typed = (!trimmed.is_empty()).then(|| trimmed.to_string());
            }
            UiEvent::ModalAction {
                modal: WINDOW,
                action,
            } => {
                if self.handle_action(host, action) {
                    self.show(host);
                }
            }
            UiEvent::ModalClosed {
                modal: WINDOW,
                reason,
            } if reason != CloseReason::Replaced => {
                let mut st = self.lock_ui();
                st.target_open = false;
                st.typed = None;
            }
            _ => {}
        }
    }

    fn on_ready(&self, host: &mut dyn Host) {
        // A disabled plugin never gets here: the chain runs only what is on.
        let (toggle, _) = host.font_plugin_toggle();
        let selected = setting_str(host, SETTING_SELECTED);
        let mono = setting_str(host, SETTING_MONO);
        let apply_code = host
            .setting(SETTING_APPLY_CODE)
            .and_then(|val| val.as_bool())
            .unwrap_or(false);
        let tuple = (
            selected.trim().to_string(),
            mono.trim().to_string(),
            apply_code,
        );
        // Same settings under the same toggle: nothing to do. A re-enable raises the
        // toggle, so this misses and the font is applied again from the cache.
        if self.lock_ready().as_ref() == Some(&(tuple.clone(), toggle)) {
            return;
        }

        let (main, mono_role) = effective_roles(&tuple.0, &tuple.1, tuple.2);
        if main.is_none() && mono_role.is_none() {
            *self.lock_ready() = None;
            return;
        }

        let missing = missing_roles(host, main.as_deref(), mono_role.as_deref(), None);
        if !missing.is_empty() {
            *self.lock_ready() = Some((tuple, toggle));
            let families = missing.join(", ");
            let body = host.t("font_loader-missing-cached", &[("families", &families)]);
            host.notify("FontLoader", &body);
            return;
        }

        let update = FontUpdate {
            main: main.map(|family| cached_pack(slug_for(&family))),
            mono: mono_role.map(|family| cached_pack(slug_for(&family))),
        };
        let generation = *self.lock_generation();
        match host.apply_fonts(update) {
            Ok(()) if *self.lock_generation() == generation => {
                *self.lock_ready() = Some((tuple, toggle))
            }
            Ok(()) => {
                // Disabled while applying: the sink already cleared, and the next
                // READY after re-enable re-applies from the cache (the toggle differs).
            }
            Err(err) => host.log(&format!("FontLoader: failed to apply cached fonts: {err}")),
        }
    }

    fn lock_generation(&self) -> MutexGuard<'_, u64> {
        self.generation
            .lock()
            .unwrap_or_else(|err| err.into_inner())
    }
}

impl Default for FontLoader {
    fn default() -> Self {
        Self::new()
    }
}

impl Plugin for FontLoader {
    fn manifest(&self) -> &Manifest {
        &self.manifest
    }

    fn wants(&self, event: &EventKind) -> bool {
        match event {
            EventKind::Dispatch { name: "READY" } => true,
            EventKind::Ui { name } => matches!(
                *name,
                "settings_page_action" | "modal_field" | "modal_action" | "modal_closed"
            ),
            _ => false,
        }
    }

    fn wants_gateway(&self) -> bool {
        true
    }

    fn on_event(&self, host: &mut dyn Host, event: Event<'_>) -> Verdict {
        match event {
            Event::Dispatch { name: "READY", .. } => self.on_ready(host),
            Event::Ui(ui) => self.on_ui(host, ui),
            _ => {}
        }
        Verdict::Pass
    }
}

fn cached_pack(slug: String) -> FontPack {
    FontPack {
        family: String::new(),
        slug,
        files: Vec::new(),
    }
}

fn missing_roles(
    host: &dyn Host,
    main: Option<&str>,
    mono: Option<&str>,
    fresh_slug: Option<&str>,
) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut missing = Vec::new();
    for name in main.into_iter().chain(mono) {
        let slug = slug_for(name);
        if seen.insert(slug.clone())
            && fresh_slug != Some(slug.as_str())
            && !host.font_cache_has(&slug)
        {
            missing.push(name.to_string());
        }
    }
    missing
}

fn resolve_roles(
    host: &dyn Host,
    main: Option<&str>,
    mono: Option<&str>,
    fresh: Option<&FontPack>,
) -> Result<FontUpdate, Vec<String>> {
    let missing = missing_roles(host, main, mono, fresh.map(|p| p.slug.as_str()));
    if !missing.is_empty() {
        return Err(missing);
    }
    let pick = |name: Option<&str>| {
        let slug = slug_for(name?);
        if let Some(pack) = fresh
            && pack.slug == slug
        {
            // Clone files into both slots so staging never checks mono before main commits.
            Some(pack.clone())
        } else {
            Some(cached_pack(slug))
        }
    };
    Ok(FontUpdate {
        main: pick(main),
        mono: pick(mono),
    })
}

fn clip_text(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_string();
    }
    let mut out: String = text.chars().take(max_chars.saturating_sub(1)).collect();
    out.push('\u{2026}');
    out
}

fn setting_str(host: &dyn Host, key: &str) -> String {
    host.setting(key)
        .and_then(|val| val.as_str().map(str::to_string))
        .unwrap_or_default()
}

fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for &b in bytes {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

pub fn slug_for(family: &str) -> String {
    let mut stem = String::new();
    for b in family.bytes() {
        if b.is_ascii_alphanumeric() {
            stem.push(b.to_ascii_lowercase() as char);
        } else if !stem.is_empty() && !stem.ends_with('-') {
            stem.push('-');
        }
    }
    let max_stem = MAX_SLUG_LEN - SLUG_SUFFIX.len();
    let trimmed = stem.trim_end_matches('-');
    let capped = if trimmed.len() > max_stem {
        trimmed[..max_stem].trim_end_matches('-')
    } else {
        trimmed
    };
    if capped.is_empty() {
        let hash = fnv1a_64(family.trim().as_bytes());
        format!("font-{hash:016x}{SLUG_SUFFIX}")
    } else {
        format!("{capped}{SLUG_SUFFIX}")
    }
}

pub fn effective_roles(
    selected: &str,
    mono: &str,
    apply_code: bool,
) -> (Option<String>, Option<String>) {
    let trimmed = |s: &str| {
        let t = s.trim();
        (!t.is_empty()).then(|| t.to_string())
    };
    let main = trimmed(selected);
    let mono = trimmed(mono).or_else(|| apply_code.then(|| main.clone()).flatten());
    (main, mono)
}

pub fn parse_search_response(val: &Val) -> Vec<FontResult> {
    let Some(items) = val.as_list().get(1).map(Val::as_list) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in items {
        let Some(fields) = entry.as_list().get(1).map(Val::as_list) else {
            continue;
        };
        let Some(family) = fields
            .first()
            .and_then(Val::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        let display_name = fields
            .get(1)
            .and_then(Val::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(family)
            .to_string();
        let authors = fields
            .get(2)
            .map(Val::as_list)
            .unwrap_or(&[])
            .iter()
            .filter_map(Val::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .collect();
        let category = fields.get(3).and_then(Val::as_i64);
        out.push(FontResult {
            family: family.to_string(),
            display_name,
            authors,
            category,
        });
        if out.len() == MAX_RESULTS {
            break;
        }
    }
    out
}

fn is_ident_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'-' || b == b'_'
}

fn skip_quoted(bytes: &[u8], start: usize, quote: u8) -> usize {
    let mut i = start + 1;
    while i < bytes.len() {
        if bytes[i] == b'\\' {
            i = (i + 2).min(bytes.len());
            continue;
        }
        if bytes[i] == quote {
            return i + 1;
        }
        i += 1;
    }
    bytes.len()
}

fn skip_css_comment(bytes: &[u8], start: usize) -> usize {
    let mut i = start + 2;
    while i + 1 < bytes.len() {
        if bytes[i] == b'*' && bytes[i + 1] == b'/' {
            return i + 2;
        }
        i += 1;
    }
    bytes.len()
}

fn next_font_face_block(css: &str, mut i: usize) -> Option<(&str, usize)> {
    const NEEDLE: &[u8] = b"@font-face";
    let bytes = css.as_bytes();
    while i < bytes.len() {
        if bytes[i] == b'/' && bytes.get(i + 1) == Some(&b'*') {
            i = skip_css_comment(bytes, i);
            continue;
        }
        if bytes[i] == b'\'' || bytes[i] == b'"' {
            i = skip_quoted(bytes, i, bytes[i]);
            continue;
        }
        let end_kw = i + NEEDLE.len();
        let matched = end_kw <= bytes.len()
            && bytes[i..end_kw].eq_ignore_ascii_case(NEEDLE)
            && bytes.get(end_kw).is_none_or(|b| !is_ident_byte(*b));
        if !matched {
            i += 1;
            continue;
        }

        let mut j = end_kw;
        while j < bytes.len() {
            if bytes[j] == b'/' && bytes.get(j + 1) == Some(&b'*') {
                j = skip_css_comment(bytes, j);
                continue;
            }
            if bytes[j] == b'{' {
                break;
            }
            if bytes[j] == b';' {
                j = bytes.len();
                break;
            }
            j += 1;
        }
        if j >= bytes.len() || bytes[j] != b'{' {
            i = end_kw;
            continue;
        }

        let body_start = j + 1;
        let mut k = body_start;
        while k < bytes.len() {
            if bytes[k] == b'/' && bytes.get(k + 1) == Some(&b'*') {
                k = skip_css_comment(bytes, k);
                continue;
            }
            if bytes[k] == b'\'' || bytes[k] == b'"' {
                k = skip_quoted(bytes, k, bytes[k]);
                continue;
            }
            if bytes[k] == b'}' {
                return Some((&css[body_start..k], k + 1));
            }
            k += 1;
        }
        return None;
    }
    None
}

fn extract_css_urls(block: &str) -> Vec<&str> {
    const NEEDLE: &[u8] = b"url(";
    let bytes = block.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i + NEEDLE.len() <= bytes.len() {
        if bytes[i] == b'/' && bytes.get(i + 1) == Some(&b'*') {
            i = skip_css_comment(bytes, i);
            continue;
        }
        let prev_ok = i == 0 || !is_ident_byte(bytes[i - 1]);
        if !prev_ok || !bytes[i..i + NEEDLE.len()].eq_ignore_ascii_case(NEEDLE) {
            i += 1;
            continue;
        }
        let mut j = i + NEEDLE.len();
        while j < bytes.len() && bytes[j].is_ascii_whitespace() {
            j += 1;
        }
        if j >= bytes.len() {
            break;
        }
        let (url, next) = if bytes[j] == b'\'' || bytes[j] == b'"' {
            let quote = bytes[j];
            let start = j + 1;
            let end_q = skip_quoted(bytes, j, quote);
            if end_q > start && bytes[end_q - 1] == quote {
                let mut close = end_q;
                while close < bytes.len() && bytes[close].is_ascii_whitespace() {
                    close += 1;
                }
                if bytes.get(close) == Some(&b')') {
                    (&block[start..end_q - 1], close + 1)
                } else {
                    i = end_q;
                    continue;
                }
            } else {
                break;
            }
        } else {
            let start = j;
            while j < bytes.len() && bytes[j] != b')' {
                j += 1;
            }
            if j >= bytes.len() {
                break;
            }
            (&block[start..j], j + 1)
        };
        out.push(url.trim());
        i = next;
    }
    out
}

fn unique_font_filename(path: &str, ext: &str, seen_names: &mut HashSet<String>) -> String {
    let raw_file = path.rsplit('/').next().unwrap_or("");
    let raw_stem = raw_file.rsplit_once('.').map_or("", |(s, _)| s);
    let mut stem = String::new();
    for b in raw_stem.bytes() {
        let ch = if b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.') {
            b as char
        } else {
            '_'
        };
        // Skip leading dots and consecutive dots so host filename checks accept the result.
        if ch == '.' && (stem.is_empty() || stem.ends_with('.')) {
            continue;
        }
        stem.push(ch);
        if stem.len() == MAX_FILENAME_STEM_LEN {
            break;
        }
    }
    let stem = stem.trim_end_matches('.');
    let stem = if stem.is_empty() { "font" } else { stem };
    let ext = ext.to_ascii_lowercase();

    let base = format!("{stem}.{ext}");
    if seen_names.insert(base.to_ascii_lowercase()) {
        return base;
    }
    for n in 2.. {
        let candidate = format!("{stem}-{n}.{ext}");
        if seen_names.insert(candidate.to_ascii_lowercase()) {
            return candidate;
        }
    }
    unreachable!()
}

pub fn parse_css2_font_urls(css: &str) -> Result<Vec<(String, String)>, Css2Error> {
    let mut out = Vec::new();
    let mut seen_urls = HashSet::new();
    let mut seen_names = HashSet::new();
    let mut saw_woff2 = false;
    let mut cursor = 0;

    while let Some((block, next)) = next_font_face_block(css, cursor) {
        cursor = next;
        for url in extract_css_urls(block) {
            let Some(rest) = url.strip_prefix(GSTATIC_PREFIX) else {
                continue;
            };
            if rest.starts_with('/') || url.bytes().any(|b| b <= b' ' || b == 0x7f || b == b'\\') {
                continue;
            }
            let path = rest.split(['?', '#']).next().unwrap_or("");
            let Some((_, ext)) = path.rsplit_once('.') else {
                continue;
            };
            if ext.eq_ignore_ascii_case("woff2") {
                saw_woff2 = true;
                continue;
            }
            if !(ext.eq_ignore_ascii_case("ttf") || ext.eq_ignore_ascii_case("otf")) {
                continue;
            }
            if !seen_urls.insert(url.to_string()) {
                continue;
            }
            let name = unique_font_filename(path, ext, &mut seen_names);
            out.push((url.to_string(), name));
        }
    }

    if !out.is_empty() {
        Ok(out)
    } else if saw_woff2 {
        Err(Css2Error::OnlyWoff2)
    } else {
        Err(Css2Error::Empty)
    }
}

pub(crate) fn search_fonts(host: &mut dyn Host, query: &str) -> Result<Vec<FontResult>, String> {
    let q = query.trim();
    if q.is_empty() {
        return Ok(Vec::new());
    }
    let body = Val::from_json(serde_json::json!([
        [q, null, null, null, null, null, 1],
        [5],
        null,
        16
    ]));
    let headers = [
        ("content-type", "application/json+protobuf"),
        ("x-user-agent", "grpc-web-javascript/0.1"),
    ];
    let resp = host.fetch_with("POST", SEARCH_URL, &headers, Some(&body))?;
    if !(200..300).contains(&resp.status) {
        return Err(format!("Google Fonts search returned HTTP {}", resp.status));
    }
    let val = if let Some(body) = resp.body {
        body
    } else if let Some(text) = resp.text {
        let json: serde_json::Value = serde_json::from_str(&text)
            .map_err(|err| format!("Google Fonts search returned invalid JSON: {err}"))?;
        Val::from_json(json)
    } else if let Some(bytes) = resp.bytes {
        let json: serde_json::Value = serde_json::from_slice(&bytes)
            .map_err(|err| format!("Google Fonts search returned invalid JSON: {err}"))?;
        Val::from_json(json)
    } else {
        return Err("Google Fonts search returned an empty body".into());
    };
    Ok(parse_search_response(&val))
}

/// Every CSS2 spelling Google Fonts answers for `family`, in order: the five static
/// weights, the plain form (families with a single weight), the variable axis
/// (`wght@100..900`, families that only ship as a variable font), then the
/// title-cased form of the first two (the API is case-sensitive, so a lowercase
/// typed name 400s on every form). A 400 is a spelling the API rejects, never a
/// network error, so the next candidate is tried rather than giving up.
fn css2_candidates(family: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut push = |url: String| {
        if !out.contains(&url) {
            out.push(url);
        }
    };
    for name in [family, &title_case_family(family)] {
        let encoded = crate::music_rich_presence::encode_component(name);
        push(format!("{CSS2_BASE}{encoded}:wght@{WEIGHTS}&display=swap"));
        push(format!("{CSS2_BASE}{encoded}&display=swap"));
    }
    let encoded = crate::music_rich_presence::encode_component(family);
    push(format!("{CSS2_BASE}{encoded}:wght@100..900&display=swap"));
    out
}

/// Capitalizes each word of `family` (`roboto mono` → `Roboto Mono`), leaving
/// words that already carry an uppercase letter untouched (`Inter Variable`).
fn title_case_family(family: &str) -> String {
    family
        .split_whitespace()
        .map(|word| {
            let mut chars = word.chars();
            match chars.next() {
                Some(first) if !first.is_uppercase() => {
                    first.to_uppercase().collect::<String>() + chars.as_str()
                }
                other => other.into_iter().chain(chars).collect(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

pub(crate) fn download_family(host: &mut dyn Host, family: &str) -> Result<FontPack, String> {
    let family = family.trim();
    if family.is_empty() {
        return Err("Font family name is empty".into());
    }
    let headers = [("user-agent", CSS2_USER_AGENT)];
    let mut resp = None;
    for url in css2_candidates(family) {
        let next = host.fetch_with("GET", &url, &headers, None)?;
        if next.status == 400 {
            continue;
        }
        resp = Some(next);
        break;
    }
    let Some(resp) = resp else {
        return Err(format!(
            "Google Fonts CSS2 returned HTTP 400 for {family:?}: no CSS2 spelling of that family name is accepted (check the name, case included)"
        ));
    };
    if !(200..300).contains(&resp.status) {
        return Err(format!("Google Fonts CSS2 returned HTTP {}", resp.status));
    }
    let css = resp
        .text
        .or_else(|| resp.bytes.map(|b| String::from_utf8_lossy(&b).into_owned()))
        .ok_or_else(|| "Google Fonts CSS2 returned an empty body".to_string())?;
    let mut urls = parse_css2_font_urls(&css).map_err(|err| match err {
        Css2Error::OnlyWoff2 => format!("{family} only exposes woff2 files, not TTF or OTF"),
        Css2Error::Empty => format!("No usable TTF or OTF URLs found for {family}"),
    })?;
    urls.truncate(MAX_FONT_FILES);

    let mut files = Vec::with_capacity(urls.len());
    for (url, name) in urls {
        let font_resp = host.fetch_with("GET", &url, &[], None)?;
        if !(200..300).contains(&font_resp.status) {
            return Err(format!(
                "Font file {name} returned HTTP {}",
                font_resp.status
            ));
        }
        let bytes = font_resp
            .bytes
            .filter(|b| !b.is_empty())
            .ok_or_else(|| format!("Font file {name} returned an empty body"))?;
        files.push(FontFile { name, bytes });
    }
    // Leave family empty so the host records the verified SFNT name instead of rejecting display aliases.
    Ok(FontPack {
        family: String::new(),
        slug: slug_for(family),
        files,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use phoecord_core::modal::MAX_PARTS;
    use phoecord_core::{CloseReason, HostResponse, Modal, ModalItem, UiEvent};
    use std::collections::{HashMap, HashSet};

    type FetchCall = (String, String, Vec<(String, String)>, Option<Val>);

    #[derive(Default)]
    struct FakeHost {
        settings: HashMap<String, Val>,
        written: Vec<(String, Val)>,
        cached: HashSet<String>,
        applied: Vec<FontUpdate>,
        apply_error: Option<String>,
        fetch_answers: HashMap<String, HostResponse>,
        fetch_calls: Vec<FetchCall>,
        toggle: u64,
        draws_modals: bool,
        modals: Vec<Modal>,
        notes: Vec<(String, String)>,
        logs: Vec<String>,
    }

    impl FakeHost {
        fn with_setting(mut self, key: &str, val: Val) -> Self {
            self.settings.insert(key.into(), val);
            self
        }

        fn with_cached(mut self, slug: &str) -> Self {
            self.cached.insert(slug.into());
            self
        }

        fn with_enabled(mut self, on: bool) -> Self {
            // The engine raises the counter on each toggle, odd for on.
            self.toggle = u64::from(on);
            self
        }

        fn with_modals(mut self) -> Self {
            self.draws_modals = true;
            self
        }

        fn with_fetch_text(mut self, method: &str, url: &str, status: u16, text: &str) -> Self {
            let mut resp = HostResponse::new(status);
            resp.text = Some(text.into());
            self.fetch_answers.insert(format!("{method} {url}"), resp);
            self
        }

        fn with_fetch_bytes(
            mut self,
            method: &str,
            url: &str,
            status: u16,
            bytes: Vec<u8>,
        ) -> Self {
            let mut resp = HostResponse::new(status);
            resp.bytes = Some(bytes);
            self.fetch_answers.insert(format!("{method} {url}"), resp);
            self
        }
    }

    impl Host for FakeHost {
        fn font_plugin_toggle(&self) -> (u64, bool) {
            (self.toggle, self.toggle % 2 == 1)
        }

        fn setting(&self, key: &str) -> Option<Val> {
            self.settings.get(key).cloned()
        }
        fn set_setting(&mut self, key: &str, value: Val) -> Result<(), String> {
            self.written.push((key.into(), value));
            Ok(())
        }
        fn kv_get(&self, _: &str) -> Option<Val> {
            None
        }
        fn kv_set(&mut self, _: &str, _: Val) {}
        fn self_id(&self) -> Option<u64> {
            Some(42)
        }
        fn notify(&mut self, title: &str, body: &str) {
            self.notes.push((title.into(), body.into()));
        }
        fn log(&mut self, message: &str) {
            self.logs.push(message.into());
        }
        fn t(&self, key: &str, args: &[(&str, &str)]) -> String {
            crate::testutil::tr("en", key, args)
        }
        fn emit_send(&mut self, _: i64, _: Val) {}
        fn guild_emojis(&self, _: u64) -> Vec<u64> {
            Vec::new()
        }
        fn channel_guild(&self, _: u64) -> Option<u64> {
            None
        }
        fn fetch_with(
            &mut self,
            method: &str,
            url: &str,
            headers: &[(&str, &str)],
            body: Option<&Val>,
        ) -> Result<HostResponse, String> {
            let hdrs = headers
                .iter()
                .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
                .collect();
            self.fetch_calls
                .push((method.into(), url.into(), hdrs, body.cloned()));
            Ok(self
                .fetch_answers
                .get(&format!("{method} {url}"))
                .cloned()
                .unwrap_or_else(|| HostResponse::new(404)))
        }
        fn open_modal(&mut self, modal: Modal) -> Result<(), String> {
            modal.check().map_err(|err| err.to_string())?;
            if !self.draws_modals {
                return Err("no modals on this host".into());
            }
            self.modals.push(modal);
            Ok(())
        }
        fn font_cache_has(&self, slug: &str) -> bool {
            self.cached.contains(slug)
        }
        fn apply_fonts(&mut self, update: FontUpdate) -> Result<(), String> {
            if let Some(err) = &self.apply_error {
                return Err(err.clone());
            }
            self.applied.push(update);
            Ok(())
        }
    }

    fn fire_ui(plugin: &FontLoader, host: &mut dyn Host, ui: UiEvent<'_>) {
        assert_eq!(plugin.on_event(host, Event::Ui(ui)), Verdict::Pass);
    }

    fn last_modal(host: &FakeHost) -> &Modal {
        host.modals.last().expect("expected an opened modal")
    }

    fn fire_ready(plugin: &FontLoader, host: &mut dyn Host) {
        // The chain runs only what is on: a disabled plugin gets no READY.
        if !host.font_plugin_toggle().1 {
            return;
        }
        let mut payload = Val::from_json(serde_json::json!({"op": 0, "t": "READY", "d": {}}));
        let mut extra = Vec::new();
        assert_eq!(
            plugin.on_event(
                host,
                Event::Dispatch {
                    name: "READY",
                    payload: &mut payload,
                    extra: &mut extra,
                },
            ),
            Verdict::Pass
        );
    }

    fn is_valid_slug(slug: &str) -> bool {
        let b = slug.as_bytes();
        !b.is_empty()
            && b.len() <= 96
            && (b[0].is_ascii_lowercase() || b[0].is_ascii_digit())
            && b[1..]
                .iter()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'_' || *c == b'-')
    }

    #[test]
    fn parse_search_response_handles_equicord_shape_and_malformed_json() {
        let mut entries = Vec::new();
        entries.push(serde_json::json!(["bad-entry"]));
        entries.push(serde_json::json!(["x", [123, "bad"]]));
        for i in 0..15 {
            entries.push(serde_json::json!([
                format!("id-{i}"),
                [
                    format!("Font {i}"),
                    format!("Display {i}"),
                    ["Author A", 99, "  Author B  "],
                    2,
                    null,
                    null,
                    []
                ]
            ]));
        }
        let valid = Val::from_json(serde_json::json!([null, entries]));
        let parsed = parse_search_response(&valid);
        assert_eq!(parsed.len(), MAX_RESULTS);
        assert_eq!(
            parsed[0],
            FontResult {
                family: "Font 0".into(),
                display_name: "Display 0".into(),
                authors: vec!["Author A".into(), "Author B".into()],
                category: Some(2),
            }
        );

        let fallback_name = Val::from_json(serde_json::json!([null, [["id", ["Inter"]]]]));
        assert_eq!(
            parse_search_response(&fallback_name),
            vec![FontResult {
                family: "Inter".into(),
                display_name: "Inter".into(),
                authors: Vec::new(),
                category: None,
            }]
        );

        for malformed in [
            Val::Null,
            Val::from_json(serde_json::json!({})),
            Val::from_json(serde_json::json!([])),
            Val::from_json(serde_json::json!([null, "nope"])),
            Val::from_json(serde_json::json!([null, [null, 42, ["x", {}]]])),
        ] {
            assert!(parse_search_response(&malformed).is_empty());
        }
    }

    #[test]
    fn parse_css2_extracts_unique_gstatic_ttf_and_otf_urls() {
        let multi = r#"
/* latin */
@font-face {
  font-family: 'Inter';
  font-weight: 400;
  src: url(https://fonts.gstatic.com/s/inter/v18/regular.ttf) format('truetype');
}
@font-face {
  font-family: 'Inter';
  font-weight: 700;
  src: url("https://fonts.gstatic.com/s/inter/v18/bold.ttf?v=2") format('truetype');
}
@font-face {
  font-family: 'Inter';
  font-weight: 500;
  src: url('https://fonts.gstatic.com/s/inter/v18/medium.OTF') format('opentype');
}
@font-face {
  font-family: 'Inter';
  font-weight: 600;
  src: url(https://fonts.gstatic.com/other/regular.ttf) format('truetype');
}
"#;
        let parsed = parse_css2_font_urls(multi).unwrap();
        assert_eq!(parsed.len(), 4);
        assert_eq!(
            parsed[0],
            (
                "https://fonts.gstatic.com/s/inter/v18/regular.ttf".into(),
                "regular.ttf".into()
            )
        );
        assert_eq!(
            parsed[1],
            (
                "https://fonts.gstatic.com/s/inter/v18/bold.ttf?v=2".into(),
                "bold.ttf".into()
            )
        );
        assert_eq!(
            parsed[2],
            (
                "https://fonts.gstatic.com/s/inter/v18/medium.OTF".into(),
                "medium.otf".into()
            )
        );
        assert_eq!(parsed[3].1, "regular-2.ttf");

        let mut variable = String::new();
        for weight in [300, 400, 500, 600, 700] {
            variable.push_str(&format!(
                "@font-face {{ font-weight: {weight}; src: url(https://fonts.gstatic.com/s/inter/v18/Inter%5Bopsz%2Cwght%5D.ttf) format('truetype'); }}\n"
            ));
        }
        let deduped = parse_css2_font_urls(&variable).unwrap();
        assert_eq!(deduped.len(), 1);
        assert_eq!(
            deduped[0].0,
            "https://fonts.gstatic.com/s/inter/v18/Inter%5Bopsz%2Cwght%5D.ttf"
        );
        assert!(deduped[0].1.ends_with(".ttf"));
        assert!(
            deduped[0]
                .1
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
        );
    }

    #[test]
    fn parse_css2_rejects_woff2_only_http_and_foreign_hosts() {
        let woff2_only = r#"
@font-face {
  src: url(https://fonts.gstatic.com/s/inter/v18/regular.woff2) format('woff2');
}
"#;
        assert_eq!(parse_css2_font_urls(woff2_only), Err(Css2Error::OnlyWoff2));

        let rejected_sources = r#"
@font-face { src: url(http://fonts.gstatic.com/s/inter/v18/http.ttf); }
@font-face { src: url(https://evil.example/s/inter/v18/foreign.ttf); }
@font-face { src: url(https://fonts.gstatic.com.evil.example/s/inter/v18/spoof.ttf); }
@font-face { src: url(https://fonts.gstatic.com/s/inter/v18/file.woff); }
"#;
        assert_eq!(
            parse_css2_font_urls(rejected_sources),
            Err(Css2Error::Empty)
        );
        assert_eq!(parse_css2_font_urls(""), Err(Css2Error::Empty));
    }

    #[test]
    fn effective_roles_follows_mono_precedence_over_apply_on_code_blocks() {
        assert_eq!(
            effective_roles("Inter", "", false),
            (Some("Inter".into()), None)
        );
        assert_eq!(
            effective_roles("Inter", "", true),
            (Some("Inter".into()), Some("Inter".into()))
        );
        assert_eq!(
            effective_roles("Inter", "JetBrains Mono", false),
            (Some("Inter".into()), Some("JetBrains Mono".into()))
        );
        assert_eq!(
            effective_roles("  Inter  ", "  JetBrains Mono  ", true),
            (Some("Inter".into()), Some("JetBrains Mono".into()))
        );
        assert_eq!(
            effective_roles("", "Fira Code", false),
            (None, Some("Fira Code".into()))
        );
        assert_eq!(effective_roles("   ", "", true), (None, None));
    }

    #[test]
    fn slug_for_normalizes_spaces_symbols_and_length() {
        assert_eq!(slug_for("Inter"), "inter-reg-v1");
        assert_eq!(slug_for("  Open   Sans!  "), "open-sans-reg-v1");
        assert_eq!(slug_for("IBM--Plex & Mono"), "ibm-plex-mono-reg-v1");
        assert_eq!(slug_for("---Roboto---"), "roboto-reg-v1");

        let long = slug_for(&"Very Long Font Family Name ".repeat(8));
        assert!(is_valid_slug(&long), "invalid long slug: {long}");
        assert!(long.ends_with("-reg-v1"));
        assert!(long.len() <= 96);

        let cjk_a = slug_for("日本語");
        let cjk_b = slug_for("한국어");
        assert!(is_valid_slug(&cjk_a), "invalid fallback slug: {cjk_a}");
        assert!(cjk_a.ends_with("-reg-v1"));
        assert_eq!(cjk_a, slug_for("日本語"));
        assert_ne!(cjk_a, cjk_b);
    }

    #[test]
    fn ready_with_cache_hit_applies_cached_with_zero_fetches() {
        let plugin = FontLoader::new();
        assert!(plugin.wants(&EventKind::Dispatch { name: "READY" }));
        assert!(plugin.wants_gateway());

        let slug = slug_for("Inter");
        let mut host = FakeHost::default()
            .with_enabled(true)
            .with_setting("selectedFont", Val::Str("Inter".into()))
            .with_setting("applyOnCodeBlocks", Val::Bool(true))
            .with_cached(&slug);

        fire_ready(&plugin, &mut host);

        assert!(host.fetch_calls.is_empty());
        assert!(host.notes.is_empty());
        assert_eq!(host.applied.len(), 1);
        let expected = FontPack {
            family: String::new(),
            slug,
            files: Vec::new(),
        };
        assert_eq!(host.applied[0].main, Some(expected.clone()));
        assert_eq!(host.applied[0].mono, Some(expected));

        // Repeated READY with unchanged settings skips duplicate apply.
        fire_ready(&plugin, &mut host);
        assert_eq!(host.applied.len(), 1);

        // Off then on again re-applies from the cache: the toggle rises on the
        // re-enable, so the stored tuple no longer matches and READY re-applies.
        host.toggle += 1;
        fire_ready(&plugin, &mut host);
        assert_eq!(host.applied.len(), 1);
        host.toggle += 1;
        fire_ready(&plugin, &mut host);
        assert_eq!(host.applied.len(), 2);
        assert!(host.fetch_calls.is_empty());
    }

    #[test]
    fn stale_download_after_disable_is_not_applied() {
        // A download that completes after the plugin was switched off must not
        // apply: the next READY after re-enable re-applies from the cache, because
        // the toggle rose and the stored tuple no longer matches.
        let plugin = FontLoader::new();
        let mut host = FakeHost::default()
            .with_enabled(true)
            .with_setting("selectedFont", Val::Str("Inter".into()))
            .with_cached(&slug_for("Inter"));
        fire_ready(&plugin, &mut host);
        assert_eq!(host.applied.len(), 1);

        // Off: the toggle rises, and a READY with no roles is a no-op.
        host.toggle += 1;
        fire_ready(&plugin, &mut host);
        assert_eq!(host.applied.len(), 1);
        assert_eq!(plugin.lock_ready().as_ref().map(|(_, n)| *n), Some(1));

        // On again: the toggle differs from the stored one, so READY re-applies
        // from the cache instead of returning early on the old tuple.
        host.toggle += 1;
        fire_ready(&plugin, &mut host);
        assert_eq!(host.applied.len(), 2);
        assert!(host.fetch_calls.is_empty());
    }

    #[test]
    fn ready_with_cache_miss_notifies_once_without_fetching() {
        let plugin = FontLoader::new();
        let mut host = FakeHost::default()
            .with_enabled(true)
            .with_setting("selectedFont", Val::Str("Inter".into()))
            .with_setting("monoFont", Val::Str("JetBrains Mono".into()))
            .with_cached(&slug_for("Inter"));

        fire_ready(&plugin, &mut host);
        fire_ready(&plugin, &mut host);

        assert!(host.fetch_calls.is_empty());
        assert!(host.applied.is_empty());
        assert_eq!(host.notes.len(), 1);
        assert!(host.notes[0].1.contains("JetBrains Mono"));
        assert!(!host.notes[0].1.contains("Inter"));
    }

    #[test]
    fn download_family_retries_400_leaves_family_empty_and_caps_at_16() {
        let primary = "https://fonts.googleapis.com/css2?family=Open%20Sans:wght@300;400;500;600;700&display=swap";
        let fallback = "https://fonts.googleapis.com/css2?family=Open%20Sans&display=swap";
        let mut css = String::new();
        let mut host = FakeHost::default().with_fetch_text("GET", primary, 400, "");
        for i in 0..18 {
            let url = format!("https://fonts.gstatic.com/s/opensans/v1/w{i}.ttf");
            css.push_str(&format!("@font-face {{ src: url({url}); }}\n"));
            host = host.with_fetch_bytes("GET", &url, 200, vec![0, 1, 0, 0, i as u8]);
        }
        host = host.with_fetch_text("GET", fallback, 200, &css);

        let pack = download_family(&mut host, "Open Sans").unwrap();
        assert_eq!(pack.family, "");
        assert_eq!(pack.slug, "open-sans-reg-v1");
        assert_eq!(pack.files.len(), 16);
        assert_eq!(host.fetch_calls[0].1, primary);
        assert_eq!(
            host.fetch_calls[0].2,
            vec![("user-agent".into(), "PhoeCord-FontLoader/1".into())]
        );
        assert_eq!(host.fetch_calls[1].1, fallback);
        assert_eq!(host.fetch_calls.len(), 18);
    }

    #[test]
    fn download_family_requests_variable_axis_for_variable_only_families() {
        // "Roboto Flex" ships only as a variable font: the five static weights
        // and the plain form both 400, only the `wght@100..900` axis form works.
        let primary = "https://fonts.googleapis.com/css2?family=Roboto%20Flex:wght@300;400;500;600;700&display=swap";
        let plain = "https://fonts.googleapis.com/css2?family=Roboto%20Flex&display=swap";
        let variable =
            "https://fonts.googleapis.com/css2?family=Roboto%20Flex:wght@100..900&display=swap";
        let css = r#"@font-face { src: url(https://fonts.gstatic.com/s/robotoflex/v1/roboto-flex.ttf); }"#;
        let mut host = FakeHost::default()
            .with_fetch_text("GET", primary, 400, "")
            .with_fetch_text("GET", plain, 400, "")
            .with_fetch_text("GET", variable, 200, css)
            .with_fetch_bytes(
                "GET",
                "https://fonts.gstatic.com/s/robotoflex/v1/roboto-flex.ttf",
                200,
                vec![0, 1, 0, 0, 1],
            );

        let pack = download_family(&mut host, "Roboto Flex").unwrap();
        assert_eq!(pack.files.len(), 1);
        assert_eq!(pack.slug, "roboto-flex-reg-v1");
        assert_eq!(host.fetch_calls[2].1, variable);
    }

    #[test]
    fn download_family_accepts_lowercase_family_names() {
        // Google Fonts CSS2 is case-sensitive: "roboto" 400s, "Roboto" works.
        let primary =
            "https://fonts.googleapis.com/css2?family=roboto:wght@300;400;500;600;700&display=swap";
        let plain = "https://fonts.googleapis.com/css2?family=roboto&display=swap";
        let css = r#"@font-face { src: url(https://fonts.gstatic.com/s/roboto/v1/regular.ttf); }"#;
        let mut host = FakeHost::default()
            .with_fetch_text("GET", primary, 400, "")
            .with_fetch_text("GET", plain, 400, "")
            .with_fetch_text(
                "GET",
                "https://fonts.googleapis.com/css2?family=Roboto:wght@300;400;500;600;700&display=swap",
                200,
                css,
            )
            .with_fetch_bytes(
                "GET",
                "https://fonts.gstatic.com/s/roboto/v1/regular.ttf",
                200,
                vec![0, 1, 0, 0, 1],
            );

        let pack = download_family(&mut host, "roboto").unwrap();
        assert_eq!(pack.files.len(), 1);
        assert_eq!(pack.slug, "roboto-reg-v1");
    }
    #[test]
    fn title_case_family_capitalizes_each_word_without_touching_mixed_case() {
        assert_eq!(title_case_family("roboto mono"), "Roboto Mono");
        assert_eq!(title_case_family("INTER"), "INTER");
        assert_eq!(title_case_family("Inter Variable"), "Inter Variable");
        assert_eq!(title_case_family("open  sans"), "Open Sans");
        assert_eq!(title_case_family("pt sans"), "Pt Sans");
    }

    #[test]
    fn css2_candidates_are_unique_and_cover_static_plain_variable_and_case() {
        let candidates = css2_candidates("roboto");
        assert_eq!(
            candidates,
            vec![
                "https://fonts.googleapis.com/css2?family=roboto:wght@300;400;500;600;700&display=swap".to_string(),
                "https://fonts.googleapis.com/css2?family=roboto&display=swap".to_string(),
                "https://fonts.googleapis.com/css2?family=Roboto:wght@300;400;500;600;700&display=swap".to_string(),
                "https://fonts.googleapis.com/css2?family=Roboto&display=swap".to_string(),
                "https://fonts.googleapis.com/css2?family=roboto:wght@100..900&display=swap".to_string(),
            ]
        );
        let canonical = css2_candidates("Inter");
        assert_eq!(canonical.len(), 3);
    }
    #[test]
    fn search_fonts_matches_equicord_rpc_and_parses_text_json() {
        let rpc_body = serde_json::json!([
            null,
            [["roboto", ["Roboto", "Roboto", ["Christian Robertson"], 1]]]
        ])
        .to_string();
        let mut host = FakeHost::default().with_fetch_text("POST", SEARCH_URL, 200, &rpc_body);
        let results = search_fonts(&mut host, "  Roboto  ").unwrap();
        assert_eq!(
            results,
            vec![FontResult {
                family: "Roboto".into(),
                display_name: "Roboto".into(),
                authors: vec!["Christian Robertson".into()],
                category: Some(1),
            }]
        );
        assert_eq!(host.fetch_calls.len(), 1);
        assert_eq!(
            host.fetch_calls[0].2,
            vec![
                ("content-type".into(), "application/json+protobuf".into()),
                ("x-user-agent".into(), "grpc-web-javascript/0.1".into()),
            ]
        );
        assert_eq!(
            host.fetch_calls[0].3,
            Some(Val::from_json(serde_json::json!([
                ["Roboto", null, null, null, null, null, 1],
                [5],
                null,
                16
            ])))
        );
    }

    #[test]
    fn settings_page_action_opens_modal_within_max_parts_and_passes_check() {
        let plugin = FontLoader::new();
        for name in [
            "settings_page_action",
            "modal_field",
            "modal_action",
            "modal_closed",
        ] {
            assert!(plugin.wants(&EventKind::Ui { name }), "missing {name}");
        }

        let mut host = FakeHost::default()
            .with_modals()
            .with_setting("selectedFont", Val::Str("Inter".into()))
            .with_setting("monoFont", Val::Str("JetBrains Mono".into()))
            .with_setting("applyOnCodeBlocks", Val::Bool(true));

        fire_ui(
            &plugin,
            &mut host,
            UiEvent::SettingsPageAction { entry: PAGE_ENTRY },
        );

        assert_eq!(host.modals.len(), 1);
        let modal = last_modal(&host);
        assert_eq!(modal.check(), Ok(()));
        assert!(modal.body.len() <= MAX_PARTS);
        assert!(modal.buttons.len() <= MAX_PARTS);
        assert!(modal.side.len() <= MAX_PARTS);
        assert!(modal.body.iter().any(|item| matches!(
            item,
            ModalItem::Choice { action, options, picked: Some(0), .. }
            if action == "target" && options.len() == 2
        )));
        assert!(modal.body.iter().any(|item| matches!(
            item,
            ModalItem::Field { id, .. } if id == "query"
        )));
        let button_ids: Vec<&str> = modal.buttons.iter().map(|b| b.id.as_str()).collect();
        assert_eq!(
            button_ids,
            vec![
                "search",
                "apply_exact",
                "toggle_code",
                "reset_ui",
                "reset_code",
                "reset_all",
            ]
        );
        assert!(modal.buttons.iter().all(|b| b.keep_open));
        let modal_id = modal.id.clone();

        fire_ui(
            &plugin,
            &mut host,
            UiEvent::ModalClosed {
                modal: &modal_id,
                reason: CloseReason::Escape,
            },
        );
    }

    #[test]
    fn search_populates_side_pane_rows_and_clicking_row_downloads_and_applies_to_selected_target() {
        let plugin = FontLoader::new();
        let rpc_body = serde_json::json!([
            null,
            [
                ["inter", ["Inter", "Inter", ["Rasmus Andersson"], 1]],
                [
                    "fira-code",
                    ["Fira Code", "Fira Code", ["Nikita Prokopov"], 3]
                ],
            ]
        ])
        .to_string();
        let inter_css =
            r#"@font-face { src: url(https://fonts.gstatic.com/s/inter/v1/inter.ttf); }"#;
        let fira_css =
            r#"@font-face { src: url(https://fonts.gstatic.com/s/firacode/v1/fira.ttf); }"#;
        let mut host = FakeHost::default()
            .with_modals()
            .with_setting("applyOnCodeBlocks", Val::Bool(true))
            .with_fetch_text("POST", SEARCH_URL, 200, &rpc_body)
            .with_fetch_text(
                "GET",
                "https://fonts.googleapis.com/css2?family=Inter:wght@300;400;500;600;700&display=swap",
                200,
                inter_css,
            )
            .with_fetch_bytes(
                "GET",
                "https://fonts.gstatic.com/s/inter/v1/inter.ttf",
                200,
                vec![0, 1, 0, 0, 1],
            )
            .with_fetch_text(
                "GET",
                "https://fonts.googleapis.com/css2?family=Fira%20Code:wght@300;400;500;600;700&display=swap",
                200,
                fira_css,
            )
            .with_fetch_bytes(
                "GET",
                "https://fonts.gstatic.com/s/firacode/v1/fira.ttf",
                200,
                vec![0, 1, 0, 0, 2],
            );

        fire_ui(
            &plugin,
            &mut host,
            UiEvent::SettingsPageAction { entry: PAGE_ENTRY },
        );
        let modal_id = last_modal(&host).id.clone();

        fire_ui(
            &plugin,
            &mut host,
            UiEvent::ModalField {
                modal: &modal_id,
                field: "query",
                value: "Inter",
            },
        );
        fire_ui(
            &plugin,
            &mut host,
            UiEvent::ModalAction {
                modal: &modal_id,
                action: "search",
            },
        );

        let modal = last_modal(&host);
        assert_eq!(modal.check(), Ok(()));
        assert_eq!(modal.side.len(), 2);
        assert!(matches!(
            &modal.side[0],
            ModalItem::Row { action, title, detail, tag }
            if action == "pick:0"
                && title == "Inter"
                && detail.contains("Rasmus Andersson")
                && !tag.is_empty()
        ));

        // Clicking pick:0 with applyOnCodeBlocks=true and monoFont empty clones files into both slots.
        fire_ui(
            &plugin,
            &mut host,
            UiEvent::ModalAction {
                modal: &modal_id,
                action: "pick:0",
            },
        );
        assert_eq!(host.applied.len(), 1);
        let main = host.applied[0].main.as_ref().expect("main pack");
        let mono = host.applied[0].mono.as_ref().expect("mono pack");
        assert_eq!(main.slug, "inter-reg-v1");
        assert_eq!(main.family, "");
        assert_eq!(main.files.len(), 1);
        assert_eq!(mono, main);
        assert_eq!(
            host.written,
            vec![("selectedFont".into(), Val::Str("Inter".into()))]
        );

        // Switch target to Code Font (option 1) and click pick:1.
        host.cached.insert("inter-reg-v1".into());
        fire_ui(
            &plugin,
            &mut host,
            UiEvent::ModalAction {
                modal: &modal_id,
                action: "target:1",
            },
        );
        fire_ui(
            &plugin,
            &mut host,
            UiEvent::ModalAction {
                modal: &modal_id,
                action: "pick:1",
            },
        );
        assert_eq!(host.applied.len(), 2);
        assert_eq!(
            host.applied[1].main,
            Some(FontPack {
                family: String::new(),
                slug: "inter-reg-v1".into(),
                files: Vec::new(),
            })
        );
        assert_eq!(
            host.applied[1].mono.as_ref().map(|p| p.slug.as_str()),
            Some("fira-code-reg-v1")
        );
        assert_eq!(
            host.written.last(),
            Some(&("monoFont".into(), Val::Str("Fira Code".into())))
        );
    }

    #[test]
    fn apply_exact_still_uses_the_query_after_a_search() {
        let plugin = FontLoader::new();
        let rpc_body = serde_json::json!([
            null,
            [["roboto", ["Roboto", "Roboto", ["Christian Robertson"], 1]]]
        ])
        .to_string();
        let css = r#"@font-face { src: url(https://fonts.gstatic.com/s/roboto/v1/regular.ttf); }"#;
        let mut host = FakeHost::default()
            .with_modals()
            .with_fetch_text("POST", SEARCH_URL, 200, &rpc_body)
            .with_fetch_text(
                "GET",
                "https://fonts.googleapis.com/css2?family=Roboto:wght@300;400;500;600;700&display=swap",
                200,
                css,
            )
            .with_fetch_bytes(
                "GET",
                "https://fonts.gstatic.com/s/roboto/v1/regular.ttf",
                200,
                vec![0, 1, 0, 0, 1],
            );

        fire_ui(
            &plugin,
            &mut host,
            UiEvent::SettingsPageAction { entry: PAGE_ENTRY },
        );
        let modal_id = last_modal(&host).id.clone();
        fire_ui(
            &plugin,
            &mut host,
            UiEvent::ModalField {
                modal: &modal_id,
                field: "query",
                value: "Roboto",
            },
        );
        fire_ui(
            &plugin,
            &mut host,
            UiEvent::ModalAction {
                modal: &modal_id,
                action: "search",
            },
        );
        // The query stays in the field after Search, so Apply Exact applies it.
        fire_ui(
            &plugin,
            &mut host,
            UiEvent::ModalAction {
                modal: &modal_id,
                action: "apply_exact",
            },
        );

        assert_eq!(host.applied.len(), 1);
        assert_eq!(
            host.applied[0].main.as_ref().map(|p| p.slug.as_str()),
            Some("roboto-reg-v1")
        );
        assert_eq!(
            host.written,
            vec![("selectedFont".into(), Val::Str("Roboto".into()))]
        );
    }
    #[test]
    fn apply_exact_skips_rpc_search_and_falls_back_on_http_400() {
        let plugin = FontLoader::new();
        let primary = "https://fonts.googleapis.com/css2?family=Abril%20Fatface:wght@300;400;500;600;700&display=swap";
        let fallback = "https://fonts.googleapis.com/css2?family=Abril%20Fatface&display=swap";
        let css = r#"@font-face { src: url(https://fonts.gstatic.com/s/abril/v1/regular.ttf); }"#;
        let mut host = FakeHost::default()
            .with_modals()
            .with_fetch_text("GET", primary, 400, "")
            .with_fetch_text("GET", fallback, 200, css)
            .with_fetch_bytes(
                "GET",
                "https://fonts.gstatic.com/s/abril/v1/regular.ttf",
                200,
                vec![0, 1, 0, 0, 9],
            );

        fire_ui(
            &plugin,
            &mut host,
            UiEvent::SettingsPageAction { entry: PAGE_ENTRY },
        );
        let modal_id = last_modal(&host).id.clone();

        fire_ui(
            &plugin,
            &mut host,
            UiEvent::ModalField {
                modal: &modal_id,
                field: "query",
                value: "  Abril Fatface  ",
            },
        );
        fire_ui(
            &plugin,
            &mut host,
            UiEvent::ModalAction {
                modal: &modal_id,
                action: "apply_exact",
            },
        );

        assert!(
            host.fetch_calls
                .iter()
                .all(|(_, url, _, _)| url != SEARCH_URL)
        );
        assert_eq!(host.fetch_calls[0].1, primary);
        assert_eq!(host.fetch_calls[1].1, fallback);
        assert_eq!(host.applied.len(), 1);
        assert_eq!(
            host.applied[0].main.as_ref().map(|p| p.slug.as_str()),
            Some("abril-fatface-reg-v1")
        );
        assert_eq!(host.applied[0].mono, None);
        assert_eq!(
            host.written,
            vec![("selectedFont".into(), Val::Str("Abril Fatface".into()))]
        );
    }

    #[test]
    fn toggle_code_blocks_reuses_cached_main_pack_without_redownload() {
        let plugin = FontLoader::new();
        let slug = slug_for("Inter");
        let mut host = FakeHost::default()
            .with_modals()
            .with_setting("selectedFont", Val::Str("Inter".into()))
            .with_setting("applyOnCodeBlocks", Val::Bool(false))
            .with_cached(&slug);

        fire_ui(
            &plugin,
            &mut host,
            UiEvent::SettingsPageAction { entry: PAGE_ENTRY },
        );
        let modal_id = last_modal(&host).id.clone();

        fire_ui(
            &plugin,
            &mut host,
            UiEvent::ModalAction {
                modal: &modal_id,
                action: "toggle_code",
            },
        );

        assert!(host.fetch_calls.is_empty());
        assert_eq!(host.applied.len(), 1);
        let expected = FontPack {
            family: String::new(),
            slug,
            files: Vec::new(),
        };
        assert_eq!(host.applied[0].main, Some(expected.clone()));
        assert_eq!(host.applied[0].mono, Some(expected));
        assert_eq!(
            host.written,
            vec![("applyOnCodeBlocks".into(), Val::Bool(true))]
        );
    }

    #[test]
    fn reset_ui_reset_code_and_reset_all_clear_only_expected_slots() {
        let plugin = FontLoader::new();
        let inter_slug = slug_for("Inter");
        let mono_slug = slug_for("JetBrains Mono");
        let mut host = FakeHost::default()
            .with_modals()
            .with_setting("selectedFont", Val::Str("Inter".into()))
            .with_setting("monoFont", Val::Str("JetBrains Mono".into()))
            .with_setting("applyOnCodeBlocks", Val::Bool(true))
            .with_cached(&inter_slug)
            .with_cached(&mono_slug);

        fire_ui(
            &plugin,
            &mut host,
            UiEvent::SettingsPageAction { entry: PAGE_ENTRY },
        );
        let modal_id = last_modal(&host).id.clone();

        fire_ui(
            &plugin,
            &mut host,
            UiEvent::ModalAction {
                modal: &modal_id,
                action: "reset_ui",
            },
        );
        assert_eq!(host.applied[0].main, None);
        assert_eq!(
            host.applied[0].mono,
            Some(FontPack {
                family: String::new(),
                slug: mono_slug.clone(),
                files: Vec::new(),
            })
        );
        assert!(
            host.written
                .contains(&("selectedFont".into(), Val::Str(String::new())))
        );

        // Reopen with both fonts set to verify reset_code keeps main and clears mono + applyOnCodeBlocks.
        host.applied.clear();
        host.written.clear();
        fire_ui(
            &plugin,
            &mut host,
            UiEvent::SettingsPageAction { entry: PAGE_ENTRY },
        );
        fire_ui(
            &plugin,
            &mut host,
            UiEvent::ModalAction {
                modal: &modal_id,
                action: "reset_code",
            },
        );
        assert_eq!(
            host.applied[0].main,
            Some(FontPack {
                family: String::new(),
                slug: inter_slug,
                files: Vec::new(),
            })
        );
        assert_eq!(host.applied[0].mono, None);
        assert!(
            host.written
                .contains(&("monoFont".into(), Val::Str(String::new())))
        );
        assert!(
            host.written
                .contains(&("applyOnCodeBlocks".into(), Val::Bool(false)))
        );

        // Reopen with both fonts set to verify reset_all clears everything.
        host.applied.clear();
        host.written.clear();
        fire_ui(
            &plugin,
            &mut host,
            UiEvent::SettingsPageAction { entry: PAGE_ENTRY },
        );
        fire_ui(
            &plugin,
            &mut host,
            UiEvent::ModalAction {
                modal: &modal_id,
                action: "reset_all",
            },
        );
        assert_eq!(
            host.applied[0],
            FontUpdate {
                main: None,
                mono: None
            }
        );
        assert!(
            host.written
                .contains(&("selectedFont".into(), Val::Str(String::new())))
        );
        assert!(
            host.written
                .contains(&("monoFont".into(), Val::Str(String::new())))
        );
        assert!(
            host.written
                .contains(&("applyOnCodeBlocks".into(), Val::Bool(false)))
        );
        assert!(host.fetch_calls.is_empty());
    }

    #[test]
    fn download_failure_preserves_prior_font_and_shows_alert() {
        let plugin = FontLoader::new();
        let bad_css = r#"@font-face { src: url(https://fonts.gstatic.com/s/bad/v1/font.woff2); }"#;
        let url = "https://fonts.googleapis.com/css2?family=BadFont:wght@300;400;500;600;700&display=swap";
        let mut host = FakeHost::default()
            .with_modals()
            .with_setting("selectedFont", Val::Str("Inter".into()))
            .with_fetch_text("GET", url, 200, bad_css);

        fire_ui(
            &plugin,
            &mut host,
            UiEvent::SettingsPageAction { entry: PAGE_ENTRY },
        );
        let modal_id = last_modal(&host).id.clone();

        fire_ui(
            &plugin,
            &mut host,
            UiEvent::ModalField {
                modal: &modal_id,
                field: "query",
                value: "BadFont",
            },
        );
        fire_ui(
            &plugin,
            &mut host,
            UiEvent::ModalAction {
                modal: &modal_id,
                action: "apply_exact",
            },
        );

        assert!(host.applied.is_empty());
        assert!(host.written.is_empty());
        let modal = last_modal(&host);
        assert!(modal.body.iter().any(|item| matches!(
            item,
            ModalItem::Alert(text) if text.contains("woff2")
        )));
        assert!(modal.body.iter().any(|item| matches!(
            item,
            ModalItem::Muted(text) if text.contains("Inter")
        )));
    }

    #[test]
    fn apply_family_refuses_when_other_configured_slot_is_uncached() {
        let plugin = FontLoader::new();
        let mut host = FakeHost::default()
            .with_modals()
            .with_setting("selectedFont", Val::Str("Inter".into()))
            .with_setting("monoFont", Val::Str("JetBrains Mono".into()));

        fire_ui(
            &plugin,
            &mut host,
            UiEvent::SettingsPageAction { entry: PAGE_ENTRY },
        );
        let modal_id = last_modal(&host).id.clone();

        // Applying UI font fails before downloading when configured code font is uncached.
        fire_ui(
            &plugin,
            &mut host,
            UiEvent::ModalField {
                modal: &modal_id,
                field: "query",
                value: "Roboto",
            },
        );
        fire_ui(
            &plugin,
            &mut host,
            UiEvent::ModalAction {
                modal: &modal_id,
                action: "apply_exact",
            },
        );
        assert!(host.fetch_calls.is_empty());
        assert!(host.applied.is_empty());
        assert!(host.written.is_empty());
        assert!(last_modal(&host).body.iter().any(|item| matches!(
            item,
            ModalItem::Alert(text) if text.contains("JetBrains Mono")
        )));

        // Applying code font fails before downloading when configured UI font is uncached.
        fire_ui(
            &plugin,
            &mut host,
            UiEvent::ModalAction {
                modal: &modal_id,
                action: "target:1",
            },
        );
        fire_ui(
            &plugin,
            &mut host,
            UiEvent::ModalField {
                modal: &modal_id,
                field: "query",
                value: "Fira Code",
            },
        );
        fire_ui(
            &plugin,
            &mut host,
            UiEvent::ModalAction {
                modal: &modal_id,
                action: "apply_exact",
            },
        );
        assert!(host.fetch_calls.is_empty());
        assert!(host.applied.is_empty());
        assert!(host.written.is_empty());
        assert!(last_modal(&host).body.iter().any(|item| matches!(
            item,
            ModalItem::Alert(text) if text.contains("Inter")
        )));
    }

    #[test]
    fn toggle_code_refuses_when_selected_font_is_uncached() {
        let plugin = FontLoader::new();
        for initial in [false, true] {
            let mut host = FakeHost::default()
                .with_modals()
                .with_setting("selectedFont", Val::Str("Inter".into()))
                .with_setting("applyOnCodeBlocks", Val::Bool(initial));

            fire_ui(
                &plugin,
                &mut host,
                UiEvent::SettingsPageAction { entry: PAGE_ENTRY },
            );
            let modal_id = last_modal(&host).id.clone();

            fire_ui(
                &plugin,
                &mut host,
                UiEvent::ModalAction {
                    modal: &modal_id,
                    action: "toggle_code",
                },
            );
            assert!(host.applied.is_empty());
            assert!(host.written.is_empty());
            let expected_state = if initial { "On" } else { "Off" };
            let modal = last_modal(&host);
            assert!(modal.body.iter().any(|item| matches!(
                item,
                ModalItem::Alert(text) if text.contains("Inter")
            )));
            assert!(modal.body.iter().any(|item| matches!(
                item,
                ModalItem::Muted(text) if text.contains(expected_state)
            )));
        }

        // Toggling with no configured fonts still saves the preference without applying.
        let mut empty_host = FakeHost::default().with_modals();
        fire_ui(
            &plugin,
            &mut empty_host,
            UiEvent::SettingsPageAction { entry: PAGE_ENTRY },
        );
        let modal_id = last_modal(&empty_host).id.clone();
        fire_ui(
            &plugin,
            &mut empty_host,
            UiEvent::ModalAction {
                modal: &modal_id,
                action: "toggle_code",
            },
        );
        assert!(empty_host.applied.is_empty());
        assert_eq!(
            empty_host.written,
            vec![("applyOnCodeBlocks".into(), Val::Bool(true))]
        );
    }

    #[test]
    fn reset_refuses_when_kept_slot_is_uncached_and_reset_all_always_succeeds() {
        let plugin = FontLoader::new();
        let mut host = FakeHost::default()
            .with_modals()
            .with_setting("selectedFont", Val::Str("Inter".into()))
            .with_setting("monoFont", Val::Str("JetBrains Mono".into()))
            .with_setting("applyOnCodeBlocks", Val::Bool(true));

        fire_ui(
            &plugin,
            &mut host,
            UiEvent::SettingsPageAction { entry: PAGE_ENTRY },
        );
        let modal_id = last_modal(&host).id.clone();

        fire_ui(
            &plugin,
            &mut host,
            UiEvent::ModalAction {
                modal: &modal_id,
                action: "reset_ui",
            },
        );
        assert!(host.applied.is_empty());
        assert!(host.written.is_empty());
        assert!(last_modal(&host).body.iter().any(|item| matches!(
            item,
            ModalItem::Alert(text) if text.contains("JetBrains Mono")
        )));

        fire_ui(
            &plugin,
            &mut host,
            UiEvent::ModalAction {
                modal: &modal_id,
                action: "reset_code",
            },
        );
        assert!(host.applied.is_empty());
        assert!(host.written.is_empty());
        assert!(last_modal(&host).body.iter().any(|item| matches!(
            item,
            ModalItem::Alert(text) if text.contains("Inter")
        )));

        fire_ui(
            &plugin,
            &mut host,
            UiEvent::ModalAction {
                modal: &modal_id,
                action: "reset_all",
            },
        );
        assert_eq!(
            host.applied,
            vec![FontUpdate {
                main: None,
                mono: None
            }]
        );
        assert!(
            host.written
                .contains(&("selectedFont".into(), Val::Str(String::new())))
        );
        assert!(
            host.written
                .contains(&("monoFont".into(), Val::Str(String::new())))
        );
        assert!(
            host.written
                .contains(&("applyOnCodeBlocks".into(), Val::Bool(false)))
        );
    }

    #[test]
    fn settings_and_i18n_specs_are_registered() {
        assert!(crate::settings::KNOWN.contains(&PLUGIN_ID));
        let specs = crate::settings::specs(PLUGIN_ID);
        let keys: Vec<&str> = specs.iter().map(|s| s.key.as_str()).collect();
        assert_eq!(keys, vec!["selectedFont", "applyOnCodeBlocks", "monoFont"]);
        assert!(
            crate::builtin()
                .iter()
                .any(|p| p.manifest().id == PLUGIN_ID)
        );
        for lang in ["en", "ru"] {
            assert!(
                crate::I18N
                    .iter()
                    .any(|(id, l, _)| *id == PLUGIN_ID && *l == lang),
                "missing {lang} bundle for {PLUGIN_ID}"
            );
        }
    }
}
