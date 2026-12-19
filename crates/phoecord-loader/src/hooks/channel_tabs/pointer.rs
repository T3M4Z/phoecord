//! Window-local input for the app strip. GPUI's routed click doesn't carry
//! the button or the drag source. Bind only the rendering thread's own HWND.
//! Keep the exact painted snapshot through a press, including popup tracking.
use super::{BRIDGE, Bridge, Input, Message, Snapshot, draw};
use crate::ui::channel_tabs::{
    Action,
    bar::{Control, Gesture},
};
use std::{
    cell::{Cell, RefCell},
    sync::{Arc, atomic::Ordering},
};
use windows_sys::Win32::{
    Foundation::{HWND, RECT},
    System::Threading::GetCurrentThreadId,
    UI::{HiDpi::GetDpiForWindow, WindowsAndMessaging::*},
};

thread_local! {
    static WINDOW:Cell<usize>=const {Cell::new(0)};
    static FRAME:RefCell<Option<Arc<Snapshot>>>=const{RefCell::new(None)};
    static DOWN:Cell<Option<(u32,u64,Control,f32,f32)>>=const{Cell::new(None)};
    static HOVER:Cell<Option<Control>>=const{Cell::new(None)};
    static MENU:Cell<bool>=const{Cell::new(false)};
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
        for (b, w) in draw::cells(p) {
            edge += w;
            if x < edge {
                return Some(b.control);
            }
        }
    } else if y >= h + 4. && y < h + 4. + if p.compact { 22. } else { 28. } {
        return p
            .favorites
            .get(((x - 3.) / draw::fav_width(p)) as usize)
            .map(|b| b.control);
    }
    None
}

fn popup(m: &MSG, frame: &Snapshot, slot: u8) -> Option<Gesture> {
    use Gesture::*;
    let tab = frame.book.tab(slot)?;
    let saved = frame.book.favorites.contains(&tab.route);
    let items = [
        (0, Duplicate),
        (if saved { 2 } else { 1 }, Favorite),
        (if tab.minimized { 4 } else { 3 }, Minimize),
        (if tab.pinned { 6 } else { 5 }, Pin),
        (7, Close),
        (8, Others),
        (11, Left),
        (9, Right),
        (10, Reopen),
    ];
    // SAFETY: local popup on its owner's UI thread, strings copied by
    // AppendMenuW, command returned directly without WM_COMMAND delivery.
    unsafe {
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return None;
        }
        for (i, (k, op)) in items.iter().enumerate() {
            if *op == Close && tab.pinned {
                continue;
            }
            let label: Vec<u16> = frame.panel.menu[*k].encode_utf16().chain(Some(0)).collect();
            AppendMenuW(menu, MF_STRING, i + 1, label.as_ptr());
        }
        MENU.set(true);
        let command = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON,
            m.pt.x,
            m.pt.y,
            0,
            m.hwnd,
            std::ptr::null(),
        );
        MENU.set(false);
        DestroyMenu(menu);
        items
            .get((command as usize).checked_sub(1)?)
            .map(|(_, op)| *op)
    }
}

fn handle(m: &MSG) -> bool {
    if MENU.get() || WINDOW.get() == 0 || WINDOW.get() != m.hwnd as usize {
        return false;
    }
    let Some(bridge) = BRIDGE.get() else {
        return false;
    };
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
        return false;
    };
    if width != frame.panel.viewport
        || frame.revision != bridge.drawn.load(Ordering::Acquire)
        || bridge.paused.load(Ordering::Acquire)
        || bridge.off.get().is_some()
    {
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
    let target = hit(&frame, x, y);
    if kind == WM_MOUSEMOVE {
        if HOVER.replace(target) != target {
            bridge.dirty.store(true, Ordering::Release);
        }
        return false;
    }
    let start = DOWN.take();
    if down {
        let Some(control) = target else { return false };
        if kind != m.message {
            bridge.trace("channel tabs: caption hit on strip");
        }
        DOWN.set(Some((kind, frame.revision, control, x, y)));
        bridge.trace("channel tabs: mouse down on strip");
        return true;
    }
    let Some((button, rev, source, sx, sy)) = start else {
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
        (WM_LBUTTONDOWN, Edit(Select(a)), Edit(Select(b)))
            if a != b && ((sx - x).abs() > 20. || (sy - y).abs() > 20.) =>
        {
            Input::Gesture(a, Gesture::Move(b))
        }
        (WM_LBUTTONDOWN, OpenFavorite(a), OpenFavorite(b)) if a != b && (sx - x).abs() > 20. => {
            Input::ReorderFav(a, b)
        }
        _ if source != dest => return true,
        (WM_MBUTTONDOWN, Edit(Select(slot)), _) => Input::Gesture(slot, Gesture::Close),
        (WM_RBUTTONDOWN, Edit(Select(slot)), _) => {
            let Some(op) = popup(m, &frame, slot) else {
                return true;
            };
            Input::Gesture(slot, op)
        }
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
        if std::panic::catch_unwind(|| handle(&msg)).unwrap_or(false) {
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
    assert_eq!(hit(&frame, 140., 23.), None);
    assert_eq!(hit(&frame, 1170., 8.), None);
}
