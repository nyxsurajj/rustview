//! What floats over the photo, and where: its name, the buttons of the window, the dock with the strip of film, cards, lists and questions.
//! Arithmetic only; ui.rs runs them and ui/draw.rs draws them. Sizes are pixels at 96 dpi, on a grid of four.

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Act {
    Close, Next, Prev, First, Last, Delete, Copy, CopyPath, Reveal, Background, ActualSize, Fit, Right, Left, Closer, Farther, FullScreen, Slides,
    Edit, Print, Share, Info, Text, Strip, More, OpenWith, ZoomMenu, Open, Rename, Pin, CutOut, Larger(u8),
    // whether this is the program for pictures; and a new version of it
    Default, Settings, NotNow, Update,
    // what is missing for this file
    Help,
    // the window
    Min, Max, Shut,
    // while editing
    SetLock, Resize,
    // for a video
    Play, Mute, Loop,
    Crop, FlipH, FlipV, Reset, Cancel, Save,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Id { Do(Act), Adjust(usize), Thumb(usize), Seek, Volume, /** Where the file lies, written out: a click opens it there. */ Way, /** The cross on the details. */ Hide }
impl Id {
    pub fn is_slider(self) -> bool { matches!(self, Id::Adjust(_) | Id::Seek | Id::Volume) }
}

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct R { pub x: f64, pub y: f64, pub w: f64, pub h: f64 }
impl R {
    pub const fn new(x: f64, y: f64, w: f64, h: f64) -> R { R { x, y, w, h } }
    pub fn has(&self, x: f64, y: f64) -> bool { x >= self.x && y >= self.y && x < self.x + self.w && y < self.y + self.h }
    pub fn inset(&self, d: f64) -> R { R::new(self.x + d, self.y + d, self.w - 2.0 * d, self.h - 2.0 * d) }
    /// On whole pixels: an edge between two of them would be a blurred one.
    fn even(self) -> R { let (x, y) = (self.x.round(), self.y.round()); R::new(x, y, (self.x + self.w).round() - x, (self.y + self.h).round() - y) }
    /// A part of it, in pixels at 96 dpi from its corner.
    pub fn part(&self, x: f64, y: f64, w: f64, h: f64, s: f64) -> R { R::new(self.x + x * s, self.y + y * s, w * s, h * s) }
    pub fn middle(&self) -> (f64, f64) { (self.x + self.w / 2.0, self.y + self.h / 2.0) }
}

/// `key`: what does the same on the keyboard.
#[derive(Clone, Copy, Debug)]
pub struct Item { pub id: Id, pub r: R, pub icon: Option<char>, pub label: &'static str, pub tip: &'static str, pub key: &'static str }

#[derive(Clone, Copy, Default, Debug)]
pub struct Input {
    pub win: (f64, f64), pub scale: f64,
    /// Nothing is open; the window fills its screen; it is as large as it can be beside the taskbar.
    pub empty: bool, pub full: bool, pub large: bool,
    /// `pin`: the controls stay, and the photo fits between them.
    pub edit: bool, pub strip: bool, pub info: bool, pub pin: bool, pub video: bool,
    pub idx: usize, pub count: usize,
    /// The folder is still being read: there are probably more.
    pub listing: bool,
    /// How far the film has run, in pictures; and how far the cards beside the photo are there, 0 to 1: details, and light and colour.
    pub reel: f64, pub beside: (f64, f64),
}

// Icons are Phosphor's (assets/fonts, made by tools/make_icons_font.py).
pub const PLAY: char = '\u{e3d0}';
pub const PAUSE: char = '\u{e39e}';
pub const REPLAY: char = '\u{e038}';
pub const SOUND: char = '\u{e44a}';
pub const SILENT: char = '\u{e45c}';
pub const INTO: char = '\u{e13a}';
pub const PEN: char = '\u{e3b4}';
pub const SHUT: char = '\u{e4f6}';
pub const TICK: char = '\u{e182}';
pub const LINKED: [char; 2] = ['\u{e2e4}', '\u{e2e2}'];
/// Before the lines of the details: name, size, camera, folder; and a film for what a video is.
pub const FACTS: [char; 5] = ['\u{e2ca}', '\u{e626}', '\u{e00a}', '\u{e25a}', '\u{e792}'];

/// The window is never narrower inside. Windows asks for 500 or less where windows are put side by side.
pub const LEAST: (f64, f64) = (480.0, 400.0);
/// The top of the window, where it is taken to move it.
pub const TOP: f64 = 48.0;
const DOCK: f64 = 712.0;
const ROW: f64 = 48.0;
const FILM: f64 = 84.0;
const SEEK: f64 = 32.0;
const B: f64 = 36.0;
const CAP: f64 = 40.0;
/// From one picture of the strip to the next, and how large each is.
pub const PITCH: f64 = 70.0;
pub const SLOT: (f64, f64) = (66.0, 44.0);
/// Under this width a card beside the photo lies over it.
const ROOMY: f64 = 720.0;
pub const INFO: f64 = 304.0;
pub const LIGHT: f64 = 288.0;

impl Input {
    fn roomy(&self) -> bool { self.win.0 >= ROOMY * self.scale }
    fn film(&self) -> bool { self.strip && (self.count > 1 || self.listing) && !self.edit && !self.empty }

    /// What the photo has for itself: all of it, as far as nothing stands beside it.
    pub fn area(&self) -> R {
        let (s, (w, h)) = (self.scale, self.win);
        if self.empty { return R::new(0.0, 0.0, w, h) }
        // what is edited has to be seen whole, however small; the details can lie over it
        let beside = if self.edit { 304.0 } else if self.info && self.roomy() { 336.0 } else { 0.0 } * s;
        let r = if self.edit { R::new(24.0 * s, 64.0 * s, w - beside - 48.0 * s, h - 152.0 * s) }
            else if self.pin { let (top, under) = (60.0 * s, self.dock().h + 28.0 * s); R::new(0.0, top, w - beside, h - top - under) }
            else { R::new(0.0, 0.0, w - beside, h) };
        R { w: r.w.max(1.0), h: r.h.max(1.0), ..r.even() }
    }

    /// Under the photo, in the middle of what the photo has.
    pub fn dock(&self) -> R {
        let s = self.scale;
        let free = self.win.0 / s - if self.roomy() { 336.0 * self.beside.0 + 304.0 * self.beside.1 } else { 0.0 };
        let (w, h) = ((free - 24.0).min(DOCK), ROW + if self.film() { FILM } else { 0.0 } + if self.video && !self.edit { SEEK } else { 0.0 });
        R::new((free - w) / 2.0 * s, self.win.1 - (16.0 + h) * s, w * s, h * s).even()
    }
    /// The strip in it.
    pub fn strip(&self) -> Option<R> { let (d, s) = (self.dock(), self.scale); self.film().then(|| R::new(d.x + 8.0 * s, d.y + 8.0 * s, d.w - 16.0 * s, 76.0 * s)) }
    /// The frame in the middle of the strip: it stays, the film runs under it.
    pub fn gate(&self) -> Option<R> { self.strip().map(|f| R::new(f.middle().0 - 37.0 * self.scale, f.y + 3.0 * self.scale, 74.0 * self.scale, 52.0 * self.scale)) }
    /// Between the two arrows: which one it is, of how many.
    pub fn count(&self) -> Option<R> { let d = self.dock(); (self.count > 1 && !self.edit).then(|| R::new(d.middle().0 - 42.0 * self.scale, d.y + d.h - 40.0 * self.scale, 84.0 * self.scale, 32.0 * self.scale)) }
    /// Left and right of the way through a video: how far it is, and how long.
    pub fn times(&self) -> Option<(R, R)> {
        let (d, s) = (self.dock(), self.scale);
        let y = d.y + d.h - (ROW + 24.0) * s;
        (self.video && !self.edit).then(|| (R::new(d.x + 14.0 * s, y, 48.0 * s, 24.0 * s), R::new(d.x + d.w - 62.0 * s, y, 48.0 * s, 24.0 * s)))
    }

    /// Behind the buttons of the window.
    pub fn caps(&self) -> Option<R> { let s = self.scale; (!self.full).then(|| R::new(self.win.0 - 136.0 * s, 12.0 * s, 124.0 * s, 36.0 * s).even()) }
    /// The button of the window at this point. They reach to the corner: there the mouse is thrown to close what fills the screen.
    pub fn cap_at(&self, x: f64, y: f64) -> Option<Act> {
        let c = self.caps()?;
        if y < 0.0 || y >= TOP * self.scale || x < c.x || x >= self.win.0 { return None }
        Some([Act::Min, Act::Max, Act::Shut][(((x - c.x) / self.scale - 2.0) / CAP).clamp(0.0, 2.0) as usize])
    }
    /// What the name has at most.
    pub fn name(&self) -> R { let s = self.scale; R::new(12.0 * s, 12.0 * s, self.caps().map_or(self.win.0, |c| c.x) - 24.0 * s, 36.0 * s).even() }

    /// Beside the photo, from above: a card of this size.
    pub fn card(&self, w: f64, h: f64) -> R { let s = self.scale; R::new(self.win.0 - (w + 16.0) * s, 64.0 * s, w * s, h * s).even() }
    /// From one slider of light and colour to the next: closer together where the window is low.
    fn apart(&self) -> f64 { ((self.win.1 / self.scale - 192.0) / 4.0).clamp(44.0, 56.0) }
    pub fn light_card(&self) -> R { self.card(LIGHT, 56.0 + 4.0 * self.apart()) }
    pub fn light(&self) -> [R; 4] { let (c, s, n) = (self.light_card(), self.scale, self.apart()); std::array::from_fn(|i| c.part(16.0, 72.0 + n * i as f64, LIGHT - 32.0, 24.0, s)) }

    /// Everything on the sheets that is always at the same place.
    pub fn items(&self) -> Vec<Item> {
        let s = self.scale;
        let mut v = Vec::new();
        if let Some(c) = self.caps() {
            let max = if self.large { ('\u{e1cc}', "Restore") } else { ('\u{e45e}', "Maximize") };
            for (i, (act, icon, tip)) in [(Act::Min, '\u{e32a}', "Minimize"), (Act::Max, max.0, max.1), (Act::Shut, SHUT, "Close")].into_iter().enumerate() {
                v.push(Item { id: Id::Do(act), r: c.part(2.0 + CAP * i as f64, 2.0, CAP, 32.0, s), icon: Some(icon), label: "", tip, key: "" });
            }
        }
        if self.empty { return v }
        let d = self.dock();
        let y = d.y + d.h - 40.0 * s;
        let inner = d.w / s - 16.0;
        // what each side has, when what is in the middle stays there
        let side = (inner - if self.count > 1 && !self.edit { 156.0 } else { 0.0 }) / 2.0;
        let mut put = |x: f64, w: f64, id: Id, icon: Option<char>, label, tip, key| v.push(Item { id, r: R::new(d.x + (8.0 + x) * s, y, w * s, 32.0 * s), icon, label, tip, key });

        if self.edit {
            for (i, (act, icon, tip, key)) in [(Act::Crop, '\u{e1d4}', "Crop", ""), (Act::Left, '\u{e038}', "Rotate left", "Shift+R"), (Act::Right, '\u{e036}', "Rotate right", "R"), (Act::FlipH, '\u{ed6a}', "Flip left to right", ""),
                (Act::FlipV, '\u{ed6c}', "Flip top to bottom", "")].into_iter().enumerate() { put(B * i as f64, B, Id::Do(act), Some(icon), "", tip, key) }
            put(inner - 166.0, 70.0, Id::Do(Act::Cancel), None, "Cancel", "Leave without saving", "Esc");
            put(inner - 88.0, 88.0, Id::Do(Act::Save), None, "Save as…", "Save as a new file", "Ctrl+S");
            return v;
        }
        // from left to right; the number says how soon it goes when there is no room: 0 never. All of them are in the lists too
        let left: &[(u8, f64, Id, char, &str, &str)] = if self.video {
            &[(0, B, Id::Do(Act::Play), PLAY, "Play or pause", "Space"), (0, B, Id::Do(Act::Mute), SOUND, "Mute", "M"), (3, 84.0, Id::Volume, ' ', "", ""), (2, B, Id::Do(Act::Loop), '\u{e3f6}', "Repeat", ""),
                (1, B, Id::Do(Act::Delete), '\u{e4a6}', "Delete", "Del"), (0, B, Id::Do(Act::More), '\u{e1fe}', "More", "")]
        } else {
            &[(0, B, Id::Do(Act::Edit), PEN, "Edit", "E"), (3, B, Id::Do(Act::CutOut), '\u{eae0}', "Remove background", ""), (2, B, Id::Do(Act::Right), '\u{e036}', "Rotate", "R"), (1, B, Id::Do(Act::Delete), '\u{e4a6}', "Delete", "Del"),
                (4, B, Id::Do(Act::Share), '\u{ed52}', "Share", ""), (5, B, Id::Do(Act::OpenWith), '\u{e5da}', "Open with", ""), (0, B, Id::Do(Act::More), '\u{e1fe}', "More", "")]
        };
        let right: &[(u8, f64, Id, char, &str, &str)] = if self.video { &[(1, B, Id::Do(Act::Info), '\u{e2ce}', "Info", "I"), (0, B, Id::Do(Act::FullScreen), ' ', "", "")] } else {
            &[(1, B, Id::Do(Act::Info), '\u{e2ce}', "Info", "I"), (2, B, Id::Do(Act::Farther), '\u{e32a}', "Zoom out", "−"), (0, 52.0, Id::Do(Act::ZoomMenu), ' ', "Zoom", "0, 1"), (2, B, Id::Do(Act::Closer), '\u{e3d4}', "Zoom in", "+"), (0, B, Id::Do(Act::FullScreen), ' ', "", "")]
        };
        let fits = |all: &[(u8, f64, Id, char, &'static str, &'static str)]| {
            let mut most = u8::MAX;
            loop {
                let w: f64 = all.iter().filter(|i| i.0 < most).map(|i| i.1).sum();
                if w <= side + 0.01 || most <= 1 { return (most, w) }
                most = all.iter().map(|i| i.0).filter(|n| *n < most).max().unwrap_or(0);
            }
        };
        for (all, at_end) in [(left, false), (right, true)] {
            let (most, w) = fits(all);
            let mut x = if at_end { inner - w } else { 0.0 };
            for &(n, w, id, icon, tip, key) in all.iter().filter(|i| i.0 < most) {
                let (icon, tip, key) = if id == Id::Do(Act::FullScreen) { if self.full { (Some('\u{e1ce}'), "Leave full screen", "Esc") } else { (Some('\u{e1d0}'), "Full screen", "F11") } } else { ((icon != ' ').then_some(icon), tip, key) };
                let _ = n;
                put(x, w, id, icon, "", tip, key);
                x += w;
            }
        }
        if self.count > 1 {
            put(inner / 2.0 - 78.0, B, Id::Do(Act::Prev), Some('\u{e138}'), "", "Previous", "←");
            put(inner / 2.0 + 42.0, B, Id::Do(Act::Next), Some('\u{e13a}'), "", "Next", "→");
        }
        if let Some((a, b)) = self.times() { v.push(Item { id: Id::Seek, r: R::new(a.x + a.w, a.y, b.x - a.x - a.w, a.h), icon: None, label: "", tip: "", key: "" }) }
        if let Some(f) = self.strip() {
            let (half, at) = ((f.w / s / 2.0 / PITCH).ceil() as isize + 1, self.reel.round() as isize);
            for i in (at - half).max(0)..=(at + half).min(self.count as isize - 1) {
                let x = f.middle().0 + ((i as f64 - self.reel) * PITCH - SLOT.0 / 2.0) * s;
                if x + SLOT.0 * s > f.x && x < f.x + f.w { v.push(Item { id: Id::Thumb(i as usize), r: R::new(x, f.y + 7.0 * s, SLOT.0 * s, SLOT.1 * s), icon: None, label: "", tip: "", key: "" }) }
            }
        }
        v
    }

    /// The sheets that are there while the controls are: what is on them is no click on the photo.
    pub fn sheets(&self) -> Vec<R> { let mut v: Vec<R> = self.caps().into_iter().collect(); if !self.empty { v.push(self.dock()) } v }
}

/// What an entry of a list does.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Does { Do(Act), /** Opens another list beside it. */ Sub(Kind), /** 0 is fitted. */ Zoom(f64), /** Opens the file with one of the programs; the one after the last: any other. */ With(usize) }
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind { Photo, More, Zoom, With, SetAs, Larger }
impl Kind { pub fn wide(self) -> f64 { match self { Kind::Photo | Kind::More => 256.0, Kind::Zoom => 128.0, _ => 184.0 } } }

/// Icon, name, key, and what it does. None is a line between two groups.
pub type Entry = Option<(char, &'static str, &'static str, Does)>;
const NO: char = ' ';
/// The right button's list.
pub const PHOTO: [Entry; 17] = [
    Some(('\u{e1ca}', "Copy", "Ctrl+C", Does::Do(Act::Copy))), Some(('\u{e198}', "Copy as path", "Ctrl+Shift+C", Does::Do(Act::CopyPath))), Some(('\u{e248}', "Save as…", "Ctrl+S", Does::Do(Act::Save))), None,
    Some((PEN, "Edit", "E", Does::Do(Act::Edit))), Some(('\u{eae0}', "Remove background", "", Does::Do(Act::CutOut))), Some(('\u{e0a2}', "Enlarge", "", Does::Sub(Kind::Larger))), Some(('\u{ed6e}', "Resize…", "", Does::Do(Act::Resize))), None,
    Some(('\u{e5da}', "Open with", "", Does::Sub(Kind::With))), Some(('\u{ed52}', "Share", "", Does::Do(Act::Share))), Some(('\u{e2cc}', "Set as", "", Does::Sub(Kind::SetAs))), None,
    Some(('\u{e792}', "Film strip", "F", Does::Do(Act::Strip))), Some(('\u{ed32}', "Slide show", "F5", Does::Do(Act::Slides))), None,
    Some(('\u{e4a6}', "Delete", "Del", Does::Do(Act::Delete))),
];
/// The list of the three dots. What a narrow dock has no room for is in the other one.
pub const MORE: [Entry; 12] = [
    Some(('\u{e256}', "Open…", "Ctrl+O", Does::Do(Act::Open))), Some(('\u{e3dc}', "Print…", "Ctrl+P", Does::Do(Act::Print))), Some(('\u{e6ee}', "Find text in the photo", "T", Does::Do(Act::Text))), Some(('\u{e25a}', "Show in Explorer", "", Does::Do(Act::Reveal))), None,
    Some(('\u{e792}', "Film strip", "F", Does::Do(Act::Strip))), Some(('\u{ed32}', "Slide show", "F5", Does::Do(Act::Slides))), Some(('\u{e3e2}', "Keep controls visible", "", Does::Do(Act::Pin))), None,
    Some(('\u{e5da}', "Open with", "", Does::Sub(Kind::With))), Some(('\u{e46a}', "Make default…", "", Does::Do(Act::Default))), Some(('\u{e094}', "Check for updates", env!("CARGO_PKG_VERSION"), Does::Do(Act::Update))),
];
pub const SET_AS: [Entry; 2] = [Some((NO, "Background", "", Does::Do(Act::Background))), Some((NO, "Lock screen", "", Does::Do(Act::SetLock)))];
pub const LARGER: [Entry; 2] = [Some((NO, "Twice as large", "", Does::Do(Act::Larger(2)))), Some((NO, "Four times as large", "", Does::Do(Act::Larger(4))))];
pub const ZOOMS: [(f64, &str, &str); 8] = [(0.0, "Fit", "0"), (0.1, "10%", ""), (0.25, "25%", ""), (0.5, "50%", ""), (1.0, "100%", "1"), (2.0, "200%", ""), (4.0, "400%", ""), (8.0, "800%", "")];
/// On top of the details: what one does most with what is written there.
pub const TILES: [(char, &str, Act); 4] = [('\u{ed6e}', "Resize", Act::Resize), ('\u{e198}', "Copy path", Act::CopyPath), ('\u{e6ee}', "Find text", Act::Text), ('\u{e25a}', "Folder", Act::Reveal)];

/// Where a list comes from: the mouse, a button, or a row of another list.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum From { Mouse(f64, f64), Button(R), Row(R) }

/// Its sheet, its rows (None: a line between two groups), and the point it grows out of.
#[derive(Clone, Debug)]
pub struct List { pub r: R, pub rows: Vec<Option<R>>, pub out_of: (f64, f64) }

/// `rows`: true for an entry, false for a line between two groups.
pub fn list(rows: &[bool], wide: f64, from: From, win: (f64, f64), s: f64) -> List {
    let (n, lines) = (rows.iter().filter(|r| **r).count() as f64, rows.iter().filter(|r| !**r).count() as f64);
    // in a low window the rows come closer together
    let row = ((win.1 / s - 16.0 - 8.0 - lines * 9.0) / n.max(1.0)).clamp(20.0, 32.0);
    let (w, h) = (wide * s, (8.0 + n * row + lines * 9.0) * s);
    let inside = |v: f64, len: f64, all: f64| v.min(all - len - 8.0 * s).max((all - len).clamp(0.0, 8.0 * s));
    let (x, y, out_of) = match from {
        From::Mouse(x, y) => (if x + w > win.0 - 8.0 * s && x - w >= 8.0 * s { x - w } else { x }, y, (x, y)),
        From::Button(b) => { let up = b.y > win.1 / 2.0; (b.x + b.w / 2.0 - w / 2.0, if up { b.y - 8.0 * s - h } else { b.y + b.h + 8.0 * s }, (b.x + b.w / 2.0, if up { b.y - 8.0 * s } else { b.y + b.h + 8.0 * s })) }
        From::Row(r) => { let right = r.x + r.w + 8.0 * s + w <= win.0 - 8.0 * s; (if right { r.x + r.w + 8.0 * s } else { r.x - 8.0 * s - w }, r.y - 4.0 * s, (if right { r.x + r.w } else { r.x }, r.y + r.h / 2.0)) }
    };
    let r = R::new(inside(x, w, win.0), inside(y, h, win.1), w, h).even();
    let mut at = r.y + 4.0 * s;
    let rows = rows.iter().map(|&entry| {
        let h = if entry { row } else { 9.0 } * s;
        at += h;
        entry.then(|| R::new(r.x + 4.0 * s, at - h, r.w - 8.0 * s, h))
    }).collect();
    List { r, rows, out_of }
}

/// The window that asks for a new size.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Ask { Width, Height, Link, Percent(u32), Cancel, Save }
pub fn resize_box(win: (f64, f64), s: f64) -> (R, Vec<(Ask, R)>) {
    let r = boxed(win, 360.0, 232.0, s);
    let at = |x: f64, y: f64, w: f64, h: f64| r.part(x, y, w, h, s);
    let mut v = vec![(Ask::Width, at(20.0, 76.0, 136.0, 36.0)), (Ask::Link, at(162.0, 76.0, 36.0, 36.0)), (Ask::Height, at(204.0, 76.0, 136.0, 36.0))];
    for (i, p) in [25, 50, 75, 200].into_iter().enumerate() { v.push((Ask::Percent(p), at(20.0 + i as f64 * 82.0, 124.0, 74.0, 32.0))) }
    v.push((Ask::Save, at(20.0, 180.0, 96.0, 32.0)));
    v.push((Ask::Cancel, at(124.0, 180.0, 76.0, 32.0)));
    (r, v)
}

/// A question with its text, which takes `text` high, and the two answers: yes, no.
pub fn question(win: (f64, f64), text: f64, yes: f64, no: f64, s: f64) -> (R, [R; 2]) {
    let r = boxed(win, 360.0, 20.0 + 20.0 + 8.0 + text + 20.0 + 32.0 + 20.0, s);
    let y = r.h / s - 52.0;
    (r, [r.part(20.0, y, yes, 32.0, s), r.part(28.0 + yes, y, no, 32.0, s)])
}

fn boxed(win: (f64, f64), w: f64, h: f64, s: f64) -> R { R::new((win.0 - w * s) / 2.0, ((win.1 - h * s) / 2.0).max(0.0), w * s, h * s).even() }

/// The card that asks whether this should be the program for pictures: itself, its six kinds of files, and its two buttons.
pub fn offer(b: &Input) -> (R, [R; 6], [R; 2]) {
    let (c, s) = (b.card(320.0, 284.0), b.scale);
    (c, std::array::from_fn(|i| c.part(20.0 + (i % 2) as f64 * 142.0, 100.0 + (i / 2) as f64 * 40.0, 138.0, 36.0, s)), [c.part(20.0, 232.0, 112.0, 32.0, s), c.part(140.0, 232.0, 80.0, 32.0, s)])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buttons_never_overlap_or_leave_the_window() {
        for scale in [1.0, 1.5, 2.25] {
            for w in [LEAST.0 as i32, 500, 540, 580, 700, 760, 870, 1280, 3840] {
                for (edit, video, full, info) in [(false, false, false, false), (true, false, false, false), (false, true, false, false), (false, true, true, false), (false, false, true, true), (false, false, false, true)] {
                    let i = Input { win: (w as f64 * scale, 600.0 * scale), scale, edit, video, full, info, strip: true, idx: 3, count: 9, reel: 3.0, beside: (f64::from(info), f64::from(edit)), ..Default::default() };
                    let (d, v) = (i.dock(), i.items());
                    assert!(d.x >= 11.0 * scale && d.x + d.w <= i.win.0 - 11.0 * scale, "{d:?} at {w}");
                    let v: Vec<_> = v.into_iter().filter(|i| !matches!(i.id, Id::Thumb(_))).collect();
                    assert!(v.iter().all(|i| i.r.w > 30.0 * scale), "too narrow at {w}");
                    for (n, a) in v.iter().enumerate() {
                        assert!(a.r.x >= 0.0 && a.r.x + a.r.w <= i.win.0 + 0.01 && a.r.y + a.r.h <= i.win.1, "{:?} at {w}", a.id);
                        for b in &v[n + 1..] {
                            let apart = a.r.x + a.r.w <= b.r.x + 0.01 || b.r.x + b.r.w <= a.r.x + 0.01 || a.r.y + a.r.h <= b.r.y + 0.01 || b.r.y + b.r.h <= a.r.y + 0.01;
                            assert!(apart, "{:?} and {:?} at {w} x {scale}", a.id, b.id);
                        }
                    }
                    // what there is no room for goes, but never the way to everything else
                    let has = |a: Act| v.iter().any(|i| i.id == Id::Do(a));
                    assert!(has(Act::More) || edit, "no list at {w}");
                    assert!(has(Act::Farther) == has(Act::Closer));
                    assert!(w < 760 || info || edit || video || has(Act::OpenWith) && has(Act::Info) && has(Act::Closer), "room for all at {w}");
                }
            }
        }
    }

    #[test]
    fn the_photo_has_all_the_window() {
        let i = Input { win: (1264.0, 792.0), scale: 1.0, strip: true, count: 9, ..Default::default() };
        assert_eq!(i.area(), R::new(0.0, 0.0, 1264.0, 792.0));
        assert_eq!(Input { info: true, ..i }.area(), R::new(0.0, 0.0, 928.0, 792.0));
        assert_eq!(Input { edit: true, ..i }.area(), R::new(24.0, 64.0, 912.0, 640.0));
        assert_eq!(Input { pin: true, ..i }.area(), R::new(0.0, 60.0, 1264.0, 792.0 - 60.0 - 160.0));
        // a narrow one keeps it, the card lies over it
        assert_eq!(Input { win: (600.0, 500.0), info: true, ..i }.area(), R::new(0.0, 0.0, 600.0, 500.0));
    }

    #[test]
    fn the_dock_is_as_drawn() {
        let i = Input { win: (1264.0, 792.0), scale: 1.0, strip: true, idx: 11, count: 348, reel: 11.0, ..Default::default() };
        assert_eq!(i.dock(), R::new(276.0, 644.0, 712.0, 132.0));
        assert_eq!(i.gate(), Some(R::new(595.0, 655.0, 74.0, 52.0)));
        let v = i.items();
        let at = |id: Id| v.iter().find(|i| i.id == id).unwrap().r;
        assert_eq!((at(Id::Thumb(11)), at(Id::Thumb(13)).x), (R::new(599.0, 659.0, 66.0, 44.0), 739.0));
        assert_eq!((at(Id::Do(Act::Edit)).x, at(Id::Do(Act::Prev)).x, at(Id::Do(Act::FullScreen)).x), (284.0, 554.0, 944.0));
        // half way to the next one the film has run half way
        let half = Input { reel: 11.5, ..i }.items();
        assert_eq!(half.iter().find(|i| i.id == Id::Thumb(12)).unwrap().r.x, 634.0);
        // one picture alone has no strip and no arrows
        let one = Input { count: 1, idx: 0, reel: 0.0, ..i };
        assert!(one.strip().is_none() && one.count().is_none() && !one.items().iter().any(|i| i.id == Id::Do(Act::Next)));
    }

    #[test]
    fn the_corner_closes() {
        let i = Input { win: (1264.0, 792.0), scale: 1.0, ..Default::default() };
        assert_eq!((i.cap_at(1263.0, 0.0), i.cap_at(1200.0, 20.0), i.cap_at(1140.0, 47.0)), (Some(Act::Shut), Some(Act::Max), Some(Act::Min)));
        assert!(i.cap_at(1100.0, 10.0).is_none() && i.cap_at(1263.0, 48.0).is_none() && Input { full: true, ..i }.cap_at(1263.0, 0.0).is_none());
    }

    #[test]
    fn lists_stay_inside_the_window() {
        let rows: Vec<bool> = [3, 4, 3, 2, 1].iter().enumerate().flat_map(|(n, k)| std::iter::repeat_n(false, (n > 0) as usize).chain(std::iter::repeat_n(true, *k))).collect();
        for s in [1.0, 2.0] { for at in [(0.0, 0.0), (479.0, 340.0), (200.0, 399.0), (300.0, 20.0)] {
            let win = (LEAST.0 * s, LEAST.1 * s);
            let l = list(&rows, 256.0, From::Mouse(at.0 * s, at.1 * s), win, s);
            let sub = list(&[true; 9], 184.0, From::Row(l.rows[5].unwrap()), win, s);
            for r in [l.r, sub.r] { assert!(r.x >= 0.0 && r.y >= 0.0 && r.x + r.w <= win.0 && r.y + r.h <= win.1, "{r:?} {at:?} {s}") }
            let real: Vec<R> = l.rows.iter().flatten().copied().collect();
            assert_eq!(real.len(), 13);
            for w in real.windows(2) { assert!(w[0].y + w[0].h <= w[1].y + 0.01) }
            assert!(real[12].y + real[12].h <= l.r.y + l.r.h);
        } }
        // over a button at the bottom, grown out of it
        let l = list(&[true; 5], 128.0, From::Button(R::new(800.0, 740.0, 52.0, 32.0)), (1264.0, 792.0), 1.0);
        assert_eq!((l.r.x, l.r.y + l.r.h, l.out_of), (762.0, 732.0, (826.0, 732.0)));
    }
}
