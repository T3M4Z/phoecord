//! Exercise the real render pair, click queue, worker state, persistence and
//! panel builder with native functions replaced by the existing GPUI stand-in.

use super::super::{Hook, Pair, Pane, Surface, pair, pane_channel, typing_route};
use super::*;
use crate::hooks::{
    abi::Memory,
    element::stand_in::{self, Call},
    found::View,
    typing, view_layout,
    view_wrap::{RenderCall, ViewHook},
};
use crate::ui::channel_tabs::{Action, Route, bar::Control, store};
use phoecord_transport::phoenix_store::channels::Channel;
use std::sync::{
    atomic::{AtomicBool, AtomicU32},
    mpsc,
};

const ME: u64 = 1_000_000_000_000_000_000;
const A: u64 = ME + 1;
const B: u64 = ME + 2;
const C: u64 = ME + 3;
const DM: u64 = ME + 4;
const SERVER: u64 = ME + 10;
const ENTITY: u64 = (2 << 32) + 35;

fn cached(channel: u64, guild: Option<u64>) -> Option<Channel> {
    let (name, server) = match channel {
        A => ("general", Some(SERVER)),
        B => ("music", Some(SERVER)),
        C => ("other", Some(SERVER + 1)),
        DM => ("friend", None),
        _ => return None,
    };
    if guild.is_some_and(|g| g != server.unwrap_or(0)) {
        return None;
    }
    Some(Channel {
        name: Some(name.into()),
        guild: server,
        ..Channel::default()
    })
}

struct Client {
    bridge: Arc<Bridge>,
    rx: Receiver<Message>,
    driver: Driver,
    config: Config,
    now: Instant,
    _tmp: tempfile::TempDir,
}

impl Client {
    fn new() -> Self {
        let (tx, rx) = mpsc::sync_channel(64);
        let tmp = tempfile::tempdir().unwrap();
        let mut config = Config::default();
        config.set_enabled(ID, true).unwrap();
        Self {
            bridge: Arc::new(Bridge::new(tx, Arc::new(|_| {}))),
            rx,
            config,
            driver: Driver::new(tmp.path().to_path_buf()),
            now: Instant::now(),
            _tmp: tmp,
        }
    }

    fn pump(&mut self, user: u64) {
        let next = self.rx.try_recv().ok();
        self.driver
            .update(&self.bridge, next, &self.config, user, &cached, self.now);
    }

    fn paint(&mut self, channel: u64) -> Arc<Snapshot> {
        let pane = Some(Pane {
            channel,
            entity: ENTITY,
            user: Some(ME),
        });
        self.bridge.observe(pane);
        self.pump(ME);
        let frame = self.bridge.observe(pane).unwrap();
        self.bridge.drawn.store(frame.revision, Ordering::Release);
        frame
    }

    fn click(&mut self, input: Input) {
        self.bridge.send(input);
        self.pump(ME);
    }

    fn session(&self) -> &Session {
        self.driver.session.as_ref().unwrap()
    }
}

fn action(action: Action) -> Input {
    Input::Button(Control::Edit(action).key())
}

#[test]
fn guild_to_guild_to_dm_with_manual_history_and_background_open() {
    let mut c = Client::new();
    let a = c.paint(A);
    assert_eq!(a.book.selected, Some(0));
    c.click(action(Action::Duplicate));
    let b = c.paint(B);
    assert_eq!(b.book.tabs[0].route.channel, A);
    assert_eq!(b.book.tabs[1].route.channel, B);
    c.click(Input::Background(C, Some(SERVER + 1)));
    assert_eq!(c.session().tabs.active(), Some(1));
    assert_eq!(c.session().tabs.pending, None);
    c.paint(B);
    c.click(Input::Background(DM, None));
    c.paint(B);
    c.click(action(Action::Select(2)));
    assert_eq!(c.session().tabs.active(), Some(1));
    assert_eq!(c.session().tabs.pending, Some(2));
    // Another click on the same visible frame wins before either launch.
    c.click(action(Action::Select(3)));
    assert_eq!(c.session().tabs.pending, Some(3));
    let other = c.paint(C);
    assert_eq!(other.book.selected, Some(2));
    assert_eq!(other.book.tabs[2].route.guild, Some(SERVER + 1));
    let dm = c.paint(DM);
    assert_eq!(dm.book.selected, Some(3));
    assert_eq!(dm.book.tabs[3].route.guild, None);
    assert!(
        dm.panel
            .strip
            .iter()
            .any(|b| b.active && b.label == "@friend")
    );
    assert!(c.session().tabs.pending.is_none());
    assert_eq!(c.paint(A).book.selected, Some(0));
    assert_eq!(c.paint(B).book.selected, Some(1));
    let saved = store::load(&c.driver.root, ME).unwrap();
    assert_eq!(saved, c.session().tabs.book);
    assert_eq!(saved.tabs.len(), 4);
}

#[test]
fn worker_rechecks_the_config_and_account_before_reading_real_cache_files_or_clicks() {
    use rusqlite::{Connection, params};
    use serde_json::json;
    use std::fs;

    let temp = tempfile::tempdir().unwrap();
    let files = temp.path().join("phoenix");
    let paths = Paths {
        config: temp.path().join("config.toml"),
        data: temp.path().join("phoecord"),
    };
    let other = ME + 80;
    for (account, name) in [(ME, "original"), (other, "second")] {
        let dir = files.join("store").join(account.to_string());
        fs::create_dir_all(&dir).unwrap();
        let db = Connection::open(dir.join("cache.sqlite")).unwrap();
        db.execute(
            "CREATE TABLE channels (k TEXT PRIMARY KEY, v BLOB NOT NULL) WITHOUT ROWID",
            [],
        )
        .unwrap();
        for (guild, id, row) in [
            (
                SERVER,
                A,
                json!({"id":A, "type":0, "name":name, "guild_id":SERVER}),
            ),
            (
                0,
                DM,
                json!({"id":DM, "type":1, "recipients":[{"id":B, "global_name":"Eli"}]}),
            ),
        ] {
            db.execute(
                "INSERT INTO channels VALUES (?1, ?2)",
                params![format!("{guild:020}:{id:020}"), row.to_string().as_bytes()],
            )
            .unwrap();
        }
    }
    fs::write(
        files.join("device_prefs.json"),
        format!(r#"{{"desktop.main_account":"{ME}"}}"#),
    )
    .unwrap();
    let prefs = |user: u64| {
        let value = json!({"desktop.main_account":user.to_string()});
        fs::write(files.join("roaming_prefs.json"), value.to_string()).unwrap();
    };
    prefs(ME);
    let mut config = Config::default();
    config.set_enabled(ID, true).unwrap();
    config.save(&paths.config).unwrap();
    let (tx, rx) = mpsc::sync_channel(64);
    let bridge = Bridge::new(tx, Arc::new(|_| {}));
    let mut driver = Driver::new(paths.plugin_dir(ID));
    let wake = |d: &mut Driver, client: Option<u64>| {
        d.process(&bridge, rx.try_recv().ok(), &paths, Some(&files), || client);
    };
    let pane = Some(Pane {
        channel: A,
        entity: ENTITY,
        user: None,
    });
    assert!(bridge.observe(pane).is_none());
    wake(&mut driver, None);
    let first = bridge.observe(pane).unwrap();
    assert_eq!(first.panel.strip[0].label, "#original");
    bridge.drawn.store(first.revision, Ordering::Release);
    bridge.send(Input::Background(DM, None));
    wake(&mut driver, Some(ME));
    let frame = bridge.observe(pane).unwrap();
    assert_eq!(frame.panel.strip[2].label, "@Eli");
    assert_eq!(frame.book.selected, Some(0));
    bridge.drawn.store(frame.revision, Ordering::Release);

    // Account switch while a click from the old UI is waiting. The
    // rendered channel id remains the same across the switch.
    bridge.send(action(Action::Close(1)));
    prefs(other);
    wake(&mut driver, Some(ME));
    assert!(bridge.paused.load(Ordering::Acquire));
    assert!(bridge.observe(pane).is_none());
    assert_eq!(store::load(&driver.root, ME).unwrap(), frame.book);
    wake(&mut driver, Some(other));
    assert!(bridge.observe(pane).is_none());
    wake(&mut driver, Some(other));
    let second = bridge.observe(pane).unwrap();
    assert_eq!(second.account, other);
    assert_eq!(second.panel.strip[0].label, "#second");
    assert_eq!(second.book.tabs.len(), 1);
    assert_ne!(second.revision, frame.revision);

    config.set_enabled(ID, false).unwrap();
    config.save(&paths.config).unwrap();
    wake(&mut driver, Some(other));
    assert!(bridge.observe(pane).is_none());
    assert!(driver.session.is_none());
    prefs(ME);
    config.set_enabled(ID, true).unwrap();
    config.save(&paths.config).unwrap();
    wake(&mut driver, Some(ME));
    bridge.observe(pane);
    wake(&mut driver, Some(ME));
    let restored = bridge.observe(pane).unwrap();
    assert_eq!(restored.book, frame.book);
    assert_eq!(restored.panel, frame.panel);
    assert_eq!(store::load(&driver.root, other).unwrap(), second.book);
}

#[test]
fn stale_clicks_after_close_account_switch_or_disable_are_ignored() {
    let mut c = Client::new();
    c.paint(A);
    c.click(Input::Background(B, None));
    c.paint(A);
    c.bridge.send(action(Action::Close(1)));
    c.bridge.send(action(Action::Select(1)));
    c.pump(ME);
    c.pump(ME);
    assert_eq!(c.session().tabs.book.tabs.len(), 1);
    assert_eq!(c.session().tabs.pending, None);
    c.paint(A);
    c.click(Input::Background(C, None));
    c.paint(A);
    c.bridge.send(action(Action::Select(1)));
    let second = ME + 99;
    c.pump(second);
    assert!(c.driver.session.is_none());
    assert!(c.bridge.latest.read().unwrap().is_none());
    assert_eq!(c.bridge.drawn.load(Ordering::Acquire), 0);
    c.pump(second); // Old pane cannot silently enter the new account's book.
    assert!(c.driver.session.is_none());
    c.bridge.observe(Some(Pane {
        channel: DM,
        entity: ENTITY,
        user: Some(second),
    }));
    c.pump(second);
    assert_eq!(c.session().tabs.book.tabs.len(), 1);
    assert_eq!(store::load(&c.driver.root, ME).unwrap().tabs.len(), 2);
    assert_eq!(
        store::load(&c.driver.root, second).unwrap().tabs[0]
            .route
            .channel,
        DM
    );
    c.driver.reset(&c.bridge);
    c.bridge.send(action(Action::Duplicate));
    assert!(c.rx.try_recv().is_err());
    let a = c.paint(A);
    assert_eq!(a.book.tabs.len(), 2);
    assert_eq!(a.book.tabs[1].route.channel, C);
    assert!(c.session().tabs.pending.is_none());
    assert_eq!(account(Some(ME), Some(second)), None);
    assert_eq!(account(None, Some(ME)), Some(ME));
    assert_eq!(account(Some(ME), None), Some(ME));
    assert_eq!(account(Some(42), None), None);
    assert_eq!(account(None, None), None);
}

#[test]
fn restore_is_opt_in_once_and_only_to_a_known_cached_route() {
    for (enabled, available) in [(true, true), (true, false), (false, true)] {
        let mut c = Client::new();
        c.paint(A);
        c.click(Input::Background(B, None));
        c.paint(B);
        c.config
            .plugins
            .get_mut(ID)
            .unwrap()
            .insert("restoreSelected".into(), enabled.into());
        let mut book = store::load(&c.driver.root, ME).unwrap();
        if !available {
            book.tabs[1].route.channel = ME + 888;
            store::save(&c.driver.root, ME, &book).unwrap();
        }
        c.driver = Driver::new(c.driver.root.clone());
        c.paint(A);
        assert_eq!(c.session().tabs.active(), Some(0));
        assert_eq!(
            c.session().tabs.pending,
            (enabled && available).then_some(1)
        );
        // The worker has to see that the first panel really mounted.
        assert_eq!(c.driver.navigator.wait(c.now), Duration::from_secs(1));
        c.pump(ME);
        assert_eq!(
            c.driver.navigator.wait(c.now) < Duration::from_secs(1),
            enabled && available
        );
        // A delayed worker must not start a stale link or retry automatically.
        c.now += Duration::from_secs(8);
        c.paint(A);
        assert!(c.session().tabs.pending.is_none());
        assert_eq!(c.session().tabs.failed, (enabled && available).then_some(1));
        c.driver.reset(&c.bridge);
        store::save(&c.driver.root, ME, &book).unwrap();
        c.paint(A);
        assert!(c.session().tabs.pending.is_none());
        assert_eq!(c.session().tabs.active(), Some(0));
    }
}

#[test]
fn no_startup_handoff_before_mount_or_after_a_manual_navigation() {
    for manual in [false, true] {
        let mut c = Client::new();
        c.paint(A);
        c.click(Input::Background(B, None));
        c.paint(B);
        c.driver.reset(&c.bridge);
        c.driver = Driver::new(c.driver.root.clone());
        c.config
            .plugins
            .get_mut(ID)
            .unwrap()
            .insert("restoreSelected".into(), true.into());
        let pane = Some(Pane {
            channel: A,
            entity: ENTITY,
            user: Some(ME),
        });
        assert!(c.bridge.observe(pane).is_none());
        c.pump(ME);
        assert!(c.driver.resume.is_some());
        assert_eq!(c.bridge.drawn.load(Ordering::Acquire), 0);
        c.pump(ME);
        assert_eq!(c.driver.navigator.wait(c.now), Duration::from_secs(1));
        if manual {
            c.paint(C);
        } else {
            c.now += Duration::from_secs(8);
            c.pump(ME);
        }
        assert!(c.driver.resume.is_none());
        assert!(c.session().tabs.pending.is_none());
        assert_eq!(c.driver.navigator.wait(c.now), Duration::from_secs(1));
        assert_eq!(
            c.session().tabs.shown.unwrap().channel,
            if manual { C } else { A }
        );
    }
}

#[test]
fn unreadable_store_wrong_guild_and_unresolved_panes_fail_closed() {
    let mut c = Client::new();
    let path = c.driver.root.join(format!("{ME}.json"));
    std::fs::write(&path, "future format").unwrap();
    assert_eq!(
        c.paint(A).panel.notice.as_deref(),
        Some("Session not saved")
    );
    c.click(Input::Background(C, Some(SERVER)));
    assert_eq!(c.session().tabs.book.tabs.len(), 1);
    let unknown = ME + 88;
    let pane = Some(Pane {
        channel: unknown,
        entity: ENTITY,
        user: Some(ME),
    });
    assert!(c.bridge.observe(pane).is_none());
    c.pump(ME);
    assert!(c.bridge.latest.read().unwrap().is_none());
    c.bridge.hint(Route {
        channel: DM,
        guild: None,
    });
    c.pump(ME);
    assert!(c.bridge.latest.read().unwrap().is_none());
    c.bridge.hint(Route {
        channel: unknown,
        guild: None,
    });
    c.pump(ME);
    let resolved = c.bridge.observe(pane).unwrap();
    assert_eq!(resolved.book.tabs[0].route.channel, unknown);
    assert!(resolved.panel.strip[0].label.contains("Direct message"));
    assert_eq!(std::fs::read_to_string(path).unwrap(), "future format");
}

const ORIGINAL: [u64; 4] = [0x1000, 0x3000, 0x7000, 0];
const STATE: usize = 0x200;
const CX: usize = 0x300;
const INDICATOR: usize = 0x500;

struct Words {
    out: usize,
    tag: u32,
    channel: u64,
    guild_tag: u64,
    guild: u64,
}

impl Memory for Words {
    fn read(&self, addr: usize, buf: &mut [u8]) -> bool {
        if addr == STATE && buf.len() == 16 {
            buf[..4].copy_from_slice(&self.tag.to_le_bytes());
            buf[8..].copy_from_slice(&self.channel.to_le_bytes());
            return true;
        }
        let base = INDICATOR + view_layout::current().typing_shift;
        let value = match addr {
            p if p == CX + 8 => ENTITY,
            p if p == base + typing::CHANNEL => self.channel,
            p if p == base + typing::GUILD => self.guild_tag,
            p if p == base + typing::GUILD + 8 => self.guild,
            p if p >= self.out && p - self.out < 32 => ORIGINAL[(p - self.out) / 8],
            _ => return false,
        };
        buf.copy_from_slice(&value.to_le_bytes());
        true
    }
}

#[test]
fn rejects_broken_layouts_and_unpaired_or_ambiguous_renders() {
    let mut memory = Words {
        out: 0x4000,
        tag: 1,
        channel: A,
        guild_tag: 1,
        guild: SERVER,
    };
    assert_eq!(pane_channel(&memory, STATE), Some(A));
    assert_eq!(pane_channel(&memory, 0), None);
    assert_eq!(
        typing_route(&memory, INDICATOR),
        Some(Route {
            channel: A,
            guild: Some(SERVER)
        })
    );
    memory.guild = 4;
    assert_eq!(typing_route(&memory, INDICATOR), None);
    memory.guild_tag = 0;
    assert_eq!(typing_route(&memory, INDICATOR).unwrap().guild, None);
    memory.guild_tag = 2;
    assert_eq!(typing_route(&memory, INDICATOR), None);
    memory.tag = 0;
    assert_eq!(pane_channel(&memory, STATE), None);
    memory.tag = 1;
    memory.channel = 5;
    assert_eq!(pane_channel(&memory, STATE), None);
    let mut pair = Pair::default();
    let pane = Some(Pane {
        channel: A,
        entity: ENTITY,
        user: None,
    });
    pair.capture(pane);
    assert_eq!(pair.finish(), None);
    pair.enter();
    pair.capture(pane);
    pair.capture(pane);
    assert_eq!(pair.finish(), None);
    pair.enter();
    pair.capture(pane);
    pair.enter();
    pair.capture(pane);
    assert_eq!(pair.finish(), None);
    assert_eq!(pair.finish(), None);
    pair.enter();
    pair.capture(pane);
    assert_eq!(pair.finish(), pane);
    assert_eq!(pair.finish(), None);
}

#[test]
fn paired_hooks_request_the_first_frame_then_mount_once_per_render_until_disabled() {
    let mut c = Client::new();
    let mut result = ORIGINAL;
    let out = (&raw mut result) as usize;
    let hook = Hook(Arc::new(Surface {
        memory: Words {
            out,
            tag: 1,
            channel: A,
            guild_tag: 1,
            guild: SERVER,
        },
        bridge: c.bridge.clone(),
        image: 0x1000..0x9000,
        builders: stand_in::BUILDERS,
        frames: None,
        next_poll: AtomicU32::new(0),
        mounted: AtomicBool::new(false),
        missed: AtomicBool::new(false),
    }));
    let outer = RenderCall {
        view: View::ChatPaneElement,
        out,
        state: 0,
        window: 0,
        cx: 0,
    };
    let inner = RenderCall {
        view: View::ChatPane,
        state: STATE,
        cx: CX,
        ..outer
    };
    let render = || {
        stand_in::take();
        hook.before(&outer);
        hook.before(&inner);
        hook.after(&inner);
        hook.after(&outer);
        stand_in::take()
    };
    assert!(render().is_empty());
    assert_eq!(result, ORIGINAL);
    c.pump(ME);
    assert!(c.bridge.dirty.swap(false, Ordering::AcqRel));
    for iteration in 0..3 {
        result = ORIGINAL;
        let calls = render();
        assert_ne!(result, ORIGINAL);
        assert_eq!(
            calls
                .iter()
                .filter(|c| matches!(c, Call::Push { child, .. } if child == &ORIGINAL))
                .count(),
            1
        );
        assert_eq!(
            calls
                .iter()
                .filter(|c| matches!(c, Call::Text { text, .. } if text == "#general"))
                .count(),
            1
        );
        assert_ne!(c.bridge.drawn.load(Ordering::Acquire), 0);
        if iteration == 0 {
            assert!(matches!(
                c.rx.try_recv(),
                Ok(Message::Note("channel tabs: mounted on chat pane"))
            ));
        }
        assert!(c.rx.try_recv().is_err());
    }
    c.bridge.send(action(Action::Duplicate));
    c.pump(ME);
    result = ORIGINAL;
    let calls = render();
    assert_eq!(
        calls
            .iter()
            .filter(|c| matches!(c, Call::Text { text, .. } if text == "#general"))
            .count(),
        2
    );
    assert_ne!(result, ORIGINAL);
    c.bridge.pause(true);
    c.driver.reset(&c.bridge);
    result = ORIGINAL;
    for _ in 0..3 {
        assert!(render().is_empty());
        assert_eq!(result, ORIGINAL);
        assert!(c.rx.try_recv().is_err());
        assert!(c.bridge.observed.lock().unwrap().pane.is_none());
    }
    assert_eq!(pair(|p| p.depth), 0);
    c.bridge.pause(false);
    assert!(render().is_empty());
    c.pump(ME);
    assert!(!render().is_empty());
    // A changed layout never moves an element or leaves stale actions.
    let bad = RenderCall {
        out: 0x100,
        ..outer
    };
    result = ORIGINAL;
    stand_in::take();
    hook.before(&bad);
    hook.after(&inner);
    hook.after(&bad);
    assert!(stand_in::take().is_empty());
    assert_eq!(
        c.bridge.off.get(),
        Some(&"chat element vtable outside client image")
    );
    assert_eq!(c.bridge.drawn.load(Ordering::Acquire), 0);
    assert!(render().is_empty());
    assert_eq!(result, ORIGINAL);
}

#[test]
fn a_busy_handoff_retries_without_waiting_inside_a_render() {
    let c = Client::new();
    let pane = Some(Pane {
        channel: A,
        entity: ENTITY,
        user: Some(ME),
    });
    let _locked = c.bridge.observed.lock().unwrap();
    assert!(c.bridge.observe(pane).is_none());
    assert_eq!(c.bridge.entity.load(Ordering::Acquire), ENTITY);
    assert!(c.bridge.dirty.load(Ordering::Acquire));
    assert_eq!(c.bridge.drawn.load(Ordering::Acquire), 0);
}

#[test]
fn route_diagnostics_are_opt_in_and_never_treat_an_unsent_request_as_a_handoff() {
    let mut c = Client::new();
    let messages = Arc::new(std::sync::Mutex::new(Vec::new()));
    let output = messages.clone();
    Arc::get_mut(&mut c.bridge).unwrap().log = Arc::new(move |line| {
        output.lock().unwrap().push(line.to_owned());
    });
    c.paint(A);
    c.click(Input::Background(B, None));
    c.paint(A);
    assert_eq!(
        messages.lock().unwrap().as_slice(),
        &["channel tabs: diagnostics disabled"]
    );
    c.config
        .plugins
        .get_mut(ID)
        .unwrap()
        .insert("diagnostics".into(), true.into());
    c.click(action(Action::Select(1)));
    // A native sidebar click reaches B before the coalescing deadline.
    for channel in [B, C, DM, A] {
        c.paint(channel);
    }
    let trace = messages.lock().unwrap().join("\n");
    assert!(trace.contains("navigation requested"));
    assert!(!trace.contains("navigation confirmed"));
    for label in [
        "same server",
        "cross server",
        "server to dm",
        "dm to server",
    ] {
        assert!(trace.contains(&format!("pane observed ({label})")));
    }
    assert!(!trace.chars().any(|c| c.is_ascii_digit()));
    assert!(!trace.contains("friend"));
    assert!(!trace.contains("general"));
}

#[test]
fn app_content_owns_the_strip_and_the_pane_remains_intact() {
    let mut c = Client::new();
    let mut result = ORIGINAL;
    let out = (&raw mut result) as usize;
    let hook = Hook(Arc::new(Surface {
        memory: Words {
            out,
            tag: 1,
            channel: A,
            guild_tag: 1,
            guild: SERVER,
        },
        bridge: c.bridge.clone(),
        image: 0x1000..0x9000,
        builders: stand_in::BUILDERS,
        frames: None,
        next_poll: AtomicU32::new(0),
        mounted: AtomicBool::new(false),
        missed: AtomicBool::new(false),
    }));
    let outer = RenderCall {
        view: View::ChatPaneElement,
        out,
        state: 0,
        window: 0,
        cx: 0,
    };
    let inner = RenderCall {
        view: View::ChatPane,
        state: STATE,
        cx: CX,
        ..outer
    };
    let render = || {
        stand_in::take();
        hook.before(&outer);
        hook.before(&inner);
        hook.after(&inner);
        hook.after(&outer);
        stand_in::take()
    };
    assert!(render().is_empty());
    assert_eq!(result, ORIGINAL);
    c.pump(ME);
    assert!(c.bridge.dirty.swap(false, Ordering::AcqRel));

    c.bridge.root.set(Some(ENTITY)).unwrap();
    assert!(render().is_empty());
    assert_eq!(result, ORIGINAL);
    let app = RenderCall {
        view: View::App,
        out: out - crate::hooks::overlay::APP_CONTENT,
        cx: CX,
        ..outer
    };
    hook.after(&app);
    assert_ne!(result, ORIGINAL);
    assert_eq!(
        stand_in::take()
            .iter()
            .filter(|c| matches!(c, Call::Push { child, .. } if child == &ORIGINAL))
            .count(),
        1
    );
    assert!(render().is_empty());
    // App content must still wrap the native pane exactly once on both
    // sides of the worker invalidating the old interactive snapshot.
    c.bridge.observe(Some(Pane {
        channel: ME + 99,
        entity: ENTITY,
        user: Some(ME),
    }));
    for _ in 0..2 {
        result = ORIGINAL;
        hook.after(&app);
        assert_ne!(result, ORIGINAL);
        let calls = stand_in::take();
        assert_eq!(
            calls
                .iter()
                .filter(|c| matches!(c,Call::Push{child,..} if child==&ORIGINAL))
                .count(),
            1
        );
        assert!(
            calls
                .iter()
                .any(|c| matches!(c,Call::Text{text,..} if text=="#general"))
        );
        assert_eq!(c.bridge.drawn.load(Ordering::Acquire), 0);
        c.pump(ME);
    }
    c.bridge.observe(None);
    result = ORIGINAL;
    hook.after(&app);
    assert_eq!(result, ORIGINAL);
    assert!(stand_in::take().is_empty());
    assert_eq!(c.bridge.drawn.load(Ordering::Acquire), 0);
}

#[test]
fn native_menu_saves_without_navigating_and_foreground_waits_for_pane() {
    use super::super::{Native, Target};
    let mut c = Client::new();
    c.paint(A);
    let target = Target::Channel(C, Some(SERVER + 1));
    c.click(Input::Native(target, Native::Create("Team".into())));
    let saved = c.paint(A);
    assert_eq!(saved.book.group_of(C), Some(0));
    assert_eq!(saved.book.tabs.len(), 1);
    c.click(Input::Native(target, Native::Favorite));
    assert_eq!(c.paint(A).book.group_of(C), Some(0));
    c.click(Input::Native(target, Native::Foreground));
    assert_eq!(c.session().tabs.pending, Some(1));
    assert_eq!(c.paint(C).book.selected, Some(1));
}

#[test]
fn remove_folder_and_undo_preserve_open_channel_and_checkpoint() {
    use super::super::{drag, session::Work};
    use crate::ui::channel_tabs::{Entry, Library, Shelf};
    let mut c = Client::new();
    c.paint(A);
    c.click(Input::Work(Work::Mode(Shelf::Combined)));
    c.paint(A);
    c.click(Input::SaveNew(0, "Team".into()));
    c.paint(A);
    c.click(Input::Subgroup(0, "Docs".into()));
    c.paint(A);
    c.click(Input::Library(Library::Insert(Some(1), 0)));
    let before = c.paint(A);
    assert_eq!(before.book.walk(None).len(), 4);
    c.click(Input::Batch(drag::Batch::Remove(vec![Entry::Group(0)])));
    let removed = c.paint(A);
    assert_eq!(removed.book.tabs, before.book.tabs);
    assert!(removed.book.walk(None).is_empty() && removed.panel.can_undo);
    c.click(Input::Work(Work::Undo));
    let after = c.paint(A);
    assert_eq!(after.book, before.book);
    assert!(!after.panel.can_undo);
    assert!(c.session().tabs.pending.is_none());
}

#[test]
fn cold_panes_keep_only_a_passive_strip_until_the_matching_metadata_arrives() {
    for guild in [None, Some(SERVER)] {
        let mut c = Client::new();
        let initial = c.paint(A);
        let cold = ME + 99;
        let pane = Some(Pane {
            channel: cold,
            entity: ENTITY,
            user: Some(ME),
        });
        c.bridge.send(action(Action::Close(0)));
        assert!(c.bridge.observe(pane).is_none());
        for _ in 0..3 {
            c.pump(ME);
            let held = c.bridge.standby(Some(ME)).unwrap();
            assert!(held.passive);
            assert_eq!(held.strip, initial.panel.strip);
            assert_eq!(held.favorites, initial.panel.favorites);
            assert!(c.bridge.standby(None).is_none());
            assert!(c.bridge.standby(Some(ME + 1)).is_none());
            assert_eq!(c.bridge.drawn.load(Ordering::Acquire), 0);
            assert!(c.bridge.latest.read().unwrap().is_none());
            assert_eq!(c.session().tabs.book, initial.book);
        }
        c.bridge.hint(Route {
            channel: cold,
            guild,
        });
        c.pump(ME);
        let next = c.bridge.observe(pane).unwrap();
        assert!(!next.panel.passive);
        assert!(next.revision > initial.revision);
        assert_eq!(next.book.tabs.len(), 1);
        assert_eq!(
            next.book.tabs[0].route,
            Route {
                channel: cold,
                guild
            }
        );
        assert!(c.session().tabs.pending.is_none());
        assert!(c.session().switching.is_none());
        c.bridge.observe(None);
        c.pump(ME);
        assert!(c.bridge.standby(Some(ME)).is_none());
    }
}

#[test]
fn cold_pane_superseded_by_another_route_never_replays_a_late_hint() {
    let mut c = Client::new();
    c.paint(A);
    c.bridge.observe(Some(Pane {
        channel: ME + 77,
        entity: ENTITY,
        user: Some(ME),
    }));
    c.pump(ME);
    c.paint(B);
    c.bridge.hint(Route {
        channel: ME + 77,
        guild: None,
    });
    c.pump(ME);
    assert_eq!(c.session().tabs.shown.unwrap().channel, B);
    c.pump(ME + 1);
    assert!(c.bridge.standby(Some(ME)).is_none());
}

#[test]
fn active_menu_click_reuses_the_target_and_leaves_plain_navigation_alone() {
    use super::super::{Native, Target};
    for (channel, guild) in [(B, SERVER), (DM, 0)] {
        let mut c = Client::new();
        let before = c.paint(A);
        let target = Target::Channel(channel, Some(guild));
        c.click(Input::Native(target, Native::Foreground));
        assert_eq!(c.session().tabs.active(), Some(0));
        assert_eq!(c.session().tabs.pending, Some(1));
        let opened = c.paint(channel);
        assert_eq!(opened.book.tabs[0], before.book.tabs[0]);
        assert_eq!(opened.book.selected, Some(1));
        c.click(Input::Native(target, Native::Foreground));
        assert_eq!(c.session().tabs.book.tabs.len(), 2);
        let plain = c.paint(C);
        assert_eq!(plain.book.tabs.len(), 2);
        assert_eq!(plain.book.tabs[0], before.book.tabs[0]);
        assert_eq!(plain.book.tabs[1].route.channel, C);
    }
}

#[test]
fn menu_shortcut_confirms_only_its_own_handed_off_route_and_uses_the_dm_row_channel() {
    use super::super::{Native, Target};
    use std::process::Command;

    let mut c = Client::new();
    let messages = Arc::new(std::sync::Mutex::new(Vec::new()));
    let output = messages.clone();
    Arc::get_mut(&mut c.bridge).unwrap().log = Arc::new(move |line| {
        output.lock().unwrap().push(line.to_owned());
    });
    c.config
        .plugins
        .get_mut(ID)
        .unwrap()
        .insert("diagnostics".into(), true.into());
    c.paint(A);

    // The menu has the actual DM channel. The fixture has no recipient index.
    let target = Target::direct(ME + 20, Some(DM)).unwrap();
    c.click(Input::Native(target, Native::MenuShortcut));
    let dm = Route {
        channel: DM,
        guild: None,
    };
    assert_eq!(c.driver.menu_gesture, Some(dm));
    assert_eq!(c.session().tabs.pending, Some(1));

    let fake_forwarder = |_| {
        if cfg!(windows) {
            Command::new("cmd.exe").args(["/D", "/C", "exit 0"]).spawn()
        } else {
            Command::new("/bin/true").spawn()
        }
    };
    c.now += Duration::from_millis(100);
    assert_eq!(
        c.driver.navigator.step(c.now, fake_forwarder),
        Step::HandedOff
    );
    let frame = c.paint(DM);
    assert_eq!(frame.book.selected, Some(1));
    assert_eq!(frame.book.tabs[0].route.channel, A);
    assert_eq!(c.driver.menu_gesture, None);

    c.click(Input::Native(
        Target::Channel(B, Some(SERVER)),
        Native::Foreground,
    ));
    c.now += Duration::from_millis(100);
    assert_eq!(
        c.driver.navigator.step(c.now, fake_forwarder),
        Step::HandedOff
    );
    c.paint(B);
    c.click(Input::Native(
        Target::Channel(ME + 70, Some(0)),
        Native::MenuShortcut,
    ));
    assert!(c.session().tabs.pending.is_none());
    let trace = messages.lock().unwrap().join("\n");
    assert_eq!(trace.matches("navigation confirmed (").count(), 2);
    assert_eq!(
        trace.matches("menu shortcut navigation confirmed").count(),
        1
    );
    assert!(trace.contains("menu shortcut destination unavailable"));
}

#[test]
fn active_menu_click_respects_capacity_and_exact_modifiers() {
    use super::super::Native;
    use crate::ui::channel_tabs::{LIMIT, bar::MenuClick};
    assert!(MenuClick::default().matches(true, false));
    assert!(!MenuClick::Ctrl.matches(true, true));
    assert!(MenuClick::CtrlShift.matches(true, true));
    assert!(!MenuClick::CtrlShift.matches(true, false));
    assert!(!MenuClick::Off.matches(true, false));
    assert!(!MenuClick::Ctrl.matches(false, false));
    let mut c = Client::new();
    c.paint(A);
    let s = c.driver.session.as_mut().unwrap();
    let a = s.tabs.shown.unwrap();
    s.tabs.book.tabs[0].pinned = true;
    for i in 1..LIMIT {
        s.tabs.book.insert(a, i as usize, false).unwrap();
    }
    let before = s.tabs.book.clone();
    assert_eq!(
        s.native(B, Some(SERVER), Native::Foreground, &cached),
        super::super::session::NativeOutcome::NoSlot
    );
    assert_eq!(s.tabs.book, before);
    assert!(s.tabs.pending.is_none());
}

#[test]
fn active_menu_setting_is_separate_from_plain_navigation() {
    use crate::ui::channel_tabs::bar::MenuClick;
    let mut config = Config::default();
    assert_eq!(Options::from_config(&config).menu_click, MenuClick::Ctrl);
    for (name, expected) in [
        ("Ctrl+Shift", MenuClick::CtrlShift),
        ("Off", MenuClick::Off),
        ("invalid", MenuClick::Off),
        ("Ctrl", MenuClick::Ctrl),
    ] {
        let t = config.plugins.entry(ID.into()).or_default();
        t.insert("activeMenuClick".into(), name.into());
        t.insert("newTabOnNavigate".into(), true.into());
        let opts = Options::from_config(&config);
        assert!(opts.open_new);
        assert_eq!(opts.menu_click, expected);
    }
}
