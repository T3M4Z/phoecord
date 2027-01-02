//! Signature-table names of the list orders (PinDMs, BetterFolders; 2.3.19), found structurally
//! (see [`super`]).
//!
//! `dm_list_ids` is `(state, cx) -> &[u64]`, the DM list's channel ids: it reads two words of the
//! list's state (the selectors model's id and generation), looks the model up through
//! `&cx + 0x28`, checks its type and answers the ids of its `Arc` (`+0x18`/`+0x20`), or `(8, 0)`
//! when there is none. The DM list's row (`dm-item`) is among its callers. On 0.1.0.2498 the value
//! equals the AOB table's; 2.0.x has the same function, the words at `+0xaf0`/`+0xaf4`.
//!
//! `dm_list_sync` is the DM list section's sync step, `(out, section, at, visible, force, window,
//! cx)`: it compares the list's layout key and, when `force` (a byte, the fifth argument) is set
//! or the key changed, calls the section's sync, which reads the ids (three calls of
//! `dm_list_ids`) and, only when forced, hands the virtual list its new rows. It is the sync's
//! only caller; the sections' framework calls it through a table each time it lays the section
//! out (Stable 2.0.101321). It syncs only when its `visible` byte (fourth argument) is set and
//! the first word at its third argument is 0 ([`idle_tested`]); else `force` only resets the
//! list. PinDMs sets `force` on the first such call after a change of its categories, so the
//! list takes the new order at once, as it does after a real change of the DM data.
//!
//! `dm_list_row_height` is `(row, section state, rows) -> f32` (no `rows` since Canary
//! 2.0.102253 at the latest: the space after the last DM is no row there), the height the sync gives a row it
//! hands the virtual list, before the zoom: a top row's own, a DM row's, or the space after the
//! last one. The list goes by these heights until it has drawn a row; then by the drawn one's.
//! PinDMs adds its header line's to a category's first DM.
//!
//! `dm_list_row` is `(out, state, section, row, section state, window, cx) -> out`: it draws one
//! row of the list, any of the kinds above, and leaves its `AnyElement` in `out`. PinDMs puts its
//! header line above that whole element, so the drawn height has it too.
//!
//! `dm_list_scroll_to` is `(offset: f64, view: f64, some: bool, dm, rows above) -> f64`: the
//! offset that shows the DM just selected. It takes every DM for one height, so PinDMs adds its
//! header lines above that DM. Canary 2.0.102242 adds a sixth argument, a byte: whether the
//! column has a block above the DMs that takes room only once it is scrolled far enough. The
//! offset given and the offset answered then count that room, and the hook does too. Linux passes
//! the same arguments, the numbers in `xmm0`-`xmm1` and the rest in `rdi`, `rsi`, `rdx` and `cl`.
//!
//! `window_view_stack` is an offset, not a function: where a `Window` keeps the pointer of its
//! stack of views being drawn (`Vec<EntityId>`, the length in the next word). Its last one while
//! a row is drawn is the view that holds the DM list's rows, which the client draws again only
//! when that view is dirty. The loader uses all four on
//! Windows only for now ([`crate::check`]); on Linux the row height has no function of its own.
//!
//! `rail_items_clone` has no structural locator yet: nothing tells the rail's item copy from the
//! other `to_vec`s of 0x48-byte items (about 600 on 0.1.0.2498 and 2.0.x).

use crate::{
    Found,
    arm64::Insn,
    index::{
        Func, Index, Isa, Native, Op, Reg, Step, Value,
        flow::{self, Val},
    },
};

/// The id the DM list gives a DM row.
const DM_ITEM: &[u8] = b"dm-item";
/// The largest `dm_list_ids`.
const DM_LIST_IDS: usize = 0x100;
/// How many steps open `dm_list_ids` before its first call.
const HEAD: usize = 12;

/// Every name of this area with its RVA (`rva` turns an address into one), or why it missed.
pub fn names(ix: &Index<'_>, rva: &dyn Fn(usize) -> usize) -> Vec<(String, Found<usize>)> {
    let ids = dm_list_ids(ix);
    let sync = ids
        .as_ref()
        .map_err(Clone::clone)
        .and_then(|&ids| dm_list_sync(ix, ids));
    // Both are told by the sync, the step's callee that reads the ids.
    let of_sync = |find: fn(&Index<'_>, usize, &Func<'_>) -> Found<usize>| {
        let (ids, step) = (ids.clone()?, sync.clone()?);
        let syncs = ix.func(step)?.calls();
        let syncs = syncs
            .into_iter()
            .filter(|&callee| calls_of(ix, callee, ids) >= SYNC_IDS_CALLS)
            .collect::<Vec<_>>();
        find(ix, ids, &ix.func(crate::only(syncs, "dm list sync")?)?)
    };
    let height = of_sync(|ix, _, sync| dm_list_row_height(ix, sync));
    let scroll = of_sync(dm_list_scroll_to);
    let row = ids.clone().and_then(|ids| dm_list_row(ix, ids));
    vec![
        ("dm_list_ids".to_owned(), ids.map(rva)),
        ("dm_list_sync".to_owned(), sync.map(rva)),
        ("dm_list_row_height".to_owned(), height.map(rva)),
        ("dm_list_row".to_owned(), row.map(rva)),
        ("window_view_stack".to_owned(), window_view_stack(ix)),
        ("dm_list_scroll_to".to_owned(), scroll.map(rva)),
    ]
}

/// How many times the function at `caller` calls `callee`.
fn calls_of(ix: &Index<'_>, caller: usize, callee: usize) -> usize {
    ix.func(caller)
        .map_or(0, |f| f.calls().iter().filter(|&&c| c == callee).count())
}

/// The client's file whose element notes the view it is drawn in.
const CACHED_VIEWS: &str = "discord_cached_views.rs";
/// The smallest offset taken for a field of a `Window`, whose first ones are other lists'.
const WINDOW_FIELD: isize = 0x1000;

/// Where a `Window` keeps its stack of views being drawn: every read of a list's last id in
/// [`CACHED_VIEWS`]'s functions agrees on it.
fn window_view_stack(ix: &Index<'_>) -> Found<usize> {
    let funcs = ix.source(CACHED_VIEWS);
    let mut found = funcs
        .iter()
        .flat_map(|func| last_reads(&func.steps()))
        .filter(|&offset| offset >= WINDOW_FIELD)
        .filter_map(|offset| usize::try_from(offset).ok())
        .collect::<Vec<_>>();
    found.sort_unstable();
    found.dedup();
    crate::only(found, "window view stack")
}

/// The fields `steps` read the last word of a `Vec` through: `mov n, [w + at + 8]; test n, n;
/// je; mov p, [w + at]; mov r, [p + n * 8 - 8]`.
fn last_reads(steps: &[Step]) -> Vec<isize> {
    let read = |five: &[Step]| match (five[0].op, five[3].op, five[4].op) {
        (
            Op::Load {
                reg: len,
                base: list,
                offset: len_at,
                size: 8,
            },
            Op::Load {
                reg: ptr,
                base: same,
                offset,
                size: 8,
            },
            Op::LoadIndexed {
                base,
                index,
                scale: 8,
                offset: -8,
                size: 8,
                ..
            },
        ) => {
            (same == list && base == ptr && index == len && len_at == offset + 8).then_some(offset)
        }
        _ => None,
    };
    steps
        .windows(5)
        .filter_map(|five| read(five).or_else(|| last_read_arm64(five)))
        .collect()
}

/// [`last_reads`] on arm64 (macOS Stable 2.0.102170 and Canary 2.0.102275): `ldr n, [w, #at + 8];
/// cbz n; ldr p, [w, #at]; add a, p, n, lsl #3; ldur r, [a, #-8]`, `r` a general or a vector
/// register.
fn last_read_arm64(five: &[Step]) -> Option<isize> {
    let native = |step: &Step| match step.native {
        Native::Arm64(insn) => Some(insn),
        _ => None,
    };
    let (
        Op::Load {
            reg: len,
            base: list,
            offset: len_at,
            size: 8,
        },
        Op::Load {
            reg: ptr,
            base: same,
            offset,
            size: 8,
        },
    ) = (five[0].op, five[2].op)
    else {
        return None;
    };
    let Some(Insn::Cbz {
        rt, nonzero: false, ..
    }) = native(&five[1])
    else {
        return None;
    };
    // `add xd, xn, xm, lsl #3`.
    let Some(Insn::Other(add)) = native(&five[3]) else {
        return None;
    };
    let field = |word: u32, at: u32| u8::try_from(word >> at & 0x1f).ok();
    let added = (add & 0xffe0_fc00 == 0x8b00_0c00
        && field(add, 5) == Some(ptr)
        && field(add, 16) == Some(len))
    .then(|| field(add, 0))
    .flatten()?;
    // `ldur xt` or `ldur dt` at `[xd, #-8]`.
    let last = match (five[4].op, native(&five[4])) {
        (
            Op::Load {
                base, offset: -8, ..
            },
            _,
        ) => base == added,
        (_, Some(Insn::Other(load))) => {
            matches!(load & 0xffff_fc00, 0xf85f_8000 | 0xfc5f_8000) && field(load, 5) == Some(added)
        }
        _ => false,
    };
    (rt == len && same == list && last && len_at == offset + 8).then_some(offset)
}

/// The function that draws a row of the list: the loader of `dm-item` that reads the ids.
fn dm_list_row(ix: &Index<'_>, ids: usize) -> Found<usize> {
    let drawn = ix.literal(DM_ITEM);
    let found = drawn
        .iter()
        .map(|f| f.start)
        .filter(|&at| calls_of(ix, at, ids) > 0)
        .collect();
    crate::only(found, "dm list row")
}

/// The largest `dm_list_row_height`.
const ROW_HEIGHT: usize = 0x80;
/// How many calls below the sync the row heights are asked for: it collects the row specs, which
/// extends a `Vec`, which asks for each row's height.
const HEIGHT_DEPTH: usize = 3;
/// The largest `dm_list_scroll_to`.
const SCROLL_TO: usize = 0x200;
/// How many times `dm_list_scroll_to` reads the zoom: for the row's height and both margins, and,
/// since Canary 2.0.102242, for the block above the DMs in the offset given and the one answered.
const SCROLL_ZOOMS: [usize; 2] = [3, 5];

/// What the functions that draw a DM row (the loaders of `dm-item`) call.
fn row_callees(ix: &Index<'_>) -> Vec<usize> {
    let mut callees = ix
        .literal(DM_ITEM)
        .iter()
        .flat_map(Func::calls)
        .collect::<Vec<_>>();
    callees.sort_unstable();
    callees.dedup();
    callees
}

/// Why [`dm_list_row_height`] misses on Linux, as of 2.0.102204 to 2.0.102263.
const INLINED: &str = "no such function on Linux so far: the loop that collects the rows works \
     their heights out itself";

/// Among the functions up to [`HEIGHT_DEPTH`] calls below `sync`, the small one with one call
/// site that reads its second argument (the section's state: a word and, right after it, a byte)
/// and calls only the two functions the drawn rows take their heights from too: a top row's and
/// a DM row's.
fn dm_list_row_height(ix: &Index<'_>, sync: &Func<'_>) -> Found<usize> {
    let drawn = row_callees(ix);
    let mut seen = vec![sync.start];
    let mut level = vec![sync.start];
    for _ in 0..HEIGHT_DEPTH {
        let mut below = level
            .iter()
            .filter_map(|&at| ix.func(at).ok())
            .flat_map(|f| f.calls())
            .filter(|at| !seen.contains(at))
            .collect::<Vec<_>>();
        below.sort_unstable();
        below.dedup();
        seen.extend(&below);
        level = below;
    }
    let found = seen
        .into_iter()
        .filter(|&at| ix.func(at).is_ok_and(|f| height_shape(ix, &f, &drawn)))
        .collect();
    crate::only(found, "dm list row height").map_err(|missed| match ix.isa {
        crate::index::Isa::X86_64 { win64: false } => format!("{missed} ({INLINED})"),
        _ => missed,
    })
}

/// Whether `func` has `dm_list_row_height`'s shape (see [`dm_list_row_height`]).
fn height_shape(ix: &Index<'_>, func: &Func<'_>, drawn: &[usize]) -> bool {
    if func.size() > ROW_HEIGHT {
        return false;
    }
    let mut calls = func.calls();
    calls.sort_unstable();
    calls.dedup();
    if calls.len() != 2 || !calls.iter().all(|c| drawn.contains(c)) {
        return false;
    }
    let Some(state) = ix.isa.arg(1) else {
        return false;
    };
    let reads = |size: u8| {
        func.steps()
            .into_iter()
            .filter_map(|step| match step.op {
                Op::Load {
                    base,
                    offset,
                    size: s,
                    ..
                } if base == state && s == size => Some(offset),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let bytes = reads(1);
    reads(8).iter().any(|at| bytes.contains(&(at + 8))) && ix.call_sites(func.start).len() == 1
}

/// The one function `func` calls and how many times, if it calls no other. Linux loads it from
/// its slot into a register first and calls that, but for a call further off.
fn only_callee(ix: &Index<'_>, func: &Func<'_>) -> Option<(usize, usize)> {
    let mut callees = func.calls();
    let steps = func.steps();
    let through = steps
        .iter()
        .filter(|s| flow::calls(s) && s.op == Op::Other)
        .count();
    if through > 0 {
        // Which register each call goes through is not told, so there may be one such function.
        let mut slots = steps
            .iter()
            .filter(|s| s.writes != 0 && is_mov(s))
            .filter_map(|s| match s.op {
                Op::Global {
                    target,
                    store: false,
                } => ix.image.read_usize(target),
                _ => None,
            })
            .filter(|&at| ix.image.is_code(at))
            .collect::<Vec<_>>();
        slots.sort_unstable();
        slots.dedup();
        let [callee] = slots[..] else {
            return None;
        };
        callees.extend(std::iter::repeat_n(callee, through));
    }
    let first = *callees.first()?;
    callees
        .iter()
        .all(|&c| c == first)
        .then_some((first, callees.len()))
}

/// Whether `step` is a plain `mov`.
const fn is_mov(step: &Step) -> bool {
    matches!(
        step.native,
        crate::index::Native::X86(iced_x86::Mnemonic::Mov)
    )
}

/// The function called once, by the sync's callee that reads the ids again (it follows the
/// selected DM), that calls nothing but the zoom's reader, one of [`SCROLL_ZOOMS`] times; a
/// drawn DM row reads the zoom too.
fn dm_list_scroll_to(ix: &Index<'_>, ids: usize, sync: &Func<'_>) -> Found<usize> {
    let drawn = row_callees(ix);
    let mut found = sync
        .calls()
        .into_iter()
        .filter(|&at| calls_of(ix, at, ids) >= 2)
        .filter_map(|at| ix.func(at).ok())
        .flat_map(|follow| follow.calls())
        .filter(|&at| {
            ix.func(at).is_ok_and(|f| {
                f.size() <= SCROLL_TO
                    && only_callee(ix, &f).is_some_and(|(zoom, times)| {
                        SCROLL_ZOOMS.contains(&times) && drawn.contains(&zoom)
                    })
            }) && ix.call_sites(at).len() == 1
        })
        .collect::<Vec<_>>();
    found.sort_unstable();
    found.dedup();
    crate::only(found, "dm list scroll to")
}

/// How many times the section's sync calls `dm_list_ids` (the row count, the shown range, the
/// first sync's selection): what tells it from the list's other readers (one or two calls).
const SYNC_IDS_CALLS: usize = 3;

/// Among the functions that call `ids` [`SYNC_IDS_CALLS`] times or more, the only one whose own
/// only caller hands it its fifth argument, a byte, as the third ([`force_forwarded`]) and tests
/// the idle word ([`idle_tested`]): more than one such caller of `ids` can exist (2.0.101652
/// has two), but only the real sync's caller is shaped like the sync step, so that shape, not
/// the raw call count, is what picks the one.
fn dm_list_sync(ix: &Index<'_>, ids: usize) -> Found<usize> {
    let ids_func = ix.func(ids)?;
    let syncs = ids_func
        .callers()
        .filter(|f| f.calls().iter().filter(|&&c| c == ids).count() >= SYNC_IDS_CALLS);
    let wrappers = syncs
        .iter()
        .filter_map(|sync| {
            let wrapper = sync.callers().one("dm list sync step").ok()?;
            (force_forwarded(ix, &wrapper, sync.start) && idle_tested(ix, &wrapper))
                .then_some(wrapper.start)
        })
        .collect::<Vec<_>>();
    crate::only(wrappers, "dm list sync step")
}

/// How many steps open the sync step before its idle test (2.0.101652 makes an early call ahead
/// of the test and caches the third argument across it first, pushing the test further out than
/// a build that tests it right away).
const IDLE_HEAD: usize = 48;

/// Whether `func` opens with `cmp qword ptr [third argument], 0`: the "shown and idle" test the
/// loader's stub repeats before it forces a sync (with its `visible` byte, the fourth argument).
/// The argument may be tested in a register it was moved to (2.0.101652 keeps it across an earlier
/// call) or read back into from its stack slot (Canary 2.0.102113 on Linux); a register written
/// since no longer holds it. arm64 has no compare with memory: `ldr xN, [xM]; cbnz xN`.
fn idle_tested(ix: &Index<'_>, func: &Func<'_>) -> bool {
    let mut found = false;
    let mut word = None;
    follow_given(ix, func, 2, |at, step, holds| {
        let tested = match (step.op, step.native) {
            (
                Op::CmpMem {
                    base,
                    offset: 0,
                    size: 8,
                    value: 0,
                },
                _,
            ) => holds & 1 << base != 0,
            (
                _,
                Native::Arm64(Insn::Cbz {
                    rt, nonzero: true, ..
                }),
            ) => word == Some(rt),
            _ => false,
        };
        found |= at < IDLE_HEAD && tested;
        word = match step.op {
            Op::Load {
                reg,
                base,
                offset: 0,
                size: 8,
            } if holds & 1 << base != 0 => Some(reg),
            _ => None,
        };
    });
    found
}

/// Whether `func` calls `callee` with, as its third argument, the byte `func` was given as its
/// fifth (the first on the stack on Win64, a register on System V): the `force` flag of the sync
/// step.
fn force_forwarded(ix: &Index<'_>, func: &Func<'_>, callee: usize) -> bool {
    let Some(third) = ix.isa.arg(2) else {
        return false;
    };
    let mut found = false;
    follow_given(ix, func, 4, |_, step, holds| {
        found |= step.op == Op::Call(callee) && holds & 1 << third != 0;
    });
    found
}

/// How far above the entry `sp` the stack arguments [`follow_given`] can start from lie.
const STACK_ARGS: isize = 0x100;

/// Calls `visit(index, step, registers)` for each step of `func` with the registers, one bit
/// each, that hold before it what `func` was given as its argument `given` (from 0), in a register
/// or on the stack: kept in registers and stack slots of any width on the way (Stable 2.0.101989
/// on Linux spills the force flag as 4 bytes, `mov [rsp + 0xc], r8d`, across its earlier calls;
/// Canary 2.0.102215 on Windows copies it from its stack argument to a slot of its own).
fn follow_given(
    ix: &Index<'_>,
    func: &Func<'_>,
    given: usize,
    mut visit: impl FnMut(usize, &Step, u32),
) {
    let mut holds = 0_u32;
    let mut slots = Vec::<isize>::new();
    // Behind a jump or a return, what was held at the branches that lead there (see
    // [`flow::follow`]).
    let mut incoming = std::collections::HashMap::<usize, (u32, Vec<isize>)>::new();
    let mut ended = false;
    match ix.isa.arg(given) {
        Some(reg) => holds = 1 << reg,
        None => slots
            .extend((0..STACK_ARGS).find(|&at| crate::locate::stack_arg(ix, at) == Some(given))),
    }
    flow::walk(
        ix.isa,
        &crate::locate::framed_steps(func),
        |at, step, regs| {
            if let Some(joined) = incoming.remove(&step.at)
                && ended
            {
                (holds, slots) = joined;
            }
            ended = matches!(step.op, Op::Jump(_) | Op::Ret);
            visit(at, step, holds);
            if let Op::Branch(target) | Op::Jump(target) = step.op {
                incoming
                    .entry(target)
                    .and_modify(|(at, kept)| {
                        *at &= holds;
                        kept.retain(|slot| slots.contains(slot));
                    })
                    .or_insert_with(|| (holds, slots.clone()));
            }
            let slot = |base: Reg, offset: isize| match regs[usize::from(base)] {
                Val::Stack(at) => Some(at + offset),
                _ => None,
            };
            let copy = match step.op {
                Op::Move { dst, src } if holds & 1 << src != 0 => 1 << dst,
                Op::Load {
                    reg, base, offset, ..
                } if slot(base, offset).is_some_and(|at| slots.contains(&at)) => 1 << reg,
                _ => 0,
            };
            if let Op::Store {
                value,
                base,
                offset,
                ..
            } = step.op
                && let Some(at) = slot(base, offset)
            {
                slots.retain(|&kept| kept != at);
                if matches!(value, Value::Reg(reg) if holds & 1 << reg != 0) {
                    slots.push(at);
                }
            }
            holds &= !step.writes;
            if flow::calls(step) {
                holds &= !ix.isa.caller_saved();
            }
            holds |= copy;
        },
    );
}

/// The one callee of the DM row's function (the loader of `dm-item`) that opens with `&cx + 0x28`
/// and two 4-byte reads of its state, a word apart, and answers `(8, 0)` when the model is gone.
fn dm_list_ids(ix: &Index<'_>) -> Found<usize> {
    let rows = ix.literal(DM_ITEM);
    if rows.is_empty() {
        return Err("dm-item matched 0 times".to_owned());
    }
    let mut callees = rows.iter().flat_map(Func::calls).collect::<Vec<_>>();
    callees.sort_unstable();
    callees.dedup();
    let found = callees
        .into_iter()
        .filter(|&callee| ix.func(callee).is_ok_and(|func| ids_shape(ix, &func)))
        .collect::<Vec<_>>();
    crate::one("dm_list_ids", &found)
}

/// Whether `func` has `dm_list_ids`' shape (see [`dm_list_ids`]).
fn ids_shape(ix: &Index<'_>, func: &Func<'_>) -> bool {
    let (Some(state), Some(cx), Some(ret)) = (ix.isa.arg(0), ix.isa.arg(1), Some(ix.isa.ret()))
    else {
        return false;
    };
    // `rdx` of `rax:rdx`, `x1` of `x0, x1`.
    let second_ret: Reg = if ix.isa == Isa::Aarch64 { 1 } else { 2 };
    if func.size() > DM_LIST_IDS {
        return false;
    }
    let steps = func.steps();
    let first_call = steps
        .iter()
        .position(|step| matches!(step.op, Op::Call(_)))
        .unwrap_or(steps.len());
    let head = &steps[..first_call.min(HEAD)];
    let cx_models = head
        .iter()
        .any(|step| matches!(step.op, Op::Offset { base, offset: 0x28, .. } if base == cx));
    let words = head
        .iter()
        .filter_map(|step| match step.op {
            Op::Load {
                base,
                offset,
                size: 4,
                ..
            } if base == state => Some(offset),
            _ => None,
        })
        .collect::<Vec<_>>();
    let pair = matches!(words[..], [first, second] if second == first + 4);
    // `mov eax, 8` and `xor edx, edx`: the empty slice.
    let empty = steps.windows(2).any(|two| {
        matches!(
            (two[0].op, two[1].op),
            (Op::Imm { reg: a, value: 8 }, Op::Imm { reg: b, value: 0 })
                | (Op::Imm { reg: b, value: 0 }, Op::Imm { reg: a, value: 8 })
                if a == ret && b == second_ret
        )
    });
    cx_models && pair && empty
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        image::{Format, Segment, test_eh_frame},
        index::test_image::{BASE, arm64_functions, image},
    };

    /// `cmp qword [rdx], 0`: the idle test on the third argument itself.
    const IDLE: [u8; 4] = [0x48, 0x83, 0x3a, 0x00];

    /// A made-up Linux sync step that spills its fifth argument with `spill`, tests the idle word
    /// with `idle`, then hands the flag to the sync at `BASE + 40h`, which calls the ids at `BASE + 80h` three times.
    fn sync_step(spill: [u8; 5], idle: &[u8]) -> Found<usize> {
        let mut step = spill.to_vec();
        step.extend(idle);
        call(&mut step, 0x90);
        step.extend([
            0x44, 0x8b, 0x7c, 0x24, 0x0c, // mov r15d, [rsp+0Ch]
            0x41, 0x0f, 0xb6, 0xd7, // movzx edx, r15b
        ]);
        call(&mut step, 0x40);
        step.push(0xc3); // ret
        synced(&step, Isa::X86_64 { win64: false })
    }

    /// Appends a call of `BASE + to` to `step`, which starts at `BASE`.
    fn call(step: &mut Vec<u8>, to: usize) {
        let next = step.len() + 5;
        step.push(0xe8);
        step.extend(u32::try_from(to - next).unwrap().to_le_bytes());
    }

    /// What is found with `step` at `BASE`, the sync at `BASE + 40h` and the ids at `BASE + 80h`.
    fn synced(step: &[u8], isa: Isa) -> Found<usize> {
        const EH: usize = BASE + 0x1000;
        let sync = [
            0xe8, 0x3b, 0x00, 0x00, 0x00, // call BASE + 80h, three times
            0xe8, 0x36, 0x00, 0x00, 0x00, //
            0xe8, 0x31, 0x00, 0x00, 0x00, //
            0xc3, // ret
        ];
        let funcs: [(usize, &[u8]); 4] =
            [(0, step), (0x40, &sync), (0x80, &[0xc3]), (0x90, &[0xc3])];
        let mut code = vec![0xcc; 0x100];
        for (at, bytes) in funcs {
            code[at..at + bytes.len()].copy_from_slice(bytes);
        }
        let ranges = funcs.map(|(at, bytes)| (BASE + at, BASE + at + bytes.len(), None));
        let mut img = image(Format::Elf, code);
        img.segments.push(Segment {
            addr: EH,
            bytes: test_eh_frame(EH, &ranges).into(),
            executable: false,
            writable: false,
        });
        img.eh_frame_hdr = Some(EH);
        dm_list_sync(&Index::new(&img, isa), BASE + 0x80)
    }

    #[test]
    fn a_force_flag_given_in_a_register_is_followed_to_the_sync() {
        // mov [rsp+0Ch], r8d: the fifth argument.
        assert_eq!(sync_step([0x44, 0x89, 0x44, 0x24, 0x0c], &IDLE), Ok(BASE));
        // mov [rsp+0Ch], r9d: the sixth.
        assert!(sync_step([0x44, 0x89, 0x4c, 0x24, 0x0c], &IDLE).is_err());
    }

    #[test]
    fn an_idle_word_read_back_from_its_stack_slot_is_tested() {
        const FORCE: [u8; 5] = [0x44, 0x89, 0x44, 0x24, 0x0c]; // mov [rsp+0Ch], r8d
        let on = |from: u8| {
            let idle = [
                0x48, 0x89, 0x54, 0x24, 0x18, // mov [rsp+18h], rdx
                0x48, 0x8b, 0x44, 0x24, from, // mov rax, [rsp+from]
                0x48, 0x83, 0x38, 0x00, // cmp qword [rax], 0
            ];
            sync_step(FORCE, &idle)
        };
        assert_eq!(on(0x18), Ok(BASE));
        assert!(on(0x20).is_err());
    }

    #[test]
    fn a_force_flag_given_on_the_stack_is_followed_through_a_local_slot() {
        // Windows Canary 2.0.102215's order: the flag is copied to a slot, read back after a call.
        let step = |arg: u8, between: &[u8]| {
            let mut step = vec![
                0x48, 0x83, 0xec, 0x38, // sub rsp, 38h
                0x8a, 0x44, 0x24, arg, // mov al, [rsp+arg]
                0x88, 0x44, 0x24, 0x2f, // mov [rsp+2Fh], al
                0x49, 0x83, 0x38, 0x00, // cmp qword [r8], 0
            ];
            step.extend(between);
            call(&mut step, 0x90);
            step.extend([
                0x44, 0x8a, 0x74, 0x24, 0x2f, // mov r14b, [rsp+2Fh]
                0x45, 0x89, 0xf0, // mov r8d, r14d
            ]);
            call(&mut step, 0x40);
            step.extend([0x48, 0x83, 0xc4, 0x38, 0xc3]); // add rsp, 38h; ret
            synced(&step, Isa::X86_64 { win64: true })
        };
        // The fifth argument, then the sixth.
        assert_eq!(step(0x60, &[]), Ok(BASE));
        assert!(step(0x68, &[]).is_err());
        // mov byte [rsp+2Fh], 0: the slot no longer holds the flag.
        assert!(step(0x60, &[0xc6, 0x44, 0x24, 0x2f, 0x00]).is_err());
    }

    /// A made-up program around the DM list's sync, each function at `BASE` plus its place. The
    /// row heights read the state's byte `after` bytes past its word; the scroll reads the zoom
    /// `zooms` times.
    fn rows(after: u8, zooms: usize, read: impl Fn(&Index<'_>)) {
        const EH: usize = BASE + 0x1000;
        const TEXT: usize = BASE + 0x2000;
        let [row, sync, ids, top, dm, zoom] = [0, 0x40, 0x80, 0x90, 0xa0, 0xb0];
        let [collect, height, follow, scroll] = [0xc0, 0xd0, 0x100, 0x120];
        let code_of = |at: usize, head: &[u8], calls: &[usize]| {
            let mut code = head.to_vec();
            for to in calls {
                let next = at + code.len() + 5;
                code.push(0xe8);
                code.extend((*to as i32 - next as i32).to_le_bytes());
            }
            code.push(0xc3);
            (at, code)
        };
        // lea rax, [rip + "dm-item"]
        let mut item = vec![0x48, 0x8d, 0x05];
        item.extend(u32::try_from(TEXT - BASE - row - 7).unwrap().to_le_bytes());
        let state = [
            0x48,
            0x8b,
            0x42,
            0x10, // mov rax, [rdx+10h]
            0x44,
            0x0f,
            0xb6,
            0x4a,
            0x10 + after, // movzx r9d, byte [rdx+10h+after]
        ];
        let funcs = [
            code_of(row, &item, &[ids, top, dm, zoom]),
            code_of(sync, &[], &[ids, ids, ids, collect, follow]),
            code_of(ids, &[], &[]),
            code_of(top, &[], &[]),
            code_of(dm, &[], &[]),
            code_of(zoom, &[], &[]),
            code_of(collect, &[], &[height]),
            code_of(height, &state, &[top, dm]),
            code_of(follow, &[], &[ids, ids, scroll]),
            code_of(scroll, &[], &vec![zoom; zooms]),
        ];
        let mut code = vec![0xcc; 0x180];
        for (at, bytes) in &funcs {
            code[*at..at + bytes.len()].copy_from_slice(bytes);
        }
        let ranges = funcs.map(|(at, bytes)| (BASE + at, BASE + at + bytes.len(), None));
        let mut img = image(Format::Elf, code);
        for (addr, bytes) in [
            (EH, test_eh_frame(EH, &ranges)),
            (TEXT, b"dm-item\0".to_vec()),
        ] {
            img.segments.push(Segment {
                addr,
                bytes: bytes.into(),
                executable: false,
                writable: false,
            });
        }
        img.eh_frame_hdr = Some(EH);
        read(&Index::new(&img, Isa::X86_64 { win64: true }));
    }

    #[test]
    fn a_callee_loaded_into_a_register_is_told_where_it_is_the_only_one() {
        use crate::index::test_image::{DATA, call, rip, x86_functions};
        const ZOOM: usize = BASE + 0x100;
        const OTHER: usize = BASE + 0x140;
        // `slots` loads of a pointer into r12, three calls of r12, then a call of each of `then`.
        let read = |slots: usize, then: &[usize]| {
            let mut code = Vec::new();
            for slot in 0..slots {
                // mov r12, [rip + slot]
                code.extend(rip(&[0x4c, 0x8b, 0x25], BASE + code.len(), DATA + slot * 8));
            }
            code.extend([0x41, 0xff, 0xd4].repeat(3)); // call r12
            for &to in then {
                code.extend(call(BASE + code.len(), to));
            }
            code.push(0xc3);
            let functions = [(0, code), (0x100, vec![0xc3]), (0x140, vec![0xc3])];
            let data = [ZOOM.to_le_bytes(), OTHER.to_le_bytes()].concat();
            x86_functions(&functions, &data, |ix| {
                only_callee(ix, &ix.func(BASE).unwrap())
            })
        };
        assert_eq!(read(1, &[]), Some((ZOOM, 3)));
        assert_eq!(read(1, &[ZOOM]), Some((ZOOM, 4)));
        assert_eq!(read(1, &[OTHER]), None);
        // Which of two pointers is called is not told; nor is one that comes from elsewhere.
        assert_eq!(read(2, &[]), None);
        assert_eq!(read(0, &[]), None);
    }

    #[test]
    fn a_window_field_is_told_by_the_read_of_its_last_word() {
        let read = |len_at: u8| {
            let code = [
                0x48, 0x8b, 0x8b, len_at, 0x2e, 0x00, 0x00, // mov rcx, [rbx+2e??h]
                0x48, 0x85, 0xc9, // test rcx, rcx
                0x74, 0x0d, // je the ret
                0x48, 0x8b, 0x93, 0x38, 0x2e, 0x00, 0x00, // mov rdx, [rbx+2e38h]
                0x48, 0x8b, 0x4c, 0xca, 0xf8, // mov rcx, [rdx+rcx*8-8]
                0x90, // nop
                0xc3, // ret
            ];
            const EH: usize = BASE + 0x1000;
            let ranges = [(BASE, BASE + code.len(), None)];
            let mut img = image(Format::Elf, code.to_vec());
            img.segments.push(Segment {
                addr: EH,
                bytes: test_eh_frame(EH, &ranges).into(),
                executable: false,
                writable: false,
            });
            img.eh_frame_hdr = Some(EH);
            let ix = Index::new(&img, Isa::X86_64 { win64: true });
            last_reads(&ix.func(BASE).unwrap().steps())
        };
        assert_eq!(read(0x40), [0x2e38]);
        // The length of another list.
        assert_eq!(read(0x50), []);
    }

    #[test]
    fn a_window_field_is_told_by_the_read_of_its_last_word_on_arm64() {
        // macOS Stable 2.0.102170, the last view's id read into a vector register or a general one.
        let read = |len_at: u32, last: u32| {
            let words = [
                0xF940_02A9 | (len_at / 8) << 10, // ldr x9, [x21, #len_at]
                0xB400_0809,                      // cbz x9, past the read
                0xF957_1EAA,                      // ldr x10, [x21, #0x2e38]
                0x8B09_0D49,                      // add x9, x10, x9, lsl #3
                last,                             // ldur d1 / x1, [x9, #-8]
                0xD65F_03C0,                      // ret
            ];
            crate::index::test_image::arm64(&words, |ix| {
                last_reads(&ix.func(BASE).unwrap().steps())
            })
        };
        assert_eq!(read(0x2e40, 0xFC5F_8121), [0x2e38]);
        assert_eq!(read(0x2e40, 0xF85F_8121), [0x2e38]);
        // The length of another list.
        assert_eq!(read(0x2e48, 0xFC5F_8121), []);
    }

    #[test]
    fn the_row_height_and_the_scroll_are_told_by_the_sync() {
        let found = |ix: &Index<'_>| {
            let (ids, sync) = (BASE + 0x80, ix.func(BASE + 0x40).unwrap());
            (
                dm_list_row_height(ix, &sync),
                dm_list_scroll_to(ix, ids, &sync),
                dm_list_row(ix, ids),
            )
        };
        // Three reads of the zoom, or five with the block above the DMs.
        for zooms in SCROLL_ZOOMS {
            rows(8, zooms, |ix| {
                let at = [0xd0, 0x120, 0].map(|at| Ok(BASE + at));
                let [height, scroll, row] = at;
                assert_eq!(found(ix), (height, scroll, row));
            });
        }
        rows(8, 4, |ix| assert!(found(ix).1.is_err()));
        // A byte elsewhere in the state, and a function that reads the zoom twice.
        rows(9, 2, |ix| {
            let (height, scroll, _) = found(ix);
            assert!(height.is_err() && scroll.is_err());
        });
    }

    const RET: u32 = 0xD65F_03C0;
    const NOP: u32 = 0xD503_201F;

    #[test]
    fn a_mac_sync_step_tests_its_idle_word_and_hands_its_flag_on() {
        // `idle`, then mov x2, `flag`; bl sync; ret. The sync calls the ids three times.
        let step = |idle: [u32; 2], flag: u32| {
            let words = [
                idle[0],
                idle[1],
                0xAA00_03E2 | flag << 16,
                0x9400_0002, // bl +2
                RET,
                0x9400_0006, // the sync: bl ids, three times
                0x9400_0005,
                0x9400_0004,
                NOP, // longer than an outlined stub
                NOP,
                RET,
                NOP, // the ids
                NOP,
                NOP,
                NOP,
                NOP,
                RET,
            ];
            arm64_functions(&words, &[0, 5, 11], |ix| dm_list_sync(ix, BASE + 11 * 4))
        };
        // ldr x8, [x2]; cbnz x8, +2
        let idle = [0xF940_0048, 0xB500_0048];
        assert_eq!(step(idle, 4), Ok(BASE));
        // Another argument as the flag.
        assert!(step(idle, 5).is_err());
        // The word of another argument, another word, and one that is loaded but not tested.
        assert!(step([0xF940_0068, 0xB500_0048], 4).is_err());
        assert!(step([0xF940_0448, 0xB500_0048], 4).is_err());
        assert!(step([0xF940_0048, 0xB500_0049], 4).is_err());
    }

    #[test]
    fn mac_ids_come_back_in_the_first_two_registers() {
        let ids = |empty: [u32; 2]| {
            let words = [
                0xB940_0008, // ldr w8, [x0]
                0xB940_0402, // ldr w2, [x0, #4]
                0x9100_A020, // add x0, x1, #0x28
                0x9400_0004, // bl
                empty[0],
                empty[1],
                RET,
                RET,
            ];
            arm64_functions(&words, &[0, 7], |ix| ids_shape(ix, &ix.func(BASE).unwrap()))
        };
        // mov w0, #8; mov x1, #0
        assert!(ids([0x5280_0100, 0xD280_0001]));
        // The length in x2.
        assert!(!ids([0x5280_0100, 0xD280_0002]));
    }
}
