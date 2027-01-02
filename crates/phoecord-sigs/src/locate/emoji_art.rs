//! Where the client reads the picture of a standard emoji, for EmojiSet.
//!
//! Third-party code (EUPL-1.2): see LICENSES/.
//!
//! The client carries every standard emoji as an SVG inside its program, kept compressed in
//! blocks, and reads one by its name (`1f600`, `1f468-1f3fd-200d-1f4bb`) through a single
//! function: `fn(out, name_ptr, name_len) -> out`, `out` an `Option<Vec<u8>>`. The names are one
//! long text (`1f0041f0cf1f170…`) followed by an index of 20-byte rows: start and end of the name
//! in that text, an offset in a block, the block and the picture's length. The reader is the
//! larger of the two functions that load the index (the other, a small binary search, sits just
//! before it), and nothing calls it directly: it is reached through a trait.
//!
//! The emoji picker prefers ready sheets of many emoji (`spritesheet-…`, 15 names in the asset
//! table, each with its address) and uses the single pictures only when it finds no sheet. The
//! length words of those names are returned too, so the loader can hide them while a set is on.

use crate::{Found, index::Index};

/// The reader, the names and their index, and the sheets.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct EmojiArt {
    /// `fn(out: *mut Option<Vec<u8>>, name: *const u8, len: usize) -> *mut Option<Vec<u8>>`.
    pub func: usize,
    /// The text all names are cut from.
    pub names: usize,
    /// The index of [`ROW`] bytes per emoji.
    pub table: usize,
    /// How many emoji the index has.
    pub count: usize,
    /// The length words of the sheet names in the asset table.
    pub sheets: Vec<usize>,
}

/// One row of the index: start and end in the names, an offset in a compressed block, the block
/// and the picture's length, each a `u32`.
pub const ROW: usize = 20;
/// How many sheets the picker has.
pub const SHEETS: usize = 15;
/// The most emoji an index may have.
const MAX_COUNT: usize = 16_384;
/// The fewest a real index has (4009 on 2.0.102170).
const MIN_COUNT: usize = 3000;

impl EmojiArt {
    /// The `index`th name, read with `read_u32` and `read` (the image, or the running client's
    /// memory at the same addresses moved by a base).
    pub fn name_of(
        &self,
        index: usize,
        read_u32: impl Fn(usize) -> Option<u32>,
        read: impl Fn(usize, usize) -> Option<Vec<u8>>,
    ) -> Option<String> {
        let row = self.table + index * ROW;
        let start = read_u32(row)? as usize;
        let end = read_u32(row + 4)? as usize;
        String::from_utf8(read(self.names + start, end.checked_sub(start)?)?).ok()
    }

    /// The same with every address moved by `by`, as [`crate::targets::Targets`] keeps RVAs.
    #[must_use]
    pub fn moved(&self, by: impl Fn(usize) -> usize) -> EmojiArt {
        EmojiArt {
            func: by(self.func),
            names: by(self.names),
            table: by(self.table),
            count: self.count,
            sheets: self.sheets.iter().map(|&s| by(s)).collect(),
        }
    }
}

/// The index after the names. Its first two rows are five bytes each, the second starting where
/// the first ends, in block zero.
fn index(ix: &Index<'_>, names: usize) -> Found<usize> {
    let bytes = ix
        .image
        .segments
        .iter()
        .find_map(|s| s.bytes.get(names.checked_sub(s.addr)?..))
        .ok_or("the emoji names are in no segment")?;
    let prefix = [0, 0, 0, 0, 5, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
    let tables = memchr::memmem::find_iter(&bytes[..bytes.len().min(512 << 10)], &prefix)
        .map(|offset| names + offset)
        .filter(|&at| {
            ix.image.read_u32(at + ROW) == Some(5)
                && ix.image.read_u32(at + ROW + 4) == Some(10)
                && ix.image.read_u32(at + ROW + 8) == ix.image.read_u32(at + 16)
        })
        .collect();
    crate::only(tables, "emoji index")
}

/// Locates [`EmojiArt`].
pub fn locate(ix: &Index<'_>) -> Found<EmojiArt> {
    let hits = ix.text(b"1f0041f0cf1f170");
    let &[names] = hits.as_slice() else {
        return Err(format!("{} emoji name lists", hits.len()));
    };
    let table = index(ix, names)?;
    let mut end = 0;
    let mut count = 0;
    while count < MAX_COUNT {
        let row = table + count * ROW;
        let Some(next) = ix.image.read_u32(row + 4) else {
            break;
        };
        if ix.image.read_u32(row) != Some(end)
            || next <= end
            || next - end > 128
            || next as usize > table - names
        {
            break;
        }
        end = next;
        count += 1;
    }
    if count < MIN_COUNT || table - names - end as usize > 4096 {
        return Err(format!("unexpected emoji index ({count} names)"));
    }
    // The small binary search and the reader right after it both load the index; only the reader
    // builds the vector it returns.
    let readers = ix.flat_loaders(table..table + ROW);
    let func = readers
        .iter()
        .filter(|f| {
            (480..=1536).contains(&f.size())
                && readers
                    .iter()
                    .any(|s| s.size() < 384 && s.start < f.start && f.start - s.start <= 384)
        })
        .map(|f| f.start)
        .collect::<Vec<_>>();
    let &[func] = func.as_slice() else {
        return Err(format!("{} emoji readers", func.len()));
    };
    // It is reached only through its trait.
    let callers = ix.func(func)?.callers().len();
    if callers != 0 {
        return Err(format!("the emoji reader has {callers} direct callers"));
    }
    let mut sheets = ix
        .strs()
        .iter()
        .filter_map(|&slot| {
            if !(15..=21).contains(&slot.len) || !ix.str_of(slot).starts_with("spritesheet-") {
                return None;
            }
            let url = ix.image.read_usize(slot.slot + 16)?;
            (ix.image.read(url, 8)? == b"https://").then_some(slot.slot + 8)
        })
        .collect::<Vec<_>>();
    sheets.sort_unstable();
    sheets.dedup();
    if sheets.len() != SHEETS {
        return Err(format!("{} emoji sheets", sheets.len()));
    }
    if !sheets.windows(2).all(|pair| pair[1] - pair[0] == 32) {
        return Err("the emoji sheets are not one after another".to_owned());
    }
    Ok(EmojiArt {
        func,
        names,
        table,
        count,
        sheets,
    })
}
