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

pub(super) struct Session {
    pub account: u64,
    pub tabs: Tabs,
    bar: Bar,
    options: Options,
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
            account,
            tabs: Tabs::start(saved.clone().unwrap_or_default()),
            bar: Bar::default(),
            options,
            data: HashMap::new(),
            save_failed: saved.is_none(),
            saved,
            notice: None,
        }
    }

    pub fn set_options(&mut self, options: Options) {
        if self.options.viewport != options.viewport || self.options.compact != options.compact {
            self.bar.reveal(&self.tabs, self.tabs.active(), options);
        }
        self.options = options;
    }

    pub fn persist(&mut self, root: &Path) -> bool {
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
        let first = self.tabs.shown.is_none();
        let resume = self
            .tabs
            .book
            .selected
            .filter(|_| first && self.options.restore);
        self.notice = None;
        self.tabs.observe(route, self.options.open_new);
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
    ) -> Option<Route> {
        use super::Native::*;
        use crate::ui::channel_tabs::Destination;
        self.notice = Some("channel-tabs-unavailable");
        if channel == 0 {
            return None;
        }
        let data = lookup(channel, guild)?;
        let route = Route {
            channel,
            guild: data.guild,
        };
        if !route.valid() || guild.is_some_and(|g| g != route.guild.unwrap_or(0)) {
            return None;
        }
        self.notice = None;
        self.data.insert(route, data);
        match action {
            Background => self.background(channel, route.guild, lookup),
            Foreground => {
                self.notice = Some("channel-tabs-full");
                let slot = self
                    .tabs
                    .book
                    .insert(route, self.tabs.book.tabs.len(), false)?;
                return self.press(Control::Edit(Action::Select(slot)));
            }
            Favorite => {
                self.tabs.book.save_copies(&[route], None, u8::MAX);
            }
            Group(i) => self.tabs.save_route(route, Destination::Existing(i)),
            Create(name) => self.tabs.save_route(route, Destination::New(&name)),
        }
        None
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
        self.data.clear();
        // Duplicates share their label and read state.
        for i in 0..self.tabs.book.favorites.len() {
            let route = self.tabs.book.favorites[i];
            if !self.data.contains_key(&route) {
                self.refresh_one(route, lookup);
            }
        }
        for i in 0..self.tabs.book.tabs.len() {
            let route = self.tabs.book.tabs[i].route;
            if !self.data.contains_key(&route) {
                self.refresh_one(route, lookup);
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
        self.bar.panel(
            &self.tabs,
            self.options,
            labels,
            &self.data,
            notice.map(|k| labels.get(k)),
        )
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
