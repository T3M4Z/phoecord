//! A bounded, pageable tab strip. The worker resolves labels and produces this
//! immutable description. GPUI sees only the visible page and its controls.

use super::personal::{Part, Switcher};
use super::{Action, LIMIT, Route, Tab, Tabs};
use phoecord_i18n::PluginStrings;
use phoecord_plugins::channel_tabs::{self as plugin, ID};
use phoecord_transport::{config::Config, phoenix_store::channels::Channel};
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Options {
    pub hub: bool,
    pub fit: bool,
    pub bindings: super::keys::Bindings,
    pub viewport: usize,
    pub hide_nav: bool,
    pub hide_fav: bool,
    pub privacy: bool,
    pub open_new: bool,
    pub menu_click: MenuClick,
    pub restore: bool,
    pub unread: bool,
    pub compact: bool,
    pub drag_list: bool,
    pub quick_save: bool,
    pub compact_pins: bool,
    pub diagnostics: bool,
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub enum MenuClick {
    #[default]
    Ctrl,
    CtrlShift,
    Off,
}

impl MenuClick {
    #[cfg(any(windows, test))]
    pub fn chord(self) -> Option<&'static str> {
        match self {
            Self::Ctrl => Some(plugin::MENU_CLICKS[0]),
            Self::CtrlShift => Some(plugin::MENU_CLICKS[1]),
            Self::Off => None,
        }
    }

    #[cfg(any(windows, test))]
    pub fn matches(self, ctrl: bool, shift: bool) -> bool {
        ctrl && matches!((self, shift), (Self::Ctrl, false) | (Self::CtrlShift, true))
    }
}

impl Options {
    pub fn from_config(config: &Config) -> Self {
        let read = |(name, default, _): plugin::Toggle| {
            config
                .plugins
                .get(ID)
                .and_then(|t| t.get(name))
                .and_then(|v| v.as_bool())
                .unwrap_or(default)
        };
        Self {
            viewport: 0,
            hub: read(plugin::HUB),
            fit: read(plugin::FIT),
            bindings: super::keys::Bindings::load(config),
            hide_nav: !read(plugin::NAV),
            hide_fav: !read(plugin::FAV_BAR),
            privacy: read(plugin::PRIVACY),
            open_new: read(plugin::OPEN_NEW),
            menu_click: match config
                .plugins
                .get(ID)
                .and_then(|t| t.get(plugin::MENU_CLICK))
            {
                None => MenuClick::Ctrl,
                Some(v) => match v.as_str() {
                    Some("Ctrl") => MenuClick::Ctrl,
                    Some("Ctrl+Shift") => MenuClick::CtrlShift,
                    _ => MenuClick::Off,
                },
            },
            restore: read(plugin::RESTORE),
            unread: read(plugin::UNREAD),
            compact: read(plugin::COMPACT),
            drag_list: read(plugin::DRAG_LIST),
            quick_save: read(plugin::QUICK_SAVE),
            compact_pins: read(plugin::COMPACT_PINS),
            diagnostics: read(plugin::TRACE),
        }
    }

    fn width(self, book: &super::Book) -> usize {
        let rails = book.rails.len();
        let extra = extras(book, self).1;
        if self.viewport > 0 {
            (self
                .viewport
                .saturating_sub(349 + extra + rails * 10 + usize::from(self.hub) * 32)
                / 100)
                .clamp(1, 32)
        } else if self.compact {
            5
        } else {
            3
        }
    }
}

// Shared by the worker, snapshots and menu drafts. Locale changes rebuild Labels.
pub const MENU_KEYS: &[&str] = &[
    "duplicate",
    "add-fav",
    "remove-fav",
    "minimize",
    "expand",
    "pin",
    "unpin",
    "close",
    "others",
    "right",
    "reopen",
    "left",
    "new-group",
    "rename",
    "delete",
    "move-to",
    "ungroup",
    "open-all",
    "move-left",
    "move-right",
    "name",
    "save",
    "cancel",
    "background",
    "close-menu",
    "empty",
    "new-fav-group",
    "more-items",
    "add-group",
    "color",
    "icon",
    "standard",
    "divider",
    "remove-divider",
    "blue",
    "sky",
    "green",
    "gold",
    "red",
    "purple",
    "folder",
    "star",
    "game",
    "pin",
    "clock",
    "tag",
    "pin-help",
    "edit",
    "foreground",
    "import",
    "erase",
    "error",
    "brush",
    "sub",
    "inside",
    "up",
    "down",
    "dissolve",
    "hint",
    "save-current",
    "remove-all",
    "copy-to",
    "root-add",
    "root-remove",
    "drag-list",
    "clear-art",
    "confirm",
    "library",
    "keep",
    "discard",
    "undo",
    "redo",
    "full-icons",
    "confirm-delete",
    "keep-pin",
    "delete-art",
    "only-art",
    "skip-group",
    "quick-save",
    "open-many",
    "rail",
    "arrange",
    "create-in",
    "manage",
    "designer",
    "tab-kind",
    "bookmark-kind",
    "rule-kind",
    "multi-kind",
    "bars-kind",
    "description",
    "visible",
    "action-icon",
    "section",
    "nest",
    "preview",
    "drag-order",
    "delete-many",
    "active-new",
    "no-switch",
    "hide-note",
    "cancel-change",
    "copy-many",
    "title",
    "remove-tree",
    "tab-set",
    "save-set",
    "full-set",
    "close-selected",
    "reset-menu",
    "commands",
    "sample-menu",
    "reset-item",
    "submenu",
    "pick-context",
    "auto-color",
    "find-icon",
    "built-in",
    "shown",
    "selected-action",
    "hub",
    "personal",
    "transfer",
    "search",
    "all",
    "spaces",
    "workspace",
    "tools",
    "history",
    "nothing",
    "create-space",
    "clone-space",
    "edit-space",
    "remove-space",
    "move-tab",
    "copy-tab",
    "reset-chat",
    "sort-tabs",
    "undo-loss",
    "export",
    "inspect",
    "previous-file",
    "replace",
    "cancel-import",
    "confirm-action",
    "hint-hub",
    "current",
    "shared",
    "cache",
    "data",
    "name-item",
    "set-submenu",
    "reset-one",
    "branch-name",
    "count-tabs",
    "count-saved",
    "count-folders",
    "folder-space",
    "space-folder",
    "make-copy",
    "space-ready",
    "folder-ready",
    "too-many",
    "background-space",
    "one-per-chat",
    "back-results",
    "create-shelf",
    "find-bookmark",
    "find-space",
    "find-action",
    "find-closed",
    "no-history",
    "no-saved",
    "clear-search",
    "details-help",
    "folder-detail",
    "switch-here",
    "active-tab",
    "no-room",
    "delete-folder",
    "dissolve-many",
    "keep-contents",
    "shelf-mode",
    "shared-only",
    "local-only",
    "combined",
    "shelf-transfer",
    "shared-root",
    "shelf-move",
    "shelf-copy",
    "shelf-keep",
    "manage-item",
    "local-new",
    "shared-new",
    "undo-library",
    "shelf-done",
    "delete-count",
    "customize",
    "profile-tab",
    "scope-here",
    "inherit",
    "bar-width",
    "bar-density",
    "bar-switch",
    "bar-hidden",
    "bar-icons",
    "bar-names",
    "bar-list",
    "bar-fit",
    "bar-activity",
    "bar-menu",
    "bar-yes",
    "bar-no",
    "bar-own",
    "part-search",
    "part-spaces",
    "part-nav",
    "part-tabs",
    "part-add",
    "part-history",
    "part-studio",
    "part-gap",
    "part-rule",
    "bar-arrange",
    "bar-prefs",
    "bar-reset",
    "bar-drag",
    "bar-show",
    "bar-factory",
    "bar-local",
    "bar-profile",
    "bar-here",
    "labels",
    "appearance",
    "placement",
    "auto-name",
    "main-level",
    "add-branch",
    "bar-details",
    "bar-line",
    "bar-reset-menu",
    "bar-reset-row",
    "bar-label",
    "bar-color",
    "bar-next",
    "where-chat",
    "previous-chat",
    "scope-toggle",
    "scope-follow",
    "scope-profile",
    "scope-local",
    "reveal",
    "show-root",
    "drag-copy",
    "drag-local",
    "drag-shared",
    "drag-save",
    "drag-limit",
    "drag-open",
    "drag-local-one",
    "drag-shared-one",
    "scope-override",
    "drag-saved",
    "drag-move",
    "drag-mixed",
    "drag-mixed-all",
    "drag-copy-tabs",
    "drag-scope",
    "drag-global",
    "see-chat",
    "menu-gesture",
    "quick-open",
    "menu-click-option-Ctrl",
    "menu-click-option-Ctrl-Shift",
    "menu-click-option-Off",
];
pub struct Labels {
    menu: std::sync::Arc<[String]>,
    strings: PluginStrings,
    language: String,
}

impl Labels {
    pub fn new(language: String) -> Self {
        let strings = PluginStrings::new();
        for &(plugin, lang, ftl) in phoecord_plugins::I18N {
            if plugin == ID {
                strings.set(plugin, lang, ftl);
            }
        }
        let menu = MENU_KEYS
            .iter()
            .map(|k| strings.t(ID, &language, &format!("channel-tabs-{k}"), &[]))
            .collect();
        Self {
            strings,
            language,
            menu,
        }
    }

    pub fn get(&self, key: &str) -> String {
        self.strings.t(ID, &self.language, key, &[])
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Control {
    Space(u8),
    Spaces,
    Studio,
    History,
    Gap,
    Rule,
    Hub,
    CloseCurrent,
    Folder(u8),
    Divider(u8),
    CycleFavorites,
    Favorite,
    OpenFavorite(u8),
    Back,
    Forward,
    Previous,
    Next,
    More,
    Edit(Action),
}

impl Control {
    /// GPUI click listener storage is bounded and shared by all plugins.
    /// Reserve three keys per slot plus controls and one key per favorite, regardless of tab names.
    pub fn key(self) -> usize {
        use Action::*;
        let base = 3 * usize::from(LIMIT);
        match self {
            Self::Space(i) => base + 47 + i as usize,
            Self::Spaces => base + 59,
            Self::Studio => base + 60,
            Self::History => base + 61,
            Self::Gap => base + 62,
            Self::Rule => base + 13,
            Self::Hub => base + 46,
            Self::CloseCurrent => base + 63,
            Self::Divider(i) => base + 96 + usize::from(i),
            Self::Folder(i) => base + 64 + usize::from(i),
            Self::CycleFavorites => base + 13 + usize::from(LIMIT),
            Self::Favorite => base + 12,
            Self::OpenFavorite(i) => base + 160 + usize::from(i),
            Self::Back => base + 10,
            Self::Forward => base + 11,
            Self::Previous => base,
            Self::Next => base + 1,
            Self::More => base + 2,
            Self::Edit(action) => match action {
                Select(s) => usize::from(s) * 3,
                Close(s) => usize::from(s) * 3 + 1,
                Unpin(s) => usize::from(s) * 3 + 2,
                Duplicate => base + 3,
                Pin => base + 4,
                Left => base + 5,
                Right => base + 6,
                CloseOthers => base + 7,
                CloseRight => base + 8,
                Reopen => base + 9,
            },
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Button {
    pub control: Control,
    pub label: String,
    pub active: bool,
}

impl Button {
    pub(crate) fn new(control: Control, label: impl Into<String>) -> Self {
        Self {
            control,
            label: label.into(),
            active: false,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Panel {
    pub language: String,
    pub activity: bool,
    pub base: Options,
    pub tab_width: u16,
    pub named_spaces: bool,
    pub passive: bool,
    pub names: HashMap<Route, (String, String)>,
    pub looks: HashMap<usize, super::Group>,
    pub badges: HashMap<u64, (u32, bool)>,
    pub previous_chat: Option<(usize, u8, Route)>,
    pub can_undo: bool,
    pub import: Option<(usize, usize, usize, usize)>,
    pub fit: bool,
    pub hide_fav: bool,
    pub drag_list: bool,
    pub quick_save: bool,
    pub can_reopen: bool,
    pub styles: Vec<(Option<u32>, u8)>,
    pub pixels: Vec<Vec<u32>>,
    pub bindings: super::keys::Bindings,
    pub viewport: usize,
    pub minimized: Vec<u8>,
    pub menu: std::sync::Arc<[String]>,
    pub icons: HashMap<Route, String>,
    pub routes: HashMap<usize, Route>,
    pub group_dms: std::collections::HashSet<Route>,
    pub compact: bool,
    pub favorites: Vec<Button>,
    pub favorite_widths: Vec<usize>,
    pub second_row: Option<usize>,
    pub folders: Vec<Button>,
    pub all_favs: Vec<Button>,
    pub private: bool,
    pub nav: Vec<Button>,
    pub strip: Vec<Button>,
    /// Non-interactive labels for a drag selection spanning pages.
    pub off_page: Vec<Button>,
    pub tools: Vec<Button>,
    pub notice: Option<String>,
}

/// Estimate advances off the UI thread. GPUI clips the final run as well.
pub fn advance(c: char, font: f32) -> f32 {
    font * match c {
        'i' | 'l' | '!' | '.' | ',' | ' ' | '|' => 0.34,
        'W' | 'M' | 'Ш' | 'Щ' | 'Ж' | '@' => 0.94,
        _ if c as u32 >= 0x2e80 => 1.,
        _ if c.is_uppercase() => 0.72,
        _ => 0.58,
    }
}

// Switchers collapse to a single list before the strip loses its last tab.
fn extras(b: &super::Book, o: Options) -> (Switcher, usize) {
    let layout = b.arrangement();
    if o.privacy || o.viewport == 0 {
        return (Switcher::Hidden, 0);
    }
    let mut budget = o
        .viewport
        .saturating_sub(449 + b.rails.len() * 10 + usize::from(o.hub) * 32);
    let initial = budget;
    let n = b.others.len() + 1;
    let style = if layout.shows(Part::Spaces) {
        b.switcher()
    } else {
        Switcher::Hidden
    };
    let (actual, cost) = match style {
        Switcher::Hidden => (Switcher::Hidden, 0),
        Switcher::Names if budget >= n * 116 => (Switcher::Names, n * 116),
        Switcher::Names | Switcher::Icons if budget >= n * 32 => (Switcher::Icons, n * 32),
        _ => (Switcher::List, 32),
    };
    budget = budget.saturating_sub(cost);
    for (p, w) in [(Part::Studio, 32), (Part::History, 32), (Part::Rule, 10)] {
        if layout.shows(p) && budget >= w {
            budget -= w;
        }
    }
    (actual, (initial - budget).max(cost))
}
impl Panel {
    fn compose(&mut self, b: &super::Book, o: Options, data: &HashMap<Route, Channel>) {
        use Control::*;
        let layout = b.arrangement();
        if layout == Default::default() && b.switcher() == Switcher::Hidden {
            return;
        }
        let (mode, extra) = extras(b, o);
        let mut credit = extra;
        let n = b.others.len() + 1;
        self.named_spaces = mode == Switcher::Names;
        let mut spaces = vec![];
        match mode {
            Switcher::List => {
                spaces.push(Button::new(Spaces, "▾"));
                credit -= 32;
            }
            Switcher::Hidden => {}
            _ => {
                for i in 0..n {
                    let (g, tabs) = b.space(i);
                    let c = Space(i as u8);
                    let mut style = g.clone();
                    let unread = o.unread
                        && tabs.iter().any(|t| {
                            data.get(&t.route)
                                .is_some_and(|c| c.unread || c.mentions > 0)
                        });
                    let name = if self.named_spaces && !g.name.is_empty() {
                        g.name.clone()
                    } else {
                        (i + 1).to_string()
                    };
                    style.name.clear();
                    self.looks.insert(c.key(), style);
                    spaces.push(Button {
                        control: c,
                        label: if unread { format!("•{name}") } else { name },
                        active: i == b.current,
                    });
                }
                credit -= n * if self.named_spaces { 116 } else { 32 };
            }
        }
        let mut extra_buttons = vec![];
        for (part, c, text, cost) in [
            (Part::Studio, Studio, "⚙", 32),
            (Part::History, History, "↶", 32),
            (Part::Rule, Rule, "", 10),
        ] {
            if layout.shows(part) && credit >= cost {
                extra_buttons.push((part, Button::new(c, text)));
                credit -= cost;
            }
        }
        let mut buttons = std::mem::take(&mut self.nav);
        let mut tabs = std::mem::take(&mut self.strip);
        let create = tabs
            .last()
            .is_some_and(|v| v.control == Edit(Action::Duplicate))
            .then(|| tabs.pop().unwrap());
        for p in layout.order {
            if !layout.shows(p) {
                continue;
            }
            match p {
                Part::Search => self
                    .strip
                    .extend(buttons.extract_if(.., |v| v.control == Hub)),
                Part::Navigation => self
                    .strip
                    .extend(buttons.extract_if(.., |v| v.control != Hub)),
                Part::Spaces => self.strip.append(&mut spaces),
                Part::Tabs => self.strip.append(&mut tabs),
                Part::Create => self.strip.extend(create.clone()),
                Part::Gap => self.strip.push(Button::new(Gap, "")),
                _ => self.strip.extend(
                    extra_buttons
                        .iter()
                        .filter(|x| x.0 == p)
                        .map(|x| x.1.clone()),
                ),
            }
        }
    }

    pub fn artwork(&self, c: Control) -> Option<&[u32]> {
        if let Some(g) = self.looks.get(&c.key()) {
            return (g.pixels.len() == 100).then_some(g.pixels.as_slice());
        }
        let Control::Folder(i) = c else { return None };
        self.pixels
            .get(i as usize)
            .filter(|v| v.len() == 100)
            .map(Vec::as_slice)
    }
    pub fn decoration(
        &self,
        control: Control,
    ) -> (Option<u32>, Option<(&'static str, &'static str)>) {
        if let Some(g) = self.looks.get(&control.key()) {
            return (
                g.tint(),
                g.icon
                    .checked_sub(1)
                    .and_then(|i| super::SYMBOLS.get(i as usize))
                    .copied(),
            );
        }
        let Control::Folder(index) = control else {
            return (None, None);
        };
        let Some(&(color, icon)) = self.styles.get(index as usize) else {
            return (None, None);
        };
        (
            color,
            icon.checked_sub(1)
                .and_then(|i| super::SYMBOLS.get(i as usize))
                .copied(),
        )
    }

    pub fn fav_font(&self, b: &Button) -> f32 {
        if self.compact || matches!(b.control, Control::Folder(_)) {
            12.
        } else {
            13.
        }
    }

    // Wrap at a cell boundary. Cap at two rows so large collections leave
    // room for chat. Reserve a page control only when actually needed.
    fn layout(&mut self, entries: &[Button], page: usize) {
        let space = if self.viewport == 0 {
            680
        } else {
            self.viewport.saturating_sub(6).max(64)
        };
        let widths: Vec<_> = entries
            .iter()
            .map(|b| {
                if matches!(b.control, Control::Divider(_)) {
                    return 14;
                }
                let text: f32 = b.label.chars().map(|c| advance(c, self.fav_font(b))).sum();
                let image = if self
                    .routes
                    .get(&b.control.key())
                    .is_some_and(|r| self.icons.contains_key(r))
                    && self.decoration(b.control).1.is_none()
                    && self.artwork(b.control).is_none()
                {
                    26
                } else if self.routes.contains_key(&b.control.key())
                    || matches!(b.control, Control::Folder(_))
                    || self.decoration(b.control).1.is_some()
                    || self.artwork(b.control).is_some()
                {
                    20
                } else {
                    0
                };
                (text.ceil() as usize + 12 + image)
                    .clamp(24, 220)
                    .min(space)
            })
            .collect();
        let pack = |paged: bool| {
            let mut pages = Vec::new();
            let mut first = 0;
            let mut split = None;
            let mut used = if paged { 26 } else { 0 };
            for (i, w) in widths.iter().enumerate() {
                if used + w > space {
                    if split.is_some() || self.viewport == 0 && i > first {
                        pages.push((first, i, split));
                        first = i;
                        split = None;
                        used = 26;
                    }
                    if used + w > space {
                        split = Some(i);
                        used = 0;
                    }
                }
                used += w;
            }
            pages.push((first, entries.len(), split));
            pages
        };
        let mut pages = pack(false);
        if pages.len() > 1 {
            pages = pack(true);
            self.favorites
                .push(Button::new(Control::CycleFavorites, "»"));
            self.favorite_widths.push(26);
        }
        let (first, last, split) = pages[page % pages.len()];
        self.second_row = split.map(|i| i - first + self.favorites.len());
        self.favorites.extend_from_slice(&entries[first..last]);
        self.favorite_widths.extend_from_slice(&widths[first..last]);
    }

    pub fn favorite_rows(&self) -> impl Iterator<Item = usize> {
        std::iter::once(0)
            .chain(self.second_row)
            .filter(|i| *i < self.favorites.len())
    }

    pub fn cells(&self, start: usize) -> impl Iterator<Item = (&Button, f32)> {
        let end = if start == 0 {
            self.second_row.unwrap_or(self.favorites.len())
        } else {
            self.favorites.len()
        };
        self.favorites[start..end]
            .iter()
            .zip(self.favorite_widths[start..end].iter().map(|w| *w as f32))
    }

    pub fn visible(&self) -> impl Iterator<Item = &Button> {
        let menu = !self.tools.is_empty();
        self.nav
            .iter()
            .filter(move |_| !menu)
            .chain(
                self.strip
                    .iter()
                    .filter(move |b| !menu || b.control == Control::More),
            )
            .chain(&self.tools)
    }
    pub fn control(&self, key: usize) -> Option<Control> {
        self.visible()
            .chain(&self.favorites)
            .map(|b| b.control)
            .find(|c| c.key() == key)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gesture {
    Move(u8),
    Close,
    Pin,
    Minimize,
    Duplicate,
    Favorite,
    Reopen,
    Left,
    Right,
    Others,
}

#[derive(Debug, Default)]
pub struct Bar {
    first: usize,
    pub(crate) favorite_page: usize,
    expanded: bool,
}

impl Bar {
    pub fn reveal(&mut self, tabs: &Tabs, slot: Option<u8>, options: Options) {
        let width = tabs.book.resolve(options).width(&tabs.book);
        let max = tabs.book.tabs.len().saturating_sub(width);
        self.first = self.first.min(max);
        if let Some(i) = slot.and_then(|s| tabs.book.index(s)) {
            if i < self.first {
                self.first = i;
            } else if i >= self.first + width {
                self.first = i + 1 - width;
            }
        }
    }

    pub fn gesture(
        &mut self,
        slot: u8,
        op: Gesture,
        tabs: &mut Tabs,
        options: Options,
    ) -> Option<Route> {
        let i = tabs.book.index(slot)?;
        let tab = tabs.book.tabs[i];
        match op {
            Gesture::Move(dest) => {
                let to = tabs.book.index(dest)?;
                tabs.book.tabs.remove(i);
                tabs.book.tabs.insert(to, tab);
            }
            Gesture::Close => return self.press(Control::Edit(Action::Close(slot)), tabs, options),
            Gesture::Pin => tabs.book.tabs[i].pinned = !tab.pinned,
            Gesture::Minimize => tabs.book.tabs[i].minimized = !tab.minimized,
            Gesture::Duplicate => {
                let copy = tabs.book.insert(tab.route, i + 1, false)?;
                return self.press(Control::Edit(Action::Select(copy)), tabs, options);
            }
            Gesture::Favorite => {
                tabs.book.toggle_root(tab.route);
            }
            Gesture::Reopen => return self.press(Control::Edit(Action::Reopen), tabs, options),
            Gesture::Left | Gesture::Right | Gesture::Others => {
                let removed = tabs.active().is_some_and(|a| {
                    a != slot
                        && tabs.book.tab(a).is_some_and(|t| !t.pinned)
                        && tabs.book.index(a).is_some_and(|j| {
                            op == Gesture::Others || (j < i) == (op == Gesture::Left)
                        })
                });
                for j in (0..tabs.book.tabs.len()).rev() {
                    if j != i
                        && !tabs.book.tabs[j].pinned
                        && (op == Gesture::Others || (j < i) == (op == Gesture::Left))
                    {
                        tabs.remove(j);
                    }
                }
                if removed {
                    return self.press(Control::Edit(Action::Select(slot)), tabs, options);
                }
            }
        }
        self.reveal(tabs, Some(slot), options);
        None
    }
    pub fn press(&mut self, control: Control, tabs: &mut Tabs, options: Options) -> Option<Route> {
        let width = tabs.book.resolve(options).width(&tabs.book);
        match control {
            Control::CloseCurrent => {
                return self.press(Control::Edit(Action::Close(tabs.active()?)), tabs, options);
            }
            Control::Folder(_) | Control::Divider(_) => return None,
            Control::CycleFavorites => {
                self.favorite_page = self.favorite_page.wrapping_add(1);
            }
            Control::Favorite => {
                let route = tabs.book.tab(tabs.active()?)?.route;
                tabs.book.toggle_root(route);
                self.expanded = false;
            }
            Control::OpenFavorite(i) => {
                let route = *tabs.book.favorites.get(usize::from(i))?;
                let slot = tabs.background(route)?;
                return self.press(Control::Edit(Action::Select(slot)), tabs, options);
            }
            Control::Back | Control::Forward => {
                let book = &tabs.book;
                let index = book.index(tabs.pending.or(tabs.active())?)?;
                let count = book.tabs.len();
                let step = if control == Control::Back {
                    count - 1
                } else {
                    1
                };
                let slot = book.tabs[(index + step) % count].slot;
                return self.press(Control::Edit(Action::Select(slot)), tabs, options);
            }
            Control::Previous => self.first = self.first.saturating_sub(width),
            Control::Next => {
                self.first = (self.first + width).min(tabs.book.tabs.len().saturating_sub(width))
            }
            Control::Hub
            | Control::Space(_)
            | Control::Spaces
            | Control::History
            | Control::Studio
            | Control::Gap
            | Control::Rule => {}
            Control::More => self.expanded = !self.expanded,
            Control::Edit(action) => {
                let background_edit = matches!(
                    action,
                    Action::Unpin(slot) | Action::Close(slot) if tabs.active() != Some(slot)
                );
                if !matches!(action, Action::Left | Action::Right | Action::Pin) {
                    self.expanded = false;
                }
                let request = tabs.apply(action);
                // Keep the current page while removing an old background
                // tab, including the two separate clicks to unpin and close.
                let reveal = if background_edit {
                    None
                } else {
                    tabs.pending.or(tabs.active())
                };
                self.reveal(tabs, reveal, options);
                return request;
            }
        }
        None
    }

    pub fn panel(
        &self,
        tabs: &Tabs,
        options: Options,
        labels: &Labels,
        data: &HashMap<Route, Channel>,
        notice: Option<String>,
    ) -> Panel {
        use Action::*;
        use Control::*;
        let active = tabs.active();
        let width = tabs.book.resolve(options).width(&tabs.book);
        let base = options;
        let options = tabs.book.resolve(base);
        let mut panel = Panel {
            language: labels.language.clone(),
            activity: options.unread,
            base,
            tab_width: tabs.book.tab_width(),
            fit: options.fit,
            bindings: options.bindings,
            viewport: options.viewport,
            private: options.privacy,
            minimized: tabs
                .book
                .tabs
                .iter()
                .filter(|t| t.minimized || (options.compact_pins && t.pinned))
                .map(|t| t.slot)
                .collect(),
            menu: labels.menu.clone(),
            hide_fav: options.hide_fav,
            drag_list: options.drag_list,
            quick_save: options.quick_save,
            can_reopen: tabs.can_reopen(),
            compact: options.compact,
            notice,
            ..Panel::default()
        };
        let mut entries = Vec::new();
        if options.viewport > 0 {
            for (i, g) in tabs.book.groups.iter().enumerate() {
                panel.pixels.push(if options.privacy {
                    vec![]
                } else {
                    g.pixels.clone()
                });
                panel.styles.push(if options.privacy {
                    (None, 0)
                } else {
                    (g.tint(), g.icon)
                });
                let name = if options.privacy {
                    "••••".into()
                } else {
                    g.name.clone()
                };
                let mut mentions = 0u32;
                let mut unread = false;
                if options.unread && !options.privacy {
                    let mut seen = std::collections::HashSet::new();
                    for (idx, route) in tabs.book.favorites.iter().enumerate() {
                        if tabs
                            .book
                            .parent(super::Entry::Bookmark(idx as u8))
                            .is_some_and(|j| tabs.book.contains_group(i as u8, j))
                            && seen.insert(route.channel)
                            && let Some(c) = data.get(route)
                        {
                            mentions = mentions.saturating_add(c.mentions);
                            unread |= c.unread;
                        }
                    }
                }
                let badge = if mentions > 99 {
                    "99+ ".to_owned()
                } else if mentions > 0 {
                    format!("{mentions} ")
                } else if unread {
                    "• ".to_owned()
                } else {
                    String::new()
                };
                let folder = Button::new(Folder(i as u8), format!("{badge}{name}"));
                panel.folders.push(folder.clone());
                if tabs.book.parent(super::Entry::Group(i as u8)).is_none() {
                    entries.push(folder);
                }
            }
        }
        for (i, &route) in tabs.book.favorites.iter().enumerate() {
            let tab = Tab {
                route,
                slot: 0,
                pinned: false,
                minimized: false,
            };
            let name = title(
                &tabs.book,
                &tab,
                data.get(&route),
                labels,
                options,
                tabs.shown == Some(route),
                distinguish(&tab, tabs, data, options).as_deref(),
            );
            let button = Button::new(
                OpenFavorite(i as u8),
                if options.privacy {
                    "••••".to_owned()
                } else {
                    name
                },
            );
            panel.all_favs.push(button.clone());
            if options.viewport == 0 || tabs.book.parent(super::Entry::Bookmark(i as u8)).is_none()
            {
                entries.push(button);
            }
        }
        entries.retain(|b| {
            tabs.book
                .entry(b.control)
                .is_some_and(|e| tabs.book.visible_entry(e))
        });
        if options.viewport > 0 {
            let seq = tabs.book.list(None);
            for e in &seq {
                if let super::Entry::Divider(i) = e {
                    entries.push(Button::new(Divider(*i), ""));
                }
            }
            entries.sort_by_key(|b| {
                tabs.book
                    .entry(b.control)
                    .and_then(|e| seq.iter().position(|v| *v == e))
            });
        }
        if !options.privacy && tabs.book.mode() == super::Shelf::Combined {
            for b in &mut entries {
                if !matches!(b.control, Divider(_))
                    && tabs
                        .book
                        .entry(b.control)
                        .and_then(|e| tabs.book.owner(e))
                        .is_some()
                {
                    b.label.insert_str(0, "· ");
                }
            }
        }
        if options.hide_fav {
            entries.clear();
        }
        if active.is_some() && !options.hide_nav {
            panel.nav = vec![
                Button::new(Back, "‹"),
                Button::new(Forward, "›"),
                Button::new(CloseCurrent, "×"),
            ];
        }
        if options.hub && !options.privacy && options.viewport > 0 {
            panel.nav.insert(0, Button::new(Hub, "⌕"));
            let mut emblem = tabs.book.desk.clone();
            if emblem.icon == 0 && emblem.pixels.is_empty() {
                emblem.icon = 15;
            }
            panel.looks.insert(Hub.key(), emblem);
        }
        if self.first > 0 {
            panel.strip.push(Button::new(Previous, "«"));
        }
        let rails = |panel: &mut Panel, i: usize| {
            for &(id, at) in &tabs.book.rails {
                if at as usize == i {
                    panel.strip.push(Button::new(Divider(id), ""));
                }
            }
        };
        for (i, tab) in tabs.book.tabs.iter().enumerate() {
            let selected = active == Some(tab.slot);
            let detail = distinguish(tab, tabs, data, options);
            let name = title(
                &tabs.book,
                tab,
                data.get(&tab.route),
                labels,
                options,
                selected,
                detail.as_deref(),
            );
            let status = if tabs.failed == Some(tab.slot) {
                "! "
            } else {
                ""
            };
            let button = Button {
                label: format!("{status}{name}"),
                active: selected,
                control: Edit(Select(tab.slot)),
            };
            if !(self.first..self.first + width).contains(&i) {
                panel.off_page.push(button);
                continue;
            }
            rails(&mut panel, i);
            panel.strip.push(button);
            panel.strip.push(if tab.pinned {
                Button::new(Edit(Unpin(tab.slot)), "★")
            } else {
                Button::new(Edit(Close(tab.slot)), "×")
            });
        }
        if self.first + width < tabs.book.tabs.len() {
            panel.strip.push(Button::new(Next, "»"));
        } else {
            rails(&mut panel, tabs.book.tabs.len());
        }
        if tabs.book.tabs.len() < usize::from(LIMIT) && tabs.shown.is_some() {
            panel.strip.push(Button::new(Edit(Duplicate), "+"));
        }
        if options.viewport == 0 && (tabs.can_reopen() || active.is_some()) {
            panel
                .strip
                .push(Button::new(More, if self.expanded { "‹" } else { "⋯" }));
        }
        if self.expanded {
            if let Some(i) = active.and_then(|s| tabs.book.index(s)) {
                let saved = tabs.book.saved_at(tabs.book.tabs[i].route, None).is_some();
                if saved || tabs.book.favorites.len() < super::BOOKMARKS {
                    panel.tools.push(Button::new(
                        Favorite,
                        labels.get(if saved {
                            "channel-tabs-remove-fav"
                        } else {
                            "channel-tabs-add-fav"
                        }),
                    ));
                }
                let key = if tabs.book.tabs[i].pinned {
                    "channel-tabs-unpin"
                } else {
                    "channel-tabs-pin"
                };
                panel.tools.push(Button::new(Edit(Pin), labels.get(key)));
                if i > 0 {
                    panel.tools.push(Button::new(Edit(Left), "←"));
                }
                if i + 1 < tabs.book.tabs.len() {
                    panel.tools.push(Button::new(Edit(Right), "→"));
                }
                if tabs
                    .book
                    .tabs
                    .iter()
                    .any(|t| Some(t.slot) != active && !t.pinned)
                {
                    panel.tools.push(Button::new(
                        Edit(CloseOthers),
                        labels.get("channel-tabs-others"),
                    ));
                }
                if tabs.book.tabs[i + 1..].iter().any(|t| !t.pinned) {
                    panel.tools.push(Button::new(
                        Edit(CloseRight),
                        labels.get("channel-tabs-right"),
                    ));
                }
            }
            if tabs.can_reopen() {
                panel
                    .tools
                    .push(Button::new(Edit(Reopen), labels.get("channel-tabs-reopen")));
            }
        }
        if options.viewport > 0 && !options.privacy {
            panel.compose(&tabs.book, options, data);
        }
        if options.privacy {
            for b in panel
                .strip
                .iter_mut()
                .chain(&mut panel.off_page)
                .chain(&mut panel.favorites)
            {
                if matches!(b.control, Edit(Select(_)) | OpenFavorite(_)) {
                    b.label = "••••".into();
                }
            }
            panel.layout(&entries, self.favorite_page);
            return panel;
        }
        for (&r, c) in data {
            if let Some(url) = &c.icon {
                panel.icons.insert(r, url.clone());
            }
            if c.group_dm {
                panel.group_dms.insert(r);
            }
            panel.names.insert(
                r,
                (
                    c.name.clone().unwrap_or_default(),
                    c.guild_name.clone().unwrap_or_default(),
                ),
            );
            if options.unread {
                panel.badges.insert(r.channel, (c.mentions, c.unread));
            }
        }
        for button in panel
            .strip
            .iter()
            .chain(&panel.off_page)
            .chain(&panel.all_favs)
        {
            let route = match button.control {
                Edit(Select(slot)) => tabs.book.tab(slot).map(|t| t.route),
                OpenFavorite(i) => tabs.book.favorites.get(usize::from(i)).copied(),
                _ => None,
            };
            if let Some(r) = route {
                panel.routes.insert(button.control.key(), r);
                if let Some(g) = tabs.book.look(r) {
                    panel.looks.insert(button.control.key(), g.clone());
                }
            }
        }
        panel.layout(&entries, self.favorite_page);
        panel
    }
}

fn shorten(name: &str, width: usize) -> String {
    if name.chars().count() > width {
        format!(
            "{}…",
            name.chars()
                .take(width.saturating_sub(1))
                .collect::<String>()
        )
    } else {
        name.to_owned()
    }
}

/// Distinguish two servers' #general tabs even on different pages.
/// Intentional copies of the very same channel keep the same title.
fn distinguish(
    tab: &Tab,
    tabs: &Tabs,
    data: &HashMap<Route, Channel>,
    options: Options,
) -> Option<String> {
    let channel = data.get(&tab.route)?;
    let name = channel.name.as_deref()?;
    let width = if options.compact { 4 } else { 8 };
    let server = channel.guild_name.as_deref().map(|s| shorten(s, width));
    let mut duplicate = false;
    for other in &tabs.book.tabs {
        if other.route == tab.route || other.route.guild.is_some() != tab.route.guild.is_some() {
            continue;
        }
        let Some(info) = data.get(&other.route) else {
            continue;
        };
        if info.name.as_deref() != Some(name) {
            continue;
        }
        duplicate = true;
        if server.is_none() || server == info.guild_name.as_deref().map(|s| shorten(s, width)) {
            return Some(format!("{:04}", tab.route.channel % 10_000));
        }
    }
    duplicate.then_some(server).flatten()
}

fn title(
    book: &super::Book,
    tab: &Tab,
    data: Option<&Channel>,
    labels: &Labels,
    options: Options,
    selected: bool,
    detail: Option<&str>,
) -> String {
    let (marker, unknown) = if tab.route.guild.is_some() {
        ("#", "channel-tabs-unknown")
    } else {
        ("@", "channel-tabs-dm")
    };
    let name = book
        .look(tab.route)
        .map(|g| g.name.as_str())
        .filter(|s| !s.is_empty())
        .or_else(|| data.and_then(|d| d.name.as_deref()));
    let limit = if options.viewport > 0 {
        48
    } else if options.compact {
        10
    } else {
        19
    };
    let name = match name {
        Some(name) => match detail {
            Some(extra) => format!(
                "{}·{extra}",
                shorten(name, limit - extra.chars().count() - 1)
            ),
            None => shorten(name, limit),
        },
        None => format!(
            "{} · {:04}",
            labels.get(unknown),
            tab.route.channel % 10_000
        ),
    };
    let badge = match data.filter(|_| options.unread && !selected) {
        Some(d) if d.mentions > 99 => "99+ ".to_string(),
        Some(d) if d.mentions > 0 => format!("{} ", d.mentions),
        Some(d) if d.unread => "• ".to_string(),
        _ => String::new(),
    };
    format!("{badge}{marker}{name}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use Control::*;
    use std::collections::HashSet;
    fn route(n: u64) -> Route {
        Route {
            channel: 1_000_000_000_000_000_000 + n,
            guild: None,
        }
    }

    #[test]
    fn bounded_paging_and_distinct_clicks_keep_selection_visible() {
        let mut tabs = Tabs::default();
        for i in 0..10 {
            tabs.observe(route(i), true);
        }
        let mut bar = Bar::default();
        let options = Options::from_config(&Config::default());
        let labels = Labels::new("ru".into());
        let data = HashMap::new();
        bar.reveal(&tabs, tabs.active(), options);
        bar.press(More, &mut tabs, options);
        let panel = bar.panel(&tabs, options, &labels, &data, None);
        assert!(
            panel
                .strip
                .iter()
                .any(|b| b.active && b.label.contains("0009"))
        );
        assert!(panel.tools.iter().any(|b| b.label == "Закрепить"));
        let keys: HashSet<_> = panel
            .strip
            .iter()
            .chain(&panel.tools)
            .map(|b| b.control.key())
            .collect();
        assert_eq!(keys.len(), panel.strip.len() + panel.tools.len());
        assert_eq!(panel.control(Previous.key()), None);
        assert!(
            panel
                .visible()
                .all(|b| b.control == More || panel.tools.contains(b))
        );
        bar.press(More, &mut tabs, options);
        let panel = bar.panel(&tabs, options, &labels, &data, None);
        assert_eq!(panel.control(Previous.key()), Some(Previous));
        assert_eq!(panel.control(Back.key()), Some(Back));
        assert_eq!(panel.control(Next.key()), None);
        bar.press(Previous, &mut tabs, options);
        let page = bar.panel(&tabs, options, &labels, &data, None);
        assert!(page.strip.iter().all(|b| !b.active));
        assert!(page.off_page.iter().any(|b| b.active));
        assert!(
            page.off_page
                .iter()
                .all(|b| page.control(b.control.key()).is_none())
        );
        let private = bar.panel(
            &tabs,
            Options {
                privacy: true,
                ..options
            },
            &labels,
            &data,
            None,
        );
        assert!(private.off_page.iter().all(|b| b.label == "••••"));
        assert!(private.icons.is_empty());
        assert_eq!(page.control(Next.key()), Some(Next));
        assert_eq!(
            bar.press(Edit(Action::Select(5)), &mut tabs, options),
            Some(route(5))
        );
        assert_eq!(tabs.active(), Some(9));
    }

    #[test]
    fn a_full_page_of_stale_pins_can_be_cleared_without_navigating() {
        let mut tabs = Tabs::default();
        for i in 0..LIMIT {
            tabs.observe(route(i.into()), true);
            tabs.apply(Action::Pin);
        }
        tabs.observe(route(100), false);
        assert_eq!(tabs.active(), None);
        let mut bar = Bar::default();
        let options = Options::default();
        let labels = Labels::new("en".into());
        let panel =
            |bar: &Bar, tabs: &Tabs| bar.panel(tabs, options, &labels, &HashMap::new(), None);
        let star = Edit(Action::Unpin(1));
        let close = Edit(Action::Close(1));
        assert_ne!(star.key(), close.key());
        let page = panel(&bar, &tabs);
        assert_eq!(page.control(star.key()), Some(star));
        assert_eq!(page.control(close.key()), None);
        assert_eq!(bar.press(star, &mut tabs, options), None);
        let page = panel(&bar, &tabs);
        assert_eq!(page.control(star.key()), None);
        assert_eq!(page.control(close.key()), Some(close));
        assert_eq!(bar.press(close, &mut tabs, options), None);
        assert_eq!(tabs.pending, None);
        assert_eq!(tabs.shown, Some(route(100)));
        assert!(tabs.book.tab(1).is_none());
        assert_eq!(bar.press(Edit(Action::Duplicate), &mut tabs, options), None);
        assert_eq!(tabs.active(), Some(1));
        // The active tab is now at the far end of the strip. Editing
        // a background pin must leave its close button in reach.
        bar.press(Previous, &mut tabs, options);
        let slot = tabs.book.tabs[bar.first].slot;
        let unpin = Edit(Action::Unpin(slot));
        let close = Edit(Action::Close(slot));
        bar.press(unpin, &mut tabs, options);
        assert_eq!(panel(&bar, &tabs).control(close.key()), Some(close));
        bar.press(close, &mut tabs, options);
        assert_eq!(tabs.active(), Some(1));
        assert_eq!(tabs.pending, None);
    }

    #[test]
    fn same_named_destinations_show_the_server_or_a_short_discriminator() {
        let labels = Labels::new("en".into());
        let bar = Bar::default();
        let mut tabs = Tabs::default();
        let mut data = HashMap::new();
        for (i, server) in [(1, "Games"), (2, "Music")] {
            let route = Route {
                channel: route(i).channel,
                guild: Some(route(i + 10).channel),
            };
            tabs.observe(route, true);
            data.insert(
                route,
                Channel {
                    name: Some("general".into()),
                    guild_name: Some(server.into()),
                    ..Channel::default()
                },
            );
        }
        let panel = bar.panel(&tabs, Options::default(), &labels, &data, None);
        assert_eq!(panel.strip[0].label, "#general·Games");
        assert_eq!(panel.strip[2].label, "#general·Music");
        for entry in data.values_mut() {
            entry.guild_name = None;
        }
        let panel = bar.panel(&tabs, Options::default(), &labels, &data, None);
        assert_eq!(panel.strip[0].label, "#general·0001");
        assert_eq!(panel.strip[2].label, "#general·0002");
        tabs.apply(Action::Close(0));
        tabs.apply(Action::Duplicate);
        let panel = bar.panel(&tabs, Options::default(), &labels, &data, None);
        assert_eq!(panel.strip[0].label, "#general");
        assert_eq!(panel.strip[2].label, "#general");
    }

    #[test]
    fn readable_unicode_and_optional_badges_never_reveal_raw_ids() {
        let labels = Labels::new("en".into());
        let options = Options::from_config(&Config::default());
        let tab = Tab {
            slot: 0,
            route: route(21),
            pinned: true,
            minimized: false,
        };
        let data = Channel {
            name: Some("🎵".repeat(32)),
            unread: true,
            mentions: 120,
            ..Channel::default()
        };
        assert_eq!(
            title(
                &Default::default(),
                &tab,
                None,
                &labels,
                options,
                false,
                None
            ),
            "@Direct message · 0021"
        );
        assert_eq!(
            title(
                &Default::default(),
                &tab,
                Some(&data),
                &labels,
                options,
                false,
                None
            ),
            format!("99+ @{}…", "🎵".repeat(18))
        );
        assert!(
            !title(
                &Default::default(),
                &tab,
                Some(&data),
                &labels,
                options,
                true,
                None
            )
            .contains("99+")
        );
    }
}

#[test]
fn favorite_survives_close_and_uses_confirmed_navigation() {
    let mut tabs = Tabs::default();
    let mut bar = Bar::default();
    let options = Options::default();
    let a = Route {
        channel: 1000000000000000001,
        guild: None,
    };
    let b = Route {
        channel: a.channel + 1,
        guild: None,
    };
    tabs.observe(a, true);
    bar.press(Control::Favorite, &mut tabs, options);
    tabs.observe(b, true);
    tabs.apply(Action::Close(0));
    let saved = serde_json::to_vec(&tabs.book).unwrap();
    let mut tabs = Tabs::start(serde_json::from_slice(&saved).unwrap());
    tabs.observe(b, true);
    assert_eq!(
        bar.press(Control::OpenFavorite(0), &mut tabs, options),
        Some(a)
    );
    assert_eq!(tabs.shown, Some(b));
    tabs.observe(a, true);
    bar.press(Control::Favorite, &mut tabs, options);
    assert!(tabs.book.favorites.is_empty());
    assert_eq!(bar.press(Control::Back, &mut tabs, options), Some(b));
}

#[test]
fn context_commands_keep_background_targets_and_private_labels() {
    let mut tabs = Tabs::default();
    let mut bar = Bar::default();
    let opt = Options {
        viewport: 1360,
        ..Options::default()
    };
    for i in 0..4 {
        tabs.observe(
            Route {
                channel: 1000000000000000000 + i,
                guild: None,
            },
            true,
        );
    }
    let shown = tabs.shown;
    for op in [Gesture::Favorite, Gesture::Minimize, Gesture::Move(2)] {
        assert_eq!(bar.gesture(0, op, &mut tabs, opt), None);
    }
    assert_eq!(tabs.book.tabs[2].slot, 0);
    assert!(tabs.book.tabs[2].minimized);
    assert_eq!(tabs.book.favorites[0], tabs.book.tabs[2].route);
    assert_eq!(tabs.shown, shown);
    let panel = bar.panel(
        &tabs,
        Options {
            privacy: true,
            ..opt
        },
        &Labels::new("ru".into()),
        &HashMap::new(),
        None,
    );
    assert!(panel.icons.is_empty());
    assert_eq!(panel.favorites[0].label, "••••");
    assert_eq!(panel.control(Control::More.key()), None);
    assert_eq!(
        bar.gesture(0, Gesture::Others, &mut tabs, opt),
        Some(tabs.book.favorites[0])
    );
    assert_eq!(tabs.shown, shown);
    assert_eq!(tabs.pending, Some(0));
    assert!(tabs.book.valid());
}

#[test]
fn grouped_and_visible_routes_share_identity_and_private_mode() {
    let mut tabs = Tabs::default();
    let route = Route {
        channel: 1000000000000000001,
        guild: None,
    };
    tabs.observe(route, true);
    tabs.save_tab(0, super::Destination::New("A"));
    let data = HashMap::from([(
        route,
        Channel {
            name: Some("Наташа".into()),
            icon: Some("pic".into()),
            ..Channel::default()
        },
    )]);
    let build = |privacy| {
        Bar::default().panel(
            &tabs,
            Options {
                viewport: 1024,
                privacy,
                ..Options::default()
            },
            &Labels::new("ru".into()),
            &data,
            None,
        )
    };
    let p = build(false);
    assert_eq!(p.favorites.len(), 1);
    assert_eq!(p.favorites[0].label, "A");
    // Includes the shared 14 px folder glyph and 6 px gap.
    assert!((36..46).contains(&p.favorite_widths[0]));
    assert_eq!(p.all_favs[0].label, p.strip[0].label);
    assert_eq!(p.icons[&p.routes[&Control::OpenFavorite(0).key()]], "pic");
    assert_eq!(p.icons[&p.routes[&p.strip[0].control.key()]], "pic");
    let masked = build(true);
    assert!(masked.icons.is_empty());
    assert_eq!(masked.all_favs[0].label, "••••");
    assert_eq!(masked.favorites[0].label, "••••");
}

#[test]
fn variable_width_rows_fit_and_every_group_is_reachable() {
    let entries: Vec<_> = (0..LIMIT)
        .map(|i| Button::new(Control::Folder(i), "W".repeat(1 + i as usize)))
        .collect();
    for viewport in [180, 320, 760, 1240, 2600] {
        let mut seen = std::collections::HashSet::new();
        for page in 0..LIMIT {
            let mut p = Panel {
                viewport,
                ..Panel::default()
            };
            p.layout(&entries, page as usize);
            assert!(p.favorite_rows().count() <= 2);
            for start in p.favorite_rows() {
                let mut total = 0.;
                for (b, w) in p.cells(start) {
                    total += w;
                    assert!(w <= 220.);
                    if let Control::Folder(i) = b.control {
                        seen.insert(i);
                    }
                }
                assert!(total <= viewport as f32 - 6.);
            }
        }
        assert_eq!(seen.len(), LIMIT as usize);
    }
}

#[test]
fn pending_keeps_title_and_failure_still_marks_the_target() {
    let mut tabs = Tabs::default();
    for channel in [1000000000000000001, 1000000000000000002] {
        tabs.observe(
            Route {
                channel,
                guild: None,
            },
            true,
        );
    }
    let title = |tabs: &Tabs| {
        Bar::default()
            .panel(
                tabs,
                Options::default(),
                &Labels::new("en".into()),
                &HashMap::new(),
                None,
            )
            .strip[0]
            .label
            .clone()
    };
    let initial = title(&tabs);
    assert!(tabs.apply(Action::Select(0)).is_some());
    assert_eq!(title(&tabs), initial);
    tabs.fail();
    assert_eq!(title(&tabs), format!("! {initial}"));
}
