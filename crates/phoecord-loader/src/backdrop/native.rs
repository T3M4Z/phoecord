//! The rules of the macOS backdrop ([`super::mac`]) that need no Mac to be checked: which clear
//! of a frame is made transparent, and where a picture lies in a window.

/// `MTLClearColor`: red, green, blue, alpha.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClearColor(pub f64, pub f64, pub f64, pub f64);

/// The colour a render pass is cleared to when the client asks for `asked` while something is
/// shown under its window: nothing instead of opaque black or white, the colours a window's frame
/// starts from. Any other colour is the client's own business.
pub fn cleared(asked: ClearColor) -> Option<ClearColor> {
    let ClearColor(r, g, b, a) = asked;
    let plain = r == g && g == b && (r == 0.0 || r == 1.0);
    (plain && a == 1.0).then_some(ClearColor(0.0, 0.0, 0.0, 0.0))
}

/// The frame `(x, y, width, height)` of a picture of `picture` in a window of `window`, centred:
/// it covers the window, or is shown whole.
pub fn placed(picture: (f64, f64), window: (f64, f64), cover: bool) -> (f64, f64, f64, f64) {
    let (w, h) = picture;
    if w <= 0.0 || h <= 0.0 {
        return (0.0, 0.0, window.0, window.1);
    }
    let (across, down) = (window.0 / w, window.1 / h);
    let scale = if cover {
        across.max(down)
    } else {
        across.min(down)
    };
    let (width, height) = (w * scale, h * scale);
    (
        (window.0 - width) / 2.0,
        (window.1 - height) / 2.0,
        width,
        height,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_opaque_black_or_white_start_is_emptied() {
        let nothing = Some(ClearColor(0.0, 0.0, 0.0, 0.0));
        assert_eq!(cleared(ClearColor(0.0, 0.0, 0.0, 1.0)), nothing);
        assert_eq!(cleared(ClearColor(1.0, 1.0, 1.0, 1.0)), nothing);
        for other in [
            ClearColor(0.0, 0.0, 0.0, 0.0),
            ClearColor(0.5, 0.5, 0.5, 1.0),
            ClearColor(1.0, 0.0, 0.0, 1.0),
        ] {
            assert_eq!(cleared(other), None, "{other:?}");
        }
    }

    #[test]
    fn a_picture_covers_the_window_or_lies_whole_in_it() {
        let (picture, window) = ((200.0, 100.0), (400.0, 400.0));
        assert_eq!(placed(picture, window, true), (-200.0, 0.0, 800.0, 400.0));
        assert_eq!(placed(picture, window, false), (0.0, 100.0, 400.0, 200.0));
        assert_eq!(placed((0.0, 0.0), window, true), (0.0, 0.0, 400.0, 400.0));
    }
}
