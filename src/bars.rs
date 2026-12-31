//! The bars around the picture: which buttons there are, where they are and what they say. Arithmetic only; ui.rs draws and runs them.

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Act {
    Close, Next, Prev, First, Last, Delete, Copy, CopyPath, Reveal, Background, ActualSize, Fit, Right, Left, Closer, Farther, FullScreen, Slides,
    Edit, Print, Share, Info, Text, Strip, More, OpenWith, ZoomMenu, FitOrActual,
    // while editing
    Crop, FlipH, FlipV, Reset, Cancel, Save,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Id { Do(Act), Zoom, Adjust(usize), Thumb(usize) }

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct R { pub x: f64, pub y: f64, pub w: f64, pub h: f64 }
impl R {
    pub const fn new(x: f64, y: f64, w: f64, h: f64) -> R { R { x, y, w, h } }
    pub fn has(&self, x: f64, y: f64) -> bool { x >= self.x && y >= self.y && x < self.x + self.w && y < self.y + self.h }
    pub fn inset(&self, d: f64) -> R { R::new(self.x + d, self.y + d, self.w - 2.0 * d, self.h - 2.0 * d) }
}

pub struct Item { pub id: Id, pub r: R, pub icon: Option<char>, pub label: &'static str, pub tip: &'static str }

#[derive(Clone, Copy, Default, Debug)]
pub struct Input { pub win: (f64, f64), pub scale: f64, pub hidden: bool, pub edit: bool, pub strip: bool, pub info: bool, pub idx: usize, pub count: usize, pub full: bool }

/// The arrow of a list. Icons are Phosphor's (assets/fonts, made by tools/make_icons_font.py).
pub const CARET: char = '\u{e136}';

/// The window is never narrower inside: the buttons need it.
pub const LEAST: f64 = 490.0;
const TOP: f64 = 48.0;
const BOTTOM: f64 = 40.0;
const STRIP: f64 = 80.0;
const SIDE: f64 = 300.0;
const THUMB: f64 = 68.0;

impl Input {
    pub fn top(&self) -> R { if self.hidden { R::default() } else { R::new(0.0, 0.0, self.win.0, TOP * self.scale) } }
    pub fn bottom(&self) -> R {
        if self.hidden || self.edit { return R::new(0.0, self.win.1, 0.0, 0.0) }
        R::new(0.0, self.win.1 - BOTTOM * self.scale, self.win.0, BOTTOM * self.scale)
    }
    pub fn strip(&self) -> R {
        let b = self.bottom();
        if self.hidden || self.edit || !self.strip { return R::new(0.0, b.y, 0.0, 0.0) }
        R::new(0.0, b.y - STRIP * self.scale, self.win.0, STRIP * self.scale)
    }
    pub fn side(&self) -> R {
        let t = self.top().h;
        if self.hidden || !(self.edit || self.info) || self.win.0 < 2.0 * SIDE * self.scale { return R::new(self.win.0, t, 0.0, 0.0) }
        R::new(self.win.0 - SIDE * self.scale, t, SIDE * self.scale, self.strip().y - t)
    }
    /// What is left for the picture.
    pub fn area(&self) -> R {
        let t = self.top().h;
        R::new(0.0, t, self.side().x.max(1.0), (self.strip().y - t).max(1.0))
    }

    pub fn items(&self) -> Vec<Item> {
        let mut v = Vec::new();
        if self.hidden { return v }
        let s = self.scale;
        let (w, wide) = (self.win.0, self.win.0 / s);
        let mut put = |act, x: f64, y: f64, wd: f64, icon, label, tip| v.push(Item { id: Id::Do(act), r: R::new(x, y, wd * s, 36.0 * s), icon, label, tip });
        let ty = 6.0 * s;
        let mut x = 6.0 * s;
        if self.edit {
            for (act, icon, tip) in [(Act::Crop, '\u{e1d4}', "Crop"), (Act::Left, '\u{e038}', "Rotate left"), (Act::Right, '\u{e036}', "Rotate right")] {
                put(act, x, ty, 40.0, Some(icon), "", tip);
                x += 44.0 * s;
            }
            put(Act::FlipH, x, ty, 40.0, Some('\u{ed6a}'), "", "Flip left to right");
            put(Act::FlipV, x + 44.0 * s, ty, 40.0, Some('\u{ed6c}'), "", "Flip top to bottom");
            put(Act::Cancel, w - 206.0 * s, ty, 84.0, None, "Cancel", "Leave without saving (Esc)");
            put(Act::Save, w - 116.0 * s, ty, 110.0, None, "Save as…", "Save the edited picture (Ctrl+S)");
            let side = self.side();
            if side.w > 0.0 {
                put(Act::Reset, side.x + 16.0 * s, side.y + (16.0 + 4.0 * 60.0) * s, 90.0, None, "Reset", "Undo every change");
                for i in 0..4 { v.push(Item { id: Id::Adjust(i), r: R::new(side.x + 16.0 * s, side.y + (32.0 + i as f64 * 60.0) * s, side.w - 32.0 * s, 28.0 * s), icon: None, label: "", tip: "" }) }
            }
            return v;
        }
        let named = wide > 480.0;
        put(Act::Edit, x, ty, if named { 78.0 } else { 40.0 }, Some('\u{e3b4}'), if named { "Edit" } else { "" }, "Edit (E)");
        x += if named { 92.0 } else { 44.0 } * s;
        for (act, icon, tip) in [(Act::Right, '\u{e036}', "Rotate (R)"), (Act::Delete, '\u{e4a6}', "Move to the Recycle Bin (Del)"), (Act::Print, '\u{e3dc}', "Print (Ctrl+P)"),
            (Act::Share, '\u{ed52}', "Share"), (Act::More, '\u{e1fe}', "More")] {
            put(act, x, ty, 40.0, Some(icon), "", tip);
            x += 44.0 * s;
        }
        let ow = if named { 122.0 } else { 40.0 };
        put(Act::OpenWith, w - (ow + 6.0) * s, ty, ow, Some(if named { '\u{e136}' } else { '\u{e5da}' }), if named { "Open with" } else { "" }, "Open with another program");

        let by = self.bottom().y + 2.0 * s;
        put(Act::Strip, 6.0 * s, by, 40.0, Some('\u{e836}'), "", "Show the folder's pictures (B)");
        put(Act::Slides, 50.0 * s, by, 40.0, Some('\u{ed32}'), "", "Slide show (F5)");
        if wide > 560.0 {
            let c = if wide > 860.0 { w / 2.0 } else { 140.0 * s };
            put(Act::Info, c - 42.0 * s, by, 40.0, Some('\u{e2ce}'), "", "Details (I)");
            put(Act::Text, c + 2.0 * s, by, 40.0, Some('\u{e6ee}'), "", "Find text in the picture (T)");
        }
        put(Act::FullScreen, w - 46.0 * s, by, 40.0, Some(if self.full { '\u{e09a}' } else { '\u{e0a2}' }), "", "Full screen (F11)");
        put(Act::Closer, w - 94.0 * s, by, 40.0, Some('\u{e310}'), "", "Zoom in (+)");
        let slider = wide > 460.0;
        let left = if slider { 218.0 } else { 98.0 };
        put(Act::Farther, w - (left + 40.0) * s, by, 40.0, Some('\u{e30e}'), "", "Zoom out (-)");
        put(Act::ZoomMenu, w - (left + 124.0) * s, by, 80.0, None, "", "Zoom");
        put(Act::FitOrActual, w - (left + 168.0) * s, by, 40.0, Some('\u{e626}'), "", "Fit to window / actual size");
        if slider { v.push(Item { id: Id::Zoom, r: R::new(w - 212.0 * s, by, 112.0 * s, 36.0 * s), icon: None, label: "", tip: "" }) }
        let strip = self.strip();
        if strip.h > 0.0 && self.count > 0 {
            let step = (THUMB + 6.0) * s;
            let each_side = (w / 2.0 / step).ceil() as usize + 1;
            for i in self.idx.saturating_sub(each_side)..(self.idx + each_side + 1).min(self.count) {
                let x = w / 2.0 + (i as f64 - self.idx as f64) * step - THUMB / 2.0 * s;
                v.push(Item { id: Id::Thumb(i), r: R::new(x, strip.y + 6.0 * s, THUMB * s, THUMB * s), icon: None, label: "", tip: "" });
            }
        }
        v
    }

    /// Where the details of the file are written in the bottom bar, when there is room.
    pub fn details(&self) -> Option<R> {
        let b = self.bottom();
        (b.h > 0.0 && self.win.0 / self.scale > 860.0).then(|| R::new(104.0 * self.scale, b.y, self.win.0 / 2.0 - 160.0 * self.scale, b.h))
    }
}

/// The slider is even in steps of "so many times closer". 0 is the fitted size.
pub fn slider_to_zoom(t: f64, least: f64, most: f64) -> f64 { least * (most / least).powf(t.clamp(0.0, 1.0)) }
pub fn zoom_to_slider(z: f64, least: f64, most: f64) -> f64 { ((z / least).ln() / (most / least).ln()).clamp(0.0, 1.0) }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buttons_never_overlap_or_leave_the_window() {
        for scale in [1.0, 1.5, 2.25] {
            for w in [LEAST as i32, 500, 540, 580, 700, 870, 1280, 3840] {
                for edit in [false, true] {
                    let i = Input { win: (w as f64 * scale, 600.0 * scale), scale, edit, info: true, strip: true, idx: 3, count: 9, ..Default::default() };
                    let v: Vec<_> = i.items().into_iter().filter(|i| !matches!(i.id, Id::Thumb(_))).collect();
                    for (n, a) in v.iter().enumerate() {
                        assert!(a.r.x >= 0.0 && a.r.x + a.r.w <= i.win.0 + 0.01 && a.r.y + a.r.h <= i.win.1, "{:?} at {w}", a.id);
                        for b in &v[n + 1..] {
                            let apart = a.r.x + a.r.w <= b.r.x + 0.01 || b.r.x + b.r.w <= a.r.x + 0.01 || a.r.y + a.r.h <= b.r.y + 0.01 || b.r.y + b.r.h <= a.r.y + 0.01;
                            assert!(apart, "{:?} and {:?} at {w} x {scale}", a.id, b.id);
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn full_screen_leaves_everything_to_the_picture() {
        let i = Input { win: (800.0, 600.0), scale: 1.0, hidden: true, strip: true, info: true, ..Default::default() };
        assert_eq!(i.area(), R::new(0.0, 0.0, 800.0, 600.0));
        assert!(i.items().is_empty());
    }

    #[test]
    fn slider_and_zoom_agree() {
        for t in [0.0, 0.3, 1.0] { assert!((zoom_to_slider(slider_to_zoom(t, 0.2, 32.0), 0.2, 32.0) - t).abs() < 1e-9) }
        assert_eq!(slider_to_zoom(0.0, 0.2, 32.0), 0.2);
    }
}
