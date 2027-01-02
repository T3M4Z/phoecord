//! Push-to-talk (and every other keybind) on a mouse button while the fullscreen stream viewer has
//! the focus (Windows).
//!
//! DISCORD-BUG: with a window of the client in front, the client drops a mouse button press heard
//! by its OS-wide listener and leaves it to the listener inside the window, which only the account
//! panel has; the fullscreen stream viewer does not draw that panel, so push-to-talk on a mouse
//! button does nothing there until the window loses the focus. Remove when a mouse button keybind
//! works in the fullscreen viewer without PhoeCord (`PHOECORD_SKIP=ptt_mouse`).
//!
//! The detour sits on the handler every keybind key reaches
//! (`phoecord_sigs::locate::global_key`). A mouse button press from the OS-wide listener while a
//! window of this process is in front goes on as if the window had heard it, so the client
//! handles it. The account panel, when it is drawn, hears the same press: [`Held`] lets only the
//! first of the two through, so a toggle bound to a mouse button still toggles once. Releases and
//! keyboard keys run as they did.

use std::sync::Mutex;

/// The part's name in `PHOECORD_SKIP` and `loader.log`.
pub const PART: &str = "ptt_mouse";

/// Where a key event came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// The OS-wide listener (raw input).
    Global,
    /// A listener inside the client's window.
    Window,
}

/// What to do with a key event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// Run it as it came.
    Run,
    /// Run it as if the window had heard it.
    AsWindow,
    /// The twin of a press already let through: drop it.
    Drop,
}

/// Whether `key` names a mouse button (`mouse` and its number).
pub fn is_mouse(key: &[u8]) -> bool {
    key.len() > 5
        && key.len() <= 8
        && key.starts_with(b"mouse")
        && key[5..].iter().all(u8::is_ascii_digit)
}

/// Longest key name kept.
const KEY_LEN: usize = 8;
/// Mouse buttons held at once.
const SLOTS: usize = 8;

/// The mouse buttons pressed and not released yet, with the source that pressed each.
#[derive(Debug, Default)]
pub struct Held {
    keys: [Option<([u8; KEY_LEN], usize, Source)>; SLOTS],
}

impl Held {
    pub const fn new() -> Held {
        Held {
            keys: [None; SLOTS],
        }
    }

    fn find(&self, key: &[u8]) -> Option<usize> {
        self.keys
            .iter()
            .position(|slot| slot.is_some_and(|(name, len, _)| &name[..len] == key))
    }

    /// Decides an event of `key` (a mouse button) from `source`, with a window of this process in
    /// front or not. A press while the button is held by the other source is that source's twin
    /// and is dropped; a press from the same source again means its release was missed, and runs.
    pub fn decide(
        &mut self,
        key: &[u8],
        pressed: bool,
        source: Source,
        front_is_ours: bool,
    ) -> Verdict {
        if key.len() > KEY_LEN {
            return Verdict::Run;
        }
        let at = self.find(key);
        if !pressed {
            if let Some(at) = at {
                self.keys[at] = None;
            }
            return Verdict::Run;
        }
        if let Some(at) = at
            && self.keys[at].is_some_and(|(_, _, by)| by != source)
        {
            return Verdict::Drop;
        }
        let mut name = [0u8; KEY_LEN];
        name[..key.len()].copy_from_slice(key);
        let slot = at
            .or_else(|| self.keys.iter().position(Option::is_none))
            .unwrap_or(0);
        self.keys[slot] = Some((name, key.len(), source));
        if source == Source::Global && front_is_ours {
            Verdict::AsWindow
        } else {
            Verdict::Run
        }
    }
}

#[cfg_attr(
    not(all(windows, target_arch = "x86_64", feature = "dll")),
    allow(dead_code)
)]
static HELD: Mutex<Held> = Mutex::new(Held::new());

#[cfg(all(windows, target_arch = "x86_64", feature = "dll"))]
pub use install::prepare;

#[cfg(all(windows, target_arch = "x86_64", feature = "dll"))]
mod install {
    use super::{HELD, Source, Verdict};
    use crate::hook::{HookError, HookSet};
    use std::sync::PoisonError;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetForegroundWindow, GetWindowThreadProcessId,
    };

    /// The handler: the key's name and length, `pressed`, `global`, `held_back` (bools in the low
    /// byte) and the app context.
    type KeyFn = unsafe extern "C" fn(usize, usize, usize, usize, usize, usize);

    static ORIGINAL: AtomicUsize = AtomicUsize::new(0);

    /// Whether the window in front belongs to this process.
    fn front_is_ours() -> bool {
        // SAFETY: plain Win32 queries; a null window is handled.
        unsafe {
            let front = GetForegroundWindow();
            if front as isize == 0 {
                return false;
            }
            let mut pid = 0u32;
            GetWindowThreadProcessId(front, &mut pid);
            pid == std::process::id()
        }
    }

    /// The key's name, when it is short enough to be a mouse button's.
    fn key_name(ptr: usize, len: usize) -> Option<&'static [u8]> {
        if ptr == 0 || !(6..=8).contains(&len) {
            return None;
        }
        // SAFETY: the client passes its key name as a pointer and a length it owns for the call.
        Some(unsafe { std::slice::from_raw_parts(ptr as *const u8, len) })
    }

    fn decide(ptr: usize, len: usize, pressed: bool, global: bool) -> Verdict {
        let Some(key) = key_name(ptr, len).filter(|key| super::is_mouse(key)) else {
            return Verdict::Run;
        };
        let source = if global {
            Source::Global
        } else {
            Source::Window
        };
        let front = global && pressed && front_is_ours();
        HELD.lock()
            .unwrap_or_else(PoisonError::into_inner)
            .decide(key, pressed, source, front)
    }

    // DISCORD-BUG: the client drops a mouse button press from its OS-wide listener while its window
    // is in front, and only the account panel listens for mouse buttons in the window, so the
    // fullscreen stream viewer gets no push-to-talk on a mouse button; remove when that works with
    // `PHOECORD_SKIP=ptt_mouse` set.
    extern "C" fn on_key(a0: usize, a1: usize, a2: usize, a3: usize, a4: usize, a5: usize) {
        let pressed = a2 & 0xFF != 0;
        let global = a3 & 0xFF != 0;
        // A panic must not unwind into the client: run the key as it came.
        let verdict =
            std::panic::catch_unwind(|| decide(a0, a1, pressed, global)).unwrap_or(Verdict::Run);
        let a3 = match verdict {
            Verdict::Drop => return,
            Verdict::AsWindow => a3 & !0xFF,
            Verdict::Run => a3,
        };
        let original = ORIGINAL.load(Ordering::Acquire);
        if original == 0 {
            return;
        }
        // SAFETY: `original` is the trampoline `prepare` stored before the hook went live; it runs
        // the handler with the client's own arguments, `global` cleared for a press handled as the
        // window's.
        unsafe {
            let original: KeyFn = std::mem::transmute(original);
            original(a0, a1, a2, a3, a4, a5);
        }
    }

    /// Prepares the detour over the handler at `target` (an absolute address).
    ///
    /// # Safety
    /// `target` must be the entry of the handler located by `phoecord_sigs::locate::global_key`,
    /// with enough relocatable bytes at its start, taking at most six argument words.
    pub unsafe fn prepare(set: &mut HookSet, target: usize) -> Result<(), HookError> {
        let detour: KeyFn = on_key;
        // SAFETY: forwarded from the caller's contract; the detour takes the six argument words
        // and runs the original with all of them.
        let hook = unsafe { set.add(target as *const (), detour as *const ()) }?;
        ORIGINAL.store(hook.original() as usize, Ordering::Release);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_mouse_buttons_count() {
        assert!(is_mouse(b"mouse3"));
        assert!(is_mouse(b"mouse12"));
        assert!(!is_mouse(b"mouse"));
        assert!(!is_mouse(b"mousex"));
        assert!(!is_mouse(b"f8"));
        assert!(!is_mouse(b"control"));
    }

    #[test]
    fn a_global_press_with_the_window_in_front_runs_as_the_windows() {
        let mut held = Held::new();
        assert_eq!(
            held.decide(b"mouse3", true, Source::Global, true),
            Verdict::AsWindow
        );
        assert_eq!(
            held.decide(b"mouse3", false, Source::Global, true),
            Verdict::Run
        );
        // Not in front: the client handles it itself.
        assert_eq!(
            held.decide(b"mouse3", true, Source::Global, false),
            Verdict::Run
        );
    }

    #[test]
    fn the_panels_twin_of_a_press_is_dropped_either_way_round() {
        let mut held = Held::new();
        assert_eq!(
            held.decide(b"mouse3", true, Source::Global, true),
            Verdict::AsWindow
        );
        assert_eq!(
            held.decide(b"mouse3", true, Source::Window, true),
            Verdict::Drop
        );
        assert_eq!(
            held.decide(b"mouse3", false, Source::Global, true),
            Verdict::Run
        );
        assert_eq!(
            held.decide(b"mouse3", false, Source::Window, true),
            Verdict::Run
        );
        assert_eq!(
            held.decide(b"mouse3", true, Source::Window, true),
            Verdict::Run
        );
        assert_eq!(
            held.decide(b"mouse3", true, Source::Global, true),
            Verdict::Drop
        );
        assert_eq!(
            held.decide(b"mouse3", false, Source::Window, true),
            Verdict::Run
        );
    }

    #[test]
    fn a_missed_release_does_not_lock_the_button() {
        let mut held = Held::new();
        assert_eq!(
            held.decide(b"mouse4", true, Source::Global, true),
            Verdict::AsWindow
        );
        assert_eq!(
            held.decide(b"mouse4", true, Source::Global, true),
            Verdict::AsWindow
        );
        // Two buttons are kept apart.
        assert_eq!(
            held.decide(b"mouse3", true, Source::Window, true),
            Verdict::Run
        );
        assert_eq!(
            held.decide(b"mouse4", true, Source::Window, true),
            Verdict::Drop
        );
    }
}
