//! The box of a custom status's thought bubble, where the bubble is no component of its own
//! (Canary 2.0.102250 and later).
//!
//! Up to 2.0.102247 the bubble in a profile is the component `status_bubble::Hosted`, whose render
//! closures RadialStatus hooks ([`crate::table::elements::status_bubble_closures`]). Later builds
//! make it with plain functions out of UI nodes:
//!
//! - one takes eight arguments, names the bubble's node `status-bubble-{}` and puts the bubble's
//!   box in it;
//! - the box is made by a function of two arguments, `(&mut props, cx) -> node`: the bubble's
//!   colours and text, and the small circles, which are children placed outside of the box. It is
//!   the function the component's render called before, and it is the one found here.
//!
//! The hook gives the node the box is made of a clip, through the client's `style_mut` for nodes.
//! x86-64 reads that one off the message header ([`super::header::node_style`]); [`node_style`]
//! reads it on arm64 off the box itself, with where the style lies in what it returns.

use super::{gpui_layout::StyleOffsets, image::reads_before_writing};
use crate::{
    Found,
    arm64::Insn,
    index::{Func, Index, Isa, Native, Op, Reg, Step, flow},
};

/// The component's type name, on the builds that have it.
const COMPONENT: &[u8] = b"discord_desktop_profile::nav::profile::status_bubble::Hosted";
/// The name of the node around the box, which one function loads.
const NODE_NAME: &[u8] = b"status-bubble-{}";
/// The style the box gives its text, itself or through a setter of its own.
const BREAK_WORD: &[u8] = b"word-break:break-word;";

/// `fn(&mut props, cx) -> node`, the bubble's box with its circles: the one callee of the function
/// loading [`NODE_NAME`] that sets [`BREAK_WORD`]. On arm64 the two arguments are `x0` and `x1`
/// and the node comes back in `x0`, as the hook's `extern "C"` signature has it: no `x8` for a
/// return slot, which would shift them.
///
/// The hook passes two arguments on, so a build where the function reads another one is a miss.
pub fn status_bubble_box(ix: &Index<'_>) -> Found<usize> {
    if !matches!(ix.isa, Isa::X86_64 { .. } | Isa::Aarch64) {
        return Err("the status bubble's box is read on x86-64 and arm64 only".to_owned());
    }
    if !ix.text(COMPONENT).is_empty() {
        return Err("the status bubble is a component on this build".to_owned());
    }
    let around = ix.literal(NODE_NAME).one("the status bubble's node")?;
    let breaking = ix.literal(BREAK_WORD);
    let breaking = breaking.iter().map(|func| func.start).collect::<Vec<_>>();
    let mut callees = around.calls();
    callees.sort_unstable();
    callees.dedup();
    let boxes = callees
        .into_iter()
        .filter(|callee| {
            breaking.contains(callee)
                || ix
                    .func(*callee)
                    .is_ok_and(|func| func.calls().iter().any(|to| breaking.contains(to)))
        })
        .collect::<Vec<_>>();
    let [found] = boxes[..] else {
        return Err(format!("status bubble boxes: {boxes:x?}"));
    };
    takes_two(ix, &ix.func(found)?)?;
    super::entry_hookable(ix, found)?;
    Ok(found)
}

/// Fails unless `func` reads its first two arguments and no other, in a register or on the stack.
fn takes_two(ix: &Index<'_>, func: &Func<'_>) -> Found<()> {
    if let Some(n) = super::places(ix, func) {
        return Err(format!("the status bubble's box takes {n} arguments"));
    }
    let registers = match ix.isa {
        Isa::X86_64 { win64: true } => 4,
        Isa::Aarch64 => 8,
        _ => 6,
    };
    let steps = func.steps();
    let given = |reg: Reg| {
        reads_before_writing(ix.isa, Some(ix.image), &steps, reg)
            || (ix.isa == Isa::Aarch64 && undecoded_read(&steps, reg))
    };
    if ix.isa == Isa::Aarch64 && ix.isa.slot().is_some_and(given) {
        return Err("the status bubble's box returns through a slot".to_owned());
    }
    let reads = |index: usize| ix.isa.arg(index).is_some_and(given);
    match (0..registers).filter(|&i| reads(i)).collect::<Vec<_>>()[..] {
        [0, 1] => Ok(()),
        ref read => Err(format!("the status bubble's box reads arguments {read:?}")),
    }
}

/// Whether an instruction that arm64's decoding leaves as [`Insn::Other`] has `reg` in a field
/// that names a register it reads, before anything writes `reg` or a call is made. A field that
/// stands for something else in that instruction counts too: a read too many is a miss, a read
/// overlooked would be a wrong hook.
fn undecoded_read(steps: &[Step], reg: Reg) -> bool {
    for step in steps {
        if let Native::Arm64(Insn::Other(word)) = step.native {
            let field = |at: u32| ((word >> at) & 0x1F) as Reg == reg;
            // `rn`, but of `adrp`'s kin; `rm` of a data processing instruction on registers.
            if field(5) || (word >> 25 & 7 == 5 && field(16)) {
                return true;
            }
        }
        if step.writes & 1 << reg != 0 || flow::calls(step) {
            return false;
        }
    }
    false
}

/// What a node's boxes begin with: the two counts of an `Rc`.
const COUNTS: isize = 0x10;

/// How the setters of a node get at its style on arm64: `inner(&mut node)`, the node's own fields
/// (a copy made first where another handle has them too); in them, `field` bytes on, the box of
/// the style, `Option<Rc<StyleRefinement>>`; and `own(&mut that)`, which gives the node a box of
/// its own when it has none or shares it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Reach {
    inner: usize,
    field: isize,
    own: usize,
}

/// `style_mut(&mut node) -> *mut StyleRefinement` on arm64: `x0` is the address of the node's
/// handle and `x0` comes back as the style, which only this node holds then. The style is copied
/// on write: `style_mut` makes the copy, so whoever writes through it changes no other node.
///
/// It is read off the box at `func` ([`status_bubble_box`]). Its setters have `style_mut` inlined,
/// `inner`, the box's load and `own`, and agree on the three ([`Reach`]). `own` copies
/// [`StyleOffsets::bytes`] bytes, a whole `StyleRefinement` of GPUI's, past the `Rc`'s two counts.
/// `style_mut` is the function that calls the two and returns the box's address past the counts;
/// the client has one copy of it per crate, all the same code, of which the first is taken.
///
/// That the node's style is laid out as a `Div`'s is seen from the client itself: one of the
/// functions that call `own` stores a byte each at [`StyleOffsets::overflow_x`] and
/// [`StyleOffsets::overflow_y`] of it, `overflow: hidden`. With no such setter it is a miss.
pub fn node_style(ix: &Index<'_>, func: usize, style: &StyleOffsets) -> Found<usize> {
    node_style_of(ix, func, style.bytes, [style.overflow_x, style.overflow_y])
}

/// [`node_style`] for a style of `bytes` bytes with its two overflows at `overflow`.
fn node_style_of(ix: &Index<'_>, func: usize, bytes: usize, overflow: [usize; 2]) -> Found<usize> {
    if ix.isa != Isa::Aarch64 {
        return Err("read on arm64 only: `node style` is this function elsewhere".to_owned());
    }
    let mut reached = ix
        .func(func)?
        .calls()
        .into_iter()
        .filter_map(|setter| reach(ix, &ix.func(setter).ok()?.steps(), bytes))
        .collect::<Vec<_>>();
    reached.sort_unstable_by_key(|r| (r.inner, r.field, r.own));
    reached.dedup();
    let [reach] = reached[..] else {
        return Err(format!("ways to a node's style: {reached:x?}"));
    };
    let mut callers = ix
        .call_sites(reach.own)
        .into_iter()
        .filter_map(|site| ix.function(site))
        .collect::<Vec<_>>();
    callers.dedup_by_key(|caller| caller.start);
    if !callers
        .iter()
        .any(|caller| writes_overflow(caller, overflow))
    {
        return Err("no setter writes a node's overflow where GPUI's style has it".to_owned());
    }
    let copies = callers
        .iter()
        .filter_map(|caller| Some((caller.start, style_mut(ix, caller, reach, bytes)?)))
        .collect::<Vec<_>>();
    match copies.first() {
        None => Err("node style_mut matched 0 times".to_owned()),
        Some((first, code)) if copies.iter().all(|(_, other)| other == code) => Ok(*first),
        Some(_) => Err(format!("{} different node style_mut", copies.len())),
    }
}

/// The way to the style that `steps` open with: a call of `inner`; `ldr box, [fields, #field]!`,
/// from what it returned; a call of `own`, which copies `bytes` bytes.
fn reach(ix: &Index<'_>, steps: &[Step], bytes: usize) -> Option<Reach> {
    /// How far the box's load is from `inner`, and `own` from that.
    const LOAD: usize = 3;
    const NEAR: usize = 10;
    let at = steps.iter().position(flow::calls)?;
    let Op::Call(inner) = steps[at].op else {
        return None;
    };
    let mut fields = ix.isa.ret();
    let mut field = None;
    let mut rest = steps[at + 1..].iter();
    for step in rest.by_ref().take(LOAD) {
        match (step.op, step.native) {
            (Op::Move { dst, src }, _) if src == fields => fields = dst,
            (_, Native::Arm64(Insn::Writeback { rn, imm, load, .. })) if rn == fields && load => {
                field = Some(imm);
                break;
            }
            _ => return None,
        }
    }
    let field = field.filter(|&field| field > 0)?;
    let Op::Call(own) = rest.take(NEAR).find(|step| flow::calls(step))?.op else {
        return None;
    };
    copies_style(ix, own, bytes).then_some(Reach { inner, field, own })
}

/// Whether the function at `own` hands a call `bytes` as its third argument, the length of a copy.
fn copies_style(ix: &Index<'_>, own: usize, bytes: usize) -> bool {
    let Some(len) = ix.isa.arg(2) else {
        return false;
    };
    ix.func(own).is_ok_and(|own| {
        own.steps().windows(2).any(|two| {
            matches!(two[0].op, Op::Imm { reg, value } if reg == len && value == bytes as u64)
                && matches!(two[1].op, Op::Call(_))
        })
    })
}

/// Whether `func` stores a byte at each of the two overflows of a style behind its counts.
fn writes_overflow(func: &Func<'_>, overflow: [usize; 2]) -> bool {
    let steps = func.steps();
    let stored = |at: usize| {
        isize::try_from(at).is_ok_and(|at| {
            steps.iter().any(|step| {
                matches!(step.op, Op::Store { offset, size: 1, .. } if offset == at + COUNTS)
            })
        })
    };
    overflow.into_iter().all(stored)
}

/// The code of `func` up to its `ret` when it is a node's `style_mut`: it hands its argument on to
/// `inner` untouched, calls `own` and nothing else, stores nothing outside its frame and returns
/// the box's address past the counts.
fn style_mut(ix: &Index<'_>, func: &Func<'_>, by: Reach, bytes: usize) -> Option<Vec<Op>> {
    /// The longest `style_mut` (156 bytes on Canary 2.0.102263).
    const LONGEST: usize = 0xC0;
    if func.size() > LONGEST {
        return None;
    }
    let steps = func.steps();
    let ret = steps.iter().position(|step| step.op == Op::Ret)?;
    let body = &steps[..ret];
    if reach(ix, body, bytes) != Some(by) {
        return None;
    }
    let calls = body.iter().filter(|step| flow::calls(step)).count();
    let before = body.iter().take_while(|step| !flow::calls(step));
    let handed_on = before.clone().all(|step| step.writes & 1 == 0);
    let mut stored = body.iter().filter_map(|step| match step.op {
        Op::Store { base, .. } | Op::StorePair { base, .. } => Some(base),
        _ => None,
    });
    // The last word on `x0` before the `ret`.
    let returned = body.iter().rev().find(|step| step.writes & 1 != 0)?;
    let past_counts = matches!(returned.op, Op::Offset { offset: COUNTS, .. });
    if calls != 2 || !handed_on || !stored.all(|base| base == ix.isa.sp()) || !past_counts {
        return None;
    }
    let start = func.start;
    Some(
        body.iter()
            .map(|step| match step.op {
                Op::Branch(to) => Op::Branch(to.wrapping_sub(start)),
                Op::Jump(to) => Op::Jump(to.wrapping_sub(start)),
                op => op,
            })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        image::{Format, Segment, test_eh_frame},
        index::test_image::{BASE, image},
    };

    const EH: usize = BASE + 0x1000;
    const TEXT: usize = BASE + 0x2000;
    /// The texts, 40h bytes apart.
    const NAME: usize = TEXT;
    const BREAK: usize = TEXT + 0x40;
    const TYPE: usize = TEXT + 0x80;

    /// mov rbx, rdx; mov r15, rcx: what the box opens with.
    const TWO: &[u8] = &[0x48, 0x89, 0xd3, 0x49, 0x89, 0xcf];
    /// The same, then mov rsi, r8.
    const THREE: &[u8] = &[0x48, 0x89, 0xd3, 0x49, 0x89, 0xcf, 0x4c, 0x89, 0xc6];
    /// The same two, then mov rsi, [rsp + 28h], the fifth argument on Win64.
    const FIFTH: &[u8] = &[
        0x48, 0x89, 0xd3, 0x49, 0x89, 0xcf, 0x48, 0x8b, 0x74, 0x24, 0x28,
    ];

    /// A made-up function: its first bytes, the texts it loads and the functions it calls.
    type Made = (&'static [u8], &'static [usize], &'static [usize]);

    /// The box found in a program of `funcs`, 40h bytes apart, as the number of its function.
    fn found(funcs: &[Made], component: bool) -> Found<usize> {
        let rel = |from: usize, to: usize| {
            i32::try_from(to as isize - from as isize)
                .unwrap()
                .to_le_bytes()
        };
        let mut code = vec![0xcc; funcs.len() * 0x40];
        let mut ranges = Vec::new();
        for (n, (head, texts, calls)) in funcs.iter().enumerate() {
            let start = n * 0x40;
            let mut body = head.to_vec();
            for text in *texts {
                body.extend([0x48, 0x8d, 0x05]); // lea rax, [rip + text]
                body.extend(rel(BASE + start + body.len() + 4, *text));
            }
            for callee in *calls {
                body.push(0xe8); // call
                body.extend(rel(BASE + start + body.len() + 4, BASE + callee * 0x40));
            }
            body.push(0xc3); // ret
            code[start..start + body.len()].copy_from_slice(&body);
            ranges.push((BASE + start, BASE + start + body.len(), None));
        }
        let mut texts = vec![0u8; 0x100];
        for (at, text) in [
            (NAME, NODE_NAME),
            (BREAK, BREAK_WORD),
            (TYPE, if component { COMPONENT } else { b"other" }),
        ] {
            texts[at - TEXT..at - TEXT + text.len()].copy_from_slice(text);
        }
        let mut img = image(Format::Elf, code);
        for (addr, bytes) in [(EH, test_eh_frame(EH, &ranges)), (TEXT, texts)] {
            img.segments.push(Segment {
                addr,
                bytes: bytes.into(),
                executable: false,
                writable: false,
            });
        }
        img.eh_frame_hdr = Some(EH);
        let ix = Index::new(&img, Isa::X86_64 { win64: true });
        status_bubble_box(&ix).map(|at| (at - BASE) / 0x40)
    }

    /// The function naming the node, which calls 1 and 2; 1 is another callee; 2 the box, whose
    /// setter 3 loads the style; 4 another function with that style, which nothing here calls.
    fn program(head: &'static [u8]) -> Vec<Made> {
        vec![
            (TWO, &[NAME], &[1, 2]),
            (TWO, &[], &[]),
            (head, &[], &[1, 3]),
            (&[], &[BREAK], &[]),
            (&[], &[BREAK], &[]),
        ]
    }

    #[test]
    fn the_box_is_the_callee_that_breaks_words() {
        assert_eq!(found(&program(TWO), false), Ok(2));
        // The style loaded by the box itself.
        let mut inlined = program(TWO);
        inlined[2] = (TWO, &[BREAK], &[1]);
        assert_eq!(found(&inlined, false), Ok(2));
    }

    #[test]
    fn a_box_that_reads_a_third_argument_is_a_miss() {
        assert!(found(&program(THREE), false).is_err());
        assert!(found(&program(FIFTH), false).is_err());
        // One that reads neither is no box.
        assert!(found(&program(&[]), false).is_err());
    }

    #[test]
    fn no_box_or_two_are_a_miss() {
        let mut none = program(TWO);
        none[2] = (TWO, &[], &[1]);
        assert!(found(&none, false).is_err());
        let mut two = program(TWO);
        two[1] = (TWO, &[BREAK], &[]);
        assert!(found(&two, false).is_err());
        let mut names = program(TWO);
        names[4] = (TWO, &[NAME], &[2]);
        assert!(found(&names, false).is_err());
    }

    #[test]
    fn a_build_with_the_component_has_no_box_to_hook() {
        let why = found(&program(TWO), true).unwrap_err();
        assert!(why.contains("component"), "{why}");
    }

    /// An arm64 program of functions 20h words apart, each of its words.
    fn arm64_at<T>(funcs: &[Vec<u32>], read: impl Fn(&Index<'_>) -> T) -> T {
        let mut words = Vec::new();
        for func in funcs {
            words.extend(func);
            words.resize(words.len().next_multiple_of(0x20), 0xD503_201F);
        }
        let starts = (0..funcs.len()).map(|n| n * 0x20).collect::<Vec<_>>();
        crate::index::test_image::arm64_functions(&words, &starts, read)
    }

    /// `bl` from word `at` of function `from` to function `to`.
    fn bl(from: usize, at: usize, to: usize) -> u32 {
        let by = (to * 0x20) as i32 - (from * 0x20 + at) as i32;
        0x9400_0000 | (by as u32 & 0x03FF_FFFF)
    }

    /// Function `n`: the node's own fields by `inner`, the style's box `field` bytes on, a copy of
    /// it by `own`, then `end`.
    fn setter(n: usize, field: u32, own: usize, end: &[u32]) -> Vec<u32> {
        let mut words = vec![
            0xA9BF_7BFD,               // stp x29, x30, [sp, #-0x10]!
            bl(n, 1, 1),               // bl inner
            0xF840_0C08 | field << 12, // ldr x8, [x0, #field]!
            bl(n, 3, own),             // bl own
        ];
        words.extend(end);
        words
    }

    const RET: u32 = 0xD65F_03C0;

    /// What is found with `mutable` as function 4, the client's `style_mut`, and `hides` as
    /// function 5, its setter of the overflow.
    fn styled(mutable: Vec<u32>, hides: &[u32]) -> Found<usize> {
        let funcs = [
            vec![bl(0, 0, 3), RET],                  // the box, which calls one setter
            vec![RET],                               // inner
            vec![0xD280_5002, bl(2, 1, 1), RET],     // own: mov x2, #0x280; bl
            setter(3, 0x68, 2, &[0x3903_7500, RET]), // strb w0, [x8, #0xdd]
            mutable,
            setter(5, 0x68, 2, hides),
        ];
        arm64_at(&funcs, |ix| {
            node_style_of(ix, BASE, 0x280, [0x270, 0x271]).map(|at| (at - BASE) / 0x80)
        })
    }

    /// strb w9, [x8, #0x280]; strb w9, [x8, #0x281]; ret
    const HIDES: &[u32] = &[0x390A_0109, 0x390A_0509, RET];
    /// add x0, x8, #0x10; ldp x29, x30, [sp], #0x10; ret
    const RETURNS: &[u32] = &[0x9100_4100, 0xA8C1_7BFD, RET];

    #[test]
    fn a_mac_node_gives_its_style_through_its_own_copy() {
        assert_eq!(styled(setter(4, 0x68, 2, RETURNS), HIDES), Ok(4));
    }

    #[test]
    fn a_node_style_with_the_overflow_elsewhere_is_a_miss() {
        // strb w9, [x8, #0x290], [x8, #0x291]
        let other = [0x390A_4109, 0x390A_4509, RET];
        assert!(styled(setter(4, 0x68, 2, RETURNS), &other).is_err());
    }

    #[test]
    fn a_function_that_is_no_style_mut_is_a_miss() {
        // Another field's box, one without its counts skipped, one that writes the style.
        assert!(styled(setter(4, 0x70, 2, RETURNS), HIDES).is_err());
        assert!(styled(setter(4, 0x68, 2, &[0x9100_2100, 0xA8C1_7BFD, RET]), HIDES).is_err());
        let writes = [&[0x3903_7500], RETURNS].concat();
        assert!(styled(setter(4, 0x68, 2, &writes), HIDES).is_err());
    }

    #[test]
    fn a_mac_box_takes_two_arguments_and_no_slot() {
        let two = |words: &[u32]| {
            crate::index::test_image::arm64(words, |ix| takes_two(ix, &ix.func(BASE)?))
        };
        // mov x19, x1; mov x20, x0
        let head = [0xAA01_03F3, 0xAA00_03F4];
        assert!(two(&[head[0], head[1], RET]).is_ok());
        // mov x21, x2; mov x21, x8; mov v8.8b, v0.8b aside: str x2, [sp, #8]
        for more in [0xAA02_03F5, 0xAA08_03F5, 0xF900_07E2] {
            assert!(two(&[head[0], head[1], more, RET]).is_err(), "{more:x}");
        }
    }
}
