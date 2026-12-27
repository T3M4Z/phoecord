//! One account's state. Called by the worker only. Cache reads decorate a
//! channel id the pane supplied. They never decide which channel is visible.

use crate::ui::channel_tabs::{
    Action, Book, LIMIT, Route, Tabs,
    bar::{Bar, Control, Labels, Options, Panel},
    store,
};
use phoecord_transport::phoenix_store::channels::Channel;
use std::collections::HashMap;
use std::path::Path;

pub(super) type Lookup<'a> = dyn Fn(u64, Option<u64>) -> Option<Channel> + 'a;

#[cfg(any(windows, test))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Work {
    Act(Action),
    Previous,
    OverrideMode,
    Mode(crate::ui::channel_tabs::Shelf),
    Switch(usize, Option<u8>),
    Recent(usize),
    Remove(usize),
    Transfer(u8, usize, bool),
    Undo,
    Reset(Route),
    Sort,
    Export,
    Inspect(bool),
    Replace,
    CancelImport,
}
#[cfg(any(windows, test))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Target {
    Space(usize),
    FromFolder(u8),
    ToFolder(usize),
    New(bool),
    Chat(Route),
}

#[cfg(any(windows, test))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum NativeOutcome {
    Request(Route),
    DestinationUnavailable,
    NoSlot,
    NoNewRequest,
}

pub(super) struct Session {
    // Confirmed origin and the route still occupying that exact slot.
    // The latter can differ after manual same-tab navigation.
    previous: Option<(usize, u8, Route, Route)>,
    pub switching: Option<(usize, u8, Route)>,
    pub undo: Option<Book>,
    pub staged: Option<Book>,
    pub account: u64,
    pub tabs: Tabs,
    pub(super) bar: Bar,
    options: Options,
    background_cursor: usize,
    data: HashMap<Route, Channel>,
    saved: Option<Book>,
    save_failed: bool,
    notice: Option<&'static str>,
}

impl Session {
    pub fn load(root: &Path, account: u64, options: Options) -> Self {
        // An unreadable or newer file must not be overwritten on first render.
        let saved = store::load(root, account).ok();
        Self {
            previous: None,
            switching: None,
            undo: None,
            staged: None,
            account,
            tabs: Tabs::start(saved.clone().unwrap_or_default()),
            bar: Bar::default(),
            options,
            background_cursor: 0,
            data: HashMap::new(),
            save_failed: saved.is_none(),
            saved,
            notice: None,
        }
    }

    pub fn set_options(&mut self, options: Options) {
        if options.privacy {
            self.staged = None;
            self.previous = None;
        }
        if self.options.viewport != options.viewport || self.options.compact != options.compact {
            self.bar.reveal(&self.tabs, self.tabs.active(), options);
        }
        self.options = options;
    }

    fn return_target(&self) -> Option<(usize, u8, Route)> {
        let (i, s, r, occupant) = self.previous?;
        let b = &self.tabs.book;
        if self.options.privacy || i > b.others.len() || Some(r) == self.tabs.shown {
            return None;
        }
        let tab = b
            .space(i)
            .1
            .iter()
            .find(|t| t.slot == s && t.route == occupant)?;
        if occupant != r
            && (i != b.current
                || self.tabs.active() != Some(s)
                || tab.pinned
                || self.options.open_new)
        {
            return None;
        }
        Some((i, s, r))
    }
    pub fn persist(&mut self, root: &Path) -> bool {
        if self.return_target().is_none() {
            self.previous = None;
        }
        if let Some(saved) = self.saved.as_mut() {
            if *saved == self.tabs.book {
                self.save_failed = false;
            } else {
                self.save_failed = store::save(root, self.account, &self.tabs.book).is_err();
                if !self.save_failed {
                    saved.clone_from(&self.tabs.book);
                }
            }
        }
        !self.save_failed
    }

    /// The cache is authoritative about kind and guild. If it is temporarily
    /// absent, a matching live TypingIndicator or a known tab supplies them.
    /// Never treat a missing row as proof of a direct message.
    pub fn resolve(
        &mut self,
        channel: u64,
        hint: Option<Route>,
        lookup: &Lookup<'_>,
    ) -> Option<Route> {
        let known = self
            .tabs
            .book
            .tabs
            .iter()
            .map(|t| t.route)
            .find(|r| r.channel == channel);
        let hint = hint.filter(|r| r.channel == channel && r.valid());
        let exact = hint.or(known).map(|r| r.guild.unwrap_or(0));
        let cached = lookup(channel, exact).or_else(|| exact.and_then(|_| lookup(channel, None)));
        if let Some(data) = cached {
            let route = Route {
                channel,
                guild: data.guild,
            };
            if !route.valid() {
                return None;
            }
            self.data.insert(route, data);
            Some(route)
        } else {
            hint.or(known)
        }
    }

    /// The only exception to passive synchronization is an explicit startup
    /// preference, consumed on the first *resolved* pane of this session.
    pub fn observe(&mut self, route: Route, lookup: &Lookup<'_>) -> Option<Route> {
        let origin = self
            .tabs
            .active()
            .zip(self.tabs.shown)
            .map(|(s, r)| (self.tabs.book.current, s, r));
        if let Some((i, slot, target)) = self.switching.take()
            && route == target
            && i != self.tabs.book.current
        {
            self.tabs.book.rotate(i);
            self.tabs.pending = Some(slot);
            self.tabs.failed = None;
            self.bar = Bar::default();
        }
        let first = self.tabs.shown.is_none();
        let resume = self
            .tabs
            .book
            .selected
            .filter(|_| first && self.options.restore);
        self.notice = None;
        self.tabs.observe(route, self.options.open_new);
        if !self.options.privacy
            && self.tabs.shown == Some(route)
            && let Some((i, s, r)) = origin
            && r != route
        {
            self.previous = self
                .tabs
                .book
                .space(i)
                .1
                .iter()
                .find(|t| t.slot == s)
                .map(|t| (i, s, r, t.route));
        }
        self.bar
            .reveal(&self.tabs, self.tabs.active(), self.options);
        let slot = resume?;
        let target = self.tabs.book.tab(slot)?.route;
        if target != route && self.refresh_one(target, lookup) {
            return self.press(Control::Edit(Action::Select(slot)));
        }
        None
    }

    #[cfg(any(windows, test))]
    pub fn gesture(
        &mut self,
        slot: u8,
        op: crate::ui::channel_tabs::bar::Gesture,
    ) -> Option<Route> {
        self.notice = None;
        self.bar.gesture(slot, op, &mut self.tabs, self.options)
    }

    #[cfg(any(windows, test))]
    pub fn close_selected(&mut self, slots: &[u8]) -> Option<Route> {
        // Removing the active slot last avoids navigating through intermediate neighbours.
        let active = self.tabs.active();
        for &s in slots {
            if Some(s) != active {
                self.press(Control::Edit(Action::Close(s)));
            }
        }
        if let Some(s) = active
            && slots.contains(&s)
        {
            return self.press(Control::Edit(Action::Close(s)));
        }
        None
    }
    pub fn press(&mut self, control: Control) -> Option<Route> {
        self.notice = None;
        self.bar.press(control, &mut self.tabs, self.options)
    }

    /// Menu ids identify the clicked row, never the active channel. Resolve
    /// them against the active account before creating a background tab.
    pub fn background(&mut self, channel: u64, guild: Option<u64>, lookup: &Lookup<'_>) {
        self.notice = Some("channel-tabs-unavailable");
        let Some(data) = lookup(channel, guild) else {
            return;
        };
        let route = Route {
            channel,
            guild: data.guild,
        };
        if !route.valid() || (guild.is_some() && guild != route.guild) {
            return;
        }
        let Some(slot) = self.tabs.background(route) else {
            if self.tabs.book.tabs.len() == usize::from(LIMIT) {
                self.notice = Some("channel-tabs-full");
            }
            return;
        };
        self.notice = None;
        self.data.insert(route, data);
        self.bar.reveal(&self.tabs, Some(slot), self.options);
    }

    #[cfg(any(windows, test))]
    pub fn native(
        &mut self,
        channel: u64,
        guild: Option<u64>,
        action: super::Native,
        lookup: &Lookup<'_>,
    ) -> NativeOutcome {
        use super::Native::*;
        use crate::ui::channel_tabs::Destination;
        self.notice = Some("channel-tabs-unavailable");
        if channel == 0 {
            return NativeOutcome::DestinationUnavailable;
        }
        let Some(data) = lookup(channel, guild) else {
            return NativeOutcome::DestinationUnavailable;
        };
        let route = Route {
            channel,
            guild: data.guild,
        };
        if !route.valid() || guild.is_some_and(|g| g != route.guild.unwrap_or(0)) {
            return NativeOutcome::DestinationUnavailable;
        }
        self.notice = None;
        self.data.insert(route, data);
        match action {
            Background => self.background(channel, route.guild, lookup),
            Foreground | MenuShortcut => {
                self.notice = Some("channel-tabs-full");
                // Reuse before checking capacity. Only select once Phoenix
                // confirms the requested pane, just like a regular tab press.
                let Some(slot) = self.tabs.background(route) else {
                    return NativeOutcome::NoSlot;
                };
                return self
                    .press(Control::Edit(Action::Select(slot)))
                    .map_or(NativeOutcome::NoNewRequest, NativeOutcome::Request);
            }
            Favorite => {
                self.tabs.book.save_copies(&[route], None, u8::MAX);
            }
            Group(i) => self.tabs.save_route(route, Destination::Existing(i)),
            Create(name) => self.tabs.save_route(route, Destination::New(&name)),
        }
        NativeOutcome::NoNewRequest
    }

    pub fn refresh_one(&mut self, route: Route, lookup: &Lookup<'_>) -> bool {
        let Some(data) = lookup(route.channel, Some(route.guild.unwrap_or(0)))
            .filter(|data| data.guild == route.guild)
        else {
            self.data.remove(&route);
            return false;
        };
        self.data.insert(route, data);
        true
    }

    pub fn refresh(&mut self, lookup: &Lookup<'_>) {
        // A busy cache must not impose hundreds of additional SQLite timeouts
        // on navigation. Read visible routes first, then rotate the background
        // scan. Only display counters explicitly marked as cache estimates.
        let book = &self.tabs.book;
        let mut seen = std::collections::HashSet::new();
        let visible: Vec<_> = book
            .tabs
            .iter()
            .map(|t| t.route)
            .chain(
                book.favorites
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| {
                        book.visible_entry(crate::ui::channel_tabs::Entry::Bookmark(*i as u8))
                    })
                    .map(|(_, r)| *r),
            )
            .filter(|r| seen.insert(*r))
            .collect();
        let hidden: Vec<_> = book
            .recent
            .iter()
            .map(|r| r.1.route)
            .chain(book.favorites.iter().copied())
            .chain(
                book.others
                    .iter()
                    .flat_map(|s| s.tabs.iter().map(|t| t.route)),
            )
            .filter(|r| seen.insert(*r))
            .collect();
        self.data.retain(|route, _| seen.contains(route));
        for route in visible {
            self.refresh_one(route, lookup);
        }
        let start = std::time::Instant::now();
        for _ in 0..hidden.len() {
            let i = self.background_cursor % hidden.len();
            self.background_cursor = i + 1;
            self.refresh_one(hidden[i], lookup);
            if start.elapsed() >= std::time::Duration::from_millis(40) {
                break;
            }
        }
    }

    pub fn panel(&self, labels: &Labels) -> Panel {
        let notice = self
            .notice
            .or_else(|| self.tabs.failed.map(|_| "channel-tabs-failed"))
            .or_else(|| self.save_failed.then_some("channel-tabs-save-error"))
            .or_else(|| {
                (self.tabs.active().is_none()
                    && self.tabs.pending.is_none()
                    && self.tabs.book.tabs.len() == usize::from(LIMIT))
                .then_some("channel-tabs-full")
            });
        let mut panel = self.bar.panel(
            &self.tabs,
            self.options,
            labels,
            &self.data,
            notice.map(|k| labels.get(k)),
        );
        panel.previous_chat = self.return_target();
        panel.can_undo = self.undo.is_some();
        if !self.options.privacy
            && let Some(b) = &self.staged
        {
            panel.import = Some((
                b.others.len() + 1,
                b.tabs.len() + b.others.iter().map(|s| s.tabs.len()).sum::<usize>(),
                b.favorites.len(),
                b.groups.len(),
            ));
        }
        panel
    }
}

impl Session {
    #[cfg(any(windows, test))]
    pub fn transfer_entries(
        &mut self,
        entries: &[crate::ui::channel_tabs::Entry],
        to: Option<usize>,
        copy: bool,
    ) {
        if self.options.privacy {
            return;
        }
        let b = &mut self.tabs.book;
        self.notice = if !b.transfer_entries(entries, to, copy) {
            Some("channel-tabs-capacity")
        } else if to
            .is_some_and(|i| i != b.current || b.mode() == crate::ui::channel_tabs::Shelf::Shared)
            || to.is_none() && b.mode() == crate::ui::channel_tabs::Shelf::Local
        {
            Some("channel-tabs-shelf-done")
        } else {
            None
        };
    }
    pub fn notice_clear(&mut self) {
        self.notice = None;
        if self.options.privacy {
            self.staged = None;
        }
    }
    pub fn navigation_failed(&mut self) {
        if self.switching.take().is_some() {
            self.notice = Some("channel-tabs-failed");
        }
        self.tabs.fail();
    }
    #[cfg(any(windows, test))]
    pub fn personal(
        &mut self,
        target: Target,
        style: crate::ui::channel_tabs::Group,
        gallery: Vec<Vec<u32>>,
    ) {
        if self.options.privacy {
            return;
        }
        let mut b = self.tabs.book.clone();
        match target {
            Target::Space(i) if i == b.current => b.desk = style,
            Target::Space(i) if i <= b.others.len() => {
                b.others[i - usize::from(i > b.current)].style = style
            }
            Target::Space(_) => return,
            Target::FromFolder(i) => {
                if !b.space_from_folder(i, style) {
                    self.notice = Some("channel-tabs-too-many");
                    return;
                }
                self.notice = Some("channel-tabs-space-ready");
            }
            Target::ToFolder(i) => {
                if !b.folder_from_space(i, style) {
                    self.notice = Some("channel-tabs-too-many");
                    return;
                }
                self.notice = Some("channel-tabs-folder-ready");
            }
            Target::New(duplicate) => {
                let Some(shown) = self.tabs.shown else { return };
                if !b.create_space(&style.name, duplicate, shown) {
                    self.notice = Some("channel-tabs-capacity");
                    return;
                }
                b.desk = style;
                self.tabs.pending = None;
                self.tabs.failed = None;
                self.bar = Bar::default();
            }
            Target::Chat(r) => {
                if b.look(r).is_none() && b.looks.len() >= crate::ui::channel_tabs::spaces::STYLES {
                    self.notice = Some("channel-tabs-capacity");
                    return;
                }
                b.decorate(r, style)
            }
        }
        b.gallery = gallery;
        if b.valid() {
            self.tabs.book = b;
            self.bar
                .reveal(&self.tabs, self.tabs.active(), self.options);
        }
    }
    #[cfg(any(windows, test))]
    pub fn work(&mut self, action: Work, root: &Path) -> Option<Route> {
        use Work::*;
        if self.options.privacy {
            return None;
        }
        self.notice = None;
        if action == Previous {
            let (i, s, r) = self.return_target()?;
            if i != self.tabs.book.current {
                return self.work(Switch(i, Some(s)), root);
            }
            if self.tabs.book.tab(s)?.route == r {
                return self.press(Control::Edit(Action::Select(s)));
            }
            // The chat changed in place. Only a pane observation may replace it.
            self.tabs.pending = None;
            self.switching = Some((i, s, r));
            return Some(r);
        }
        let b = &mut self.tabs.book;
        match action {
            Act(a) => return self.press(Control::Edit(a)),
            Switch(i, slot) if i <= b.others.len() && i != b.current => {
                let dst = &b.others[i - usize::from(i > b.current)];
                self.tabs.failed = None;
                self.tabs.pending = None;
                if let Some(t) = slot
                    .or(dst.selected)
                    .and_then(|s| dst.tabs.iter().find(|t| t.slot == s))
                    .or(dst.tabs.first())
                {
                    let (s, r) = (t.slot, t.route);
                    if self.tabs.shown != Some(r) {
                        self.switching = Some((i, s, r));
                        return Some(r);
                    }
                    b.rotate(i);
                    b.selected = Some(s);
                } else if let Some(shown) = self.tabs.shown {
                    b.rotate(i);
                    b.selected = b.insert(shown, 0, false);
                }
                self.bar = Bar::default();
                self.bar
                    .reveal(&self.tabs, self.tabs.active(), self.options);
            }
            OverrideMode => {
                b.prefs.mode = if b.prefs.mode.is_some() {
                    None
                } else {
                    Some(b.shelf)
                };
                self.bar.favorite_page = 0;
            }
            Mode(mode) => {
                if b.prefs.mode.is_some() {
                    b.prefs.mode = Some(mode)
                } else {
                    b.shelf = mode;
                }
                self.bar.favorite_page = 0;
            }
            Remove(i) => {
                if i != b.current && i <= b.others.len() {
                    self.previous = self.previous.and_then(|(k, s, r, t)| {
                        (k != i).then(|| (k - usize::from(k > i), s, r, t))
                    });
                    b.remove_space(i);
                }
            }
            Transfer(slot, i, moving) => {
                if moving && b.tab(slot).is_none_or(|t| t.pinned) || !b.copy_to_space(slot, i) {
                    self.notice = Some("channel-tabs-capacity");
                    return None;
                }
                if moving {
                    return self.press(Control::Edit(Action::Close(slot)));
                }
            }
            Recent(i) if i < b.recent.len() && b.tabs.len() < LIMIT as usize => {
                b.recent[..=i].rotate_right(1);
                return self.press(Control::Edit(Action::Reopen));
            }
            Recent(_) => self.notice = Some("channel-tabs-no-room"),
            Reset(r) => b.looks.retain(|l| l.route != r),
            Sort => {
                b.tabs.sort_by_cached_key(|t| {
                    let d = self.data.get(&t.route);
                    (
                        d.and_then(|v| v.guild_name.as_deref())
                            .unwrap_or_default()
                            .to_lowercase(),
                        d.and_then(|v| v.name.as_deref())
                            .unwrap_or_default()
                            .to_lowercase(),
                    )
                });
                self.bar
                    .reveal(&self.tabs, self.tabs.active(), self.options);
            }
            Export => {
                self.notice = Some(if store::export(root, self.account, b).is_ok() {
                    "channel-tabs-exported"
                } else {
                    "channel-tabs-save-error"
                })
            }
            Inspect(previous) => {
                self.staged = store::candidate(root, self.account, previous).ok();
                self.notice = Some(if self.staged.is_some() {
                    "channel-tabs-reviewed"
                } else {
                    "channel-tabs-bad-import"
                });
            }
            CancelImport => self.staged = None,
            Replace | Undo => {
                let mut next = if action == Undo {
                    self.undo.clone()?
                } else {
                    self.staged.take()?
                };
                if self.saved.is_none() || self.save_failed || !next.valid() {
                    self.notice = Some("channel-tabs-save-error");
                    return None;
                }
                if let Some(shown) = self.tabs.shown {
                    next.selected = next.tabs.iter().find(|t| t.route == shown).map(|t| t.slot);
                }
                if store::save(root, self.account, &next).is_err() {
                    self.notice = Some("channel-tabs-save-error");
                    return None;
                }
                self.undo = None;
                self.saved = Some(next.clone());
                self.previous = None;
                self.tabs.book = next;
                self.tabs.pending = None;
                self.tabs.failed = None;
                self.bar = Bar::default();
                self.bar
                    .reveal(&self.tabs, self.tabs.active(), self.options);
            }
            _ => {}
        }
        None
    }
}

#[test]
fn close_selection_preserves_pins_and_only_requests_the_final_neighbor() {
    let tmp = tempfile::tempdir().unwrap();
    let mut session = Session::load(tmp.path(), 42, Options::default());
    let route = |i: u64| Route {
        channel: 1000000000000000001 + i,
        guild: None,
    };
    for i in 0..4 {
        session.tabs.observe(route(i), true);
    }
    session.tabs.book.tabs[1].pinned = true;
    session.tabs.book.to_rail(0, 3, None);
    assert_eq!(session.close_selected(&[3, 1, 2]), Some(route(1)));
    assert_eq!(session.tabs.book.tabs.len(), 2);
    assert_eq!(session.tabs.book.rails, [(0, 2)]);
    assert!(session.tabs.book.valid());
}

#[test]
fn workspace_switch_is_confirmed_and_preserves_the_original_on_failure() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let mut s = Session::load(root, 42, Options::default());
    let r = |n| Route {
        channel: 1_000_000_000_000_000_000u64 + n,
        guild: None,
    };
    let lookup = |_, _| None;
    s.observe(r(1), &lookup);
    s.personal(
        Target::New(false),
        crate::ui::channel_tabs::Group {
            name: "B".into(),
            ..Default::default()
        },
        vec![],
    );
    s.observe(r(2), &lookup);
    let old = s.tabs.book.clone();
    assert_eq!(s.work(Work::Switch(0, None), root), Some(r(1)));
    assert_eq!(s.tabs.book, old);
    s.navigation_failed();
    assert_eq!(s.tabs.book, old);
    assert_eq!(s.work(Work::Switch(0, None), root), Some(r(1)));
    s.observe(r(1), &lookup);
    assert_eq!(s.tabs.book.current, 0);
    assert_eq!(s.tabs.active(), Some(0));
    assert!(s.persist(root));
    s.work(Work::Transfer(0, 1, false), root);
    assert_eq!(s.tabs.book.others[0].tabs.len(), 2);
    assert!(s.persist(root));
    assert_eq!(
        store::candidate(root, 42, true).unwrap().others[0]
            .tabs
            .len(),
        1
    );
    s.work(Work::Export, root);
    std::fs::copy(root.join("42.export.json"), root.join("42.import.json")).unwrap();
    let exported = s.tabs.book.clone();
    s.work(Work::Remove(1), root);
    assert!(s.persist(root));
    s.work(Work::Inspect(false), root);
    assert!(s.tabs.book.others.is_empty());
    assert_eq!(s.staged, Some(exported.clone()));
    s.work(Work::Replace, root);
    assert_eq!(s.tabs.book, exported);
    assert_eq!(store::load(root, 42).unwrap(), exported);
    std::fs::copy(root.join("42.export.json"), root.join("43.import.json")).unwrap();
    assert!(store::candidate(root, 43, false).is_err());
}

#[test]
fn nested_snapshot_roundtrip_is_independent_and_preserves_focus() {
    use crate::ui::channel_tabs::Group;
    let tmp = tempfile::tempdir().unwrap();
    let mut s = Session::load(tmp.path(), 42, Options::default());
    let f = super::visual::fixture(640, "ru");
    s.tabs.book = f.book;
    let b = &mut s.tabs.book;
    let a = b.favorites[0];
    let c = b.favorites[2];
    b.save_copies(&[a, c], Some(2), u8::MAX);
    let routes = b.folder_routes(0);
    assert_eq!(routes.len(), 3);
    let original = b.tabs.clone();
    let selected = b.selected;
    let style = Group {
        name: "Studio".into(),
        icon: 2,
        ..Default::default()
    };
    s.personal(Target::FromFolder(0), style.clone(), vec![]);
    let b = &s.tabs.book;
    assert_eq!(b.tabs, original);
    assert_eq!(b.selected, selected);
    assert_eq!(
        b.space(3).1.iter().map(|t| t.route).collect::<Vec<_>>(),
        routes
    );
    s.personal(Target::ToFolder(3), style, vec![]);
    assert_eq!(s.tabs.book.folder_routes(3), routes);
    assert!(s.persist(tmp.path()));
    assert_eq!(store::load(tmp.path(), 42).unwrap(), s.tabs.book);
    s.work(Work::Remove(3), tmp.path());
    assert_eq!(s.tabs.book.folder_routes(3), routes);
    assert_eq!(s.tabs.book.groups[3].icon, 2);
}

#[test]
fn override_only_on_explicit_action_and_restore_profile() {
    use crate::ui::channel_tabs::Shelf::*;
    let d = tempfile::tempdir().unwrap();
    let mut s = Session::load(d.path(), 42, Options::default());
    let route = Route {
        channel: 1000000000000000001,
        guild: None,
    };
    s.tabs.observe(route, true);
    assert!(s.tabs.book.create_space("B", false, route));
    s.work(Work::Mode(Combined), d.path());
    assert!(s.tabs.book.rotate(0));
    assert_eq!(s.tabs.book.mode(), Combined);
    s.work(Work::OverrideMode, d.path());
    s.work(Work::Mode(Local), d.path());
    assert!(s.tabs.book.rotate(1));
    assert_eq!(s.tabs.book.mode(), Combined);
    s.work(Work::Mode(Shared), d.path());
    assert!(s.tabs.book.rotate(0));
    assert_eq!(s.tabs.book.mode(), Local);
    s.work(Work::OverrideMode, d.path());
    assert_eq!(s.tabs.book.mode(), Shared);
    assert_eq!(s.tabs.book.prefs.mode, None);
}

#[test]
fn previous_is_a_confirmed_pair_across_spaces_and_does_not_reopen() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let mut s = Session::load(
        root,
        42,
        Options {
            open_new: true,
            ..Default::default()
        },
    );
    let r = |n: u64| Route {
        channel: 1000000000000000001 + n,
        guild: None,
    };
    let lookup = |_, _| None;
    s.observe(r(0), &lookup);
    s.observe(r(1), &lookup);
    s.observe(r(2), &lookup);
    assert_eq!(s.return_target(), Some((0, 1, r(1))));
    s.work(Work::Act(Action::Select(2)), root);
    assert!(s.tabs.book.create_space("B", false, r(3)));
    s.tabs.book.rotate(0);
    assert_eq!(s.work(Work::Switch(1, None), root), Some(r(3)));
    s.observe(r(3), &lookup);
    assert_eq!(s.work(Work::Previous, root), Some(r(2)));
    s.navigation_failed();
    assert_eq!(s.tabs.book.current, 1);
    assert_eq!(s.work(Work::Previous, root), Some(r(2)));
    s.observe(r(2), &lookup);
    assert_eq!(s.work(Work::Previous, root), Some(r(3)));
    s.observe(r(3), &lookup);
    assert_eq!(s.tabs.book.current, 1);
    s.work(Work::Remove(0), root);
    assert!(s.work(Work::Previous, root).is_none());
    s.observe(r(4), &lookup);
    s.press(Control::Edit(Action::Close(0)));
    assert!(s.work(Work::Previous, root).is_none());
    assert!(s.persist(root));
    for id in [42, 43] {
        assert!(
            Session::load(root, id, Options::default())
                .return_target()
                .is_none()
        );
    }
}
#[test]
fn previous_in_place_waits_for_observation() {
    let tmp = tempfile::tempdir().unwrap();
    let mut s = Session::load(tmp.path(), 42, Options::default());
    let a = Route {
        channel: 1000000000000000001,
        guild: None,
    };
    let b = Route {
        channel: a.channel + 1,
        ..a
    };
    let lookup = |_, _| None;
    s.observe(a, &lookup);
    s.observe(b, &lookup);
    assert_eq!(s.work(Work::Previous, tmp.path()), Some(a));
    assert_eq!(s.tabs.book.tabs[0].route, b);
    s.observe(a, &lookup);
    assert_eq!(s.work(Work::Previous, tmp.path()), Some(b));
    assert_eq!(s.tabs.book.tabs.len(), 1);
    s.set_options(Options {
        privacy: true,
        ..Default::default()
    });
    assert!(s.return_target().is_none());
}
