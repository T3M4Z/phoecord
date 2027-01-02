//! Linux x86-64: the detours on a stream's start and change, for its sound only.
//!
//! The two functions are those of Windows with System V's registers
//! (`phoecord_sigs::locate::stream_policy::linux_stream_sound`). With an app picked, the client is
//! asked for "everything but Discord", as it asks for a screen's, and `crate::app_audio` makes
//! that capture carry the app alone.

use super::{ID, Quality};
use crate::hook::{HookError, HookSet};
use crate::log::Logger;
use std::cell::Cell;
use std::panic::{self, AssertUnwindSafe};
use std::sync::OnceLock;

/// `start` and `change`: `(out, &mut connection, &source, kind, sound, &quality) -> out`.
type StreamFn =
    unsafe extern "C-unwind" fn(usize, *const u8, usize, u8, u64, *const Quality) -> usize;

struct State {
    start: usize,
    change: usize,
    is_stream: usize,
}

static STATE: OnceLock<State> = OnceLock::new();

thread_local! {
    /// Whether this thread is in `change`, which goes on to `start` when no stream runs.
    static IN_CHANGE: Cell<bool> = const { Cell::new(false) };
}

/// Prepares the two detours in `set` when `config` switches the plugin on, and takes the settings.
/// Returns what to log once the set is installed.
///
/// # Safety
/// `base` must be the load address of the image the structural locators ran on.
pub unsafe fn prepare_linux(log: &Logger, set: &mut HookSet, base: usize) -> Option<String> {
    use phoecord_transport::config::{Config, Paths};
    let config = Config::load(&Paths::resolve().config).ok()?;
    if !config.is_enabled(ID) || crate::hooks::skip::skipped("stream_policy") {
        return None;
    }
    let found = match crate::structural::layouts().map(|l| &l.linux_stream_sound) {
        Some(Ok(found)) => *found,
        Some(Err(e)) => {
            log.log(&format!("{ID}: off ({e})"));
            return None;
        }
        None => {
            log.log(&format!("{ID}: off (no structural locators on this build)"));
            return None;
        }
    };
    super::apply(&config);
    let before = set.len();
    // SAFETY: the functions are the unique matches of their locator in this image.
    if let Err(e) = unsafe { prepare(set, &found.map(|rva| base + rva)) } {
        // Both or neither; none is live yet.
        let _ = set.roll_back(before);
        log.log(&format!("{ID}: not installed ({e})"));
        return None;
    }
    crate::app_audio::at_start();
    Some(format!(
        "{ID}: on for the sound (streams rva {:#x} and {:#x}, {:?}, app {:?})",
        found.start,
        found.change,
        super::choice().sound,
        super::app()
    ))
}

/// # Safety
/// `at`'s functions (absolute) must be those of the locator in this image.
unsafe fn prepare(
    set: &mut HookSet,
    at: &phoecord_sigs::locate::stream_policy::LinuxStreamSound,
) -> Result<(), HookError> {
    let mut add = |target: usize, detour: *const ()| {
        // SAFETY: forwarded from the caller; both detours have their target's signature.
        unsafe { set.add(target as *const (), detour) }.map(|hook| hook.original() as usize)
    };
    let state = State {
        start: add(at.start, start as StreamFn as *const ())?,
        change: add(at.change, change as StreamFn as *const ())?,
        is_stream: at.is_stream,
    };
    let _ = STATE.set(state);
    Ok(())
}

/// The sound to pass on for a stream of `kind` on `connection`; starts or ends the app's.
///
/// # Safety
/// `connection` is the client's live connection.
unsafe fn sound(state: &State, connection: *const u8, kind: u8, asked: u64) -> u64 {
    // Nothing may unwind into the client.
    panic::catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: the client's limit reads the same byte of it first thing.
        if unsafe { connection.add(state.is_stream).read() } == 0 || IN_CHANGE.get() {
            return asked;
        }
        let (choice, app) = (super::choice(), super::app());
        let (passed, share) = super::linux_sound(choice, app.is_some(), kind, asked);
        match app.filter(|_| share) {
            Some(app) => crate::app_audio::start(&app),
            None => crate::app_audio::stop(),
        }
        Logger::from_env().log(&super::sound_line(
            choice,
            super::ENGINE_KNOWS,
            kind,
            asked,
            passed,
        ));
        passed
    }))
    .unwrap_or(asked)
}

unsafe extern "C-unwind" fn start(
    out: usize,
    connection: *const u8,
    source: usize,
    kind: u8,
    asked: u64,
    quality: *const Quality,
) -> usize {
    let Some(state) = STATE.get() else {
        return out;
    };
    // SAFETY: stored by `prepare` before the hooks were installed; the client's own arguments but
    // for the sound, a word of the client's own making.
    unsafe {
        let sound = sound(state, connection, kind, asked);
        let original: StreamFn = std::mem::transmute(state.start);
        original(out, connection, source, kind, sound, quality)
    }
}

/// [`IN_CHANGE`] while it lives, also when the client unwinds.
struct InChange(bool);

impl Drop for InChange {
    fn drop(&mut self) {
        IN_CHANGE.set(self.0);
    }
}

unsafe extern "C-unwind" fn change(
    out: usize,
    connection: *const u8,
    source: usize,
    kind: u8,
    asked: u64,
    quality: *const Quality,
) -> usize {
    let Some(state) = STATE.get() else {
        return out;
    };
    // SAFETY: as in `start`.
    unsafe {
        let sound = sound(state, connection, kind, asked);
        let original: StreamFn = std::mem::transmute(state.change);
        let _in_change = InChange(IN_CHANGE.replace(true));
        original(out, connection, source, kind, sound, quality)
    }
}
