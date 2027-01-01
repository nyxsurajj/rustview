//! The window has no title of Windows' own: the photo goes up to its upper edge. What the title did is done here: moving the window,
//! making it larger, its three buttons, and the places Windows 11 offers over the middle one.
use super::{APP, WM_MOUSELEAVE, act, menu, moved, redraw, wake};
use crate::bars::{self, Act, Id};
use windows::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    UI::{HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi}, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

/// The window was made with a title: now it is without.
pub(super) fn begin(hwnd: HWND) {
    let _ = unsafe { SetWindowPos(hwnd, None, 0, 0, 0, 0, SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE) };
}

/// How much there is going to be inside of a window of this size, or at this place, which is not there yet.
pub(super) fn inside(place: Option<&WINDOWPLACEMENT>, size: (i32, i32), dpi: u32) -> (u32, u32) {
    let e = unsafe { GetSystemMetricsForDpi(SM_CYSIZEFRAME, dpi) + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi) };
    let (w, h) = match place {
        Some(p) if p.showCmd == SW_SHOWMAXIMIZED.0 as u32 => {
            let mut m = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            let _ = unsafe { GetMonitorInfoW(MonitorFromRect(&p.rcNormalPosition, MONITOR_DEFAULTTONEAREST), &mut m) };
            (m.rcWork.right - m.rcWork.left, m.rcWork.bottom - m.rcWork.top)
        }
        // no edge above: there the photo goes up to the top
        Some(p) => { let r = p.rcNormalPosition; (r.right - r.left - 2 * e, r.bottom - r.top - e) }
        None => (size.0 - 2 * e, size.1 - e),
    };
    (w.max(1) as u32, h.max(1) as u32)
}

/// One picture of the screen the window is on, in seconds.
pub(super) fn time(hwnd: HWND) -> f64 {
    let mut m = MONITORINFOEXW::default();
    m.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
    let mut d = DEVMODEW { dmSize: size_of::<DEVMODEW>() as u16, ..Default::default() };
    let ok = unsafe { GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), (&raw mut m).cast()).as_bool() && EnumDisplaySettingsW(windows::core::PCWSTR(m.szDevice.as_ptr()), ENUM_CURRENT_SETTINGS, &mut d).as_bool() };
    // 0 and 1 mean "what the screen does by itself"
    1.0 / if ok && d.dmDisplayFrequency > 20 { d.dmDisplayFrequency as f64 } else { 60.0 }
}

/// How wide the edge is at which the window is made larger.
fn edge(hwnd: HWND) -> i32 {
    unsafe { let dpi = GetDpiForWindow(hwnd); GetSystemMetricsForDpi(SM_CYSIZEFRAME, dpi) + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi) }
}

fn button(hit: usize) -> Option<Act> { match hit as u32 { HTMINBUTTON => Some(Act::Min), HTMAXBUTTON => Some(Act::Max), HTCLOSE => Some(Act::Shut), _ => None } }

/// What Windows asks about the frame. None: it is for the window itself.
pub(super) unsafe fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
    let own = || unsafe { GetWindowLongW(hwnd, GWL_STYLE) as u32 & WS_CAPTION.0 == WS_CAPTION.0 };
    let screen = || { let (x, y) = super::xy(lp); let mut p = POINT { x, y }; unsafe { let _ = ScreenToClient(hwnd, &mut p); } (p.x, p.y) };
    unsafe {
        match msg {
            WM_NCCALCSIZE if own() => {
                // the first rectangle is that of the window, and becomes that of what is inside
                let r = lp.0 as *mut RECT;
                let top = (*r).top;
                let done = DefWindowProcW(hwnd, msg, wp, lp);
                if done.0 != 0 { return Some(done) }
                (*r).top = top + if IsZoomed(hwnd).as_bool() { edge(hwnd) } else { 0 };
                Some(LRESULT(0))
            }
            WM_NCHITTEST if own() => {
                let hit = DefWindowProcW(hwnd, msg, wp, lp);
                if hit.0 != HTCLIENT as isize { return Some(hit) }
                let (x, y) = screen();
                let (b, open) = APP.try_with(|a| a.try_borrow().ok().map(|a| (a.bars(), a.list.is_some() || a.dim.on()))).ok().flatten()?;
                if open { return Some(hit) }
                let (e, w) = (if IsZoomed(hwnd).as_bool() { 0 } else { edge(hwnd) }, b.win.0 as i32);
                let at = if y < e { if x < 2 * e { HTTOPLEFT } else if x >= w - 2 * e { HTTOPRIGHT } else { HTTOP } }
                    else if let Some(c) = b.cap_at(x as f64, y as f64) { match c { Act::Min => HTMINBUTTON, Act::Max => HTMAXBUTTON, _ => HTCLOSE } }
                    else if (y as f64) < bars::TOP * b.scale { HTCAPTION } else { HTCLIENT };
                Some(LRESULT(at as isize))
            }
            WM_NCMOUSEMOVE => {
                let (x, y) = screen();
                let mut e = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE | TME_NONCLIENT, hwndTrack: hwnd, dwHoverTime: 0 };
                let _ = TrackMouseEvent(&mut e);
                // at the outer edge it is beside what can be drawn on
                if y >= 0 { moved(hwnd, (x as f64).max(0.0), y as f64) } else { wake(hwnd) }
                button(wp.0).map(|_| LRESULT(0))
            }
            WM_NCMOUSELEAVE => { SendMessageW(hwnd, WM_MOUSELEAVE, None, None); None }
            WM_NCLBUTTONDOWN | WM_NCLBUTTONDBLCLK => {
                let id = Id::Do(button(wp.0)?);
                APP.with_borrow_mut(|a| { a.pressed = Some(id); a.push = Some((id, crate::motion::Fade::default())); a.tip.1.turn(false, 0.0) });
                redraw(hwnd);
                Some(LRESULT(0))
            }
            WM_NCLBUTTONUP => {
                let what = button(wp.0)?;
                let same = APP.with_borrow_mut(|a| a.pressed.take()) == Some(Id::Do(what));
                redraw(hwnd);
                if same { act(hwnd, what) }
                Some(LRESULT(0))
            }
            // the upper part of the photo is still the photo: only on its name there is the window's own list
            WM_NCRBUTTONUP if wp.0 as u32 == HTCAPTION => { menu(hwnd, lp); Some(LRESULT(0)) }
            _ => None,
        }
    }
}
