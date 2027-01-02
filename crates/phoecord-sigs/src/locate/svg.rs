//! GPUI's `Svg` builders and Discord's asset loader, both found from a bundled
//! icon, which every build up to Canary 2.0.102247 draws with `svg().path(..)`;
//! where it is not drawn so, the builders are found from the other icons.

use crate::{
    Found,
    index::{
        Index, Isa, Op, Reg, Step,
        flow::{self, Val},
    },
    one,
};

const BUNDLED_SVG: &[u8] = b"features_ui/platform-spotify.svg";

/// GPUI's `Svg` element builders.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SvgBuilders {
    /// `svg()`: `(sret, &caller_location) -> Svg`.
    pub new: usize,
    /// `Svg::path`: `(sret, svg, &'static str ptr, len) -> Svg`.
    pub path: usize,
    /// `Svg::into_any_element`: `(sret, svg) -> AnyElement`.
    pub into_any: usize,
    /// `Svg`'s size, which `into_any` moves.
    pub size: usize,
    /// Where `Svg` keeps its boxed `StyleRefinement`.
    pub style_box: usize,
}

/// Locates [`SvgBuilders`] in the function drawing `BUNDLED_SVG`.
///
/// `svg()` is the call before the path is loaded, `path` the call after it,
/// and `into_any` the last call writing the function's own return slot. A
/// style setter on the way loads the style box from the `Svg` it takes.
///
/// Canary 2.0.102250 draws that icon with Discord's own icon element only, so where no draw of it
/// shows them the builders are read off the draws of all bundled icons ([`builders_by_paths`]).
pub fn svg_builders(ix: &Index<'_>) -> Found<SvgBuilders> {
    builders_by_icon(ix).or_else(|why| {
        builders_by_paths(ix).map_err(|paths| format!("{why}; by all icons: {paths}"))
    })
}

/// [`SvgBuilders`] in the functions drawing `BUNDLED_SVG`.
fn builders_by_icon(ix: &Index<'_>) -> Found<SvgBuilders> {
    let mut draws = ix
        .text(BUNDLED_SVG)
        .into_iter()
        .flat_map(|anchor| ix.loads_of(anchor..anchor + 1))
        .filter_map(|(site, _)| Some((ix.function(site)?, site)))
        .collect::<Vec<_>>();
    draws.dedup_by_key(|(func, _)| func.start);
    if draws.is_empty() {
        return Err("bundled SVG draw matched 0 times".to_owned());
    }
    // Canary 2.0.101584 draws the icon in two places; each must read the
    // same builders.
    let mut found = Vec::new();
    let mut last_err = String::new();
    for (func, load) in draws {
        match builders_in(ix, func, load) {
            Ok(builders) => found.push(builders),
            Err(err) => last_err = err,
        }
    }
    found.dedup();
    match found.as_slice() {
        [] => Err(last_err),
        _ => one("bundled SVG draw's builders", &found),
    }
}

/// [`SvgBuilders`] read off one draw of `BUNDLED_SVG`, loaded at `load`.
fn builders_in(ix: &Index<'_>, func: crate::index::Func<'_>, load: usize) -> Found<SvgBuilders> {
    /// How many calls after `path` a style setter comes.
    const SETTERS: usize = 6;
    const HEAD: usize = 16;
    let isa = ix.isa;
    let Some(size_arg) = isa.arg(2) else {
        return Err("no argument registers".to_owned());
    };
    // `calls_at` sees through arm64's outlined stubs: a frameless one that only sets up
    // registers is not `svg()` or `Svg::path`.
    let calls = func.calls_at();
    let new = calls
        .iter()
        .rev()
        .find(|&&(at, _)| at < load)
        .map(|&(_, callee)| callee)
        .ok_or("svg() call not found")?;
    let after = calls
        .iter()
        .filter(|&&(at, _)| at > load)
        .map(|&(_, callee)| callee)
        .collect::<Vec<_>>();
    let path = *after.first().ok_or("Svg::path call not found")?;
    let style_box = after
        .iter()
        .skip(1)
        .take(SETTERS)
        .find_map(|&setter| style_field(ix, setter))
        .ok_or("Svg style box not found")?;
    // ELF arm64 builds call it from an outlined stub, and ELF builds place
    // their unwind landing pads after the `ret`.
    let flat = func.flat_steps();
    let body = flat
        .iter()
        .position(|step| step.op == Op::Ret)
        .map_or(&flat[..], |ret| &flat[..ret]);
    let mut writes_ret = Vec::new();
    flow::follow(isa, body, isa.sret(), |step, holds| {
        if let Op::Call(callee) = step.op
            && holds(isa.sret())
        {
            writes_ret.push(callee);
        }
    });
    let into_any = *writes_ret.last().ok_or("Svg::into_any call not found")?;
    let size = ix
        .func(into_any)?
        .head(HEAD)
        .iter()
        .find_map(|step| match step.op {
            Op::Imm { reg, value } if reg == size_arg => usize::try_from(value).ok(),
            _ => None,
        })
        .filter(|&size| style_box + 8 <= size && size < 0x1000)
        .ok_or("Svg size not found")?;
    Ok(SvgBuilders {
        new,
        path,
        into_any,
        size,
        style_box,
    })
}

/// The fewest functions that hand `Svg::path` a bundled icon's path for the pair to count.
/// Canary 2.0.102293 gives it a literal path in three places, every other build in five or more.
const MIN_PATH_SITES: usize = 3;

/// [`SvgBuilders`] by what the draws of all bundled icons do. `path` takes the object the call
/// before made, `svg()`'s, with an icon's path and its length, and copies it into its result,
/// which gives the size. A function taking that object next is a style setter, which loads the
/// style box from it or from its copy of it ([`framed_field`]), or `into_any`, the one that copies all of it into its own frame and hands
/// the copy on at once ([`moves_on`]). Each is the one most functions agree on.
fn builders_by_paths(ix: &Index<'_>) -> Found<SvgBuilders> {
    use std::collections::{BTreeMap, BTreeSet};

    use crate::locate::{busiest, image};

    const HEAD: usize = 16;
    let isa = ix.isa;
    let mut paths = BTreeMap::<(usize, usize), Vec<Vec<usize>>>::new();
    for func in ix.literal(b".svg").iter() {
        let steps = func.flat_steps();
        let is_path = |target, size| image::asset_path(ix, target, size);
        for (builders, takers) in path_draws(isa, &steps, is_path)? {
            paths.entry(builders).or_default().push(takers);
        }
    }
    // Anything that takes a made object and a path passes for `path`; it also moves the `Svg`.
    let draws = paths
        .into_iter()
        .filter(|(_, draws)| draws.len() >= MIN_PATH_SITES)
        // An object copied in is not made: a `memcpy` before a setter passes for `svg()` too.
        .filter(|&((new, _), _)| !ix.is_block_copy(new))
        .filter_map(|((new, path), draws)| {
            Some((draws.len(), (new, path, moved_size(ix, path)?, draws)))
        });
    let (new, path, size, draws) = busiest("Svg::path given a bundled icon", draws)?;

    let mut anys = BTreeMap::<usize, usize>::new();
    let mut boxes = BTreeMap::<usize, usize>::new();
    for takers in draws {
        let takers = takers.into_iter().collect::<BTreeSet<_>>();
        let mut fields = BTreeSet::new();
        for taker in takers {
            if moves_on(isa, &ix.func(taker)?.head(HEAD)) == Some(size) {
                *anys.entry(taker).or_default() += 1;
            } else if moved_size(ix, taker) == Some(size) {
                fields.extend(style_field(ix, taker).or_else(|| framed_field(ix, taker, size)));
            }
        }
        for field in fields.into_iter().filter(|&field| field + 8 <= size) {
            *boxes.entry(field).or_default() += 1;
        }
    }
    let ranked = |votes: BTreeMap<usize, usize>| votes.into_iter().map(|(what, n)| (n, what));
    Ok(SvgBuilders {
        new,
        path,
        into_any: busiest("Svg::into_any", ranked(anys))?,
        size,
        style_box: busiest("Svg style box", ranked(boxes))?,
    })
}

/// A maker of an object and the function that gives it a path.
type Builders = (usize, usize);

/// The draws of bundled icons in `steps`: the two [`Builders`] and what takes the object after,
/// moved from slot to slot of the frame. `is_path` tells a bundled icon's address and length.
fn path_draws(
    isa: Isa,
    steps: &[Step],
    is_path: impl Fn(usize, u64) -> bool,
) -> Found<Vec<(Builders, Vec<usize>)>> {
    let (Some(out), Some(this), Some(ptr), Some(len)) = (
        isa.slot(),
        isa.slot_arg(0),
        isa.slot_arg(1),
        isa.slot_arg(2),
    ) else {
        return Err("no argument registers".to_owned());
    };
    let mut made = Vec::<(isize, usize)>::new();
    let mut held = Vec::<(isize, usize)>::new();
    let mut found = Vec::<(Builders, Vec<usize>)>::new();
    flow::walk(isa, steps, |_, step, regs| {
        let Op::Call(callee) = step.op else {
            return;
        };
        let val = |reg: Reg| regs[usize::from(reg)];
        let slot = |reg: Reg| match val(reg) {
            Val::Stack(at) => Some(at),
            _ => None,
        };
        let of = |list: &[(isize, usize)], at: isize| {
            list.iter()
                .find(|&&(slot, _)| slot == at)
                .map(|&(_, what)| what)
        };
        let to = slot(out);
        let from = slot(this);
        let draw = match (from.and_then(|at| of(&made, at)), val(ptr), val(len)) {
            (Some(new), Val::Addr(target), Val::Imm(size)) if is_path(target, size) => {
                found.push(((new, callee), Vec::new()));
                Some(found.len() - 1)
            }
            _ => from.and_then(|at| of(&held, at)).inspect(|&draw| {
                found[draw].1.push(callee);
            }),
        };
        if let Some(to) = to {
            made.retain(|&(at, _)| at != to);
            held.retain(|&(at, _)| at != to);
            match draw {
                Some(draw) => held.push((to, draw)),
                None => made.push((to, callee)),
            }
        }
    });
    Ok(found)
}

/// The size of the element an `into_any` starting with `head` copies into its frame, the first
/// call it makes; the next one takes the copy. The macOS builds have a setter that copies the
/// element into its frame too, but sets a style there before it hands it on.
fn moves_on(isa: Isa, head: &[Step]) -> Option<usize> {
    let (to, len, this) = (isa.arg(0)?, isa.arg(2)?, isa.slot_arg(0)?);
    let mut copy = None;
    let mut taken = None;
    flow::walk(isa, head, |_, step, regs| {
        if !flow::calls(step) || taken.is_some() {
            return;
        }
        let val = |reg: Reg| regs[usize::from(reg)];
        match (copy, val(to), val(len)) {
            (None, Val::Stack(at), Val::Imm(size)) => copy = Some((at, usize::try_from(size).ok())),
            (None, ..) => taken = Some(None),
            (Some((at, size)), ..) => taken = Some(size.filter(|_| val(this) == Val::Stack(at))),
        }
    });
    taken.flatten()
}

/// The size of the object `func` copies, the last constant it loads as a third argument.
fn moved_size(ix: &Index<'_>, func: usize) -> Option<usize> {
    let size_arg = ix.isa.arg(2)?;
    ix.func(func)
        .ok()?
        .steps()
        .iter()
        .rev()
        .find_map(|step| match step.op {
            Op::Imm { reg, value } if reg == size_arg => usize::try_from(value).ok(),
            _ => None,
        })
        .filter(|size| (0x100..0x1000).contains(size))
}

/// The boxed field the style setter `setter` loads from the element it takes.
fn style_field(ix: &Index<'_>, setter: usize) -> Option<usize> {
    const HEAD: usize = 16;
    let (first, second) = (ix.isa.arg(0)?, ix.isa.arg(1)?);
    ix.func(setter)
        .ok()?
        .head(HEAD)
        .iter()
        .find_map(|step| match step.op {
            Op::Load {
                base,
                offset,
                size: 8,
                ..
            } if (base == first || base == second) && (0x100..0x800).contains(&offset) => {
                usize::try_from(offset).ok()
            }
            _ => None,
        })
}

/// The boxed field the style setter `setter` loads from the copy of the element, `size` bytes, it
/// makes in its frame first: the only kind of setter the icons' draws call on macOS Canary
/// 2.0.102263.
fn framed_field(ix: &Index<'_>, setter: usize, size: usize) -> Option<usize> {
    let (to, len) = (ix.isa.arg(0)?, ix.isa.arg(2)?);
    let mut copy = None;
    let mut found = None;
    flow::walk(ix.isa, &ix.func(setter).ok()?.steps(), |_, step, regs| {
        let val = |reg: Reg| regs[usize::from(reg)];
        if flow::calls(step) {
            if let (None, Val::Stack(at), Val::Imm(len)) = (copy, val(to), val(len))
                && usize::try_from(len) == Ok(size)
            {
                copy = Some(at);
            }
        } else if let Op::Load {
            base,
            offset,
            size: 8,
            ..
        } = step.op
            && found.is_none()
            && let (Some(copy), Val::Stack(at)) = (copy, val(base))
        {
            found = usize::try_from(at + offset - copy)
                .ok()
                .filter(|field| (0x100..0x800).contains(field) && field + 8 <= size);
        }
    });
    found
}

/// Discord's asset loader, `(sret, path ptr, path len) -> Option<Vec<u8>>`.
///
/// It ends at the bundle holding `BUNDLED_SVG`. The bundle sorts records
/// `{path ptr, path len, index}`; its descriptor points at their start, and the
/// loader loads the descriptor. ELF images also hold the descriptor's address
/// as relocation addends, which no code loads.
///
/// Stable 2.0.101989 bundles paths with a colon (`conjure:home`), so where no
/// descriptor points at the records' start as first walked, the walk back is
/// made again letting colons through.
pub fn asset_load(ix: &Index<'_>) -> Found<usize> {
    asset_load_with(ix, b"/._-").or_else(|why| {
        asset_load_with(ix, b"/._-:").map_err(|colon| format!("{why}; with colons: {colon}"))
    })
}

/// [`asset_load`] with `extra` the bytes a record's path may hold besides
/// letters and digits.
fn asset_load_with(ix: &Index<'_>, extra: &[u8]) -> Found<usize> {
    let image = ix.image;
    let record = |slot: usize| {
        let ptr = image.read_usize(slot)?;
        let len = image.read_usize(slot + 8)?;
        let index = image.read_usize(slot + 16)?;
        let path = image
            .read(ptr, len)
            .filter(|_| (3..=200).contains(&len) && index < 100_000)?;
        path.iter()
            .all(|byte| byte.is_ascii_alphanumeric() || extra.contains(byte))
            .then_some(())
    };
    let mut slots = ix
        .text(BUNDLED_SVG)
        .into_iter()
        .flat_map(|string| image.pointers_to(string))
        .filter(|&slot| {
            image.read_usize(slot + 8) == Some(BUNDLED_SVG.len()) && record(slot).is_some()
        })
        .collect::<Vec<_>>();
    slots.dedup();
    let mut start = one("bundled SVG record", &slots)?;
    while let Some(previous) = start.checked_sub(24)
        && record(previous).is_some()
    {
        start = previous;
    }
    let descriptors = image
        .pointers_to(start)
        .into_iter()
        .filter(|&descriptor| !ix.loaders(descriptor..descriptor + 1).is_empty())
        .collect::<Vec<_>>();
    let descriptor = one("asset bundle", &descriptors)?;
    // The bundle's iterator loads the descriptor too, but never branches; the
    // loader searches the sorted records.
    let loaders = ix.loaders(descriptor..descriptor + 1).filter(|func| {
        func.steps()
            .iter()
            .any(|step| matches!(step.op, Op::Branch(_)))
    });
    Ok(loaders.one("asset loader")?.start)
}

/// Where the client asks for a bundled icon and where it reads one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct BundledIcons {
    /// [`asset_load`].
    pub load: usize,
    /// [`SvgBuilders::path`].
    pub path: usize,
}

/// Locates [`BundledIcons`], both functions a detour can go on.
pub fn bundled_icons(ix: &Index<'_>) -> Found<BundledIcons> {
    let load = asset_load(ix)?;
    let path = svg_builders(ix)?.path;
    if load == path {
        return Err("the asset loader and Svg::path are one function".to_owned());
    }
    for func in [load, path] {
        crate::locate::hookable(ix, func)?;
    }
    Ok(BundledIcons { load, path })
}

/// What [`svg_layout`] finds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SvgLayout {
    /// `Svg`'s layout: `(window, global_id, app, svg)`, run with the `Svg`'s
    /// own ID on the window's stack and before its style is read.
    pub layout: usize,
    /// [`SvgBuilders::style_box`].
    pub style_box: usize,
}

/// Locates [`SvgLayout`] (third-party code, EUPL-1.2: see LICENSES/).
///
/// `Svg`'s `request_layout` clears the phase byte after the `Svg`
/// (`SvgBuilders::size` in) and sets it to `RequestLayout`, 1, where
/// `prepaint` sets 3. It calls, through a thunk that reorders the arguments,
/// this `window.rs` function, which keeps the window and the `Svg`. Another
/// element of the same size calls it too. The thunk is an outlined stub on
/// arm64, which [`Func::calls`] sees through, and a function of its own on
/// x86-64.
#[cfg(desktop_locators)]
pub fn svg_layout(ix: &Index<'_>, svg: &SvgBuilders) -> Found<SvgLayout> {
    use crate::index::{Func, Step, Value, flow::Val, op};
    use crate::locate::{kept, passes_on, regs_of, selectable::holders};
    const HEAD: usize = 24;
    /// Bytes a thunk's moves and jump take.
    const THUNK: usize = 32;
    let this = ix.isa.arg(0).ok_or("no first argument register")?;
    let size = isize::try_from(svg.size).map_err(|err| err.to_string())?;
    let requests = ix
        .heads(HEAD, |head| {
            head.iter().any(|step| {
                matches!(step.op, Op::Store { base, offset, size: 1, .. } if base == this && offset == size)
            })
        })
        .filter(|func| {
            let steps = func.steps();
            let held = holders(ix.isa, &steps, this);
            let regs = regs_of(ix, &steps);
            steps.iter().zip(held).zip(regs).any(|((step, set), regs)| {
                let Op::Store {
                    value, base, offset, ..
                } = step.op
                else {
                    return false;
                };
                let value = match value {
                    Value::Imm(value) => Val::Imm(value),
                    Value::Reg(reg) => regs[usize::from(reg)],
                };
                offset == size && set & 1 << base != 0 && value == Val::Imm(1)
            })
        });
    // A Windows thunk is a leaf with no unwind entry and padding after its
    // jump, so it is read from the call to its jump.
    let through = |call: usize| {
        let mut steps = op::decode(ix.image, ix.isa, call, call + THUNK);
        steps.truncate(
            steps
                .iter()
                .position(|step| matches!(step.op, Op::Jump(_)))
                .map_or(0, |at| at + 1),
        );
        match steps.split_last() {
            Some((
                Step {
                    op: Op::Jump(tail), ..
                },
                moves,
            )) if moves.iter().all(|step| {
                matches!(step.op, Op::Move { .. })
                    || matches!(step.op, Op::Load { base, .. } if base == ix.isa.sp())
            }) =>
            {
                *tail
            }
            _ => call,
        }
    };
    let window = ix.source("src/window.rs");
    let mut found = requests
        .iter()
        .flat_map(Func::calls)
        .map(through)
        .filter(|&call| {
            window
                .iter()
                .any(|func| func.start == call && kept(ix, func, 3, HEAD))
        })
        .collect::<Vec<_>>();
    found.sort_unstable();
    found.dedup();
    let layout = one("Svg's layout", &found)?;
    passes_on(ix, &ix.func(layout)?)?;
    Ok(SvgLayout {
        layout,
        style_box: svg.style_box,
    })
}

#[cfg(all(test, desktop_locators))]
mod tests {
    use super::*;
    use crate::{
        image::Format,
        index::{
            op,
            test_image::{BASE, image},
        },
    };

    const WIN64: Isa = Isa::X86_64 { win64: true };

    fn steps(code: &[&[u8]]) -> Vec<Step> {
        let mut code = code.concat();
        let end = BASE + code.len();
        code.resize(0x800, 0xcc);
        op::decode(&image(Format::Pe, code), WIN64, BASE, end)
    }

    /// A call to `BASE + to` from `BASE + at`.
    fn call(at: usize, to: usize) -> [u8; 5] {
        let by = i32::try_from(to).unwrap() - i32::try_from(at + 5).unwrap();
        let [a, b, c, d] = by.to_le_bytes();
        [0xe8, a, b, c, d]
    }

    #[test]
    fn an_icon_is_followed_from_its_maker_to_what_takes_it() {
        const ICON: usize = BASE + 0x700;
        let draws = |given: u8| {
            let mut load = vec![0x4c, 0x8d, 0x05]; // lea r8, [rip + ICON]
            load.extend(0x6e8_u32.to_le_bytes());
            let steps = steps(&[
                &[0x48, 0x81, 0xec, 0x80, 0x00, 0x00, 0x00], // sub rsp, 80h
                &[0x48, 0x8d, 0x4c, 0x24, 0x20],             // lea rcx, [rsp+20h]
                &call(0x0c, 0x200),
                &load,
                &[0x48, 0x8d, 0x4c, 0x24, 0x40], // lea rcx, [rsp+40h]
                &[0x48, 0x8d, 0x54, 0x24, given], // lea rdx, [rsp+given]
                &[0x41, 0xb9, 0x08, 0x00, 0x00, 0x00], // mov r9d, 8
                &call(0x28, 0x300),
                &[0x48, 0x8d, 0x4c, 0x24, 0x60], // lea rcx, [rsp+60h]
                &[0x48, 0x8d, 0x54, 0x24, 0x40], // lea rdx, [rsp+40h]
                &call(0x37, 0x400),
                &[0x48, 0x89, 0xd9],             // mov rcx, rbx
                &[0x48, 0x8d, 0x54, 0x24, 0x60], // lea rdx, [rsp+60h]
                &call(0x44, 0x500),
            ]);
            path_draws(WIN64, &steps, |at, len| (at, len) == (ICON, 8)).unwrap()
        };
        let [new, path, set, any] = [0x200, 0x300, 0x400, 0x500].map(|at| BASE + at);
        assert_eq!(draws(0x20), [((new, path), vec![set, any])]);
        // The path goes with an object the call before did not make.
        assert_eq!(draws(0x30), []);
    }

    #[test]
    fn into_any_hands_its_copy_on_at_once() {
        const COPY: &[u8] = &[
            0x48, 0x89, 0xce, // mov rsi, rcx
            0x48, 0x8d, 0x7c, 0x24, 0x20, // lea rdi, [rsp+20h]
            0x41, 0xb8, 0xa8, 0x05, 0x00, 0x00, // mov r8d, 5A8h
            0x48, 0x89, 0xf9, // mov rcx, rdi
        ];
        let size = |next: &[u8]| {
            let at = COPY.len() + 5 + next.len();
            let steps = steps(&[COPY, &call(COPY.len(), 0x200), next, &call(at, 0x300)]);
            moves_on(WIN64, &steps)
        };
        // mov rcx, rsi; mov rdx, rdi.
        assert_eq!(size(&[0x48, 0x89, 0xf1, 0x48, 0x89, 0xfa]), Some(0x5a8));
        // mov rcx, rsi; mov rdx, rbx: a setter that works out its style first.
        assert_eq!(size(&[0x48, 0x89, 0xf1, 0x48, 0x89, 0xda]), None);
        // mov rcx, rsi; call: a setter that copies the element into its result.
        let direct = steps(&[
            &[0x41, 0xb8, 0xa8, 0x05, 0x00, 0x00, 0x48, 0x89, 0xf1],
            &call(9, 0x200),
        ]);
        assert_eq!(moves_on(WIN64, &direct), None);
    }
}
