//! The user's own font for Discord's text on the phone. The files are copied into the data folder,
//! so every later update puts the same font in again.

use std::fs;
use std::io::Read;
use std::path::Path;

use phoecord_android_patcher::{Font, MAX_FONT};

const REGULAR: &str = "text-font";
const BOLD: &str = "text-font-bold";

fn read(path: &Path) -> std::io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    // One byte more than may be, so that a larger file is seen as such.
    fs::File::open(path)?
        .take(MAX_FONT + 1)
        .read_to_end(&mut bytes)?;
    Ok(bytes)
}

/// Whether a font is chosen, and one for bold text beside it.
pub fn chosen_font(data: &Path) -> (bool, bool) {
    let regular = data.join(REGULAR).is_file();
    (regular, regular && data.join(BOLD).is_file())
}

/// The chosen font, if it can still be read and used.
pub(crate) fn chosen(data: &Path) -> Option<Font> {
    let regular = read(&data.join(REGULAR)).ok()?;
    Font::new(regular, read(&data.join(BOLD)).ok()).ok()
}

/// Takes `from` as the font, or as the one for bold text. An error says in English why the file
/// is not a font, or could not be copied.
pub fn choose_font(data: &Path, from: &Path, bold: bool) -> Result<(), String> {
    let bytes = read(from).map_err(|e| e.to_string())?;
    Font::new(bytes.clone(), None).map_err(|e| e.to_string())?;
    fs::create_dir_all(data).map_err(|e| e.to_string())?;
    let name = if bold { BOLD } else { REGULAR };
    fs::write(data.join(name), bytes).map_err(|e| e.to_string())
}

/// Back to Discord's own font, from the next time PhoeCord is put on the phone.
pub fn forget_font(data: &Path) {
    let _ = fs::remove_file(data.join(REGULAR));
    let _ = fs::remove_file(data.join(BOLD));
}
