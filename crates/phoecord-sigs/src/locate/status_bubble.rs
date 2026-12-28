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

use super::image::reads_before_writing;
use crate::{
    Found,
    index::{Func, Index, Isa},
};

/// The component's type name, on the builds that have it.
const COMPONENT: &[u8] = b"discord_desktop_profile::nav::profile::status_bubble::Hosted";
/// The name of the node around the box, which one function loads.
const NODE_NAME: &[u8] = b"status-bubble-{}";
/// The style the box gives its text, itself or through a setter of its own.
const BREAK_WORD: &[u8] = b"word-break:break-word;";

/// `fn(&mut props, cx) -> node`, the bubble's box with its circles: the one callee of the function
/// loading [`NODE_NAME`] that sets [`BREAK_WORD`]. Read on x86-64 only, where it is hooked.
///
/// The hook passes two arguments on, so a build where the function reads another one is a miss.
pub fn status_bubble_box(ix: &Index<'_>) -> Found<usize> {
    if !matches!(ix.isa, Isa::X86_64 { .. }) {
        return Err("the status bubble's box is read on x86-64 only".to_owned());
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
        _ => 6,
    };
    let steps = func.steps();
    let reads = |index: usize| {
        ix.isa
            .arg(index)
            .is_some_and(|reg| reads_before_writing(ix.isa, Some(ix.image), &steps, reg))
    };
    match (0..registers).filter(|&i| reads(i)).collect::<Vec<_>>()[..] {
        [0, 1] => Ok(()),
        ref read => Err(format!("the status bubble's box reads arguments {read:?}")),
    }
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
}
