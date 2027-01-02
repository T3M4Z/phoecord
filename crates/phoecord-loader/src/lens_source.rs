//! What ImageZoom's lens enlarges: the original picture of the media viewer's entry on screen,
//! where it can be had, instead of the screen's pixels.
//!
//! The screen holds the viewer's picture as Phoenix drew it, scaled down to fit, so a lens over
//! the screen can never show more than that. Here the lens gets two facts and one file:
//! - **where the picture is drawn**: each `paint_image` call under the viewer's `media-viewer`
//!   element (`hooks::element_rules`, kept hooked while the lens is wanted, [`painted`]) hands the
//!   rectangle the picture is stretched over, in logical px of the window. The rectangles of one
//!   frame are kept until the viewer's next render ([`rendered`]); the lens takes the one under
//!   the cursor whose shape is the picture's ([`pick`]);
//! - **which picture**: the link of the viewer's entry on screen (`hooks::image_zoom` reads it,
//!   [`original_link`] keeps the one on Discord's attachment hosts);
//! - **the file**: fetched once per link on a thread of its own ([`want`]), with the rules of
//!   DirectFileDownload (`crate::download`: `https` on Discord's attachment hosts only, no
//!   credentials, no redirects, nothing when an upstream proxy is set), then decoded and kept as
//!   BGRA rows for the lens window. Only the last picture is kept, and only for a minute after the
//!   last press.
//!
//! The lens maps the cursor from the drawn rectangle to the picture's pixels ([`image_part`]) and
//! draws that part ([`clip_part`]). Without a picture, a rectangle of its shape or anything else,
//! it shows the screen as before.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

/// A rectangle in the window, logical px: `x`, `y`, `width`, `height`.
pub type Rect = [f32; 4];

/// The most rectangles one frame keeps (the viewer draws a few: the picture, a backdrop,
/// thumbnails).
const PER_FRAME: usize = 64;
/// How far the drawn rectangle's shape may be from the picture's, as a share of it.
const SHAPE: f32 = 0.03;
/// The largest file fetched and the most pixels decoded.
const MAX_BYTES: u64 = 64 << 20;
const MAX_PIXELS: u64 = 25_000_000;
/// The extensions of still pictures the decoder reads (a GIF plays in the viewer: the screen
/// shows it better than its first frame would).
const PICTURES: [&str; 4] = [".png", ".jpg", ".jpeg", ".webp"];
/// How long after the last press the picture is kept, in ms.
const KEEP_MS: u64 = 60_000;
/// The query parameters that ask the media proxy for a smaller copy.
const SIZING: [&str; 4] = ["width", "height", "quality", "format"];

/// A decoded picture: `width` × `height` pixels, BGRA, rows from the top.
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
    /// Counts pictures, so the lens window knows when to rebuild its copy.
    pub id: u64,
}

/// What the viewer's paints left for the lens.
struct Frames {
    window: usize,
    current: Vec<Rect>,
    last: Vec<Rect>,
}

static FRAMES: Mutex<Frames> = Mutex::new(Frames {
    window: 0,
    current: Vec::new(),
    last: Vec::new(),
});

/// When the viewer last rendered with the button held ([`watch`]), in [`now_ms`]; `0` never.
static WATCHED: AtomicU64 = AtomicU64::new(0);
/// How long after the viewer's last render a paint is still looked at.
const WATCH_MS: u64 = 1_000;

fn now_ms() -> u64 {
    crate::hooks::image_zoom::now_ms().max(1)
}

/// Has the paint hook look at the viewer's pictures for a while.
pub fn watch() {
    WATCHED.store(now_ms(), Ordering::Release);
}

/// Whether the paint hook looks at pictures now: cheap, for every picture painted.
pub fn watching() -> bool {
    let at = WATCHED.load(Ordering::Acquire);
    at != 0 && now_ms().saturating_sub(at) <= WATCH_MS
}

/// A picture painted in `window` over `rect` under the viewer's element.
pub fn painted(window: usize, rect: Rect) {
    if !rect.iter().all(|v| v.is_finite()) || rect[2] <= 0.0 || rect[3] <= 0.0 {
        return;
    }
    let mut frames = FRAMES.lock().unwrap_or_else(PoisonError::into_inner);
    if frames.window != window {
        frames.window = window;
        frames.current.clear();
        frames.last.clear();
    }
    if frames.current.len() < PER_FRAME {
        frames.current.push(rect);
    }
}

/// The viewer rendered in `window`: what the last frame painted is what the lens maps from.
pub fn rendered(window: usize) {
    let mut frames = FRAMES.lock().unwrap_or_else(PoisonError::into_inner);
    if frames.window != window {
        return;
    }
    if !frames.current.is_empty() {
        let current = std::mem::take(&mut frames.current);
        frames.last = current;
    }
}

/// The rectangle the picture of `width` × `height` is drawn over under `cursor` (logical px): one
/// of its shape that holds the cursor, the largest of them.
pub fn pick(rects: &[Rect], cursor: (f32, f32), width: u32, height: u32) -> Option<Rect> {
    if width == 0 || height == 0 {
        return None;
    }
    let aspect = width as f32 / height as f32;
    rects
        .iter()
        .copied()
        .filter(|r| {
            let inside = (r[0]..=r[0] + r[2]).contains(&cursor.0)
                && (r[1]..=r[1] + r[3]).contains(&cursor.1);
            inside && ((r[2] / r[3]) / aspect - 1.0).abs() <= SHAPE
        })
        .max_by(|a, b| (a[2] * a[3]).total_cmp(&(b[2] * b[3])))
}

/// The part of a `width` × `height` picture drawn over `rect` that a lens shows around `cursor`
/// (both logical px), seeing `seen` logical px of the window across: `x`, `y`, `width`,
/// `height` in the picture's pixels, possibly past its edges.
pub fn image_part(rect: Rect, cursor: (f32, f32), seen: f32, width: u32, height: u32) -> Rect {
    let (sx, sy) = (width as f32 / rect[2], height as f32 / rect[3]);
    let (cx, cy) = ((cursor.0 - rect[0]) * sx, (cursor.1 - rect[1]) * sy);
    let (w, h) = (seen * sx, seen * sy);
    [cx - w / 2.0, cy - h / 2.0, w, h]
}

/// Where in a lens of `side` px the picture's `part` falls once cut to the picture: the source
/// rectangle in the picture and the target in the lens, each `x`, `y`, `width`, `height`.
/// `None` when nothing of the picture is in the lens.
pub fn clip_part(part: Rect, width: u32, height: u32, side: i32) -> Option<([i32; 4], [i32; 4])> {
    if part[2] <= 0.0 || part[3] <= 0.0 || side <= 0 {
        return None;
    }
    let (x0, y0) = (part[0].max(0.0), part[1].max(0.0));
    let x1 = (part[0] + part[2]).min(width as f32);
    let y1 = (part[1] + part[3]).min(height as f32);
    if x1 <= x0 || y1 <= y0 {
        return None;
    }
    let side_f = side as f32;
    let to_lens_x = |v: f32| ((v - part[0]) / part[2] * side_f).round() as i32;
    let to_lens_y = |v: f32| ((v - part[1]) / part[3] * side_f).round() as i32;
    let (sx0, sy0) = (x0.floor() as i32, y0.floor() as i32);
    let (sx1, sy1) = (x1.ceil() as i32, y1.ceil() as i32);
    let (dx0, dy0) = (to_lens_x(sx0 as f32), to_lens_y(sy0 as f32));
    let (dx1, dy1) = (to_lens_x(sx1 as f32), to_lens_y(sy1 as f32));
    let src = [sx0, sy0, (sx1 - sx0).max(1), (sy1 - sy0).max(1)];
    let dst = [dx0, dy0, (dx1 - dx0).max(1), (dy1 - dy0).max(1)];
    Some((src, dst))
}

/// The link of the original among the entry's `links`: an attachment's link on Discord's CDN,
/// else the media proxy's with what asks it for a smaller copy taken out. Only pictures the
/// decoder reads.
pub fn original_link(links: &[String]) -> Option<String> {
    const CDN: &str = "https://cdn.discordapp.com/attachments/";
    const PROXY: &str = "https://media.discordapp.net/attachments/";
    let picture = |url: &str| {
        let path = url
            .split(['?', '#'])
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();
        PICTURES.iter().any(|ext| path.ends_with(ext))
    };
    let usable = |url: &&String| crate::download::allowed(url) && picture(url);
    if let Some(cdn) = links.iter().filter(usable).find(|u| u.starts_with(CDN)) {
        return Some(cdn.clone());
    }
    let proxy = links.iter().filter(usable).find(|u| u.starts_with(PROXY))?;
    Some(without_sizing(proxy))
}

/// `url` without the query parameters in [`SIZING`].
fn without_sizing(url: &str) -> String {
    let (head, fragment) = match url.split_once('#') {
        Some((head, fragment)) => (head, Some(fragment)),
        None => (url, None),
    };
    let Some((path, query)) = head.split_once('?') else {
        return url.to_owned();
    };
    let kept = query
        .split('&')
        .filter(|pair| {
            let key = pair.split('=').next().unwrap_or("");
            !pair.is_empty() && !SIZING.iter().any(|s| s.eq_ignore_ascii_case(key))
        })
        .collect::<Vec<_>>();
    let mut out = path.to_owned();
    if !kept.is_empty() {
        out.push('?');
        out.push_str(&kept.join("&"));
    }
    if let Some(fragment) = fragment {
        out.push('#');
        out.push_str(fragment);
    }
    out
}

/// The original the lens has, or is getting.
enum Original {
    None,
    Loading(String),
    Ready(String, Arc<Picture>),
    /// Not fetched or not decoded: not tried again this run.
    Failed(String),
}

static ORIGINAL: Mutex<Original> = Mutex::new(Original::None);
static PICTURE_IDS: AtomicU64 = AtomicU64::new(1);

/// Asks for the original at `url` (from [`original_link`]): fetched once, on a thread of its
/// own; a link already had, being fetched or failed asks nothing.
pub fn want(url: &str) {
    {
        let mut original = ORIGINAL.lock().unwrap_or_else(PoisonError::into_inner);
        match &*original {
            Original::Loading(at) | Original::Ready(at, _) | Original::Failed(at) if at == url => {
                return;
            }
            Original::Loading(_) => return,
            _ => {}
        }
        *original = Original::Loading(url.to_owned());
    }
    let url = url.to_owned();
    let started = std::thread::Builder::new()
        .name("phoecord-lens-original".into())
        .spawn(move || {
            let got = fetch(&url).and_then(|bytes| decode(&bytes));
            let log = crate::log::Logger::from_env();
            let mut original = ORIGINAL.lock().unwrap_or_else(PoisonError::into_inner);
            if !matches!(&*original, Original::Loading(at) if *at == url) {
                return;
            }
            *original = match got {
                Ok(picture) => {
                    log.log(&format!(
                        "image zoom: the lens shows the original ({}x{})",
                        picture.width, picture.height
                    ));
                    Original::Ready(url.clone(), Arc::new(picture))
                }
                Err(why) => {
                    log.log(&format!(
                        "image zoom: the lens shows the screen (no original: {why})"
                    ));
                    Original::Failed(url.clone())
                }
            };
            drop(original);
            keep_while_used(&url);
        });
    if started.is_err() {
        *ORIGINAL.lock().unwrap_or_else(PoisonError::into_inner) = Original::None;
    }
}

/// Lets the picture of `url` go once no press used it for [`KEEP_MS`] (or another took its
/// place): a big picture holds a lot of memory.
fn keep_while_used(url: &str) {
    loop {
        std::thread::sleep(std::time::Duration::from_secs(10));
        let mut original = ORIGINAL.lock().unwrap_or_else(PoisonError::into_inner);
        if !matches!(&*original, Original::Ready(at, _) if at == url) {
            return;
        }
        let at = WATCHED.load(Ordering::Acquire);
        if now_ms().saturating_sub(at) > KEEP_MS {
            *original = Original::None;
            return;
        }
    }
}

/// Forgets the original (the viewer shows an entry without one).
pub fn forget() {
    let mut original = ORIGINAL.lock().unwrap_or_else(PoisonError::into_inner);
    if !matches!(&*original, Original::Loading(_)) {
        *original = Original::None;
    }
}

/// The picture the lens enlarges at the screen point `cursor` of a window whose client area
/// starts at `origin` (both physical px) at `dpi`, seeing `seen` physical px across: the
/// picture and its part there ([`image_part`]). `None`: the screen it is.
pub fn source(
    cursor: (i32, i32),
    origin: (i32, i32),
    dpi: u32,
    seen: i32,
) -> Option<(Arc<Picture>, Rect)> {
    let picture = match &*ORIGINAL.lock().unwrap_or_else(PoisonError::into_inner) {
        Original::Ready(_, picture) => Arc::clone(picture),
        _ => return None,
    };
    let scale = if dpi == 0 { 1.0 } else { dpi as f32 / 96.0 };
    let at = (
        (cursor.0 - origin.0) as f32 / scale,
        (cursor.1 - origin.1) as f32 / scale,
    );
    let rect = {
        let frames = FRAMES.lock().unwrap_or_else(PoisonError::into_inner);
        pick(&frames.last, at, picture.width, picture.height)?
    };
    let part = image_part(rect, at, seen as f32 / scale, picture.width, picture.height);
    Some((picture, part))
}

fn fetch(url: &str) -> Result<Vec<u8>, String> {
    use std::io::Read;
    use std::time::Duration;
    if !crate::download::allowed(url) {
        return Err("not one of Discord's attachment links".into());
    }
    let paths = phoecord_transport::config::Paths::resolve();
    if crate::download::upstream_set(&paths.config) {
        return Err("an upstream proxy is set".into());
    }
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_resolve(Some(Duration::from_secs(10)))
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_recv_response(Some(Duration::from_secs(30)))
        .timeout_global(Some(Duration::from_secs(120)))
        .max_redirects(0)
        .proxy(None)
        .build()
        .into();
    let resp = agent.get(url).call().map_err(|e| e.to_string())?;
    let mut bytes = Vec::new();
    resp.into_body()
        .into_with_config()
        .limit(MAX_BYTES)
        .reader()
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    Ok(bytes)
}

fn decode(bytes: &[u8]) -> Result<Picture, String> {
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|e| e.to_string())?;
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(MAX_PIXELS * 4 * 2);
    reader.limits(limits);
    let (width, height) = reader.into_dimensions().map_err(|e| e.to_string())?;
    if u64::from(width) * u64::from(height) > MAX_PIXELS {
        return Err(format!("{width}x{height} is too large"));
    }
    let picture = image::load_from_memory(bytes).map_err(|e| e.to_string())?;
    Ok(to_picture(picture.to_rgba8()))
}

/// RGBA rows as the lens window's BGRA.
fn to_picture(rgba: image::RgbaImage) -> Picture {
    let (width, height) = rgba.dimensions();
    let mut bgra = rgba.into_raw();
    for px in bgra.as_chunks_mut::<4>().0 {
        px.swap(0, 2);
    }
    Picture {
        width,
        height,
        bgra,
        id: PICTURE_IDS.fetch_add(1, Ordering::Relaxed),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_picture_is_the_rectangle_of_its_shape_under_the_cursor() {
        // A 4:3 picture fitted at (100, 50), a blurred backdrop over the whole window and a
        // thumbnail of the same shape below.
        let picture = [100.0, 50.0, 800.0, 600.0];
        let backdrop = [0.0, 0.0, 1600.0, 900.0];
        let thumb = [700.0, 800.0, 40.0, 30.0];
        let rects = [backdrop, picture, thumb];
        assert_eq!(pick(&rects, (500.0, 300.0), 4000, 3000), Some(picture));
        assert_eq!(pick(&rects, (710.0, 810.0), 4000, 3000), Some(thumb));
        // Off the picture, or another shape: none.
        assert_eq!(pick(&rects, (20.0, 20.0), 4000, 3000), None);
        assert_eq!(pick(&rects, (500.0, 300.0), 1000, 1000), None);
        assert_eq!(pick(&rects, (500.0, 300.0), 0, 3000), None);
        // A rounding of the fitted size still counts.
        assert_eq!(
            pick(&[[100.0, 50.0, 801.0, 600.0]], (500.0, 300.0), 4000, 3000),
            Some([100.0, 50.0, 801.0, 600.0])
        );
    }

    #[test]
    fn the_cursor_maps_from_the_drawn_rectangle_to_the_pictures_pixels() {
        // 4000x3000 drawn over 800x600 at (100, 50): five picture pixels per logical one.
        let rect = [100.0, 50.0, 800.0, 600.0];
        let part = image_part(rect, (500.0, 350.0), 50.0, 4000, 3000);
        // The cursor is at picture (2000, 1500); 50 logical px are 250 picture px.
        assert_eq!(part, [1875.0, 1375.0, 250.0, 250.0]);
        // At the top left corner.
        let part = image_part(rect, (100.0, 50.0), 10.0, 4000, 3000);
        assert_eq!(part, [-25.0, -25.0, 50.0, 50.0]);
    }

    #[test]
    fn a_part_past_the_pictures_edge_is_cut_and_the_lens_keeps_its_place() {
        // Wholly inside: all of it, over the whole lens.
        assert_eq!(
            clip_part([10.0, 20.0, 100.0, 100.0], 4000, 3000, 200),
            Some(([10, 20, 100, 100], [0, 0, 200, 200]))
        );
        // Half past the left and top edges: the right and bottom halves of the lens.
        assert_eq!(
            clip_part([-50.0, -50.0, 100.0, 100.0], 4000, 3000, 200),
            Some(([0, 0, 50, 50], [100, 100, 100, 100]))
        );
        // Past the right edge.
        assert_eq!(
            clip_part([3950.0, 0.0, 100.0, 100.0], 4000, 3000, 200),
            Some(([3950, 0, 50, 100], [0, 0, 100, 200]))
        );
        // Off the picture, or empty.
        assert_eq!(
            clip_part([5000.0, 0.0, 100.0, 100.0], 4000, 3000, 200),
            None
        );
        assert_eq!(clip_part([0.0, 0.0, 0.0, 100.0], 4000, 3000, 200), None);
        assert_eq!(clip_part([0.0, 0.0, 100.0, 100.0], 4000, 3000, 0), None);
    }

    #[test]
    fn the_original_is_the_cdn_link_else_the_proxys_without_its_size() {
        let cdn = "https://cdn.discordapp.com/attachments/1/2/cat.PNG?ex=a&is=b&hm=c&".to_owned();
        let proxy = "https://media.discordapp.net/attachments/1/2/cat.png?ex=a&is=b&hm=c&format=webp&quality=lossless&width=550&height=413".to_owned();
        let other = "https://cdn.discordapp.com/avatars/1/abc.png".to_owned();
        assert_eq!(
            original_link(&[proxy.clone(), other.clone(), cdn.clone()]),
            Some(cdn)
        );
        assert_eq!(
            original_link(&[other.clone(), proxy]).as_deref(),
            Some("https://media.discordapp.net/attachments/1/2/cat.png?ex=a&is=b&hm=c")
        );
        // Not a picture the decoder reads, not Discord's or not an attachment: none.
        let video = "https://cdn.discordapp.com/attachments/1/2/clip.mp4".to_owned();
        let gif = "https://cdn.discordapp.com/attachments/1/2/cat.gif".to_owned();
        let elsewhere = "https://example.com/attachments/1/2/cat.png".to_owned();
        assert_eq!(original_link(&[video, gif, elsewhere, other]), None);
        assert_eq!(
            without_sizing("https://media.discordapp.net/a.png?width=5#x"),
            "https://media.discordapp.net/a.png#x"
        );
    }

    #[test]
    fn a_frames_rectangles_are_mapped_from_once_the_viewer_renders_again() {
        let window = 0x5150;
        rendered(window);
        painted(window, [0.0, 0.0, 100.0, 100.0]);
        // Not a rectangle: dropped.
        painted(window, [0.0, 0.0, f32::NAN, 1.0]);
        painted(window, [0.0, 0.0, 0.0, 1.0]);
        {
            let frames = FRAMES.lock().unwrap();
            assert_eq!(frames.current, vec![[0.0, 0.0, 100.0, 100.0]]);
        }
        rendered(window);
        // A render with nothing painted since keeps the last frame's.
        rendered(window);
        let frames = FRAMES.lock().unwrap();
        assert_eq!(frames.last, vec![[0.0, 0.0, 100.0, 100.0]]);
        assert!(frames.current.is_empty());
    }

    #[test]
    fn a_decoded_picture_is_kept_as_bgra() {
        let mut rgba = image::RgbaImage::new(2, 1);
        rgba.put_pixel(0, 0, image::Rgba([1, 2, 3, 4]));
        rgba.put_pixel(1, 0, image::Rgba([5, 6, 7, 8]));
        let picture = to_picture(rgba);
        assert_eq!((picture.width, picture.height), (2, 1));
        assert_eq!(picture.bgra, vec![3, 2, 1, 4, 7, 6, 5, 8]);
    }
}
