//! The sprites of the package plugins (`Host::sprite_show`) on screen: one window each
//! ([`crate::overlay_window`]), kept by a thread that starts with the first sprite. A sprite that
//! was not shown again for [`SPRITE_LIFE_SECONDS`] is taken away.

use phoecord_core::overlay::{MAX_SPRITES, SPRITE_LIFE_SECONDS, Sprite};
use std::collections::HashMap;
use std::time::{Duration, Instant};

/// A sprite by its plugin and its id there.
pub type Key = (String, String);

/// The sprites all plugins may show at once.
const MAX_ALL: usize = 32;

/// What should be on the window.
#[derive(Default)]
pub struct Board {
    sprites: HashMap<Key, (Sprite, Instant)>,
}

impl Board {
    pub fn show(&mut self, key: Key, sprite: Sprite, now: Instant) -> Result<(), String> {
        self.expire(now);
        if !self.sprites.contains_key(&key) {
            let own = self.sprites.keys().filter(|k| k.0 == key.0).count();
            if own >= MAX_SPRITES || self.sprites.len() >= MAX_ALL {
                return Err(format!(
                    "at most {MAX_SPRITES} sprites of one plugin at once"
                ));
            }
        }
        self.sprites.insert(key, (sprite, now));
        Ok(())
    }

    pub fn hide(&mut self, key: &Key) {
        self.sprites.remove(key);
    }

    fn expire(&mut self, now: Instant) {
        let life = Duration::from_secs(SPRITE_LIFE_SECONDS);
        self.sprites
            .retain(|_, (_, at)| now.duration_since(*at) < life);
    }

    /// What there is at `now`.
    pub fn now(&mut self, now: Instant) -> Vec<(Key, Sprite)> {
        self.expire(now);
        self.sprites
            .iter()
            .map(|(k, (s, _))| (k.clone(), s.clone()))
            .collect()
    }
}

/// The piece `cut` of a picture of `width` pixels in a row, RGBA, as premultiplied BGRA of
/// `out` pixels (nearest neighbour). `None` when the piece is not in the picture.
pub fn piece(
    rgba: &[u8],
    width: u32,
    cut: [u32; 4],
    out: impl Fn(u32, u32) -> (u32, u32),
) -> Option<(Vec<u8>, u32, u32)> {
    let height = u32::try_from(rgba.len() / 4).ok()?.checked_div(width)?;
    let [x, y, w, h] = cut;
    let w = if w == 0 { width.checked_sub(x)? } else { w };
    let h = if h == 0 { height.checked_sub(y)? } else { h };
    if w == 0 || h == 0 || x.checked_add(w)? > width || y.checked_add(h)? > height {
        return None;
    }
    let (ow, oh) = out(w, h);
    let mut bgra = Vec::with_capacity(ow as usize * oh as usize * 4);
    for row in 0..oh {
        let from_row = y + row * h / oh;
        for column in 0..ow {
            let from_column = x + column * w / ow;
            let at = (from_row as usize * width as usize + from_column as usize) * 4;
            let [r, g, b, a] = [rgba[at], rgba[at + 1], rgba[at + 2], rgba[at + 3]];
            let pre = |c: u8| (u16::from(c) * u16::from(a) / 255) as u8;
            bgra.extend([pre(b), pre(g), pre(r), a]);
        }
    }
    Some((bgra, ow, oh))
}

#[cfg(all(windows, feature = "dll"))]
pub use win::{Here, hide, show};

#[cfg(all(windows, feature = "dll"))]
mod win {
    use super::{Board, Key, piece};
    use crate::log::Logger;
    use crate::overlay_window::{Area, Layered, area, main_window, pump};
    use phoecord_core::overlay::{MAX_CUT, MAX_IMAGE_BYTES, MAX_IMAGE_SIDE, Sprite};
    use phoecord_transport::sprites::image_path;
    use std::collections::HashMap;
    use std::sync::{Mutex, OnceLock, PoisonError};
    use std::time::{Duration, Instant, SystemTime};

    fn board() -> &'static Mutex<Board> {
        static BOARD: OnceLock<Mutex<Board>> = OnceLock::new();
        BOARD.get_or_init(Mutex::default)
    }

    /// Shows or moves a sprite of `plugin`.
    pub fn show(plugin: &str, id: &str, sprite: Sprite) -> Result<(), String> {
        board()
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .show((plugin.into(), id.into()), sprite, Instant::now())?;
        start();
        Ok(())
    }

    pub fn hide(plugin: &str, id: &str) {
        board()
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .hide(&(plugin.into(), id.into()));
    }

    fn start() {
        static STARTED: OnceLock<()> = OnceLock::new();
        STARTED.get_or_init(|| {
            let spawned = std::thread::Builder::new()
                .name("phoecord-sprites".into())
                .spawn(|| {
                    // A panic must never unwind into the client's process.
                    let _ = std::panic::catch_unwind(run);
                });
            if let Err(e) = spawned {
                Logger::from_env().log(&format!("sprites: no drawing thread ({e})"));
            }
        });
    }

    /// The overlay of the client this runs in (the in-process transport).
    pub struct Here;

    impl phoecord_transport::sprites::OverlaySink for Here {
        fn pointer(&self) -> Option<phoecord_core::overlay::Pointer> {
            crate::overlay_window::pointer_of(std::process::id())
        }

        fn show(&self, plugin: &str, id: &str, sprite: Sprite) -> Result<(), String> {
            show(plugin, id, sprite)
        }

        fn hide(&self, plugin: &str, id: &str) {
            hide(plugin, id);
        }
    }

    struct Picture {
        rgba: Vec<u8>,
        width: u32,
        changed: Option<SystemTime>,
        looked: Instant,
    }

    fn load(plugin: &str, name: &str) -> Option<(Vec<u8>, u32)> {
        let path = image_path(&plugins_dir(), plugin, name);
        if std::fs::metadata(&path).ok()?.len() > MAX_IMAGE_BYTES as u64 {
            return None;
        }
        let bytes = std::fs::read(&path).ok()?;
        let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
            .with_guessed_format()
            .ok()?;
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(MAX_IMAGE_SIDE);
        limits.max_image_height = Some(MAX_IMAGE_SIDE);
        reader.limits(limits);
        let img = reader.decode().ok()?.to_rgba8();
        let width = img.width();
        Some((img.into_raw(), width))
    }

    fn plugins_dir() -> std::path::PathBuf {
        phoecord_transport::config::Paths::resolve()
            .data
            .join("plugins")
    }

    /// The picture, decoded again when its file changes (looked at once a second).
    fn picture<'a>(
        cache: &'a mut HashMap<Key, Option<Picture>>,
        plugin: &str,
        name: &str,
    ) -> Option<&'a Picture> {
        let key = (plugin.to_string(), name.to_string());
        let changed = |plugin, name| {
            std::fs::metadata(image_path(&plugins_dir(), plugin, name))
                .and_then(|m| m.modified())
                .ok()
        };
        let stale = match cache.get(&key) {
            Some(Some(p)) => {
                p.looked.elapsed() > Duration::from_secs(1) && changed(plugin, name) != p.changed
            }
            _ => true,
        };
        if stale {
            let loaded = load(plugin, name).map(|(rgba, width)| Picture {
                rgba,
                width,
                changed: changed(plugin, name),
                looked: Instant::now(),
            });
            cache.insert(key.clone(), loaded);
        } else if let Some(Some(p)) = cache.get_mut(&key)
            && p.looked.elapsed() > Duration::from_secs(1)
        {
            p.looked = Instant::now();
        }
        cache.get(&key)?.as_ref()
    }

    fn run() {
        let mut windows: HashMap<Key, (Layered, Option<(Sprite, Area)>)> = HashMap::new();
        let mut pictures = HashMap::new();
        loop {
            pump();
            let wanted = board()
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .now(Instant::now());
            windows.retain(|key, _| wanted.iter().any(|(k, _)| k == key));
            if wanted.is_empty() {
                std::thread::sleep(Duration::from_millis(200));
                continue;
            }
            let main = main_window(std::process::id());
            let at = main.and_then(area);
            for (key, sprite) in wanted {
                let (Some(main), Some(at)) = (main, at) else {
                    if let Some((window, drawn)) = windows.get_mut(&key) {
                        window.hide();
                        *drawn = None;
                    }
                    continue;
                };
                if !windows.contains_key(&key) {
                    let Some(window) = Layered::new(main) else {
                        continue;
                    };
                    windows.insert(key.clone(), (window, None));
                }
                let Some((window, drawn)) = windows.get_mut(&key) else {
                    continue;
                };
                if drawn
                    .as_ref()
                    .is_some_and(|(s, a)| *s == sprite && *a == at)
                {
                    continue;
                }
                let factor = sprite.scale * at.scale;
                let size = |w: u32, h: u32| {
                    let side =
                        |n: u32| ((f64::from(n) * factor).round() as u32).clamp(1, MAX_CUT * 8);
                    (side(w), side(h))
                };
                let ready = picture(&mut pictures, &key.0, &sprite.image).and_then(|p| {
                    let cut = sprite.cut;
                    piece(&p.rgba, p.width, cut, size)
                });
                let Some((bgra, w, h)) = ready else {
                    window.hide();
                    continue;
                };
                if w > MAX_CUT * 8 || h > MAX_CUT * 8 {
                    continue;
                }
                window.draw(
                    at.left + (sprite.x * at.scale).round() as i32,
                    at.top + (sprite.y * at.scale).round() as i32,
                    w as i32,
                    h as i32,
                    &bgra,
                );
                *drawn = Some((sprite, at));
            }
            std::thread::sleep(Duration::from_millis(30));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sprite() -> Sprite {
        Sprite {
            image: "a".into(),
            x: 0.0,
            y: 0.0,
            cut: [0; 4],
            scale: 1.0,
        }
    }

    fn key(plugin: &str, id: usize) -> Key {
        (plugin.into(), id.to_string())
    }

    #[test]
    fn a_sprite_that_is_not_shown_again_goes() {
        let mut board = Board::default();
        let start = Instant::now();
        board.show(key("p", 1), sprite(), start).unwrap();
        assert_eq!(board.now(start + Duration::from_secs(9)).len(), 1);
        assert!(board.now(start + Duration::from_secs(10)).is_empty());
    }

    #[test]
    fn a_plugin_has_a_limit_of_its_own() {
        let mut board = Board::default();
        let now = Instant::now();
        for n in 0..MAX_SPRITES {
            board.show(key("p", n), sprite(), now).unwrap();
        }
        assert!(board.show(key("p", 99), sprite(), now).is_err());
        board.show(key("p", 0), sprite(), now).unwrap();
        board.show(key("q", 0), sprite(), now).unwrap();
        board.hide(&key("p", 1));
        board.show(key("p", 99), sprite(), now).unwrap();
    }

    #[test]
    fn a_piece_is_cut_scaled_and_premultiplied() {
        // Two pixels: red, then half transparent white.
        let rgba = [255, 0, 0, 255, 255, 255, 255, 128];
        let (bgra, w, h) = piece(&rgba, 2, [1, 0, 0, 0], |w, h| (w * 2, h)).unwrap();
        assert_eq!((w, h), (2, 1));
        assert_eq!(bgra, [128, 128, 128, 128, 128, 128, 128, 128]);
        assert!(piece(&rgba, 2, [2, 0, 1, 1], |w, h| (w, h)).is_none());
    }
}
