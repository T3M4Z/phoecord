//! The function that reads one text frame of the voice gateway, for VoicePing's `others`: which
//! user sends which audio stream (`SPEAKING`, op 5, names a user and their SSRC).
//!
//! The client's call code (`libdiscord`'s `voice` crate) turns each JSON frame the voice server
//! sends into a message with `decode(out, call, text, len, ..)`: its first call is
//! `serde_json::from_str(&value, text, len)`, then it looks up `op`, `d` and `seq`, and its trace
//! line is `voice gateway <-`. Only the text is read at its entry; nothing it does changes.
//!
//! Read on Windows Canary 2.0.102280 and Stable 2.0.102170. Windows x64 only: VoicePing reads the
//! voice engine's packets on Windows alone.

use crate::{
    Found,
    index::{Index, Isa, Op, Reg},
};

/// The trace line the decoder writes for each frame it reads.
pub const MARK: &[u8] = b"voice gateway <-";

/// `decode(out, call, text, len, ..)`, the entry of the voice gateway's text frame decoder.
pub fn text_decoder(ix: &Index<'_>) -> Found<usize> {
    let win64 = Isa::X86_64 { win64: true };
    if ix.isa != win64 {
        return Err("voice gateway: Windows x64 only".into());
    }
    let mut found: Vec<usize> = ix
        .literal(MARK)
        .iter()
        .filter(|f| passes_text_on(&f.head(40)))
        .map(|f| f.start)
        .collect();
    found.sort_unstable();
    found.dedup();
    match found[..] {
        [one] => Ok(one),
        _ => Err(format!(
            "voice gateway: {} functions trace `voice gateway <-` and hand their text on, not 1",
            found.len()
        )),
    }
}

/// Whether the first call gets the third and fourth arguments of the entry as its second and
/// third, untouched before: `from_str(out, text, len)`.
fn passes_text_on(steps: &[crate::index::Step]) -> bool {
    let win64 = Isa::X86_64 { win64: true };
    let (Some(text), Some(len), Some(to_text), Some(to_len)) =
        (win64.arg(2), win64.arg(3), win64.arg(1), win64.arg(2))
    else {
        return false;
    };
    let Some(at) = steps.iter().position(|s| matches!(s.op, Op::Call(_))) else {
        return false;
    };
    // What each register holds at the call: the entry's value of which register, if any.
    let mut holds: [Option<Reg>; 32] = std::array::from_fn(|r| Reg::try_from(r).ok());
    for s in &steps[..at] {
        match s.op {
            Op::Move { dst, src } => holds[usize::from(dst) % 32] = holds[usize::from(src) % 32],
            _ => {
                for (r, held) in holds.iter_mut().enumerate() {
                    if s.writes & (1 << r) != 0 {
                        *held = None;
                    }
                }
            }
        }
    }
    holds[usize::from(to_text) % 32] == Some(text) && holds[usize::from(to_len) % 32] == Some(len)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        image::Format,
        index::{
            op,
            test_image::{BASE, image},
        },
    };

    fn passes(code: &[u8]) -> bool {
        let mut code = code.to_vec();
        let end = code.len();
        code.resize(0x200, 0xc3);
        let img = image(Format::Pe, code);
        let isa = Isa::X86_64 { win64: true };
        passes_text_on(&op::decode(&img, isa, BASE, BASE + end))
    }

    /// `mov rdi, r9; mov r14, rdx; mov rbx, rcx; lea rsi, [rbp+50h]; mov rcx, rsi; mov rdx, r8;
    /// mov r8, r9; call +0x100`: the decoder's own opening.
    const OPENING: [u8; 26] = [
        0x4c, 0x89, 0xcf, // mov rdi, r9
        0x49, 0x89, 0xd6, // mov r14, rdx
        0x48, 0x89, 0xcb, // mov rbx, rcx
        0x48, 0x8d, 0x75, 0x50, // lea rsi, [rbp+50h]
        0x48, 0x89, 0xf1, // mov rcx, rsi
        0x4c, 0x89, 0xc2, // mov rdx, r8
        0x4d, 0x89, 0xc8, // mov r8, r9
        0xe8, 0x00, 0x01, 0x00, // call (the last byte below)
    ];

    #[test]
    fn the_text_and_its_length_are_handed_on() {
        let mut code = OPENING.to_vec();
        code.push(0x00);
        assert!(passes(&code));
    }

    #[test]
    fn a_length_written_over_first_is_not_the_text() {
        // `mov r8, r9` before `mov rdx, r8`: rdx then gets the length.
        let mut code = OPENING[..16].to_vec();
        code.extend([0x4d, 0x89, 0xc8, 0x4c, 0x89, 0xc2, 0xe8, 0, 1, 0, 0]);
        assert!(!passes(&code));
    }

    #[test]
    fn no_call_is_no_decoder() {
        assert!(!passes(&OPENING[..22]));
    }
}
