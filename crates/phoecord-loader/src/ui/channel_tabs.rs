//! Browser tabs for a single Phoenix chat pane. Only a render can change
//! `shown`. User actions may request a route but never predict its success.
//! Slot numbers survive reordering and keep the number of GPUI click keys bounded.

use super::context_menu::plausible_snowflake;
use serde::{Deserialize, Serialize};

pub mod bar;
pub mod keys;
pub mod navigation;
pub mod personal;
mod shelf;
pub mod spaces;
pub use shelf::Shelf;
pub mod store;
mod tree;

pub const LIMIT: u8 = 32;
pub const BOOKMARKS: usize = 96;
pub const GALLERY: usize = 16;

/// A missing server means a confirmed direct message, never an unknown guild.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Route {
    pub channel: u64,
    #[serde(deserialize_with = "Option::deserialize")]
    pub guild: Option<u64>,
}

impl Route {
    pub fn valid(self) -> bool {
        plausible_snowflake(self.channel) && self.guild.is_none_or(plausible_snowflake)
    }

    pub fn link(self) -> String {
        let server = self.guild.map_or_else(|| "@me".into(), |g| g.to_string());
        format!("discord://-/channels/{server}/{}", self.channel)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tab {
    pub slot: u8,
    pub route: Route,
    #[serde(default)]
    pub pinned: bool,
    #[serde(default)]
    pub minimized: bool,
}

/// Membership uses channel IDs so moving a favourite keeps it in its folder.
/// Positions are addressed only within a checked book revision.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Group {
    pub uid: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rgb: Option<u32>,
    /// 10 by 10, packed RGBA. Never store an imported filename or URL.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pixels: Vec<u32>,
    #[serde(default)]
    pub color: u8,
    #[serde(default)]
    pub icon: u8,
    pub name: String,
    pub members: Vec<Entry>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Library {
    #[cfg(test)]
    Color(u8, u8),
    #[cfg(test)]
    Icon(u8, u8),
    Divider(u8),
    Place(bar::Control, u8),
    DeleteDivider(u8),
    Rail(u8),

    SaveTab(u8, u8),
    Assign(u8, Option<u8>),
    RemoveGroup(u8),
    OpenAll(u8),
    Insert(Option<u8>, u8),
    Put(bar::Control, Option<u8>, u8),
    RemoveFavorite(u8),
    RemoveAll(u8),
    CopyTo(u8, Option<u8>),
    OpenBackground(u8),
}

pub(crate) fn valid_name(s: &str) -> bool {
    !s.is_empty()
        && s.trim() == s
        && s.len() <= 96
        && !s
            .chars()
            .any(|c| c.is_control() || matches!(c,'\u{2028}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Entry {
    Group(u8),
    Bookmark(u8),
    Divider(u8),
}

/// The only persistent UI state. No labels, messages, credentials, timestamps
/// or unconfirmed destinations are needed to resume a session.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Book {
    #[serde(default)]
    pub defaults: personal::Prefs,
    #[serde(default)]
    pub prefs: personal::Prefs,
    #[serde(default)]
    pub shelf: Shelf,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub local: Vec<(Entry, usize)>,
    #[serde(default)]
    pub desk: Group,
    #[serde(default)]
    pub current: usize,
    #[serde(default)]
    pub others: Vec<spaces::Space>,
    #[serde(default)]
    pub looks: Vec<spaces::Look>,
    #[serde(default)]
    pub recent: Vec<(usize, Tab)>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub gallery: Vec<Vec<u32>>,
    /// Divider id and number of real tabs to the left. Equal boundaries keep vector order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rails: Vec<(u8, u8)>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub menus: Vec<MenuLayout>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub order: Vec<Entry>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub favorites: Vec<Route>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub groups: Vec<Group>,
    pub tabs: Vec<Tab>,
    pub selected: Option<u8>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MenuLayout {
    pub kind: u8,
    pub rows: Vec<MenuRow>,
}
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MenuRow {
    #[serde(default)]
    pub symbol: u8,
    #[serde(default)]
    pub tint: u8,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub branch: String,
    /// Append-only command id. Never a dispatch target.
    pub id: u8,
    pub hidden: bool,
    pub line: bool,
    pub plain: bool,
    pub nested: bool,
    pub title: String,
    pub note: Option<String>,
}
pub fn valid_menus(m: &[MenuLayout]) -> bool {
    m.len() <= 8
        && m.iter().enumerate().all(|(i, c)| {
            !m[..i].iter().any(|a| a.kind == c.kind)
                && c.rows.len() <= 24
                && c.rows.iter().enumerate().all(|(j, r)| {
                    r.symbol as usize <= SYMBOLS.len()
                        && r.tint as usize <= COLORS.len()
                        && !c.rows[..j].iter().any(|x| x.id == r.id)
                        && (r.branch.is_empty()
                            || r.nested && valid_name(&r.branch) && r.branch.chars().count() <= 24)
                        && [r.title.as_str(), r.note.as_deref().unwrap_or("")]
                            .iter()
                            .all(|s| s.is_empty() || valid_name(s))
                })
        })
}
pub const RAIL_LIMIT: usize = 12;
pub const DIVIDERS: usize = 64;
pub const COLORS: [u32; 6] = [0x9fa8ff, 0x65c9ff, 0x66dfae, 0xffcd70, 0xff939d, 0xdba2ff];
pub const SYMBOLS: [(&str, &str); 24] = [
    ("icons/Folder.svg", "▸"),
    ("icons/Star.svg", "★"),
    ("icons/GameController.svg", "✦"),
    ("icons/Pin.svg", "◆"),
    ("icons/Clock.svg", "◷"),
    ("icons/Tag.svg", "◇"),
    ("icons/Image.svg", "▧"),
    ("icons/Reaction.svg", "☺"),
    ("icons/Link.svg", "∞"),
    ("icons/Shield.svg", "⬟"),
    ("icons/ShieldLock.svg", "▣"),
    ("icons/UserCircle.svg", "◎"),
    ("icons/UserSquare.svg", "▤"),
    ("icons/Wrench.svg", "⚙"),
    ("icons/MagnifyingGlass.svg", "⌕"),
    ("icons/Download.svg", "↓"),
    ("icons/Copy.svg", "⧉"),
    ("icons/Language.svg", "文"),
    ("icons/ScreenStream.svg", "▰"),
    ("icons/Eye.svg", "◉"),
    ("icons/Embed.svg", "◆"),
    ("icons/WindowLaunch.svg", "↗"),
    ("icons/ImageSparkle.svg", "✧"),
    ("icons/AngleBrackets.svg", "〈"),
];

impl Book {
    pub fn entry(&self, c: bar::Control) -> Option<Entry> {
        use bar::Control::*;
        match c {
            Folder(i) if (i as usize) < self.groups.len() => Some(Entry::Group(i)),
            OpenFavorite(i) if (i as usize) < self.favorites.len() => Some(Entry::Bookmark(i)),
            Divider(i)
                if self.order.contains(&Entry::Divider(i))
                    || self.parent(Entry::Divider(i)).is_some() =>
            {
                Some(Entry::Divider(i))
            }
            _ => None,
        }
    }
    pub fn sequence(&self) -> Vec<Entry> {
        let mut seq = self.order.clone();
        for e in (0..self.groups.len())
            .map(|i| Entry::Group(i as u8))
            .chain((0..self.favorites.len()).map(|i| Entry::Bookmark(i as u8)))
        {
            if !seq.contains(&e) && self.parent(e).is_none() {
                seq.push(e);
            }
        }
        seq
    }
    pub fn migrate(&mut self, legacy: &[u8]) {
        let mut slots = legacy.iter().copied().enumerate().collect::<Vec<_>>();
        slots.sort_by_key(|&(_, at)| std::cmp::Reverse(at));
        for (i, at) in slots {
            self.relocate(&[Entry::Divider(i as u8)], None, at);
        }
    }

    pub fn name_group(&mut self, at: Option<u8>, name: &str) {
        let name = name.trim();
        if !valid_name(name) {
            return;
        }
        match at {
            Some(i) => {
                if let Some(g) = self.groups.get_mut(i as usize) {
                    g.name = name.to_owned()
                }
            }
            None if self.groups.len() < LIMIT as usize => {
                self.new_root(Entry::Group(self.groups.len() as u8));
                self.groups.push(Group {
                    uid: self
                        .groups
                        .iter()
                        .map(|g| g.uid)
                        .max()
                        .unwrap_or(0)
                        .saturating_add(1),
                    name: name.to_owned(),
                    members: vec![],
                    color: 0,
                    icon: 0,
                    rgb: None,
                    pixels: vec![],
                })
            }
            _ => {}
        }
    }
    #[cfg(test)]
    pub fn group_of(&self, channel: u64) -> Option<u8> {
        self.favorites
            .iter()
            .position(|r| r.channel == channel)
            .and_then(|i| self.parent(Entry::Bookmark(i as u8)))
    }
    pub fn tab(&self, slot: u8) -> Option<&Tab> {
        self.tabs.iter().find(|t| t.slot == slot)
    }

    fn index(&self, slot: u8) -> Option<usize> {
        self.tabs.iter().position(|t| t.slot == slot)
    }

    pub(crate) fn insert(&mut self, route: Route, at: usize, pinned: bool) -> Option<u8> {
        if !route.valid() {
            return None;
        }
        let slot = (0..LIMIT).find(|&slot| self.tab(slot).is_none())?;
        for (_, pos) in &mut self.rails {
            if *pos as usize > at {
                *pos += 1;
            }
        }
        self.tabs.insert(
            at.min(self.tabs.len()),
            Tab {
                slot,
                route,
                pinned,
                minimized: false,
            },
        );
        Some(slot)
    }

    pub fn open_routes(&mut self, routes: &[Route], mut at: usize, position: bool) -> bool {
        let mut unique = Vec::new();
        for &r in routes {
            if !r.valid()
                || self
                    .tabs
                    .iter()
                    .any(|t| t.route.channel == r.channel && t.route != r)
            {
                return false;
            }
            if !unique.contains(&r) {
                unique.push(r);
            }
        }
        let need = unique
            .iter()
            .filter(|r| !self.tabs.iter().any(|t| t.route == **r))
            .count();
        if unique.is_empty() || need + self.tabs.len() > LIMIT as usize || at > self.tabs.len() {
            return false;
        }
        let mut slots = Vec::new();
        for r in unique {
            if let Some(tab) = self.tabs.iter().find(|t| t.route == r) {
                if position {
                    slots.push(tab.slot);
                }
            } else if let Some(slot) = self.insert(r, self.tabs.len(), false) {
                slots.push(slot);
            }
        }
        let mut picked = Vec::new();
        for slot in slots {
            let i = self.index(slot).expect("known tab");
            at = at.saturating_sub(usize::from(i < at));
            picked.push(self.tabs.remove(i));
            for (_, p) in &mut self.rails {
                if *p as usize > i {
                    *p -= 1;
                }
            }
        }
        for (_, p) in &mut self.rails {
            if *p as usize > at {
                *p += picked.len() as u8;
            }
        }
        self.tabs.splice(at..at, picked);
        true
    }
    pub fn valid(&self) -> bool {
        self.spaces_valid()
            && self.defaults.valid()
            && self.defaults.menus.is_none()
            && self.defaults.mode.is_none()
            && self.prefs.valid()
            && self.owners_valid()
            && valid_menus(&self.menus)
            && self.rails.len() <= RAIL_LIMIT
            && self
                .rails
                .iter()
                .all(|&(_, at)| at as usize <= self.tabs.len())
            && self.gallery.len() <= GALLERY
            && self.gallery.iter().all(|p| p.len() == 100)
            && self.groups.len() <= LIMIT as usize
            && self.groups.iter().enumerate().all(|(i, g)| {
                g.uid > 0 && g.uid < u64::MAX && !self.groups[..i].iter().any(|o| o.uid == g.uid)
            })
            && self.tree_valid()
            && self.groups.iter().all(|g| {
                g.color as usize <= COLORS.len()
                    && g.icon as usize <= SYMBOLS.len()
                    && g.rgb.is_none_or(|v| v <= 0xffffff)
                    && (g.pixels.is_empty() || (g.pixels.len() == 100 && g.icon == 0))
                    && valid_name(&g.name)
            })
            && self.favorites.len() <= BOOKMARKS
            && self.favorites.iter().enumerate().all(|(i, route)| {
                route.valid()
                    && !self.favorites[..i]
                        .iter()
                        .any(|r| r.channel == route.channel && r.guild != route.guild)
            })
            && self.tabs.len() <= usize::from(LIMIT)
            && self.tabs.iter().enumerate().all(|(i, tab)| {
                tab.slot < LIMIT
                    && tab.route.valid()
                    && self.index(tab.slot) == Some(i)
                    && self.tabs[..i].iter().all(|other| {
                        other.route.channel != tab.route.channel
                            || other.route.guild == tab.route.guild
                    })
            })
            && self.selected.is_none_or(|s| self.tab(s).is_some())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Select(u8),
    Close(u8),
    Duplicate,
    Pin,
    Unpin(u8),
    Left,
    Right,
    CloseOthers,
    CloseRight,
    Reopen,
}

#[derive(Debug, Default)]
pub struct Tabs {
    pub book: Book,
    pub shown: Option<Route>,
    pub pending: Option<u8>,
    pub failed: Option<u8>,
}

pub enum Destination<'a> {
    Existing(u8),
    New(&'a str),
}
impl Tabs {
    /// A saved channel is independent of its open copies and pending navigation.
    /// Validate both capacities before creating a group or modifying membership.
    pub fn save_tab(&mut self, slot: u8, destination: Destination<'_>) {
        let Some(route) = self.book.tab(slot).map(|t| t.route) else {
            return;
        };
        self.save_route(route, destination);
    }

    pub fn save_route(&mut self, route: Route, destination: Destination<'_>) {
        if !route.valid() {
            return;
        }
        let book = &mut self.book;
        if book.favorites.len() >= BOOKMARKS
            || book
                .favorites
                .iter()
                .any(|r| r.channel == route.channel && *r != route)
        {
            return;
        }
        let group = match destination {
            Destination::Existing(g) if (g as usize) < book.groups.len() => g,
            Destination::New(name) => {
                let at = book.groups.len();
                book.name_group(None, name);
                if at == book.groups.len() {
                    return;
                }
                at as u8
            }
            _ => return,
        };
        book.save_copies(&[route], Some(group), u8::MAX);
    }

    pub fn library(&mut self, op: Library) {
        use Library::*;
        let book = &mut self.book;
        match op {
            #[cfg(test)]
            Color(g, c) if (c as usize) <= COLORS.len() => {
                if let Some(group) = book.groups.get_mut(g as usize) {
                    group.color = c;
                    group.rgb = None;
                }
            }
            #[cfg(test)]
            Icon(g, i) if (i as usize) <= SYMBOLS.len() => {
                if let Some(group) = book.groups.get_mut(g as usize) {
                    group.icon = i;
                    group.pixels.clear();
                }
            }
            Divider(pos) => self.library(Insert(None, pos)),
            Insert(parent, pos) => {
                if let Some(i) = book.next_divider() {
                    if parent.is_none() {
                        book.new_root(Entry::Divider(i));
                    }
                    book.relocate(&[Entry::Divider(i)], parent, pos)
                }
            }
            Rail(at) => {
                if let Some(id) = book.next_divider() {
                    book.to_rail(id, at, None);
                }
            }
            DeleteDivider(i) => book.detach(Entry::Divider(i)),
            Place(c, pos) => self.library(Put(c, None, pos)),
            Put(c, parent, pos) => {
                if let Some(e) = book.entry(c) {
                    book.relocate(&[e], parent, pos)
                }
            }
            SaveTab(slot, g) => self.save_tab(slot, Destination::Existing(g)),
            Assign(i, to) => self.library(Put(bar::Control::OpenFavorite(i), to, u8::MAX)),
            RemoveGroup(i) if (i as usize) < book.groups.len() => book.dissolve(i),
            RemoveAll(s) => {
                if let Some(r) = book.tab(s).map(|t| t.route) {
                    book.remove_all(r);
                }
            }
            CopyTo(i, parent) => {
                if let Some(&r) = book.favorites.get(i as usize) {
                    book.save_copies(&[r], parent, u8::MAX);
                }
            }
            RemoveFavorite(i) => book.remove_favorite(i as usize),
            OpenAll(i) => {
                let routes = book.folder_routes(i);
                book.open_routes(&routes, book.tabs.len(), false);
            }
            OpenBackground(i) => {
                if let Some(&r) = book.favorites.get(i as usize) {
                    self.background(r);
                }
            }
            _ => {}
        }
    }

    pub fn start(book: Book) -> Self {
        Self {
            book,
            ..Self::default()
        }
    }

    pub fn active(&self) -> Option<u8> {
        let tab = self.book.tab(self.book.selected?)?;
        (self.shown == Some(tab.route)).then_some(tab.slot)
    }

    pub fn can_reopen(&self) -> bool {
        !self.book.recent.is_empty() && self.book.tabs.len() < usize::from(LIMIT)
    }

    /// The pane, sidebar, history and deep-link paths all converge here.
    /// Repeated renders are inert, including after closing the last tab.
    /// Never issues a navigation, even while a request is pending.
    pub fn observe(&mut self, route: Route, open_new: bool) {
        if !route.valid() || self.shown == Some(route) {
            return;
        }
        let previous = self.active();
        self.shown = Some(route);
        // Repair a stale route from disk with observed, account-scoped data.
        for tab in &mut self.book.tabs {
            if tab.route.channel == route.channel {
                tab.route = route;
            }
        }
        // Prefer the requested copy, then the previously selected copy.
        let matching = |&slot: &u8| self.book.tab(slot).is_some_and(|t| t.route == route);
        let existing = self
            .pending
            .filter(matching)
            .or_else(|| self.book.selected.filter(matching))
            .or_else(|| {
                self.book
                    .tabs
                    .iter()
                    .find(|t| t.route == route)
                    .map(|t| t.slot)
            });
        if self.pending.is_some() && existing == self.pending {
            self.pending = None;
        }
        if existing == self.failed {
            self.failed = None;
        }
        if let Some(slot) = existing {
            self.book.selected = Some(slot);
            return;
        }
        // A manual move into another channel wins over an unconfirmed jump.
        self.pending = None;
        if !open_new
            && let Some(i) = previous.and_then(|s| self.book.index(s))
            && !self.book.tabs[i].pinned
        {
            self.book.tabs[i].route = route;
            return;
        }
        self.book.selected = self.book.insert(route, self.book.tabs.len(), false);
    }

    /// A channel menu command. Never changes the selection or the chat.
    pub fn background(&mut self, route: Route) -> Option<u8> {
        if let Some(tab) = self
            .book
            .tabs
            .iter()
            .find(|t| t.route.channel == route.channel)
        {
            return (tab.route == route).then_some(tab.slot);
        }
        self.book.insert(route, self.book.tabs.len(), false)
    }

    fn select(&mut self, slot: u8) -> Option<Route> {
        let route = self.book.tab(slot)?.route;
        if self.pending == Some(slot) {
            return None;
        }
        self.failed = None;
        if self.shown == Some(route) {
            // Clicking the visible chat during the coalescing interval
            // cancels the queued jump, even for another copy of this tab.
            self.pending = None;
            self.book.selected = Some(slot);
            return None;
        }
        self.pending = Some(slot);
        Some(route)
    }

    /// A failed spawn or a navigation Phoenix never confirmed. No automatic retry.
    pub fn fail(&mut self) {
        self.failed = self.pending.take();
    }

    fn remove(&mut self, at: usize) {
        for (_, pos) in &mut self.book.rails {
            if *pos as usize > at {
                *pos -= 1;
            }
        }
        let tab = self.book.tabs.remove(at);
        self.book.recent.insert(0, (at, tab));
        self.book.recent.truncate(spaces::HISTORY);
        for state in [&mut self.pending, &mut self.failed, &mut self.book.selected] {
            if *state == Some(tab.slot) {
                *state = None;
            }
        }
    }

    /// Returns at most one navigation request. The caller must wait for
    /// `observe` to highlight a different channel.
    pub fn apply(&mut self, action: Action) -> Option<Route> {
        let active = self.active();
        let index = active.and_then(|s| self.book.index(s));
        match action {
            Action::Select(slot) => return self.select(slot),
            Action::Duplicate => {
                let at = index.map_or(self.book.tabs.len(), |i| i + 1);
                let slot = self.book.insert(self.shown?, at, false)?;
                return self.select(slot);
            }
            Action::Close(slot) => {
                let at = self.book.index(slot)?;
                if self.book.tabs[at].pinned {
                    return None;
                }
                self.remove(at);
                if active == Some(slot) && !self.book.tabs.is_empty() {
                    let neighbor = self.book.tabs[at.min(self.book.tabs.len() - 1)].slot;
                    return self.select(neighbor);
                }
            }
            Action::Pin => {
                let tab = &mut self.book.tabs[index?];
                tab.pinned = !tab.pinned;
            }
            Action::Unpin(slot) => {
                // A pinned destination can become inaccessible. Its star
                // has to work without selecting it or asking Phoenix to open it.
                let i = self.book.index(slot)?;
                self.book.tabs[i].pinned = false;
            }
            Action::Left | Action::Right => {
                let i = index?;
                let to = if action == Action::Left {
                    i.saturating_sub(1)
                } else {
                    (i + 1).min(self.book.tabs.len() - 1)
                };
                self.book.tabs.swap(i, to);
            }
            Action::CloseOthers | Action::CloseRight => {
                let keep = index?;
                for i in (0..self.book.tabs.len()).rev() {
                    if !self.book.tabs[i].pinned
                        && (i > keep || (action == Action::CloseOthers && i < keep))
                    {
                        self.remove(i);
                    }
                }
            }
            Action::Reopen => {
                let &(at, tab) = self.book.recent.first()?;
                let route = self
                    .book
                    .tabs
                    .iter()
                    .find(|t| t.route.channel == tab.route.channel)
                    .map_or(tab.route, |t| t.route);
                let slot = self.book.insert(route, at, tab.pinned)?;
                self.book.recent.remove(0);
                if let Some(i) = self.book.index(slot) {
                    self.book.tabs[i].minimized = tab.minimized;
                }
                return self.select(slot);
            }
        }
        None
    }
}

impl Group {
    pub fn tint(&self) -> Option<u32> {
        self.rgb.or_else(|| {
            self.color
                .checked_sub(1)
                .and_then(|i| COLORS.get(i as usize).copied())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Action::*;
    const BASE: u64 = 1_000_000_000_000_000_000;
    const A: Route = Route {
        channel: BASE + 1,
        guild: Some(BASE + 10),
    };
    const B: Route = Route {
        channel: BASE + 2,
        guild: Some(BASE + 10),
    };
    const C: Route = Route {
        channel: BASE + 3,
        guild: Some(BASE + 11),
    };
    const DM: Route = Route {
        channel: BASE + 4,
        guild: None,
    };

    fn session() -> Tabs {
        let mut tabs = Tabs::default();
        for route in [A, B, C, DM] {
            tabs.observe(route, true);
        }
        tabs
    }

    #[test]
    fn only_a_render_switches_channels_even_after_a_click_or_restart() {
        let mut tabs = session();
        assert_eq!(tabs.active(), Some(3));
        assert_eq!(tabs.apply(Select(0)), Some(A));
        assert_eq!(tabs.apply(Select(0)), None);
        assert_eq!(tabs.active(), Some(3));
        tabs.observe(DM, false);
        assert_eq!(tabs.pending, Some(0));
        tabs.observe(A, false);
        assert_eq!(tabs.pending, None);
        assert_eq!(tabs.active(), Some(0));
        assert_eq!(tabs.apply(Select(1)), Some(B));
        tabs.fail();
        assert_eq!(tabs.active(), Some(0));
        assert_eq!(tabs.failed, Some(1));
        tabs.observe(C, false);
        assert_eq!(tabs.active(), Some(2));
        let mut resumed = Tabs::start(tabs.book);
        assert_eq!(resumed.active(), None);
        resumed.observe(DM, false);
        assert_eq!(resumed.active(), Some(3));
        assert_eq!(resumed.book.tabs.len(), 4);
    }

    #[test]
    fn save_background_tab_is_atomic_and_does_not_navigate() {
        let mut tabs = session();
        tabs.apply(Select(2));
        let before = tabs.book.clone();
        tabs.save_tab(0, Destination::New(" "));
        tabs.library(Library::SaveTab(0, 1));
        tabs.save_tab(31, Destination::New("invalid"));
        assert_eq!(tabs.book, before);
        tabs.save_tab(0, Destination::New("First"));
        assert_eq!(tabs.book.group_of(A.channel), Some(0));
        tabs.book.name_group(None, "Second");
        for _ in 0..2 {
            tabs.library(Library::SaveTab(0, 1));
        }
        assert_eq!(tabs.book.favorites, [A, A]);
        assert_eq!(tabs.book.groups[1].members, [Entry::Bookmark(1)]);
        assert_eq!(tabs.book.groups[0].members, [Entry::Bookmark(0)]);
        assert_eq!(tabs.book.tabs, before.tabs);
        assert_eq!(tabs.book.selected, before.selected);
        assert_eq!(tabs.pending, Some(2));
        assert!(tabs.book.valid());
        while tabs.book.groups.len() < LIMIT as usize {
            tabs.book.name_group(None, "Full");
        }
        let full = tabs.book.clone();
        tabs.save_tab(1, Destination::New("Extra"));
        assert_eq!(tabs.book, full);
    }

    #[test]
    fn rapid_switching_tracks_actual_order_and_stops_on_a_miss() {
        let mut tabs = session();
        assert_eq!(tabs.apply(Select(2)), Some(C));
        assert_eq!(tabs.apply(Select(0)), Some(A));
        tabs.observe(C, false);
        assert_eq!(tabs.active(), Some(2));
        assert_eq!(tabs.pending, Some(0));
        tabs.observe(A, false);
        assert_eq!(tabs.active(), Some(0));
        assert_eq!(tabs.pending, None);
        assert_eq!(tabs.apply(Select(3)), Some(DM));
        tabs.observe(B, true);
        assert_eq!(tabs.active(), Some(1));
        tabs.fail();
        assert_eq!(tabs.active(), Some(1));
        assert_eq!(tabs.book.tabs.len(), 4);
        assert_eq!(DM.link(), "discord://-/channels/@me/1000000000000000004");
        assert_eq!(
            C.link(),
            "discord://-/channels/1000000000000000011/1000000000000000003"
        );
    }

    #[test]
    fn reselecting_the_visible_channel_cancels_a_queued_jump() {
        let mut tabs = session();
        assert_eq!(tabs.apply(Select(0)), Some(A));
        assert_eq!(tabs.apply(Select(3)), None);
        assert!(tabs.pending.is_none());
        assert_eq!(tabs.active(), Some(3));
        assert_eq!(tabs.apply(Select(1)), Some(B));
        assert_eq!(tabs.apply(Duplicate), None);
        assert!(tabs.pending.is_none());
        assert_eq!(tabs.active(), Some(4));
    }

    #[test]
    fn closing_follows_right_then_left_without_closing_the_client_or_reopening() {
        let mut tabs = session();
        tabs.observe(B, false);
        assert_eq!(tabs.apply(Close(1)), Some(C));
        assert_eq!(tabs.active(), None);
        tabs.observe(B, false);
        assert_eq!(tabs.book.tabs.len(), 3);
        tabs.observe(C, true);
        assert_eq!(tabs.apply(Close(3)), None);
        assert_eq!(tabs.active(), Some(2));
        assert_eq!(tabs.apply(Close(2)), Some(A));
        tabs.observe(A, false);
        assert_eq!(tabs.apply(Close(0)), None);
        tabs.observe(A, true);
        assert!(tabs.book.tabs.is_empty());
        assert_eq!(tabs.apply(Reopen), None);
        assert_eq!(tabs.active(), Some(0));
        assert!(tabs.can_reopen());
        assert_eq!(tabs.apply(Reopen), Some(C));
        assert_eq!(tabs.book.recent.len(), 2);
    }

    #[test]
    fn new_copy_background_open_reorder_pins_and_bulk_close() {
        let mut tabs = Tabs::default();
        tabs.observe(A, false);
        tabs.apply(Duplicate);
        assert_eq!(tabs.active(), Some(1));
        tabs.observe(B, false);
        assert_eq!(tabs.book.tab(0).unwrap().route, A);
        assert_eq!(tabs.book.tab(1).unwrap().route, B);
        assert_eq!(tabs.background(C), Some(2));
        assert_eq!(tabs.background(C), Some(2));
        assert_eq!(tabs.active(), Some(1));
        tabs.apply(Left);
        assert_eq!(tabs.book.tabs[0].slot, 1);
        tabs.apply(Right);
        tabs.apply(Pin);
        assert_eq!(tabs.apply(Close(1)), None);
        tabs.observe(DM, false);
        assert_eq!(tabs.active(), Some(3));
        tabs.observe(C, false);
        tabs.apply(CloseRight);
        assert_eq!(tabs.book.tabs.len(), 3);
        tabs.apply(CloseOthers);
        assert_eq!(tabs.book.tabs.len(), 2);
        assert!(tabs.book.tab(1).unwrap().pinned);
        assert_eq!(tabs.active(), Some(2));
    }

    #[test]
    fn full_book_has_no_eviction_or_false_selection() {
        let mut tabs = Tabs::default();
        for i in 0..LIMIT {
            tabs.observe(
                Route {
                    channel: BASE + 30 + u64::from(i),
                    guild: None,
                },
                true,
            );
        }
        tabs.observe(A, true);
        assert_eq!(tabs.active(), None);
        assert_eq!(tabs.apply(Duplicate), None);
        assert_eq!(tabs.background(B), None);
        assert_eq!(tabs.book.tabs.len(), usize::from(LIMIT));
        assert_eq!(tabs.apply(Close(0)), None);
        tabs.apply(Duplicate);
        assert_eq!(tabs.active(), Some(0));
        assert!(tabs.book.valid());
    }

    #[test]
    fn invalid_or_mixed_actions_cannot_invalidate_the_book() {
        let mut tabs = session();
        let mut seed = 41_u64;
        for _ in 0..5000 {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
            let slot = (seed >> 32) as u8 % 40;
            let route = [A, B, C, DM][((seed >> 19) & 3) as usize];
            match (seed >> 48) % 6 {
                0 => tabs.observe(route, seed & 1 == 1),
                1 => {
                    tabs.background(route);
                }
                2 => tabs.fail(),
                _ => {
                    let actions = [
                        Duplicate,
                        Close(slot),
                        Select(slot),
                        Reopen,
                        Left,
                        Right,
                        Pin,
                        Unpin(slot),
                        CloseOthers,
                        CloseRight,
                    ];
                    let old = tabs.shown;
                    tabs.apply(actions[(seed as usize) % actions.len()]);
                    assert_eq!(tabs.shown, old);
                }
            }
            assert!(tabs.book.valid());
            if let Some(active) = tabs.active() {
                assert_eq!(Some(tabs.book.tab(active).unwrap().route), tabs.shown);
            }
            for slot in [tabs.pending, tabs.failed].into_iter().flatten() {
                assert!(tabs.book.tab(slot).is_some());
            }
        }
    }
}
