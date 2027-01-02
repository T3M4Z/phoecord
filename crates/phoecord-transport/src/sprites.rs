//! The way from a plugin's `Host::pointer` and `Host::sprite_*` to the client's window.
//!
//! The host keeps the pictures as files in the data folder ([`image_path`]), which the client's
//! loader reads, and hands the rest to an [`OverlaySink`]: the loader itself in-process, the
//! proxy's relay to the loader otherwise. Every other host keeps [`NoOverlay`], which refuses.

use phoecord_core::overlay::{MAX_IMAGE_BYTES, MAX_IMAGES, Pointer, Sprite, check_name};
use std::path::{Path, PathBuf};

const REFUSED: &str = "sprites need PhoeCord's loader in a client on Windows";

pub trait OverlaySink: Send + Sync {
    fn pointer(&self) -> Option<Pointer>;
    fn show(&self, plugin: &str, id: &str, sprite: Sprite) -> Result<(), String>;
    fn hide(&self, plugin: &str, id: &str);
}

/// The sink of a host that cannot draw on the client.
pub struct NoOverlay;

impl OverlaySink for NoOverlay {
    fn pointer(&self) -> Option<Pointer> {
        None
    }

    fn show(&self, _: &str, _: &str, _: Sprite) -> Result<(), String> {
        Err(REFUSED.into())
    }

    fn hide(&self, _: &str, _: &str) {}
}

/// `<data>/sprites/<plugin>/<name>`, beside the packages' folder `plugins`. Both parts are checked names, so the path stays in the folder.
pub fn image_path(plugins: &Path, plugin: &str, name: &str) -> PathBuf {
    plugins.with_file_name("sprites").join(plugin).join(name)
}

/// Keeps the picture `name` of `plugin` (PNG or GIF bytes). The same bytes again write nothing.
pub fn save_image(plugins: &Path, plugin: &str, name: &str, bytes: &[u8]) -> Result<(), String> {
    check_name(plugin)?;
    check_name(name)?;
    if bytes.len() > MAX_IMAGE_BYTES {
        return Err(format!("a picture is at most {MAX_IMAGE_BYTES} bytes"));
    }
    if !(bytes.starts_with(b"\x89PNG\r\n\x1a\n") || bytes.starts_with(b"GIF8")) {
        return Err("a picture is a PNG or a GIF".into());
    }
    let path = image_path(plugins, plugin, name);
    if std::fs::read(&path).is_ok_and(|old| old == bytes) {
        return Ok(());
    }
    let dir = plugins.with_file_name("sprites").join(plugin);
    let fail = |e: std::io::Error| format!("the picture was not kept: {e}");
    std::fs::create_dir_all(&dir).map_err(fail)?;
    let held = std::fs::read_dir(&dir).map_err(fail)?.count();
    if held >= MAX_IMAGES && !path.exists() {
        return Err(format!("at most {MAX_IMAGES} pictures of one plugin"));
    }
    std::fs::write(&path, bytes).map_err(fail)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_small_pictures_with_plain_names_are_kept() {
        let root = std::env::temp_dir().join(format!("phoecord-sprites-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let data = root.join("plugins");
        let png = b"\x89PNG\r\n\x1a\nrest";
        save_image(&data, "pet", "cat", png).unwrap();
        save_image(&data, "pet", "cat", png).unwrap();
        assert_eq!(std::fs::read(image_path(&data, "pet", "cat")).unwrap(), png);
        assert!(save_image(&data, "pet", "../cat", png).is_err());
        assert!(save_image(&data, "pet", "text", b"hello").is_err());
        assert!(save_image(&data, "pet", "big", &vec![0; MAX_IMAGE_BYTES + 1]).is_err());
        for n in 1..MAX_IMAGES {
            save_image(&data, "pet", &format!("p{n}"), png).unwrap();
        }
        assert!(save_image(&data, "pet", "over", png).is_err());
        std::fs::remove_dir_all(&root).unwrap();
    }
}
