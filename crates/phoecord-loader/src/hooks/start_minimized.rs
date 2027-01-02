//! No empty window frame on the desktop when Discord starts minimized (Windows).
//!
//! Started with `--start-minimized` (sign-in with "Start minimized" on), the client makes its main
//! window hidden and then applies its "Hide Discord Window from Screen Capture" setting to it:
//! `SetWindowDisplayAffinity(hwnd, WDA_NONE)` while the setting is off, although the window's
//! affinity is `WDA_NONE` already. After that call Windows 11 draws the bare frame of the hidden
//! window, see-through and empty, on the desktop until the window is shown once. The client does
//! the same without PhoeCord.
//!
//! The fix is an import-table hook on the client's own exe (the client calls it through its IAT,
//! Stable 2.0.102170 and Canary 2.0.102280), put in from `DllMain` only on a start with
//! `--start-minimized`: a call that would set `WDA_NONE` on a hidden window of this process whose
//! affinity is `WDA_NONE` already changes nothing, so it is answered "done" without reaching
//! Windows. Every other call, a visible window and the setting turned on included, goes through.
//! A build without the import gets no hook and says so in one log line.

/// `WDA_NONE`.
pub const WDA_NONE: u32 = 0;

/// The switch the client takes for a start without its window.
pub const SWITCH: &str = "--start-minimized";

/// Whether the process command line `cmd` carries [`SWITCH`] as a word of its own.
#[must_use]
pub fn started_minimized(cmd: &str) -> bool {
    cmd.split_whitespace()
        .any(|w| w.trim_matches('"') == SWITCH)
}

/// Whether a call setting `wanted` on a window is left out: it would set `WDA_NONE` on a hidden
/// window of this process whose affinity (`current`, `None` when it could not be read) is
/// `WDA_NONE` already.
#[must_use]
pub fn skip(wanted: u32, hidden_own: bool, current: Option<u32>) -> bool {
    wanted == WDA_NONE && hidden_own && current == Some(WDA_NONE)
}

#[cfg(all(windows, target_arch = "x86_64"))]
pub use imp::{early_install, report};

#[cfg(all(windows, target_arch = "x86_64"))]
mod imp {
    use std::sync::atomic::{AtomicU8, AtomicUsize, Ordering};
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::System::Environment::GetCommandLineW;
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::System::Memory::{PAGE_READWRITE, VirtualProtect};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetWindowDisplayAffinity, GetWindowThreadProcessId, IsWindowVisible,
    };
    use windows_sys::core::BOOL;

    type SetAffinity = unsafe extern "system" fn(HWND, u32) -> BOOL;

    static ORIGINAL: AtomicUsize = AtomicUsize::new(0);
    /// 0: not a minimized start, 1: hooked, 2: a minimized start without the import.
    static STATE: AtomicU8 = AtomicU8::new(0);
    /// Calls left out, for the log.
    static SKIPPED: AtomicUsize = AtomicUsize::new(0);

    fn command_line() -> String {
        // SAFETY: the process's own NUL-terminated command line, valid for the life of the
        // process; read up to its terminator. No lock is taken (fine under the loader lock).
        unsafe {
            let p = GetCommandLineW();
            if p.is_null() {
                return String::new();
            }
            let mut n = 0;
            while *p.add(n) != 0 {
                n += 1;
            }
            String::from_utf16_lossy(std::slice::from_raw_parts(p, n))
        }
    }

    /// Puts the hook in on a minimized start. From `DllMain`: no logging, no library loads.
    pub fn early_install() {
        let _ = std::panic::catch_unwind(|| {
            if !super::started_minimized(&command_line()) {
                return;
            }
            // SAFETY: a null name gives the host exe's base, mapped for the life of the process;
            // its first page holds the headers and `SizeOfImage` bytes are mapped.
            let (base, image) = unsafe {
                let base = GetModuleHandleW(std::ptr::null()) as *const u8;
                if base.is_null() {
                    return;
                }
                let Ok(size) = crate::pe::Pe::image_size(std::slice::from_raw_parts(base, 0x1000))
                else {
                    return;
                };
                (base, std::slice::from_raw_parts(base, size))
            };
            let Some(rva) =
                crate::iat::import_slot(image, "user32.dll", "SetWindowDisplayAffinity")
            else {
                STATE.store(2, Ordering::SeqCst);
                return;
            };
            // SAFETY: the IAT slot of that very function in the host exe, found by name;
            // `detour` has its signature. The original is stored before the slot is written.
            if unsafe { patch(base as usize + rva as usize, detour as *const () as usize) } {
                STATE.store(1, Ordering::SeqCst);
            } else {
                STATE.store(2, Ordering::SeqCst);
            }
        });
    }

    /// One line for the worker's log on a minimized start.
    pub fn report(log: &crate::log::Logger) {
        match STATE.load(Ordering::SeqCst) {
            1 => log.log(&format!(
                "start_minimized: on, {} empty-frame calls left out so far",
                SKIPPED.load(Ordering::Relaxed)
            )),
            2 => log.log("start_minimized: off, this build has no SetWindowDisplayAffinity import"),
            _ => {}
        }
    }

    /// Swaps the slot at `at` for `hook`, the original kept in [`ORIGINAL`].
    ///
    /// # Safety
    /// `at` is an IAT slot of the host exe, filled in, and `hook` has the import's signature.
    unsafe fn patch(at: usize, hook: usize) -> bool {
        // SAFETY: one aligned pointer of the mapped image (caller's contract), written atomically
        // while its page is writable.
        unsafe {
            let slot = AtomicUsize::from_ptr(at as *mut usize);
            let original = slot.load(Ordering::SeqCst);
            // Libraries are above 4 GB: anything less is an import not filled in yet.
            if original <= u32::MAX as usize {
                return false;
            }
            ORIGINAL.store(original, Ordering::SeqCst);
            let mut before = 0;
            if VirtualProtect(at as *const _, 8, PAGE_READWRITE, &mut before) == 0 {
                return false;
            }
            let done = slot
                .compare_exchange(original, hook, Ordering::SeqCst, Ordering::SeqCst)
                .is_ok();
            let mut ignored = 0;
            VirtualProtect(at as *const _, 8, before, &mut ignored);
            done
        }
    }

    fn hidden_own(hwnd: HWND) -> bool {
        let mut pid = 0;
        // SAFETY: Windows checks the handle; `pid` is a local DWORD.
        unsafe {
            GetWindowThreadProcessId(hwnd, &mut pid) != 0
                && pid == std::process::id()
                && IsWindowVisible(hwnd) == 0
        }
    }

    fn current(hwnd: HWND) -> Option<u32> {
        let mut now = 0;
        // SAFETY: Windows checks the handle and writes one DWORD.
        (unsafe { GetWindowDisplayAffinity(hwnd, &mut now) } != 0).then_some(now)
    }

    // DISCORD-BUG: the client sets WDA_NONE on its hidden window at a minimized start although it
    // is WDA_NONE already, and Windows then draws that window's empty frame; remove when a
    // `--start-minimized` start of a build shows no frame on the desktop with this hook left out.
    unsafe extern "system" fn detour(hwnd: HWND, affinity: u32) -> BOOL {
        let left_out = std::panic::catch_unwind(|| {
            affinity == super::WDA_NONE && super::skip(affinity, hidden_own(hwnd), current(hwnd))
        })
        .unwrap_or(false);
        if left_out {
            SKIPPED.fetch_add(1, Ordering::Relaxed);
            return 1;
        }
        // SAFETY: the import's original, stored before the slot was written.
        unsafe {
            let original: SetAffinity = std::mem::transmute(ORIGINAL.load(Ordering::SeqCst));
            original(hwnd, affinity)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_start_with_the_switch_counts() {
        assert!(started_minimized(
            r#""C:\Users\u\AppData\Local\Discord\phoenix-2.0.102170\Discord.exe" --start-minimized"#
        ));
        assert!(started_minimized(
            r#"Discord.exe "--start-minimized" --no-tray"#
        ));
        assert!(!started_minimized("Discord.exe --start-minimized-later"));
        assert!(!started_minimized(
            r#""C:\D\Discord.exe" --url -- discord://-/"#
        ));
        assert!(!started_minimized(""));
    }

    #[test]
    fn only_a_reset_that_changes_nothing_is_left_out() {
        assert!(skip(WDA_NONE, true, Some(WDA_NONE)));
        // WDA_EXCLUDEFROMCAPTURE (0x11): the setting turned on always goes through.
        assert!(!skip(0x11, true, Some(WDA_NONE)));
        // Shown, or another process's window.
        assert!(!skip(WDA_NONE, false, Some(WDA_NONE)));
        // Turning the setting off again on a hidden window is a real change.
        assert!(!skip(WDA_NONE, true, Some(0x11)));
        assert!(!skip(WDA_NONE, true, None));
    }
}
