//! The window: keys, mouse, menu, full screen, slide show.
use crate::{
    APP_NAME, ai, album, anim, bars::{self, Act, Id, Input, Item, R}, decode, early::Early, edit::{self, Edit}, gpu::{self, Align, Painter, Picture, Scene, Surface},
    loader, thumbs, tools, trace, video::{self, Player}, view::{self, View}, wide,
};
use std::{
    cell::RefCell, ffi::OsString, os::windows::ffi::OsStringExt, path::{Path, PathBuf},
    sync::{Arc, atomic::Ordering::Relaxed}, time::Instant,
};
use windows::{
    Win32::{
        Foundation::*,
        Graphics::{Dwm::{DWMWA_TRANSITIONS_FORCEDISABLED, DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute}, Gdi::*},
        System::{
            Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoTaskMemFree}, DataExchange::*, LibraryLoader::GetModuleHandleW, Memory::*, Ole::{CF_DIB, CF_HDROP, CF_UNICODETEXT},
            Power::{ES_CONTINUOUS, ES_DISPLAY_REQUIRED, SetThreadExecutionState}, Registry::*,
        },
        UI::{HiDpi::{GetDpiForSystem, GetDpiForWindow}, Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*},
    },
    core::*,
};

const WM_FILES: u32 = WM_APP + 2; // lparam = Box<(u32, Vec<PathBuf>)>
const WM_SURFACE: u32 = WM_APP + 4; // lparam = Box<Surface>
const WM_RUN: u32 = WM_APP + 5; // lparam = Box<Later>
const WM_MOUSELEAVE: u32 = 0x02A3;
const TIMER_SLIDE: usize = 1;
const TIMER_GRAPHICS: usize = 2;
const TIMER_TOAST: usize = 3;
const TIMER_TIP: usize = 4;
const TIMER_IDLE: usize = 5;
const TIMER_FRAME: usize = 6;
const TIMER_OPENING: usize = 7;
const TIMER_FIRST: usize = 8;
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
    scale: f64, // 1 at 96 dots per inch
    strip: bool,
    info: bool,
    facts: Option<(PathBuf, Vec<(&'static str, String)>)>,
    kind: (String, String), // of the current file: "JPG", "2.7 MB"
    edit: Option<Edit>,
    /// What is edited, when it is not the file itself: what the AI made of it.
    base: Option<Arc<decode::Img>>,
    busy: String, // what is being worked on, and how far it is
    lines: Option<Vec<tools::Line>>, // text found in the picture
    toast: String,
    video: Option<Player>,
    /// Goes up with every file that is shown: a player that opens too late for its video is told by it.
    turn: u32,
    volume: f64,
    muted: bool,
    looped: bool,
    pulled: Option<f64>, // where the slider of the video is held, 0 to 1
    float: bool,         // in full screen: the video's bar is shown for a moment
    awake: bool,         // the screen is kept on
    menu: Option<Menu>,
    resize: Option<Resize>,
    hover: Option<Id>,
    pressed: Option<Id>,
    tip: bool,
    mouse: (f64, f64),
    asked: Option<Instant>, // when the picture that is not on screen yet was asked for
}
/// The menu of the right mouse button while it is open.
struct Menu {
    at: (f64, f64),
    sel: Option<usize>,
    sub: Option<(bars::Does, Vec<String>, Option<usize>)>,
    programs: Vec<(String, IAssocHandler)>,
}

/// The question for a new size while it is open.
struct Resize { text: [String; 2], full: (f64, f64), linked: bool, field: usize, fresh: bool, sel: Option<bars::Ask> }

impl Resize {
    fn size(&self) -> Option<(u32, u32)> {
        let n = |i: usize| self.text[i].parse::<u32>().ok().filter(|n| *n > 0);
        n(0).zip(n(1)).filter(|(w, h)| *w as u64 * *h as u64 <= decode::MAX_PIXELS)
    }
    /// The other side follows the one that was changed.
    fn follow(&mut self) {
        let (from, ratio) = (self.field, if self.field == 0 { self.full.1 / self.full.0 } else { self.full.0 / self.full.1 });
        if self.linked { self.text[1 - from] = self.text[from].parse::<f64>().map_or(String::new(), |n| format!("{:.0}", (n * ratio).max(1.0))) }
    }
    fn percent(&mut self, p: u32) {
        let n = |v: f64| format!("{:.0}", (v * p as f64 / 100.0).max(1.0));
        (self.text, self.fresh) = ([n(self.full.0), n(self.full.1)], true);
    }
}

thread_local! { static APP: RefCell<App> = RefCell::new(App::default()) }

impl App {
    fn path(&self) -> Option<&PathBuf> { self.files.get(self.idx) }
    fn bars(&self) -> Input {
        Input {
            win: (self.win.0.max(1) as f64, self.win.1.max(1) as f64), scale: if self.scale > 0.0 { self.scale } else { 1.0 }, hidden: self.windowed.is_some() || self.files.is_empty(),
            edit: self.edit.is_some(), strip: self.strip, info: self.info, idx: self.idx, count: self.files.len(), full: self.windowed.is_some(),
            video: self.path().is_some_and(|p| video::is_video(p)), float: self.float,
        }
    }
    /// The space for the picture.
    fn win(&self) -> (f64, f64) { let a = self.bars().area(); (a.w, a.h) }
    fn turns(&self) -> u8 { self.edit.map_or(self.turns, |e| e.turns) }
    /// Size of the picture as it is seen.
    fn size(&self) -> Option<(f64, f64)> {
        self.pic.as_ref().map(|p| view::turned(p.orientation, self.turns(), p.full.0 as f64, p.full.1 as f64).1)
    }
    /// Its zoom, and where it is in the window.
    fn place(&self) -> Option<(f64, R)> {
        let (size, a) = (self.size()?, self.bars().area());
        let (z, x, y) = self.view.place(size, (a.w, a.h));
        Some((z, R::new((a.x + x).round(), (a.y + y).round(), size.0 * z, size.1 * z)))
    }
    fn under(&self, x: f64, y: f64) -> Option<Id> { self.bars().items().into_iter().find(|i| i.r.has(x, y)).map(|i| i.id) }
    fn on_picture(&self, x: f64, y: f64) -> bool { self.bars().area().has(x, y) }
}

type Later = Box<dyn FnOnce(HWND) + Send>;

/// Does `job` on a thread of its own and `then` in the window.
fn work<T: Send + 'static>(hwnd: HWND, job: impl FnOnce() -> T + Send + 'static, then: impl FnOnce(HWND, T) + Send + 'static) {
    let h = hwnd.0 as isize;
    std::thread::spawn(move || {
        decode::com_init();
        let f: Later = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(job)) {
            Ok(done) => Box::new(move |hwnd| then(hwnd, done)),
            Err(_) => Box::new(|hwnd| { APP.with_borrow_mut(|a| a.busy.clear()); toast(hwnd, "That did not work") }),
        };
        let ptr = Box::into_raw(Box::new(f));
        if unsafe { PostMessageW(Some(HWND(h as _)), WM_RUN, WPARAM(0), LPARAM(ptr as isize)) }.is_err() { drop(unsafe { Box::from_raw(ptr) }) }
    });
}

fn redraw(hwnd: HWND) { unsafe { let _ = InvalidateRect(Some(hwnd), None, false); } }

/// A few words over the picture, for a moment.
fn toast(hwnd: HWND, s: impl Into<String>) {
    APP.with_borrow_mut(|a| a.toast = s.into());
    unsafe { SetTimer(Some(hwnd), TIMER_TOAST, 3500, None); }
    redraw(hwnd);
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
    let moving = path.as_ref().is_some_and(|p| video::is_video(p));
    if let Some(p) = path.as_ref().filter(|_| !folder && !moving) { loader::show(p, screen) }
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
        let shown = place_file().and_then(|f| std::fs::read_to_string(f.with_file_name("bars.txt")).ok()).unwrap_or_default();
        APP.with_borrow_mut(|a| {
            (a.scale, a.strip, a.info) = (dpi as f64 / 96.0, shown.contains("strip"), shown.contains("info"));
            (a.muted, a.looped) = (shown.contains("muted"), shown.contains("loop"));
            a.volume = shown.split_whitespace().find_map(|w| w.strip_prefix("volume=")?.parse().ok()).unwrap_or(1.0f64).clamp(0.0, 1.0);
        });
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
        APP.with_borrow_mut(|a| a.scale = GetDpiForWindow(hwnd) as f64 / 96.0);
        let place = saved_place();
        if let Some(p) = place { let _ = SetWindowPlacement(hwnd, &p); } else { let _ = ShowWindow(hwnd, SW_SHOWNORMAL); }
        trace::event("window");
        // starting the graphics driver holds up the window: it comes after the first picture, or soon in any case
        if folder || moving || APP.with_borrow(|a| a.files.is_empty()) { start_graphics(hwnd) } else { SetTimer(Some(hwnd), TIMER_GRAPHICS, 250, None); }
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
        (a.idx, a.listing, a.steps, a.back, a.edit, a.base) = (0, true, 0, false, None, None);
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
        a.kind = a.path().map(|p| tools::kind_and_size(p)).unwrap_or_default();
        (a.path().cloned(), a.win.0.max(a.win.1).max(1000))
    });
    ai::JOB.fetch_add(1, Relaxed);
    let (before, turn) = APP.with_borrow_mut(|a| { a.turn += 1; a.pulled = None; a.busy.clear(); (a.video.take(), a.turn) });
    if let Some(v) = before { std::thread::spawn(move || drop(v)); } // it takes a moment to stop
    match &path {
        Some(p) if video::is_video(p) => { loader::rest(); play(hwnd, p, turn) }
        Some(p) => { loader::show(p, screen); arrived(hwnd) }
        None => {}
    }
    title(hwnd);
    unsafe { let _ = InvalidateRect(Some(hwnd), None, false); }
}

fn play(hwnd: HWND, path: &Path, turn: u32) {
    let (volume, muted, looped) = APP.with_borrow(|a| (a.volume, a.muted, a.looped && !a.slides));
    let (path, h) = (path.to_path_buf(), hwnd.0 as isize);
    // the first video of its kind can take seconds: Windows loads the codec
    unsafe { SetTimer(Some(hwnd), TIMER_OPENING, 900, None); }
    work(hwnd, move || Player::open(h, turn, &path, volume, muted, looped), move |hwnd, v| {
        if APP.with_borrow(|a| a.turn != turn) { std::thread::spawn(move || drop(v)); return }
        match v {
            Ok(v) => { APP.with_borrow_mut(|a| a.video = Some(v)); played(hwnd, turn, 0) }
            Err(e) => unplayable(hwnd, e.message()),
        }
    });
}

fn unplayable(hwnd: HWND, why: String) {
    APP.with_borrow_mut(|a| {
        (a.pic, a.shown, a.asked) = (None, a.path().cloned(), None);
        a.note = format!("Cannot play this video. {}", why.trim());
    });
    title(hwnd);
    redraw(hwnd);
    neighbours();
}

/// Something happened in the player: `event` says what, 0 only that it is there.
fn played(hwnd: HWND, turn: u32, event: u32) {
    use windows::Win32::Media::MediaFoundation::{MF_MEDIA_ENGINE_EVENT_ENDED as ENDED, MF_MEDIA_ENGINE_EVENT_ERROR as ERROR};
    let Some((shown, error)) = APP.with_borrow(|a| {
        let v = a.video.as_ref().filter(|v| v.number == turn && a.turn == turn)?;
        Some((a.shown.as_ref() == a.path() && a.pic.is_some(), (event == ERROR.0 as u32 || v.failed()).then(|| v.error())))
    }) else { return };
    if let Some(e) = error {
        APP.with_borrow_mut(|a| a.video = None);
        return unplayable(hwnd, e);
    }
    if !shown {
        // the video before, or the picture, stays until the first frame is there
        let first = APP.with_borrow_mut(|a| {
            let Some(p) = a.video.as_mut().and_then(|v| v.frame()) else { return false };
            (a.view, a.turns, a.drag, a.edit, a.base, a.lines) = (View::default(), 0, None, None, None, None);
            a.note.clear();
            (a.pic, a.shown, a.early) = (Some(p), a.path().cloned(), None);
            true
        });
        if first {
            if APP.with_borrow_mut(|a| { let was = a.toast.starts_with("Opening"); if was { a.toast.clear() } was }) { redraw(hwnd) }
            title(hwnd);
            facts(hwnd);
            neighbours();
        } else {
            // it comes without a word
            unsafe { SetTimer(Some(hwnd), TIMER_FIRST, 10, None); }
        }
    }
    if event == ENDED.0 as u32 && APP.with_borrow(|a| a.slides) { return go(hwnd, |i, n| (i + 1) % n) }
    redraw(hwnd);
}

/// For the video on screen. Before its first frame is there it takes no orders: held then, it would never appear.
fn on_video(f: impl FnOnce(&mut Player)) {
    APP.with_borrow_mut(|a| if a.shown.as_ref() == a.files.get(a.idx) && let Some(v) = &mut a.video { f(v) })
}

/// What was chosen for the bars and the sound is there again the next time.
fn remember() {
    let on = APP.with_borrow(|a| {
        let word = |on: bool, w: &'static str| if on { w } else { "" };
        format!("{} {} {} {} volume={:.2}", word(a.strip, "strip"), word(a.info, "info"), word(a.muted, "muted"), word(a.looped, "loop"), a.volume)
    });
    if let Some(f) = place_file() { let _ = f.parent().map(std::fs::create_dir_all); let _ = std::fs::write(f.with_file_name("bars.txt"), on); }
}

/// Louder, quieter, silent.
fn sound(hwnd: HWND, volume: f64, muted: bool) {
    APP.with_borrow_mut(|a| {
        (a.volume, a.muted) = (volume.clamp(0.0, 1.0), muted);
        if let Some(v) = &a.video { v.sound(a.volume, a.muted) }
    });
    redraw(hwnd);
}

/// The screen stays on while something moves on it.
fn stay_awake(on: bool) {
    if APP.with_borrow_mut(|a| std::mem::replace(&mut a.awake, on)) != on {
        unsafe { SetThreadExecutionState(if on { ES_CONTINUOUS | ES_DISPLAY_REQUIRED } else { ES_CONTINUOUS }) };
    }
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
        if same && a.base.is_some() { return false } // something made of it is on screen
        match got {
            Ok(p) => {
                if same && a.pic.as_ref().is_some_and(|old| Arc::ptr_eq(old, &p) || (p.preview && !old.preview)) { return false }
                if !same {
                    (a.view, a.turns, a.drag, a.edit, a.base, a.lines) = (View::default(), 0, None, None, None, None);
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
                let codec = |e: &str| ["heic", "heif", "webp"].contains(&e);
                if crate::preview::is_raw(&path) || path.extension().and_then(|e| e.to_str()).is_some_and(|e| codec(&e.to_lowercase())) {
                    a.note += "\nThis format needs a free codec from the Microsoft Store.";
                }
                true
            }
        }
    });
    title(hwnd);
    unsafe { let _ = InvalidateRect(Some(hwnd), None, false); }
    facts(hwnd);
    if whole {
        neighbours();
        if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("gif")) { anim::play(hwnd, path) }
    }
}

/// The details shown at the side, read when they are seen.
fn facts(hwnd: HWND) {
    let Some(p) = APP.with_borrow(|a| a.path().filter(|p| a.info && a.facts.as_ref().is_none_or(|f| f.0 != **p)).cloned()) else { return };
    work(hwnd, move || { let f = tools::details(&p); (p, f) }, |hwnd, f| {
        if APP.with_borrow_mut(|a| { let now = a.path() == Some(&f.0); if now { a.facts = Some(f) } now }) { redraw(hwnd) }
    });
}

/// Two in the direction the user goes, one behind.
fn neighbours() {
    let paths = APP.with_borrow(|a| {
        if a.listing || a.shown.as_ref() != a.path() || a.pic.as_ref().is_some_and(|p| p.preview) { return None }
        Some(around(a.idx, a.files.len(), a.back, a.slides).into_iter().map(|i| a.files[i].clone()).filter(|p| !video::is_video(p)).collect())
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
        if a.files.is_empty() || a.edit.is_some() { return false }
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
    let begun = Instant::now();
    let (mut early, mut again) = (false, false);
    let lost = APP.with_borrow_mut(|a| {
        if a.win.0 == 0 || a.win.1 == 0 { return false }
        if a.surface.is_none() || (a.pic.is_none() && a.note.is_empty()) {
            if let Some(e) = &a.early {
                let b = a.bars();
                e.draw(hwnd, b.area(), b.win);
                trace::event("early shown");
                early = true;
                return false;
            }
            // nothing to show yet: a first empty frame would only cover what is drawn without the graphics card
            if a.surface.is_none() || (a.shown.is_none() && !a.files.is_empty()) { return false }
        }
        a.early = None;
        if a.shown.as_ref() == a.files.get(a.idx) && let Some(v) = &mut a.video {
            if let Some(p) = v.frame() { a.pic = Some(p) }
            again = v.moving();
        }
        let Some(mut s) = a.surface.take() else { return false };
        let b = a.bars();
        if b.strip().h > 0.0 {
            let mut v: Vec<usize> = b.items().iter().filter_map(|i| if let Id::Thumb(n) = i.id { Some(n) } else { None }).collect();
            v.sort_by_key(|n| n.abs_diff(a.idx));
            thumbs::want(v.into_iter().map(|n| a.files[n].clone()).collect());
        }
        let place = a.pic.as_ref().zip(a.place()).map(|(p, (z, at))| {
            let (m, _) = view::placed(p.orientation, a.turns(), a.edit.is_some_and(|e| e.flip), p.full.0 as f64, p.full.1 as f64);
            // whole pixels: at 100 % each one of the picture is one of the screen
            (p.clone(), m.then(view::Mat::scale(z, z)).then(view::Mat::shift(at.x, at.y)))
        });
        let app = &*a;
        let r = s.resize(a.win).and_then(|()| s.draw(Scene {
            pic: place.as_ref().map(|(p, m)| (p, *m)), area: b.area(), colours: a.edit.and_then(|e| edit::matrix(e.adjust)), check: a.base.as_ref().and(a.place()).map(|p| p.1), over: &|p| draw_over(p, app, &b),
        }));
        a.surface = Some(s);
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
    if APP.with_borrow(|a| a.video.is_some() || a.awake) { stay_awake(again || APP.with_borrow(|a| a.slides)) }
    if again && !lost {
        // the next frame is asked for right after this one, and Windows sends timers only when nothing is to be drawn: they get their turn here
        let mut m = MSG::default();
        while unsafe { PeekMessageW(&mut m, Some(hwnd), WM_TIMER, WM_TIMER, PM_REMOVE) }.as_bool() { unsafe { DispatchMessageW(&m); } }
        // showing it waited for the screen; when it did not (the window is covered), this is waited for instead
        if begun.elapsed().as_millis() < 3 { unsafe { SetTimer(Some(hwnd), TIMER_FRAME, 10, None); } } else { redraw(hwnd) }
    }
    if lost {
        // the graphics driver was reset or updated: begin again with a new device
        APP.with_borrow_mut(|a| (a.surface, a.pic, a.shown, a.video) = (None, None, None, None));
        gpu::forget();
        loader::reset();
        thumbs::forget(None);
        make_surface(hwnd);
        load(hwnd);
    }
}

const BAR: u32 = 0xFF20_2020;
const TEXT: u32 = 0xFFF0_F0F0;
const DIM: u32 = 0xFFA8_A8A8;
const ACCENT: u32 = 0xFFE8_622F;

/// Everything but the picture.
fn draw_over(p: &Painter, a: &App, b: &Input) {
    let s = b.scale;
    let area = b.area();
    if a.pic.is_none() { p.text(&a.note, R::new(area.x + 20.0 * s, area.y, area.w - 40.0 * s, area.h), 15.0 * s, Align::Centre, DIM) }
    if let Some((_, pic)) = a.place() {
        if let Some(e) = &a.edit && (e.cropping || e.crop != [0.0, 0.0, 1.0, 1.0]) { p.clip(area, || crop(p, e, pic, s)) }
        if let Some(lines) = a.lines.as_ref().filter(|l| !l.is_empty()) {
            p.clip(area, || for l in lines {
                let r = line_on(pic, l).inset(-2.0 * s);
                p.fill(r, 3.0 * s, if r.has(a.mouse.0, a.mouse.1) { 0x80E8_622F } else { 0x40E8_622F });
                p.frame(r, 3.0 * s, s, 0xC0E8_622F);
            });
        }
    }
    let words = if a.toast.is_empty() { &a.busy } else { &a.toast };
    if !words.is_empty() {
        let (w, _) = p.measure(words, 14.0 * s, Align::Centre, area.w - 80.0 * s);
        let r = R::new(area.x + (area.w - w) / 2.0 - 18.0 * s, area.y + area.h - 60.0 * s, w + 36.0 * s, 40.0 * s);
        p.fill(r, 8.0 * s, 0xE628_2828);
        p.frame(r, 8.0 * s, s, 0x30FF_FFFF);
        p.text(words, r, 14.0 * s, Align::Centre, TEXT);
    }
    if b.hidden {
        let r = b.bottom();
        if r.h > 0.0 { p.fill(r, 0.0, 0xD020_2020) }
        for i in &b.items() { item(p, a, b, i) }
        return menus(p, a, b);
    }
    for r in [b.top(), b.bottom(), b.strip(), b.side()] { p.fill(r, 0.0, BAR) }
    let side = b.side();
    if side.w > 0.0 { p.fill(R::new(side.x, side.y, s, side.h), 0.0, 0x20FF_FFFF) }
    let items = b.items();
    // the name in the middle, where the buttons leave room
    let left = items.iter().filter(|i| i.r.y < b.top().h && i.r.x < b.win.0 / 2.0).map(|i| i.r.x + i.r.w).fold(0.0, f64::max);
    let right = items.iter().filter(|i| i.r.y < b.top().h && i.r.x > b.win.0 / 2.0).map(|i| i.r.x).fold(b.win.0, f64::min);
    let half = (b.win.0 / 2.0 - left).min(right - b.win.0 / 2.0) - 12.0 * s;
    if half > 60.0 * s && let Some(n) = a.path().and_then(|p| p.file_name()) {
        p.text(&n.to_string_lossy(), R::new(b.win.0 / 2.0 - half, 0.0, half * 2.0, b.top().h), 13.0 * s, Align::Centre, TEXT);
    }
    if let Some(r) = b.details() {
        let mut t = a.kind.0.clone();
        if let (Some(z), Some(pic)) = (a.size(), &a.pic) && !pic.preview { t += &format!("   |   {} × {}", z.0, z.1) }
        p.text(&format!("{t}   |   {}   |   {} of {}", a.kind.1, a.idx + 1, a.files.len()), r, 12.0 * s, Align::Left, DIM);
    }
    p.clip(R::new(0.0, 0.0, b.win.0, b.win.1), || for i in &items { item(p, a, b, i) });
    if a.edit.is_some() && side.w > 0.0 {
        for (n, name) in edit::NAMES.iter().enumerate() {
            let r = R::new(side.x + 16.0 * s, side.y + (12.0 + n as f64 * 60.0) * s, side.w - 32.0 * s, 20.0 * s);
            p.text(name, r, 13.0 * s, Align::Left, TEXT);
            p.text(&format!("{:.0}", a.edit.map_or(0.0, |e| e.adjust[n]) * 100.0), r, 13.0 * s, Align::Right, DIM);
        }
    } else if side.w > 0.0 {
        let w = side.w - 32.0 * s;
        let mut y = side.y + 14.0 * s;
        p.text("Details", R::new(side.x + 16.0 * s, y, w, 24.0 * s), 16.0 * s, Align::Left, TEXT);
        y += 36.0 * s;
        p.clip(side, || for (k, v) in a.facts.iter().filter(|f| Some(&f.0) == a.path()).flat_map(|f| &f.1) {
            let (_, h) = p.measure(v, 13.0 * s, Align::Lines, w);
            p.text(k, R::new(side.x + 16.0 * s, y, w, 16.0 * s), 11.0 * s, Align::Left, DIM);
            p.text(v, R::new(side.x + 16.0 * s, y + 16.0 * s, w, h + 2.0), 13.0 * s, Align::Lines, TEXT);
            y += h + 26.0 * s;
        });
    }
    if a.tip && let Some(i) = items.iter().find(|i| Some(i.id) == a.hover && !i.tip.is_empty()) {
        let (w, _) = p.measure(i.tip, 12.0 * s, Align::Left, 400.0 * s);
        let (w, h) = (w + 18.0 * s, 28.0 * s);
        let y = if i.r.y < b.win.1 / 2.0 { i.r.y + i.r.h + 6.0 * s } else { i.r.y - h - 6.0 * s };
        let r = R::new((i.r.x + i.r.w / 2.0 - w / 2.0).clamp(4.0 * s, (b.win.0 - w - 4.0 * s).max(4.0 * s)), y, w, h);
        p.fill(r, 5.0 * s, 0xFF2E_2E2E);
        p.frame(r, 5.0 * s, s, 0x30FF_FFFF);
        p.text(i.tip, r, 12.0 * s, Align::Centre, TEXT);
    }
    menus(p, a, b);
}

fn panel(p: &Painter, r: R, s: f64) {
    for i in 1..5 { p.fill(R::new(r.x, r.y + 2.0 * s, r.w, r.h).inset(-(i as f64) * 1.5 * s), (8.0 + i as f64 * 1.5) * s, 0x1400_0000) }
    p.fill(r, 8.0 * s, 0xFF2B_2B2B);
    p.frame(r, 8.0 * s, s, 0x38FF_FFFF);
}

/// The right button's menu and the question for a size, over everything.
fn menus(p: &Painter, a: &App, b: &Input) {
    let s = b.scale;
    if let Some(m) = &a.menu {
        let l = bars::menu(m.at, b.win, s);
        panel(p, l.r, s);
        for r in &l.lines { p.fill(*r, 0.0, 0x28FF_FFFF) }
        for &(n, r) in &l.entries {
            if m.sel == Some(n) { p.fill(r, 5.0 * s, 0x1CFF_FFFF) }
            if let Some((icon, name, _)) = bars::TILES.get(n) {
                p.icon(*icon, R::new(r.x, r.y + 4.0 * s, r.w, 30.0 * s), 20.0 * s, TEXT);
                p.text(name, R::new(r.x, r.y + 33.0 * s, r.w, 20.0 * s), 12.0 * s, Align::Centre, TEXT);
            } else if let Some((icon, name, key, does)) = bars::ROWS[n - 4] {
                p.icon(icon, R::new(r.x + 6.0 * s, r.y, 28.0 * s, r.h), 18.0 * s, TEXT);
                let name = if does == bars::Does::Do(Act::Strip) && a.strip { "Hide filmstrip" } else { name };
                let fits = !b.video || !matches!(does, bars::Does::Do(what) if for_pictures(what)) && does != bars::Does::SetAs;
                p.text(name, R::new(r.x + 40.0 * s, r.y, 150.0 * s, r.h), 13.0 * s, Align::Left, if fits { TEXT } else { DIM });
                p.text(key, R::new(r.x + r.w - 110.0 * s, r.y, 98.0 * s, r.h), 12.0 * s, Align::Right, DIM);
                if !matches!(does, bars::Does::Do(_)) { p.icon(bars::INTO, R::new(r.x + r.w - 28.0 * s, r.y, 20.0 * s, r.h), 13.0 * s, DIM) }
            }
        }
        if let Some((names, sel, l)) = submenu(m, &l, b) {
            panel(p, l.r, s);
            for &(n, r) in &l.entries {
                if sel == Some(n) { p.fill(r, 5.0 * s, 0x1CFF_FFFF) }
                p.text(&names[n], R::new(r.x + 12.0 * s, r.y, r.w - 20.0 * s, r.h), 13.0 * s, Align::Left, TEXT);
            }
        }
    }
    if let Some(q) = &a.resize {
        p.fill(R::new(0.0, 0.0, b.win.0, b.win.1), 0.0, 0x9000_0000);
        let (r, items) = bars::resize_box(b.win, s);
        panel(p, r, s);
        p.text("Resize image", R::new(r.x + 20.0 * s, r.y + 14.0 * s, r.w - 40.0 * s, 26.0 * s), 17.0 * s, Align::Left, TEXT);
        for (id, i) in items {
            let hot = q.sel == Some(id);
            let field = match id { bars::Ask::Width => Some(0), bars::Ask::Height => Some(1), _ => None };
            if let Some(n) = field {
                p.text(["Width", "Height"][n], R::new(i.x, i.y - 21.0 * s, i.w, 18.0 * s), 12.0 * s, Align::Left, DIM);
                p.fill(i, 5.0 * s, 0xFF1C_1C1C);
                let on = q.field == n;
                p.frame(i, 5.0 * s, if on { 2.0 } else { 1.0 } * s, if on { ACCENT } else { 0x40FF_FFFF });
                let inside = R::new(i.x + 12.0 * s, i.y, i.w - 40.0 * s, i.h);
                let (w, _) = p.measure(&q.text[n], 14.0 * s, Align::Left, inside.w);
                if on && q.fresh { p.fill(R::new(inside.x - 2.0 * s, i.y + 8.0 * s, w + 4.0 * s, i.h - 16.0 * s), 2.0 * s, 0x70E8_622F) }
                else if on { p.fill(R::new(inside.x + w + s, i.y + 9.0 * s, 1.5 * s, i.h - 18.0 * s), 0.0, TEXT) }
                p.text(&q.text[n], inside, 14.0 * s, Align::Left, TEXT);
                p.text("px", R::new(i.x + i.w - 32.0 * s, i.y, 22.0 * s, i.h), 12.0 * s, Align::Right, DIM);
                continue;
            }
            let save = id == bars::Ask::Save;
            let back = if save && q.size().is_none() { 0x20FF_FFFF } else if save { ACCENT } else if hot { 0x28FF_FFFF } else if id == bars::Ask::Link { 0 } else { 0x14FF_FFFF };
            if back != 0 { p.fill(i, 5.0 * s, back) }
            match id {
                bars::Ask::Link => p.icon(bars::LINKED[q.linked as usize], i, 18.0 * s, if q.linked { ACCENT } else { DIM }),
                bars::Ask::Percent(n) => p.text(&format!("{n}%"), i, 13.0 * s, Align::Centre, TEXT),
                bars::Ask::Cancel => p.text("Cancel", i, 13.0 * s, Align::Centre, TEXT),
                _ => p.text("Save as…", i, 13.0 * s, Align::Centre, if q.size().is_some() { TEXT } else { DIM }),
            }
        }
    }
}

/// The open second list: its names, which one is chosen, where it is.
fn submenu<'a>(m: &'a Menu, l: &bars::Menu, b: &Input) -> Option<(&'a [String], Option<usize>, bars::Menu)> {
    let (does, names, sel) = m.sub.as_ref()?;
    let of = l.entries.iter().find(|e| e.0 >= 4 && bars::ROWS[e.0 - 4].is_some_and(|r| r.3 == *does))?.1;
    Some((names, *sel, bars::submenu(of, l.r, names.len(), b.win, b.scale)))
}

fn line_on(pic: R, l: &tools::Line) -> R {
    R::new(pic.x + l.at[0] * pic.w, pic.y + l.at[1] * pic.h, (l.at[2] - l.at[0]) * pic.w, (l.at[3] - l.at[1]) * pic.h)
}

fn crop(p: &Painter, e: &Edit, pic: R, s: f64) {
    let c = e.crop_on(pic);
    for r in [R::new(pic.x, pic.y, pic.w, c.y - pic.y), R::new(pic.x, c.y + c.h, pic.w, pic.y + pic.h - c.y - c.h), R::new(pic.x, c.y, c.x - pic.x, c.h), R::new(c.x + c.w, c.y, pic.x + pic.w - c.x - c.w, c.h)] {
        p.fill(r, 0.0, 0xA010_1010);
    }
    p.frame(c, 0.0, 1.5 * s, 0xFFFF_FFFF);
    if !e.cropping { return }
    for t in [1.0 / 3.0, 2.0 / 3.0] {
        p.fill(R::new(c.x + c.w * t, c.y, s, c.h), 0.0, 0x60FF_FFFF);
        p.fill(R::new(c.x, c.y + c.h * t, c.w, s), 0.0, 0x60FF_FFFF);
    }
    let (n, w) = (12.0 * s, 4.0 * s);
    for x in [0.0, 0.5, 1.0] { for y in [0.0, 0.5, 1.0] {
        if (x, y) != (0.5, 0.5) { p.fill(R::new(c.x + c.w * x - if y == 0.5 { w } else { n } / 2.0, c.y + c.h * y - if x == 0.5 { w } else { n } / 2.0, if y == 0.5 { w } else { n }, if x == 0.5 { w } else { n }), 2.0 * s, 0xFFFF_FFFF) }
    } }
}

fn slider(p: &Painter, r: R, from: f64, at: f64, hot: bool, s: f64) {
    let (w, y) = (r.w - 16.0 * s, r.y + r.h / 2.0);
    let x = |t: f64| r.x + 8.0 * s + t * w;
    p.fill(R::new(r.x + 8.0 * s, y - 2.0 * s, w, 4.0 * s), 2.0 * s, 0x50FF_FFFF);
    p.fill(R::new(x(from.min(at)), y - 2.0 * s, (from - at).abs() * w, 4.0 * s), 2.0 * s, ACCENT);
    let d = if hot { 8.0 } else { 7.0 } * s;
    p.fill(R::new(x(at) - d, y - d, 2.0 * d, 2.0 * d), d, 0xFF45_4545);
    p.fill(R::new(x(at) - d / 2.0, y - d / 2.0, d, d), d / 2.0, ACCENT);
}

fn item(p: &Painter, a: &App, b: &Input, i: &Item) {
    let s = b.scale;
    let hot = a.hover == Some(i.id) || a.pressed == Some(i.id);
    let act = match i.id {
        Id::Zoom => {
            let at = a.size().map_or(0.0, |z| bars::zoom_to_slider(a.view.place(z, a.win()).0, view::fit(z, a.win()), view::MOST_ZOOM));
            return slider(p, i.r, 0.0, at, hot, s);
        }
        Id::Seek => {
            let at = a.pulled.unwrap_or_else(|| a.video.as_ref().map_or(0.0, |v| (v.time() / v.length().max(0.001)).clamp(0.0, 1.0)));
            return slider(p, i.r, 0.0, at, hot, s);
        }
        Id::Volume => return slider(p, i.r, 0.0, if a.muted { 0.0 } else { a.volume }, hot, s),
        Id::Clock => {
            let (at, all) = a.video.as_ref().map_or((0.0, 0.0), |v| (a.pulled.map_or_else(|| v.time(), |t| t * v.length()), v.length()));
            return p.text(&format!("{} / {}", video::clock(at), video::clock(all)), i.r, 12.0 * s, Align::Centre, TEXT);
        }
        Id::Adjust(n) => return slider(p, i.r, 0.5, a.edit.map_or(0.5, |e| e.adjust[n] as f64 / 2.0 + 0.5), hot, s),
        Id::Thumb(n) => {
            match a.files.get(n).and_then(|f| thumbs::get(f)) { Some(t) => p.thumb(&t, i.r), None => p.fill(i.r, 4.0 * s, 0x18FF_FFFF) }
            if n == a.idx { p.frame(i.r.inset(-3.0 * s), 5.0 * s, 2.5 * s, ACCENT) } else if hot { p.frame(i.r, 2.0 * s, 1.5 * s, 0x90FF_FFFF) }
            return;
        }
        Id::Do(act) => act,
    };
    let on = match act {
        Act::Strip => a.strip, Act::Loop => a.looped, Act::Info => a.info, Act::Text => a.lines.is_some(), Act::Crop => a.edit.is_some_and(|e| e.cropping), _ => false,
    };
    let back = if act == Act::Save { ACCENT } else if a.pressed == Some(i.id) { 0x30FF_FFFF } else if on { 0x28FF_FFFF } else if hot { 0x1CFF_FFFF } else if !i.label.is_empty() || act == Act::ZoomMenu { 0x0EFF_FFFF } else { 0 };
    if back != 0 { p.fill(i.r, 5.0 * s, back) }
    if on { p.fill(R::new(i.r.x + i.r.w / 2.0 - 8.0 * s, i.r.y + i.r.h - 3.0 * s, 16.0 * s, 3.0 * s), 1.5 * s, ACCENT) }
    if act == Act::ZoomMenu {
        let z = a.size().map_or(1.0, |z| a.view.place(z, a.win()).0);
        p.text(&format!("{:.0}%", z * 100.0), R::new(i.r.x + 6.0 * s, i.r.y, 46.0 * s, i.r.h), 12.0 * s, Align::Centre, TEXT);
        return p.icon(bars::CARET, R::new(i.r.x + i.r.w - 26.0 * s, i.r.y, 20.0 * s, i.r.h), 11.0 * s, DIM);
    }
    let icon = match act {
        Act::Play => Some(a.video.as_ref().map_or(bars::PLAY, |v| if v.ended() { bars::REPLAY } else if v.paused() { bars::PLAY } else { bars::PAUSE })),
        Act::Mute if a.muted || a.volume == 0.0 => Some(bars::SILENT),
        _ => i.icon,
    };
    match (icon, i.label) {
        (Some(c), "") => p.icon(c, i.r, 20.0 * s, TEXT),
        // the arrow of a list is behind its name
        (Some(c), l) if act == Act::OpenWith => {
            p.text(l, R::new(i.r.x + 12.0 * s, i.r.y, i.r.w - 38.0 * s, i.r.h), 13.0 * s, Align::Left, TEXT);
            p.icon(c, R::new(i.r.x + i.r.w - 30.0 * s, i.r.y, 22.0 * s, i.r.h), 12.0 * s, TEXT);
        }
        (Some(c), l) => {
            p.icon(c, R::new(i.r.x + 6.0 * s, i.r.y, 28.0 * s, i.r.h), 19.0 * s, TEXT);
            p.text(l, R::new(i.r.x + 38.0 * s, i.r.y, i.r.w - 40.0 * s, i.r.h), 13.0 * s, Align::Left, TEXT);
        }
        (None, l) => p.text(l, i.r, 13.0 * s, Align::Centre, TEXT),
    }
}

fn key(vk: u16, ctrl: bool, shift: bool, alt: bool) -> Option<Act> {
    if alt { return (VIRTUAL_KEY(vk) == VK_RETURN).then_some(Act::FullScreen) }
    Some(match VIRTUAL_KEY(vk) {
        VK_OEM_PLUS | VK_ADD => Act::Closer, // with Ctrl or Shift too
        VK_OEM_MINUS | VK_SUBTRACT => Act::Farther,
        VK_C if ctrl => if shift { Act::CopyPath } else { Act::Copy },
        VK_P if ctrl => Act::Print,
        VK_S if ctrl => Act::Save,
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
        VK_F11 | VK_RETURN => Act::FullScreen,
        VK_F5 => Act::Slides,
        VK_E => Act::Edit,
        VK_I => Act::Info,
        VK_T => Act::Text,
        VK_B | VK_F => Act::Strip,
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
    let editing = APP.with_borrow(|a| a.edit.is_some());
    let edit = |f: &dyn Fn(&mut Edit)| change(&|a| if let Some(e) = &mut a.edit { f(e) });
    if editing {
        match what {
            Act::Right | Act::Left => edit(&|e| e.turn(what == Act::Right)),
            Act::FlipH => edit(&|e| e.flip_h()),
            Act::FlipV => edit(&|e| e.flip_v()),
            Act::Crop => edit(&|e| e.cropping = !e.cropping),
            Act::Reset => edit(&|e| *e = Edit { cropping: e.cropping, ..Default::default() }),
            Act::Close | Act::Cancel | Act::Edit => leave_edit(hwnd),
            Act::Save => save(hwnd),
            Act::Copy => copy_edited(hwnd),
            Act::Closer => zoom(1.25),
            Act::Farther => zoom(0.8),
            Act::Fit => change(&|a| a.view = View::default()),
            Act::ActualSize => change(&|a| a.view = View { zoom: Some(1.0), off: (0.0, 0.0) }),
            _ => {}
        }
        return;
    }
    let path = APP.with_borrow(|a| a.path().cloned());
    if path.as_ref().is_some_and(|p| video::is_video(p)) && for_pictures(what) { return toast(hwnd, "That is for pictures, not for videos") }
    match what {
        Act::Play => { on_video(|v| v.play_or_pause()); redraw(hwnd) }
        Act::Mute => { let (v, m) = APP.with_borrow(|a| (a.volume, a.muted)); if m && v == 0.0 { sound(hwnd, 0.5, false) } else { sound(hwnd, v, !m) } remember() }
        Act::Loop => { APP.with_borrow_mut(|a| { a.looped = !a.looped; if let Some(v) = &a.video { v.again(a.looped && !a.slides) } }); remember(); redraw(hwnd) }
        Act::Close if APP.with_borrow(|a| a.lines.is_some()) => change(&|a| a.lines = None),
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
        Act::Right | Act::Left => change(&|a| (a.turns, a.view, a.lines) = ((a.turns + if what == Act::Right { 1 } else { 3 }) % 4, View::default(), None)),
        Act::Closer => zoom(1.25),
        Act::Farther => zoom(0.8),
        Act::FitOrActual => change(&|a| a.view = if a.view.zoom.is_some() { View::default() } else { View { zoom: Some(1.0), off: (0.0, 0.0) } }),
        Act::Copy => copy(hwnd),
        Act::Delete => delete(hwnd),
        Act::Strip | Act::Info => {
            change(&|a| if what == Act::Strip { a.strip = !a.strip } else { a.info = !a.info });
            facts(hwnd);
            remember();
        }
        Act::More => more(hwnd),
        Act::Smart => smart(hwnd),
        Act::OpenWith => open_with(hwnd),
        Act::ZoomMenu => zoom_menu(hwnd),
        Act::Text => find_text(hwnd),
        Act::Edit => {
            if !path.as_ref().is_some_and(|p| tools::editable(p)) { return toast(hwnd, "Animations cannot be edited here") }
            if APP.with_borrow(|a| a.pic.is_none() || a.shown.as_ref() != a.path()) { return }
            if full { full_screen(hwnd) }
            change(&|a| (a.edit, a.view, a.lines) = (Some(Edit { turns: a.turns, ..Default::default() }), View::default(), None));
        }
        Act::Crop | Act::FlipH | Act::FlipV | Act::Reset | Act::Cancel => {}
        Act::Save => {
            let Some((p, turns)) = path.zip(APP.with_borrow(|a| Some(a.turns))) else { return };
            com();
            if let Some(to) = tools::ask_where(hwnd, &p, "", turns == 0) { save_as(hwnd, p, to, Edit { turns, ..Default::default() }, None, None) }
        }
        Act::Resize => {
            if !path.as_ref().is_some_and(|p| tools::editable(p)) { return toast(hwnd, "Animations cannot be resized here") }
            if full { full_screen(hwnd) }
            change(&|a| if let (Some(full), Some(p)) = (a.size(), &a.pic) && !p.preview {
                a.resize = Some(Resize { text: [format!("{:.0}", full.0), format!("{:.0}", full.1)], full, linked: true, field: 0, fresh: true, sel: None });
            });
        }
        Act::SetLock => {
            let Some(p) = path else { return };
            work(hwnd, move || tools::set_lock_screen(&p), |hwnd, r| toast(hwnd, r.map_or_else(|e| format!("Not set: {}", e.message()), |()| "Set as lock screen".into())));
        }
        Act::Reveal | Act::CopyPath | Act::Background | Act::Print | Act::Share => {
            let Some(p) = path else { return };
            com();
            match what {
                Act::Reveal => reveal(&p),
                Act::CopyPath => { clip(hwnd, vec![(CF_UNICODETEXT.0 as u32, wide(&p).iter().flat_map(|c| c.to_le_bytes()).collect())]); toast(hwnd, "Path copied"); }
                Act::Background => { let r = tools::set_background(&p); toast(hwnd, if r.is_ok() { "Set as desktop background" } else { "Windows did not take this picture as background" }) }
                Act::Print => if let Err(e) = tools::print(&p, APP.with_borrow(|a| a.turns)) { toast(hwnd, format!("Cannot print: {}", e.message())) },
                _ => work(hwnd, move || tools::share_file(&p), |hwnd, f| if let Err(e) = f.and_then(|f| tools::share(hwnd, f)) { toast(hwnd, format!("Cannot share: {}", e.message())) }),
            }
        }
    }
}

/// What cannot be done with a video.
fn for_pictures(what: Act) -> bool {
    matches!(what, Act::Edit | Act::Smart | Act::Resize | Act::Text | Act::Print | Act::Background | Act::SetLock)
}

/// Keys that mean something else while a video is shown.
enum Play { Do(Act), Seek(f64), Louder(f64), Step(bool) }
fn video_key(vk: u16, ctrl: bool, other: bool) -> Option<Play> {
    if other { return None }
    Some(match VIRTUAL_KEY(vk) {
        VK_LEFT if ctrl => Play::Seek(-5.0),
        VK_RIGHT if ctrl => Play::Seek(5.0),
        _ if ctrl => return None,
        VK_SPACE | VK_K => Play::Do(Act::Play),
        VK_M => Play::Do(Act::Mute),
        VK_J => Play::Seek(-10.0),
        VK_L => Play::Seek(10.0),
        VK_UP => Play::Louder(0.1),
        VK_DOWN => Play::Louder(-0.1),
        VK_OEM_COMMA => Play::Step(false),
        VK_OEM_PERIOD => Play::Step(true),
        _ => return None,
    })
}

fn leave_edit(hwnd: HWND) {
    let changed = APP.with_borrow(|a| a.base.is_some() || a.edit.is_some_and(|e| Edit { turns: (e.turns + 4 - a.turns) % 4, ..e }.changed()));
    if changed && unsafe { MessageBoxW(Some(hwnd), w!("Leave without saving your changes?"), PCWSTR(wide(APP_NAME).as_ptr()), MB_OKCANCEL | MB_ICONQUESTION) } != IDOK { return }
    let made = APP.with_borrow_mut(|a| { (a.edit, a.view) = (None, View::default()); a.base.take().is_some() });
    if made { load(hwnd) } // the file itself is shown again
    title(hwnd);
    redraw(hwnd);
}

/// What the AI can do with a picture.
#[derive(Clone, Copy, PartialEq)]
enum Tool { CutOut, Larger(usize) }

fn smart(hwnd: HWND) {
    let items = [Some("Remove background".to_string()), None, Some("Enlarge 2×".into()), Some("Enlarge 4×".into())];
    let Some(n) = choose(hwnd, Act::Smart, &items, None) else { return };
    think(hwnd, match n { 0 => Tool::CutOut, 2 => Tool::Larger(2), _ => Tool::Larger(4) });
}

fn think(hwnd: HWND, tool: Tool) {
    let Some((path, turns)) = APP.with_borrow(|a| a.path().filter(|p| a.shown.as_ref() == Some(*p) && a.pic.is_some()).map(|p| (p.clone(), a.turns))) else { return };
    if !tools::editable(&path) { return toast(hwnd, "Animations cannot be edited here") }
    let fetch = tool == Tool::CutOut && !ai::ready();
    if fetch {
        let q = w!("Removing backgrounds needs a model of 170 MB. Fetch it now, once, from github.com?\n\nYour pictures stay on this computer: only the model is downloaded.");
        if unsafe { MessageBoxW(Some(hwnd), q, PCWSTR(wide(APP_NAME).as_ptr()), MB_OKCANCEL | MB_ICONQUESTION) } != IDOK { return }
    }
    let job = ai::JOB.fetch_add(1, Relaxed) + 1;
    let h = hwnd.0 as isize;
    // how far it is, for the window; and whether anybody still waits
    let said = move |what: &'static str| {
        let last = std::sync::atomic::AtomicU32::new(u32::MAX);
        move |p: u32| {
            if ai::JOB.load(Relaxed) != job { return false }
            if last.swap(p, Relaxed) != p {
                let f: Later = Box::new(move |hwnd| if ai::JOB.load(Relaxed) == job { APP.with_borrow_mut(|a| a.busy = format!("{what} {p} %")); redraw(hwnd) });
                let ptr = Box::into_raw(Box::new(f));
                if unsafe { PostMessageW(Some(HWND(h as _)), WM_RUN, WPARAM(0), LPARAM(ptr as isize)) }.is_err() { drop(unsafe { Box::from_raw(ptr) }) }
            }
            true
        }
    };
    work(hwnd, move || -> std::result::Result<(decode::Img, Picture), String> {
        if fetch { ai::download(&said("Fetching the model…"))? }
        let img = decode::whole(&path, decode::MAX_PIXELS).map_err(|e| e.message())?;
        let made = match tool {
            Tool::CutOut => ai::cut_out(&img, turns, &said("Removing the background…"))?,
            Tool::Larger(by) => ai::enlarge(&img, turns, by, &said("Enlarging…"))?,
        };
        let pic = Picture::upload(&made, None).map_err(|e| e.message())?;
        Ok((made, pic))
    }, move |hwnd, r| {
        if ai::JOB.load(Relaxed) != job { return }
        APP.with_borrow_mut(|a| a.busy.clear());
        match r {
            Ok((made, pic)) => {
                if APP.with_borrow(|a| a.windowed.is_some()) { full_screen(hwnd) }
                APP.with_borrow_mut(|a| (a.base, a.pic, a.turns, a.edit, a.view, a.lines, a.drag) = (Some(Arc::new(made)), Some(Arc::new(pic)), 0, Some(Edit::default()), View::default(), None, None));
                toast(hwnd, "Save it, or copy it with Ctrl+C");
                title(hwnd);
            }
            Err(e) if e.is_empty() => redraw(hwnd),
            Err(e) => toast(hwnd, e),
        }
    });
}

/// The picture as it is edited, for whoever pastes. As a PNG too: there what is clear stays clear.
fn copy_edited(hwnd: HWND) {
    let Some((path, e, base)) = APP.with_borrow(|a| Some((a.path()?.clone(), a.edit?, a.base.clone()))) else { return };
    work(hwnd, move || {
        let mut i = match base { Some(b) => edit::render(&b, &e), None => edit::render(&decode::whole(&path, decode::MAX_PIXELS).ok()?, &e) };
        let png = edit::png(&i).ok()?;
        crate::color::premultiply(&mut i.bgra);
        Some((png, dib(&i, 0)))
    }, |hwnd, r| match r {
        Some((png, dib)) => { clip(hwnd, vec![(unsafe { RegisterClipboardFormatW(w!("PNG")) }, png), (CF_DIB.0 as u32, dib)]); toast(hwnd, "Copied") }
        None => toast(hwnd, "Not copied"),
    });
}

fn save(hwnd: HWND) {
    let Some((from, e, base)) = APP.with_borrow(|a| Some((a.path()?.clone(), a.edit?, a.base.clone()))) else { return };
    com();
    // only a PNG keeps what is clear
    let clear = base.as_ref().is_some_and(|b| b.bgra.as_chunks::<4>().0.iter().any(|p| p[3] != 255));
    let like = if clear { from.with_extension("png") } else { from.clone() };
    let Some(to) = tools::ask_where(hwnd, &like, if clear { " cut out" } else if base.is_some() { " enlarged" } else { " edited" }, false) else { return };
    save_as(hwnd, from, to, e, None, base);
}

fn save_as(hwnd: HWND, from: PathBuf, to: PathBuf, e: Edit, size: Option<(u32, u32)>, base: Option<Arc<decode::Img>>) {
    toast(hwnd, "Saving…");
    work(hwnd, move || { let r = edit::save(&from, &to, &e, size, base.as_deref()); (from, to, r) }, |hwnd, (from, to, r)| match r {
        Ok(()) => {
            thumbs::forget(Some(&to));
            let beside = from.parent() == to.parent();
            APP.with_borrow_mut(|a| (a.edit, a.base, a.view, a.turns, a.facts) = (None, None, View::default(), 0, None));
            toast(hwnd, format!("Saved as {}", to.file_name().unwrap_or_default().to_string_lossy()));
            if beside { open(hwnd, to) } else { load(hwnd) }
        }
        Err(e) => toast(hwnd, format!("Not saved: {}", e.message())),
    });
}

fn find_text(hwnd: HWND) {
    if APP.with_borrow_mut(|a| a.lines.take()).is_some() { return redraw(hwnd) }
    let Some((p, turns)) = APP.with_borrow(|a| a.path().map(|p| (p.clone(), a.turns))) else { return };
    toast(hwnd, "Reading the text…");
    work(hwnd, move || { let r = tools::text(&p, turns); (p, turns, r) }, |hwnd, (p, turns, r)| {
        if !APP.with_borrow(|a| a.shown.as_ref() == Some(&p) && a.turns == turns && a.edit.is_none()) { return }
        match r {
            Ok(l) if l.is_empty() => toast(hwnd, "No text found in this picture"),
            Ok(l) => {
                let n = l.len();
                APP.with_borrow_mut(|a| a.lines = Some(l));
                toast(hwnd, format!("{n} {} found. Click one to copy it, Ctrl+C copies all", if n == 1 { "line" } else { "lines" }));
            }
            Err(e) => toast(hwnd, e),
        }
    });
}

/// A list at a button; which one was chosen. None between two items is a line.
fn choose(hwnd: HWND, at: Act, items: &[Option<String>], ticked: Option<usize>) -> Option<usize> {
    let (r, up) = APP.with_borrow(|a| { let b = a.bars(); b.items().into_iter().find(|i| i.id == Id::Do(at)).map(|i| (i.r, i.r.y > b.win.1 / 2.0)) })?;
    let mut p = POINT { x: r.x as i32, y: if up { r.y } else { r.y + r.h } as i32 };
    unsafe { let _ = ClientToScreen(hwnd, &mut p); }
    popup(hwnd, items, ticked, p, if up { TPM_BOTTOMALIGN } else { TPM_TOPALIGN })
}

fn popup(hwnd: HWND, items: &[Option<String>], ticked: Option<usize>, p: POINT, how: TRACK_POPUP_MENU_FLAGS) -> Option<usize> {
    unsafe {
        let m = CreatePopupMenu().ok()?;
        for (i, t) in items.iter().enumerate() {
            let _ = match t {
                Some(t) => AppendMenuW(m, MF_STRING | if ticked == Some(i) { MF_CHECKED } else { MF_UNCHECKED }, i + 1, PCWSTR(wide(t).as_ptr())),
                None => AppendMenuW(m, MF_SEPARATOR, 0, None),
            };
        }
        let n = TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON | how, p.x, p.y, None, hwnd, None).0 as usize;
        let _ = DestroyMenu(m);
        APP.with_borrow_mut(|a| (a.hover, a.pressed) = (None, None));
        redraw(hwnd);
        n.checked_sub(1)
    }
}

fn open_with(hwnd: HWND) {
    let Some(p) = APP.with_borrow(|a| a.path().cloned()) else { return };
    com();
    let programs = tools::programs(&p);
    let mut items: Vec<_> = programs.iter().map(|p| Some(p.0.replace('&', "&&"))).collect();
    if !items.is_empty() { items.push(None) }
    items.push(Some("Choose another program…".into()));
    let Some(n) = choose(hwnd, Act::OpenWith, &items, None) else { return };
    open_in(hwnd, programs.get(n), &p);
}

/// None: the user is asked for a program.
fn open_in(hwnd: HWND, program: Option<&(String, IAssocHandler)>, p: &Path) {
    if let Some((name, h)) = program {
        if let Err(e) = tools::open_in(h, p) { toast(hwnd, format!("{name} did not open: {}", e.message())) }
        return;
    }
    let p = wide(p);
    let info = OPENASINFO { pcszFile: PCWSTR(p.as_ptr()), pcszClass: PCWSTR::null(), oaifInFlags: OAIF_EXEC | OAIF_HIDE_REGISTRATION };
    unsafe { let _ = SHOpenWithDialog(Some(hwnd), &info); }
}

fn zoom_menu(hwnd: HWND) {
    const STEPS: [f64; 7] = [0.1, 0.25, 0.5, 1.0, 2.0, 4.0, 8.0];
    let mut items = vec![Some("Fit to window\t0".to_string()), None];
    items.extend(STEPS.iter().map(|z| Some(format!("{:.0}%", z * 100.0))));
    let now = APP.with_borrow(|a| a.view.zoom.map_or(Some(0), |z| STEPS.iter().position(|s| (s - z).abs() < 1e-6).map(|i| i + 2)));
    let Some(n) = choose(hwnd, Act::ZoomMenu, &items, now) else { return };
    APP.with_borrow_mut(|a| if n == 0 { a.view = View::default() } else if let Some(s) = a.size() {
        let w = a.win();
        a.view.zoom_to((w.0 / 2.0, w.1 / 2.0), STEPS[n - 2], s, w);
    });
    title(hwnd);
    redraw(hwnd);
}

fn more(hwnd: HWND) {
    const ITEMS: [Option<(Act, &str)>; 5] = [Some((Act::Copy, "Copy\tCtrl+C")), Some((Act::CopyPath, "Copy as path")), Some((Act::Reveal, "Show in Explorer")), None, Some((Act::Background, "Set as desktop background"))];
    let items: Vec<_> = ITEMS.iter().map(|i| i.map(|i| i.1.to_string())).collect();
    if let Some(Some((what, _))) = choose(hwnd, Act::More, &items, None).map(|n| ITEMS[n]) { act(hwnd, what) }
}

/// A button was clicked, or the slider or a picture of the strip pressed.
fn pressed(hwnd: HWND, id: Id) {
    match id {
        Id::Do(what) => act(hwnd, what),
        Id::Thumb(n) => go(hwnd, |_, len| n.min(len - 1)),
        Id::Zoom | Id::Adjust(_) | Id::Seek | Id::Volume | Id::Clock => {}
    }
}

/// The mouse moves with a slider in its hand.
fn slide(hwnd: HWND, id: Id, x: f64) {
    APP.with_borrow_mut(|a| {
        let b = a.bars();
        let Some(r) = b.items().into_iter().find(|i| i.id == id).map(|i| i.r) else { return };
        let t = ((x - r.x - 8.0 * b.scale) / (r.w - 16.0 * b.scale)).clamp(0.0, 1.0);
        match id {
            Id::Seek => { a.pulled = Some(t); if let Some(v) = &mut a.video { v.seek(t * v.length(), true) } return }
            Id::Volume => { (a.volume, a.muted) = (t, false); if let Some(v) = &a.video { v.sound(t, false) } return }
            _ => {}
        }
        match (id, a.size(), &mut a.edit) {
            (Id::Adjust(n), _, Some(e)) => { let v = (t * 2.0 - 1.0) as f32; e.adjust[n] = if v.abs() < 0.04 { 0.0 } else { v } }
            (Id::Zoom, Some(s), _) => {
                let w = a.win();
                if t == 0.0 { a.view = View::default() } else { a.view.zoom_to((w.0 / 2.0, w.1 / 2.0), bars::slider_to_zoom(t, view::fit(s, w), view::MOST_ZOOM), s, w) }
            }
            _ => {}
        }
    });
    title(hwnd);
    redraw(hwnd);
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
    if !on { APP.with_borrow(|a| if let Some(v) = &a.video { v.again(false) }) } // each once
    if on { return full_screen(hwnd) } // leaving it ends the show
    if n < 2 { return }
    if !full { full_screen(hwnd) }
    APP.with_borrow_mut(|a| a.slides = true);
    stay_awake(true);
    unsafe { SetTimer(Some(hwnd), TIMER_SLIDE, SLIDE_MS, None); }
    neighbours();
}

fn stop_slides(hwnd: HWND) {
    if APP.with_borrow_mut(|a| std::mem::take(&mut a.slides)) {
        unsafe {
            let _ = KillTimer(Some(hwnd), TIMER_SLIDE);
        }
        stay_awake(false);
    }
}

fn menu(hwnd: HWND, at: LPARAM) {
    let (x, y) = xy(at);
    let mut p = POINT { x, y };
    unsafe { let _ = ScreenToClient(hwnd, &mut p); }
    if at.0 == -1 { p = POINT { x: 40, y: 60 } } // from the keyboard
    APP.with_borrow_mut(|a| if a.path().is_some() && a.edit.is_none() && a.resize.is_none() && a.surface.is_some() {
        a.menu = Some(Menu { at: (p.x as f64, p.y as f64), sel: (at.0 == -1).then_some(4), sub: None, programs: Vec::new() });
        (a.hover, a.tip, a.drag) = (None, false, None);
    });
    redraw(hwnd);
}

/// Opens the second list of the chosen entry, or closes it when there is none.
fn open_sub(hwnd: HWND) {
    let Some((path, does, open)) = APP.with_borrow(|a| {
        let m = a.menu.as_ref()?;
        let does = m.sel.filter(|n| *n >= 4).and_then(|n| bars::ROWS[n - 4]).map(|r| r.3);
        Some((a.path().cloned()?, does, m.sub.as_ref().map(|s| s.0)))
    }) else { return };
    if does == open { return }
    let sub = match does {
        Some(bars::Does::SetAs) => Some((bars::Does::SetAs, bars::SET_AS.iter().map(|s| s.0.to_string()).collect(), None)),
        Some(bars::Does::OpenWith) => {
            com();
            let mut programs = tools::programs(&path);
            programs.truncate(8);
            let mut names: Vec<_> = programs.iter().map(|p| p.0.clone()).collect();
            names.push("Choose another program…".into());
            APP.with_borrow_mut(|a| if let Some(m) = &mut a.menu { m.programs = programs });
            Some((bars::Does::OpenWith, names, None))
        }
        _ => None,
    };
    APP.with_borrow_mut(|a| if let Some(m) = &mut a.menu { m.sub = sub });
    redraw(hwnd);
}

/// Does what is chosen in the menu.
fn chosen(hwnd: HWND) {
    let Some((sel, sub, programs)) = APP.with_borrow_mut(|a| {
        let m = a.menu.as_ref()?;
        // an entry with a list of its own stays open until something in the list is chosen
        if m.sub.as_ref().is_some_and(|s| s.2.is_none()) { return None }
        a.menu.take().map(|m| (m.sel, m.sub, m.programs))
    }) else { return };
    redraw(hwnd);
    match (sub, sel) {
        (Some((bars::Does::OpenWith, _, Some(n))), _) => if let Some(p) = APP.with_borrow(|a| a.path().cloned()) { open_in(hwnd, programs.get(n), &p) },
        (Some((_, _, Some(n))), _) => act(hwnd, bars::SET_AS[n].1),
        (_, Some(n)) if n < 4 => act(hwnd, bars::TILES[n].2),
        (_, Some(n)) => if let Some((_, _, _, bars::Does::Do(what))) = bars::ROWS[n - 4] { act(hwnd, what) },
        _ => {}
    }
}

/// While the menu or the question for a size is open, mouse and keys are for it. True: the message is dealt with.
fn over_everything(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> bool {
    let (menu, ask) = APP.try_with(|a| a.try_borrow().map_or((false, false), |a| (a.menu.is_some(), a.resize.is_some()))).unwrap_or_default();
    if !menu && !ask { return false }
    let (x, y) = { let (x, y) = xy(lp); (x as f64, y as f64) };
    match msg {
        WM_MOUSEWHEEL | WM_XBUTTONUP | WM_MOUSELEAVE => true,
        WM_CONTEXTMENU => ask,
        WM_SIZE => { APP.with_borrow_mut(|a| a.menu = None); false }
        WM_MOUSEMOVE if menu => {
            let moved = APP.with_borrow_mut(|a| {
                let b = a.bars();
                let Some(m) = &mut a.menu else { return false };
                let l = bars::menu(m.at, b.win, b.scale);
                if let Some((_, was, s)) = submenu(m, &l, &b) && s.r.has(x, y) {
                    let now = s.entries.iter().find(|e| e.1.has(x, y)).map(|e| e.0);
                    if let Some(sub) = &mut m.sub { sub.2 = now }
                    return now != was;
                }
                let now = l.entries.iter().find(|e| e.1.has(x, y)).map(|e| e.0);
                if let Some(sub) = &mut m.sub { sub.2 = None }
                // on the way to the second list its entry stays chosen
                let moved = now != m.sel && (now.is_some() || m.sub.is_none());
                if moved { m.sel = now }
                moved
            });
            if moved { open_sub(hwnd); redraw(hwnd) }
            true
        }
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK | WM_RBUTTONDOWN if menu => {
            let inside = APP.with_borrow(|a| {
                let b = a.bars();
                a.menu.as_ref().is_some_and(|m| { let l = bars::menu(m.at, b.win, b.scale); l.r.has(x, y) || submenu(m, &l, &b).is_some_and(|s| s.2.r.has(x, y)) })
            });
            if !inside { APP.with_borrow_mut(|a| a.menu = None); redraw(hwnd) }
            true
        }
        WM_LBUTTONUP if menu => { over_everything(hwnd, WM_MOUSEMOVE, wp, lp); chosen(hwnd); true }
        WM_KEYDOWN | WM_SYSKEYDOWN if menu => {
            let k = VIRTUAL_KEY(wp.0 as u16);
            match k {
                VK_ESCAPE | VK_LEFT if APP.with_borrow(|a| a.menu.as_ref().is_some_and(|m| m.sub.as_ref().is_some_and(|s| s.2.is_some()))) => APP.with_borrow_mut(|a| if let Some(s) = a.menu.as_mut().and_then(|m| m.sub.as_mut()) { s.2 = None }),
                VK_ESCAPE => APP.with_borrow_mut(|a| a.menu = None),
                VK_RIGHT | VK_RETURN | VK_SPACE if APP.with_borrow(|a| a.menu.as_ref().is_some_and(|m| m.sub.as_ref().is_some_and(|s| s.2.is_none()))) => APP.with_borrow_mut(|a| if let Some(s) = a.menu.as_mut().and_then(|m| m.sub.as_mut()) { s.2 = Some(0) }),
                VK_RETURN | VK_SPACE => chosen(hwnd),
                VK_UP | VK_DOWN | VK_LEFT | VK_RIGHT => {
                    APP.with_borrow_mut(|a| if let Some(m) = &mut a.menu {
                        if let Some((_, names, Some(n))) = &mut m.sub {
                            if k == VK_DOWN { *n = (*n + 1) % names.len() } else if k == VK_UP { *n = (*n + names.len() - 1) % names.len() }
                            return;
                        }
                        let all: Vec<usize> = (0..4).chain((0..bars::ROWS.len()).filter(|i| bars::ROWS[*i].is_some()).map(|i| i + 4)).collect();
                        let at = m.sel.and_then(|s| all.iter().position(|n| *n == s));
                        let (down, tile) = (k == VK_DOWN || k == VK_RIGHT, at.is_some_and(|i| i < 4));
                        m.sel = Some(all[match at {
                            None => 4,
                            Some(_) if tile && k == VK_DOWN => 4,
                            Some(_) if tile && k == VK_UP => all.len() - 1,
                            Some(i) if down => (i + 1) % all.len(),
                            Some(i) => (i + all.len() - 1) % all.len(),
                        }]);
                    });
                    open_sub(hwnd);
                }
                _ => {}
            }
            redraw(hwnd);
            true
        }
        WM_MOUSEMOVE => {
            APP.with_borrow_mut(|a| { let b = a.bars(); if let Some(q) = &mut a.resize { q.sel = bars::resize_box(b.win, b.scale).1.into_iter().find(|i| i.1.has(x, y)).map(|i| i.0) } });
            redraw(hwnd);
            true
        }
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK | WM_RBUTTONDOWN => true,
        WM_LBUTTONUP => {
            let id = APP.with_borrow(|a| { let b = a.bars(); bars::resize_box(b.win, b.scale).1.into_iter().find(|i| i.1.has(x, y)).map(|i| i.0) });
            if let Some(id) = id { answer(hwnd, id) }
            true
        }
        WM_KEYDOWN | WM_SYSKEYDOWN => {
            let k = VIRTUAL_KEY(wp.0 as u16);
            match k {
                VK_ESCAPE => answer(hwnd, bars::Ask::Cancel),
                VK_RETURN => answer(hwnd, bars::Ask::Save),
                _ => APP.with_borrow_mut(|a| if let Some(q) = &mut a.resize {
                    let digit = match k.0 { n @ 0x30..=0x39 => Some(n - 0x30), n @ 0x60..=0x69 => Some(n - 0x60), _ => None };
                    if k == VK_TAB { (q.field, q.fresh) = (1 - q.field, true); return }
                    if digit.is_none() && k != VK_BACK { return }
                    if std::mem::replace(&mut q.fresh, false) { q.text[q.field].clear() } else if digit.is_none() { q.text[q.field].pop(); }
                    if let Some(d) = digit && q.text[q.field].len() < 5 && (d > 0 || !q.text[q.field].is_empty()) { q.text[q.field].push((b'0' + d as u8) as char) }
                    q.follow();
                }),
            }
            redraw(hwnd);
            true
        }
        _ => false,
    }
}

/// A button or field of the question for a size.
fn answer(hwnd: HWND, id: bars::Ask) {
    use bars::Ask::*;
    let done = APP.with_borrow_mut(|a| {
        let q = a.resize.as_mut()?;
        match id {
            Width => (q.field, q.fresh) = (0, true),
            Height => (q.field, q.fresh) = (1, true),
            Link => { q.linked = !q.linked; q.follow() }
            Percent(p) => q.percent(p),
            Cancel => a.resize = None,
            Save => return q.size(),
        }
        None
    });
    redraw(hwnd);
    let (Some(size), Some((from, turns))) = (done, APP.with_borrow(|a| a.path().cloned().map(|p| (p, a.turns)))) else { return };
    com();
    let Some(to) = tools::ask_where(hwnd, &from, &format!(" {}x{}", size.0, size.1), false) else { return };
    APP.with_borrow_mut(|a| a.resize = None);
    save_as(hwnd, from, to, Edit { turns, ..Default::default() }, Some(size), None);
}

fn com() {
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
}

fn reveal(path: &Path) {
    unsafe {
        let mut id = std::ptr::null_mut();
        if SHParseDisplayName(PCWSTR(wide(path).as_ptr()), None, &mut id, 0, None).is_ok() {
            let _ = SHOpenFolderAndSelectItems(id, None, 0);
            CoTaskMemFree(Some(id.cast()));
        }
    }
}

fn delete(hwnd: HWND) {
    let Some(path) = APP.with_borrow(|a| a.path().cloned()) else { return };
    com();
    // a video that plays is in use
    let video = APP.with_borrow_mut(|a| { a.turn += 1; a.video.take() });
    let was = video.is_some();
    drop(video);
    let mut from = wide(&path);
    from.push(0);
    let mut op = SHFILEOPSTRUCTW {
        hwnd, wFunc: FO_DELETE, pFrom: PCWSTR(from.as_ptr()),
        // Windows asks only when the file would be gone for good (no Recycle Bin on that drive)
        fFlags: (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_WANTNUKEWARNING).0 as u16, ..Default::default()
    };
    let r = unsafe { SHFileOperationW(&mut op) };
    if r != 0 || op.fAnyOperationsAborted.as_bool() || path.exists() {
        if was { load(hwnd) }
        return;
    }
    APP.with_borrow_mut(|a| {
        if let Some(i) = album::index_of(&a.files, &path) {
            a.files.remove(i);
            a.idx = a.idx.min(a.files.len().saturating_sub(1));
        }
        if a.files.is_empty() { (a.pic, a.shown, a.note) = (None, None, "No pictures left in this folder".into()) }
    });
    load(hwnd);
}

/// The text that was found, or the picture (as it is turned on screen) and its file, for whoever pastes.
fn copy(hwnd: HWND) {
    let text = APP.with_borrow(|a| a.lines.as_ref().map(|l| l.iter().map(|l| l.text.as_str()).collect::<Vec<_>>().join("\r\n")));
    if let Some(t) = text { return copy_text(hwnd, &t) }
    let Some((path, turns)) = APP.with_borrow(|a| a.path().map(|p| (p.clone(), a.turns))) else { return };
    com();
    let old = unsafe { SetCursor(LoadCursorW(None, IDC_WAIT).ok()) };
    let picture = decode::whole(&path, decode::MAX_PIXELS).ok().map(|i| dib(&i, turns));
    unsafe { SetCursor(Some(old)) };
    let mut files = [&20u32.to_le_bytes()[..], &[0; 12], &1u32.to_le_bytes()].concat(); // DROPFILES, wide names
    files.extend(wide(&path).iter().chain(&[0]).flat_map(|c| c.to_le_bytes()));
    let mut all = vec![(CF_HDROP.0 as u32, files)];
    all.extend(picture.map(|p| (CF_DIB.0 as u32, p)));
    clip(hwnd, all);
    toast(hwnd, "Copied");
}

fn copy_text(hwnd: HWND, t: &str) {
    clip(hwnd, vec![(CF_UNICODETEXT.0 as u32, wide(t).iter().flat_map(|c| c.to_le_bytes()).collect())]);
    toast(hwnd, "Text copied");
}

fn clip(hwnd: HWND, all: Vec<(u32, Vec<u8>)>) {
    unsafe {
        if OpenClipboard(Some(hwnd)).is_err() { return }
        let _ = EmptyClipboard();
        for (kind, data) in all {
            let Ok(mem) = GlobalAlloc(GMEM_MOVEABLE, data.len()) else { continue };
            let to = GlobalLock(mem);
            if to.is_null() { let _ = GlobalFree(Some(mem)); continue }
            std::ptr::copy_nonoverlapping(data.as_ptr(), to.cast(), data.len());
            let _ = GlobalUnlock(mem);
            if SetClipboardData(kind, Some(HANDLE(mem.0))).is_err() { let _ = GlobalFree(Some(mem)); }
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
    for e in album::EXTS.iter().chain(video::EXTS) { set(&format!("{key}\\SupportedTypes"), &format!(".{e}"), "") }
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
        if over_everything(hwnd, msg, wp, lp) { return LRESULT(0) }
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
            WM_GETMINMAXINFO => {
                let s = APP.with_borrow(|a| if a.scale > 0.0 { a.scale } else { 1.0 });
                (*(lp.0 as *mut MINMAXINFO)).ptMinTrackSize = POINT { x: ((bars::LEAST + 18.0) * s) as i32, y: (380.0 * s) as i32 };
            }
            WM_DPICHANGED => {
                let r = &*(lp.0 as *const RECT);
                APP.with_borrow_mut(|a| a.scale = (wp.0 & 0xFFFF) as f64 / 96.0);
                let _ = SetWindowPos(hwnd, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
            }
            loader::WM_LOADED => {
                arrived(hwnd);
                if APP.with_borrow(|a| a.strip) { redraw() } // or a small picture of the strip
            }
            WM_RUN => (*Box::from_raw(lp.0 as *mut Later))(hwnd),
            video::WM_VIDEO => played(hwnd, wp.0 as u32, lp.0 as u32),
            WM_TIMER if wp.0 == TIMER_FRAME => {
                let _ = KillTimer(Some(hwnd), TIMER_FRAME);
                redraw();
            }
            WM_TIMER if wp.0 == TIMER_FIRST => {
                let _ = KillTimer(Some(hwnd), TIMER_FIRST);
                played(hwnd, APP.with_borrow(|a| a.turn), 0);
            }
            WM_TIMER if wp.0 == TIMER_OPENING => {
                let _ = KillTimer(Some(hwnd), TIMER_OPENING);
                if APP.with_borrow(|a| a.shown.as_ref() != a.path() && a.bars().video) { toast(hwnd, "Opening the video…") }
            }
            WM_TIMER if wp.0 == TIMER_IDLE => {
                let _ = KillTimer(Some(hwnd), TIMER_IDLE);
                // the mouse rests in full screen: nothing but the picture
                if APP.with_borrow_mut(|a| { let rests = a.windowed.is_some() && a.menu.is_none() && a.pressed.is_none() && !a.hover.is_some_and(|h| h != Id::Clock); if rests { a.float = false } rests }) {
                    SetCursor(None);
                    redraw();
                }
            }
            WM_TIMER if wp.0 == TIMER_TOAST => {
                let _ = KillTimer(Some(hwnd), TIMER_TOAST);
                APP.with_borrow_mut(|a| a.toast.clear());
                redraw();
            }
            WM_TIMER if wp.0 == TIMER_TIP => {
                let _ = KillTimer(Some(hwnd), TIMER_TIP);
                APP.with_borrow_mut(|a| a.tip = a.hover.is_some());
                redraw();
            }
            // for the checks: saves the edit under the usual name without asking; only with the trace on
            m if m == WM_APP + 20 && trace::on() => {
                if let Some((from, e, base)) = APP.with_borrow(|a| Some((a.path()?.clone(), a.edit?, a.base.clone()))) {
                    let to = from.with_file_name(format!("{} edited.{}", from.file_stem().unwrap_or_default().to_string_lossy(), if base.is_some() { "png" } else { "jpg" }));
                    if !to.exists() { save_as(hwnd, from, to, e, None, base) }
                } else if let Some((from, size)) = APP.with_borrow_mut(|a| a.path().cloned().zip(a.resize.take().and_then(|q| q.size()))) {
                    let to = from.with_file_name(format!("{} resized.jpg", from.file_stem().unwrap_or_default().to_string_lossy()));
                    if !to.exists() { save_as(hwnd, from, to, Edit::default(), Some(size), None) }
                }
            }
            m if m == WM_APP + 21 && trace::on() => think(hwnd, match wp.0 { 0 => Tool::CutOut, n => Tool::Larger(n) }),
            WM_MOUSELEAVE => {
                APP.with_borrow_mut(|a| (a.hover, a.tip, a.mouse) = (None, false, (-1.0, -1.0)));
                redraw();
            }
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
                // a video has its whole time
                if APP.with_borrow(|a| a.drag.is_none() && a.shown.as_ref() == a.path() && a.video.as_ref().is_none_or(|v| v.paused())) { go(hwnd, |i, n| (i + 1) % n) }
            }
            WM_KEYDOWN | WM_SYSKEYDOWN => {
                let down = |k: VIRTUAL_KEY| GetKeyState(k.0 as i32) < 0;
                if APP.with_borrow(|a| a.video.is_some()) && let Some(k) = video_key(wp.0 as u16, down(VK_CONTROL), down(VK_SHIFT) || down(VK_MENU)) {
                    match k {
                        Play::Do(what) => if lp.0 & 1 << 30 == 0 { act(hwnd, what) },
                        Play::Louder(by) => { let v = APP.with_borrow(|a| if a.muted { 0.0 } else { a.volume }); sound(hwnd, v + by, false); remember(); toast(hwnd, format!("Volume {:.0} %", APP.with_borrow(|a| a.volume) * 100.0)) }
                        Play::Seek(by) => on_video(|v| v.seek(v.time() + by, false)),
                        Play::Step(forward) => on_video(|v| v.step(forward)),
                    }
                    redraw();
                    return LRESULT(0);
                }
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
                let (x, y) = (p.x as f64, p.y as f64);
                if APP.with_borrow(|a| a.bars().strip().has(x, y)) { step(hwnd, if k > 1.0 { -1 } else { 1 }); return LRESULT(0) }
                APP.with_borrow_mut(|a| if let Some(s) = a.size() { let (w, o) = (a.win(), a.bars().area()); a.view.zoom_by((x - o.x, y - o.y), k, s, w) });
                title(hwnd);
                redraw();
            }
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
                let (x, y) = point();
                let (id, on) = APP.with_borrow(|a| (a.under(x, y), a.on_picture(x, y)));
                if let Some(id) = id {
                    SetCapture(hwnd);
                    APP.with_borrow_mut(|a| (a.pressed, a.tip) = (Some(id), false));
                    if id.is_slider() { slide(hwnd, id, x) } else { redraw() }
                    return LRESULT(0);
                }
                if !on { return LRESULT(0) }
                // a line of text that was found
                let line = APP.with_borrow(|a| a.place().and_then(|(_, pic)| a.lines.as_ref()?.iter().find(|l| line_on(pic, l).has(x, y)).map(|l| l.text.clone())));
                if let Some(t) = line { copy_text(hwnd, &t); return LRESULT(0) }
                if msg == WM_LBUTTONDBLCLK && APP.with_borrow(|a| a.video.is_some()) { full_screen(hwnd); return LRESULT(0) }
                if msg == WM_LBUTTONDBLCLK && APP.with_borrow(|a| a.edit.is_none()) {
                    APP.with_borrow_mut(|a| if let Some(s) = a.size() {
                        let (w, o) = (a.win(), a.bars().area());
                        if a.view.zoom.is_some() { a.view = View::default() } else { a.view.zoom_to((x - o.x, y - o.y), 1.0, s, w) }
                    });
                    title(hwnd);
                    redraw();
                    return LRESULT(0);
                }
                SetCapture(hwnd);
                APP.with_borrow_mut(|a| {
                    let (near, pic) = (12.0 * a.bars().scale, a.place());
                    if let (Some(e), Some((_, pic))) = (&mut a.edit, pic) && e.cropping { e.grab = e.sides(pic, x, y, near) }
                    a.drag = Some((x, y));
                });
            }
            WM_MOUSEMOVE => {
                let (x, y) = point();
                let mut e = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
                let _ = TrackMouseEvent(&mut e);
                if APP.with_borrow_mut(|a| { let full = a.windowed.is_some() && a.mouse != (x, y); full && !std::mem::replace(&mut a.float, true) && a.video.is_some() }) { redraw() }
                if APP.with_borrow(|a| a.windowed.is_some()) { SetTimer(Some(hwnd), TIMER_IDLE, 2500, None); }
                if let Some(id) = APP.with_borrow(|a| a.pressed).filter(|i| i.is_slider()) { slide(hwnd, id, x); return LRESULT(0) }
                let (moved, over, cursor) = APP.with_borrow_mut(|a| {
                    let before = std::mem::replace(&mut a.mouse, (x, y));
                    let id = a.under(x, y);
                    let mut again = id != a.hover || (a.lines.is_some() && before != a.mouse);
                    let over = id != a.hover;
                    if over { (a.hover, a.tip) = (id, false) }
                    let (scale, place, size, w) = (a.bars().scale, a.place(), a.size(), a.win());
                    let mut cursor = None;
                    if let (Some(e), Some((_, pic))) = (&mut a.edit, place) && e.cropping && id.is_none() {
                        cursor = match if a.drag.is_some() { e.grab } else { e.sides(pic, x, y, 12.0 * scale) } { 1 | 4 => Some(IDC_SIZEWE), 2 | 8 => Some(IDC_SIZENS), 3 | 12 => Some(IDC_SIZENWSE), 6 | 9 => Some(IDC_SIZENESW), 15 => Some(IDC_SIZEALL), _ => None };
                        if let (Some((px, py)), true) = (a.drag, e.grab != 0) {
                            e.drag((x - px) / pic.w, (y - py) / pic.h);
                            a.drag = Some((x, y));
                            return (true, over, cursor);
                        }
                    }
                    if let (Some((px, py)), Some(s)) = (a.drag, size) && (x, y) != (px, py) {
                        a.drag = Some((x, y));
                        a.view.pan((x - px, y - py), s, w);
                        again = true;
                    }
                    (again, over, cursor)
                });
                if over { SetTimer(Some(hwnd), TIMER_TIP, 600, None); }
                if let Some(c) = cursor { SetCursor(LoadCursorW(None, c).ok()); }
                if moved { redraw() }
            }
            WM_LBUTTONUP => {
                let (x, y) = point();
                let mut volume = false;
                let id = APP.with_borrow_mut(|a| {
                    a.drag = None;
                    if let Some(e) = &mut a.edit { e.grab = 0 }
                    // let go: exactly there
                    if let (Some(t), Some(v)) = (a.pulled.take(), &mut a.video) { v.seek(t * v.length(), false) }
                    let p = a.pressed.take();
                    volume = p == Some(Id::Volume);
                    p.filter(|_| a.under(x, y) == p)
                });
                let _ = ReleaseCapture();
                redraw();
                if volume { remember() }
                if let Some(id) = id { pressed(hwnd, id) }
            }
            WM_CAPTURECHANGED => APP.with_borrow_mut(|a| (a.drag, a.pressed) = (None, None)),
            WM_XBUTTONUP => { step(hwnd, if wp.0 >> 16 == 1 { -1 } else { 1 }); return LRESULT(1) }
            WM_CONTEXTMENU => menu(hwnd, lp),
            WM_ACTIVATE if wp.0 & 0xFFFF == 0 => if APP.with_borrow_mut(|a| a.menu.take()).is_some() { redraw() },
            WM_DROPFILES => {
                let d = HDROP(wp.0 as _);
                let mut buf = vec![0u16; DragQueryFileW(d, 0, None) as usize + 1];
                let n = DragQueryFileW(d, 0, Some(&mut buf)) as usize;
                DragFinish(d);
                if n > 0 { open(hwnd, OsString::from_wide(&buf[..n]).into()) }
            }
            WM_DESTROY => {
                stop_slides(hwnd);
                drop(APP.with_borrow_mut(|a| a.video.take()));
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
