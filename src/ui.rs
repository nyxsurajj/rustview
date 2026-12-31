//! The window: keys, mouse, menu, full screen, slide show.
use crate::{APP_NAME, album, anim, decode, early::Early, gpu::{self, Picture, Surface}, loader, trace, view::{self, View}, wide};
use std::{
    cell::RefCell, ffi::OsString, os::windows::ffi::OsStringExt, path::{Path, PathBuf},
    sync::{Arc, atomic::Ordering::Relaxed}, time::Instant,
};
use windows::{
    Win32::{
        Foundation::*,
        Graphics::{Dwm::{DWMWA_TRANSITIONS_FORCEDISABLED, DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute}, Gdi::*},
        System::{
            Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoTaskMemFree}, DataExchange::*, LibraryLoader::GetModuleHandleW, Memory::*, Ole::{CF_DIB, CF_HDROP},
            Power::{ES_CONTINUOUS, ES_DISPLAY_REQUIRED, SetThreadExecutionState}, Registry::*,
        },
        UI::{HiDpi::GetDpiForSystem, Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*},
    },
    core::*,
};

const WM_FILES: u32 = WM_APP + 2; // lparam = Box<(u32, Vec<PathBuf>)>
const WM_SURFACE: u32 = WM_APP + 4; // lparam = Box<Surface>
const TIMER_SLIDE: usize = 1;
const TIMER_GRAPHICS: usize = 2;
const SLIDE_MS: u32 = 5000;

#[derive(Default)]
struct App {
    files: Vec<PathBuf>,
    idx: usize,
    /// The folder is still being listed (`files` has only the picture given): steps taken meanwhile.
    listing: bool,
    steps: isize,
    scan: u32,
    back: bool, // the direction the user is going
    pic: Option<Arc<Picture>>,
    /// Whose picture `pic` or `note` is; the one before stays on screen until the next is there.
    shown: Option<PathBuf>,
    note: String,
    view: View,
    turns: u8,
    drag: Option<(f64, f64)>,
    surface: Option<Surface>,
    graphics: bool, // the surface is being made, or was
    early: Option<Early>, // on screen until the surface is there and the picture on it
    win: (u32, u32),
    title: String,
    windowed: Option<(i32, WINDOWPLACEMENT)>, // full screen: the frame and place to go back to
    slides: bool,
    asked: Option<Instant>, // when the picture that is not on screen yet was asked for
}
thread_local! { static APP: RefCell<App> = RefCell::new(App::default()) }

impl App {
    fn path(&self) -> Option<&PathBuf> { self.files.get(self.idx) }
    fn win(&self) -> (f64, f64) { (self.win.0.max(1) as f64, self.win.1.max(1) as f64) }
    /// Size of the picture as it is seen.
    fn size(&self) -> Option<(f64, f64)> {
        self.pic.as_ref().map(|p| view::turned(p.orientation, self.turns, p.full.0 as f64, p.full.1 as f64).1)
    }
}

pub fn run(arg: Option<PathBuf>) {
    match arg.as_ref().and_then(|a| a.to_str()) {
        Some("--register") => return register(),
        Some("--unregister") => return unregister(),
        _ => {}
    }
    trace::event("main");
    // the picture is on its way before there is a window
    loader::start();
    let path = arg.map(|p| std::path::absolute(&p).unwrap_or(p));
    let screen = unsafe { GetSystemMetrics(SM_CXSCREEN).max(GetSystemMetrics(SM_CYSCREEN)) } as u32;
    let folder = path.as_ref().is_some_and(|p| p.is_dir());
    if let Some(p) = path.as_ref().filter(|_| !folder) { loader::show(p, screen) }
    unsafe {
        let Ok(inst) = GetModuleHandleW(None) else { return };
        let class = wide(APP_NAME);
        let icon = |size| LoadImageW(Some(inst.into()), PCWSTR(1 as _), IMAGE_ICON, GetSystemMetrics(size), GetSystemMetrics(size), LR_SHARED).map(|h| HICON(h.0)).unwrap_or_default();
        let wc = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32, hIcon: icon(SM_CXICON), hIconSm: icon(SM_CXSMICON),
            style: CS_DBLCLKS, lpfnWndProc: Some(proc), hInstance: inst.into(), hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            hbrBackground: CreateSolidBrush(COLORREF(0x0018_1616)), lpszClassName: PCWSTR(class.as_ptr()), ..Default::default()
        };
        RegisterClassExW(&wc);
        let dpi = GetDpiForSystem() as i32;
        let (sw, sh) = (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN));
        let (w, h) = ((1280 * dpi / 96).min(sw * 9 / 10), (800 * dpi / 96).min(sh * 9 / 10));
        let Ok(hwnd) = CreateWindowExW(WINDOW_EX_STYLE(0), wc.lpszClassName, wc.lpszClassName, WS_OVERLAPPEDWINDOW, (sw - w) / 2, (sh - h) / 2, w, h, None, None, Some(inst.into()), None) else { return };
        let dark = BOOL(1);
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, (&raw const dark).cast(), 4);
        // Windows would fade the window in for a fifth of a second; later animations (minimize) stay
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_TRANSITIONS_FORCEDISABLED, (&raw const dark).cast(), 4);
        DragAcceptFiles(hwnd, true);
        match path {
            Some(p) => open(hwnd, p),
            None => APP.with_borrow_mut(|a| a.note = "Drop a picture or a folder here".into()),
        }
        loader::attach(hwnd);
        let place = saved_place();
        if let Some(p) = place { let _ = SetWindowPlacement(hwnd, &p); } else { let _ = ShowWindow(hwnd, SW_SHOWNORMAL); }
        trace::event("window");
        // starting the graphics driver holds up the window: it comes after the first picture, or soon in any case
        if folder || APP.with_borrow(|a| a.files.is_empty()) { start_graphics(hwnd) } else { SetTimer(Some(hwnd), TIMER_GRAPHICS, 250, None); }
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).0 > 0 {
            let _ = TranslateMessage(&m);
            DispatchMessageW(&m);
        }
    }
}

fn start_graphics(hwnd: HWND) {
    if APP.with_borrow_mut(|a| std::mem::replace(&mut a.graphics, true)) { return }
    unsafe { let _ = KillTimer(Some(hwnd), TIMER_GRAPHICS); }
    make_surface(hwnd);
}

/// The graphics driver needs its time: the window does not wait for it.
fn make_surface(hwnd: HWND) {
    let h = hwnd.0 as isize;
    std::thread::spawn(move || unsafe {
        let hwnd = HWND(h as _);
        let mut r = RECT::default();
        let _ = GetClientRect(hwnd, &mut r);
        let Ok(s) = Surface::new(hwnd, (r.right as u32, r.bottom as u32)) else { return };
        trace::event("surface");
        let ptr = Box::into_raw(Box::new(s));
        if PostMessageW(Some(hwnd), WM_SURFACE, WPARAM(0), LPARAM(ptr as isize)).is_err() { drop(Box::from_raw(ptr)) }
    });
}

/// A picture, or a folder: its first picture.
fn open(hwnd: HWND, path: PathBuf) {
    let folder = path.is_dir();
    let dir = if folder { Some(path.clone()) } else { path.parent().map(Into::into) };
    let scan = APP.with_borrow_mut(|a| {
        a.files = if folder { Vec::new() } else { vec![path] };
        (a.idx, a.listing, a.steps, a.back) = (0, true, 0, false);
        a.scan += 1;
        a.scan
    });
    load(hwnd);
    let h = hwnd.0 as isize;
    std::thread::spawn(move || {
        let files = dir.map(|d| album::pictures(&d)).unwrap_or_default();
        let ptr = Box::into_raw(Box::new((scan, files)));
        if unsafe { PostMessageW(Some(HWND(h as _)), WM_FILES, WPARAM(0), LPARAM(ptr as isize)) }.is_err() {
            drop(unsafe { Box::from_raw(ptr) });
        }
    });
}

fn listed(hwnd: HWND, scan: u32, mut files: Vec<PathBuf>) {
    let step = APP.with_borrow_mut(|a| {
        if a.scan != scan { return None }
        a.listing = false;
        let first = a.files.is_empty();
        if let Some(p) = a.path().cloned() {
            a.idx = album::index_of(&files, &p).unwrap_or_else(|| { files.insert(0, p); 0 });
            // the name as it was given stays: the loader knows the picture by it
            if let Some(f) = files.get_mut(a.idx) { *f = a.files[0].clone() }
        }
        a.files = files;
        if a.files.is_empty() { (a.pic, a.shown, a.note) = (None, None, "No pictures in this folder".into()) }
        Some((first, std::mem::take(&mut a.steps)))
    });
    match step {
        Some((true, _)) => load(hwnd),
        Some((false, 0)) => { title(hwnd); neighbours() }
        Some((false, n)) => go(hwnd, |i, len| i.saturating_add_signed(n).min(len - 1)),
        None => {}
    }
}

/// The picture at `idx` is wanted on screen.
fn load(hwnd: HWND) {
    anim::GEN.fetch_add(1, Relaxed);
    let (path, screen) = APP.with_borrow_mut(|a| {
        a.asked = Some(Instant::now());
        (a.path().cloned(), a.win.0.max(a.win.1).max(1000))
    });
    if let Some(p) = &path {
        loader::show(p, screen);
        arrived(hwnd);
    }
    title(hwnd);
    unsafe { let _ = InvalidateRect(Some(hwnd), None, false); }
}

/// Takes what the loader has for the current picture.
fn arrived(hwnd: HWND) {
    let Some(path) = APP.with_borrow(|a| a.path().cloned()) else { return };
    if let Some(e) = loader::take_early(&path) && APP.with_borrow_mut(|a| if a.pic.is_none() || a.surface.is_none() { a.early = Some(e); true } else { false }) {
        unsafe { let _ = InvalidateRect(Some(hwnd), None, false); }
    }
    let Some(got) = loader::get(&path) else { return };
    start_graphics(hwnd);
    let whole = APP.with_borrow_mut(|a| {
        let same = a.shown.as_ref() == Some(&path);
        match got {
            Ok(p) => {
                if same && a.pic.as_ref().is_some_and(|old| Arc::ptr_eq(old, &p) || (p.preview && !old.preview)) { return false }
                if !same {
                    (a.view, a.turns, a.drag) = (View::default(), 0, None);
                } else if let (Some(z), Some(old)) = (a.view.zoom, &a.pic) {
                    // from the preview to the picture: the same place at the same size on screen
                    a.view.zoom = Some(z * old.full.0 as f64 / p.full.0 as f64);
                }
                a.note.clear();
                a.pic = Some(p.clone());
                a.shown = Some(path.clone());
                !p.preview
            }
            Err(e) => {
                if same && a.pic.is_none() { return false }
                // a preview is better than nothing, but only the message says what is wrong
                (a.pic, a.shown) = (None, Some(path.clone()));
                a.note = format!("Cannot open this picture: {}", e.trim());
                let codec = |e: &str| ["avif", "heic", "heif", "webp"].contains(&e);
                if crate::preview::is_raw(&path) || path.extension().and_then(|e| e.to_str()).is_some_and(|e| codec(&e.to_lowercase())) {
                    a.note += "\nThis format needs a free codec from the Microsoft Store.";
                }
                true
            }
        }
    });
    title(hwnd);
    unsafe { let _ = InvalidateRect(Some(hwnd), None, false); }
    if whole {
        neighbours();
        if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("gif")) { anim::play(hwnd, path) }
    }
}

/// Two in the direction the user goes, one behind.
fn neighbours() {
    let paths = APP.with_borrow(|a| {
        if a.listing || a.shown.as_ref() != a.path() || a.pic.as_ref().is_some_and(|p| p.preview) { return None }
        Some(around(a.idx, a.files.len(), a.back, a.slides).into_iter().map(|i| a.files[i].clone()).collect())
    });
    if let Some(p) = paths { loader::ahead(p) }
}

fn around(idx: usize, len: usize, back: bool, wraps: bool) -> Vec<usize> {
    let d = if back { -1 } else { 1 };
    let mut v: Vec<usize> = [d, 2 * d, -d].iter().filter_map(|&n| {
        let i = idx as isize + n;
        if wraps && len > 0 { Some(i.rem_euclid(len as isize) as usize) } else { (0..len as isize).contains(&i).then_some(i as usize) }
    }).filter(|&i| i != idx).collect();
    let mut seen = Vec::new();
    v.retain(|i| !seen.contains(i) && { seen.push(*i); true });
    v
}

fn go(hwnd: HWND, to: impl FnOnce(usize, usize) -> usize) {
    let moved = APP.with_borrow_mut(|a| {
        if a.files.is_empty() { return false }
        let n = to(a.idx, a.files.len());
        if n == a.idx { return false }
        a.back = n < a.idx;
        a.idx = n;
        true
    });
    if moved { load(hwnd) }
}

fn step(hwnd: HWND, n: isize) {
    if APP.with_borrow_mut(|a| { if a.listing { a.steps += n } a.listing }) { return }
    go(hwnd, |i, len| i.saturating_add_signed(n).min(len - 1));
}

fn title(hwnd: HWND) {
    let new = APP.with_borrow_mut(|a| {
        let t = match a.path() {
            Some(p) => {
                let mut t = p.file_name().unwrap_or_default().to_string_lossy().into_owned();
                if !a.listing { t += &format!("  ({}/{})", a.idx + 1, a.files.len()) }
                if let (Some(s), Some(pic), true) = (a.size(), &a.pic, a.shown.as_ref() == Some(p)) && !pic.preview {
                    t += &format!("  {} × {}  {} %", s.0, s.1, (a.view.place(s, a.win()).0 * 100.0).round());
                }
                t + "  - " + APP_NAME
            }
            None => APP_NAME.into(),
        };
        (t != a.title).then(|| { a.title = t.clone(); t })
    });
    if let Some(t) = new { unsafe { let _ = SetWindowTextW(hwnd, PCWSTR(wide(t).as_ptr())); } }
}

fn paint(hwnd: HWND) {
    let mut early = false;
    let lost = APP.with_borrow_mut(|a| {
        if a.win.0 == 0 || a.win.1 == 0 { return false }
        if a.surface.is_none() || (a.pic.is_none() && a.note.is_empty()) {
            if let Some(e) = &a.early {
                e.draw(hwnd, a.win());
                trace::event("early shown");
                early = true;
                return false;
            }
            // nothing to show yet: a first empty frame would only cover what is drawn without the graphics card
            if a.surface.is_none() || (a.shown.is_none() && !a.files.is_empty()) { return false }
        }
        a.early = None;
        let place = a.pic.as_ref().zip(a.size()).map(|(p, size)| {
            let (z, x, y) = a.view.place(size, a.win());
            let (m, _) = view::turned(p.orientation, a.turns, p.full.0 as f64, p.full.1 as f64);
            // whole pixels: at 100 % each one of the picture is one of the screen
            (p.clone(), m.then(view::Mat::scale(z, z)).then(view::Mat::shift(x.round(), y.round())))
        });
        let begun = Instant::now();
        let win = a.win;
        let Some(s) = a.surface.as_mut() else { return false };
        let r = s.resize(win).and_then(|()| s.draw(place.as_ref().map(|(p, m)| (p, *m)), &a.note));
        if trace::on() && let Some((p, _)) = &place && r.is_ok() {
            trace::event(&format!("drawn in {:.1}", begun.elapsed().as_secs_f64() * 1000.0));
            if a.shown.as_ref() == a.files.get(a.idx) {
                trace::event(if p.preview { "preview shown" } else { "picture shown" });
                if !p.preview && let Some(t) = a.asked.take() { trace::event(&format!("step took {:.1}", t.elapsed().as_secs_f64() * 1000.0)) }
            }
        }
        r.is_err()
    });
    if early { start_graphics(hwnd) }
    if lost {
        // the graphics driver was reset or updated: begin again with a new device
        APP.with_borrow_mut(|a| (a.surface, a.pic, a.shown) = (None, None, None));
        gpu::forget();
        loader::reset();
        make_surface(hwnd);
        load(hwnd);
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Act { Close, Next, Prev, First, Last, Delete, Copy, Reveal, OpenWith, ActualSize, Fit, Right, Left, Closer, Farther, FullScreen, Slides }

fn key(vk: u16, ctrl: bool, shift: bool, alt: bool) -> Option<Act> {
    if alt { return (VIRTUAL_KEY(vk) == VK_RETURN).then_some(Act::FullScreen) }
    Some(match VIRTUAL_KEY(vk) {
        VK_OEM_PLUS | VK_ADD => Act::Closer, // with Ctrl or Shift too
        VK_OEM_MINUS | VK_SUBTRACT => Act::Farther,
        VK_C if ctrl => Act::Copy,
        VK_0 | VK_NUMPAD0 => Act::Fit,
        _ if ctrl => return None,
        VK_R => if shift { Act::Left } else { Act::Right },
        _ if shift => return None,
        VK_ESCAPE => Act::Close,
        VK_RIGHT | VK_DOWN | VK_SPACE | VK_NEXT => Act::Next,
        VK_LEFT | VK_UP | VK_BACK | VK_PRIOR => Act::Prev,
        VK_HOME => Act::First,
        VK_END => Act::Last,
        VK_DELETE => Act::Delete,
        VK_1 | VK_NUMPAD1 => Act::ActualSize,
        VK_F => Act::Fit,
        VK_F11 | VK_RETURN => Act::FullScreen,
        VK_F5 => Act::Slides,
        _ => return None,
    })
}

fn act(hwnd: HWND, what: Act) {
    let full = APP.with_borrow(|a| a.windowed.is_some());
    let change = |f: &dyn Fn(&mut App)| {
        APP.with_borrow_mut(|a| f(a));
        title(hwnd);
        unsafe { let _ = InvalidateRect(Some(hwnd), None, false); }
    };
    let zoom = |k: f64| change(&|a| if let Some(s) = a.size() { let w = a.win(); a.view.zoom_by((w.0 / 2.0, w.1 / 2.0), k, s, w) });
    match what {
        Act::Close if full => full_screen(hwnd),
        Act::Close => unsafe { let _ = DestroyWindow(hwnd); },
        Act::FullScreen => full_screen(hwnd),
        Act::Slides => slides(hwnd),
        Act::Next => step(hwnd, 1),
        Act::Prev => step(hwnd, -1),
        Act::First => go(hwnd, |_, _| 0),
        Act::Last => go(hwnd, |_, n| n - 1),
        Act::ActualSize => change(&|a| a.view = View { zoom: Some(1.0), off: (0.0, 0.0) }),
        Act::Fit => change(&|a| a.view = View::default()),
        Act::Right | Act::Left => change(&|a| (a.turns, a.view) = ((a.turns + if what == Act::Right { 1 } else { 3 }) % 4, View::default())),
        Act::Closer => zoom(1.25),
        Act::Farther => zoom(0.8),
        Act::Copy => copy(hwnd),
        Act::Delete => delete(hwnd),
        Act::Reveal | Act::OpenWith => if let Some(p) = APP.with_borrow(|a| a.path().cloned()) { shell(hwnd, &p, what) },
    }
}

/// The picture alone on its monitor, over the taskbar.
fn full_screen(hwnd: HWND) {
    unsafe {
        let before = APP.with_borrow_mut(|a| { a.view = View::default(); a.windowed.take() });
        if let Some((style, place)) = before {
            stop_slides(hwnd);
            SetWindowLongW(hwnd, GWL_STYLE, style);
            let _ = SetWindowPlacement(hwnd, &place);
            let _ = SetWindowPos(hwnd, None, 0, 0, 0, 0, SWP_FRAMECHANGED | SWP_NOOWNERZORDER | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER);
            return;
        }
        let mut place = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
        let mut m = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        if GetWindowPlacement(hwnd, &mut place).is_err() || !GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut m).as_bool() { return }
        let style = GetWindowLongW(hwnd, GWL_STYLE);
        APP.with_borrow_mut(|a| a.windowed = Some((style, place)));
        SetWindowLongW(hwnd, GWL_STYLE, style & !(WS_OVERLAPPEDWINDOW.0 as i32));
        let r = m.rcMonitor;
        let _ = SetWindowPos(hwnd, Some(HWND_TOP), r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_FRAMECHANGED | SWP_NOOWNERZORDER);
    }
}

fn slides(hwnd: HWND) {
    let (on, full, n) = APP.with_borrow(|a| (a.slides, a.windowed.is_some(), a.files.len()));
    if on { return full_screen(hwnd) } // leaving it ends the show
    if n < 2 { return }
    if !full { full_screen(hwnd) }
    APP.with_borrow_mut(|a| a.slides = true);
    unsafe {
        SetThreadExecutionState(ES_CONTINUOUS | ES_DISPLAY_REQUIRED); // the screen stays on
        SetTimer(Some(hwnd), TIMER_SLIDE, SLIDE_MS, None);
    }
    neighbours();
}

fn stop_slides(hwnd: HWND) {
    if APP.with_borrow_mut(|a| std::mem::take(&mut a.slides)) {
        unsafe {
            let _ = KillTimer(Some(hwnd), TIMER_SLIDE);
            SetThreadExecutionState(ES_CONTINUOUS);
        }
    }
}

fn menu(hwnd: HWND, at: LPARAM) {
    const ITEMS: &[Option<(Act, &str)>] = &[
        Some((Act::Fit, "Fit to window\tF")), Some((Act::ActualSize, "Actual size\t1")), Some((Act::Right, "Rotate right\tR")), Some((Act::Left, "Rotate left\tShift+R")), None,
        Some((Act::FullScreen, "Full screen\tF11")), Some((Act::Slides, "Slide show\tF5")), None,
        Some((Act::Copy, "Copy\tCtrl+C")), Some((Act::Reveal, "Show in Explorer")), Some((Act::OpenWith, "Open with…")), None,
        Some((Act::Delete, "Move to Recycle Bin\tDel")),
    ];
    if APP.with_borrow(|a| a.path().is_none()) { return }
    let chosen = unsafe {
        let Ok(m) = CreatePopupMenu() else { return };
        for (i, item) in ITEMS.iter().enumerate() {
            let _ = match item {
                Some((_, text)) => AppendMenuW(m, MF_STRING, i + 1, PCWSTR(wide(text).as_ptr())),
                None => AppendMenuW(m, MF_SEPARATOR, 0, None),
            };
        }
        let (mut x, mut y) = xy(at);
        if at.0 == -1 { // from the keyboard
            let mut p = POINT { x: 40, y: 40 };
            let _ = ClientToScreen(hwnd, &mut p);
            (x, y) = (p.x, p.y);
        }
        let n = TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON, x, y, None, hwnd, None).0 as usize;
        let _ = DestroyMenu(m);
        n
    };
    if let Some(Some((what, _))) = chosen.checked_sub(1).and_then(|i| ITEMS.get(i)) { act(hwnd, *what) }
}

fn com() {
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
}

fn shell(hwnd: HWND, path: &Path, what: Act) {
    com();
    let p = wide(path);
    unsafe {
        if what == Act::OpenWith {
            let info = OPENASINFO { pcszFile: PCWSTR(p.as_ptr()), pcszClass: PCWSTR::null(), oaifInFlags: OAIF_EXEC | OAIF_HIDE_REGISTRATION };
            let _ = SHOpenWithDialog(Some(hwnd), &info);
            return;
        }
        let mut id = std::ptr::null_mut();
        if SHParseDisplayName(PCWSTR(p.as_ptr()), None, &mut id, 0, None).is_ok() {
            let _ = SHOpenFolderAndSelectItems(id, None, 0);
            CoTaskMemFree(Some(id.cast()));
        }
    }
}

fn delete(hwnd: HWND) {
    let Some(path) = APP.with_borrow(|a| a.path().cloned()) else { return };
    com();
    let mut from = wide(&path);
    from.push(0);
    let mut op = SHFILEOPSTRUCTW {
        hwnd, wFunc: FO_DELETE, pFrom: PCWSTR(from.as_ptr()),
        // Windows asks only when the file would be gone for good (no Recycle Bin on that drive)
        fFlags: (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_WANTNUKEWARNING).0 as u16, ..Default::default()
    };
    let r = unsafe { SHFileOperationW(&mut op) };
    if r != 0 || op.fAnyOperationsAborted.as_bool() || path.exists() { return }
    APP.with_borrow_mut(|a| {
        if let Some(i) = album::index_of(&a.files, &path) {
            a.files.remove(i);
            a.idx = a.idx.min(a.files.len().saturating_sub(1));
        }
        if a.files.is_empty() { (a.pic, a.shown, a.note) = (None, None, "No pictures left in this folder".into()) }
    });
    load(hwnd);
}

/// The picture (as it is turned on screen) and its file, for whoever pastes.
fn copy(hwnd: HWND) {
    let Some((path, turns)) = APP.with_borrow(|a| a.path().map(|p| (p.clone(), a.turns))) else { return };
    com();
    unsafe {
        let old = SetCursor(LoadCursorW(None, IDC_WAIT).ok());
        let dib = decode::whole(&path, decode::MAX_PIXELS).ok().map(|i| dib(&i, turns));
        SetCursor(Some(old));
        let mut files = [&20u32.to_le_bytes()[..], &[0; 12], &1u32.to_le_bytes()].concat(); // DROPFILES, wide names
        files.extend(wide(&path).iter().chain(&[0]).flat_map(|c| c.to_le_bytes()));
        if OpenClipboard(Some(hwnd)).is_err() { return }
        let _ = EmptyClipboard();
        for (kind, data) in [(CF_HDROP, Some(files)), (CF_DIB, dib)] {
            let Some(data) = data else { continue };
            let Ok(mem) = GlobalAlloc(GMEM_MOVEABLE, data.len()) else { continue };
            let to = GlobalLock(mem);
            if to.is_null() { let _ = GlobalFree(Some(mem)); continue }
            std::ptr::copy_nonoverlapping(data.as_ptr(), to.cast(), data.len());
            let _ = GlobalUnlock(mem);
            if SetClipboardData(kind.0 as u32, Some(HANDLE(mem.0))).is_err() { let _ = GlobalFree(Some(mem)); }
        }
        let _ = CloseClipboard();
    }
}

/// A bottom-up 32-bit bitmap for the clipboard, over white.
fn dib(i: &decode::Img, turns: u8) -> Vec<u8> {
    let (m, (w, h)) = view::turned(i.orientation, turns, i.w as f64, i.h as f64);
    let (w, h) = (w as usize, h as usize);
    let mut out = vec![0u8; 40 + w * h * 4];
    for (at, v) in [(0, 40u32), (4, w as u32), (8, h as u32), (12, 1 | 32 << 16), (20, (w * h * 4) as u32)] { out[at..at + 4].copy_from_slice(&v.to_le_bytes()) }
    let px = &mut out[40..];
    for (y, row) in i.bgra.chunks_exact(i.w as usize * 4).enumerate() {
        for (x, p) in row.as_chunks::<4>().0.iter().enumerate() {
            let (u, v) = m.at(x as f64 + 0.5, y as f64 + 0.5);
            let at = ((h - 1 - v as usize) * w + u as usize) * 4;
            let white = 255 - p[3];
            px[at..at + 4].copy_from_slice(&[p[0].saturating_add(white), p[1].saturating_add(white), p[2].saturating_add(white), 255]);
        }
    }
    out
}

fn place_file() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join(APP_NAME).join("window.txt"))
}

fn saved_place() -> Option<WINDOWPLACEMENT> {
    let v: Vec<i32> = std::fs::read_to_string(place_file()?).ok()?.split_whitespace().filter_map(|n| n.parse().ok()).collect();
    let &[left, top, right, bottom, max] = v.as_slice() else { return None };
    if right - left < 100 || bottom - top < 100 { return None }
    let show = if max == 1 { SW_SHOWMAXIMIZED } else { SW_SHOWNORMAL };
    let r = RECT { left, top, right, bottom };
    // a monitor that is gone: the usual place
    if unsafe { MonitorFromRect(&r, MONITOR_DEFAULTTONULL) }.is_invalid() { return None }
    Some(WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, showCmd: show.0 as u32, rcNormalPosition: r, ..Default::default() })
}

fn save_place(hwnd: HWND) {
    let mut p = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
    if let Some((_, before)) = APP.with_borrow(|a| a.windowed) { p = before } else if unsafe { GetWindowPlacement(hwnd, &mut p) }.is_err() { return }
    let Some(file) = place_file() else { return };
    let r = p.rcNormalPosition;
    let _ = file.parent().map(std::fs::create_dir_all);
    let _ = std::fs::write(file, format!("{} {} {} {} {}", r.left, r.top, r.right, r.bottom, i32::from(p.showCmd == SW_SHOWMAXIMIZED.0 as u32)));
}

fn registry_key() -> String {
    format!("Software\\Classes\\Applications\\{APP_NAME}.exe")
}

/// Adds the program to "Open with" for this user. It does not become the default.
fn register() {
    let Ok(exe) = std::env::current_exe() else { return };
    let set = |key: &str, name: &str, value: &str| unsafe {
        let v = wide(value);
        let _ = RegSetKeyValueW(HKEY_CURRENT_USER, PCWSTR(wide(key).as_ptr()), PCWSTR(wide(name).as_ptr()), REG_SZ.0, Some(v.as_ptr().cast()), v.len() as u32 * 2);
    };
    let key = registry_key();
    set(&key, "FriendlyAppName", APP_NAME);
    set(&format!("{key}\\shell\\open\\command"), "", &format!("\"{}\" \"%1\"", exe.display()));
    for e in album::EXTS { set(&format!("{key}\\SupportedTypes"), &format!(".{e}"), "") }
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) };
}

fn unregister() {
    unsafe {
        let _ = RegDeleteTreeW(HKEY_CURRENT_USER, PCWSTR(wide(registry_key()).as_ptr()));
        SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None);
    }
}

fn xy(lp: LPARAM) -> (i32, i32) {
    ((lp.0 & 0xFFFF) as i16 as i32, (lp.0 >> 16 & 0xFFFF) as i16 as i32)
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let redraw = || unsafe { let _ = InvalidateRect(Some(hwnd), None, false); };
    let point = || { let (x, y) = xy(lp); (x as f64, y as f64) };
    unsafe {
        match msg {
            WM_PAINT => {
                let _ = ValidateRect(Some(hwnd), None);
                paint(hwnd);
            }
            WM_ERASEBKGND => return if APP.with_borrow(|a| a.surface.is_some()) { LRESULT(1) } else { DefWindowProcW(hwnd, msg, wp, lp) },
            WM_SIZE => {
                let (w, h) = xy(lp);
                let first = APP.with_borrow_mut(|a| { a.win = (w as u32, h as u32); a.surface.is_none() });
                title(hwnd); // a fitted picture changes its zoom with the window
                if first { redraw() } else { paint(hwnd) }
            }
            WM_DPICHANGED => {
                let r = &*(lp.0 as *const RECT);
                let _ = SetWindowPos(hwnd, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
            }
            loader::WM_LOADED => arrived(hwnd),
            WM_SURFACE => {
                let s = *Box::from_raw(lp.0 as *mut Surface);
                APP.with_borrow_mut(|a| a.surface = Some(s));
                let off = BOOL(0);
                let _ = DwmSetWindowAttribute(hwnd, DWMWA_TRANSITIONS_FORCEDISABLED, (&raw const off).cast(), 4);
                redraw();
            }
            WM_FILES => {
                let (scan, files) = *Box::from_raw(lp.0 as *mut (u32, Vec<PathBuf>));
                listed(hwnd, scan, files);
            }
            anim::WM_FRAME => {
                let (g, p) = *Box::from_raw(lp.0 as *mut anim::Frame);
                anim::SENT.store(false, Relaxed);
                if g == anim::GEN.load(Relaxed) {
                    APP.with_borrow_mut(|a| a.pic = Some(Arc::new(p)));
                    redraw();
                }
            }
            WM_TIMER if wp.0 == TIMER_GRAPHICS => start_graphics(hwnd),
            WM_TIMER if wp.0 == TIMER_SLIDE => {
                if APP.with_borrow(|a| a.drag.is_none() && a.shown.as_ref() == a.path()) { go(hwnd, |i, n| (i + 1) % n) }
            }
            WM_KEYDOWN | WM_SYSKEYDOWN => {
                let down = |k: VIRTUAL_KEY| GetKeyState(k.0 as i32) < 0;
                let Some(what) = key(wp.0 as u16, down(VK_CONTROL), down(VK_SHIFT), down(VK_MENU)) else { return DefWindowProcW(hwnd, msg, wp, lp) };
                if APP.with_borrow(|a| a.slides) { SetTimer(Some(hwnd), TIMER_SLIDE, SLIDE_MS, None); }
                let repeated = lp.0 & 1 << 30 != 0;
                let ok = match what {
                    // a held key goes on when the picture is on screen: every one is seen, as fast as they come
                    Act::Next | Act::Prev => !repeated || APP.with_borrow(|a| a.shown.as_ref() == a.path() && a.asked.is_none_or(|t| t.elapsed().as_millis() > 0)),
                    Act::Closer | Act::Farther => true,
                    _ => !repeated,
                };
                if ok { act(hwnd, what) }
            }
            WM_MOUSEWHEEL => {
                let (x, y) = xy(lp);
                let mut p = POINT { x, y };
                let _ = ScreenToClient(hwnd, &mut p);
                let k = 1.2_f64.powf((wp.0 >> 16) as i16 as f64 / 120.0);
                APP.with_borrow_mut(|a| if let Some(s) = a.size() { let w = a.win(); a.view.zoom_by((p.x as f64, p.y as f64), k, s, w) });
                title(hwnd);
                redraw();
            }
            WM_LBUTTONDOWN => {
                SetCapture(hwnd);
                APP.with_borrow_mut(|a| a.drag = Some(point()));
            }
            WM_MOUSEMOVE => {
                let (x, y) = point();
                let moved = APP.with_borrow_mut(|a| {
                    let (Some((px, py)), Some(s)) = (a.drag, a.size()) else { return false };
                    a.drag = Some((x, y));
                    let w = a.win();
                    a.view.pan((x - px, y - py), s, w);
                    (x, y) != (px, py)
                });
                if moved { redraw() }
            }
            WM_LBUTTONUP => {
                APP.with_borrow_mut(|a| a.drag = None);
                let _ = ReleaseCapture();
            }
            WM_CAPTURECHANGED => APP.with_borrow_mut(|a| a.drag = None),
            WM_LBUTTONDBLCLK => {
                APP.with_borrow_mut(|a| if let Some(s) = a.size() {
                    let w = a.win();
                    if a.view.zoom.is_some() { a.view = View::default() } else { a.view.zoom_to(point(), 1.0, s, w) }
                });
                title(hwnd);
                redraw();
            }
            WM_XBUTTONUP => { step(hwnd, if wp.0 >> 16 == 1 { -1 } else { 1 }); return LRESULT(1) }
            WM_CONTEXTMENU => menu(hwnd, lp),
            WM_DROPFILES => {
                let d = HDROP(wp.0 as _);
                let mut buf = vec![0u16; DragQueryFileW(d, 0, None) as usize + 1];
                let n = DragQueryFileW(d, 0, Some(&mut buf)) as usize;
                DragFinish(d);
                if n > 0 { open(hwnd, OsString::from_wide(&buf[..n]).into()) }
            }
            WM_DESTROY => {
                stop_slides(hwnd);
                save_place(hwnd);
                PostQuitMessage(0);
            }
            _ => return DefWindowProcW(hwnd, msg, wp, lp),
        }
    }
    LRESULT(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn neighbours_follow_the_direction() {
        assert_eq!(around(5, 10, false, false), [6, 7, 4]);
        assert_eq!(around(5, 10, true, false), [4, 3, 6]);
        assert_eq!(around(9, 10, false, false), [8]);
        assert_eq!(around(9, 10, false, true), [0, 1, 8]);
        assert_eq!(around(0, 2, false, true), [1]);
        assert!(around(0, 1, false, true).is_empty() && around(0, 0, false, true).is_empty());
    }

    #[test]
    fn keys() {
        let k = |v: VIRTUAL_KEY| key(v.0, false, false, false);
        assert_eq!((k(VK_SPACE), k(VK_PRIOR), k(VK_R), k(VK_C)), (Some(Act::Next), Some(Act::Prev), Some(Act::Right), None));
        assert_eq!((key(VK_C.0, true, false, false), key(VK_R.0, false, true, false), key(VK_F4.0, false, false, true)), (Some(Act::Copy), Some(Act::Left), None));
        assert_eq!(key(VK_DELETE.0, false, true, false), None, "Shift+Del means for good elsewhere");
    }

    #[test]
    fn the_clipboard_gets_it_upright_and_bottom_up() {
        // stored 2 x 1, orientation 6: upright it is 1 x 2 with the first pixel on top
        let i = decode::Img { w: 2, h: 1, bgra: vec![1, 1, 1, 255, 0, 0, 0, 0], orientation: 6 };
        let d = dib(&i, 0);
        assert_eq!((d[4], d[8]), (1, 2));
        assert_eq!(d[40..], [255, 255, 255, 255, 1, 1, 1, 255]);
    }
}
