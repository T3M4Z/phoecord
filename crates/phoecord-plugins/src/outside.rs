//! What a plugin's menu entry does outside the client (task 2.4.14): open a link in the browser,
//! copy a text to the clipboard; (P.49) save a file to the Downloads folder; (2.3.18) play a
//! video in a window of its own; (P.42) put a text in the client's message box; and (P.26) ask the user for files to
//! upload. A UI in the same process sets how ([`set_opener`],
//! [`set_copier`]: the loader in an in-process launch on Phoenix); with none, or when it refuses,
//! [`open_or_tell`] and [`copy_or_tell`] show the text as a notification instead, so the user can
//! still take it.

use phoecord_core::Host;
use std::sync::OnceLock;

/// Opens a link outside the client (the browser); `false` when it was not opened.
pub type Opener = fn(&str) -> bool;
/// Puts a text on the clipboard; `false` when it was not put there.
pub type Copier = fn(&str) -> bool;
/// Puts a text in the client's message box (P.42: through the clipboard, which keeps it);
/// `false` when it was not.
pub type Paster = fn(&str) -> bool;
/// Starts saving the file at a link under a name (P.49); the path it gets, or `None` when the
/// link was refused.
pub type Downloader = fn(&str, &str) -> Option<String>;
/// A picked file's name (without its folder) and bytes.
pub type PickedFile = (String, Vec<u8>);

/// What a file dialog gave (P.26).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pick {
    /// The user closed the dialog without a file.
    Cancelled,
    /// The file is larger than the limit asked for.
    TooLarge { name: String },
    /// Each file is within the limit asked for, all of them together are not.
    TooLargeTogether,
    /// The file could not be read.
    Unreadable { name: String },
    /// At least one file, in the dialog's order.
    Files(Vec<PickedFile>),
}

/// Where a [`Picker`] hands what the user picked, on a thread of its own.
pub type Picked = Box<dyn FnOnce(Pick) + Send>;
/// Shows a dialog titled with the first argument to pick files of at most the second's bytes
/// together, without waiting for it; `false` when no dialog can be shown here.
pub type Picker = fn(&str, u64, Picked) -> bool;
/// Plays a video in a small window over the others (PictureInPicture, 2.3.18); `false` when no
/// window was opened.
pub type Player = fn(&Video) -> bool;

/// A file the user picked without reading it (FileUpload): its name without the folder, its path
/// and its size in bytes; `None` when the dialog was closed without one or the file is gone.
pub type PickedPath = Option<(String, String, u64)>;
/// Where a [`PathPicker`] hands the file, on a thread of its own.
pub type PathPicked = Box<dyn FnOnce(PickedPath) + Send>;
/// Shows a dialog titled with the first argument to pick one file, without waiting for it;
/// `false` when no dialog can be shown here.
pub type PathPicker = fn(&str, PathPicked) -> bool;

/// One file sent to a file host (FileUpload): `multipart/form-data` to `url` with `fields` as
/// text parts and the file at `path` as the part `field`, under `name`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Upload {
    pub url: String,
    pub fields: Vec<(String, String)>,
    pub field: String,
    pub path: String,
    pub name: String,
}

/// What a file host answered: its status and its text, or why nothing was sent.
pub type Uploaded = Box<dyn FnOnce(Result<(u16, String), String>) + Send>;
/// Starts sending an [`Upload`] on a thread of its own; `false` when it was refused at once.
pub type Uploader = fn(Upload, Uploaded) -> bool;

/// A file ExportMessages writes, page by page, the newest page first. Dropped, what was not saved
/// is gone.
pub trait ExportFile: Send {
    /// Keeps one page on disk; after an error the same page may be written again.
    fn write(&mut self, page: &str) -> std::io::Result<()>;
    /// Writes `head`, the pages in reverse (the last one written first) with `between` between
    /// them, and `tail` into a new file called `name` (never over another) in the Downloads
    /// folder; its path. After an error nothing is lost and it can be called again.
    fn save(
        &mut self,
        name: &str,
        head: &str,
        between: &str,
        tail: &str,
    ) -> std::io::Result<String>;
}

/// What a [`Toast`] looks like: Discord's variants, and the clock Vencord gives an upload.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToastKind {
    /// Something takes a while: a clock.
    Wait,
    /// It is done: a green check.
    Success,
    /// It was not: red.
    Critical,
}

/// A line shown in the client for a moment, as Discord's own `showToast`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Toast {
    pub kind: ToastKind,
    pub text: String,
    /// Titles the desktop notification it becomes where the client cannot draw it.
    pub title: String,
}

/// Shows a toast in the client the account (if known) is signed in to; `false` when there is no
/// client that takes one.
pub type Toaster = fn(Option<u64>, &Toast) -> bool;

/// Starts an [`ExportFile`].
pub type Exporter = fn() -> std::io::Result<Box<dyn ExportFile>>;
/// Writes a file: the folder (empty for the Downloads folder), its name, which never replaces
/// another file, and its bytes; the path it got.
pub type FileSaver = fn(&str, &str, &[u8]) -> std::io::Result<String>;
/// Shows a file in the system's file manager; `false` when it was not shown.
pub type Revealer = fn(&str) -> bool;

/// Shows a PDF in a window of PhoeCord's own (PdfPreview); `false` when no window was opened.
pub type PdfViewer = fn(Pdf) -> bool;

/// A PDF for [`PdfViewer`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pdf {
    /// The file's name, the window's title.
    pub name: String,
    /// Its link, opened in the browser when the window cannot show it after all.
    pub url: String,
    /// The file itself.
    pub data: Vec<u8>,
}

/// A video for [`Player`].
#[derive(Clone, Debug, PartialEq)]
pub struct Video {
    /// Its link (`https`).
    pub url: String,
    /// `(width, height)` in pixels, when Discord gave them.
    pub size: Option<(u32, u32)>,
    /// Start again at the end (PictureInPicture's `loop`).
    pub looping: bool,
    /// The window's title.
    pub title: String,
}

static OPENER: OnceLock<Opener> = OnceLock::new();
static COPIER: OnceLock<Copier> = OnceLock::new();
static PASTER: OnceLock<Paster> = OnceLock::new();
static DOWNLOADER: OnceLock<Downloader> = OnceLock::new();
static PLAYER: OnceLock<Player> = OnceLock::new();
static PDF_VIEWER: OnceLock<PdfViewer> = OnceLock::new();
static EXPORTER: OnceLock<Exporter> = OnceLock::new();
static FILE_SAVER: OnceLock<FileSaver> = OnceLock::new();
static REVEALER: OnceLock<Revealer> = OnceLock::new();
static PICKER: OnceLock<Picker> = OnceLock::new();
static PATH_PICKER: OnceLock<PathPicker> = OnceLock::new();
static UPLOADER: OnceLock<Uploader> = OnceLock::new();
static TOASTER: OnceLock<Toaster> = OnceLock::new();

/// How links are opened. The first one set stays.
pub fn set_opener(open: Opener) {
    let _ = OPENER.set(open);
}

/// How texts are copied. The first one set stays.
pub fn set_copier(copy: Copier) {
    let _ = COPIER.set(copy);
}

/// How texts are put in the message box. The first one set stays.
pub fn set_paster(paste: Paster) {
    let _ = PASTER.set(paste);
}

/// How files are saved. The first one set stays.
pub fn set_downloader(download: Downloader) {
    let _ = DOWNLOADER.set(download);
}

/// How files are picked. The first one set stays.
pub fn set_picker(pick: Picker) {
    let _ = PICKER.set(pick);
}

/// How one file is picked without being read. The first one set stays.
pub fn set_path_picker(pick: PathPicker) {
    let _ = PATH_PICKER.set(pick);
}

/// How files go to a file host. The first one set stays.
pub fn set_uploader(send: Uploader) {
    let _ = UPLOADER.set(send);
}

/// Asks the user for one file in a dialog titled `title`; `done` gets it later, on another thread.
/// `false` when there is no picker or no dialog could be shown: then `done` is never called.
pub fn pick_path(title: &str, done: PathPicked) -> bool {
    PATH_PICKER.get().is_some_and(|pick| pick(title, done))
}

/// Starts sending `upload`; `done` gets the answer later, on another thread. `false` when there is
/// no uploader or it refused: then `done` is never called.
pub fn upload(upload: Upload, done: Uploaded) -> bool {
    UPLOADER.get().is_some_and(|send| send(upload, done))
}

/// How toasts are shown. The first one set stays.
pub fn set_toaster(show: Toaster) {
    let _ = TOASTER.set(show);
}

/// How videos are played in a window. The first one set stays.
pub fn set_player(play: Player) {
    let _ = PLAYER.set(play);
}

/// How exported files are written. The first one set stays.
pub fn set_exporter(start: Exporter) {
    let _ = EXPORTER.set(start);
}

/// How a whole file is written. The first one set stays.
pub fn set_file_saver(save: FileSaver) {
    let _ = FILE_SAVER.set(save);
}

/// Writes `data` as `name` into `folder` (empty: Downloads); the path, or an error when there is
/// no saver or the disk refuses.
pub fn save_file(folder: &str, name: &str, data: &[u8]) -> std::io::Result<String> {
    match FILE_SAVER.get() {
        Some(save) => save(folder, name, data),
        None => Err(std::io::ErrorKind::Unsupported.into()),
    }
}

/// How files are shown in the file manager. The first one set stays.
pub fn set_revealer(reveal: Revealer) {
    let _ = REVEALER.set(reveal);
}

/// Starts a file of ExportMessages; an error when there is no exporter or the disk refuses.
pub fn export() -> std::io::Result<Box<dyn ExportFile>> {
    match EXPORTER.get() {
        Some(start) => start(),
        None => Err(std::io::ErrorKind::Unsupported.into()),
    }
}

/// Shows the file at `path` in the file manager; `false` when it was not shown.
pub fn reveal(path: &str) -> bool {
    REVEALER.get().is_some_and(|reveal| reveal(path))
}

/// How PDFs are shown. The first one set stays; none is set where there is no viewer.
pub fn set_pdf_viewer(show: PdfViewer) {
    let _ = PDF_VIEWER.set(show);
}

/// Whether PDFs can be shown here at all (Windows).
pub fn has_pdf_viewer() -> bool {
    PDF_VIEWER.get().is_some()
}

/// Shows `pdf` in a window; `false` when there is no viewer or it refused.
pub fn show_pdf(pdf: Pdf) -> bool {
    PDF_VIEWER.get().is_some_and(|show| show(pdf))
}

/// Asks the user for files of at most `max` bytes together in a dialog titled `title`; `done` gets what
/// they picked later, on another thread. `false` when there is no picker (a transport
/// without one) or no dialog could be shown: then `done` is never called.
pub fn pick(title: &str, max: u64, done: Picked) -> bool {
    PICKER.get().is_some_and(|pick| pick(title, max, done))
}

/// Files pasted into the box message `message` is edited in, kept for AddAttachments' click on
/// that message (the loader's `hooks::edit_box`): the click comes right after the paste.
struct Pasted {
    message: u64,
    pick: Pick,
    at: std::time::Instant,
}

static PASTED: std::sync::Mutex<Vec<Pasted>> = std::sync::Mutex::new(Vec::new());

/// How long pasted files wait for their click; past that they are dropped.
const PASTED_FOR: std::time::Duration = std::time::Duration::from_secs(30);

/// Keeps `pick`, what was pasted into the edit box of `message`, for [`take_pasted`]. A newer
/// paste for the same message takes the place of an older one.
pub fn put_pasted(message: u64, pick: Pick) {
    let mut kept = PASTED
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    kept.retain(|p| p.message != message && p.at.elapsed() < PASTED_FOR);
    kept.push(Pasted {
        message,
        pick,
        at: std::time::Instant::now(),
    });
}

/// What was pasted into the edit box of `message` lately, once.
pub fn take_pasted(message: u64) -> Option<Pick> {
    let mut kept = PASTED
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    kept.retain(|p| p.at.elapsed() < PASTED_FOR);
    let at = kept.iter().position(|p| p.message == message)?;
    Some(kept.remove(at).pick)
}

/// A bitmap from the clipboard (`CF_DIB` or `CF_DIBV5`: a `BITMAPINFOHEADER` or a larger header,
/// then its pixels) as a PNG file. 24 and 32 bits per pixel, uncompressed or with the usual
/// masks (`BI_BITFIELDS` as screenshots have it); anything else is `None`. A 32-bit bitmap whose
/// alpha is 0 everywhere, as most programs leave it, is taken as opaque.
pub fn dib_to_png(dib: &[u8]) -> Option<Vec<u8>> {
    let u32_at = |at: usize| Some(u32::from_le_bytes(dib.get(at..at + 4)?.try_into().ok()?));
    let i32_at = |at: usize| u32_at(at).map(|v| v as i32);
    let header = u32_at(0)? as usize;
    let width = i32_at(4)?;
    let height = i32_at(8)?;
    let bits = u16::from_le_bytes(dib.get(14..16)?.try_into().ok()?);
    let compression = u32_at(16)?;
    let colours = u32_at(32)? as usize;
    if header < 40 || width <= 0 || height == 0 || !matches!(bits, 24 | 32) {
        return None;
    }
    // BI_RGB, or BI_BITFIELDS with the masks after a 40-byte header.
    let masks = match compression {
        0 => 0,
        3 if header == 40 => 12,
        3 => 0,
        _ => return None,
    };
    let (w, h) = (width as usize, height.unsigned_abs() as usize);
    if w > 16384 || h > 16384 {
        return None;
    }
    let start = header + masks + colours * 4;
    let stride = (w * bits as usize / 8).div_ceil(4) * 4;
    let pixels = dib.get(start..start.checked_add(stride.checked_mul(h)?)?)?;
    let step = bits as usize / 8;
    let mut rgba = vec![0u8; w * h * 4];
    let mut any_alpha = false;
    for y in 0..h {
        // A positive height is drawn bottom row first.
        let row = if height > 0 { h - 1 - y } else { y };
        let line = &pixels[row * stride..row * stride + w * step];
        for x in 0..w {
            let px = &line[x * step..x * step + step];
            let out = &mut rgba[(y * w + x) * 4..(y * w + x) * 4 + 4];
            out[0] = px[2];
            out[1] = px[1];
            out[2] = px[0];
            out[3] = if step == 4 { px[3] } else { 255 };
            any_alpha |= step == 4 && px[3] != 0;
        }
    }
    if step == 4 && !any_alpha {
        for a in rgba.iter_mut().skip(3).step_by(4) {
            *a = 255;
        }
    }
    let image = image::RgbaImage::from_raw(w as u32, h as u32, rgba)?;
    let mut png = std::io::Cursor::new(Vec::new());
    image.write_to(&mut png, image::ImageFormat::Png).ok()?;
    Some(png.into_inner())
}

/// Shows `toast` in the client, else as a notification. Whether the client took it.
pub fn toast_or_notify(host: &mut dyn Host, toast: &Toast) -> bool {
    let shown = TOASTER
        .get()
        .is_some_and(|show| show(host.self_id(), toast));
    if !shown {
        host.notify(&toast.title, &toast.text);
    }
    shown
}

/// Plays `video` in a window; `false` when there is no player or it refused.
pub fn play(video: &Video) -> bool {
    PLAYER.get().is_some_and(|play| play(video))
}

/// Starts saving `url` as `name`; the path, or `None` when there is no downloader or it refused.
pub fn download(url: &str, name: &str) -> Option<String> {
    DOWNLOADER.get().and_then(|d| d(url, name))
}

/// Opens `url`; `false` when there is no opener or it refused.
pub fn open(url: &str) -> bool {
    OPENER.get().is_some_and(|open| open(url))
}

/// Copies `text`; `false` when there is no copier or it refused.
pub fn copy(text: &str) -> bool {
    COPIER.get().is_some_and(|copy| copy(text))
}

/// Puts `text` in the message box; `false` when there is no paster or it refused (the client is
/// not in front, or another process runs the plugins).
pub fn paste(text: &str) -> bool {
    PASTER.get().is_some_and(|paste| paste(text))
}

/// Opens `url`, else shows it as a notification titled `title`. Whether it was opened.
pub fn open_or_tell(host: &mut dyn Host, title: &str, url: &str) -> bool {
    let opened = open(url);
    if !opened {
        host.notify(title, url);
    }
    opened
}

/// Copies `text`, else shows it as a notification titled `title`. Whether it was copied.
pub fn copy_or_tell(host: &mut dyn Host, title: &str, text: &str) -> bool {
    let copied = copy(text);
    if !copied {
        // Said in the log too: a notification may not be seen (the proxy's is a desktop toast).
        host.log("the clipboard was not written; shown as a notification");
        host.notify(title, text);
    }
    copied
}

/// `text` as JavaScript's `encodeURIComponent` writes it: letters, digits and `-_.!~*'()` as they
/// are, every other byte of its UTF-8 as `%XX`.
pub fn encode_uri_component(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

#[cfg(test)]
mod tests {

    /// A `BITMAPINFOHEADER` of `w` by `h` (bottom-up when `h` is positive) and `bits`.
    fn dib(w: i32, h: i32, bits: u16, pixels: &[u8]) -> Vec<u8> {
        let mut d = Vec::new();
        d.extend(40u32.to_le_bytes());
        d.extend(w.to_le_bytes());
        d.extend(h.to_le_bytes());
        d.extend(1u16.to_le_bytes());
        d.extend(bits.to_le_bytes());
        d.extend([0u8; 24]);
        d.extend(pixels);
        d
    }

    #[test]
    fn a_pasted_bitmap_becomes_a_png() {
        // 2x2, 24 bits, rows padded to 8 bytes; bottom row first: blue, green / red, white.
        let px = [
            255, 0, 0, 0, 255, 0, 0, 0, //
            0, 0, 255, 255, 255, 255, 0, 0,
        ];
        let png = dib_to_png(&dib(2, 2, 24, &px)).unwrap();
        let img = image::load_from_memory(&png).unwrap().to_rgba8();
        assert_eq!(img.get_pixel(0, 0).0, [255, 0, 0, 255], "top left is red");
        assert_eq!(
            img.get_pixel(1, 1).0,
            [0, 255, 0, 255],
            "bottom right is green"
        );
        // 32 bits with no alpha anywhere is opaque.
        let png = dib_to_png(&dib(1, -1, 32, &[1, 2, 3, 0])).unwrap();
        let img = image::load_from_memory(&png).unwrap().to_rgba8();
        assert_eq!(img.get_pixel(0, 0).0, [3, 2, 1, 255]);
        assert_eq!(
            dib_to_png(&dib(1, 1, 8, &[0, 0, 0, 0])),
            None,
            "palettes are not read"
        );
        assert_eq!(dib_to_png(&dib(4, 4, 24, &[0; 8])), None, "too short");
    }

    #[test]
    fn pasted_files_wait_for_a_click_on_their_message() {
        let files = Pick::Files(vec![("a.png".into(), vec![1])]);
        put_pasted(7, files.clone());
        assert_eq!(take_pasted(8), None);
        assert_eq!(take_pasted(7), Some(files));
        assert_eq!(take_pasted(7), None, "taken once");
    }
    use super::*;

    #[test]
    fn encoding_matches_encode_uri_component() {
        assert_eq!(
            encode_uri_component("https://cdn.discordapp.com/a b/ü.png?ex=1&is=2"),
            "https%3A%2F%2Fcdn.discordapp.com%2Fa%20b%2F%C3%BC.png%3Fex%3D1%26is%3D2"
        );
        assert_eq!(encode_uri_component("-_.!~*'()"), "-_.!~*'()");
    }

    #[test]
    fn without_a_client_to_show_it_a_toast_is_a_notification() {
        // No toaster is set in this test binary.
        let mut host = crate::testutil::Rec::default();
        let toast = Toast {
            kind: ToastKind::Success,
            text: "done".into(),
            title: "T".into(),
        };
        assert!(!toast_or_notify(&mut host, &toast));
        assert_eq!(host.notes, [("T".to_string(), "done".to_string())]);
    }

    #[test]
    fn without_an_opener_or_copier_the_text_is_shown() {
        // Nothing is set in this test binary: the notification carries the text.
        let mut host = crate::testutil::Rec::default();
        assert!(!open_or_tell(&mut host, "T", "https://example.com/"));
        assert!(!copy_or_tell(
            &mut host,
            "T",
            "<https://discord.com/users/1>"
        ));
        assert_eq!(
            host.notes,
            [
                ("T".to_string(), "https://example.com/".to_string()),
                ("T".to_string(), "<https://discord.com/users/1>".to_string()),
            ]
        );
    }
}
