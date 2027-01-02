//! The limits of a video backdrop: how large a file and a frame may be, and how often a frame is
//! shown.

use std::path::Path;
use std::time::Duration;

/// The largest video file opened.
pub const MAX_VIDEO_FILE: u64 = 500 * 1024 * 1024;
/// The largest frame shown; a larger video is scaled down to fit.
pub const MAX_VIDEO_WIDTH: u32 = 1920;
pub const MAX_VIDEO_HEIGHT: u32 = 1080;
/// The most frames of a video shown in a second.
pub const VIDEO_FPS: u32 = 30;
/// The file kinds offered and listed.
pub const EXTENSIONS: [&str; 4] = ["mp4", "webm", "mov", "m4v"];

/// Whether the name is that of a video PhoeCord opens.
pub fn is_video(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| EXTENSIONS.iter().any(|k| e.eq_ignore_ascii_case(k)))
}

/// Why a file of `len` bytes is not opened.
pub fn check_file(len: u64) -> Result<(), String> {
    if len > MAX_VIDEO_FILE {
        return Err(format!("larger than {} MB", MAX_VIDEO_FILE / 1024 / 1024));
    }
    Ok(())
}

/// The size a frame of `width` by `height` is decoded at: its own, or scaled down to fit the
/// limit (a portrait video fits it turned), with both sides even.
pub fn fitted(width: u32, height: u32) -> (u32, u32) {
    let (long, short) = (width.max(height), width.min(height));
    let scale = (f64::from(MAX_VIDEO_WIDTH) / f64::from(long.max(1)))
        .min(f64::from(MAX_VIDEO_HEIGHT) / f64::from(short.max(1)))
        .min(1.0);
    let even = |n: u32| ((f64::from(n) * scale).round() as u32 & !1).max(2);
    (even(width), even(height))
}

/// The most frames a second a video is shown at when the settings ask for `fps`.
pub fn fps(asked: u32) -> u32 {
    asked.clamp(1, VIDEO_FPS)
}

/// The time a shown frame stays at least, a millisecond under `1/fps`: the times of a file's
/// frames are rounded.
pub fn shortest(asked: u32) -> Duration {
    (Duration::from_secs(1) / fps(asked)).saturating_sub(Duration::from_millis(1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_large_frame_is_scaled_to_fit_and_a_small_one_stays() {
        assert_eq!(fitted(1920, 1080), (1920, 1080));
        assert_eq!(fitted(1280, 720), (1280, 720));
        assert_eq!(fitted(3840, 2160), (1920, 1080));
        assert_eq!(fitted(2560, 1080), (1920, 810));
        assert_eq!(fitted(1080, 1920), (1080, 1920));
        assert_eq!(fitted(2160, 3840), (1080, 1920));
        assert_eq!(fitted(641, 359), (640, 358));
        assert_eq!(fitted(0, 0), (2, 2));
    }

    #[test]
    fn a_video_shows_thirty_frames_a_second_at_most() {
        assert_eq!((fps(60), fps(30), fps(10), fps(0)), (30, 30, 10, 1));
        // Frames of a 60 fps file: two are needed for one shown, one of a 30 fps file.
        let frame = |per_second: f64| Duration::from_secs_f64(1.0 / per_second);
        assert!(frame(60.0) < shortest(30) && frame(60.0) * 2 >= shortest(30));
        assert!(frame(30.0) >= shortest(30));
    }

    #[test]
    fn the_name_and_the_size_say_what_is_opened() {
        for (name, is) in [
            ("a.mp4", true),
            ("b.WebM", true),
            ("c.mov", true),
            ("d.gif", false),
            ("mp4", false),
        ] {
            assert_eq!(is_video(Path::new(name)), is, "{name}");
        }
        assert!(check_file(MAX_VIDEO_FILE).is_ok());
        assert!(
            check_file(MAX_VIDEO_FILE + 1)
                .unwrap_err()
                .contains("500 MB")
        );
    }
}
