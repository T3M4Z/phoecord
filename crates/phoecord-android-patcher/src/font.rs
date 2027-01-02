//! A font of the user's own in place of Discord's, put in while the APKs are patched.
//!
//! Discord draws its text with font files that come inside its APK. Every TrueType or OpenType
//! file there whose family name begins with [`DISCORDS`] is replaced by the user's: the heavier
//! ones by the bold file when there is one, all others by the regular file. The names of the
//! entries stay, so nothing else in the APK changes. When no such file is found, or the user's is
//! not a font, Discord's stays.

use std::fmt;

/// The family Discord's text font has, in lower case.
const DISCORDS: &str = "gg sans";
/// From this `usWeightClass` on a face gets the bold file.
const BOLD: u16 = 600;
/// No font of a phone's text is larger.
pub const MAX_FONT: u64 = 32 << 20;

/// The user's font: one file for everything, and one more for the bold text if there is one.
pub struct Font {
    regular: Vec<u8>,
    bold: Option<Vec<u8>>,
}

impl fmt::Debug for Font {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Not the bytes of the files.
        f.debug_struct("Font")
            .field("regular", &self.regular.len())
            .field("bold", &self.bold.as_ref().map(Vec::len))
            .finish()
    }
}

/// Why a file is not taken as a font.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotAFont {
    TooLarge,
    /// A collection, or a web font: Android would not read it in the place of one face.
    Packed,
    /// Not TrueType or OpenType, or cut short.
    Broken,
}

impl fmt::Display for NotAFont {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::TooLarge => "larger than any font of a phone",
            Self::Packed => "a font collection or a web font; a single .ttf or .otf is needed",
            Self::Broken => "not a TrueType or OpenType font",
        })
    }
}

impl std::error::Error for NotAFont {}

/// What a face says of itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Face {
    pub(crate) family: String,
    pub(crate) weight: u16,
}

impl Font {
    pub fn new(regular: Vec<u8>, bold: Option<Vec<u8>>) -> Result<Self, NotAFont> {
        for file in std::iter::once(&regular).chain(&bold) {
            if file.len() as u64 > MAX_FONT {
                return Err(NotAFont::TooLarge);
            }
            face(file)?;
        }
        Ok(Self { regular, bold })
    }

    /// What goes in the place of `entry`, if it is one of Discord's text fonts.
    pub(crate) fn instead_of(&self, entry: &str, bytes: &[u8]) -> Option<&[u8]> {
        if !is_font_name(entry) {
            return None;
        }
        let face = face(bytes).ok()?;
        if !face.family.to_lowercase().starts_with(DISCORDS) {
            return None;
        }
        let bold = self.bold.as_deref().filter(|_| face.weight >= BOLD);
        Some(bold.unwrap_or(&self.regular))
    }
}

/// Whether an entry is named as a font file is.
pub(crate) fn is_font_name(entry: &str) -> bool {
    let end = entry.rsplit_once('.').map_or("", |(_, end)| end);
    end.eq_ignore_ascii_case("ttf") || end.eq_ignore_ascii_case("otf")
}

fn u16_at(bytes: &[u8], at: usize) -> Option<u16> {
    let two = bytes.get(at..at.checked_add(2)?)?;
    Some(u16::from_be_bytes(two.try_into().ok()?))
}

fn u32_at(bytes: &[u8], at: usize) -> Option<u32> {
    let four = bytes.get(at..at.checked_add(4)?)?;
    Some(u32::from_be_bytes(four.try_into().ok()?))
}

/// The table `tag` of a font.
fn table<'a>(font: &'a [u8], tag: &[u8; 4]) -> Option<&'a [u8]> {
    let count = usize::from(u16_at(font, 4)?);
    let record = (0..count)
        .map(|i| 12 + i * 16)
        .find(|&at| font.get(at..at + 4) == Some(tag))?;
    let start = usize::try_from(u32_at(font, record + 8)?).ok()?;
    let length = usize::try_from(u32_at(font, record + 12)?).ok()?;
    font.get(start..start.checked_add(length)?)
}

/// The family and weight of a single TrueType or OpenType face. The family is the typographic one
/// (name 16) where there is one, else name 1.
pub(crate) fn face(font: &[u8]) -> Result<Face, NotAFont> {
    match font.get(..4) {
        Some([0, 1, 0, 0] | b"OTTO" | b"true") => {}
        Some(b"ttcf" | b"wOFF" | b"wOF2") => return Err(NotAFont::Packed),
        _ => return Err(NotAFont::Broken),
    }
    let family = table(font, b"name")
        .and_then(|names| name(names, 16).or_else(|| name(names, 1)))
        .ok_or(NotAFont::Broken)?;
    let weight = table(font, b"OS/2")
        .and_then(|os2| u16_at(os2, 4))
        .unwrap_or(400);
    Ok(Face { family, weight })
}

/// The name `id` from a `name` table, in the Windows or Unicode platform's UTF-16, else in the
/// Macintosh one's bytes.
fn name(names: &[u8], id: u16) -> Option<String> {
    let count = usize::from(u16_at(names, 2)?);
    let strings = usize::from(u16_at(names, 4)?);
    let mut mac = None;
    for i in 0..count {
        let record = 6 + i * 12;
        if u16_at(names, record + 6)? != id {
            continue;
        }
        let platform = u16_at(names, record)?;
        let length = usize::from(u16_at(names, record + 8)?);
        let start = strings + usize::from(u16_at(names, record + 10)?);
        let text = names.get(start..start + length)?;
        if platform == 1 {
            mac = Some(String::from_utf8_lossy(text).into_owned());
        } else {
            let units: Vec<u16> = text
                .as_chunks::<2>()
                .0
                .iter()
                .map(|pair| u16::from_be_bytes(*pair))
                .collect();
            return Some(String::from_utf16_lossy(&units));
        }
    }
    mac
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A font of two tables, enough to be told apart.
    pub(crate) fn made_up(family: &str, weight: u16) -> Vec<u8> {
        let text: Vec<u8> = family.encode_utf16().flat_map(u16::to_be_bytes).collect();
        let mut names = Vec::new();
        for value in [0, 1, 18, 3, 1, 0x409, 1, text.len() as u16, 0] {
            names.extend(value.to_be_bytes());
        }
        names.extend(&text);
        let mut os2 = vec![0; 8];
        os2[4..6].copy_from_slice(&weight.to_be_bytes());

        let mut font = vec![0, 1, 0, 0, 0, 2, 0, 0, 0, 0, 0, 0];
        let mut at = 12 + 2 * 16;
        for (tag, body) in [(b"OS/2", &os2), (b"name", &names)] {
            font.extend(tag);
            font.extend([0; 4]);
            font.extend((at as u32).to_be_bytes());
            font.extend((body.len() as u32).to_be_bytes());
            at += body.len();
        }
        font.extend(os2);
        font.extend(names);
        font
    }

    #[test]
    fn a_face_says_its_family_and_weight() {
        let face = face(&made_up("gg sans Semibold", 600)).unwrap();
        assert_eq!(
            face,
            Face {
                family: "gg sans Semibold".into(),
                weight: 600
            }
        );
    }

    #[test]
    fn only_discords_text_fonts_are_replaced() {
        let regular = made_up("Mine", 400);
        let bold = made_up("Mine", 700);
        let font = Font::new(regular.clone(), Some(bold.clone())).unwrap();
        let of = |entry, family, weight| font.instead_of(entry, &made_up(family, weight));
        assert_eq!(of("assets/fonts/a.ttf", "gg sans", 400), Some(&regular[..]));
        assert_eq!(of("res/ab.TTF", "GG Sans", 800), Some(&bold[..]));
        assert_eq!(of("res/ab.otf", "gg sans", 599), Some(&regular[..]));
        assert_eq!(of("res/ab.ttf", "Noto Sans", 400), None);
        assert_eq!(of("res/ab.png", "gg sans", 400), None);
        let one = Font::new(regular.clone(), None).unwrap();
        assert_eq!(
            one.instead_of("a.ttf", &made_up("gg sans", 700)),
            Some(&regular[..])
        );
    }

    #[test]
    fn what_is_no_font_is_refused() {
        let whole = made_up("Mine", 400);
        for cut in 0..whole.len() - 8 {
            assert!(face(&whole[..cut]).is_err(), "{cut}");
        }
        for (bytes, why) in [
            (&b"ttcf1234"[..], NotAFont::Packed),
            (b"wOF2", NotAFont::Packed),
            (b"PK\x03\x04", NotAFont::Broken),
        ] {
            assert_eq!(Font::new(bytes.to_vec(), None).err(), Some(why));
        }
        assert!(Font::new(whole.clone(), Some(Vec::new())).is_err());
    }
}
