//! What LoadingQuotes hooks (P.78): the function that gives the connecting screen its tip. Read on
//! Stable 2.0.101652 (Windows x64, probe v29), and on Linux x86-64 from 2.0.101989 to 2.0.102198,
//! where the code is the same with System V's argument registers.
//!
//! While the client connects it draws "Did you know" with one of its tips under it. The function
//! that builds that text is the one loading `LOADING_DID_YOU_KNOW`; for the tip it calls
//! `pick(out, index)`, the one function loading the tips' keys, which has no other caller. Then it
//! calls the function that draws what `pick` wrote.
//!
//! `out` is a [`TIP_SIZE`]-byte enum: a tag, [`PLAIN`] or [`KEYBINDS`], then at [`TEXT_AT`] the
//! text, a `SharedString`. Each of these is checked in the client's code, since the hook writes
//! `out` itself: `pick` stores the tag at 0 and the last word of the text at `+0x18`, and the
//! drawing function compares the tag with [`KEYBINDS`] and drops a text only when its own tag is
//! [`ARC`] or more, so a `'static` one is left alone.

use crate::{
    Found,
    arm64::Insn,
    index::{Index, Native, Op, Reg, Step},
};

/// The key of the line above the tip.
const DID_YOU_KNOW: &[u8] = b"LOADING_DID_YOU_KNOW";
/// The key of one of the tips.
const A_TIP: &[u8] = b"ACCESSIBILITY_LOADING_TIP_13";

/// The tag of a tip with key bindings in it.
pub const KEYBINDS: u64 = 1;
/// The tag of a tip that is only a text.
pub const PLAIN: u64 = 0;
/// Where the text is, after the tag.
pub const TEXT_AT: usize = 8;
/// The size of what `pick` writes.
pub const TIP_SIZE: usize = 0x20;
/// The first tag byte of a `SharedString` that owns memory.
const ARC: u64 = 0x19;

/// How far into `pick` its arguments are saved and the index is compared.
const HEAD: usize = 24;
/// More tips than this is not a count of tips.
const TIPS_MAX: u64 = 1000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct LoadingTip {
    /// `pick(out: *mut Tip, index) -> out`.
    pub pick: usize,
    /// How many tips the client has; a larger index gives one more, about its polls.
    pub count: usize,
}

/// Locates [`LoadingTip`].
pub fn loading_tip(ix: &Index<'_>) -> Found<LoadingTip> {
    let isa = ix.isa;
    let screen = ix.literal(DID_YOU_KNOW).one("connecting screen's text")?;
    let pick = ix.literal(A_TIP).one("connecting screen's tips")?;
    let callers = pick.callers();
    if !callers.iter().all(|f| f.start == screen.start) {
        return Err(format!(
            "the tips {:#x} are asked for outside the connecting screen {:#x}",
            pick.start, screen.start
        ));
    }
    let draw = after(&screen.calls(), pick.start).ok_or_else(|| {
        format!(
            "the connecting screen {:#x} does not ask {:#x} for one tip and draw it",
            screen.start, pick.start
        )
    })?;
    // `out` is the slot `pick` returns through: `x8` on arm64, the first argument elsewhere.
    let (out, index) = isa
        .slot()
        .zip(isa.slot_arg(0))
        .ok_or("no argument registers")?;
    let tip = isa.arg(0).ok_or("no argument registers")?;
    let count = tips(&pick.steps(), out, index)
        .ok_or_else(|| format!("the tips {:#x} are not written as expected", pick.start))?;
    if !draws(&ix.func(draw)?.steps(), tip) {
        return Err(format!("{draw:#x} does not draw a tip as expected"));
    }
    crate::locate::entry_hookable(ix, pick.start)?;
    super::floats::no_floats(ix, pick.start)?;
    Ok(LoadingTip {
        pick: pick.start,
        count,
    })
}

/// The callee after the only call of `callee`.
fn after(calls: &[usize], callee: usize) -> Option<usize> {
    let mut at = calls.iter().enumerate().filter(|&(_, &c)| c == callee);
    let (first, _) = at.next()?;
    if at.next().is_some() {
        return None;
    }
    calls.get(first + 1).copied()
}

/// How many tips the function with `steps` knows, when it writes a tip through its argument `out`:
/// it compares `index` with the last one, and stores a tag and the text's last word.
fn tips(steps: &[Step], out: Reg, index: Reg) -> Option<usize> {
    let head = &steps[..steps.len().min(HEAD)];
    let last = head.iter().find_map(|s| match s.op {
        Op::Cmp { reg, value } if reg == index && value < TIPS_MAX => Some(value),
        _ => None,
    })?;
    let kept = head.iter().find_map(|s| match s.op {
        Op::Move { dst, src } if src == out => Some(dst),
        _ => None,
    })?;
    let words = |at: usize| {
        steps.iter().any(|s| {
            matches!(s.op, Op::Store { base, offset, size: 8, .. }
                if base == kept && usize::try_from(offset) == Ok(at))
        })
    };
    let past = steps.iter().any(|s| {
        matches!(s.op, Op::Store { base, offset, .. }
            if base == kept && usize::try_from(offset).is_ok_and(|at| at >= TIP_SIZE))
    });
    (words(0) && words(TIP_SIZE - 8) && !past).then_some(last as usize + 1)
}

/// Whether the function with `steps` tells a tip with key bindings from a plain one by the tag its
/// argument `tip` points at, and drops a text only when it owns memory.
fn draws(steps: &[Step], tip: Reg) -> bool {
    let head = &steps[..steps.len().min(HEAD)];
    let tag = (0..head.len()).any(|at| {
        compared(head, at)
            .is_some_and(|(base, offset, _, value)| base == tip && offset == 0 && value == KEYBINDS)
            || tests_plain(head, at, tip)
    });
    let drops = (0..steps.len())
        .any(|at| compared(steps, at).is_some_and(|(_, _, size, value)| size == 1 && value == ARC));
    tag && drops
}

/// Whether step `at` is arm64's `cbz`/`cbnz` of the tag just loaded from `tip`: a test for
/// [`PLAIN`], which tells the two tags apart as well (Stable 2.0.102170).
fn tests_plain(steps: &[Step], at: usize, tip: Reg) -> bool {
    let Native::Arm64(Insn::Cbz { rt, .. }) = steps[at].native else {
        return false;
    };
    steps[at.saturating_sub(2)..at].iter().rev().any(|prev| {
        matches!(prev.op, Op::Load { reg, base, offset: 0, size: 8 } if reg == rt && base == tip)
    })
}

/// The memory step `at` compares with a constant, as `(base, offset, size, value)`: x86's
/// `cmp [base + offset], value`, or arm64's load followed by a `cmp` of what it loaded.
fn compared(steps: &[Step], at: usize) -> Option<(Reg, isize, u8, u64)> {
    match steps[at].op {
        Op::CmpMem {
            base,
            offset,
            size,
            value,
        } => Some((base, offset, size, value)),
        Op::Cmp { reg, value } => steps[at.saturating_sub(2)..at]
            .iter()
            .rev()
            .find_map(|prev| match prev.op {
                Op::Load {
                    reg: into,
                    base,
                    offset,
                    size,
                } if into == reg => Some((base, offset, size, value)),
                _ => None,
            }),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::image::{DataHits, Format, Image, Segment};
    use crate::index::{
        Isa,
        test_image::{BASE, arm64},
    };
    use std::borrow::Cow;

    const TEXT: usize = 0x10_0000;
    /// `mov rsi, rcx`, `cmp rdx, 39h`: how `pick` opens on 2.0.101652.
    const OPENS: &[u8] = &[0x48, 0x89, 0xCE, 0x48, 0x83, 0xFA, 0x39];
    /// `mov [rsi+18h], rax`, `movups [rsi+8], xmm0`, `mov [rsi], rbx`: how it ends.
    const WRITES: &[u8] = &[
        0x48, 0x89, 0x46, 0x18, 0x0F, 0x11, 0x46, 0x08, 0x48, 0x89, 0x1E,
    ];
    /// `cmp dword ptr [rcx], 1`, `cmp byte ptr [rbp-50h], 19h`: what the drawing function checks.
    const DRAWS: &[u8] = &[0x83, 0x39, 0x01, 0x80, 0x7D, 0xB0, 0x19];

    const WIN64: Isa = Isa::X86_64 { win64: true };
    const SYSV: Isa = Isa::X86_64 { win64: false };

    fn steps(code: &[&[u8]]) -> Vec<Step> {
        let code = code.concat();
        let end = TEXT + code.len();
        let image = Image {
            path: "mock.exe".into(),
            format: Format::Pe,
            build_id: None,
            segments: vec![Segment {
                addr: TEXT,
                bytes: Cow::Owned(code),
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
        crate::index::op::decode_head(&image, WIN64, TEXT, end, 100)
    }

    fn args() -> (Reg, Reg) {
        args_of(WIN64)
    }

    fn args_of(isa: Isa) -> (Reg, Reg) {
        (isa.arg(0).unwrap(), isa.arg(1).unwrap())
    }

    #[test]
    fn the_tips_are_counted_where_the_index_is_compared() {
        let (out, index) = args();
        assert_eq!(tips(&steps(&[OPENS, WRITES]), out, index), Some(58));
    }

    #[test]
    fn linux_hands_the_tip_and_the_index_in_other_registers() {
        // `mov rbx, rdi`, `cmp rsi, 39h`; `mov [rbx+18h], r14`, `mov [rbx], rax`: 2.0.102170.
        let opens: &[u8] = &[0x48, 0x89, 0xFB, 0x48, 0x83, 0xFE, 0x39];
        let writes: &[u8] = &[0x4C, 0x89, 0x73, 0x18, 0x48, 0x89, 0x03];
        let (out, index) = args_of(SYSV);
        assert_eq!(tips(&steps(&[opens, writes]), out, index), Some(58));
        // Windows' registers are no arguments there.
        assert_eq!(tips(&steps(&[OPENS, WRITES]), out, index), None);
        // `cmp dword ptr [rdi], 1`, `cmp byte ptr [rsp+8], 19h`.
        let draw: &[u8] = &[0x83, 0x3F, 0x01, 0x80, 0x7C, 0x24, 0x08, 0x19];
        assert!(draws(&steps(&[draw]), out));
        assert!(!draws(&steps(&[DRAWS]), out));
    }

    #[test]
    fn a_tip_of_another_shape_is_refused() {
        let (out, index) = args();
        assert_eq!(tips(&steps(&[OPENS]), out, index), None, "nothing written");
        assert_eq!(tips(&steps(&[WRITES]), out, index), None, "no index");
        // `mov [rsi+20h], rax`: a longer tip than the hook would write.
        let longer: &[u8] = &[0x48, 0x89, 0x46, 0x20];
        assert_eq!(tips(&steps(&[OPENS, WRITES, longer]), out, index), None);
    }

    #[test]
    fn the_drawing_function_checks_both_tags() {
        let (tip, _) = args();
        assert!(draws(&steps(&[DRAWS]), tip));
        assert!(!draws(&steps(&[&DRAWS[..3]]), tip));
        assert!(!draws(&steps(&[&DRAWS[3..]]), tip));
    }

    #[test]
    fn the_drawing_function_follows_the_one_question_for_a_tip() {
        assert_eq!(after(&[1, 7, 2, 3], 7), Some(2));
        assert_eq!(after(&[1, 7], 7), None);
        assert_eq!(after(&[7, 2, 7, 3], 7), None);
    }

    #[test]
    fn arm64_writes_the_tip_through_x8_and_tests_the_tag_for_zero() {
        // `mov x19, x8`, `cmp x0, #0x39`, `str x8, [x19, #0x18]`, `str xzr, [x19]`: Stable
        // 2.0.102170's `pick`.
        let pick = [0xAA08_03F3, 0xF100_E41F, 0xF900_0E68, 0xF900_027F];
        let (out, index) = (
            Isa::Aarch64.slot().unwrap(),
            Isa::Aarch64.slot_arg(0).unwrap(),
        );
        let steps = arm64(&pick, |ix| ix.func(BASE).map(|f| f.steps()).unwrap());
        assert_eq!(tips(&steps, out, index), Some(58));
        // `ldr x8, [x0]`, `cbz x8, +8`, `ldrb w8, [sp, #0x10]`, `cmp w8, #0x19`: its drawing.
        let draw = [0xF940_0008, 0xB400_0048, 0x3940_43E8, 0x7100_651F];
        let steps = arm64(&draw, |ix| ix.func(BASE).map(|f| f.steps()).unwrap());
        assert!(draws(&steps, 0));
        assert!(!draws(&steps[2..], 0), "no tag test");
    }
}
