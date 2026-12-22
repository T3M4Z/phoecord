//! ChannelTabs' native chat pane surface (P.86). The UI thread hands off
//! copied ids. One worker owns the session, storage, cache and navigation.
//! The paired pane identifies the channel. Prefer the app content slot for drawing.

#[cfg(any(windows, test))]
mod drag;
mod draw;
mod driver;
#[cfg(any(windows, test))]
mod editor;
#[cfg(any(windows, test))]
mod hub;
#[cfg(windows)]
mod pointer;
#[cfg(any(windows, test))]
mod popup;
mod session;
#[cfg(test)]
mod visual;

use super::{
    ProcessMemory,
    abi::Memory,
    click,
    element::Builders,
    found::View,
    frames,
    guard::LogFn,
    typing, view_layout,
    view_wrap::{RenderCall, ViewHook, ViewHooks},
};
use crate::ui::{
    channel_tabs::{Book, Route, bar::Panel},
    context_menu::plausible_snowflake,
};
use std::cell::Cell;
use std::sync::{
    Arc, Mutex, OnceLock, RwLock,
    atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering},
    mpsc::{self, SyncSender},
};
use std::time::Duration;

pub const KEYS: usize = click::ROUTED_KEYS + (17 << 20);
pub(crate) static IMAGES: OnceLock<super::image::Images> = OnceLock::new();
static BRIDGE: OnceLock<Arc<Bridge>> = OnceLock::new();

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Pane {
    channel: u64,
    entity: u64,
    user: Option<u64>,
}

#[derive(Default, Debug, Clone, Copy)]
struct Observed {
    pane: Option<Pane>,
    hint: Option<Route>,
}

#[cfg(any(windows, test))]
#[derive(Clone, Copy, Debug)]
enum Target {
    Channel(u64, Option<u64>),
    User(u64),
}
#[cfg(any(windows, test))]
#[derive(Clone, Debug)]
enum Native {
    Foreground,
    Background,
    Favorite,
    Group(u8),
    Create(String),
}
#[cfg(any(windows, test))]
static CREATE: Mutex<Option<(u64, Target)>> = Mutex::new(None);

#[derive(Clone, Debug)]
enum Input {
    #[cfg(any(windows, test))]
    Work(session::Work),
    #[cfg(any(windows, test))]
    MenuClick(crate::ui::channel_tabs::bar::MenuClick),
    #[cfg(any(windows, test))]
    Personal(
        session::Target,
        crate::ui::channel_tabs::Group,
        Vec<Vec<u32>>,
    ),
    Button(usize),
    #[cfg(windows)]
    Shortcut(crate::ui::channel_tabs::keys::Chord),
    #[cfg(any(windows, test))]
    Gesture(u8, crate::ui::channel_tabs::bar::Gesture),
    #[cfg(any(windows, test))]
    Library(crate::ui::channel_tabs::Library),
    #[cfg(any(windows, test))]
    Batch(drag::Batch),
    #[cfg(any(windows, test))]
    TransferEntries(Vec<crate::ui::channel_tabs::Entry>, Option<usize>, bool),
    #[cfg(any(windows, test))]
    Menus(Vec<crate::ui::channel_tabs::MenuLayout>),
    #[cfg(any(windows, test))]
    Customize(Box<crate::ui::channel_tabs::personal::Settings>),
    #[cfg(any(windows, test))]
    CloseSelected(Vec<u8>),
    #[cfg(any(windows, test))]
    OpenMember(u8),
    Name(Option<u8>, String),
    Subgroup(u8, String),
    SaveNew(u8, String),
    #[cfg(any(not(windows), test))]
    Background(u64, Option<u64>),
    #[cfg(any(windows, test))]
    Native(Target, Native),
    #[cfg(any(windows, test))]
    Style(u8, crate::ui::channel_tabs::Group, Vec<Vec<u32>>),
}

#[derive(Clone, Debug)]
enum Message {
    Changed,
    Note(&'static str),
    Action(u64, Input),
}

struct Snapshot {
    revision: u64,
    awaiting_mount: bool,
    account: u64,
    channel: u64,
    book: Book,
    panel: Panel,
}

fn client_user() -> Result<Option<u64>, ()> {
    let Some(engine) = crate::start::engine() else {
        return Ok(None);
    };
    Ok(engine.shared.account.try_lock().map_err(|_| ())?.user_id)
}

/// All UI accesses are try-locks. Contention can cost a frame, never a
/// blocking read of settings, a database lookup or a process launch.
struct Bridge {
    tx: SyncSender<Message>,
    observed: Mutex<Observed>,
    latest: RwLock<Option<Arc<Snapshot>>>,
    // A cold pane can precede its cache entry. Keep only a non-interactive
    // display copy, never a second source of routing or action targets.
    standby: RwLock<Option<(u64, Arc<Panel>)>>,
    drawn: AtomicU64,
    // Claim one rendering surface per launch. A pane already returned to
    // GPUI can remain cached when the app renders, so never draw both.
    candidate: AtomicU64,
    root: OnceLock<Option<u64>>,
    entity: AtomicU64,
    dirty: AtomicBool,
    viewport: AtomicU32,
    #[cfg(any(windows, test))]
    form_pending: AtomicBool,
    trace: AtomicBool,
    paused: AtomicBool,
    off: OnceLock<&'static str>,
    log: LogFn,
}

impl Bridge {
    fn new(tx: SyncSender<Message>, log: LogFn) -> Self {
        Self {
            tx,
            observed: Mutex::default(),
            latest: RwLock::default(),
            standby: RwLock::default(),
            drawn: AtomicU64::new(0),
            candidate: AtomicU64::new(0),
            root: OnceLock::new(),
            entity: AtomicU64::new(0),
            dirty: AtomicBool::new(false),
            viewport: AtomicU32::new(0),
            #[cfg(any(windows, test))]
            form_pending: AtomicBool::new(false),
            trace: AtomicBool::new(false),
            paused: AtomicBool::new(false),
            off: OnceLock::new(),
            log,
        }
    }

    fn standby(&self, user: Option<u64>) -> Option<Arc<Panel>> {
        let user = user?;
        let cache = self.standby.try_read().ok()?;
        let (account, panel) = cache.as_ref()?;
        (*account == user && !self.paused.load(Ordering::Acquire)).then(|| panel.clone())
    }

    fn observe(&self, pane: Option<Pane>) -> Option<Arc<Snapshot>> {
        if self.paused.load(Ordering::Acquire) {
            return None;
        }
        let Ok(mut current) = self.observed.try_lock() else {
            // Retry on a fresh frame, even when this pane was only rendered
            // once during a sidebar or history transition.
            self.drawn.store(0, Ordering::Release);
            if let Some(pane) = pane {
                self.entity.store(pane.entity, Ordering::Release);
                self.dirty.store(true, Ordering::Release);
            }
            return None;
        };
        if current.pane != pane {
            current.pane = pane;
            if matches!(self.root.get(), Some(Some(_))) {
                self.dirty.store(true, Ordering::Release);
            }
            self.drawn.store(0, Ordering::Release);
            if let Some(p) = pane {
                self.entity.store(p.entity, Ordering::Release);
            }
            let _ = self.tx.try_send(Message::Changed);
        }
        drop(current);
        let pane = pane?;
        let Ok(latest) = self.latest.try_read() else {
            self.dirty.store(true, Ordering::Release);
            return None;
        };
        let snapshot = latest.clone()?;
        (pane.channel == snapshot.channel && pane.user.is_none_or(|u| u == snapshot.account))
            .then_some(snapshot)
    }

    // Only the worker changes this flag. Inactive hooks do not schedule
    // callbacks or collect channel ids. A new session needs a new frame.
    fn pause(&self, paused: bool) {
        if self.paused.swap(paused, Ordering::AcqRel) != paused {
            self.drawn.store(0, Ordering::Release);
            *self.observed.lock().unwrap_or_else(|e| e.into_inner()) = Observed::default();
            self.dirty.store(true, Ordering::Release);
        }
    }

    fn hint(&self, route: Route) {
        if let Ok(mut current) = self.observed.try_lock()
            && current.hint != Some(route)
        {
            current.hint = Some(route);
            let _ = self.tx.try_send(Message::Changed);
        }
    }

    fn trace(&self, line: &'static str) {
        if self.trace.load(Ordering::Acquire) {
            self.note(line);
        }
    }
    fn send(&self, input: Input) {
        let revision = self.drawn.load(Ordering::Acquire);
        if revision != 0 && !self.paused.load(Ordering::Acquire) && self.off.get().is_none() {
            let _ = self.tx.try_send(Message::Action(revision, input));
        }
    }

    fn note(&self, line: &'static str) {
        let _ = self.tx.try_send(Message::Note(line));
    }

    fn stop(&self, reason: &'static str) {
        if self.off.set(reason).is_ok() {
            self.drawn.store(0, Ordering::Release);
            self.dirty.store(true, Ordering::Release);
            let _ = self.tx.try_send(Message::Changed);
        }
    }
}

pub(super) fn menu_language() -> Option<String> {
    let bridge = BRIDGE.get()?;
    if bridge.off.get().is_some() {
        return None;
    }
    // A cold pane must not drop the catalog until the next background
    // refresh. Visibility and clicks still require a live drawn revision.
    let latest = bridge.latest.read().unwrap_or_else(|e| e.into_inner());
    Some(
        latest
            .as_ref()
            .map_or_else(|| "en".into(), |frame| frame.panel.language.clone()),
    )
}

pub(super) fn menu_ready() -> bool {
    BRIDGE
        .get()
        .is_some_and(|bridge| bridge.drawn.load(Ordering::Acquire) != 0)
}

pub(super) fn background(channel: u64, guild: Option<u64>) {
    if plausible_snowflake(channel)
        && guild.is_none_or(plausible_snowflake)
        && let Some(bridge) = BRIDGE.get()
    {
        #[cfg(not(windows))]
        bridge.send(Input::Background(channel, guild));
        #[cfg(windows)]
        pointer::native(bridge, Target::Channel(channel, guild));
    }
}

#[cfg(windows)]
pub(super) fn direct(user: u64) {
    if plausible_snowflake(user)
        && let Some(bridge) = BRIDGE.get()
    {
        pointer::native(bridge, Target::User(user));
    }
}

// ChatPaneView starts with Option<ChannelId>. Only read the discriminant
// and value. The id must also resolve through this account or a matching
// local view before the worker can display a tab.
fn pane_channel(memory: &impl Memory, state: usize) -> Option<u64> {
    let mut field = [0; 16];
    if state == 0 || !memory.read(state, &mut field) || field[..4] != 1u32.to_le_bytes() {
        return None;
    }
    let id = u64::from_le_bytes(field[8..].try_into().ok()?);
    plausible_snowflake(id).then_some(id)
}

fn typing_route(memory: &impl Memory, state: usize) -> Option<Route> {
    let channel = typing::channel_of(memory, state)?;
    let tag = state.checked_add(typing::GUILD + view_layout::current().typing_shift)?;
    let guild = match memory.word(tag)? {
        0 => None,
        1 => Some(memory.word(tag.checked_add(8)?)? as u64),
        _ => return None,
    };
    let route = Route { channel, guild };
    route.valid().then_some(route)
}

// A pair is local to one synchronous render. An inner call without its
// wrapper, a nested wrapper or multiple inner calls cannot mount anything.
#[derive(Clone, Copy, Default)]
struct Pair {
    depth: usize,
    seen: bool,
    pane: Option<Pane>,
}

impl Pair {
    fn enter(&mut self) {
        self.depth += 1;
        self.pane = None;
        self.seen = self.depth != 1;
    }

    fn capture(&mut self, pane: Option<Pane>) {
        if self.depth == 1 {
            self.pane = if self.seen { None } else { pane };
            self.seen = true;
        }
    }

    fn finish(&mut self) -> Option<Pane> {
        self.depth = self.depth.saturating_sub(1);
        (self.depth == 0).then(|| self.pane.take()).flatten()
    }
}

thread_local! {
    static PAIR: Cell<Pair> = Cell::default();
}

fn pair<T>(apply: impl FnOnce(&mut Pair) -> T) -> T {
    PAIR.with(|slot| {
        let mut state = slot.take();
        let value = apply(&mut state);
        slot.set(state);
        value
    })
}

struct Surface<M> {
    memory: M,
    image: std::ops::Range<usize>,
    bridge: Arc<Bridge>,
    builders: Builders,
    frames: Option<frames::Frames>,
    next_poll: AtomicU32,
    mounted: AtomicBool,
    missed: AtomicBool,
}

impl<M: Memory> Surface<M> {
    fn pane(&self, call: &RenderCall) -> Option<Pane> {
        Some(Pane {
            channel: pane_channel(&self.memory, call.state)?,
            entity: frames::entity_of(&self.memory, call.cx)?,
            user: client_user().ok()?,
        })
    }

    fn fallback_frame(&self, call: &RenderCall) {
        let Some(frames) = self.frames else { return };
        if call.window == 0 || self.memory.word(call.cx).is_none_or(|app| app == 0) {
            return;
        }
        let now = frames::now_ms();
        let due = self.next_poll.load(Ordering::Relaxed);
        if frames::watching(now) || (due != 0 && !frames::has_come(now, due)) {
            return;
        }
        // No overlay watcher in this launch. Ask GPUI for one delayed
        // render using only the live inner render's Window and Context.
        // SAFETY: this is ChatPaneView::render with a checked entity id.
        let result = unsafe {
            frames.request_in(
                &self.memory,
                call.window,
                call.cx,
                Duration::from_millis(250),
            )
        };
        if result.is_ok() {
            self.next_poll
                .store(now.wrapping_add(240), Ordering::Relaxed);
        }
    }

    fn render(&self, call: &RenderCall) {
        let pane = pair(Pair::finish);
        if self.bridge.paused.load(Ordering::Acquire) {
            return;
        }
        if pane.is_none() && !self.missed.swap(true, Ordering::Relaxed) {
            self.bridge
                .note("channel tabs: waiting for a paired chat with a readable channel and entity");
        }
        // The third word of the outer AnyElement is a vtable. Refuse an
        // unrelated return slot before telling the worker about this pane.
        if pane.is_some()
            && !call
                .out
                .checked_add(16)
                .and_then(|at| self.memory.word(at))
                .is_some_and(|vtable| self.image.contains(&vtable))
        {
            self.bridge.stop("chat element vtable outside client image");
            return;
        }
        let Some(snapshot) = self.bridge.observe(pane) else {
            if self.bridge.root.get() == Some(&None)
                && let Some(pane) = pane
            {
                self.paint_standby(call.out, pane.user);
            }
            return;
        };
        if self
            .bridge
            .root
            .get_or_init(|| {
                let id = self.bridge.candidate.load(Ordering::Acquire);
                if id != 0 && frames::watching(frames::now_ms()) {
                    self.bridge.dirty.store(true, Ordering::Release);
                    Some(id)
                } else {
                    None
                }
            })
            .is_none()
        {
            self.paint(call.out, &snapshot, "channel tabs: mounted on chat pane");
        }
    }

    fn app(&self, call: &RenderCall) {
        let bridge = &self.bridge;
        if bridge.paused.load(Ordering::Acquire) || matches!(bridge.root.get(), Some(None)) {
            return;
        }
        let Some(out) = call.out.checked_add(super::overlay::APP_CONTENT) else {
            return;
        };
        let Some(root) = frames::entity_of(&self.memory, call.cx).filter(|id| *id != 0) else {
            return;
        };
        if !super::element::holds_element(&self.memory, out)
            || !out
                .checked_add(16)
                .and_then(|p| self.memory.word(p))
                .is_some_and(|v| self.image.contains(&v))
        {
            if bridge.root.get() == Some(&Some(root)) {
                bridge.stop("invalid app content");
            }
            return;
        }
        // Only use the root with an active frame task to refresh it.
        if bridge.root.get().is_none() {
            bridge.candidate.store(root, Ordering::Release);
            if !frames::watching(frames::now_ms()) {
                return;
            }
        }
        if *bridge.root.get_or_init(|| Some(root)) != Some(root) {
            return;
        }
        #[cfg(windows)]
        pointer::prepare(bridge);
        let Ok(observed) = bridge.observed.try_lock() else {
            bridge.dirty.store(true, Ordering::Release);
            return;
        };
        let Some(pane) = observed.pane else { return };
        drop(observed);
        let Ok(user) = client_user() else {
            bridge.dirty.store(true, Ordering::Release);
            return;
        };
        if user.is_some() && pane.user.is_some() && user != pane.user {
            return;
        }
        let Ok(latest) = bridge.latest.try_read() else {
            bridge.dirty.store(true, Ordering::Release);
            return;
        };
        let snapshot = latest.clone();
        drop(latest);
        let account = user.or(pane.user);
        if let Some(snapshot) = snapshot
            && snapshot.channel == pane.channel
            && account.is_none_or(|id| id == snapshot.account)
        {
            self.paint(out, &snapshot, "channel tabs: mounted on app content");
        } else {
            self.paint_standby(out, account);
        }
    }

    fn paint_standby(&self, out: usize, user: Option<u64>) {
        self.bridge.drawn.store(0, Ordering::Release);
        if let Some(panel) = self.bridge.standby(user) {
            // SAFETY: the same validated surface as paint. No pointer frame,
            // click handlers, popups or startup acknowledgements while cold.
            if let Err(reason) = unsafe { draw::mount(&self.builders, &self.memory, out, &panel) } {
                self.bridge.stop(reason);
            }
        }
    }

    fn paint(&self, out: usize, snapshot: &Arc<Snapshot>, message: &'static str) {
        // SAFETY: both callers validate a current GPUI output slot on the
        // render thread, before its original element is returned.
        #[cfg(windows)]
        drag::sync(snapshot.revision);
        // SAFETY: both callers supply this frame's validated GPUI result.
        match unsafe { draw::mount(&self.builders, &self.memory, out, &snapshot.panel) } {
            Ok(()) => {
                #[cfg(windows)]
                if snapshot.panel.viewport != 0 {
                    // SAFETY: compose on the same validated render result as the strip.
                    unsafe {
                        popup::paint(&self.bridge, &self.builders, &self.memory, out, snapshot);
                        editor::paint(&self.bridge, &self.builders, &self.memory, out, snapshot);
                        hub::paint(&self.bridge, &self.builders, &self.memory, out, snapshot);
                        let _ = drag::ghost(&self.builders, &self.memory, out, snapshot);
                    }
                    pointer::publish(snapshot);
                }
                let before = self.bridge.drawn.swap(snapshot.revision, Ordering::AcqRel);
                if snapshot.awaiting_mount && before != snapshot.revision {
                    let _ = self.bridge.tx.try_send(Message::Changed);
                }
                if !self.mounted.swap(true, Ordering::Relaxed) {
                    self.bridge.note(message);
                }
            }
            Err(reason) => self.bridge.stop(reason),
        }
    }
}

struct Hook<M>(Arc<Surface<M>>);

impl<M: Memory + Send + Sync + 'static> ViewHook for Hook<M> {
    fn before(&self, call: &RenderCall) {
        if self.0.bridge.off.get().is_some() {
            return;
        }
        match call.view {
            View::ChatPaneElement => pair(Pair::enter),
            View::Typing if !self.0.bridge.paused.load(Ordering::Acquire) => {
                if let Some(route) = typing_route(&self.0.memory, call.state) {
                    self.0.bridge.hint(route);
                }
            }
            _ => {}
        }
    }

    fn after(&self, call: &RenderCall) {
        if self.0.bridge.off.get().is_some() {
            return;
        }
        match call.view {
            View::ChatPane
                if !self.0.bridge.paused.load(Ordering::Acquire) && pair(|p| p.depth == 1) =>
            {
                let pane = self.0.pane(call);
                pair(|p| p.capture(pane));
                if pane.is_some() {
                    self.0.fallback_frame(call);
                }
            }
            View::ChatPaneElement => self.0.render(call),
            View::App => self.0.app(call),
            _ => {}
        }
    }
}

/// # Safety
/// Both renders, the builders and frame functions belong to this client.
/// Register once before installing the view wraps.
pub(crate) unsafe fn add(
    hooks: &mut ViewHooks,
    builders: Builders,
    frames: frames::Frames,
    image: std::ops::Range<usize>,
    has_typing: bool,
    has_app: bool,
    log: LogFn,
) -> Result<(), &'static str> {
    let (tx, rx) = mpsc::sync_channel(64);
    let bridge = Arc::new(Bridge::new(tx, log));
    BRIDGE
        .set(bridge.clone())
        .map_err(|_| "already registered")?;
    let worker = bridge.clone();
    std::thread::Builder::new()
        .name("phoecord-channel-tabs".into())
        .spawn(move || driver::run(worker, rx))
        .map_err(|_| "worker unavailable")?;
    let buttons = bridge.clone();
    if !click::route(KEYS, move |key, _app| {
        buttons.trace("channel tabs: GPUI click callback");
        buttons.send(Input::Button(key))
    }) {
        bridge.stop("click keys unavailable");
        return Err("click keys unavailable");
    }
    let redraw = bridge.clone();
    frames::add_task(move |app, _| {
        #[cfg(windows)]
        pointer::check_focus(&redraw);
        #[cfg(any(windows, test))]
        if redraw.form_pending.swap(false, Ordering::AcqRel) {
            super::modal::redraw_if_wanted(app);
        }
        if redraw.dirty.swap(false, Ordering::AcqRel) {
            let entity = redraw
                .root
                .get()
                .copied()
                .flatten()
                .unwrap_or_else(|| redraw.entity.load(Ordering::Acquire));
            if entity != 0 {
                // SAFETY: the watch chain runs outside draw on the UI
                // thread with the live App. The id includes its generation.
                unsafe { frames::notify(app, entity) };
            }
        }
    });
    let shared = Arc::new(Surface {
        memory: ProcessMemory,
        image,
        bridge,
        builders,
        frames: Some(frames),
        next_poll: AtomicU32::new(0),
        mounted: AtomicBool::new(false),
        missed: AtomicBool::new(false),
    });
    if has_app {
        hooks.add(View::App, Hook(shared.clone()));
    }
    hooks.add(View::ChatPaneElement, Hook(shared.clone()));
    hooks.add(View::ChatPane, Hook(shared.clone()));
    if has_typing {
        hooks.add(View::Typing, Hook(shared));
    }
    Ok(())
}

// Keep local group names out of plugin and proxy event delivery. Saving
// goes through the same revision and active-account gate as a tab click.
pub(crate) fn local_form(events: &mut Vec<crate::ui::modal::Outgoing>) {
    use crate::ui::modal::Outgoing;
    let mut field = None;
    events.retain(|event| {
        if event.plugin() != "channel_tabs" {
            return true;
        }
        match event {
            Outgoing::Field {
                modal,
                field: key,
                value,
                ..
            } if key == "name" => field = Some((modal.clone(), value.clone())),
            Outgoing::Action { modal, action, .. } if action == "save" => {
                if let Some((id, value)) = field.take()
                    && id == *modal
                    && let Some((kind, rest)) = id.split_once('_')
                    && matches!(kind, "folder" | "savegroup" | "native" | "style" | "sub")
                    && let Some((r, g)) = rest.split_once('_')
                    && let (Ok(rev), Ok(index)) = (r.parse::<u64>(), g.parse::<u8>())
                    && let Some(bridge) = BRIDGE.get()
                    && bridge.drawn.load(Ordering::Acquire) == rev
                {
                    if kind == "style" {
                        #[cfg(any(windows, test))]
                        editor::field(bridge, rev, index, &value);
                        return false;
                    }
                    if kind == "native" {
                        #[cfg(any(windows, test))]
                        if let Some((r, target)) =
                            CREATE.lock().unwrap_or_else(|e| e.into_inner()).take()
                            && r == rev
                        {
                            let _ = bridge.tx.try_send(Message::Action(
                                rev,
                                Input::Native(target, Native::Create(value)),
                            ));
                        }
                        return false;
                    }
                    let _ = bridge.tx.try_send(Message::Action(
                        rev,
                        if kind == "sub" {
                            Input::Subgroup(index, value)
                        } else if kind == "savegroup" {
                            Input::SaveNew(index, value)
                        } else {
                            Input::Name((index != u8::MAX).then_some(index), value)
                        },
                    ));
                }
            }
            _ => {}
        }
        false
    });
}

pub(super) fn can_record() -> bool {
    #[cfg(windows)]
    {
        pointer::can_record()
    }
    #[cfg(not(windows))]
    {
        false
    }
}

#[cfg(windows)]
static DESIGN_REQUEST: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);
#[cfg(windows)]
pub(super) fn request_designer() {
    let mut req = DESIGN_REQUEST.lock().unwrap_or_else(|e| e.into_inner());
    *req = Some(std::time::Instant::now());
}
#[cfg(windows)]
pub(crate) fn designer_pending() -> bool {
    DESIGN_REQUEST
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .is_some_and(|at| at.elapsed().as_secs() < 120)
}
