//! The settings cog's right-click menu, for BetterSettings' `organizeMenu` (P.76).
//!
//! `discord_desktop_user_settings_view::settings_menu` builds the web's `UserSettingsMenu`: the
//! menu a right press on the gear of the account panel opens. Its builder walks a static table of
//! sections and appends everything to one `Menu`: a separator before each section, a heading with
//! the section's title (the first and the last section have none), then a row per page. A page
//! with quick settings is a row that opens a submenu; the client names that submenu by the row's
//! element id. Read on Stable 2.0.101989 (Windows x64):
//!
//! ```text
//! struct Menu {                       // 0xd8 bytes
//!     entries: Vec<Entry>,            // +0: capacity, pointer, length
//!     actions: HashMap<Id, Rc<dyn Fn>>,  // +0x18, and two more maps of handlers
//!     submenus: HashMap<Id, Vec<Entry>>, // +0xa8
//! }
//! enum Entry { Separator = 4, Heading(SharedString) = 5, row otherwise } // 0x4b0 bytes
//! ```
//!
//! Both maps are flat: `Menu::submenu(&mut self, row, Option<Rc<dyn Fn>>, submenu: Menu)` moves the
//! submenu's handlers and its own submenus into the parent's maps and files its entries under the
//! row's id. When a submenu opens or a row is clicked, the client builds the menu again with that
//! id and looks the id up in these maps. A page's id makes the builder draw that page alone; any
//! other id gets the whole menu. So sections turned into submenus by the client's own
//! `Menu::submenu`, after the builder is done, open and click with no other change.
//!
//! What the loader needs is the place after the last entry: the call the builder hands its finished
//! `Menu` to, `fn(out, menu: &mut Menu, _, _) -> out`, and the functions named in
//! [`SettingsMenu`]. Each is a callee of the builder told by what it does, never by an address.

use crate::{
    Found,
    index::{Func, Index, Isa, Op, Reg, Step, Value},
    only,
};

/// The menu's analytics name, loaded by its builder right before the finishing call.
const MENU_NAME: &[u8] = b"UserSettingsMenu";
/// The element id of the "Log Out" row, loaded by the row builder right before `Row::new`.
const LOG_OUT: &[u8] = b"settings-logout";
/// The stack and frame registers: `rsp` and `rbp` on x86-64, `sp` and `x29` on arm64.
fn frame_of(isa: Isa) -> [Reg; 2] {
    if isa == Isa::Aarch64 {
        [31, 29]
    } else {
        [4, 5]
    }
}
/// The bounds of an entry's and a `Menu`'s size.
const ENTRY: std::ops::Range<usize> = 0x200..0x1000;
const MENU: std::ops::Range<usize> = 0x60..0x200;
/// A `Vec` starts with its capacity, pointer and length.
const VEC_LEN: isize = 0x10;

/// The menu's functions, as addresses, and its layout.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SettingsMenu {
    /// The builder.
    pub builder: usize,
    /// The builder's `call` that takes its finished `Menu`:
    /// `fn(out, menu: &mut Menu, _, _) -> out`.
    pub finish_call: usize,
    /// `Menu::new(out) -> out`.
    pub menu_new: usize,
    /// `Menu::submenu(&mut self, row: &mut Entry, handler, handler's vtable, submenu: &mut Menu)`:
    /// `row` and `submenu` are moved in, a null `handler` is `None`.
    pub submenu: usize,
    /// `Row::new(out: &mut Entry, id, id's length, label: &mut SharedString) -> out`: `label` is
    /// moved in.
    pub row_new: usize,
    /// `RawVec<Entry>::grow_one(&mut Vec<Entry>)`.
    pub grow: usize,
    /// The size of an `Entry` and of a `Menu`.
    pub entry_size: usize,
    pub menu_size: usize,
    /// The first word of a separator and of a heading.
    pub separator: u64,
    pub heading: u64,
    /// Where a heading keeps its title, a `SharedString`.
    pub title: usize,
}

pub fn settings_menu(ix: &Index<'_>) -> Found<SettingsMenu> {
    if !matches!(ix.isa, Isa::X86_64 { .. } | Isa::Aarch64) {
        return Err("x86-64 and arm64 only".to_owned());
    }
    let arm64 = ix.isa == Isa::Aarch64;
    let frame = frame_of(ix.isa);
    let arg = |n: usize| ix.isa.arg(n).ok_or("too few argument registers");
    let row_builders = loaders(ix, LOG_OUT);
    let builder = only(
        loaders(ix, MENU_NAME)
            .into_iter()
            .filter(|&f| {
                ix.func(f)
                    .is_ok_and(|f| f.calls().iter().any(|c| row_builders.contains(c)))
            })
            .collect(),
        "settings menu builder",
    )?;
    let func = ix.func(builder)?;
    let steps = func.steps();
    let mut callees = func.calls();
    callees.sort_unstable();
    callees.dedup();
    let bodies = callees
        .iter()
        .filter_map(|&c| Some((c, ix.func(c).ok()?.steps())))
        .collect::<Vec<_>>();

    // The two entries with no row: `Menu::separator(&mut self)`, `Menu::heading(&mut self, title)`.
    let plain = bodies
        .iter()
        .filter_map(|(c, body)| Some((*c, plain_entry(ix, body, arg(1).ok()?, frame)?)))
        .collect::<Vec<_>>();
    let (_, separator) = one_of(
        plain.iter().filter(|(_, p)| p.title.is_none()),
        "Menu::separator",
    )?;
    let (_, heading) = one_of(
        plain.iter().filter(|(_, p)| p.title.is_some()),
        "Menu::heading",
    )?;
    if (separator.grow, separator.size) != (heading.grow, heading.size) {
        return Err(format!(
            "the separator ({separator:x?}) and the heading ({heading:x?}) are not of one Vec"
        ));
    }
    let (grow, entry_size) = (separator.grow, separator.size);
    let title = heading.title.ok_or("the heading keeps no title")?;
    if separator.tag == heading.tag || title < 8 || title + 24 > entry_size {
        return Err(format!("{separator:x?} and {heading:x?} do not fit"));
    }

    // The finishing call: the first after the menu's name, with the menu on the builder's frame.
    let named = steps
        .iter()
        .rposition(|s| loads(ix, s, MENU_NAME))
        .ok_or("the menu's name is not decoded")?;
    let finish = steps[named..]
        .iter()
        .position(|s| matches!(s.op, Op::Call(_)))
        .map(|at| named + at)
        .ok_or("no call after the menu's name")?;
    // The first argument past the return slot: `rdx` on Win64, `rsi` on System V, `x0` on arm64.
    let menu_arg = ix.isa.slot_arg(0).ok_or("too few argument registers")?;
    let menu_at = steps[named..finish]
        .iter()
        .rev()
        .find(|s| s.writes & (1 << menu_arg) != 0)
        .and_then(|s| match s.op {
            Op::Offset { base, offset, .. } if frame.contains(&base) => Some(offset),
            _ => None,
        })
        .ok_or("the finishing call takes no menu of the builder's frame")?;

    // `Menu::new` is called for the menu and for each submenu, and fills the whole `Menu`.
    let made = bodies
        .iter()
        .filter(|(c, _)| func.calls().iter().filter(|&x| x == c).count() > 1)
        .filter_map(|(c, body)| Some((*c, filled(body, frame).filter(|n| MENU.contains(n))?)))
        // The menu is copied to where the finishing call takes it, all of it at once. arm64 copies
        // it in vector registers, with no length named (macOS 2.0.102170).
        .filter(|&(_, size)| {
            arm64
                || steps[..finish].windows(4).any(|w| {
                    w.iter()
                        .any(|s| matches!(s.op, Op::Imm { value, .. } if value == size as u64))
                        && w.iter().any(
                            |s| matches!(s.op, Op::Offset { base, offset, .. } if frame.contains(&base) && offset == menu_at),
                        )
                })
        })
        .collect::<Vec<_>>();
    let (menu_new, menu_size) = only(made, "Menu::new")?;

    // `Menu::submenu` marks the row it copies as one that opens a submenu, a byte among the flags
    // at the entry's end, and grows the same `Vec`. arm64 marks the row's copy on its frame, from a
    // register (`mov w10, #1; strb w10, [sp, #0x4af]` on macOS 2.0.102170).
    let submenu = only(
        bodies
            .iter()
            .filter(|(_, body)| {
                calls(body, grow)
                    && body.iter().enumerate().any(|(at, s)| match s.op {
                        Op::Store {
                            value,
                            size: 1,
                            base,
                            offset,
                        } if constant(&body[..at], value) == Some(1) => {
                            arm64
                                || !frame.contains(&base)
                                    && usize::try_from(offset)
                                        .is_ok_and(|o| (entry_size - 0x40..entry_size).contains(&o))
                        }
                        _ => false,
                    })
            })
            .map(|&(c, _)| c)
            .collect(),
        "Menu::submenu",
    )?;
    if matches!(ix.isa, Isa::X86_64 { win64: true }) {
        let arity = super::stack_arity(ix, &ix.func(submenu)?);
        if arity != Some(5) {
            return Err(format!("Menu::submenu takes {arity:?} arguments, not 5"));
        }
    }

    let row_new = only(
        bodies
            .iter()
            .filter(|(c, _)| row_builders.contains(c))
            .filter_map(|(_, body)| {
                let at = body.iter().position(|s| loads(ix, s, LOG_OUT))?;
                let callee = body[at..].iter().find_map(|s| match s.op {
                    Op::Call(target) => Some(target),
                    _ => None,
                })?;
                let new = ix.func(callee).ok()?.steps();
                let fits = filled(&new, frame)
                    .is_some_and(|end| end <= entry_size && end > entry_size - 0x10);
                (fits && is_row(&new, separator.tag, heading.tag, frame)).then_some(callee)
            })
            .collect(),
        "Row::new",
    )?;

    Ok(SettingsMenu {
        builder,
        finish_call: steps[finish].at,
        menu_new,
        submenu,
        row_new,
        grow,
        entry_size,
        menu_size,
        separator: separator.tag,
        heading: heading.tag,
        title,
    })
}

/// An entry with no row, as the method appending it writes it.
#[derive(Clone, Copy, Debug)]
struct Plain {
    tag: u64,
    /// Where the title it was given goes; `None` for the separator.
    title: Option<usize>,
    grow: usize,
    size: usize,
}

/// `Menu::separator` or `Menu::heading`: a small tag and maybe the title are written to an entry on
/// the frame, which is copied whole to the `Vec`'s end, the `Vec` grown first when it is full.
///
/// ```text
/// mov rax, [rdx + 0x10]; mov [rbp - 0x40], rax   ; the title's last word (heading)
/// mov qword ptr [rbp - 0x58], tag
/// mov rdi, [rcx + 0x10]; cmp rdi, [rcx]; jne 1f; call grow_one
/// 1: imul rcx, rdi, SIZE; ..; lea rdx, [rbp - 0x58]; mov r8d, SIZE; call memcpy
/// ```
fn plain_entry(ix: &Index<'_>, body: &[Step], title: Reg, frame: [Reg; 2]) -> Option<Plain> {
    const SMALL: usize = 48;
    const LAST_TAG: u64 = 0x20;
    if body.len() > SMALL {
        return None;
    }
    let mut called = body.iter().filter_map(|s| match s.op {
        Op::Call(target) => Some(target),
        _ => None,
    });
    let grow = called.next()?;
    let size = grown_size(ix, grow)?;
    body.iter()
        .any(|s| matches!(s.op, Op::Imm { value, .. } if value == size as u64))
        .then_some(())?;
    // arm64 stores the tag from a register (`mov w8, #4; str x8, [sp]`).
    let (at, tag) = body.iter().enumerate().find_map(|(index, s)| match s.op {
        Op::Store {
            value,
            base,
            offset,
            size: 8,
        } if frame.contains(&base) => constant(&body[..index], value)
            .filter(|&tag| tag < LAST_TAG)
            .map(|tag| (offset, tag)),
        _ => None,
    })?;
    // The entry handed to the copy starts at the tag (`mov x1, sp` on arm64).
    body.iter()
        .any(|s| match s.op {
            Op::Offset { base, offset, .. } => frame.contains(&base) && offset == at,
            Op::Move { src, .. } => frame.contains(&src) && at == 0,
            _ => false,
        })
        .then_some(())?;
    let frame_regs = frame;
    let last = body.windows(2).find_map(|w| match (w[0].op, w[1].op) {
        (
            Op::Load {
                reg,
                base,
                offset: VEC_LEN,
                size: 8,
            },
            Op::Store {
                value: Value::Reg(stored),
                base: frame,
                offset,
                size: 8,
            },
        ) if base == title && stored == reg && frame_regs.contains(&frame) => Some(offset),
        _ => None,
    });
    let title = match last {
        Some(last) => Some(usize::try_from(last - VEC_LEN - at).ok()?),
        None => None,
    };
    Some(Plain {
        tag,
        title,
        grow,
        size,
    })
}

/// The entry size `RawVec<Entry>::grow_one` hands the shared grow, when `func` is one.
fn grown_size(ix: &Index<'_>, func: usize) -> Option<usize> {
    const SMALL: usize = 20;
    let steps = ix.func(func).ok()?.steps();
    if steps.len() > SMALL {
        return None;
    }
    let mut sizes = steps
        .iter()
        .filter_map(|s| match s.op {
            Op::Store {
                value: Value::Imm(value),
                ..
            }
            | Op::Imm { value, .. } => usize::try_from(value).ok().filter(|v| ENTRY.contains(v)),
            _ => None,
        })
        .collect::<Vec<_>>();
    sizes.dedup();
    match sizes.as_slice() {
        [size] => Some(*size),
        _ => None,
    }
}

/// How many bytes a constructor fills of what it returns: the end of its last store past the frame.
fn filled(body: &[Step], frame: [Reg; 2]) -> Option<usize> {
    body.iter()
        .filter_map(|s| match s.op {
            Op::Store {
                base, offset, size, ..
            } if !frame.contains(&base) => usize::try_from(offset + isize::from(size)).ok(),
            // arm64 stores its last words as a pair (`stp x0, x1, [x19, #0xc8]`).
            Op::StorePair {
                base, offset, size, ..
            } if !frame.contains(&base) => usize::try_from(offset + 2 * isize::from(size)).ok(),
            _ => None,
        })
        .max()
}

/// The constant `value` holds when stored after `before`: an immediate, the zero register, or a
/// register last set to one.
fn constant(before: &[Step], value: Value) -> Option<u64> {
    match value {
        Value::Imm(value) => Some(value),
        Value::Reg(reg) => match last_write(before, reg)?.op {
            Op::Imm { value, .. } => Some(value),
            _ => None,
        },
    }
}

/// Whether a constructor writes a first word that is no separator's or heading's, and moves its
/// label in (the last word of a `SharedString` read through a pointer and stored).
fn is_row(body: &[Step], separator: u64, heading: u64, frame: [Reg; 2]) -> bool {
    let tag = body.iter().enumerate().find_map(|(at, s)| match s.op {
        Op::Store {
            value,
            base,
            offset: 0,
            size: 8,
        } if !frame.contains(&base) => {
            // Canary 2.0.102222 keeps the word in a register, for the other fields of ones too.
            constant(&body[..at], value)
        }
        _ => None,
    });
    let label = body.windows(2).any(|w| {
        matches!((w[0].op, w[1].op), (
            Op::Load { reg, base, offset: VEC_LEN, size: 8 },
            Op::Store { value: Value::Reg(stored), base: out, size: 8, .. },
        ) if stored == reg && !frame.contains(&base) && !frame.contains(&out))
    });
    label && tag.is_some_and(|tag| tag != separator && tag != heading)
}

/// The last step of `body` that sets `reg`.
fn last_write(body: &[Step], reg: Reg) -> Option<&Step> {
    body.iter().rev().find(|s| s.writes & (1 << reg) != 0)
}

fn calls(body: &[Step], target: usize) -> bool {
    body.iter()
        .any(|s| matches!(s.op, Op::Call(t) if t == target))
}

/// Whether `step` loads the address of a copy of `text`.
fn loads(ix: &Index<'_>, step: &Step, text: &[u8]) -> bool {
    matches!(step.op, Op::Addr { target, .. } if ix.image.read(target, text.len()) == Some(text))
}

/// The functions loading `text`, whatever follows it in the pool.
fn loaders(ix: &Index<'_>, text: &[u8]) -> Vec<usize> {
    let mut found = ix
        .text(text)
        .into_iter()
        .flat_map(|hit| {
            ix.loaders(hit..hit + 1)
                .iter()
                .map(|f: &Func<'_>| f.start)
                .collect::<Vec<_>>()
        })
        .collect::<Vec<_>>();
    found.sort_unstable();
    found.dedup();
    found
}

fn one_of<'a, T: Copy + 'a>(found: impl Iterator<Item = &'a T>, what: &str) -> Found<T> {
    crate::one(what, &found.copied().collect::<Vec<_>>())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        image::{DataHits, Format, Image, Segment},
        index::Isa,
    };
    use std::borrow::Cow;

    const TEXT: usize = 0x10_0000;
    /// x86-64's stack and frame registers.
    const X86: [Reg; 2] = [4, 5];

    fn body(code: &[u8]) -> Vec<Step> {
        let image = Image {
            path: "mock.exe".into(),
            format: Format::Pe,
            build_id: None,
            segments: vec![Segment {
                addr: TEXT,
                bytes: Cow::Borrowed(code),
                executable: true,
                writable: false,
            }],
            eh_frame_hdr: None,
            arm_exidx: None,
            pdata: None,
            pointer_width: 8,
            function_starts: None,
            data_hits: DataHits::default(),
        };
        let isa = Isa::X86_64 { win64: true };
        crate::index::op::decode_head(&image, isa, TEXT, TEXT + code.len(), 100)
    }

    /// `mov rax,[rcx+10h]`, `mov [rsi+210h],rax`: the label moved in.
    const LABEL: [u8; 11] = [0x48, 0x8B, 0x41, 0x10, 0x48, 0x89, 0x86, 0x10, 0x02, 0, 0];

    #[test]
    fn a_row_s_first_word_is_written_from_a_constant_or_from_a_register_holding_one() {
        // `mov qword ptr [rsi],-1`
        let direct = [&[0x48, 0xC7, 0x06, 0xFF, 0xFF, 0xFF, 0xFF], &LABEL[..]].concat();
        assert!(is_row(&body(&direct), 4, 5, X86));
        assert!(
            !is_row(&body(&direct), u64::MAX, 5, X86),
            "a separator's word"
        );
        // Canary 2.0.102222: `mov r8,-1`, `mov [rsi],r8`
        let held = [
            &[0x49, 0xC7, 0xC0, 0xFF, 0xFF, 0xFF, 0xFF, 0x4C, 0x89, 0x06],
            &LABEL[..],
        ]
        .concat();
        assert!(is_row(&body(&held), 4, 5, X86));
        assert!(!is_row(&body(&held), 4, u64::MAX, X86), "a heading's word");
        // `mov r8,rdx` instead: any word.
        let unknown = [&[0x49, 0x89, 0xD0, 0x4C, 0x89, 0x06], &LABEL[..]].concat();
        assert!(!is_row(&body(&unknown), 4, 5, X86));
    }
}
