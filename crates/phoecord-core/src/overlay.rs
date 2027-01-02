//! What a package plugin may put over the client's window: the mouse's place in it and small
//! pictures (`Host::pointer`, `Host::sprite_image`, `Host::sprite_show`, `Host::sprite_hide`).

/// Pictures one plugin may keep.
pub const MAX_IMAGES: usize = 8;
/// The bytes of one picture's file.
pub const MAX_IMAGE_BYTES: usize = 256 * 1024;
/// The widest and tallest picture, in its own pixels.
pub const MAX_IMAGE_SIDE: u32 = 1024;
/// Sprites one plugin may show at once.
pub const MAX_SPRITES: usize = 8;
/// The widest and tallest piece one sprite shows, in the picture's pixels.
pub const MAX_CUT: u32 = 256;
/// A sprite that was not shown again for this long is taken away, so that a plugin that was
/// switched off, reloaded or stopped leaves nothing on the window.
pub const SPRITE_LIFE_SECONDS: u64 = 10;

/// The mouse over the client's window, in its logical pixels from the top left of what it draws.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pointer {
    pub x: f64,
    pub y: f64,
    /// The window's size, in the same pixels.
    pub width: f64,
    pub height: f64,
}

/// One small picture over the client's window.
#[derive(Clone, Debug, PartialEq)]
pub struct Sprite {
    /// The name given to `Host::sprite_image`.
    pub image: String,
    /// The top left corner, in the window's logical pixels.
    pub x: f64,
    pub y: f64,
    /// The piece of the picture shown: x, y, width, height; a width or height of 0 is the rest
    /// of the picture.
    pub cut: [u32; 4],
    /// The size of one picture pixel in logical pixels, 0.25 to 4.
    pub scale: f64,
}

impl Sprite {
    /// The sprite, if its numbers can be drawn.
    pub fn checked(self) -> Result<Sprite, String> {
        check_name(&self.image)?;
        let finite = self.x.is_finite() && self.y.is_finite();
        if !finite || self.x.abs() > 100_000.0 || self.y.abs() > 100_000.0 {
            return Err("a sprite's place is out of range".into());
        }
        if !(0.25..=4.0).contains(&self.scale) {
            return Err("a sprite's scale is 0.25 to 4".into());
        }
        if self.cut[2] > MAX_CUT || self.cut[3] > MAX_CUT {
            return Err(format!(
                "a sprite shows at most {MAX_CUT} by {MAX_CUT} pixels"
            ));
        }
        Ok(self)
    }
}

/// A picture's or a sprite's name: 1 to 32 of `a-z`, `0-9`, `_` and `-`. It names a file.
pub fn check_name(name: &str) -> Result<(), String> {
    let ok = (1..=32).contains(&name.len())
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b'-'));
    if ok {
        Ok(())
    } else {
        Err("a name is 1 to 32 of a-z, 0-9, _ and -".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sprite() -> Sprite {
        Sprite {
            image: "cat".into(),
            x: 10.0,
            y: 20.0,
            cut: [0, 0, 32, 32],
            scale: 1.0,
        }
    }

    #[test]
    fn only_drawable_sprites_pass() {
        assert!(sprite().checked().is_ok());
        assert!(
            Sprite {
                x: f64::NAN,
                ..sprite()
            }
            .checked()
            .is_err()
        );
        assert!(
            Sprite {
                scale: 8.0,
                ..sprite()
            }
            .checked()
            .is_err()
        );
        assert!(
            Sprite {
                cut: [0, 0, 257, 1],
                ..sprite()
            }
            .checked()
            .is_err()
        );
        assert!(
            Sprite {
                image: "../x".into(),
                ..sprite()
            }
            .checked()
            .is_err()
        );
    }
}
