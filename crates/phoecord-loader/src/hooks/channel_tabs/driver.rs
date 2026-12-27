//! Work off the UI thread, including all filesystem and database access.
//! A settings/account change invalidates both the rendered controls and the
//! observed pane. Wait for a new render before accepting any more input.

use super::{
    Bridge, Input, Message, Observed, Snapshot,
    session::{Lookup, Session},
};
use crate::ui::{
    channel_tabs::{
        Route,
        bar::{Labels, Options},
        navigation::{Navigator, Step},
    },
    context_menu::plausible_snowflake,
    settings,
};
use phoecord_plugins::channel_tabs::ID;
use phoecord_transport::{
    config::{Config, Paths},
    phoenix_store::{self, channels::Channels},
};
use std::cell::OnceCell;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{
    Arc,
    atomic::Ordering,
    mpsc::{Receiver, RecvTimeoutError},
};
use std::time::{Duration, Instant};

const REFRESH: Duration = Duration::from_secs(5);

fn account(local: Option<u64>, prefs: Option<u64>) -> Option<u64> {
    if local.is_some() && prefs.is_some() && local != prefs {
        return None;
    }
    local.or(prefs).filter(|id| plausible_snowflake(*id))
}

/// Deliberately omit user, guild, channel and tab identifiers from logs.
fn transition(previous: Option<Route>, route: Route) -> &'static str {
    match (previous.map(|r| r.guild), route.guild) {
        (None, Some(_)) => "initial server",
        (None, None) => "initial dm",
        (Some(Some(a)), Some(b)) if a == b => "same server",
        (Some(Some(_)), Some(_)) => "cross server",
        (Some(Some(_)), None) => "server to dm",
        (Some(None), Some(_)) => "dm to server",
        (Some(None), None) => "dm to dm",
    }
}

struct Driver {
    root: PathBuf,
    session: Option<Session>,
    resumed: HashSet<u64>,
    resume: Option<(Route, Instant)>,
    navigator: Navigator,
    menu_gesture: Option<Route>,
    revision: u64,
    language: String,
    labels: Labels,
    refresh: Instant,
    saving: bool,
    waiting: bool,
}

impl Driver {
    fn new(root: PathBuf) -> Self {
        Self {
            root,
            session: None,
            resumed: HashSet::new(),
            resume: None,
            navigator: Navigator::default(),
            menu_gesture: None,
            revision: 0,
            language: "en".into(),
            labels: Labels::new("en".into()),
            refresh: Instant::now(),
            saving: true,
            waiting: false,
        }
    }

    fn hide(&mut self, bridge: &Bridge) {
        self.waiting = false;
        if bridge
            .standby
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .take()
            .is_some()
        {
            bridge.dirty.store(true, Ordering::Release);
        }
        self.invalidate(bridge);
    }

    fn invalidate(&mut self, bridge: &Bridge) {
        self.resume = None;
        self.navigator.cancel();
        if self.menu_gesture.take().is_some() && bridge.trace.load(Ordering::Acquire) {
            (bridge.log)("channel tabs: menu shortcut navigation superseded");
        }
        if let Some(session) = self.session.as_mut() {
            session.switching = None;
            session.tabs.pending = None;
        }
        bridge.drawn.store(0, Ordering::Release);
        if bridge
            .latest
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .take()
            .is_some()
        {
            bridge.dirty.store(true, Ordering::Release);
        }
    }

    fn reset(&mut self, bridge: &Bridge) {
        self.hide(bridge);
        if self.session.take().is_some() {
            *bridge.observed.lock().unwrap_or_else(|e| e.into_inner()) = Observed::default();
            bridge.dirty.store(true, Ordering::Release);
            (bridge.log)("channel tabs: session cleared");
        }
        // Keep reaping any previous forwarding process after logout/disable.
        self.navigator.tick(Instant::now());
    }

    /// One wake of the worker. Recheck the switch and both account sources
    /// before opening a cache or accepting a click from the last frame.
    fn process(
        &mut self,
        bridge: &Bridge,
        message: Option<Message>,
        paths: &Paths,
        files: Option<&Path>,
        client: impl FnOnce() -> Option<u64>,
    ) {
        if let Some(Message::Note(line)) = message {
            (bridge.log)(line);
        }
        let config = Config::load(&paths.config)
            .ok()
            .filter(|c| c.is_enabled(ID));
        let enabled = config.and_then(|config| {
            let prefs = files.and_then(phoenix_store::channels::preferred_account);
            Some((config, account(client(), prefs)?))
        });
        bridge.pause(enabled.is_none());
        if let Some((config, user)) = enabled {
            // The common case is a periodic account/settings check with
            // no need to open a database at all.
            let cache = OnceCell::new();
            let lookup = |id, guild| {
                cache
                    .get_or_init(|| files.and_then(|path| Channels::open(path, user)))
                    .as_ref()
                    .and_then(|c| c.get(id, guild))
            };
            #[cfg(any(windows, test))]
            let message = match message {
                Some(Message::Action(rev, Input::Native(super::Target::User(peer), action))) => {
                    let id = cache
                        .get_or_init(|| files.and_then(|path| Channels::open(path, user)))
                        .as_ref()
                        .and_then(|c| c.dm_for(peer));
                    Some(Message::Action(
                        rev,
                        Input::Native(super::Target::Channel(id.unwrap_or(0), Some(0)), action),
                    ))
                }
                other => other,
            };
            self.update(bridge, message, &config, user, &lookup, Instant::now());
        } else {
            self.reset(bridge);
        }
    }

    fn update(
        &mut self,
        bridge: &Bridge,
        message: Option<Message>,
        config: &Config,
        user: u64,
        lookup: &Lookup<'_>,
        now: Instant,
    ) {
        let observed = *bridge.observed.lock().unwrap_or_else(|e| e.into_inner());
        if self.session.as_ref().is_some_and(|s| s.account != user)
            || observed
                .pane
                .is_some_and(|pane| pane.user.is_some_and(|u| u != user))
        {
            self.reset(bridge);
            return;
        }
        let Some(pane) = observed.pane else {
            self.hide(bridge);
            self.navigator.tick(now);
            return;
        };
        let language = settings::language(config);
        if self.language != language {
            self.labels = Labels::new(language.clone());
            self.language = language;
        }
        let mut options = Options::from_config(config);
        options.viewport = bridge.viewport.load(Ordering::Acquire) as usize;
        let previous_trace = bridge.trace.swap(options.diagnostics, Ordering::AcqRel);
        if self.session.is_none() || previous_trace != options.diagnostics {
            (bridge.log)(if options.diagnostics {
                "channel tabs: diagnostics enabled"
            } else {
                "channel tabs: diagnostics disabled"
            });
        }
        let allow_restore = options.restore;
        options.restore &= !self.resumed.contains(&user);
        let fresh = self.session.is_none();
        let session = self
            .session
            .get_or_insert_with(|| Session::load(&self.root, user, options));
        session.set_options(options);
        let refresh = fresh || now >= self.refresh;
        if refresh {
            self.refresh = now + REFRESH;
            session.refresh(lookup);
        }
        let mut request = None;
        #[allow(unused_mut)]
        let mut request_from_menu_gesture = false;
        let changed = session.tabs.shown.is_none_or(|r| r.channel != pane.channel);
        if changed || refresh {
            let Some(route) = session.resolve(pane.channel, observed.hint, lookup) else {
                if !self.waiting {
                    (bridge.log)("channel tabs: waiting for cache or matching channel metadata");
                    self.waiting = true;
                }
                // Drop all action targets, but keep the strip in the layout
                // until this account supplies a confirmed route.
                if options.privacy {
                    self.hide(bridge);
                    self.waiting = true;
                } else {
                    self.invalidate(bridge);
                }
                self.navigator.tick(now);
                return;
            };
            if self.waiting && options.diagnostics {
                (bridge.log)("channel tabs: metadata ready after cold pane");
            }
            self.waiting = false;
            if session.tabs.shown != Some(route) {
                // Ordinary navigation while a restore is waiting wins.
                if self.resume.take().is_some() {
                    session.tabs.pending = None;
                }
                let before = session.tabs.shown;
                let pending = session
                    .switching
                    .filter(|v| v.2 == route)
                    .map(|v| v.1)
                    .or(session.tabs.pending);
                self.resume = session
                    .observe(route, lookup)
                    .map(|target| (target, now + REFRESH));
                self.resumed.insert(user);
                let menu_gesture = self.menu_gesture.take();
                let confirmed = self.navigator.handed_off() == Some(route)
                    && pending.is_some()
                    && pending == session.tabs.active();
                if options.diagnostics {
                    let result = if confirmed {
                        "navigation confirmed"
                    } else {
                        "pane observed"
                    };
                    let kind = transition(before, route);
                    (bridge.log)(&format!("channel tabs: {result} ({kind})"));
                    if let Some(target) = menu_gesture {
                        if confirmed && target == route {
                            (bridge.log)("channel tabs: menu shortcut navigation confirmed");
                        } else {
                            (bridge.log)("channel tabs: menu shortcut navigation superseded");
                        }
                    }
                }
            }
        }

        // A click belongs to the last rendered account, channel and tab
        // order. In particular a closed slot may since have been reused.
        let previous = bridge
            .latest
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        if matches!(message, Some(Message::Action(..))) && options.diagnostics {
            (bridge.log)("channel tabs: input dequeued");
        }
        #[allow(unused_mut)]
        let mut replacing = false;
        if let Some(Message::Action(revision, input)) = message
            && let Some(view) = previous.as_ref()
            && view.revision == revision
            && view.account == user
            && view.channel == pane.channel
            && bridge.drawn.load(Ordering::Acquire) == revision
            && view.book == session.tabs.book
        {
            if self.resume.take().is_some() {
                session.tabs.pending = None;
            }
            session.switching = None;
            session.notice_clear();
            match input {
                #[cfg(any(windows, test))]
                Input::Work(action) => {
                    replacing = matches!(
                        action,
                        super::session::Work::Undo | super::session::Work::Replace
                    );
                    request = session.work(action, &self.root);
                }
                #[cfg(any(windows, test))]
                Input::Personal(target, style, gallery) => session.personal(target, style, gallery),
                #[cfg(windows)]
                Input::Shortcut(chord) => {
                    use crate::ui::channel_tabs::{Action, bar::Control};
                    let action = options.bindings.action(chord);
                    if let Some(i @ (5 | 6)) = action {
                        let b = &session.tabs.book;
                        let n = b.others.len() + 1;
                        let next = (b.current + if i == 5 { 1 } else { n - 1 }) % n;
                        request =
                            session.work(super::session::Work::Switch(next, None), &self.root);
                    } else if action == Some(7) {
                        request = session.press(Control::Edit(Action::Reopen));
                    } else if let Some(control) = action.and_then(|i| {
                        [
                            Control::CloseCurrent,
                            Control::Forward,
                            Control::Back,
                            Control::Edit(Action::Duplicate),
                        ]
                        .get(i)
                        .copied()
                    }) {
                        request = session.press(control);
                        if options.diagnostics {
                            (bridge.log)("channel tabs: shortcut accepted");
                        }
                    }
                }
                Input::Button(key) => {
                    if let Some(control) = view.panel.control(key) {
                        if options.diagnostics {
                            (bridge.log)("channel tabs: tab handler accepted");
                        }
                        #[cfg(any(windows, test))]
                        if let crate::ui::channel_tabs::bar::Control::Space(i) = control {
                            request = session
                                .work(super::session::Work::Switch(i as usize, None), &self.root);
                        } else {
                            request = session.press(control);
                        }
                        #[cfg(not(any(windows, test)))]
                        {
                            request = session.press(control);
                        }
                    }
                }
                #[cfg(any(windows, test))]
                Input::Gesture(slot, op) => {
                    if options.diagnostics {
                        (bridge.log)("channel tabs: gesture handler accepted");
                    }
                    request = session.gesture(slot, op);
                }
                #[cfg(any(windows, test))]
                Input::CloseSelected(slots) => {
                    request = session.close_selected(&slots);
                }
                #[cfg(any(windows, test))]
                Input::Customize(settings) => {
                    if !options.privacy && settings.apply(&mut session.tabs.book) {
                        session.bar = Default::default();
                        session
                            .bar
                            .reveal(&session.tabs, session.tabs.active(), options);
                    }
                }
                #[cfg(any(windows, test))]
                Input::Menus(menus) => {
                    if !options.privacy && crate::ui::channel_tabs::valid_menus(&menus) {
                        let book = &mut session.tabs.book;
                        if book.prefs.separate
                            && let Some(local) = &mut book.prefs.menus
                        {
                            *local = menus;
                        } else {
                            book.menus = menus;
                        }
                    }
                }
                #[cfg(any(windows, test))]
                Input::TransferEntries(entries, to, copy) => {
                    session.transfer_entries(&entries, to, copy)
                }
                #[cfg(any(windows, test))]
                Input::Batch(batch) => {
                    batch.apply(&mut session.tabs.book);
                    if options.diagnostics {
                        (bridge.log)("channel tabs: transfer applied");
                    }
                }
                #[cfg(any(windows, test))]
                Input::Library(op) => session.tabs.library(op),
                #[cfg(any(windows, test))]
                Input::OpenMember(i) => {
                    request = session.press(crate::ui::channel_tabs::bar::Control::OpenFavorite(i));
                }
                Input::SaveNew(slot, name) => session
                    .tabs
                    .save_tab(slot, crate::ui::channel_tabs::Destination::New(&name)),
                Input::Subgroup(i, name) => session.tabs.book.subgroup(i, &name),
                Input::Name(index, name) => session.tabs.book.name_group(index, &name),
                #[cfg(any(windows, test))]
                Input::Style(index, draft, gallery) => {
                    let mut book = view.book.clone();
                    if !options.privacy
                        && let Some(group) = book.groups.get_mut(index as usize)
                        && group.uid == draft.uid
                        && group.members == draft.members
                    {
                        *group = draft;
                        book.gallery = gallery;
                        if book.valid() {
                            session.tabs.book = book;
                            if options.diagnostics {
                                (bridge.log)("channel tabs: group style applied");
                            }
                        }
                    }
                }
                #[cfg(any(windows, test))]
                Input::Native(target, action) => {
                    if options.diagnostics {
                        (bridge.log)("channel tabs: native action accepted");
                    }
                    use super::session::NativeOutcome;
                    let menu_shortcut = matches!(action, super::Native::MenuShortcut);
                    let outcome = match target {
                        super::Target::Channel(channel, guild) => {
                            session.native(channel, guild, action, lookup)
                        }
                        super::Target::User(_) => NativeOutcome::DestinationUnavailable,
                    };
                    if let NativeOutcome::Request(route) = outcome {
                        request = Some(route);
                        request_from_menu_gesture = menu_shortcut;
                    }
                    if options.diagnostics && menu_shortcut {
                        (bridge.log)(match outcome {
                            NativeOutcome::Request(_) => {
                                "channel tabs: menu shortcut route selected"
                            }
                            NativeOutcome::DestinationUnavailable => {
                                "channel tabs: menu shortcut destination unavailable"
                            }
                            NativeOutcome::NoSlot => "channel tabs: menu shortcut has no tab slot",
                            NativeOutcome::NoNewRequest => {
                                "channel tabs: menu shortcut destination already shown or pending"
                            }
                        });
                    }
                }
                #[cfg(any(not(windows), test))]
                Input::Background(channel, guild) => session.background(channel, guild, lookup),
            }
        }

        // Keep one account-local checkpoint for destructive collection edits.
        if let Some(v) = previous.as_ref()
            && v.account == user
            && v.book != session.tabs.book
        {
            // A whole-book checkpoint must never silently discard later edits.
            session.undo = (!replacing
                && v.channel == pane.channel
                && (v.book.favorites.len() > session.tabs.book.favorites.len()
                    || v.book.groups.len() > session.tabs.book.groups.len()
                    || v.book.others.len() > session.tabs.book.others.len()
                    || v.book.divider_count() > session.tabs.book.divider_count()))
            .then(|| v.book.clone());
        }
        // The first observation can precede the first successful mount.
        // Never navigate at startup if the UI is absent or incompatible.
        if let Some((target, expires)) = self.resume {
            if !allow_restore || now >= expires {
                self.resume = None;
                session.tabs.pending = None;
            } else if previous.as_ref().is_some_and(|view| {
                view.account == user
                    && view.channel == pane.channel
                    && view.revision == bridge.drawn.load(Ordering::Acquire)
            }) {
                self.resume = None;
                if session.refresh_one(target, lookup) {
                    request = Some(target);
                    request_from_menu_gesture = false;
                } else {
                    session.tabs.pending = None;
                }
            }
        }
        if let Some(route) = request {
            if self.menu_gesture.is_some() && options.diagnostics {
                (bridge.log)("channel tabs: menu shortcut navigation superseded");
            }
            self.menu_gesture = request_from_menu_gesture.then_some(route);
            self.navigator.request(route, now);
            if options.diagnostics {
                (bridge.log)("channel tabs: navigation requested");
            }
        }
        if session.tabs.pending.is_none() && session.switching.is_none() {
            self.navigator.cancel();
            if self.menu_gesture.take().is_some() && options.diagnostics {
                (bridge.log)("channel tabs: menu shortcut navigation superseded");
            }
        }
        // A newer render may have arrived while reading a busy database.
        if bridge
            .observed
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .pane
            != Some(pane)
            || bridge.off.get().is_some()
        {
            return;
        }
        match self.navigator.tick(now) {
            Step::HandedOff if options.diagnostics => {
                (bridge.log)("channel tabs: navigation handed off");
                if self.menu_gesture.is_some() {
                    (bridge.log)("channel tabs: menu shortcut navigation handed off");
                }
            }
            Step::HandedOff | Step::Waiting => {}
            Step::Failed => {
                session.navigation_failed();
                (bridge.log)("channel tabs: navigation failed or timed out");
                if self.menu_gesture.take().is_some() && options.diagnostics {
                    (bridge.log)("channel tabs: menu shortcut navigation failed");
                }
            }
        }
        let saved = session.persist(&self.root);
        if !saved && self.saving {
            (bridge.log)("channel tabs: cannot save session, keeping changes in memory");
        }
        self.saving = saved;
        let panel = session.panel(&self.labels);
        // Keep rapid selections possible while the pending indicator changes.
        // Changes to the action targets invalidate older click callbacks.
        if let Some(view) = previous
            && view.account == user
            && view.channel == pane.channel
            && view.book == session.tabs.book
        {
            if view.panel.import != panel.import || view.panel.can_undo != panel.can_undo {
                self.revision += 1;
            } else if view.panel == panel {
                return;
            }
        } else {
            self.revision += 1;
        }
        let standby = (!panel.private).then(|| {
            let mut display = panel.clone();
            display.passive = true;
            (user, Arc::new(display))
        });
        *bridge.standby.write().unwrap_or_else(|e| e.into_inner()) = standby;
        let snapshot = Snapshot {
            revision: self.revision,
            awaiting_mount: self.resume.is_some(),
            account: user,
            channel: pane.channel,
            book: session.tabs.book.clone(),
            panel,
        };
        *bridge.latest.write().unwrap_or_else(|e| e.into_inner()) = Some(Arc::new(snapshot));
        bridge.dirty.store(true, Ordering::Release);
    }
}

pub(super) fn run(bridge: Arc<Bridge>, rx: Receiver<Message>) {
    crate::hooks::guard::Breaker::new("channel tabs worker").guard(
        &bridge.log,
        || bridge.stop("worker failed"),
        || drive(&bridge, rx),
    );
    if let Some(reason) = bridge.off.get() {
        (bridge.log)(&format!("channel tabs: off ({reason})"));
    }
}

fn drive(bridge: &Bridge, rx: Receiver<Message>) {
    // When either locator could not actually be installed, no pane arrives.
    // Avoid starting any I/O in that case.
    loop {
        let Ok(msg) = rx.recv() else { return };
        if bridge.off.get().is_some() {
            return;
        }
        if let Message::Note(line) = msg {
            (bridge.log)(line);
        }
        if bridge
            .observed
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .pane
            .is_some()
        {
            break;
        }
    }
    let paths = Paths::resolve();
    let files = phoenix_store::data_dir_here();
    let mut driver = Driver::new(paths.plugin_dir(ID));
    let mut message = None;
    while bridge.off.get().is_none() {
        driver.process(bridge, message, &paths, files.as_deref(), || {
            crate::start::engine().and_then(|e| e.shared.account.lock().ok()?.user_id)
        });
        message = match rx.recv_timeout(driver.navigator.wait(Instant::now())) {
            Ok(msg) => Some(msg),
            Err(RecvTimeoutError::Disconnected) => return,
            Err(RecvTimeoutError::Timeout) => None,
        };
    }
    driver.reset(bridge);
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
