//! The backdrop on macOS: videos and animated GIFs, played by the system in a view of PhoeCord's
//! own **under** the one the client draws in. The built-in effects are not here.
//!
//! The client's window has one view with a Metal layer. Ours goes into the same parent, below it:
//! an `AVPlayerLayer` that loops the video, or an `NSImageView` that plays the GIF. So the system
//! decodes and composes, and no frame goes through PhoeCord or the client. The client's layer is
//! made non-opaque, and `-setClearColor:` of Metal's render pass attachments is replaced to start
//! its frames from nothing ([`native::cleared`]) while the view is there. Until such a frame was
//! seen, the panels stay as they are; when none is seen, the view goes again.
//!
//! AppKit is used on the main thread only: a thread of ours hands [`sync`] to the main queue
//! twice a second, which also pauses what plays ([`pace::moves`]).
//!
//! **Not run on a Mac yet**: it waits for `PHOECORD_MAC_TRY=backdrop`.

use super::native::{self, ClearColor};
use super::pace::{self, Around};
use super::{Scene, Status, limits, lock, report, say};
use std::cell::RefCell;
use std::ffi::{CStr, CString, c_char, c_void};
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

type Id = *mut c_void;
type Sel = *const c_void;

#[link(name = "objc")]
unsafe extern "C" {
    fn objc_getClass(name: *const c_char) -> Id;
    fn sel_registerName(name: *const c_char) -> Sel;
    /// Never called as declared: only through a pointer of the method's own signature.
    fn objc_msgSend();
    fn objc_autoreleasePoolPush() -> *mut c_void;
    fn objc_autoreleasePoolPop(pool: *mut c_void);
    fn object_getClass(object: Id) -> Id;
    fn class_getInstanceMethod(class: Id, name: Sel) -> *mut c_void;
    fn method_getImplementation(method: *mut c_void) -> *const c_void;
    fn method_setImplementation(method: *mut c_void, imp: *const c_void) -> *const c_void;
}

unsafe extern "C" {
    /// The main dispatch queue (libSystem).
    static _dispatch_main_q: c_void;
    fn dispatch_async_f(
        queue: *const c_void,
        context: *mut c_void,
        work: extern "C" fn(*mut c_void),
    );
}

/// `NSPoint` and `NSSize`, and an `NSRect` of them.
#[repr(C)]
#[derive(Clone, Copy, Default, PartialEq)]
struct Pair(f64, f64);

#[repr(C)]
#[derive(Clone, Copy, Default, PartialEq)]
struct Rect {
    origin: Pair,
    size: Pair,
}

/// Sends `$sel` to `$to` with the arguments given by type, returning `$ret`.
macro_rules! send {
    ($to:expr, $sel:literal -> $ret:ty $(, $arg:expr => $ty:ty)*) => {{
        let f: unsafe extern "C" fn(Id, Sel $(, $ty)*) -> $ret =
            std::mem::transmute(objc_msgSend as unsafe extern "C" fn());
        f($to, sel_registerName($sel.as_ptr()) $(, $arg)*)
    }};
}

/// `NSWindowOcclusionStateVisible`.
const VISIBLE: usize = 1 << 1;
/// `NSViewWidthSizable | NSViewHeightSizable`.
const SIZABLE: usize = 2 | 16;
/// `NSWindowBelow`.
const BELOW: isize = -1;
/// `NSImageScaleProportionallyUpOrDown`.
const SCALE_BOTH_WAYS: usize = 3;
/// `AVPlayerLooperStatusFailed`.
const LOOPER_FAILED: isize = 2;
const TICK: Duration = Duration::from_millis(500);
/// Ticks of a visible window without an emptied frame before it is given up.
const PATIENCE: u32 = 20;

/// A frame may start from nothing: a view of ours lies under every window.
static CLEARING: AtomicBool = AtomicBool::new(false);
/// A frame did start from nothing.
static CLEARED: AtomicBool = AtomicBool::new(false);
static SET_CLEAR: OnceLock<SetClear> = OnceLock::new();

type SetClear = unsafe extern "C" fn(Id, Sel, ClearColor);

unsafe extern "C" fn set_clear(this: Id, sel: Sel, asked: ClearColor) {
    let Some(original) = SET_CLEAR.get() else {
        return;
    };
    let colour = match native::cleared(asked) {
        Some(nothing) if CLEARING.load(Ordering::Acquire) => {
            CLEARED.store(true, Ordering::Release);
            nothing
        }
        _ => asked,
    };
    // SAFETY: the client's own call, with a value of the same type.
    unsafe { original(this, sel, colour) }
}

/// Puts [`set_clear`] in place of `-setClearColor:`, once.
unsafe fn take_clear() -> Result<(), String> {
    if SET_CLEAR.get().is_some() {
        return Ok(());
    }
    // SAFETY: Metal's documented classes and selectors; a missing one gives null, which is checked.
    unsafe {
        let pass = objc_getClass(c"MTLRenderPassDescriptor".as_ptr());
        let descriptor = send!(pass, c"renderPassDescriptor" -> Id);
        let attachments = send!(descriptor, c"colorAttachments" -> Id);
        let first = send!(attachments, c"objectAtIndexedSubscript:" -> Id, 0 => usize);
        if first.is_null() {
            return Err("no Metal render pass".into());
        }
        let selector = sel_registerName(c"setClearColor:".as_ptr());
        let method = class_getInstanceMethod(object_getClass(first), selector);
        if method.is_null() {
            return Err("no -setClearColor:".into());
        }
        // The original is known before the replacement can be called.
        let original = method_getImplementation(method);
        let _ = SET_CLEAR.set(std::mem::transmute::<*const c_void, SetClear>(original));
        method_setImplementation(method, set_clear as SetClear as *const c_void);
    }
    Ok(())
}

/// What plays in one window.
enum Playing {
    Video { player: Id, looper: Id },
    Picture { size: (f64, f64), cover: bool },
}

struct Under {
    /// The client's view (retained) and whether its layer was opaque.
    client: Id,
    opaque: bool,
    /// Ours (retained).
    view: Id,
    playing: Playing,
    moving: Option<bool>,
}

impl Under {
    /// Under the view `client` of a window.
    unsafe fn new(scene: &Scene, client: Id) -> Result<Under, String> {
        // SAFETY: `client` is a live view with a superview; documented AppKit and AVFoundation
        // messages with their signatures.
        unsafe {
            let parent = send!(client, c"superview" -> Id);
            let bounds = send!(parent, c"bounds" -> Rect);
            let (view, playing) = match scene {
                Scene::Video { file } => video(file, bounds)?,
                Scene::Movie { file, cover } => picture(file, *cover, bounds)?,
                Scene::Effect(_) => return Err("the effects are not drawn on macOS".into()),
            };
            send!(parent, c"addSubview:positioned:relativeTo:" -> (),
                view => Id, BELOW => isize, std::ptr::null_mut() => Id);
            let layer = send!(client, c"layer" -> Id);
            let opaque = send!(layer, c"isOpaque" -> bool);
            send!(layer, c"setOpaque:" -> (), false => bool);
            Ok(Under {
                client: send!(client, c"retain" -> Id),
                opaque,
                view,
                playing,
                moving: None,
            })
        }
    }

    /// Starts or stops what plays, and keeps a picture in its place; why it cannot go on.
    unsafe fn step(&mut self, moving: bool) -> Result<(), String> {
        let changed = self.moving.replace(moving) != Some(moving);
        // SAFETY: our own retained objects.
        unsafe {
            // The client sets its layer's opacity again when its window's look changes.
            let layer = send!(self.client, c"layer" -> Id);
            send!(layer, c"setOpaque:" -> (), false => bool);
            match self.playing {
                Playing::Video { player, looper } => {
                    if send!(looper, c"status" -> isize) == LOOPER_FAILED {
                        return Err("macOS cannot play this file".into());
                    }
                    if changed && moving {
                        send!(player, c"play" -> ());
                    } else if changed {
                        send!(player, c"pause" -> ());
                    }
                }
                Playing::Picture { size, cover } => {
                    if changed {
                        send!(self.view, c"setAnimates:" -> (), moving => bool);
                    }
                    let parent = send!(self.view, c"superview" -> Id);
                    let bounds = send!(parent, c"bounds" -> Rect);
                    let (x, y, w, h) = native::placed(size, (bounds.size.0, bounds.size.1), cover);
                    let frame = Rect {
                        origin: Pair(x, y),
                        size: Pair(w, h),
                    };
                    if send!(self.view, c"frame" -> Rect) != frame {
                        send!(self.view, c"setFrame:" -> (), frame => Rect);
                    }
                }
            }
        }
        Ok(())
    }

    /// Takes our view away and gives the client's layer back as it was.
    unsafe fn remove(self) {
        // SAFETY: our own retained objects, released once.
        unsafe {
            if let Playing::Video { player, looper } = self.playing {
                send!(looper, c"disableLooping" -> ());
                send!(player, c"pause" -> ());
                send!(looper, c"release" -> ());
                send!(player, c"release" -> ());
            }
            send!(self.view, c"removeFromSuperview" -> ());
            send!(self.view, c"release" -> ());
            let layer = send!(self.client, c"layer" -> Id);
            send!(layer, c"setOpaque:" -> (), self.opaque => bool);
            send!(self.client, c"setNeedsDisplay:" -> (), true => bool);
            send!(self.client, c"release" -> ());
        }
    }
}

unsafe fn string(text: &CStr) -> Id {
    // SAFETY: a zero-ended string; the result is autoreleased in the caller's pool.
    unsafe {
        send!(objc_getClass(c"NSString".as_ptr()), c"stringWithUTF8String:" -> Id,
            text.as_ptr() => *const c_char)
    }
}

fn c_path(file: &Path) -> Result<CString, String> {
    CString::new(file.as_os_str().as_bytes()).map_err(|_| "a zero byte in its name".into())
}

/// A view of `class` as large as `frame`, retained.
unsafe fn view(class: &CStr, frame: Rect) -> Result<Id, String> {
    // SAFETY: `class` names a subclass of NSView.
    unsafe {
        let made = send!(objc_getClass(class.as_ptr()), c"alloc" -> Id);
        let made = send!(made, c"initWithFrame:" -> Id, frame => Rect);
        if made.is_null() {
            return Err("no view".into());
        }
        send!(made, c"setAutoresizingMask:" -> (), SIZABLE => usize);
        Ok(made)
    }
}

/// The looping, silent player of `file` in a view of its own.
unsafe fn video(file: &Path, frame: Rect) -> Result<(Id, Playing), String> {
    if !limits::is_video(file) {
        return Err("not an mp4, mov or m4v file".into());
    }
    let size = std::fs::metadata(file).map_err(|e| e.to_string())?.len();
    limits::check_file(size)?;
    let path = c_path(file)?;
    // SAFETY: AVFoundation is loaded first; its classes and messages with their signatures.
    unsafe {
        let loaded = libc::dlopen(
            c"/System/Library/Frameworks/AVFoundation.framework/AVFoundation".as_ptr(),
            libc::RTLD_NOW,
        );
        if loaded.is_null() {
            return Err("no AVFoundation".into());
        }
        let url = send!(objc_getClass(c"NSURL".as_ptr()), c"fileURLWithPath:" -> Id,
            string(&path) => Id);
        let item = send!(objc_getClass(c"AVPlayerItem".as_ptr()), c"playerItemWithURL:" -> Id,
            url => Id);
        let player = send!(objc_getClass(c"AVQueuePlayer".as_ptr()), c"alloc" -> Id);
        let player = send!(player, c"init" -> Id);
        if item.is_null() || player.is_null() {
            return Err("no player".into());
        }
        send!(player, c"setMuted:" -> (), true => bool);
        // A wallpaper keeps no screen awake.
        send!(player, c"setPreventsDisplaySleepDuringVideoPlayback:" -> (), false => bool);
        let looper = send!(objc_getClass(c"AVPlayerLooper".as_ptr()),
            c"playerLooperWithPlayer:templateItem:" -> Id, player => Id, item => Id);
        let layer = send!(objc_getClass(c"AVPlayerLayer".as_ptr()), c"playerLayerWithPlayer:" -> Id,
            player => Id);
        send!(layer, c"setVideoGravity:" -> (),
            string(c"AVLayerVideoGravityResizeAspectFill") => Id);
        let host = view(c"NSView", frame)?;
        // The layer first: a view that hosts it, not one that draws into it.
        send!(host, c"setLayer:" -> (), layer => Id);
        send!(host, c"setWantsLayer:" -> (), true => bool);
        let looper = send!(looper, c"retain" -> Id);
        Ok((host, Playing::Video { player, looper }))
    }
}

/// The GIF of `file` in an image view.
unsafe fn picture(file: &Path, cover: bool, frame: Rect) -> Result<(Id, Playing), String> {
    let path = c_path(file)?;
    // SAFETY: AppKit's classes and messages with their signatures.
    unsafe {
        let image = send!(objc_getClass(c"NSImage".as_ptr()), c"alloc" -> Id);
        let image = send!(image, c"initWithContentsOfFile:" -> Id, string(&path) => Id);
        if image.is_null() {
            return Err("macOS cannot read this picture".into());
        }
        let Pair(width, height) = send!(image, c"size" -> Pair);
        let host = view(c"NSImageView", frame)?;
        send!(host, c"setImageScaling:" -> (), SCALE_BOTH_WAYS => usize);
        send!(host, c"setImage:" -> (), image => Id);
        send!(image, c"release" -> ());
        Ok((
            host,
            Playing::Picture {
                size: (width, height),
                cover,
            },
        ))
    }
}

/// The windows of the client: each view with a Metal layer, and whether its window can be seen.
unsafe fn client_views() -> Vec<(Id, bool)> {
    let mut found = Vec::new();
    // SAFETY: on the main thread; `NSApp` and the arrays live through the pool of the caller.
    unsafe {
        let app = send!(objc_getClass(c"NSApplication".as_ptr()), c"sharedApplication" -> Id);
        let metal = objc_getClass(c"CAMetalLayer".as_ptr());
        let windows = send!(app, c"windows" -> Id);
        for at in 0..send!(windows, c"count" -> usize) {
            let window = send!(windows, c"objectAtIndex:" -> Id, at => usize);
            let content = send!(window, c"contentView" -> Id);
            let seen = send!(window, c"occlusionState" -> usize) & VISIBLE != 0;
            let views = send!(content, c"subviews" -> Id);
            for at in 0..send!(views, c"count" -> usize) {
                let view = send!(views, c"objectAtIndex:" -> Id, at => usize);
                let layer = send!(view, c"layer" -> Id);
                if !layer.is_null() && send!(layer, c"isKindOfClass:" -> bool, metal => Id) {
                    found.push((view, seen));
                }
            }
        }
    }
    found
}

/// Whether the client is the program in use, and whether the system asks for no motion.
unsafe fn around() -> Around {
    // SAFETY: on the main thread; documented AppKit messages.
    unsafe {
        let app = send!(objc_getClass(c"NSApplication".as_ptr()), c"sharedApplication" -> Id);
        let workspace = send!(objc_getClass(c"NSWorkspace".as_ptr()), c"sharedWorkspace" -> Id);
        Around {
            focused: send!(app, c"isActive" -> bool),
            // A full screen program covers the window, which then cannot be seen.
            full_screen: false,
            reduce_motion: send!(workspace, c"accessibilityDisplayShouldReduceMotion" -> bool),
        }
    }
}

#[derive(Default)]
struct Stage {
    scene: Option<Scene>,
    under: Vec<Under>,
    waited: u32,
    failed: bool,
    /// The picture has one frame.
    still: bool,
}

impl Stage {
    unsafe fn clear(&mut self) {
        CLEARING.store(false, Ordering::Release);
        CLEARED.store(false, Ordering::Release);
        self.waited = 0;
        for under in self.under.drain(..) {
            // SAFETY: on the main thread.
            unsafe { under.remove() };
        }
    }

    /// Brings the windows in line with the job; the status to report.
    unsafe fn follow(&mut self) -> Result<Status, String> {
        let job = lock().job.clone();
        let scene = job.as_ref().map(|job| job.scene.clone());
        if scene != self.scene {
            // SAFETY: on the main thread.
            unsafe { self.clear() };
            self.scene = scene;
            self.failed = false;
            self.still = false;
        }
        let Some(job) = job else {
            return Ok(Status::Idle);
        };
        if self.failed {
            return Ok(Status::Failed);
        }
        // One frame: the client draws it itself.
        if let Scene::Movie { file, .. } = &job.scene
            && self.under.is_empty()
            && !self.still
        {
            self.still = super::movie::Movie::load(file)?.is_none();
        }
        if self.still {
            return Ok(Status::Still);
        }
        // SAFETY: on the main thread, inside the caller's pool.
        unsafe {
            take_clear()?;
            let views = client_views();
            let mut at = 0;
            while at < self.under.len() {
                if views.iter().any(|(view, _)| *view == self.under[at].client) {
                    at += 1;
                } else {
                    self.under.swap_remove(at).remove();
                }
            }
            for &(view, _) in &views {
                if !self.under.iter().any(|u| u.client == view) {
                    self.under.push(Under::new(&job.scene, view)?);
                    CLEARING.store(true, Ordering::Release);
                    send!(view, c"setNeedsDisplay:" -> (), true => bool);
                }
            }
            let around = around();
            let mut any_seen = false;
            for under in &mut self.under {
                let seen = views.iter().any(|&(v, seen)| v == under.client && seen);
                any_seen |= seen;
                under.step(seen && pace::moves(around, job.pause_unfocused))?;
            }
            if self.under.is_empty() {
                return Ok(Status::Starting);
            }
            if CLEARED.load(Ordering::Acquire) {
                return Ok(Status::Showing);
            }
            self.waited += u32::from(any_seen);
            if self.waited > PATIENCE {
                return Err("the client's frames did not become transparent".into());
            }
            for under in &self.under {
                send!(under.client, c"setNeedsDisplay:" -> (), true => bool);
            }
            Ok(Status::Starting)
        }
    }
}

thread_local! {
    /// The main thread's.
    static STAGE: RefCell<Stage> = RefCell::default();
}

/// A tick is on its way to the main queue.
static QUEUED: AtomicBool = AtomicBool::new(false);

/// One tick, on the main thread.
extern "C" fn sync(_: *mut c_void) {
    QUEUED.store(false, Ordering::Release);
    let done = std::panic::catch_unwind(|| {
        STAGE.with(|stage| {
            let Ok(mut stage) = stage.try_borrow_mut() else {
                return;
            };
            // SAFETY: the main queue runs this on the main thread; the pool is popped after it.
            unsafe {
                let pool = objc_autoreleasePoolPush();
                let followed = stage.follow();
                if let Err(why) = &followed {
                    say(&format!("off: {why}"));
                    stage.clear();
                    stage.failed = true;
                }
                if let Some(scene) = stage.scene.clone() {
                    report(&scene, followed.unwrap_or(Status::Failed));
                }
                objc_autoreleasePoolPop(pool);
            }
        });
    });
    if done.is_err() {
        say("off: a panic");
        CLEARING.store(false, Ordering::Release);
    }
}

/// Starts the thread that ticks; whether it runs.
pub fn spawn() -> bool {
    std::thread::Builder::new()
        .name("phoecord-backdrop".into())
        .spawn(|| {
            let mut had = false;
            loop {
                std::thread::sleep(TICK);
                // One more tick after the job goes, to take the views away.
                let has = lock().job.is_some();
                if (has || had) && !QUEUED.swap(true, Ordering::AcqRel) {
                    // SAFETY: the main queue of this process; `sync` takes no context.
                    unsafe {
                        dispatch_async_f(
                            std::ptr::addr_of!(_dispatch_main_q),
                            std::ptr::null_mut(),
                            sync,
                        );
                    }
                }
                had = has;
            }
        })
        .is_ok()
}
