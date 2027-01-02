//! `backdrop-filter: blur(<length>)` on a container: its own box blurs what lies behind it, inside
//! its corners.
//!
//! Discord's GPUI keeps effect layers in its scene between a push and a pop
//! ([`phoecord_sigs::locate::effects`]). A layer pushed around the container's background quad,
//! with a backdrop blur and no blur of its content, has the quad composited over a blurred copy of
//! what was painted before it. The rule is matched as the quad is painted, where the window's ID
//! stack holds the IDs alone, so its selector has to be one of IDs (the reader refuses others).
//!
//! Third-party code (EUPL-1.2): see LICENSES/.

use super::FOUND;
use super::layout::at_zoom;
use super::paint::{QUAD, Quad};
use super::path::{DEEPEST, Stack};
use crate::theme::elements::Sheet;
use crate::theme::elements::props::{Len, Prop};
use crate::theme::elements::selector::{Level, NameSet, Target};
use phoecord_sigs::locate::effects::LAYER;
use std::cell::RefCell;

/// The effect layer's radius is in logical pixels, which GPUI scales to the device's. Its kernel
/// is wider than a CSS blur of the same length: a sixth of the CSS length looks the same.
const CSS_RADIUS_SCALE: f32 = 1.0 / 6.0;

/// `EffectLayer`'s fields, in bytes from its start.
const TAG: usize = 0x00;
const RADIUS: usize = 0x04;
const CORNERS: usize = 0x08;
const MASK_KIND: usize = 0x18;
const BOUNDS: usize = 0x80;
const MASK: usize = 0x90;
const OPACITY: usize = 0xa0;
const CONTENT_BLUR: usize = 0xa4;
const SATURATION: usize = 0xa8;
const BRIGHTNESS: usize = 0xac;
const SUPPORT: usize = 0xb0;
const PADDING: usize = 0xb4;

/// The layer with a backdrop blur.
const BACKDROP: u32 = 1;
/// The most windows a display's scale factor can be: anything else was not read right.
const SCALES: std::ops::RangeInclusive<f32> = 0.25..=8.0;

/// `Scene::push_effect_layer(&mut scene, &EffectLayer)`.
type PushFn = unsafe extern "C-unwind" fn(usize, *const u8);
/// `Scene::pop_effect_layer(&mut scene)`.
type PopFn = unsafe extern "C-unwind" fn(usize);

/// A layer to push around the quad about to be painted.
pub(super) struct Open {
    scene: usize,
    push: usize,
    pop: usize,
    layer: [u8; LAYER],
}

thread_local! {
    /// The last blur matched, for a generation of the rules and the names on the stack.
    static MEMO: RefCell<Memo> = const { RefCell::new(Memo::new()) };
}

struct Memo {
    sheet: u64,
    names: Vec<Box<[u8]>>,
    length: Option<Len>,
}

impl Memo {
    const fn new() -> Self {
        Self {
            sheet: 0,
            names: Vec::new(),
            length: None,
        }
    }
}

/// Whether `prop` blurs a backdrop.
pub(super) fn blurs(prop: &Prop) -> bool {
    matches!(prop, Prop::BackdropFilter(Len::Px(px) | Len::Dpx(px)) if *px > 0.0)
}

/// Whether any rule of `sheet` blurs a backdrop, which needs the quad's hook.
pub(super) fn wanted(sheet: &Sheet) -> bool {
    sheet.rules.iter().any(|rule| rule.props.iter().any(blurs))
}

/// The layer for the quad `paint_quad` is about to paint with the arguments `x`, when a rule for
/// the IDs on the stack blurs its backdrop and the quad has a background to paint.
///
/// # Safety
/// `x` are the arguments of `Window::paint_quad`: a live window and its `&PaintQuad`.
pub(super) unsafe fn open(x: &[usize; 8]) -> Option<Open> {
    let window = x[0];
    let sheet = super::sheet(|_| true).filter(|sheet| sheet.blur)?;
    let found = FOUND.get()?;
    let paints = found.rules.paints.as_ref().ok()?;
    let effects = found.rules.effects.as_ref().ok()?;
    let scale_at = paints.scale?;
    let quad_at = *x.get(paints.subject[QUAD])?;
    if window == 0 || quad_at == 0 {
        return None;
    }
    // SAFETY: the window being painted.
    let stack = unsafe { found.stack(window) }?;
    let length = blur_length(&sheet, sheet.generation, stack)?;
    // SAFETY: the `&PaintQuad` this call paints, of the shape `paints` read.
    let quad = unsafe { Quad::read(quad_at as *const u8, &paints.shape) };
    if !quad.filled() {
        return None;
    }
    let [left, top, width, height] = quad.get(paints.shape.bounds);
    if width <= 0.0 || height <= 0.0 {
        return None;
    }
    // SAFETY: the window's field the quad's bounds are scaled by, and the window is live.
    let scale = unsafe {
        (window as *const u8)
            .add(scale_at)
            .cast::<f32>()
            .read_unaligned()
    };
    if !scale.is_finite() || !SCALES.contains(&scale) {
        return None;
    }
    let radius = effect_radius(length)?;
    let bounds = snapped([left, top, width, height], scale);
    let limit = bounds[2].min(bounds[3]) * 0.5;
    let corners = quad
        .get(paints.shape.corner_radii)
        .map(|corner| (corner * scale).clamp(0.0, limit));
    // SAFETY: the live window, and the content masks' field `paints` read.
    let mask = unsafe { content_mask(paints.clips, window, scale) }.unwrap_or(bounds);
    if !overlaps(bounds, mask) {
        return None;
    }
    Some(Open {
        scene: window.checked_add(effects.scene)?,
        push: effects.push,
        pop: effects.pop,
        layer: encode(radius, corners, bounds, mask),
    })
}

impl Open {
    /// Pushes the layer: what is painted until [`Open::pop`] is composited over the blur.
    ///
    /// # Safety
    /// The window [`open`] read is being painted, before its quad.
    pub(super) unsafe fn push(&self) {
        // SAFETY: the client's push, with its live scene and a whole `EffectLayer` for the call.
        unsafe { std::mem::transmute::<usize, PushFn>(self.push)(self.scene, self.layer.as_ptr()) }
    }

    /// Pops the layer [`Open::push`] pushed.
    ///
    /// # Safety
    /// Right after the quad was painted inside the pushed layer.
    pub(super) unsafe fn pop(&self) {
        // SAFETY: the client's pop, of the scene a layer was pushed on.
        unsafe { std::mem::transmute::<usize, PopFn>(self.pop)(self.scene) }
    }
}

/// The layer's radius for a CSS blur length: `px` follow Discord's zoom, `dpx` do not.
fn effect_radius(length: Len) -> Option<f32> {
    let logical = match length {
        Len::Px(px) => at_zoom(px),
        Len::Dpx(px) => px,
        Len::Fraction(_) | Len::Auto => return None,
    };
    (logical > 0.0).then_some(logical * CSS_RADIUS_SCALE)
}

/// The last blur of a rule for the names on `stack`, as a container's own (`none` is zero),
/// remembered for a generation of the rules and those names.
fn blur_length(sheet: &Sheet, generation: u64, stack: Stack<'_>) -> Option<Len> {
    let names = || stack.names(0).take(DEEPEST);
    MEMO.try_with(|memo| {
        let mut memo = memo.try_borrow_mut().ok()?;
        if memo.sheet == generation && names().eq(memo.names.iter().map(|name| &**name)) {
            return memo.length;
        }
        let mut present = NameSet::default();
        names().for_each(|name| present.insert_name(name));
        let mut path = names()
            .map(|name| Level {
                name,
                target: Target::Div,
                ..Level::EMPTY
            })
            .collect::<Vec<_>>();
        let length = match path.last_mut() {
            Some(last) => {
                last.container = true;
                let name = last.name;
                sheet
                    .index
                    .candidates(name)
                    .filter_map(|number| {
                        let rule = &sheet.rules[number as usize];
                        let matches =
                            present.contains(&rule.required) && rule.selector.matches(&path);
                        matches.then(|| {
                            rule.props.iter().rev().find_map(|prop| match prop {
                                Prop::BackdropFilter(length) => Some(*length),
                                _ => None,
                            })
                        })?
                    })
                    .last()
            }
            None => None,
        };
        memo.sheet = generation;
        memo.names = names().map(Box::from).collect();
        memo.length = length;
        length
    })
    .ok()
    .flatten()
}

/// `bounds` (left, top, width, height) in device pixels, the near edges down and the far ones up,
/// so the layer covers every pixel the quad does.
fn snapped([left, top, width, height]: [f32; 4], scale: f32) -> [f32; 4] {
    let (x, y) = ((left * scale).floor(), (top * scale).floor());
    let right = ((left + width) * scale).ceil();
    let bottom = ((top + height) * scale).ceil();
    [x, y, right - x, bottom - y]
}

/// Whether two boxes of device pixels overlap.
fn overlaps(a: [f32; 4], b: [f32; 4]) -> bool {
    b[2] > 0.0
        && b[3] > 0.0
        && a[0] < b[0] + b[2]
        && b[0] < a[0] + a[2]
        && a[1] < b[1] + b[3]
        && b[1] < a[1] + a[3]
}

/// The window's last content mask in device pixels, when its stack of them is known.
///
/// # Safety
/// `window` is the live window being painted, and `offset` the field of its content masks.
unsafe fn content_mask(offset: Option<usize>, window: usize, scale: f32) -> Option<[f32; 4]> {
    let at = window.checked_add(offset?)?;
    // SAFETY: the live window's `Vec` of content masks: its capacity, pointer and length.
    let [cap, masks, len] = unsafe { ((at - 8) as *const [usize; 3]).read_unaligned() };
    if masks == 0 || !masks.is_multiple_of(4) || len == 0 || len > cap || len > DEEPEST {
        return None;
    }
    // SAFETY: the last of the masks, 16 bytes each, in logical pixels.
    let mask = unsafe { (masks as *const [f32; 4]).add(len - 1).read_unaligned() };
    let mask = mask.map(|value| value * scale);
    (mask.iter().all(|value| value.is_finite()) && mask[2] > 0.0 && mask[3] > 0.0).then_some(mask)
}

/// An `EffectLayer` that blurs the backdrop by `radius` inside `bounds` with `corners`, clipped to
/// `mask`, and leaves what is painted in it as it is.
fn encode(radius: f32, corners: [f32; 4], bounds: [f32; 4], mask: [f32; 4]) -> [u8; LAYER] {
    let mut layer = [0u8; LAYER];
    let mut put = |at: usize, value: f32| layer[at..at + 4].copy_from_slice(&value.to_ne_bytes());
    put(RADIUS, radius);
    for (index, corner) in corners.into_iter().enumerate() {
        put(CORNERS + index * 4, corner);
    }
    for index in 0..4 {
        put(BOUNDS + index * 4, bounds[index]);
        put(MASK + index * 4, mask[index]);
    }
    put(OPACITY, 1.0);
    // No blur of the content keeps the layer on the backdrop's path.
    put(CONTENT_BLUR, 0.0);
    put(SATURATION, 1.0);
    put(BRIGHTNESS, 1.0);
    put(SUPPORT, 0.0);
    put(PADDING, 0.0);
    layer[TAG..TAG + 4].copy_from_slice(&BACKDROP.to_ne_bytes());
    layer[MASK_KIND..MASK_KIND + 4].copy_from_slice(&u32::MAX.to_ne_bytes());
    layer
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hooks::element_rules::path::tests::stack as stack_bytes;
    use crate::theme::elements::tests::read_css;

    #[test]
    fn a_blur_is_matched_by_ids_and_the_last_rule_wins() {
        let sheet = read_css(
            "#b { backdrop-filter: blur(2px); }\n#a #b { backdrop-filter: blur(8px); }\n#c { \
             backdrop-filter: none; }",
        )
        .dark;
        let length = |names: &[Option<&'static str>]| {
            let bytes = stack_bytes(names);
            blur_length(&sheet, 1, Stack::new(&bytes))
        };
        assert_eq!(length(&[Some("a"), Some("b")]), Some(Len::Px(8.0)));
        assert_eq!(length(&[Some("x"), Some("b")]), Some(Len::Px(2.0)));
        assert_eq!(length(&[Some("a"), Some("c")]), Some(Len::Px(0.0)));
        assert_eq!(length(&[Some("other")]), None);
        assert!(wanted(&sheet));
    }

    #[test]
    fn a_css_length_is_a_sixth_for_the_layer_and_zero_is_none() {
        let px = effect_radius(Len::Dpx(30.0)).unwrap();
        assert!((px - 5.0).abs() < 1e-5);
        assert_eq!(effect_radius(Len::Dpx(0.0)), None);
        assert_eq!(effect_radius(Len::Auto), None);
    }

    fn at(layer: &[u8; LAYER], at: usize) -> f32 {
        f32::from_ne_bytes(layer[at..at + 4].try_into().unwrap())
    }

    #[test]
    fn the_layer_blurs_the_backdrop_in_snapped_bounds_and_not_its_content() {
        let bounds = snapped([10.2, 20.7, 100.4, 50.1], 1.5);
        assert_eq!(bounds, [15.0, 31.0, 151.0, 76.0]);
        assert!(overlaps(bounds, [0.0, 0.0, 200.0, 200.0]));
        assert!(!overlaps(bounds, [200.0, 0.0, 50.0, 50.0]));
        let mask = [0.0, 0.0, 200.0, 200.0];
        let corners = [8.0, 38.0, 0.0, 20.0];
        let layer = encode(5.0, corners, bounds, mask);
        assert_eq!(u32::from_ne_bytes(layer[..4].try_into().unwrap()), BACKDROP);
        assert_eq!(at(&layer, RADIUS), 5.0);
        assert_eq!(
            u32::from_ne_bytes(layer[MASK_KIND..MASK_KIND + 4].try_into().unwrap()),
            u32::MAX
        );
        for (field, value) in [
            (OPACITY, 1.0),
            (CONTENT_BLUR, 0.0),
            (SATURATION, 1.0),
            (BRIGHTNESS, 1.0),
            (SUPPORT, 0.0),
            (PADDING, 0.0),
        ] {
            assert_eq!(at(&layer, field), value);
        }
        for index in 0..4 {
            assert_eq!(at(&layer, CORNERS + index * 4), corners[index]);
            assert_eq!(at(&layer, BOUNDS + index * 4), bounds[index]);
            assert_eq!(at(&layer, MASK + index * 4), mask[index]);
        }
    }
}
