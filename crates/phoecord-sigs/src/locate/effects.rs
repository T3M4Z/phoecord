//! Where Discord's GPUI pushes and pops an effect layer in its scene, and where `Window` keeps the
//! scene: what a theme's `backdrop-filter: blur(...)` paints a container's box through.
//!
//! Discord's GPUI has effect layers of its own (`discord_render_effects.rs`, with a renderer for
//! each platform): what is painted between a push and a pop is composited over a blurred copy of
//! what lies behind it.
//!
//! Third-party code (EUPL-1.2): see LICENSES/.

use std::collections::{HashMap, HashSet};

use crate::{
    Found,
    index::{Func, Index, Op},
    locate::{copies, paint::Paints, regs_of},
    one,
};

/// What [`effects`] finds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Effects {
    /// Where `Window` keeps its scene.
    pub scene: usize,
    /// `Scene::push_effect_layer(&mut scene, &EffectLayer)`.
    pub push: usize,
    /// `Scene::pop_effect_layer(&mut scene)`.
    pub pop: usize,
}

/// How many bytes an `EffectLayer` takes: the push copies one whole into the scene.
pub const LAYER: usize = 0xb8;

/// Locates [`Effects`].
///
/// `paint_quad` reaches the scene through the window by one offset on every path that inserts a
/// primitive, while each of the window's own fields is read once. The push is the one function
/// that can panic both in `discord_render_effects.rs` and in `discord_layer_transforms.rs` and
/// copies a whole [`LAYER`]-byte `EffectLayer`. Whatever pushes a layer pops it again: the pop is
/// the other function of `discord_render_effects.rs` that most of the push's callers call, at
/// least half of them, and it takes the scene alone. (Up to Stable 2.0.102170 the scene's paint of
/// a layer can panic in `src/scene.rs` too; since Canary 2.0.102280 it does not.)
pub fn effects(ix: &Index<'_>, paints: &Paints) -> Found<Effects> {
    let quad = ix.func(paints.quad)?;
    let scene = scene_offset(ix, &quad)?;
    let starts = |suffix: &str| {
        ix.source(suffix)
            .iter()
            .map(|func| func.start)
            .collect::<HashSet<_>>()
    };
    let render = starts("discord_render_effects.rs");
    let transforms = starts("discord_layer_transforms.rs");
    let mut push = render
        .intersection(&transforms)
        .copied()
        .filter(|&start| ix.func(start).is_ok_and(|func| copies_layer(ix, &func)))
        .collect::<Vec<_>>();
    push.sort_unstable();
    let push = one("the scene's effect layer push", &push)?;
    let callers = ix.func(push)?.callers();
    let mut called = HashMap::<usize, usize>::new();
    for caller in callers.iter() {
        let mut calls = caller.calls();
        calls.sort_unstable();
        calls.dedup();
        for call in calls {
            if call != push && render.contains(&call) {
                *called.entry(call).or_default() += 1;
            }
        }
    }
    let most = called.values().copied().max().unwrap_or(0);
    if most == 0 || 2 * most < callers.len() {
        return Err(format!(
            "no effect layer pop: {most} of the push's {} callers call one",
            callers.len()
        ));
    }
    let mut pop = called
        .into_iter()
        .filter(|&(_, count)| count == most)
        .map(|(start, _)| start)
        .filter(|&start| {
            ix.func(start)
                .is_ok_and(|func| crate::locate::paint::reads(ix, &func.steps(), 1) == (0, false))
        })
        .collect::<Vec<_>>();
    pop.sort_unstable();
    let pop = one("the scene's effect layer pop", &pop)?;
    Ok(Effects { scene, push, pop })
}

/// The offset `paint_quad` adds to the window more than once, off another register than the
/// stack's: the scene's.
fn scene_offset(ix: &Index<'_>, quad: &Func<'_>) -> Found<usize> {
    let sp = ix.isa.sp();
    let mut counts = HashMap::<usize, usize>::new();
    for step in quad.steps() {
        if let Op::Offset { base, offset, .. } = step.op
            && base != sp
            && offset >= 16
            && let Ok(offset) = usize::try_from(offset)
        {
            *counts.entry(offset).or_default() += 1;
        }
    }
    let mut found = counts
        .into_iter()
        .filter_map(|(offset, count)| (count > 1).then_some(offset))
        .collect::<Vec<_>>();
    found.sort_unstable();
    one("the window's scene", &found)
}

fn copies_layer(ix: &Index<'_>, func: &Func<'_>) -> bool {
    let steps = func.steps();
    let regs = regs_of(ix, &steps);
    copies(ix, &steps, &regs)
        .iter()
        .any(|copy| copy.len == LAYER)
}

#[cfg(test)]
mod tests {
    use super::scene_offset;
    use crate::index::test_image::{BASE, arm64};

    #[test]
    fn the_scene_is_the_window_offset_paint_quad_adds_more_than_once() {
        let add = |rd: u32, rn: u32, imm: u32| 0x9100_0000 | (imm << 10) | (rn << 5) | rd;
        arm64(
            &[
                add(1, 0, 0xdf8),
                add(2, 0, 0xdf8),
                add(3, 0, 4),
                0xD65F_03C0,
            ],
            |ix| {
                assert_eq!(scene_offset(ix, &ix.func(BASE).unwrap()), Ok(0xdf8));
            },
        );
        arm64(&[add(1, 0, 0xdf8), add(3, 0, 4), 0xD65F_03C0], |ix| {
            assert!(scene_offset(ix, &ix.func(BASE).unwrap()).is_err());
        });
    }
}
