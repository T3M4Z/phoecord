//! Window-local input for the app strip. Bind only the rendering thread's own HWND.
//! Keep the exact painted snapshot through a press, including popup tracking.
use super::{BRIDGE, Bridge, Input, Message, Snapshot, drag, draw, popup};
use crate::hooks::click::Detail;
use crate::ui::channel_tabs::{
    Action, Library,
    bar::{Control, Gesture, MenuClick},
    keys,
};
use std::{
    cell::{Cell, RefCell},
    sync::{Arc, atomic::Ordering},
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{HWND, RECT},
    System::Threading::GetCurrentThreadId,
    UI::{HiDpi::GetDpiForWindow, WindowsAndMessaging::*},
};

thread_local! {
    static MENU_RELEASE: Cell<Option<MenuRelease>> = const { Cell::new(None) };
    static CAPTURED:Cell<bool>=const{Cell::new(false)};
    static WINDOW:Cell<usize>=const {Cell::new(0)};
    static FRAME:RefCell<Option<Arc<Snapshot>>>=const{RefCell::new(None)};
    static DOWN:Cell<Option<(u32,u64,Control,f32,f32)>>=const{Cell::new(None)};
    static HOVER:Cell<Option<Control>>=const{Cell::new(None)};
    static HEIGHT:Cell<f32>=const{Cell::new(540.)};
}

/// GPUI can process a paint or timer message between mouse-up and the native entry callback.
const MENU_RELEASE_TIMEOUT: Duration = Duration::from_millis(250);

#[derive(Clone, Copy)]
struct MenuRelease {
    revision: u64,
    flags: usize,
    sampled: Instant,
}

impl MenuRelease {
    fn matches(self, revision: u64, mode: MenuClick, now: Instant) -> bool {
        self.revision == revision
            && now.saturating_duration_since(self.sampled) <= MENU_RELEASE_TIMEOUT
            && mode.matches(self.flags & 8 != 0, self.flags & 4 != 0)
    }
}

fn menu_gesture_matches(
    event: Option<Detail>,
    release: Option<MenuRelease>,
    revision: u64,
    mode: MenuClick,
    now: Instant,
) -> bool {
    match event {
        Some(click) => {
            click.left_button
                && !click.alt
                && !click.platform
                && !click.function
                && mode.matches(click.ctrl, click.shift)
        }
        None => release.is_some_and(|release| release.matches(revision, mode, now)),
    }
}

/// A later activation or cancelled interaction supersedes the sample.
fn cancels_menu_release(message: u32) -> bool {
    matches!(
        message,
        WM_KEYDOWN
            | WM_SYSKEYDOWN
            | WM_CHAR
            | WM_SYSCHAR
            | WM_CANCELMODE
            | WM_ACTIVATEAPP
            | WM_CONTEXTMENU
            | WM_LBUTTONDOWN
            | WM_RBUTTONDOWN
            | WM_MBUTTONDOWN
            | WM_XBUTTONDOWN
            | WM_NCLBUTTONDOWN
            | WM_NCRBUTTONDOWN
            | WM_NCMBUTTONDOWN
            | WM_NCXBUTTONDOWN
            | WM_LBUTTONDBLCLK
            | WM_RBUTTONDBLCLK
            | WM_MBUTTONDBLCLK
            | WM_XBUTTONDBLCLK
            | WM_RBUTTONUP
            | WM_MBUTTONUP
            | WM_XBUTTONUP
            | WM_NCLBUTTONUP
            | WM_NCRBUTTONUP
            | WM_NCMBUTTONUP
            | WM_NCXBUTTONUP
            | WM_MOUSEWHEEL
            | WM_MOUSEHWHEEL
            | WM_POINTERDOWN
    )
}

fn observe_menu_release(msg: &MSG) {
    if cancels_menu_release(msg.message) {
        MENU_RELEASE.set(None);
        return;
    }
    if msg.message != WM_LBUTTONUP {
        return;
    }
    // Even an unmodified release supersedes an earlier Ctrl release.
    MENU_RELEASE.set(None);
    let hwnd = WINDOW.get() as HWND;
    if hwnd.is_null() || msg.hwnd.is_null() || msg.wParam & 8 == 0 {
        return;
    }
    let Some(bridge) = BRIDGE.get() else { return };
    let Some(frame) = FRAME.with(|v| v.borrow().clone()) else {
        return;
    };
    if frame.panel.private
        || frame.revision != bridge.drawn.load(Ordering::Acquire)
        || bridge.paused.load(Ordering::Acquire)
        || bridge.off.get().is_some()
    {
        return;
    }
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetKeyState;
    // SAFETY: this is this thread's message queue. Consider the bound window and its owned menus.
    let release_in_client = unsafe {
        let root = GetAncestor(hwnd, GA_ROOTOWNER);
        !root.is_null()
            && GetAncestor(msg.hwnd, GA_ROOTOWNER) == root
            && GetAncestor(GetForegroundWindow(), GA_ROOTOWNER) == root
            && GetKeyState(18) >= 0
            && GetKeyState(0x5b) >= 0
            && GetKeyState(0x5c) >= 0
    };
    if release_in_client {
        MENU_RELEASE.set(Some(MenuRelease {
            revision: frame.revision,
            flags: msg.wParam,
            sampled: Instant::now(),
        }));
        bridge.trace("channel tabs: native mouse release sampled");
    }
}

fn size(hwnd: HWND) -> Option<(usize, f32)> {
    let mut rect = RECT::default();
    // SAFETY: only query the foreground client owned by this UI thread.
    unsafe {
        if hwnd.is_null()
            || GetForegroundWindow() != hwnd
            || GetWindowThreadProcessId(hwnd, std::ptr::null_mut()) != GetCurrentThreadId()
            || GetClientRect(hwnd, &mut rect) == 0
        {
            return None;
        }
        let scale = GetDpiForWindow(hwnd).max(96) as f32 / 96.;
        HEIGHT.set(rect.bottom as f32 / scale);
        let width = (rect.right as f32 / scale) as usize;
        (width >= 420).then_some((width, scale))
    }
}

pub(super) fn prepare(bridge: &Bridge) {
    FRAME.with(|v| v.borrow_mut().take());
    // SAFETY: no pointers passed, the thread is checked below.
    let hwnd = unsafe { GetForegroundWindow() };
    let Some((width, _)) = size(hwnd) else { return };
    if WINDOW.get() == 0 {
        // SAFETY: same thread, same process. No global or other-process hook.
        let hook = unsafe {
            SetWindowsHookExW(
                WH_GETMESSAGE,
                Some(message),
                std::ptr::null_mut(),
                GetCurrentThreadId(),
            )
        };
        if hook.is_null() {
            bridge.trace("channel tabs: window input unavailable");
            return;
        }
        WINDOW.set(hwnd as usize);
        bridge.trace("channel tabs: window input ready");
    }
    if WINDOW.get() == hwnd as usize
        && bridge.viewport.swap(width as u32, Ordering::AcqRel) != width as u32
    {
        let _ = bridge.tx.try_send(Message::Changed);
    }
}
pub(super) fn publish(snapshot: &Arc<Snapshot>) {
    if DOWN
        .get()
        .is_some_and(|(_, rev, ..)| rev != snapshot.revision)
    {
        DOWN.take();
        release_mouse();
        drag::clear();
    }
    FRAME.with(|v| *v.borrow_mut() = Some(snapshot.clone()));
}

fn hit(frame: &Snapshot, x: f32, y: f32) -> Option<Control> {
    let p = &frame.panel;
    let h = if p.compact { 22. } else { 32. };
    if x < 3. || y < 0. {
        return None;
    }
    if y < h {
        if x >= p.viewport as f32 - 140. {
            return None;
        }
        let mut edge = 3.;
        let mut body = None;
        for (b, w) in draw::cells(p) {
            edge += w;
            if let Control::Edit(Action::Select(_)) = b.control {
                body = Some(b.control);
            }
            if x < edge {
                if matches!(
                    b.control,
                    Control::Edit(Action::Close(_) | Action::Unpin(_))
                ) && (x >= edge - 6. || (y - h / 2.).abs() >= 8.)
                {
                    return body;
                }
                return Some(b.control);
            }
        }
    } else {
        let height = if p.compact { 22. } else { 28. };
        let mut top = h + 4.;
        for start in p.favorite_rows() {
            if y >= top && y < top + height {
                let mut edge = 3.;
                for (b, w) in p.cells(start) {
                    edge += w;
                    if x < edge {
                        return Some(b.control);
                    }
                }
            }
            top += height + 4.;
        }
    }
    None
}

pub(super) fn can_record() -> bool {
    WINDOW.get() != 0 && size(WINDOW.get() as HWND).is_some()
}

fn take_mouse(hwnd: HWND) {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetCapture, SetCapture};
    // SAFETY: caller verified this foreground window and thread. Never steal capture.
    unsafe {
        if GetCapture().is_null() {
            SetCapture(hwnd);
            CAPTURED.set(GetCapture() == hwnd);
        }
    }
}

fn release_mouse() {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetCapture, ReleaseCapture};
    // SAFETY: only release capture that this gesture acquired and still owns.
    unsafe {
        if CAPTURED.take() && GetCapture() as usize == WINDOW.get() {
            ReleaseCapture();
        }
    }
}

pub(super) fn check_focus(bridge: &Bridge) {
    if WINDOW.get() == 0 {
        return;
    }
    // SAFETY: only compare handles on the bound render thread.
    if unsafe { GetForegroundWindow() } as usize != WINDOW.get() {
        keys::cancel();
        drag::reset();
        cancel_drag(bridge);
        if !super::editor::active() {
            popup::dismiss(bridge);
        }
    }
}

fn cancel_drag(bridge: &Bridge) {
    release_mouse();
    DOWN.take();
    super::editor::stop();
    popup::cancel_press();
    if drag::clear() {
        bridge.dirty.store(true, Ordering::Release);
    }
}

fn typed(m: &MSG, key: u8, mods: u8) -> String {
    let mut text = String::new();
    if key >= 32 && mods & 5 == 0 {
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetKeyboardState, ToUnicode};
        let mut state = [0u8; 256];
        let mut buf = [0u16; 8];
        // SAFETY: own focused window only. Sized local buffers. Flag 4 leaves keyboard dead-key state alone.
        unsafe {
            if GetKeyboardState(state.as_mut_ptr()) != 0 {
                let n = ToUnicode(
                    key as u32,
                    ((m.lParam >> 16) & 255) as u32,
                    state.as_ptr(),
                    buf.as_mut_ptr(),
                    8,
                    4,
                );
                if (1..=8).contains(&n) {
                    text = String::from_utf16_lossy(&buf[..n as usize]);
                }
            }
        }
    }
    text
}
fn keyboard(m: &MSG, bridge: &Bridge) -> bool {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetKeyState;
    let Some((width, _)) = size(m.hwnd) else {
        keys::cancel();
        cancel_drag(bridge);
        return false;
    };
    // SAFETY: query only modifier bits in the foreground window's own queue.
    let held = |vk| unsafe { GetKeyState(vk) < 0 };
    if held(0x5b) || held(0x5c) {
        return false;
    }
    let mods = u8::from(held(17)) | u8::from(held(16)) << 1 | u8::from(held(18)) << 2;
    let Ok(key) = u8::try_from(m.wParam) else {
        return false;
    };
    let repeated = m.lParam & (1 << 30) != 0;
    if keys::recording() {
        if !repeated && keys::capture(key, mods) {
            return true;
        }
        return false;
    }
    if super::hub::active() {
        if bridge.paused.load(Ordering::Acquire) || bridge.off.get().is_some() {
            super::hub::cancel(bridge);
            return false;
        }
        let Some(f) = FRAME.with(|v| v.borrow().clone()) else {
            super::hub::cancel(bridge);
            return false;
        };
        if f.revision != bridge.drawn.load(Ordering::Acquire) || f.panel.private {
            super::hub::cancel(bridge);
            return false;
        }
        let text = typed(m, key, mods);
        if !repeated || !matches!(key, 13 | 27 | 9) {
            let action = match (key, mods) {
                (9, 2) => super::hub::KEY_REVERSE,
                (8, 1) => super::hub::KEY_WORD,
                (b'U', 1) => super::hub::KEY_CLEAR,
                _ => key,
            };
            super::hub::key(bridge, &f, action, &text);
        }
        return true;
    }
    if super::editor::active() {
        if bridge.paused.load(Ordering::Acquire)
            || bridge.off.get().is_some()
            || bridge.drawn.load(Ordering::Acquire) == 0
            || FRAME.with(|v| v.borrow().is_none())
        {
            super::editor::cancel(bridge);
            return false;
        }
        if crate::ui::modal::shared()
            .try_lock()
            .map_or(true, |m| m.is_open())
        {
            return false;
        }
        if let Some(f) = FRAME.with(|v| v.borrow().clone()) {
            if super::editor::editing() {
                if !repeated || !matches!(key, 13 | 27 | 9) {
                    super::editor::input(bridge, &f, key, mods, &typed(m, key, mods));
                }
                return true;
            }
            if repeated {
                return true;
            }
            if key == 27 {
                release_mouse();
            }
            super::editor::shortcut(bridge, &f, key, mods);
        }
        return true;
    }
    if key == 27 {
        if repeated {
            return popup::is_open() || drag::active();
        }
        if DOWN.get().is_some() {
            cancel_drag(bridge);
            bridge.dirty.store(true, Ordering::Release);
            return true;
        }
        if drag::reset() {
            bridge.dirty.store(true, Ordering::Release);
            return true;
        }
        return popup::escape(bridge);
    }
    let Some(chord) = keys::Chord::new(key, mods) else {
        return false;
    };
    if DOWN.get().is_some()
        || bridge.paused.load(Ordering::Acquire)
        || bridge.off.get().is_some()
        || popup::is_open()
        || crate::ui::modal::shared()
            .try_lock()
            .map_or(true, |m| m.is_open())
    {
        return false;
    }
    FRAME.with(|v| {
        let frame = v.borrow();
        let Some(f) = frame.as_ref() else {
            return false;
        };
        if f.panel.viewport != width
            || f.revision != bridge.drawn.load(Ordering::Acquire)
            || f.panel.bindings.action(chord).is_none()
        {
            return false;
        }
        if f.panel.bindings.action(chord) == Some(4) {
            if f.panel.private {
                return false;
            }
            if !repeated {
                super::hub::open(bridge, f, 0);
            }
            return true;
        }
        repeated
            || bridge
                .tx
                .try_send(Message::Action(f.revision, Input::Shortcut(chord)))
                .is_ok()
    })
}

fn handle(m: &MSG) -> bool {
    if WINDOW.get() == 0 || WINDOW.get() != m.hwnd as usize {
        return false;
    }
    let Some(bridge) = BRIDGE.get() else {
        return false;
    };
    if matches!(
        m.message,
        WM_KILLFOCUS | WM_CANCELMODE | WM_SIZE | WM_CAPTURECHANGED
    ) {
        keys::cancel();
        cancel_drag(bridge);
        if m.message != WM_CAPTURECHANGED {
            super::hub::cancel(bridge);
        }
        if m.message == WM_CAPTURECHANGED || super::editor::active() {
            popup::finish_edit(bridge);
        } else {
            popup::dismiss(bridge);
        }
        return false;
    }
    if matches!(m.message, WM_KEYDOWN | WM_SYSKEYDOWN) {
        return keyboard(m, bridge);
    }
    if matches!(m.message, WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN) {
        keys::cancel();
    }
    if crate::ui::modal::shared()
        .try_lock()
        .map_or(true, |m| m.is_open())
    {
        cancel_drag(bridge);
        popup::finish_edit(bridge);
        return false;
    }
    if m.message == WM_MOUSEWHEEL && super::hub::active() {
        if let Some(frame) = FRAME.with(|v| v.borrow().clone())
            && size(m.hwnd).is_some_and(|(w, _)| w == frame.panel.viewport)
            && frame.revision == bridge.drawn.load(Ordering::Acquire)
            && !bridge.paused.load(Ordering::Acquire)
            && bridge.off.get().is_none()
        {
            super::hub::wheel(bridge, &frame, (m.wParam >> 16) as i16 as i32);
            return true;
        }
        super::hub::cancel(bridge);
        return false;
    }
    let caption = m.wParam == HTCAPTION as usize;
    let kind = match m.message {
        WM_NCLBUTTONDOWN if caption => WM_LBUTTONDOWN,
        WM_NCLBUTTONUP if caption => WM_LBUTTONUP,
        WM_NCRBUTTONDOWN if caption => WM_RBUTTONDOWN,
        WM_NCRBUTTONUP if caption => WM_RBUTTONUP,
        WM_NCMBUTTONDOWN if caption => WM_MBUTTONDOWN,
        WM_NCMBUTTONUP if caption => WM_MBUTTONUP,
        WM_LBUTTONDOWN | WM_MBUTTONDOWN | WM_RBUTTONDOWN | WM_LBUTTONUP | WM_RBUTTONUP
        | WM_MBUTTONUP | WM_MOUSEMOVE => m.message,
        _ => return false,
    };
    let down = matches!(kind, WM_LBUTTONDOWN | WM_MBUTTONDOWN | WM_RBUTTONDOWN);
    let Some(frame) = FRAME.with(|v| v.borrow().clone()) else {
        return false;
    };
    let Some((width, scale)) = size(m.hwnd) else {
        cancel_drag(bridge);
        return false;
    };
    if width != frame.panel.viewport
        || frame.revision != bridge.drawn.load(Ordering::Acquire)
        || bridge.paused.load(Ordering::Acquire)
        || bridge.off.get().is_some()
    {
        cancel_drag(bridge);
        return false;
    }
    let mut pt = windows_sys::Win32::Foundation::POINT {
        x: m.lParam as i16 as i32,
        y: (m.lParam >> 16) as i16 as i32,
    };
    if kind != m.message {
        // SAFETY: non-client mouse messages supply screen coordinates.
        if unsafe { windows_sys::Win32::Graphics::Gdi::ScreenToClient(m.hwnd, &mut pt) } == 0 {
            return false;
        }
    }
    let (x, y) = (pt.x as f32 / scale, pt.y as f32 / scale);
    if super::hub::active() {
        let mouse = match kind {
            WM_LBUTTONDOWN => popup::Mouse::Down,
            WM_LBUTTONUP => popup::Mouse::Up,
            WM_MOUSEMOVE => popup::Mouse::Move,
            _ => popup::Mouse::Right,
        };
        return super::hub::mouse(bridge, &frame, x, y, mouse);
    }
    let target = hit(&frame, x, y);
    let member = popup::drop_at(x, y);
    let modifiers = if kind != m.message && kind == WM_LBUTTONDOWN {
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetKeyState;
        // SAFETY: caption wParam holds HTCAPTION rather than client modifier flags.
        unsafe { usize::from(GetKeyState(17) < 0) * 8 + usize::from(GetKeyState(16) < 0) * 4 }
    } else {
        m.wParam
    };
    if kind == WM_LBUTTONDOWN && !super::editor::active() {
        if member.is_none()
            && popup::is_open()
            && target.is_some()
            && y < if frame.panel.compact { 50. } else { 64. }
            && !popup::contains_point(x, y)
        {
            popup::dismiss(bridge);
        }
        let source = member
            .map(|v| v.0)
            .or_else(|| (!popup::is_open()).then_some(target).flatten())
            .filter(|v| drag::movable(*v));
        if let Some(c) = source
            && modifiers & 12 != 0
        {
            drag::choose(&frame, c, modifiers & 4 != 0, modifiers & 8 != 0);
            DOWN.take();
            popup::cancel_press();
            bridge.trace("channel tabs: selection changed");
            bridge.dirty.store(true, Ordering::Release);
            return true;
        }
        if !popup::is_open()
            && !matches!(source, Some(Control::Folder(_)))
            && source.is_none_or(|c| !drag::selected(c))
            && drag::reset()
        {
            bridge.dirty.store(true, Ordering::Release);
        }
    }
    if let Some((WM_LBUTTONDOWN, rev, source, sx, sy)) = DOWN.get() {
        if rev != frame.revision || down || (kind == WM_MOUSEMOVE && m.wParam & 1 == 0) {
            cancel_drag(bridge);
        } else if drag::movable(source)
            && matches!(kind, WM_MOUSEMOVE | WM_LBUTTONUP)
            && (drag::active() || (sx - x).abs() > 20. || (sy - y).abs() > 20.)
        {
            if kind == WM_MOUSEMOVE && !drag::active() {
                take_mouse(m.hwnd);
            }
            if member.is_some() && kind == WM_MOUSEMOVE {
                popup::event(bridge, &frame, x, y, popup::Mouse::Move);
            }
            let dest = member
                .or_else(|| target.and_then(|c| drag::side(&frame, c, x)))
                .or_else(|| drag::gap(&frame, x, y));
            let (changed, input) = drag::preview(&frame, source, dest, (x, y, HEIGHT.get()));
            if changed {
                if kind == WM_MOUSEMOVE
                    && member.is_none()
                    && let Some((folder @ Control::Folder(_), _, true)) = dest
                    && drag::cue(folder) == Some(drag::Cue::Inside)
                    && !popup::expanded(folder)
                {
                    popup::open(bridge, &frame, folder, false, (x, y), HEIGHT.get());
                }
                bridge.dirty.store(true, Ordering::Release);
            }
            if kind == WM_LBUTTONUP {
                cancel_drag(bridge);
                if let Some(input) = input {
                    drag::reset();
                    popup::finish_edit(bridge);
                    let _ = bridge.tx.try_send(Message::Action(rev, input));
                    bridge.trace("channel tabs: drop submitted");
                }
            }
            return true;
        }
    }
    let mouse = match kind {
        WM_MOUSEMOVE => popup::Mouse::Move,
        WM_RBUTTONDOWN => popup::Mouse::Right,
        WM_LBUTTONDOWN => popup::Mouse::Down,
        WM_MBUTTONDOWN => popup::Mouse::Middle,
        _ => popup::Mouse::Up,
    };
    if mouse == popup::Mouse::Move && m.wParam & 3 == 0 && super::editor::drawing() {
        super::editor::stop();
        release_mouse();
    }
    if super::editor::event(bridge, &frame, x, y, mouse) {
        if super::editor::drawing() {
            take_mouse(m.hwnd);
        } else {
            release_mouse();
        }
        return true;
    }
    if kind == WM_LBUTTONUP
        && DOWN
            .get()
            .is_some_and(|(_, _, c, ..)| !matches!(c, Control::Folder(_)))
        && drag::reset()
    {
        bridge.dirty.store(true, Ordering::Release);
    }
    if popup::event(bridge, &frame, x, y, mouse) {
        if HOVER.take().is_some() {
            bridge.dirty.store(true, Ordering::Release);
        }
        if kind == WM_LBUTTONDOWN
            && let Some((source, _, _)) = member
        {
            DOWN.set(Some((kind, frame.revision, source, x, y)));
        } else if kind != WM_MOUSEMOVE {
            DOWN.take();
        }
        return kind != WM_MOUSEMOVE;
    }
    if kind == WM_MOUSEMOVE {
        if HOVER.replace(target) != target {
            bridge.dirty.store(true, Ordering::Release);
        }
        return false;
    }
    let start = DOWN.take();
    if down {
        if kind == WM_RBUTTONDOWN
            && target.is_none()
            && x >= 3.
            && (x < width as f32 - 144. || y >= if frame.panel.compact { 22. } else { 32. })
            && y >= 0.
            && y < (if frame.panel.compact { 22. } else { 32. })
                + frame.panel.favorite_rows().count() as f32
                    * if frame.panel.compact { 26. } else { 32. }
        {
            popup::open(bridge, &frame, Control::More, true, (x, y), HEIGHT.get());
            bridge.trace("channel tabs: mouse down on strip");
            return true;
        }
        let Some(control) = target else { return false };
        if kind != m.message {
            bridge.trace("channel tabs: caption hit on strip");
        }
        DOWN.set(Some((kind, frame.revision, control, x, y)));
        bridge.trace("channel tabs: mouse down on strip");
        return true;
    }
    let Some((button, rev, source, ..)) = start else {
        return false;
    };
    if button + 1 != kind || rev != frame.revision {
        return false;
    }
    bridge.trace("channel tabs: mouse up on strip");
    let Some(dest) = target else { return true };
    use Action::Select;
    use Control::{Edit, OpenFavorite};
    let input = match (button, source, dest) {
        _ if source != dest => return true,
        (WM_LBUTTONDOWN, Control::Studio, _) => {
            super::editor::customize(bridge, &frame);
            return true;
        }
        (WM_LBUTTONDOWN, c @ (Control::Spaces | Control::History), _) => {
            super::hub::open(bridge, &frame, if c == Control::History { 3 } else { 1 });
            return true;
        }
        (WM_LBUTTONDOWN, Control::Hub, _) => {
            super::hub::open(bridge, &frame, 0);
            return true;
        }
        (WM_LBUTTONDOWN, Control::Folder(_), _) | (WM_RBUTTONDOWN, _, _) => {
            popup::open(
                bridge,
                &frame,
                source,
                button == WM_RBUTTONDOWN,
                (x, y),
                HEIGHT.get(),
            );
            return true;
        }
        (WM_MBUTTONDOWN, Control::Back, _) if frame.panel.previous_chat.is_some() => {
            Input::Work(super::session::Work::Previous)
        }
        (WM_MBUTTONDOWN, Control::Folder(i), _) => Input::Library(Library::OpenAll(i)),
        (WM_MBUTTONDOWN, OpenFavorite(i), _) => Input::Library(Library::OpenBackground(i)),
        (WM_MBUTTONDOWN, Edit(Select(slot)), _) => Input::Gesture(slot, Gesture::Close),
        (WM_LBUTTONDOWN, _, _) => Input::Button(source.key()),
        _ => return true,
    };
    // A modal popup can pump frames and change account or reuse a slot.
    if bridge.drawn.load(Ordering::Acquire) == rev && !bridge.paused.load(Ordering::Acquire) {
        let _ = bridge.tx.try_send(Message::Action(rev, input));
    }
    true
}

unsafe extern "system" fn message(code: i32, w: usize, l: isize) -> isize {
    if code == HC_ACTION as i32 && w == PM_REMOVE as usize && l != 0 {
        // SAFETY: Windows supplies a live MSG while the callback runs. Copy
        // before tracking a menu so no mutable borrow spans the nested loop.
        let msg = unsafe { *(l as *const MSG) };
        if std::panic::catch_unwind(|| {
            observe_menu_release(&msg);
            handle(&msg)
        })
        .unwrap_or(false)
        {
            if msg.message == WM_LBUTTONUP {
                MENU_RELEASE.set(None);
            }
            // SAFETY: removed messages can be replaced. Avoid a second GPUI click.
            unsafe {
                (*(l as *mut MSG)).message = WM_NULL;
            }
        }
    }
    // SAFETY: forward the original callback arguments.
    unsafe { CallNextHookEx(std::ptr::null_mut(), code, w, l) }
}

pub(super) fn hovered(control: Control) -> bool {
    HOVER.get() == Some(control)
}

#[test]
fn native_menu_release_survives_housekeeping_but_expires_or_loses_to_new_input() {
    assert!(!cancels_menu_release(WM_PAINT));
    assert!(!cancels_menu_release(WM_TIMER));
    assert!(cancels_menu_release(WM_KEYDOWN));
    assert!(cancels_menu_release(WM_RBUTTONDOWN));
    assert!(cancels_menu_release(WM_CANCELMODE));

    let now = Instant::now();
    let release = MenuRelease {
        revision: 3,
        flags: 8,
        sampled: now,
    };
    assert!(release.matches(3, MenuClick::Ctrl, now));
    assert!(!release.matches(4, MenuClick::Ctrl, now));
    assert!(!release.matches(3, MenuClick::CtrlShift, now));
    assert!(!release.matches(3, MenuClick::Off, now));
    assert!(!release.matches(
        3,
        MenuClick::Ctrl,
        now + MENU_RELEASE_TIMEOUT + Duration::from_millis(1)
    ));
    assert!(
        MenuRelease {
            flags: 8 | 4,
            ..release
        }
        .matches(3, MenuClick::CtrlShift, now)
    );
}

#[test]
fn native_menu_uses_its_click_event_before_any_window_sample() {
    let now = Instant::now();
    let release = MenuRelease {
        revision: 3,
        flags: 8,
        sampled: now,
    };
    let ctrl = Detail {
        count: 1,
        left_button: true,
        ctrl: true,
        ..Detail::default()
    };
    let ctrl_shift = Detail {
        shift: true,
        ..ctrl
    };
    let matches = |event, sample, mode| menu_gesture_matches(event, sample, 3, mode, now);
    assert!(matches(Some(ctrl), None, MenuClick::Ctrl));
    assert!(matches(
        Some(ctrl_shift),
        Some(release),
        MenuClick::CtrlShift
    ));
    assert!(!matches(Some(ctrl), None, MenuClick::Off));
    assert!(matches(None, Some(release), MenuClick::Ctrl));
    for ordinary in [
        Detail {
            ctrl: false,
            ..ctrl
        },
        Detail {
            left_button: false,
            ..ctrl
        },
        Detail { alt: true, ..ctrl },
        Detail {
            platform: true,
            ..ctrl
        },
        Detail {
            function: true,
            ..ctrl
        },
        ctrl_shift,
    ] {
        assert!(!matches(Some(ordinary), Some(release), MenuClick::Ctrl));
    }
}

#[test]
fn logical_hits_exclude_window_controls_and_respect_nav_and_compact_height() {
    use crate::ui::channel_tabs::{
        Route, Tabs,
        bar::{Bar, Labels, Options},
    };
    let mut tabs = Tabs::default();
    tabs.observe(
        Route {
            channel: 1000000000000000001,
            guild: None,
        },
        true,
    );
    tabs.book.name_group(None, "A");
    tabs.book.name_group(None, "Longer name");
    let panel = Bar::default().panel(
        &tabs,
        Options {
            viewport: 1200,
            compact: true,
            ..Options::default()
        },
        &Labels::new("en".into()),
        &Default::default(),
        None,
    );
    let frame = Snapshot {
        panel,
        book: tabs.book,
        account: 1,
        channel: 2,
        revision: 1,
        awaiting_mount: false,
    };
    assert_eq!(hit(&frame, 14., 8.), Some(Control::Back));
    assert_eq!(
        hit(&frame, 140., 8.),
        Some(Control::Edit(Action::Select(0)))
    );
    // Nav ends at 114. A 220 px tab ends at 334 with a 6 px inset.
    assert_eq!(
        hit(&frame, 311., 9.),
        Some(Control::Edit(Action::Select(0)))
    );
    assert_eq!(hit(&frame, 312., 9.), Some(Control::Edit(Action::Close(0))));
    assert_eq!(
        hit(&frame, 328., 9.),
        Some(Control::Edit(Action::Select(0)))
    );
    assert_eq!(
        hit(&frame, 320., 1.),
        Some(Control::Edit(Action::Select(0)))
    );
    assert_eq!(hit(&frame, 140., 23.), None);
    assert_eq!(hit(&frame, 1170., 8.), None);
    let boundary = 3. + frame.panel.favorite_widths[0] as f32;
    assert_eq!(hit(&frame, boundary - 1., 30.), Some(Control::Folder(0)));
    assert_eq!(hit(&frame, boundary, 30.), Some(Control::Folder(1)));
    assert_eq!(hit(&frame, boundary, 48.), None);
}

pub(super) fn native(bridge: &Bridge, target: super::Target, click: Option<Detail>) {
    bridge.trace(match target {
        super::Target::User(_) | super::Target::Channel(_, None | Some(0)) => {
            "channel tabs: native DM entry selected"
        }
        super::Target::Channel(_, Some(_)) => "channel tabs: native channel entry selected",
    });
    let release = MENU_RELEASE.take();
    let hwnd = WINDOW.get() as HWND;
    let (Some((_, scale)), Some(frame)) = (size(hwnd), FRAME.with(|v| v.borrow().clone())) else {
        bridge.trace("channel tabs: native click without a bound window and frame");
        return;
    };
    if frame.revision != bridge.drawn.load(Ordering::Acquire) {
        bridge.trace("channel tabs: native click with stale frame");
        return;
    }
    // Only the ChannelTabs entry callback has a validated native target.
    if click.is_some() {
        bridge.trace("channel tabs: native menu event decoded");
    }
    if !frame.panel.private
        && menu_gesture_matches(
            click,
            release,
            frame.revision,
            frame.panel.base.menu_click,
            Instant::now(),
        )
    {
        let accepted = !bridge.paused.load(Ordering::Acquire)
            && bridge.off.get().is_none()
            && bridge
                .tx
                .try_send(Message::Action(
                    frame.revision,
                    Input::Native(target, super::Native::MenuShortcut),
                ))
                .is_ok();
        bridge.trace(if accepted {
            "channel tabs: native menu modifier matched"
        } else {
            "channel tabs: native menu action not queued"
        });
        return;
    }
    bridge.trace(if click.is_some() || release.is_some() {
        "channel tabs: native menu modifier rejected"
    } else {
        "channel tabs: native menu modifier unavailable"
    });
    let mut point = windows_sys::Win32::Foundation::POINT::default();
    // SAFETY: writable stack point and this thread's foreground window.
    let pos = unsafe {
        if GetCursorPos(&mut point) != 0
            && windows_sys::Win32::Graphics::Gdi::ScreenToClient(hwnd, &mut point) != 0
        {
            (point.x as f32 / scale, point.y as f32 / scale)
        } else {
            (12., 36.)
        }
    };
    popup::native(bridge, &frame, target, pos, HEIGHT.get());
}

pub(super) fn height() -> f32 {
    HEIGHT.get()
}
