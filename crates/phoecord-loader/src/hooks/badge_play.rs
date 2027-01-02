//! GlobalBadges' animated pictures play on Phoenix, as Vencord's do in the web client.
//!
//! The badge row draws each badge with the client's picture component, which plays a picture only
//! when its `animated` byte is 1. The client leaves it 0 for a badge, as Discord's own are still
//! pictures. The detour on the component's render sets it for a badge from one of GlobalBadges'
//! hosts, then runs the render. Any other picture, and any failure, is left as it was.
//!
//! The render and the two fields come from the structural locator (`media picture`), Windows
//! x64 and macOS arm64 (`PHOECORD_MAC_TRY=badge_play`), Discord 2.0.x. On with GlobalBadges' `otherMods`. [`read_text`] takes addresses up to 200
//! bytes; the longest in the badge list had 114 (12,415 badges, 2026-12-27).

use super::abi::Memory;
use super::friends_page::read_text;
use phoecord_plugins::global_badges;
use phoecord_sigs::table::elements::MediaPicture;

/// Whether GlobalBadges and its `otherMods` are on: PhoeCord's own badges stand still.
#[cfg(any(
    all(windows, target_arch = "x86_64"),
    all(target_os = "macos", target_arch = "aarch64")
))]
pub fn wanted(config: &phoecord_transport::config::Config) -> bool {
    let id = global_badges::PLUGIN_ID;
    config.is_enabled(id)
        && config.plugins.get(id).is_some_and(|table| {
            table.iter().any(|(key, v)| {
                phoecord_transport::config::same_setting(key, "otherMods")
                    && v.as_bool() == Some(true)
            })
        })
}

/// Whether `component` draws a GlobalBadges picture and does not play it yet.
fn is_still_badge(mem: &dyn Memory, component: usize, at: MediaPicture) -> bool {
    let mut animated = [0u8];
    component != 0
        && mem.read(component.wrapping_add(at.animated), &mut animated)
        && animated == [0]
        && read_text(mem, component.wrapping_add(at.url))
            .is_some_and(|t| global_badges::is_art(&t.text))
}

#[cfg(any(
    all(windows, target_arch = "x86_64"),
    all(target_os = "macos", target_arch = "aarch64")
))]
pub use install::prepare;

#[cfg(any(
    all(windows, target_arch = "x86_64"),
    all(target_os = "macos", target_arch = "aarch64")
))]
mod install {
    use super::{MediaPicture, global_badges, is_still_badge};
    use crate::hook::{HookError, HookSet};
    use crate::hooks::ProcessMemory;
    use crate::hooks::guard::{Breaker, LogFn};
    use std::sync::OnceLock;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    struct State {
        log: LogFn,
        breaker: Breaker,
        at: MediaPicture,
    }

    static STATE: OnceLock<State> = OnceLock::new();
    static ORIGINAL: AtomicUsize = AtomicUsize::new(0);
    static SEEN: AtomicBool = AtomicBool::new(false);

    /// `render(out, component, window, cx) -> out`. On macOS arm64 `out` is a plain first
    /// argument too, not the slot in `x8`; what the function does not take is handed on unread.
    type RenderFn = unsafe extern "C-unwind" fn(usize, usize, usize, usize) -> usize;

    /// Prepares the detour over the component's render (not active until the set is installed).
    ///
    /// # Safety
    /// `at` is the locator's result for the image mapped at `base`.
    pub unsafe fn prepare(
        set: &mut HookSet,
        base: usize,
        at: MediaPicture,
        log: LogFn,
    ) -> Result<(), HookError> {
        let state = State {
            log,
            breaker: Breaker::new(global_badges::PLUGIN_ID),
            at,
        };
        if STATE.set(state).is_err() {
            return Err(HookError::Detour(
                "the picture component is already hooked".into(),
            ));
        }
        let target = (base + at.render) as *const ();
        // SAFETY: forwarded from the caller's contract; `render` has the signature and ABI of the
        // function it covers and passes its arguments to it.
        let hook = unsafe { set.add(target, render as RenderFn as *const ()) }?;
        // Stored before the set is installed, so the detour never runs without it.
        ORIGINAL.store(hook.original() as usize, Ordering::Release);
        Ok(())
    }

    unsafe extern "C-unwind" fn render(
        out: usize,
        component: usize,
        window: usize,
        cx: usize,
    ) -> usize {
        if let Some(s) = STATE.get()
            && s.breaker.guard(
                &s.log,
                || false,
                || is_still_badge(&ProcessMemory, component, s.at),
            )
        {
            // SAFETY: the byte was just read as 0 in the component, a `bool` that this render's
            // caller made for it, and nothing else holds the component until it returns.
            unsafe { ((component + s.at.animated) as *mut u8).write(1) };
            if !SEEN.swap(true, Ordering::Relaxed) {
                (s.log)("global_badges: first badge picture set to play");
            }
        }
        // SAFETY: the trampoline of the function this detour covers, stored before the detour
        // was enabled, with the client's own arguments.
        unsafe {
            let original: RenderFn = std::mem::transmute(ORIGINAL.load(Ordering::Acquire));
            original(out, component, window, cx)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AT: MediaPicture = MediaPicture {
        render: 0,
        url: 0x68,
        animated: 0x9b,
    };
    const COMPONENT: usize = 0x1000;
    /// The text, behind an `Arc`'s two counts.
    const TEXT: usize = 0x2000 + 16;

    struct Fake(Vec<u8>, String);

    impl Memory for Fake {
        fn read(&self, addr: usize, buf: &mut [u8]) -> bool {
            [(COMPONENT, self.0.as_slice()), (TEXT, self.1.as_bytes())]
                .iter()
                .any(|(base, bytes)| {
                    let Some(from) = addr
                        .checked_sub(*base)
                        .and_then(|o| bytes.get(o..o + buf.len()))
                    else {
                        return false;
                    };
                    buf.copy_from_slice(from);
                    true
                })
        }
    }

    #[test]
    fn only_a_still_badge_of_a_badge_host_is_set_to_play() {
        let badge = |animated: u8, url: &str| {
            let mut component = vec![0u8; 0xa8];
            component[AT.url] = crate::ui::context_menu::HEAP_FORM;
            component[AT.url + 8..][..8].copy_from_slice(&0x2000usize.to_le_bytes());
            component[AT.url + 16..][..8].copy_from_slice(&url.len().to_le_bytes());
            component[AT.animated] = animated;
            is_still_badge(&Fake(component, url.to_owned()), COMPONENT, AT)
        };
        let url = "https://badges.vencord.dev/badges/1/0.webp";
        assert!(badge(0, url));
        assert!(!badge(1, url), "plays already");
        assert!(!badge(0, "https://cdn.discordapp.com/avatars/1/a.webp"));
        assert!(!badge(0, "https://badges.vencord.dev.example/a.webp"));
        assert!(!is_still_badge(
            &Fake(Vec::new(), String::new()),
            COMPONENT,
            AT
        ));
        assert!(!is_still_badge(&Fake(Vec::new(), String::new()), 0, AT));
    }
}
