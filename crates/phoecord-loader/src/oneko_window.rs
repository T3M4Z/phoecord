//! oneko's cat on screen (P.79): a small window of PhoeCord's own over the client, not an
//! element of the client's views, so it needs no signature and costs the client no redraws.
//!
//! Vencord's oneko puts a `position: fixed` element over Discord's page and moves it every
//! 100 ms toward the last mouse position over the page. Here a layered, click-through popup
//! owned by the client's main window (so it stays above that window, hides and shows with it)
//! takes the same place: every 100 ms the cat ([`crate::ui::oneko::Neko`]) steps toward the
//! cursor as last seen inside the main window's client area, in its logical pixels, and the
//! window shows its picture there, scaled by the window's DPI. The sprite sheet is the one
//! Vencord loads (`oneko.gif` at adryd325/oneko.js `14bab15a…`), fetched once per run.
//!
//! Started at client start when `[plugins.oneko]` is on ([`start`]); turning it off needs a
//! restart, as the other start-time parts.

/// Vencord's sprite sheet: 8 by 4 pictures of 32 px.
pub const SHEET_URL: &str = "https://raw.githubusercontent.com/adryd325/oneko.js/14bab15a755d0e35cd4ae19c931d96d306f99f42/oneko.gif";
/// The plugin's table in `config.toml`.
pub const ID: &str = "oneko";

/// Starts the cat on a thread of its own. Logs one line when it starts or why it does not.
#[cfg(all(windows, feature = "dll"))]
pub fn start() {
    let spawned = std::thread::Builder::new()
        .name("phoecord-oneko".into())
        .spawn(|| {
            // A panic must never unwind into the client's process.
            let _ = std::panic::catch_unwind(|| {
                let log = crate::log::Logger::from_env();
                if let Err(e) = win::run(&log) {
                    log.log(&format!("oneko: off ({e})"));
                }
            });
        });
    if let Err(e) = spawned {
        crate::log::Logger::from_env().log(&format!("oneko: off (thread not started: {e})"));
    }
}

#[cfg(all(windows, feature = "dll"))]
mod win {
    use crate::log::Logger;
    use crate::overlay_window::{Layered, area, cursor_in, main_window, pump};
    use crate::ui::oneko::{Neko, SIZE, frame_bgra};
    use std::time::{Duration, Instant};
    use windows_sys::Win32::System::Threading::GetCurrentProcessId;
    use windows_sys::Win32::UI::WindowsAndMessaging::IsWindow;

    /// One step of the cat, as oneko.js' animation throttle.
    const TICK: Duration = Duration::from_millis(100);
    /// How long the main window is waited for.
    const WINDOW_WAIT: Duration = Duration::from_secs(120);
    /// The sheet's largest size taken.
    const MAX_SHEET: u64 = 1 << 20;

    /// The sheet as RGBA pixels and its width.
    fn sheet() -> Result<(Vec<u8>, u32), String> {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(20)))
            .build()
            .into();
        let mut resp = agent
            .get(super::SHEET_URL)
            .call()
            .map_err(|e| format!("sprite sheet not fetched: {e}"))?;
        let bytes = resp
            .body_mut()
            .with_config()
            .limit(MAX_SHEET)
            .read_to_vec()
            .map_err(|e| format!("sprite sheet not read: {e}"))?;
        let img = image::load_from_memory_with_format(&bytes, image::ImageFormat::Gif)
            .map_err(|e| format!("sprite sheet not decoded: {e}"))?
            .to_rgba8();
        let width = img.width();
        Ok((img.into_raw(), width))
    }

    /// A tiny xorshift for the idle animations' rolls (`Math.random` in oneko.js).
    struct Rng(u64);

    impl Rng {
        fn next(&mut self) -> f64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            (self.0 >> 11) as f64 / (1u64 << 53) as f64
        }
    }

    pub fn run(log: &Logger) -> Result<(), String> {
        let (sheet, width) = sheet()?;
        let started = Instant::now();
        // SAFETY: no arguments.
        let pid = unsafe { GetCurrentProcessId() };
        let main = loop {
            if let Some(main) = main_window(pid) {
                break main;
            }
            if started.elapsed() > WINDOW_WAIT {
                return Err("the client's main window did not show".into());
            }
            std::thread::sleep(Duration::from_millis(500));
        };
        let Some(mut window) = Layered::new(main) else {
            return Err("its window was not made".into());
        };
        log.log("oneko: the cat is on");
        let mut neko = Neko::default();
        let mut mouse = (0.0, 0.0);
        let mut rng = Rng(0x9E37_79B9_7F4A_7C15 ^ started.elapsed().as_nanos() as u64 | 1);
        loop {
            pump();
            // SAFETY: a plain check of a window handle.
            if unsafe { IsWindow(main) } == 0 {
                return Ok(());
            }
            match area(main) {
                Some(at) => {
                    // As `mousemove`, only while the cursor is over the page.
                    if let Some((x, y)) = cursor_in(at) {
                        mouse = (f64::from(x) / at.scale, f64::from(y) / at.scale);
                    }
                    let (lw, lh) = (
                        f64::from(at.width) / at.scale,
                        f64::from(at.height) / at.scale,
                    );
                    neko.step(mouse, lw, lh, &mut || rng.next());
                    let side = (SIZE * at.scale).round().max(1.0) as i32;
                    let (lx, ly) = neko.corner();
                    window.draw(
                        at.left + (lx * at.scale).round() as i32,
                        at.top + (ly * at.scale).round() as i32,
                        side,
                        side,
                        &frame_bgra(&sheet, width, neko.cell, side as u32),
                    );
                }
                None => window.hide(),
            }
            std::thread::sleep(TICK);
        }
    }
}
