//! Small click-through windows of PhoeCord's own over the client's main window: how oneko's cat
//! and the package plugins' sprites are drawn (no element of the client's views, so no signature
//! and no redraws of the client), and how the mouse over the window is read.

use phoecord_core::overlay::Pointer;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION, ClientToScreen,
    CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, HDC,
    HGDIOBJ, ReleaseDC, SelectObject,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForWindow, SetThreadDpiAwarenessContext,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, EnumWindows, GW_OWNER,
    GetClientRect, GetCursorPos, GetWindow, GetWindowThreadProcessId, IsIconic, IsWindowVisible,
    MSG, PM_REMOVE, PeekMessageW, RegisterClassExW, SW_HIDE, SW_SHOWNOACTIVATE, ShowWindow,
    TranslateMessage, ULW_ALPHA, UpdateLayeredWindow, WNDCLASSEXW, WS_EX_LAYERED, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT, WS_POPUP,
};

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

struct Search {
    pid: u32,
    found: HWND,
}

unsafe extern "system" fn visit(hwnd: HWND, lparam: LPARAM) -> i32 {
    // SAFETY: `lparam` is the `&mut Search` `main_window` passed to `EnumWindows`.
    let search = unsafe { &mut *(lparam as *mut Search) };
    let mut pid = 0u32;
    // SAFETY: plain Win32 calls on a handle `EnumWindows` gave.
    unsafe {
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pid == search.pid && IsWindowVisible(hwnd) != 0 && GetWindow(hwnd, GW_OWNER).is_null() {
            search.found = hwnd;
            return 0;
        }
    }
    1
}

/// The visible top-level window without an owner of the process `pid`: a client's main window.
pub fn main_window(pid: u32) -> Option<HWND> {
    let mut search = Search {
        pid,
        found: std::ptr::null_mut(),
    };
    // SAFETY: `visit` only uses `lparam` as the `Search` that outlives this call.
    unsafe { EnumWindows(Some(visit), &mut search as *mut Search as LPARAM) };
    (!search.found.is_null()).then_some(search.found)
}

/// A window's client area on screen (physical pixels) and its scale.
#[derive(Clone, Copy, PartialEq)]
pub struct Area {
    pub left: i32,
    pub top: i32,
    pub width: i32,
    pub height: i32,
    pub scale: f64,
}

/// The area of `main`, while it shows.
// A window handle is not a pointer to read: Windows checks it and the call fails.
#[allow(clippy::not_unsafe_ptr_arg_deref)]
pub fn area(main: HWND) -> Option<Area> {
    let mut rect = RECT::default();
    let mut origin = POINT { x: 0, y: 0 };
    // SAFETY: plain Win32 calls; a window that is gone makes them fail.
    unsafe {
        if IsIconic(main) != 0
            || IsWindowVisible(main) == 0
            || GetClientRect(main, &mut rect) == 0
            || ClientToScreen(main, &mut origin) == 0
        {
            return None;
        }
        let dpi = GetDpiForWindow(main);
        Some(Area {
            left: origin.x,
            top: origin.y,
            width: rect.right - rect.left,
            height: rect.bottom - rect.top,
            scale: if dpi == 0 { 1.0 } else { f64::from(dpi) / 96.0 },
        })
    }
}

/// The mouse in the area, in physical pixels, while it is over it.
pub fn cursor_in(area: Area) -> Option<(i32, i32)> {
    let mut cursor = POINT { x: 0, y: 0 };
    // SAFETY: an out pointer to a local.
    if unsafe { GetCursorPos(&mut cursor) } == 0 {
        return None;
    }
    let (x, y) = (cursor.x - area.left, cursor.y - area.top);
    ((0..area.width).contains(&x) && (0..area.height).contains(&y)).then_some((x, y))
}

/// The mouse over the main window of the process `pid`, this one or another (the proxy asks for
/// its client's).
pub fn pointer_of(pid: u32) -> Option<Pointer> {
    // Physical pixels whatever the process says of itself; put back for the thread's other work.
    // SAFETY: a documented context value; the old one is given back below.
    let old = unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    let found = main_window(pid).and_then(area).and_then(|a| {
        let (x, y) = cursor_in(a)?;
        Some(Pointer {
            x: f64::from(x) / a.scale,
            y: f64::from(y) / a.scale,
            width: f64::from(a.width) / a.scale,
            height: f64::from(a.height) / a.scale,
        })
    });
    if !old.is_null() {
        // SAFETY: the context this thread had.
        unsafe { SetThreadDpiAwarenessContext(old) };
    }
    found
}

/// A 32-bit top-down DIB in a memory DC, for `UpdateLayeredWindow`.
struct Canvas {
    dc: HDC,
    bitmap: HGDIOBJ,
    old: HGDIOBJ,
    bits: *mut u8,
    width: i32,
    height: i32,
}

impl Canvas {
    fn new(width: i32, height: i32) -> Option<Canvas> {
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        // SAFETY: a screen-compatible memory DC and a DIB section selected into it; both are
        // released in `drop`.
        unsafe {
            let dc = CreateCompatibleDC(std::ptr::null_mut());
            if dc.is_null() {
                return None;
            }
            let bitmap = CreateDIBSection(
                dc,
                &info,
                DIB_RGB_COLORS,
                &mut bits,
                std::ptr::null_mut(),
                0,
            );
            if bitmap.is_null() || bits.is_null() {
                DeleteDC(dc);
                return None;
            }
            let old = SelectObject(dc, bitmap);
            Some(Canvas {
                dc,
                bitmap,
                old,
                bits: bits.cast(),
                width,
                height,
            })
        }
    }

    fn paint(&mut self, pixels: &[u8]) {
        let len = (self.width * self.height * 4) as usize;
        // SAFETY: the DIB section holds `width * height` 32-bit pixels.
        let dst = unsafe { std::slice::from_raw_parts_mut(self.bits, len) };
        let n = len.min(pixels.len());
        dst[..n].copy_from_slice(&pixels[..n]);
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        // SAFETY: the objects `new` made, put back and deleted once.
        unsafe {
            SelectObject(self.dc, self.old);
            DeleteObject(self.bitmap);
            DeleteDC(self.dc);
        }
    }
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // SAFETY: the default handling of a message the system sent this window.
    unsafe { DefWindowProcW(hwnd, msg, w, l) }
}

/// Handles the messages of this thread's windows.
pub fn pump() {
    let mut msg = MSG::default();
    // SAFETY: the message pump of this thread's own windows.
    unsafe {
        while PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

/// One click-through window owned by the client's main window, so it stays above that window and
/// hides with it. It belongs to the thread that made it.
pub struct Layered {
    window: HWND,
    canvas: Option<Canvas>,
    shown: bool,
}

impl Layered {
    // As `area`: the handle is only handed to Windows.
    #[allow(clippy::not_unsafe_ptr_arg_deref)]
    pub fn new(main: HWND) -> Option<Layered> {
        let class = wide("PhoeCordOverlay");
        // SAFETY: a window class of this module (registering it again only fails) and a window of
        // it on this thread.
        let window = unsafe {
            let instance = GetModuleHandleW(std::ptr::null());
            let wc = WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(proc),
                hInstance: instance,
                lpszClassName: class.as_ptr(),
                ..Default::default()
            };
            RegisterClassExW(&wc);
            CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                class.as_ptr(),
                class.as_ptr(),
                WS_POPUP,
                0,
                0,
                1,
                1,
                main,
                std::ptr::null_mut(),
                instance,
                std::ptr::null(),
            )
        };
        (!window.is_null()).then_some(Layered {
            window,
            canvas: None,
            shown: false,
        })
    }

    /// Shows `bgra` (premultiplied, `width * height` pixels) with its corner at the screen point.
    pub fn draw(&mut self, left: i32, top: i32, width: i32, height: i32, bgra: &[u8]) {
        if self
            .canvas
            .as_ref()
            .is_none_or(|c| c.width != width || c.height != height)
        {
            self.canvas = Canvas::new(width, height);
        }
        let Some(canvas) = self.canvas.as_mut() else {
            return;
        };
        canvas.paint(bgra);
        let at = POINT { x: left, y: top };
        let size = SIZE {
            cx: width,
            cy: height,
        };
        let from = POINT { x: 0, y: 0 };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        // SAFETY: the layered window, the screen DC and the canvas's DC.
        unsafe {
            let screen = GetDC(std::ptr::null_mut());
            UpdateLayeredWindow(
                self.window,
                screen,
                &at,
                &size,
                canvas.dc,
                &from,
                0,
                &blend,
                ULW_ALPHA,
            );
            ReleaseDC(std::ptr::null_mut(), screen);
            if !self.shown {
                ShowWindow(self.window, SW_SHOWNOACTIVATE);
                self.shown = true;
            }
        }
    }

    pub fn hide(&mut self) {
        if self.shown {
            // SAFETY: our own window.
            unsafe { ShowWindow(self.window, SW_HIDE) };
            self.shown = false;
        }
    }
}

impl Drop for Layered {
    fn drop(&mut self) {
        // SAFETY: our own window, destroyed once on the thread that made it.
        unsafe { DestroyWindow(self.window) };
    }
}
