//! The window: keys, mouse, lists, questions, full screen, slide show. How it looks is in ui/draw.rs, where everything is in bars.rs.
mod draw;
mod frame;
use crate::{
    APP_NAME, ai, album, anim, bars::{self, Act, Does, From, Id, Input, Kind, R}, decode, early::Early, edit::{self, Edit}, gpu::{self, Picture, Scene, Surface},
    loader, motion::{self, Clock, Fade, Flight, Hand, Pose, Spring}, setup, thumbs, tools, trace, video::{self, Player}, view::{self, Mat, View}, wide,
};
use std::{
    cell::{Cell, RefCell}, ffi::OsString, os::windows::ffi::OsStringExt, path::{Path, PathBuf},
    sync::{Arc, atomic::Ordering::Relaxed}, time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::*,
        Graphics::{Dwm::{DWMWA_TRANSITIONS_FORCEDISABLED, DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute}, Gdi::*},
        System::{
            Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoTaskMemFree}, DataExchange::*, LibraryLoader::GetModuleHandleW, Memory::*, Ole::{CF_DIB, CF_HDROP, CF_UNICODETEXT},
            Power::{ES_CONTINUOUS, ES_DISPLAY_REQUIRED, SetThreadExecutionState},
        },
        UI::{HiDpi::{GetDpiForSystem, GetDpiForWindow}, Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*},
    },
    core::*,
};

const WM_FILES: u32 = WM_APP + 2; // lparam = Box<(u32, Vec<PathBuf>)>
const WM_SURFACE: u32 = WM_APP + 4; // lparam = Box<Surface>
const WM_RUN: u32 = WM_APP + 5; // lparam = Box<Later>
const WM_MOUSELEAVE: u32 = 0x02A3;
const EM_SETSEL: u32 = 0x00B1;
const TIMER_SLIDE: usize = 1;
const TIMER_GRAPHICS: usize = 2;
const TIMER_TOAST: usize = 3;
const TIMER_TIP: usize = 4;
const TIMER_IDLE: usize = 5;
const TIMER_FRAME: usize = 6;
const TIMER_OPENING: usize = 7;
const TIMER_FIRST: usize = 8;
const SLIDE_MS: u32 = 5000;
const NO_SOUND: &str = "This video has no sound";
/// The mouse rests for so long: the controls go.
const IDLE_MS: u32 = 2000;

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
    /// In place of a picture: what happened, why, and what can be done about it (a button, and the address it opens).
    note: String,
    why: String,
    help: Option<(&'static str, String)>,
    view: View,
    turns: u8,
    surface: Option<Surface>,
    graphics: bool, // the surface is being made, or was
    early: Option<Early>, // on screen until the surface is there and the picture on it
    win: (u32, u32),
    large: bool, // as large as it can be beside the taskbar
    title: String,
    windowed: Option<(i32, WINDOWPLACEMENT)>, // full screen: the frame and place to go back to
    slides: bool,
    scale: f64, // 1 at 96 dots per inch
    strip: bool,
    info: bool,
    pin: bool, // the controls stay
    facts: Option<(PathBuf, tools::Facts)>,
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
    awake: bool,         // the screen is kept on
    list: Option<List>,
    programs: Vec<(String, IAssocHandler)>,
    question: Option<Question>,
    /// Who opens each of setup::KINDS, when that was asked; and whether the card that says so is open.
    owners: Option<Vec<Option<String>>>,
    offer: bool,
    renaming: Option<HWND>,
    hover: Option<Id>,
    pressed: Option<Id>,
    focus: Option<Id>, // chosen with the Tab key
    mouse: (f64, f64),
    still: (i32, i32), // where the mouse was on the screen: Windows also speaks of it when it has not moved
    grab: Option<(f64, f64)>, // a side of the crop is held
    hold: Option<Hold>,
    wheel: f64, // what fine steps over the strip have come to
    by_mouse: bool,
    asked: Option<Instant>, // when the picture that is not on screen yet was asked for

    // what moves, and how
    clock: Clock,
    frame: f64, // of the screen, in seconds
    pace: f64,  // 1; 0 for the checks, where everything is there at once
    calm: bool, // the user wants no movement: things only fade
    see: Option<Flight>,
    /// The next change of the photo's place is one to be seen: how long it takes.
    smooth: Option<f64>,
    pull: (f64, f64), // how far the photo is pulled over its edge
    room: [Spring; 4], // what it is seen in: left, top, right, bottom
    reel: Spring,
    chrome: Fade, // the controls
    side: Fade,   // the details
    tools: Fade,  // the editor
    docked: Fade, // the dock has the buttons of the editor
    offered: Fade,
    said: Fade,
    words: String, // in the message that is seen
    dim: Fade,     // the question
    left: Option<List>, // a list on its way out
    tip: (Option<Id>, Fade),
    tipped: Option<Instant>, // the last name went
    hots: Vec<(Id, Fade)>,
    push: Option<(Id, Fade)>,
    drawn: Option<(Arc<Picture>, Mat)>,
    /// The photo that was there, melting into the one that is.
    before: Option<(Arc<Picture>, Was, Fade)>,
    /// Where things are whose place depends on their text: found out when they are drawn.
    spots: RefCell<Vec<(Id, R)>>,
    cards: RefCell<Vec<R>>,
    name_at: Cell<R>,
}

/// Where the photo lies that melts away: where it was; or, when the one that comes was made of it, always under that one, with this many turns.
#[derive(Clone, Copy)]
enum Was { There(Mat), Along(u8) }

/// The photo in the hand.
struct Hold { from: (f64, f64), hand: Hand, /** Its middle when it was taken; None as long as the hand has hardly moved. */ at: Option<(f64, f64)> }

/// An entry of a list as it is now.
struct Row { icon: char, name: String, key: &'static str, does: Does, /** What is so already. */ on: bool }
/// A list that is open.
struct List { rows: Vec<Option<Row>>, wide: f64, from: From, sel: Option<usize>, show: Fade, /** The one that is open beside it, and the entry it belongs to. */ sub: Option<(usize, Box<List>)>, /** The button it belongs to. */ of: Option<Act> }
impl List { fn laid(&self, b: &Input) -> bars::List { bars::list(&self.rows.iter().map(Option::is_some).collect::<Vec<_>>(), self.wide, self.from, b.win, b.scale) } }

/// What has to be answered before anything else goes on.
enum Question { Size(Resize), Ask(Ask) }
type Then = Box<dyn FnOnce(HWND)>;
struct Ask { title: &'static str, text: &'static str, yes: &'static str, no: &'static str, then: Option<Then>, sel: Option<bool> }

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
            win: (self.win.0.max(1) as f64, self.win.1.max(1) as f64), scale: if self.scale > 0.0 { self.scale } else { 1.0 }, empty: self.files.is_empty(), full: self.windowed.is_some(), large: self.large,
            edit: self.edit.is_some(), strip: self.strip, info: self.info, pin: self.pin, video: self.path().is_some_and(|p| video::is_video(p)),
            idx: self.idx, count: self.files.len(), listing: self.listing, reel: self.reel.v, beside: (self.side.v, self.tools.v),
        }
    }
    /// Until the graphics card can be used the picture is made for exactly the space it has in this window.
    fn ask_early(&self) {
        let b = self.bars();
        let r = Input { empty: false, listing: b.listing || b.empty, ..b }.area();
        *loader::EARLY_SIZE.lock().unwrap_or_else(|e| e.into_inner()) = (r.w as u32, r.h as u32);
    }
    /// The space for the picture.
    fn win(&self) -> (f64, f64) { let a = self.bars().area(); (a.w, a.h) }
    fn turns(&self) -> u8 { self.edit.map_or(self.turns, |e| e.turns) }
    /// Size of the picture as it is seen.
    fn size(&self) -> Option<(f64, f64)> {
        self.pic.as_ref().map(|p| view::turned(p.orientation, self.turns(), p.full.0 as f64, p.full.1 as f64).1)
    }
    /// Its zoom, and where it is in the window when it has arrived there.
    fn place(&self) -> Option<(f64, R)> {
        let (size, a) = (self.size()?, self.bars().area());
        let (z, x, y) = self.view.place(size, (a.w, a.h));
        // whole pixels: at 100 % each one of the picture is one of the screen
        Some((z, R::new((a.x + x).round(), (a.y + y).round(), size.0 * z, size.1 * z)))
    }
    fn goal(&self) -> Option<Pose> {
        let (zoom, r) = self.place()?;
        let (x, y) = r.middle();
        Some(Pose { zoom, x, y, turn: motion::nearest(self.see.map_or(0.0, |s| s.goal().turn), self.turns()) })
    }
    /// Where it is on the screen now.
    fn seen(&self) -> Option<R> {
        let (at, size) = (self.see?.now(), self.size()?);
        let (w, h) = (size.0 * at.zoom, size.1 * at.zoom);
        Some(R::new(at.x + self.pull.0 - w / 2.0, at.y + self.pull.1 - h / 2.0, w, h))
    }
    /// What it is seen in now.
    fn room(&self) -> R { let [l, t, r, b] = self.room.map(|s| s.v.round()); R::new(l, t, r - l, b - t) }
    /// From the picture's stored pixels to the screen.
    fn laid(&self, p: &Picture) -> Option<Mat> {
        let (see, r) = (self.see?, self.seen()?);
        let (m, _) = view::placed(p.orientation, self.turns(), self.edit.is_some_and(|e| e.flip), p.full.0 as f64, p.full.1 as f64);
        let (at, (x, y)) = (see.now(), r.middle());
        let m = m.then(Mat::scale(at.zoom, at.zoom)).then(Mat::shift(r.x, r.y));
        let more = (at.turn - see.goal().turn).to_radians();
        Some(if more == 0.0 { m } else { m.then(Mat::shift(-x, -y)).then(Mat::turn(more)).then(Mat::shift(x, y)) })
    }

    /// The same for the one that melts away.
    fn laid_before(&self) -> Option<(&Arc<Picture>, Mat, f64)> {
        let (p, was, f) = self.before.as_ref()?;
        let m = match *was { Was::There(m) => m, Was::Along(turns) => {
            let (r, (m, size)) = (self.seen()?, view::placed(p.orientation, turns, false, p.full.0 as f64, p.full.1 as f64));
            m.then(Mat::scale(r.w / size.0, r.h / size.1)).then(Mat::shift(r.x, r.y))
        } };
        Some((p, m, f.v))
    }

    fn time(&self, t: f64) -> f64 { t * self.pace }
    /// The photo goes to its next place instead of being there.
    fn glide(&mut self) { if !self.calm && self.pace > 0.0 { self.smooth = Some(self.time(motion::GLIDE)) } }
    fn run_film(&mut self, glide: bool) { let to = self.idx as f64; if glide && !self.calm && self.pace > 0.0 { self.reel.go(to, self.time(motion::GLIDE)) } else { self.reel.set(to) } }
    /// How far this button is lit by the mouse; and how far it is pressed.
    fn hot(&self, id: Id) -> f64 { self.hots.iter().find(|h| h.0 == id).map_or(0.0, |h| h.1.v) }
    fn down(&self, id: Id) -> f64 { self.push.filter(|p| p.0 == id).map_or(0.0, |p| p.1.v) }

    /// Everything goes on by `dt` seconds. True: something moves still.
    fn advance(&mut self, dt: f64) -> bool {
        // where the photo should be now, and whether it goes there or simply is there
        let smooth = self.smooth.take();
        self.view.fill = self.windowed.is_some() && self.bars().video;
        if let Some(goal) = self.goal() {
            match (&mut self.see, smooth) {
                (Some(s), Some(t)) => if goal != s.goal() { s.go(goal, t) },
                (Some(s), None) => if goal != s.goal() { *s = Flight::at(goal) },
                (none, _) => *none = Some(Flight::at(Pose { turn: self.turns as f64 * 90.0, ..goal })),
            }
        } else { self.see = None }
        // its room goes along, or its edges would be cut off before it is smaller
        let r = self.bars().area();
        for (s, to) in self.room.iter_mut().zip([r.x, r.y, r.x + r.w, r.y + r.h]) {
            match smooth { Some(t) if self.see.is_some() => if s.to != to { s.go(to, t) }, _ => if s.to != to { s.set(to) } }
        }
        let (card, hide, press) = (self.time(motion::CARD), self.time(motion::SHOW), self.time(motion::PRESS));
        self.side.turn(self.info && self.edit.is_none() && !self.files.is_empty(), if self.info { card } else { hide });
        self.tools.turn(self.edit.is_some(), if self.edit.is_some() { card } else { hide });
        // when none was there, only the new one comes
        self.docked.turn(self.edit.is_some(), if !self.chrome.seen() { 0.0 } else if self.edit.is_some() { card } else { hide });
        self.offered.turn(self.offer, if self.offer { card } else { hide });
        let words = if self.toast.is_empty() { &self.busy } else { &self.toast };
        if !words.is_empty() && *words != self.words { self.words = words.clone() }
        self.said.turn(!words.is_empty(), if words.is_empty() { hide } else { self.time(0.2) });

        let mut moves = self.see.as_mut().is_some_and(|s| s.step(dt));
        moves |= self.reel.step(dt, 0.002);
        for s in &mut self.room { moves |= s.step(dt, 0.5) }
        for f in [&mut self.chrome, &mut self.side, &mut self.tools, &mut self.docked, &mut self.offered, &mut self.said, &mut self.dim, &mut self.tip.1] { moves |= f.step(dt) }
        for h in &mut self.hots { h.1.turn(self.hover == Some(h.0), press); moves |= h.1.step(dt) }
        self.hots.retain(|h| h.1.seen() || h.1.on());
        if let Some(p) = &mut self.push { p.1.turn(self.pressed == Some(p.0), press); moves |= p.1.step(dt); if !p.1.seen() && !p.1.on() { self.push = None } }
        for l in [&mut self.list, &mut self.left].into_iter().flatten() {
            moves |= l.show.step(dt);
            if let Some((_, sub)) = &mut l.sub { moves |= sub.show.step(dt) }
        }
        self.left = self.left.take().filter(|l| l.show.seen());
        if let Some(b) = &mut self.before { moves |= b.2.step(dt) }
        self.before = self.before.take().filter(|b| b.2.seen());
        if !self.dim.seen() && !self.dim.on() { self.question = None }
        moves
    }

    /// The video on the screen has no sound in it: then it is not the loudspeakers.
    fn silent(&self) -> bool { self.shown.as_ref() == self.path() && self.video.as_ref().is_some_and(|v| !v.has_sound()) }
    /// Without a photo there is nothing to turn, and after the last one no next one.
    fn can(&self, what: Act) -> bool {
        match what {
            Act::Prev => self.idx > 0 || self.slides,
            Act::Next => self.idx + 1 < self.files.len() || self.slides,
            Act::Right | Act::Left | Act::Closer | Act::Farther | Act::ZoomMenu | Act::Play | Act::Save => self.pic.is_some(),
            Act::Mute => !self.silent(),
            Act::Update => setup::updates(),
            _ => !for_pictures(what) || self.pic.is_some() && !self.bars().video,
        }
    }
    /// Everything that can be pressed now, and where it is.
    fn things(&self) -> Vec<(Id, R)> {
        let mut v = self.spots.borrow().clone();
        let b = self.bars();
        if self.chrome.on() || b.empty { v.extend(b.items().into_iter().map(|i| (i.id, if let Id::Thumb(_) = i.id { R { h: i.r.h + 22.0 * b.scale, ..i.r } } else { i.r }))) }
        v
    }
    fn under(&self, x: f64, y: f64) -> Option<Id> { self.things().into_iter().find(|i| i.1.has(x, y)).map(|i| i.0) }
    /// Nothing floats here: it is the photo's.
    fn free(&self, x: f64, y: f64) -> bool {
        let b = self.bars();
        !self.cards.borrow().iter().any(|r| r.has(x, y)) && !((self.chrome.on() || b.empty) && b.sheets().iter().any(|r| r.has(x, y)))
    }
    /// The mouse rests: nobody needs the controls.
    fn may_rest(&self) -> bool {
        !self.pin && self.edit.is_none() && self.list.is_none() && self.question.is_none() && self.pressed.is_none() && self.hold.is_none() && self.focus.is_none() && self.renaming.is_none()
            && self.pic.is_some() && self.free(self.mouse.0, self.mouse.1)
    }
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

/// The same, from any thread.
pub(crate) fn say(hwnd: isize, words: String) {
    let f: Later = Box::new(move |hwnd| toast(hwnd, words));
    let ptr = Box::into_raw(Box::new(f));
    if unsafe { PostMessageW(Some(HWND(hwnd as _)), WM_RUN, WPARAM(0), LPARAM(ptr as isize)) }.is_err() { drop(unsafe { Box::from_raw(ptr) }) }
}

/// What is being worked on, and how far it is; nothing: it is done. From any thread.
pub(crate) fn busy(hwnd: isize, words: String) {
    let f: Later = Box::new(move |hwnd| { APP.with_borrow_mut(|a| a.busy = words); redraw(hwnd) });
    let ptr = Box::into_raw(Box::new(f));
    if unsafe { PostMessageW(Some(HWND(hwnd as _)), WM_RUN, WPARAM(0), LPARAM(ptr as isize)) }.is_err() { drop(unsafe { Box::from_raw(ptr) }) }
}

/// The question whether this should be the program for pictures; `who` opens them now. From any thread.
pub(crate) fn offer(hwnd: isize, who: Vec<Option<String>>) {
    let f: Later = Box::new(move |hwnd| {
        // not in the middle of something
        if APP.with_borrow_mut(|a| { let free = a.edit.is_none() && a.windowed.is_none() && a.question.is_none() && !a.files.is_empty(); if free { (a.owners, a.offer) = (Some(who), true) } free }) { redraw(hwnd) }
    });
    let ptr = Box::into_raw(Box::new(f));
    if unsafe { PostMessageW(Some(HWND(hwnd as _)), WM_RUN, WPARAM(0), LPARAM(ptr as isize)) }.is_err() { drop(unsafe { Box::from_raw(ptr) }) }
}

/// Who opens pictures now, for the card that is open or is to be opened.
fn ask_owners(hwnd: HWND, open: bool) {
    work(hwnd, setup::owners, move |hwnd, who| {
        APP.with_borrow_mut(|a| { a.owners = Some(who); a.offer |= open && !a.files.is_empty() });
        redraw(hwnd);
    });
}

/// A few words over the picture, for a moment.
fn toast(hwnd: HWND, s: impl Into<String>) {
    let n = APP.with_borrow_mut(|a| { a.toast = s.into(); trace::event(&format!("says {}", a.toast)); a.toast.chars().count() });
    unsafe { SetTimer(Some(hwnd), TIMER_TOAST, 2000 + 35 * n as u32, None); }
    redraw(hwnd);
}

pub fn run(arg: Option<PathBuf>) {
    if setup::asked(arg.as_ref().and_then(|a| a.to_str())) { return }
    trace::event("main");
    // the picture is on its way before there is a window
    loader::start();
    let path = arg.map(|p| std::path::absolute(&p).unwrap_or(p));
    let screen = unsafe { GetSystemMetrics(SM_CXSCREEN).max(GetSystemMetrics(SM_CYSCREEN)) } as u32;
    let folder = path.as_ref().is_some_and(|p| p.is_dir());
    let moving = path.as_ref().is_some_and(|p| video::is_video(p));
    if let Some(p) = path.as_ref().filter(|_| !folder && !moving) { loader::show(p, screen) }
    unsafe {
        // the checks may want everything larger than the screen here asks for
        let scale = |dpi: u32| std::env::var("RUSTVIEW_SCALE").ok().filter(|_| trace::on()).and_then(|v| v.parse().ok()).unwrap_or(dpi as f64 / 96.0);
        let dpi = GetDpiForSystem() as i32;
        let shown = place_file().and_then(|f| std::fs::read_to_string(f.with_file_name("bars.txt")).ok()).unwrap_or_default();
        APP.with_borrow_mut(|a| {
            (a.scale, a.strip, a.info, a.pin) = (scale(dpi as u32), !shown.contains("nostrip"), shown.contains("info"), shown.contains("pin"));
            (a.muted, a.looped) = (shown.contains("muted"), shown.contains("loop"));
            (a.frame, a.pace, a.calm) = (1.0 / 60.0, 1.0, !animated());
            // for the checks everything is there at once, unless movement is what they look at
            if trace::on() { a.pace = std::env::var("RUSTVIEW_MOTION").ok().and_then(|v| v.parse().ok()).unwrap_or(0.0) }
            a.chrome = Fade::at(a.pin);
            a.volume = shown.split_whitespace().find_map(|w| w.strip_prefix("volume=")?.parse().ok()).unwrap_or(1.0f64).clamp(0.0, 1.0);
        });
        let (sw, sh) = (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN));
        let (w, h) = ((1280 * dpi / 96).min(sw * 9 / 10), (800 * dpi / 96).min(sh * 9 / 10));
        let place = saved_place();
        // a camera's preview is there before the window: it is made for the size this one is going to have
        APP.with_borrow_mut(|a| { a.win = frame::inside(place.as_ref(), (w, h), dpi as u32); a.ask_early() });
        let Ok(inst) = GetModuleHandleW(None) else { return };
        let class = wide(APP_NAME);
        let icon = |size| LoadImageW(Some(inst.into()), PCWSTR(1 as _), IMAGE_ICON, GetSystemMetrics(size), GetSystemMetrics(size), LR_SHARED).map(|h| HICON(h.0)).unwrap_or_default();
        let wc = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32, hIcon: icon(SM_CXICON), hIconSm: icon(SM_CXSMICON),
            style: CS_DBLCLKS, lpfnWndProc: Some(proc), hInstance: inst.into(), hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            hbrBackground: CreateSolidBrush(COLORREF(crate::look::CANVAS & 0xFF_FFFF)), lpszClassName: PCWSTR(class.as_ptr()), ..Default::default()
        };
        RegisterClassExW(&wc);
        let Ok(hwnd) = CreateWindowExW(WINDOW_EX_STYLE(0), wc.lpszClassName, wc.lpszClassName, WS_OVERLAPPEDWINDOW, (sw - w) / 2, (sh - h) / 2, w, h, None, None, Some(inst.into()), None) else { return };
        frame::begin(hwnd);
        let dark = BOOL(1);
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, (&raw const dark).cast(), 4);
        // Windows would fade the window in for a fifth of a second; later animations (minimize) stay
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_TRANSITIONS_FORCEDISABLED, (&raw const dark).cast(), 4);
        DragAcceptFiles(hwnd, true);
        match path {
            Some(p) => open(hwnd, p),
            None => { APP.with_borrow_mut(|a| (a.note, a.why) = ("Open a photo".into(), "or drop a photo, a video or a folder here".into())); ask_owners(hwnd, false) }
        }
        loader::attach(hwnd);
        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p);
        APP.with_borrow_mut(|a| (a.scale, a.still, a.mouse) = (scale(GetDpiForWindow(hwnd)), (p.x, p.y), (-1.0, -1.0)));
        if let Some(p) = place { let _ = SetWindowPlacement(hwnd, &p); } else { let _ = ShowWindow(hwnd, SW_SHOWNORMAL); }
        trace::event("window");
        // starting the graphics driver holds up the window: it comes after the first picture, or soon in any case
        if folder || moving || APP.with_borrow(|a| a.files.is_empty()) { start_graphics(hwnd) } else { SetTimer(Some(hwnd), TIMER_GRAPHICS, 250, None); }
        setup::started(hwnd.0 as isize);
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).0 > 0 {
            if rename_key(&m) { continue }
            let _ = TranslateMessage(&m);
            DispatchMessageW(&m);
        }
    }
}

/// Windows moves things on this computer: the user has not switched it off, and the picture does not go to another one over a network.
fn animated() -> bool {
    let mut on = BOOL(1);
    unsafe { let _ = SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some((&raw mut on).cast()), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)); }
    on.as_bool() && unsafe { GetSystemMetrics(SM_REMOTESESSION) } == 0
}

/// Somebody has the screen read to them: Windows' own lists and questions can be read, what is drawn here cannot.
fn read_aloud() -> bool {
    let mut on = BOOL(0);
    unsafe { let _ = SystemParametersInfoW(SPI_GETSCREENREADER, 0, Some((&raw mut on).cast()), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)); }
    on.as_bool()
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
        (a.idx, a.listing, a.steps, a.back, a.edit, a.base, a.list) = (0, true, 0, false, None, None, None);
        a.reel.set(0.0);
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
        a.run_film(false);
        if a.files.is_empty() { nothing(a, "No pictures in this folder") }
        Some((first, std::mem::take(&mut a.steps)))
    });
    match step {
        Some((true, _)) => load(hwnd),
        Some((false, 0)) => { title(hwnd); neighbours() }
        Some((false, n)) => go(hwnd, |i, len| i.saturating_add_signed(n).min(len - 1)),
        None => {}
    }
}

/// The window is empty.
fn nothing(a: &mut App, what: &str) { (a.pic, a.shown, a.note, a.why, a.help) = (None, None, what.into(), "Drop a photo, a video or another folder here".into(), None) }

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
        (a.note, a.why) = ("This video cannot be played".into(), why.trim().into());
        a.help = a.why.contains("codec").then(|| ("Look for it in the Store", "ms-windows-store://search/?query=video%20extensions".into()));
    });
    wake(hwnd);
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
        drop(APP.with_borrow_mut(|a| a.video.take()));
        return unplayable(hwnd, e);
    }
    if !shown {
        // the video before, or the picture, stays until the first frame is there
        let first = APP.with_borrow_mut(|a| {
            let Some(p) = a.video.as_mut().and_then(|v| v.frame()) else { return false };
            a.fresh();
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
        format!("{} {} {} {} {} volume={:.2}", word(!a.strip, "nostrip"), word(a.info, "info"), word(a.pin, "pin"), word(a.muted, "muted"), word(a.looped, "loop"), a.volume)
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

impl App {
    /// Another photo takes its place: fitted, as it was stored, and nothing found in it yet.
    fn fresh(&mut self) {
        (self.view, self.turns, self.hold, self.grab, self.edit, self.base, self.lines) = (View::default(), 0, None, None, None, None, None);
        (self.see, self.pull, self.help) = (None, (0.0, 0.0), None);
        self.note.clear();
        self.why.clear();
    }
    /// What is on the screen melts away over what comes next.
    fn melt(&mut self) { if self.pace > 0.0 && let Some((p, m)) = self.drawn.take() { let mut f = Fade::at(true); f.turn(false, self.time(motion::MELT)); self.before = Some((p, Was::There(m), f)) } }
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
                    if a.slides { a.melt() }
                    a.fresh();
                } else if let (Some(z), Some(old)) = (a.view.zoom, &a.pic) {
                    // from the preview to the picture: the same place at the same size on screen
                    a.view.zoom = Some(z * old.full.0 as f64 / p.full.0 as f64);
                }
                // it comes while the one before is on its way somewhere: it goes on there
                if a.see.is_some_and(|s| !s.there()) { a.glide() }
                a.pic = Some(p.clone());
                a.shown = Some(path.clone());
                !p.preview
            }
            Err(e) => {
                if same && a.pic.is_none() { return false }
                // a preview is better than nothing, but only the message says what is wrong
                a.fresh();
                (a.pic, a.shown) = (None, Some(path.clone()));
                (a.note, a.why) = ("This picture cannot be opened".into(), e.why);
                a.help = e.codec.map(|id| ("Get it in the Store", format!("ms-windows-store://pdp/?ProductId={id}")));
                true
            }
        }
    });
    if APP.with_borrow(|a| a.pic.is_none()) { wake(hwnd) }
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
    work(hwnd, move || { let f = tools::facts(&p); (p, f) }, |hwnd, f| {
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
        a.run_film(a.by_mouse);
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
    let (mut early, mut again, mut unseen) = (false, false, false);
    let lost = APP.with_borrow_mut(|a| {
        if a.win.0 == 0 || a.win.1 == 0 { return false }
        let waits = a.pic.is_none() && a.note.is_empty() && !a.files.is_empty();
        if a.surface.is_none() || waits {
            if let Some(e) = &a.early {
                let b = a.bars();
                e.draw(hwnd, b.area(), b.win);
                trace::event("early shown");
                early = true;
                return false;
            }
            // nothing to show yet: a first empty frame would only cover what is drawn without the graphics card
            if a.surface.is_none() || a.shown.is_none() { return false }
        }
        a.early = None;
        if a.shown.as_ref() == a.files.get(a.idx) && let Some(v) = &mut a.video {
            if let Some(p) = v.frame() { a.pic = Some(p) }
            again = v.moving();
        }
        let Some(mut s) = a.surface.take() else { return false };
        s.ready();
        let begun = Instant::now();
        let moved = a.clock.runs();
        let dt = a.clock.tick(begun, a.frame);
        let moves = a.advance(dt);
        if !moves { a.clock.stop() }
        again |= moves;
        let b = a.bars();
        if (a.chrome.seen() || a.chrome.on()) && b.strip().is_some() {
            let mut v: Vec<usize> = b.items().iter().filter_map(|i| if let Id::Thumb(n) = i.id { Some(n) } else { None }).collect();
            v.sort_by_key(|n| n.abs_diff(a.idx));
            thumbs::want(v.into_iter().map(|n| a.files[n].clone()).collect());
        }
        let place = a.pic.clone().and_then(|p| { let m = a.laid(&p)?; Some((p, m)) });
        // the photo itself moves, or its light does: then a frame has to be quick
        let quick = a.see.is_some_and(|s| !s.there()) || a.hold.is_some() || a.pull != (0.0, 0.0) || matches!(a.pressed, Some(Id::Adjust(_)));
        let app = &*a;
        let r = s.resize(a.win).and_then(|()| s.draw(Scene {
            pic: place.as_ref().map(|(p, m)| (p, *m)), before: a.laid_before(), area: a.room(), colours: a.edit.and_then(|e| edit::matrix(e.adjust)),
            check: a.base.as_ref().and(a.seen()), moves: quick, over: &|p| draw::over(p, app, &b),
        }, false));
        if trace::on() && (moves || moved) && let Some(see) = a.see {
            let p = see.now();
            trace::event(&format!("moves zoom {:.5} x {:.2} y {:.2} turn {:.2} reel {:.3} chrome {:.3} frames {:.0}", p.zoom, p.x, p.y, p.turn, a.reel.v, a.chrome.v, dt / a.frame));
        }
        unseen = !s.seen && !trace::on(); // the checks look at a desktop that is not shown
        if trace::on() && let Some((p, _)) = &place && r.is_ok() {
            trace::event(&format!("drawn in {:.1}", begun.elapsed().as_secs_f64() * 1000.0));
            if a.shown.as_ref() == a.files.get(a.idx) {
                trace::event(if p.preview { "preview shown" } else { "picture shown" });
                if !p.preview && let Some(t) = a.asked.take() { trace::event(&format!("step took {:.1}", t.elapsed().as_secs_f64() * 1000.0)) }
            }
        }
        a.drawn = place;
        if again && r.is_ok() && !unseen { s.pace(begun, a.frame) }
        a.surface = Some(s);
        r.is_err()
    });
    if early { start_graphics(hwnd) }
    if APP.with_borrow(|a| a.video.is_some() || a.awake) { stay_awake(again || APP.with_borrow(|a| a.slides)) }
    if again && !lost {
        // the next frame is asked for right after this one, and Windows sends timers only when nothing is to be drawn: they get their turn here
        let mut m = MSG::default();
        while unsafe { PeekMessageW(&mut m, Some(hwnd), WM_TIMER, WM_TIMER, PM_REMOVE) }.as_bool() { unsafe { DispatchMessageW(&m); } }
        // nobody can see it: there is no hurry
        if unseen { unsafe { SetTimer(Some(hwnd), TIMER_FRAME, 100, None); } } else { redraw(hwnd) }
    }
    if lost {
        // the graphics driver was reset or updated: begin again with a new device
        drop(APP.with_borrow_mut(|a| { (a.surface, a.pic, a.shown) = (None, None, None); a.video.take() }));
        gpu::forget();
        loader::reset();
        thumbs::forget(None);
        make_surface(hwnd);
        load(hwnd);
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
        VK_O if ctrl => Act::Open,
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
        VK_F2 => Act::Rename,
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
        redraw(hwnd);
    };
    // the same, and it is seen how the photo gets there
    let smoothly = |f: &dyn Fn(&mut App)| change(&|a| { f(a); a.glide() });
    let zoom = |k: f64| smoothly(&|a| if let Some(s) = a.size() { let w = a.win(); a.view.zoom_by((w.0 / 2.0, w.1 / 2.0), k, s, w) });
    let editing = APP.with_borrow(|a| a.edit.is_some());
    let edit = |f: &dyn Fn(&mut Edit)| change(&|a| if let Some(e) = &mut a.edit { f(e) });
    match what {
        Act::Min => return unsafe { let _ = ShowWindow(hwnd, SW_MINIMIZE); },
        Act::Max => return unsafe { let _ = PostMessageW(Some(hwnd), WM_SYSCOMMAND, WPARAM(if IsZoomed(hwnd).as_bool() { SC_RESTORE } else { SC_MAXIMIZE } as usize), LPARAM(0)); },
        Act::Shut => return unsafe { let _ = PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0)); },
        Act::Close if APP.with_borrow_mut(|a| a.focus.take()).is_some() => return redraw(hwnd),
        _ => {}
    }
    if editing {
        match what {
            Act::Right | Act::Left => smoothly(&|a| if let Some(e) = &mut a.edit { e.turn(what == Act::Right) }),
            Act::FlipH => edit(&|e| e.flip_h()),
            Act::FlipV => edit(&|e| e.flip_v()),
            Act::Crop => edit(&|e| e.cropping = !e.cropping),
            Act::Reset => smoothly(&|a| if let Some(e) = &mut a.edit { *e = Edit { cropping: e.cropping, ..Default::default() } }),
            Act::Close | Act::Cancel | Act::Edit => leave_edit(hwnd),
            Act::Save => save(hwnd),
            Act::Copy => copy_edited(hwnd),
            Act::Closer => zoom(1.25),
            Act::Farther => zoom(0.8),
            Act::Fit => smoothly(&|a| a.view = View::default()),
            Act::ActualSize => smoothly(&|a| a.view = View { zoom: Some(1.0), ..View::default() }),
            _ => {}
        }
        return;
    }
    let path = APP.with_borrow(|a| a.path().cloned());
    if path.as_ref().is_some_and(|p| video::is_video(p)) && for_pictures(what) { return toast(hwnd, "That is for pictures, not for videos") }
    match what {
        Act::Play => { on_video(|v| v.play_or_pause()); redraw(hwnd) }
        Act::Mute if APP.with_borrow(App::silent) => toast(hwnd, NO_SOUND),
        Act::Mute => { let (v, m) = APP.with_borrow(|a| (a.volume, a.muted)); if m && v == 0.0 { sound(hwnd, 0.5, false) } else { sound(hwnd, v, !m) } remember() }
        Act::Loop => { APP.with_borrow_mut(|a| { a.looped = !a.looped; if let Some(v) = &a.video { v.again(a.looped && !a.slides) } }); remember(); redraw(hwnd) }
        Act::Close if APP.with_borrow(|a| a.lines.is_some()) => change(&|a| a.lines = None),
        Act::Close if APP.with_borrow(|a| a.offer) => change(&|a| a.offer = false),
        Act::Close if full => full_screen(hwnd),
        Act::Close => unsafe { let _ = DestroyWindow(hwnd); },
        Act::FullScreen => full_screen(hwnd),
        Act::Slides => slides(hwnd),
        Act::Next => step(hwnd, 1),
        Act::Prev => step(hwnd, -1),
        Act::First => go(hwnd, |_, _| 0),
        Act::Last => go(hwnd, |_, n| n - 1),
        Act::ActualSize => smoothly(&|a| a.view = View { zoom: Some(1.0), ..View::default() }),
        Act::Fit => smoothly(&|a| a.view = View::default()),
        Act::Right | Act::Left => smoothly(&|a| (a.turns, a.view, a.lines) = ((a.turns + if what == Act::Right { 1 } else { 3 }) % 4, View::default(), None)),
        Act::Closer => zoom(1.25),
        Act::Farther => zoom(0.8),
        Act::Copy => copy(hwnd),
        Act::Delete => delete(hwnd),
        Act::Strip | Act::Info | Act::Pin => {
            smoothly(&|a| match what { Act::Strip => a.strip = !a.strip, Act::Info => a.info = !a.info, _ => a.pin = !a.pin });
            if what != Act::Info { wake(hwnd) }
            if what == Act::Pin { toast(hwnd, if APP.with_borrow(|a| a.pin) { "The controls stay, the photo fits between them" } else { "The controls go when the mouse rests" }) }
            facts(hwnd);
            remember();
        }
        Act::More => list_at(hwnd, Act::More, Kind::More),
        Act::OpenWith => list_at(hwnd, Act::OpenWith, Kind::With),
        Act::ZoomMenu => list_at(hwnd, Act::ZoomMenu, Kind::Zoom),
        Act::CutOut => think(hwnd, Tool::CutOut),
        Act::Larger(n) => think(hwnd, Tool::Larger(n as usize)),
        Act::Text => find_text(hwnd),
        Act::Open => {
            com();
            if let Some(p) = tools::ask_what(hwnd, path.as_ref().and_then(|p| p.parent())) { open(hwnd, p) }
        }
        Act::Rename => rename(hwnd),
        Act::Default => ask_owners(hwnd, true),
        Act::Settings => work(hwnd, setup::choose_default, |_, ()| {}),
        Act::NotNow => change(&|a| a.offer = false),
        Act::Update => update(hwnd, true),
        Act::Help => if let Some((_, at)) = APP.with_borrow(|a| a.help.clone()) { unsafe { ShellExecuteW(None, w!("open"), PCWSTR(wide(at).as_ptr()), None, None, SW_SHOWNORMAL) }; },
        Act::Edit => {
            if !path.as_ref().is_some_and(|p| tools::editable(p)) { return toast(hwnd, "Animations cannot be edited here") }
            if APP.with_borrow(|a| a.pic.is_none() || a.shown.as_ref() != a.path()) { return }
            if full { full_screen(hwnd) }
            smoothly(&|a| (a.edit, a.view, a.lines, a.offer) = (Some(Edit { turns: a.turns, ..Default::default() }), View::default(), None, false));
            wake(hwnd);
        }
        Act::Crop | Act::FlipH | Act::FlipV | Act::Reset | Act::Cancel | Act::Min | Act::Max | Act::Shut => {}
        Act::Save => {
            let Some((p, turns)) = path.zip(APP.with_borrow(|a| Some(a.turns))) else { return };
            com();
            if let Some(to) = tools::ask_where(hwnd, &p, "", turns == 0) { save_as(hwnd, p, to, Edit { turns, ..Default::default() }, None, None) }
        }
        Act::Resize => {
            if !path.as_ref().is_some_and(|p| tools::editable(p)) { return toast(hwnd, "Animations cannot be resized here") }
            if full { full_screen(hwnd) }
            change(&|a| if let (Some(full), Some(p)) = (a.size(), &a.pic) && !p.preview {
                a.question = Some(Question::Size(Resize { text: [format!("{:.0}", full.0), format!("{:.0}", full.1)], full, linked: true, field: 0, fresh: true, sel: None }));
                a.dim.turn(true, a.time(0.2));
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

/// Looks for a new version. From any thread; only one that is there is spoken of.
pub(crate) fn look(hwnd: isize) {
    let f: Later = Box::new(|hwnd| update(hwnd, false));
    let ptr = Box::into_raw(Box::new(f));
    if unsafe { PostMessageW(Some(HWND(hwnd as _)), WM_RUN, WPARAM(0), LPARAM(ptr as isize)) }.is_err() { drop(unsafe { Box::from_raw(ptr) }) }
}

/// Looks for a new version, fetches it and asks whether to restart. `asked`: the user wants to know, and is told how far it is and what came of it.
fn update(hwnd: HWND, asked: bool) {
    let h = hwnd.0 as isize;
    if asked { busy(h, "Looking for a new version…".into()) }
    work(hwnd, move || setup::look(&move |p| { if asked { busy(h, format!("Fetching the new version… {p} %")) } true }), move |hwnd, r| {
        if asked { busy(h, String::new()) }
        // not in the middle of something: then it is put in place when the window is closed
        let free = APP.with_borrow(|a| a.edit.is_none() && a.question.is_none() && a.list.is_none() && a.renaming.is_none() && a.windowed.is_none() && a.hold.is_none() && a.busy.is_empty());
        match r {
            Err(_) | Ok(None) if !asked => {}
            Ok(Some(v)) if !free => toast(hwnd, format!("{APP_NAME} {v} is ready. It is put in place when you close this window")),
            Ok(Some(_)) => ask(hwnd, "The new version is ready", "It is put in place when this window is closed. Shall it be closed now, and opened again with the same picture?", "Restart", "Later", |hwnd| {
                let p = APP.with_borrow(|a| a.path().cloned());
                if setup::restart(p.as_deref()) { unsafe { let _ = DestroyWindow(hwnd); } } else { toast(hwnd, "Close the other windows first") }
            }),
            Ok(None) => toast(hwnd, format!("{APP_NAME} {} is the newest version", env!("CARGO_PKG_VERSION"))),
            Err(e) => toast(hwnd, e),
        }
    });
}

/// What cannot be done with a video.
fn for_pictures(what: Act) -> bool {
    matches!(what, Act::Edit | Act::CutOut | Act::Larger(_) | Act::Resize | Act::Text | Act::Print | Act::Background | Act::SetLock)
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
    surely(hwnd, |hwnd| {
        let made = APP.with_borrow_mut(|a| { (a.edit, a.view) = (None, View::default()); a.glide(); a.base.take().is_some() });
        if made { load(hwnd) } // the file itself is shown again
        title(hwnd);
        redraw(hwnd);
    })
}

/// Goes on with `then`; first asks, when something was edited and is not saved.
fn surely(hwnd: HWND, then: impl FnOnce(HWND) + 'static) {
    let changed = APP.with_borrow(|a| a.edit.is_some_and(|e| a.base.is_some() || Edit { turns: (e.turns + 4 - a.turns) % 4, ..e }.changed()));
    if !changed { return then(hwnd) }
    // closed from the taskbar: the question has to be seen
    unsafe { if IsIconic(hwnd).as_bool() { let _ = ShowWindow(hwnd, SW_RESTORE); } }
    ask(hwnd, "Leave without saving?", "Your changes will be lost.", "Leave", "Stay", then)
}

/// What the AI can do with a picture.
#[derive(Clone, Copy, PartialEq)]
enum Tool { CutOut, Larger(usize) }

fn think(hwnd: HWND, tool: Tool) {
    if tool == Tool::CutOut && !ai::ready() && APP.with_borrow(|a| a.pic.is_some()) {
        return ask(hwnd, "Get what is needed for this?", "Removing backgrounds needs a model of 170 MB, once, from github.com. Your pictures stay on this computer: only the model is fetched.", "Get it", "Cancel", move |hwnd| think_on(hwnd, tool, true));
    }
    think_on(hwnd, tool, false);
}

fn think_on(hwnd: HWND, tool: Tool, fetch: bool) {
    let Some((path, turns)) = APP.with_borrow(|a| a.path().filter(|p| a.shown.as_ref() == Some(*p) && a.pic.is_some()).map(|p| (p.clone(), a.turns))) else { return };
    if !tools::editable(&path) { return toast(hwnd, "Animations cannot be edited here") }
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
                APP.with_borrow_mut(|a| {
                    // what was made begins where the photo is, and only what is different melts away on the way to the editor
                    let (was, r) = (a.pic.take().map(|p| (p, a.turns)), a.seen());
                    (a.base, a.pic, a.turns, a.edit, a.view, a.lines, a.hold) = (Some(Arc::new(made)), Some(Arc::new(pic)), 0, Some(Edit::default()), View::default(), None, None);
                    if let (Some((p, turns)), true) = (was, a.pace > 0.0) { let mut f = Fade::at(true); f.turn(false, a.time(motion::MELT)); a.before = Some((p, Was::Along(turns), f)) }
                    if let (Some(r), Some(s)) = (r, a.size()) { let (x, y) = r.middle(); a.see = Some(Flight::at(Pose { zoom: r.w / s.0, x, y, turn: 0.0 })) }
                    a.glide();
                });
                wake(hwnd);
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

/// The entries of a list as they are for what is shown now.
fn rows(a: &App, kind: Kind) -> Vec<Option<Row>> {
    let row = |icon, name: &str, key, does, on| Some(Row { icon, name: name.into(), key, does, on });
    let video = a.bars().video;
    let of = |all: &[bars::Entry]| {
        let mut v: Vec<Option<Row>> = Vec::new();
        for e in all {
            let Some((icon, name, key, does)) = *e else { if v.last().is_some_and(Option::is_some) { v.push(None) } continue };
            // what cannot be done with a video, or with a file that is no picture, is not there
            if match does { Does::Do(what) => !a.can(what), Does::Sub(Kind::SetAs | Kind::Larger) => video || a.pic.is_none(), _ => false } { continue }
            let name = match does { Does::Do(Act::Strip) if a.strip => "Hide film strip", Does::Do(Act::Strip) => "Show film strip", Does::Do(Act::Pin) if a.pin => "Hide controls by themselves", _ => name };
            v.push(row(icon, name, key, does, false));
        }
        if v.last().is_some_and(Option::is_none) { v.pop(); }
        v
    };
    match kind {
        Kind::Photo => of(&bars::PHOTO),
        Kind::More => of(&bars::MORE),
        Kind::SetAs => of(&bars::SET_AS),
        Kind::Larger => of(&bars::LARGER),
        Kind::Zoom => {
            let mut v: Vec<_> = bars::ZOOMS.iter().map(|&(z, name, key)| row(' ', name, key, Does::Zoom(z), a.view.zoom.map_or(z == 0.0, |now| (now - z).abs() < 1e-6))).collect();
            v.insert(1, None);
            v
        }
        Kind::With => {
            let mut v: Vec<_> = a.programs.iter().enumerate().map(|(n, p)| row(' ', &p.0, "", Does::With(n), false)).collect();
            if !v.is_empty() { v.push(None) }
            v.push(row(' ', "Another program…", "", Does::With(usize::MAX), false));
            v
        }
    }
}

/// Opens a list. `at_once`: asked for with the keyboard, where nobody waits for it to come.
fn open_list(hwnd: HWND, kind: Kind, from: From, of: Option<Act>, at_once: bool) {
    if kind == Kind::With { find_programs() }
    if read_aloud() { return native_list(hwnd, kind, from) }
    APP.with_borrow_mut(|a| {
        close_list(a);
        let mut show = Fade::default();
        show.turn(true, if at_once { 0.0 } else { a.time(motion::SHOW) });
        a.list = Some(List { rows: rows(a, kind), wide: kind.wide(), from, sel: None, show, sub: None, of });
        (a.hover, a.hold) = (None, None);
        a.tip.1.turn(false, 0.0);
    });
    redraw(hwnd);
}

fn find_programs() {
    let Some(p) = APP.with_borrow(|a| a.path().cloned()) else { return };
    com();
    let mut all = tools::programs(&p);
    all.truncate(8);
    APP.with_borrow_mut(|a| a.programs = all);
}

/// The list of a button; when it is open already it goes.
fn list_at(hwnd: HWND, button: Act, kind: Kind) {
    let at = APP.with_borrow(|a| a.bars().items().into_iter().find(|i| i.id == Id::Do(button)).map(|i| i.r));
    if let Some(r) = at { let quick = !APP.with_borrow(|a| a.by_mouse); open_list(hwnd, kind, From::Button(r), Some(button), quick) }
}

fn close_list(a: &mut App) {
    if let Some(mut l) = a.list.take() {
        if l.sub.as_ref().is_some_and(|s| !s.1.show.on()) { l.sub = None }
        l.show.turn(false, a.time(motion::GONE));
        a.left = Some(l).filter(|l| l.show.seen());
    }
}

/// The right button's list; for the name of the file that of the window.
fn menu(hwnd: HWND, at: LPARAM) {
    let (x, y) = xy(at);
    let mut p = POINT { x, y };
    unsafe { let _ = ScreenToClient(hwnd, &mut p); }
    let keyboard = at.0 == -1;
    if keyboard { p = APP.with_borrow(|a| { let r = a.bars().area(); POINT { x: (r.x + 40.0 * a.scale) as i32, y: (r.y + 64.0 * a.scale) as i32 } }) }
    let (x, y) = (p.x as f64, p.y as f64);
    let (ours, title) = APP.with_borrow(|a| (a.path().is_some() && a.edit.is_none() && a.question.is_none() && a.surface.is_some(), !keyboard && a.windowed.is_none() && !a.free(x, y) && y < bars::TOP * a.scale || a.files.is_empty()));
    if title {
        unsafe {
            let m = GetSystemMenu(hwnd, false);
            let n = TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON, xy(at).0, xy(at).1, None, hwnd, None).0;
            if n != 0 { let _ = PostMessageW(Some(hwnd), WM_SYSCOMMAND, WPARAM(n as usize), LPARAM(0)); }
        }
    } else if ours && (keyboard || APP.with_borrow(|a| a.free(x, y))) { open_list(hwnd, Kind::Photo, From::Mouse(x, y), None, keyboard) }
}

/// The second list of the entry under the mouse, or of the one that was chosen with the keys; the one of another entry goes.
fn open_sub(hwnd: HWND, keyboard: bool) {
    let wants = APP.with_borrow(|a| a.list.as_ref().and_then(|l| {
        let n = l.sel?;
        let sub = match l.rows[n].as_ref()?.does { Does::Sub(k) => Some(k), _ => None };
        (l.sub.as_ref().map(|s| s.0) != sub.map(|_| n)).then_some((n, sub))
    }));
    let Some((n, sub)) = wants else { return };
    if sub == Some(Kind::With) { find_programs() }
    APP.with_borrow_mut(|a| {
        let (b, time) = (a.bars(), if keyboard { 0.0 } else { a.time(motion::TIP) });
        let new = sub.map(|k| (k, rows(a, k)));
        let Some(l) = &mut a.list else { return };
        l.sub = new.and_then(|(k, rows)| {
            let from = From::Row(l.laid(&b).rows[n]?);
            let mut show = Fade::default();
            show.turn(true, time);
            Some((n, Box::new(List { rows, wide: k.wide(), from, sel: None, show, sub: None, of: None })))
        });
    });
    redraw(hwnd);
}

/// An entry was chosen.
fn chosen(hwnd: HWND, does: Does) {
    match does {
        Does::Do(what) => act(hwnd, what),
        Does::Sub(_) => {}
        Does::Zoom(z) => {
            APP.with_borrow_mut(|a| {
                if z == 0.0 { a.view = View::default() } else if let Some(s) = a.size() { let w = a.win(); a.view.zoom_to((w.0 / 2.0, w.1 / 2.0), z, s, w) }
                a.glide();
            });
            title(hwnd);
            redraw(hwnd);
        }
        Does::With(n) => if let Some(p) = APP.with_borrow(|a| a.path().cloned()) {
            let programs = APP.with_borrow_mut(|a| std::mem::take(&mut a.programs));
            open_in(hwnd, programs.get(n), &p);
        },
    }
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

/// The same list as one of Windows' own.
fn native_list(hwnd: HWND, kind: Kind, from: From) {
    fn fill(a: &App, kind: Kind, all: &mut Vec<Does>) -> Option<HMENU> {
        let m = unsafe { CreatePopupMenu() }.ok()?;
        for r in rows(a, kind) {
            let _ = unsafe { match r {
                None => AppendMenuW(m, MF_SEPARATOR, 0, None),
                Some(r) => {
                    let text = wide(format!("{}{}{}", r.name.replace('&', "&&"), if r.key.is_empty() { "" } else { "\t" }, r.key));
                    if let Does::Sub(k) = r.does { fill(a, k, all).map_or(Ok(()), |sub| AppendMenuW(m, MF_POPUP, sub.0 as usize, PCWSTR(text.as_ptr()))) }
                    else { all.push(r.does); AppendMenuW(m, MF_STRING | if r.on { MF_CHECKED } else { MF_UNCHECKED }, all.len(), PCWSTR(text.as_ptr())) }
                }
            } };
        }
        Some(m)
    }
    find_programs();
    let mut all = Vec::new();
    let Some(m) = APP.with_borrow(|a| fill(a, kind, &mut all)) else { return };
    let ((x, y), how) = match from { From::Mouse(x, y) => ((x, y), TPM_TOPALIGN), From::Button(r) | From::Row(r) => ((r.x, r.y), TPM_BOTTOMALIGN) };
    let mut p = POINT { x: x as i32, y: y as i32 };
    let n = unsafe { let _ = ClientToScreen(hwnd, &mut p); TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON | how, p.x, p.y, None, hwnd, None).0 as usize };
    unsafe { let _ = DestroyMenu(m); }
    if let Some(d) = n.checked_sub(1).and_then(|n| all.get(n).copied()) { chosen(hwnd, d) }
}

/// A question with two answers; `then` is done when it is yes.
fn ask(hwnd: HWND, title: &'static str, text: &'static str, yes: &'static str, no: &'static str, then: impl FnOnce(HWND) + 'static) {
    if read_aloud() {
        if unsafe { MessageBoxW(Some(hwnd), PCWSTR(wide(format!("{title}\n\n{text}")).as_ptr()), PCWSTR(wide(APP_NAME).as_ptr()), MB_OKCANCEL | MB_ICONQUESTION) } == IDOK { then(hwnd) }
        return;
    }
    APP.with_borrow_mut(|a| {
        a.question = Some(Question::Ask(Ask { title, text, yes, no, then: Some(Box::new(then)), sel: None }));
        a.dim.turn(true, a.time(0.2));
        (a.hover, a.hold, a.focus) = (None, None, None);
    });
    redraw(hwnd);
}

/// The question is answered.
fn answered(hwnd: HWND, yes: bool) {
    let then = APP.with_borrow_mut(|a| { a.dim.turn(false, a.time(motion::GONE)); if let Some(Question::Ask(q)) = &mut a.question { q.then.take() } else { None } });
    redraw(hwnd);
    if let Some(f) = then.filter(|_| yes) { f(hwnd) }
}

/// While a list or a question is open, mouse and keys are for it. True: the message is dealt with.
fn over_everything(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> bool {
    let (list, size, asks) = APP.try_with(|a| a.try_borrow().map_or((false, false, false), |a| (a.list.is_some(), a.dim.on() && matches!(a.question, Some(Question::Size(_))), a.dim.on() && matches!(a.question, Some(Question::Ask(_)))))).unwrap_or_default();
    if !list && !size && !asks { return false }
    let (x, y) = { let (x, y) = xy(lp); (x as f64, y as f64) };
    match msg {
        WM_MOUSEWHEEL | WM_XBUTTONUP | WM_MOUSELEAVE => true,
        WM_CONTEXTMENU => !list,
        WM_SIZE => { APP.with_borrow_mut(|a| (a.list, a.left) = (None, None)); false }
        WM_MOUSEMOVE if list => { point_at(hwnd, x, y); true }
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK | WM_RBUTTONDOWN if list => {
            let inside = APP.with_borrow(|a| { let b = a.bars(); a.list.as_ref().is_some_and(|l| l.laid(&b).r.has(x, y) || l.sub.as_ref().is_some_and(|s| s.1.laid(&b).r.has(x, y))) });
            if !inside { APP.with_borrow_mut(close_list); redraw(hwnd) }
            true
        }
        WM_LBUTTONUP | WM_RBUTTONUP if list => {
            point_at(hwnd, x, y);
            let does = APP.with_borrow(|a| a.list.as_ref().and_then(|l| match &l.sub { Some((_, s)) if s.sel.is_some() => s.rows[s.sel?].as_ref(), _ => l.rows[l.sel?].as_ref() }.map(|r| r.does)));
            // the button that opened it is let go outside: nothing is chosen yet
            if let Some(d) = does.filter(|d| !matches!(d, Does::Sub(_))) { APP.with_borrow_mut(close_list); redraw(hwnd); chosen(hwnd, d) }
            true
        }
        WM_KEYDOWN | WM_SYSKEYDOWN if list => { list_key(hwnd, VIRTUAL_KEY(wp.0 as u16)); true }
        WM_MOUSEMOVE => {
            APP.with_borrow_mut(|a| { let b = a.bars(); match &mut a.question {
                Some(Question::Size(q)) => q.sel = bars::resize_box(b.win, b.scale).1.into_iter().find(|i| i.1.has(x, y)).map(|i| i.0),
                Some(Question::Ask(q)) => q.sel = draw::answers(q, &b).iter().position(|r| r.has(x, y)).map(|n| n == 0),
                None => {}
            } });
            redraw(hwnd);
            true
        }
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK | WM_RBUTTONDOWN => true,
        WM_LBUTTONUP if asks => {
            let yes = APP.with_borrow(|a| { let b = a.bars(); if let Some(Question::Ask(q)) = &a.question { draw::answers(q, &b).iter().position(|r| r.has(x, y)) } else { None } });
            if let Some(n) = yes { answered(hwnd, n == 0) }
            true
        }
        WM_LBUTTONUP => {
            let id = APP.with_borrow(|a| { let b = a.bars(); bars::resize_box(b.win, b.scale).1.into_iter().find(|i| i.1.has(x, y)).map(|i| i.0) });
            if let Some(id) = id { answer(hwnd, id) }
            true
        }
        WM_KEYDOWN | WM_SYSKEYDOWN if asks => {
            match VIRTUAL_KEY(wp.0 as u16) {
                VK_ESCAPE => answered(hwnd, false),
                VK_RETURN | VK_SPACE => { let yes = APP.with_borrow(|a| if let Some(Question::Ask(q)) = &a.question { q.sel != Some(false) } else { false }); answered(hwnd, yes) }
                VK_TAB | VK_LEFT | VK_RIGHT => { APP.with_borrow_mut(|a| if let Some(Question::Ask(q)) = &mut a.question { q.sel = Some(q.sel == Some(false)) }); redraw(hwnd) }
                _ => {}
            }
            true
        }
        WM_KEYDOWN | WM_SYSKEYDOWN => {
            let k = VIRTUAL_KEY(wp.0 as u16);
            match k {
                VK_ESCAPE => answer(hwnd, bars::Ask::Cancel),
                VK_RETURN => answer(hwnd, bars::Ask::Save),
                _ => APP.with_borrow_mut(|a| if let Some(Question::Size(q)) = &mut a.question {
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

/// The mouse is over this point of an open list.
fn point_at(hwnd: HWND, x: f64, y: f64) {
    let moved = APP.with_borrow_mut(|a| {
        let b = a.bars();
        let Some(l) = &mut a.list else { return false };
        let at = |l: &List| l.laid(&b).rows.iter().position(|r| r.is_some_and(|r| r.has(x, y)));
        if let Some((_, s)) = &mut l.sub && s.laid(&b).r.has(x, y) { let now = at(s); return std::mem::replace(&mut s.sel, now) != now }
        let now = at(l);
        let was = l.sub.as_mut().and_then(|s| s.1.sel.take());
        // on the way to the second list its entry stays chosen
        let moved = now != l.sel && (now.is_some() || l.sub.is_none());
        if moved { l.sel = now }
        moved || was.is_some()
    });
    if moved { open_sub(hwnd, false); redraw(hwnd) }
}

fn list_key(hwnd: HWND, k: VIRTUAL_KEY) {
    enum Next { Nothing, Close, Sub, Choose(Does) }
    let next = APP.with_borrow_mut(|a| {
        let Some(l) = &mut a.list else { return Next::Nothing };
        let inner = l.sub.as_ref().is_some_and(|s| s.1.sel.is_some());
        let step = |l: &mut List, down: bool| {
            let all: Vec<usize> = (0..l.rows.len()).filter(|n| l.rows[*n].is_some()).collect();
            let at = l.sel.and_then(|s| all.iter().position(|n| *n == s));
            l.sel = Some(all[match (at, down) { (None, true) => 0, (None, false) => all.len() - 1, (Some(i), true) => (i + 1) % all.len(), (Some(i), false) => (i + all.len() - 1) % all.len() }]);
        };
        match k {
            VK_UP | VK_DOWN => { if let (true, Some((_, s))) = (inner, &mut l.sub) { step(s, k == VK_DOWN); return Next::Nothing } step(l, k == VK_DOWN); Next::Sub }
            VK_ESCAPE | VK_LEFT if inner => { if let Some((_, s)) = &mut l.sub { s.sel = None } Next::Nothing }
            VK_ESCAPE => Next::Close,
            VK_RIGHT | VK_RETURN | VK_SPACE if !inner && l.sub.is_some() => { if let Some((_, s)) = &mut l.sub { step(s, true) } Next::Nothing }
            VK_RETURN | VK_SPACE => {
                let r = if let (true, Some((_, s))) = (inner, &l.sub) { s.sel.and_then(|n| s.rows[n].as_ref()) } else { l.sel.and_then(|n| l.rows[n].as_ref()) };
                r.map_or(Next::Nothing, |r| Next::Choose(r.does))
            }
            _ => Next::Nothing,
        }
    });
    match next {
        Next::Nothing => {}
        Next::Close => APP.with_borrow_mut(close_list),
        Next::Sub => open_sub(hwnd, true),
        Next::Choose(d) => { APP.with_borrow_mut(close_list); chosen(hwnd, d) }
    }
    redraw(hwnd);
}

/// A button or field of the question for a size.
fn answer(hwnd: HWND, id: bars::Ask) {
    use bars::Ask::*;
    let done = APP.with_borrow_mut(|a| {
        let Some(Question::Size(q)) = &mut a.question else { return None };
        match id {
            Width => (q.field, q.fresh) = (0, true),
            Height => (q.field, q.fresh) = (1, true),
            Link => { q.linked = !q.linked; q.follow() }
            Percent(p) => q.percent(p),
            Cancel => a.dim.turn(false, a.time(motion::GONE)),
            Save => return q.size(),
        }
        None
    });
    redraw(hwnd);
    let (Some(size), Some((from, turns))) = (done, APP.with_borrow(|a| a.path().cloned().map(|p| (p, a.turns)))) else { return };
    com();
    let Some(to) = tools::ask_where(hwnd, &from, &format!(" {}x{}", size.0, size.1), false) else { return };
    APP.with_borrow_mut(|a| a.dim.turn(false, 0.0));
    save_as(hwnd, from, to, Edit { turns, ..Default::default() }, Some(size), None);
}

/// Lets the user write a new name where the old one stands in the card. The field is one of Windows' own: it knows every script, and how to paste.
fn rename(hwnd: HWND) {
    // the card has to be there first
    if !APP.with_borrow(|a| a.info) { act(hwnd, Act::Info) }
    APP.with_borrow_mut(|a| if a.edit.is_none() { (a.side, a.smooth) = (Fade::at(a.info), None) });
    let Some((name, r, s)) = APP.with_borrow(|a| a.path().filter(|_| a.edit.is_none() && a.renaming.is_none()).and_then(|p| p.file_name()).map(|n| (n.to_os_string(), a.name_at.get(), a.bars().scale))) else { return };
    if r.w == 0.0 { paint(hwnd) }
    let r = if r.w == 0.0 { APP.with_borrow(|a| a.name_at.get()) } else { r };
    if r.w == 0.0 { return }
    let mut p = POINT { x: r.x as i32, y: r.y as i32 };
    unsafe {
        let _ = ClientToScreen(hwnd, &mut p);
        let text = wide(&name);
        let Ok(e) = CreateWindowExW(WS_EX_TOOLWINDOW, w!("EDIT"), PCWSTR(text.as_ptr()), WS_POPUP | WS_VISIBLE | WINDOW_STYLE(ES_AUTOHSCROLL as u32), p.x, p.y, r.w as i32, r.h as i32, Some(hwnd), None, None, None) else { return };
        let font = CreateFontW(-(crate::look::TEXT * s).round() as i32, 0, 0, 0, 600, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY, 0, w!("Segoe UI"));
        SendMessageW(e, WM_SETFONT, Some(WPARAM(font.0 as usize)), Some(LPARAM(1)));
        // the ending stays unless it is meant
        let stem = Path::new(&name).file_stem().map_or(0, |s| wide(s).len() - 1);
        SendMessageW(e, EM_SETSEL, Some(WPARAM(0)), Some(LPARAM(stem as isize)));
        APP.with_borrow_mut(|a| a.renaming = Some(e));
        let _ = SetFocus(Some(e));
    }
    redraw(hwnd);
}

/// Enter and Esc in that field. True: dealt with.
fn rename_key(m: &MSG) -> bool {
    if m.message != WM_KEYDOWN || APP.with_borrow(|a| a.renaming) != Some(m.hwnd) { return false }
    let k = VIRTUAL_KEY(m.wParam.0 as u16);
    if k != VK_RETURN && k != VK_ESCAPE { return false }
    if let Ok(parent) = unsafe { GetWindow(m.hwnd, GW_OWNER) } { renamed(parent, k == VK_RETURN) }
    true
}

/// The field is left: with the new name, or with everything as it was.
fn renamed(hwnd: HWND, keep: bool) {
    let Some(e) = APP.with_borrow_mut(|a| a.renaming.take()) else { return };
    let mut b = [0u16; 520];
    let name = unsafe {
        let n = GetWindowTextW(e, &mut b) as usize;
        let font = HGDIOBJ(SendMessageW(e, WM_GETFONT, None, None).0 as _);
        let _ = DestroyWindow(e);
        let _ = DeleteObject(font);
        let _ = SetFocus(Some(hwnd));
        String::from_utf16_lossy(&b[..n])
    };
    redraw(hwnd);
    let Some(from) = APP.with_borrow(|a| a.path().cloned()).filter(|p| keep && p.file_name().is_some_and(|n| *n != *name)) else { return };
    // a video that plays is in use
    let video = APP.with_borrow_mut(|a| a.video.take());
    let was = video.is_some();
    drop(video);
    match tools::rename(&from, &name) {
        Ok(to) => { thumbs::forget(Some(&to)); toast(hwnd, format!("Renamed to {}", to.file_name().unwrap_or_default().to_string_lossy())); open(hwnd, to) }
        Err(e) => { toast(hwnd, e); if was { load(hwnd) } }
    }
}

/// A button was clicked, or a picture of the strip.
fn pressed(hwnd: HWND, id: Id) {
    if let Id::Do(what) = id && !APP.with_borrow(|a| a.can(what)) { return }
    APP.with_borrow_mut(|a| a.by_mouse = true);
    match id {
        Id::Do(what) => act(hwnd, what),
        Id::Thumb(n) => go(hwnd, |_, len| n.min(len - 1)),
        Id::Way => act(hwnd, Act::Reveal),
        Id::Hide => act(hwnd, Act::Info),
        Id::Adjust(_) | Id::Seek | Id::Volume => {}
    }
    APP.with_borrow_mut(|a| a.by_mouse = false);
}

/// The mouse moves with a slider in its hand.
fn slide(hwnd: HWND, id: Id, x: f64) {
    APP.with_borrow_mut(|a| {
        let s = a.bars().scale;
        let Some(r) = a.things().into_iter().find(|i| i.0 == id).map(|i| draw::way(id, i.1, s)) else { return };
        let t = ((x - r.x - 8.0 * s) / (r.w - 16.0 * s)).clamp(0.0, 1.0);
        if id == Id::Volume && a.silent() { return }
        match (id, &mut a.edit) {
            (Id::Seek, _) => { a.pulled = Some(t); if let Some(v) = &mut a.video { v.seek(t * v.length(), true) } }
            (Id::Volume, _) => { (a.volume, a.muted) = (t, false); if let Some(v) = &a.video { v.sound(t, false) } }
            (Id::Adjust(n), Some(e)) => { let v = (t * 2.0 - 1.0) as f32; e.adjust[n] = if v.abs() < 0.04 { 0.0 } else { v } }
            _ => {}
        }
    });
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
    APP.with_borrow_mut(|a| { a.slides = true; a.chrome.turn(false, a.time(motion::HIDE)) });
    stay_awake(true);
    unsafe { SetTimer(Some(hwnd), TIMER_SLIDE, SLIDE_MS, None); SetTimer(Some(hwnd), TIMER_IDLE, 300, None); }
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
        if a.files.is_empty() { nothing(a, "No pictures left in this folder") }
        a.run_film(a.by_mouse);
    });
    load(hwnd);
    toast(hwnd, format!("{} is in the Recycle Bin", path.file_name().unwrap_or_default().to_string_lossy()));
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
    Some(crate::data_dir()?.join("window.txt"))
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

fn xy(lp: LPARAM) -> (i32, i32) {
    ((lp.0 & 0xFFFF) as i16 as i32, (lp.0 >> 16 & 0xFFFF) as i16 as i32)
}

/// The mouse was moved: the controls come, and go again when it rests.
fn wake(hwnd: HWND) {
    let new = APP.with_borrow_mut(|a| { let was = a.chrome.on(); a.chrome.turn(true, a.time(motion::SHOW)); !was });
    unsafe { SetTimer(Some(hwnd), TIMER_IDLE, IDLE_MS, None); }
    if new { redraw(hwnd) }
}

/// The mouse is at this point of the window, or has left it (then it is at -1, -1).
fn moved(hwnd: HWND, x: f64, y: f64) {
    let mut p = POINT { x: x as i32, y: y as i32 };
    unsafe { let _ = ClientToScreen(hwnd, &mut p); }
    // Windows also says so when only something under it has changed
    if x >= 0.0 && APP.with_borrow_mut(|a| std::mem::replace(&mut a.still, (p.x, p.y)) != (p.x, p.y)) { wake(hwnd) }
    if let Some(id) = APP.with_borrow(|a| a.pressed).filter(|i| i.is_slider()) { return slide(hwnd, id, x) }
    let now = Instant::now();
    let (again, wait, cursor) = APP.with_borrow_mut(|a| {
        let before = std::mem::replace(&mut a.mouse, (x, y));
        let id = a.under(x, y);
        let over = id != a.hover;
        let mut again = over || (a.lines.is_some() && before != a.mouse);
        let mut wait = false;
        if over {
            a.hover = id;
            if let Some(id) = id && a.hot(id) == 0.0 { a.hots.push((id, Fade::default())) }
            // the first name waits a little, those after it are there at once
            let named = id.filter(|id| draw::named(a, *id).is_some());
            let quick = a.tip.1.on() || a.tipped.is_some_and(|t| now.duration_since(t) < Duration::from_millis(500));
            if a.tip.1.on() { a.tipped = Some(now) }
            a.tip.1.turn(false, 0.0);
            if let Some(id) = named { if quick { a.tip = (Some(id), Fade::at(true)) } else { wait = true } }
        }
        let (scale, place, size, w) = (a.bars().scale, a.seen(), a.size(), a.win());
        let mut cursor = None;
        if let (Some(e), Some(pic)) = (&mut a.edit, place) && e.cropping && id.is_none() {
            cursor = match if a.grab.is_some() { e.grab } else { e.sides(pic, x, y, 12.0 * scale) } { 1 | 4 => Some(IDC_SIZEWE), 2 | 8 => Some(IDC_SIZENS), 3 | 12 => Some(IDC_SIZENWSE), 6 | 9 => Some(IDC_SIZENESW), 15 => Some(IDC_SIZEALL), _ => None };
            if let Some((px, py)) = a.grab {
                e.drag((x - px) / pic.w, (y - py) / pic.h);
                a.grab = Some((x, y));
                return (true, wait, cursor);
            }
        }
        if let (Some(h), Some(s), Some(see)) = (&mut a.hold, size, a.see) {
            h.hand.moved((x, y), now);
            let at = match h.at { Some(at) => at, None => {
                if (x - h.from.0).hypot(y - h.from.1) < 4.0 * scale { return (again, wait, cursor) }
                // the hand takes it where it is, also out of a movement; a click alone stops nothing
                let p = see.now();
                if !see.there() { a.view.zoom = Some(p.zoom) }
                h.from = (x, y);
                *h.at.insert((p.x, p.y))
            } };
            let r = a.bars().area();
            let (want, h_from) = ((at.0 - r.middle().0, at.1 - r.middle().1), a.hold.as_ref().map_or((x, y), |h| h.from));
            let want = (want.0 + x - h_from.0, want.1 + y - h_from.1);
            a.view.off = want;
            a.view.pan((0.0, 0.0), s, w);
            // with the hand, and softer and softer past its edge
            a.pull = if a.calm { (0.0, 0.0) } else { (motion::soft(want.0 - a.view.off.0, w.0), motion::soft(want.1 - a.view.off.1, w.1)) };
            again = true;
        }
        (again, wait, cursor)
    });
    unsafe {
        if wait { SetTimer(Some(hwnd), TIMER_TIP, 600, None); }
        if let Some(c) = cursor { SetCursor(LoadCursorW(None, c).ok()); }
    }
    if again { redraw(hwnd) }
}

/// The left button goes down.
fn pressed_down(hwnd: HWND, x: f64, y: f64, double: bool) {
    let (id, free) = APP.with_borrow_mut(|a| { a.focus = None; a.tip.1.turn(false, 0.0); (a.under(x, y), a.free(x, y)) });
    unsafe { SetCapture(hwnd); }
    if let Some(id) = id {
        APP.with_borrow_mut(|a| {
            a.pressed = Some(id);
            a.push = Some((id, Fade::default()));
            if let (Id::Adjust(n), true, Some(e)) = (id, double, &mut a.edit) { e.adjust[n] = 0.0; a.pressed = None }
        });
        return if id.is_slider() && !double { slide(hwnd, id, x) } else { redraw(hwnd) };
    }
    if !free { return }
    // a line of text that was found
    let line = APP.with_borrow(|a| a.seen().and_then(|pic| a.lines.as_ref()?.iter().find(|l| draw::line_on(pic, l).has(x, y)).map(|l| l.text.clone())));
    if let Some(t) = line { return copy_text(hwnd, &t) }
    if double && APP.with_borrow(|a| a.video.is_some()) { return full_screen(hwnd) }
    if double && APP.with_borrow(|a| a.edit.is_none()) {
        APP.with_borrow_mut(|a| if let Some(s) = a.size() {
            let (w, o) = (a.win(), a.bars().area());
            if a.view.zoom.is_some() { a.view = View::default() } else { a.view.zoom_to((x - o.x, y - o.y), 1.0, s, w) }
            a.glide();
        });
        title(hwnd);
        return redraw(hwnd);
    }
    APP.with_borrow_mut(|a| {
        let (near, pic) = (12.0 * a.bars().scale, a.seen());
        if let (Some(e), Some(pic)) = (&mut a.edit, pic) && e.cropping { e.grab = e.sides(pic, x, y, near); if e.grab != 0 { a.grab = Some((x, y)); return } }
        if a.pic.is_some() { a.hold = Some(Hold { from: (x, y), hand: Hand::new((x, y), Instant::now()), at: None }) }
    });
}

/// And up again, or it was taken away (`lost`).
fn let_go(hwnd: HWND, x: f64, y: f64, lost: bool) {
    let mut volume = false;
    let id = APP.with_borrow_mut(|a| {
        a.grab = None;
        if let Some(e) = &mut a.edit { e.grab = 0 }
        if let Some(h) = a.hold.take() && h.at.is_some() && let Some(s) = a.size() {
            // it runs on with the speed of the hand, and comes back when it was pulled over its edge
            let v = if lost || a.calm { (0.0, 0.0) } else { h.hand.speed(Instant::now()) };
            let (w, pull) = (a.bars().area(), std::mem::take(&mut a.pull));
            a.view.pan((motion::run_on(v.0), motion::run_on(v.1)), s, (w.w, w.h));
            let time = a.time(motion::THROW);
            if let (Some(goal), Some(see), true) = (a.goal(), &mut a.see, time > 0.0) { see.throw(goal, time, v, pull) }
        }
        // let go: exactly there
        if let (Some(t), Some(v)) = (a.pulled.take(), &mut a.video) { v.seek(t * v.length(), false) }
        let p = a.pressed.take();
        volume = p == Some(Id::Volume);
        p.filter(|_| !lost && a.under(x, y) == p)
    });
    if !lost { unsafe { let _ = ReleaseCapture(); } }
    redraw(hwnd);
    if volume { remember() }
    if let Some(id) = id { pressed(hwnd, id) }
}

/// The Tab key goes through everything that can be pressed, and what is hidden comes for it.
fn focus(hwnd: HWND, back: bool) {
    wake(hwnd);
    APP.with_borrow_mut(|a| {
        let mut all: Vec<_> = a.things().into_iter().filter(|i| match i.0 { Id::Do(what) => a.can(what), Id::Way | Id::Hide => true, _ => false }).collect();
        // the dock first, then the cards, at last the window's own
        let rank = |id: Id, r: R| (matches!(id, Id::Do(Act::Min | Act::Max | Act::Shut)), a.spots.borrow().iter().any(|s| s.0 == id), (r.y / 8.0) as i32, r.x as i32);
        all.sort_by_key(|i| rank(i.0, i.1));
        if all.is_empty() { return }
        let at = a.focus.and_then(|f| all.iter().position(|i| i.0 == f));
        a.focus = Some(all[match (at, back) { (None, false) => 0, (None, true) => all.len() - 1, (Some(n), false) => (n + 1) % all.len(), (Some(n), true) => (n + all.len() - 1) % all.len() }].0);
    });
    redraw(hwnd);
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let redraw = || unsafe { let _ = InvalidateRect(Some(hwnd), None, false); };
    let point = || { let (x, y) = xy(lp); (x as f64, y as f64) };
    unsafe {
        if over_everything(hwnd, msg, wp, lp) { return LRESULT(0) }
        if let Some(r) = frame::proc(hwnd, msg, wp, lp) { return r }
        match msg {
            WM_PAINT => {
                let _ = ValidateRect(Some(hwnd), None);
                paint(hwnd);
            }
            WM_ERASEBKGND => return if APP.with_borrow(|a| a.surface.is_some()) { LRESULT(1) } else { DefWindowProcW(hwnd, msg, wp, lp) },
            WM_SIZE => {
                let (w, h) = xy(lp);
                renamed(hwnd, false);
                let first = APP.with_borrow_mut(|a| {
                    (a.win, a.large) = ((w as u32, h as u32), wp.0 as u32 == SIZE_MAXIMIZED);
                    // on its way to be shown it has other sizes for a moment
                    if a.surface.is_none() && w > 0 && h > 0 && IsWindowVisible(hwnd).as_bool() { a.ask_early() }
                    a.surface.is_none()
                });
                title(hwnd); // a fitted picture changes its zoom with the window
                if first { redraw() } else { paint(hwnd) }
            }
            WM_GETMINMAXINFO => {
                let s = APP.with_borrow(|a| if a.scale > 0.0 { a.scale } else { 1.0 });
                (*(lp.0 as *mut MINMAXINFO)).ptMinTrackSize = POINT { x: ((bars::LEAST.0 + 16.0) * s) as i32, y: ((bars::LEAST.1 + 8.0) * s) as i32 };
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
                let (rests, on) = APP.with_borrow_mut(|a| {
                    let (rests, on) = (a.may_rest(), a.chrome.on());
                    if rests { a.chrome.turn(false, a.time(motion::HIDE)); a.tip.1.turn(false, 0.0) }
                    (rests, on)
                });
                // nothing but the photo, and no arrow on it either
                if rests { if APP.with_borrow(|a| a.mouse.0 >= 0.0) { SetCursor(None); } redraw() } else if on { SetTimer(Some(hwnd), TIMER_IDLE, 600, None); }
            }
            WM_TIMER if wp.0 == TIMER_TOAST => {
                let _ = KillTimer(Some(hwnd), TIMER_TOAST);
                APP.with_borrow_mut(|a| a.toast.clear());
                redraw();
            }
            WM_TIMER if wp.0 == TIMER_TIP => {
                let _ = KillTimer(Some(hwnd), TIMER_TIP);
                APP.with_borrow_mut(|a| if let Some(id) = a.hover && a.list.is_none() && a.pressed.is_none() { let t = a.time(motion::TIP); a.tip.0 = Some(id); a.tip.1.turn(true, t) });
                redraw();
            }
            // for the checks: saves the edit under the usual name without asking; only with the trace on
            m if m == WM_APP + 20 && trace::on() => {
                if let Some((from, e, base)) = APP.with_borrow(|a| Some((a.path()?.clone(), a.edit?, a.base.clone()))) {
                    let to = from.with_file_name(format!("{} edited.{}", from.file_stem().unwrap_or_default().to_string_lossy(), if base.is_some() { "png" } else { "jpg" }));
                    if !to.exists() { save_as(hwnd, from, to, e, None, base) }
                } else if let Some((from, size)) = APP.with_borrow_mut(|a| a.path().cloned().zip(match a.question.take() { Some(Question::Size(q)) => q.size(), _ => None })) {
                    APP.with_borrow_mut(|a| a.dim.turn(false, 0.0));
                    let to = from.with_file_name(format!("{} resized.jpg", from.file_stem().unwrap_or_default().to_string_lossy()));
                    if !to.exists() { save_as(hwnd, from, to, Edit::default(), Some(size), None) }
                }
            }
            m if m == WM_APP + 21 && trace::on() => think(hwnd, match wp.0 { 0 => Tool::CutOut, n => Tool::Larger(n) }),
            m if m == WM_APP + 22 && trace::on() => act(hwnd, Act::Default),
            // the checks have no real mouse: Windows says at once that it is gone
            WM_MOUSELEAVE if !trace::on() && GetCapture() != hwnd => {
                moved(hwnd, -1.0, -1.0);
                // gone from the window: nobody is going to press anything
                if APP.with_borrow(|a| a.chrome.on()) { SetTimer(Some(hwnd), TIMER_IDLE, 500, None); }
            }
            WM_SURFACE => {
                let s = *Box::from_raw(lp.0 as *mut Surface);
                let t = frame::time(hwnd);
                APP.with_borrow_mut(|a| (a.surface, a.frame) = (Some(s), t));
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
                if APP.with_borrow(|a| a.hold.is_none() && a.list.is_none() && a.question.is_none() && a.shown.as_ref() == a.path() && a.video.as_ref().is_none_or(|v| v.paused())) { go(hwnd, |i, n| (i + 1) % n) }
            }
            WM_KEYDOWN | WM_SYSKEYDOWN => {
                // the checks post their keys while somebody may be typing something else on the real keyboard
                let down = |k: VIRTUAL_KEY| !trace::on() && GetKeyState(k.0 as i32) < 0;
                let k = VIRTUAL_KEY(wp.0 as u16);
                if k == VK_TAB && !down(VK_CONTROL) && !down(VK_MENU) { focus(hwnd, down(VK_SHIFT)); return LRESULT(0) }
                if (k == VK_RETURN || k == VK_SPACE) && let Some(id) = APP.with_borrow(|a| a.focus) { act_on(hwnd, id); return LRESULT(0) }
                if APP.with_borrow(|a| a.video.is_some()) && let Some(k) = video_key(wp.0 as u16, down(VK_CONTROL), down(VK_SHIFT) || down(VK_MENU)) {
                    match k {
                        Play::Do(what) => if lp.0 & 1 << 30 == 0 { act(hwnd, what) },
                        Play::Louder(_) if APP.with_borrow(App::silent) => toast(hwnd, NO_SOUND),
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
                let n = (wp.0 >> 16) as i16 as f64 / 120.0;
                let (x, y) = (p.x as f64, p.y as f64);
                if APP.with_borrow(|a| a.chrome.on() && a.bars().strip().is_some_and(|r| r.has(x, y))) {
                    let steps = APP.with_borrow_mut(|a| { a.wheel += n; let s = a.wheel.trunc(); a.wheel -= s; a.by_mouse = true; s });
                    if steps != 0.0 { step(hwnd, -steps as isize) }
                    APP.with_borrow_mut(|a| a.by_mouse = false);
                    return LRESULT(0);
                }
                if !APP.with_borrow(|a| a.free(x, y)) { return LRESULT(0) }
                APP.with_borrow_mut(|a| if let Some(s) = a.size() {
                    let (w, o) = (a.win(), a.bars().area());
                    a.view.zoom_by((x - o.x, y - o.y), 1.2_f64.powf(n), s, w);
                    // a wheel jumps from notch to notch and is made one movement; the fine steps of a touchpad are followed as they are
                    if n.abs() >= 1.0 { a.glide() }
                });
                title(hwnd);
                redraw();
            }
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => { let (x, y) = point(); pressed_down(hwnd, x, y, msg == WM_LBUTTONDBLCLK) }
            WM_MOUSEMOVE => {
                let (x, y) = point();
                let mut e = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
                let _ = TrackMouseEvent(&mut e);
                moved(hwnd, x, y);
            }
            WM_LBUTTONUP => { let (x, y) = point(); let_go(hwnd, x, y, false) }
            WM_CAPTURECHANGED => if APP.with_borrow(|a| a.hold.is_some() || a.pressed.is_some() || a.grab.is_some()) { let_go(hwnd, -1.0, -1.0, true) },
            WM_XBUTTONUP => { step(hwnd, if wp.0 >> 16 == 1 { -1 } else { 1 }); return LRESULT(1) }
            WM_CONTEXTMENU => menu(hwnd, lp),
            WM_ACTIVATE => if wp.0 & 0xFFFF == 0 {
                if APP.with_borrow_mut(|a| { let was = a.list.is_some(); close_list(a); was }) { redraw() }
            } else if APP.with_borrow(|a| a.offer) { ask_owners(hwnd, false) } // back from Settings: what was chosen there has its tick
            WM_SETTINGCHANGE => { let on = animated(); APP.with_borrow_mut(|a| a.calm = !on) }
            WM_EXITSIZEMOVE | WM_DISPLAYCHANGE => { let t = frame::time(hwnd); APP.with_borrow_mut(|a| a.frame = t) }
            WM_MOVE => renamed(hwnd, false),
            // the field for a new name
            WM_CTLCOLOREDIT => { let dc = HDC(wp.0 as _); SetTextColor(dc, COLORREF(0x00ED_EDED)); SetBkColor(dc, COLORREF(0x000E_0E0E)); SetDCBrushColor(dc, COLORREF(0x000E_0E0E)); return LRESULT(GetStockObject(DC_BRUSH).0 as isize) }
            WM_COMMAND if (wp.0 >> 16) as u32 == EN_KILLFOCUS => renamed(hwnd, true),
            WM_DROPFILES => {
                let d = HDROP(wp.0 as _);
                let mut buf = vec![0u16; DragQueryFileW(d, 0, None) as usize + 1];
                let n = DragQueryFileW(d, 0, Some(&mut buf)) as usize;
                DragFinish(d);
                if n > 0 { let p = OsString::from_wide(&buf[..n]).into(); surely(hwnd, |hwnd| open(hwnd, p)) }
            }
            WM_CLOSE => surely(hwnd, |hwnd| { let _ = DestroyWindow(hwnd); }),
            WM_DESTROY => {
                stop_slides(hwnd);
                drop(APP.with_borrow_mut(|a| a.video.take()));
                save_place(hwnd);
                setup::finish();
                PostQuitMessage(0);
            }
            _ => return DefWindowProcW(hwnd, msg, wp, lp),
        }
    }
    LRESULT(0)
}

/// What has the focus is pressed with the keyboard.
fn act_on(hwnd: HWND, id: Id) {
    let what = match id { Id::Do(what) => what, Id::Way => Act::Reveal, Id::Hide => Act::Info, _ => return };
    act(hwnd, what);
    // it is not there any more: the next one is the first again
    APP.with_borrow_mut(|a| if !a.things().iter().any(|t| t.0 == id) { a.focus = None });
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
    fn a_video_has_only_what_can_be_done_with_it() {
        let mut a = App { files: vec!["a.mp4".into()], strip: true, pic: Some(Arc::new(Picture::blank(900, 600))), ..Default::default() };
        let names = |a: &App, k: Kind| rows(a, k).iter().map(|r| r.as_ref().map_or("-".into(), |r| r.name.clone())).collect::<Vec<_>>();
        assert_eq!(names(&a, Kind::Photo), ["Copy", "Copy as path", "Save as…", "-", "Open with", "Share", "-", "Hide film strip", "Slide show", "-", "Delete"]);
        a.files = vec!["a.jpg".into()];
        assert_eq!((names(&a, Kind::Photo).len(), names(&a, Kind::With)), (17, vec!["Another program…".to_string()]));
        // a file that is no picture can still be copied, renamed and deleted
        a.pic = None;
        assert_eq!(names(&a, Kind::Photo), ["Copy", "Copy as path", "-", "Open with", "Share", "-", "Hide film strip", "Slide show", "-", "Delete"]);
        assert!(!a.can(Act::Edit) && !a.can(Act::Closer) && !a.can(Act::Next) && a.can(Act::Delete));
        a.view.zoom = Some(1.0);
        assert!(rows(&a, Kind::Zoom).iter().flatten().filter(|r| r.on).map(|r| r.name.as_str()).eq(["100%"]));
    }

    #[test]
    fn the_photo_goes_where_it_is_wanted() {
        let mut a = App { files: vec!["a.jpg".into()], win: (1264, 792), scale: 1.0, pace: 1.0, ..Default::default() };
        a.info = true;
        let wide = a.bars().area();
        a.glide();
        assert!(a.smooth.is_some() && wide.w == 928.0);
        // without a picture there is nothing to move, and the wish is forgotten
        a.advance(0.01);
        assert!(a.smooth.is_none() && a.see.is_none() && a.side.seen());
        for _ in 0..60 { a.advance(0.01); }
        assert_eq!((a.side.v, a.bars().dock().x), (1.0, (928.0f64 - 712.0) / 2.0));
        a.calm = true;
        a.glide();
        assert!(a.smooth.is_none());
        // with one it flies, and what is made of it lies on it all the way, also when it was turned
        a.calm = false;
        a.pic = Some(Arc::new(Picture::blank(4000, 3000)));
        a.advance(0.01);
        let small = a.seen().unwrap();
        a.info = false;
        a.before = Some((Arc::new(Picture::blank(1500, 2000)), Was::Along(1), Fade::at(true)));
        a.glide();
        for _ in 0..5 { a.advance(0.01); }
        let (r, (_, m, _)) = (a.seen().unwrap(), a.laid_before().unwrap());
        assert!(r.w > small.w + 1.0 && r.w < 1055.0, "{r:?}");
        // the corner of the one that was stored upright and is seen turned to the right: its top left is now top right
        let (x, y) = m.at(0.0, 0.0);
        assert!((x - r.x - r.w).abs() < 1e-6 && (y - r.y).abs() < 1e-6, "{x} {y} {r:?}");
        for _ in 0..200 { a.advance(0.01); }
        assert_eq!(a.seen().map(|r| (r.w, r.h)), Some((1056.0, 792.0)));
        // to the editor and back: it is never cut off on the way
        for edit in [Some(Edit::default()), None] {
            a.edit = edit;
            a.glide();
            for n in 0..200 {
                a.advance(0.01);
                let (r, room) = (a.seen().unwrap(), a.room());
                assert!(r.x >= room.x - 1.0 && r.y >= room.y - 1.0 && r.x + r.w <= room.x + room.w + 1.0 && r.y + r.h <= room.y + room.h + 1.0, "{n}: {r:?} in {room:?}");
            }
            assert_eq!(a.room(), a.bars().area());
        }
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
