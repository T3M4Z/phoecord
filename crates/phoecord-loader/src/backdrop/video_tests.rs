use super::*;
use windows_sys::Win32::Foundation::FILETIME;
use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};

/// The processor time of this process so far, on all cores.
fn processor_time() -> Duration {
    let mut times = [FILETIME::default(); 4];
    let [made, gone, kernel, user] = &mut times;
    // SAFETY: the process is this one and the four out pointers are writable.
    assert!(unsafe { GetProcessTimes(GetCurrentProcess(), made, gone, kernel, user) } != 0);
    let of = |t: &FILETIME| u64::from(t.dwHighDateTime) << 32 | u64::from(t.dwLowDateTime);
    Duration::from_nanos((of(kernel) + of(user)) * 100)
}

/// Decodes the files named by `PHOECORD_VIDEOS` (separated by `;`) with this PC's Media
/// Foundation: size, frames shown in a second of the file, the time a frame takes, and that it
/// starts over. Run by hand: `--ignored --nocapture`.
#[test]
#[ignore = "needs video files and this PC's codecs"]
fn the_files_named_decode_and_start_over() {
    let files = std::env::var("PHOECORD_VIDEOS").expect("PHOECORD_VIDEOS");
    let files = files.split(';').filter(|f| !f.is_empty());
    for (file, card) in files.flat_map(|f| [(f, true), (f, false)]) {
        let mut video = match Video::open_with(Path::new(file), card) {
            Ok(video) => video,
            Err(why) => {
                println!("{file}: {why}");
                continue;
            }
        };
        let (mut frames, mut length, mut starts, mut last_read) = (0u32, Duration::ZERO, 0, 0);
        let began = processor_time();
        while starts < 1 && frames < 900 {
            let (pixels, delay) = video.next_frame(30).unwrap();
            assert!(!pixels.is_empty());
            frames += 1;
            length += delay;
            if video.read < last_read {
                starts += 1;
            }
            last_read = video.read;
        }
        let (pixels, _) = video.next_frame(30).unwrap();
        let middle = &pixels[pixels.len() / 2..][..4];
        let middle = middle.to_vec();
        let (width, height) = (video.width, video.height);
        // What one core would spend playing it at its own speed.
        let share = (processor_time() - began).as_secs_f64() / length.as_secs_f64() * 100.0;
        println!(
            "{file}: card {}, {width}x{height}, {frames} frames for {length:?}, {starts} start over, \
             {share:.0}% of a core while it plays, a middle pixel {middle:?}",
            video.graphics.is_some()
        );
    }
}

#[test]
fn a_missing_file_and_no_video_are_refused_with_a_reason() {
    assert!(Video::open(Path::new("no-such-file.mp4")).is_err());
    let file = tempfile::NamedTempFile::with_suffix(".mp4").unwrap();
    std::fs::write(file.path(), b"not a video").unwrap();
    let why = Video::open(file.path()).err().unwrap();
    assert!(!why.is_empty(), "{why}");
}
