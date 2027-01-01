//! Where the picture is in the window: pure arithmetic, no Windows calls.

/// x' = x*a + y*c + e, y' = x*b + y*d + f (the layout of Direct2D's Matrix3x2).
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Mat { pub a: f64, pub b: f64, pub c: f64, pub d: f64, pub e: f64, pub f: f64 }

impl Mat {
    pub const fn scale(x: f64, y: f64) -> Mat { Mat { a: x, b: 0.0, c: 0.0, d: y, e: 0.0, f: 0.0 } }
    pub const fn shift(x: f64, y: f64) -> Mat { Mat { a: 1.0, b: 0.0, c: 0.0, d: 1.0, e: x, f: y } }
    /// To the right, about the corner.
    pub fn turn(angle: f64) -> Mat { let (s, c) = angle.sin_cos(); Mat { a: c, b: s, c: -s, d: c, e: 0.0, f: 0.0 } }
    /// First `self`, then `o`.
    pub fn then(self, o: Mat) -> Mat {
        Mat {
            a: self.a * o.a + self.b * o.c, b: self.a * o.b + self.b * o.d,
            c: self.c * o.a + self.d * o.c, d: self.c * o.b + self.d * o.d,
            e: self.e * o.a + self.f * o.c + o.e, f: self.e * o.b + self.f * o.d + o.f,
        }
    }
    pub fn inverse(self) -> Mat {
        let n = self.a * self.d - self.b * self.c;
        let (a, b, c, d) = (self.d / n, -self.b / n, -self.c / n, self.a / n);
        Mat { a, b, c, d, e: -(self.e * a + self.f * c), f: -(self.e * b + self.f * d) }
    }
    pub fn at(self, x: f64, y: f64) -> (f64, f64) { (x * self.a + y * self.c + self.e, x * self.b + y * self.d + self.f) }
}

/// Turns a stored picture of `w` x `h` upright by its EXIF orientation; also the upright size.
pub fn upright(orientation: u8, w: f64, h: f64) -> (Mat, (f64, f64)) {
    let m = |a, b, c, d, e, f| Mat { a, b, c, d, e, f };
    match orientation {
        2 => (m(-1.0, 0.0, 0.0, 1.0, w, 0.0), (w, h)),
        3 => (m(-1.0, 0.0, 0.0, -1.0, w, h), (w, h)),
        4 => (m(1.0, 0.0, 0.0, -1.0, 0.0, h), (w, h)),
        5 => (m(0.0, 1.0, 1.0, 0.0, 0.0, 0.0), (h, w)),
        6 => (m(0.0, 1.0, -1.0, 0.0, h, 0.0), (h, w)),
        7 => (m(0.0, -1.0, -1.0, 0.0, h, w), (h, w)),
        8 => (m(0.0, -1.0, 1.0, 0.0, 0.0, w), (h, w)),
        _ => (Mat::scale(1.0, 1.0), (w, h)),
    }
}

/// The picture's own turn followed by `turns` quarter turns to the right.
pub fn turned(orientation: u8, turns: u8, w: f64, h: f64) -> (Mat, (f64, f64)) {
    let (mut m, mut size) = upright(orientation, w, h);
    for _ in 0..turns % 4 {
        let (t, s) = upright(6, size.0, size.1);
        (m, size) = (m.then(t), s);
    }
    (m, size)
}

/// `turned`, then flipped left to right.
pub fn placed(orientation: u8, turns: u8, flip: bool, w: f64, h: f64) -> (Mat, (f64, f64)) {
    let (m, s) = turned(orientation, turns, w, h);
    (if flip { m.then(upright(2, s.0, s.1).0) } else { m }, s)
}

pub const MOST_ZOOM: f64 = 32.0;

#[derive(Clone, Copy, Default, Debug)]
pub struct View { pub zoom: Option<f64>, pub off: (f64, f64), /** Fitted also means larger than it is. */ pub fill: bool } // zoom None = fitted

impl View {
    fn fit(&self, pic: (f64, f64), win: (f64, f64)) -> f64 { if self.fill { (win.0 / pic.0).min(win.1 / pic.1).clamp(1e-6, MOST_ZOOM) } else { fit(pic, win) } }
    /// Scale and top left corner of a `pic` in a client area of `win`.
    pub fn place(&self, pic: (f64, f64), win: (f64, f64)) -> (f64, f64, f64) {
        let z = self.zoom.unwrap_or_else(|| self.fit(pic, win));
        let axis = |off: f64, p: f64, w: f64| (w - p * z) / 2.0 + kept(off, p * z, w);
        (z, axis(self.off.0, pic.0, win.0), axis(self.off.1, pic.1, win.1))
    }

    /// Changes the zoom to `z2`, with what is under `at` staying there.
    pub fn zoom_to(&mut self, at: (f64, f64), z2: f64, pic: (f64, f64), win: (f64, f64)) {
        let (z, x, y) = self.place(pic, win);
        let (u, v) = (((at.0 - x) / z).clamp(0.0, pic.0), ((at.1 - y) / z).clamp(0.0, pic.1));
        self.zoom = Some(z2);
        let axis = |at: f64, u: f64, p: f64, w: f64| kept(at - u * z2 - (w - p * z2) / 2.0, p * z2, w);
        self.off = (axis(at.0, u, pic.0, win.0), axis(at.1, v, pic.1, win.1));
    }

    /// One step of the wheel; at the fitted size it is fitted again and follows the window.
    pub fn zoom_by(&mut self, at: (f64, f64), k: f64, pic: (f64, f64), win: (f64, f64)) {
        let (z, ..) = self.place(pic, win);
        let least = self.fit(pic, win);
        let z2 = (z * k).clamp(least.min(z), MOST_ZOOM);
        if k < 1.0 && z2 <= least { *self = View { fill: self.fill, ..View::default() } } else { self.zoom_to(at, z2, pic, win) }
    }

    pub fn pan(&mut self, by: (f64, f64), pic: (f64, f64), win: (f64, f64)) {
        let (z, ..) = self.place(pic, win);
        self.off = (kept(self.off.0 + by.0, pic.0 * z, win.0), kept(self.off.1 + by.1, pic.1 * z, win.1));
    }
}

pub fn fit(pic: (f64, f64), win: (f64, f64)) -> f64 {
    (win.0 / pic.0).min(win.1 / pic.1).clamp(1e-6, 1.0)
}

/// How far from the centre the picture may be on one axis: up to its own edge, and not at all where it fits.
fn kept(off: f64, size: f64, area: f64) -> f64 {
    let most = ((size - area) / 2.0).max(0.0);
    off.clamp(-most, most)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_eight_exif_orientations_come_out_upright() {
        // upright picture: "ab" over "cd" over "ef"; how each orientation stores it, row by row
        let up = ["ab", "cd", "ef"];
        let stored: [&[&str]; 8] = [
            &["ab", "cd", "ef"], &["ba", "dc", "fe"], &["fe", "dc", "ba"], &["ef", "cd", "ab"],
            &["ace", "bdf"], &["bdf", "ace"], &["fdb", "eca"], &["eca", "fdb"],
        ];
        for (i, rows) in stored.iter().enumerate() {
            let (m, size) = upright(i as u8 + 1, rows[0].len() as f64, rows.len() as f64);
            assert_eq!(size, (2.0, 3.0));
            for (y, row) in rows.iter().enumerate() {
                for (x, c) in row.chars().enumerate() {
                    let (u, v) = m.at(x as f64 + 0.5, y as f64 + 0.5);
                    assert_eq!(up[v as usize].as_bytes()[u as usize] as char, c, "orientation {}", i + 1);
                }
            }
        }
    }

    #[test]
    fn four_turns_are_none() {
        for o in 1..=8 {
            assert_eq!(turned(o, 4, 30.0, 20.0), turned(o, 0, 30.0, 20.0));
            let (m, s) = turned(o, 1, 30.0, 20.0);
            let (u, v) = m.at(15.0, 10.0);
            assert_eq!((u, v), (s.0 / 2.0, s.1 / 2.0));
        }
    }

    #[test]
    fn a_video_fills_the_screen() {
        let mut v = View { fill: true, ..Default::default() };
        assert_eq!(v.place((1280.0, 720.0), (1920.0, 1080.0)), (1.5, 0.0, 0.0));
        v.zoom_by((960.0, 540.0), 1.2, (1280.0, 720.0), (1920.0, 1080.0));
        assert!((v.place((1280.0, 720.0), (1920.0, 1080.0)).0 - 1.8).abs() < 1e-9);
        v.zoom_by((960.0, 540.0), 0.5, (1280.0, 720.0), (1920.0, 1080.0));
        assert_eq!((v.zoom, v.place((1280.0, 720.0), (1920.0, 1080.0)).0), (None, 1.5));
    }

    #[test]
    fn zooming_keeps_the_point_under_the_cursor() {
        let (pic, win, at) = ((4000.0, 3000.0), (1000.0, 800.0), (300.0, 500.0));
        let mut v = View::default();
        v.zoom_to(at, 1.0, pic, win);
        let under = |v: &View| { let (z, x, y) = v.place(pic, win); ((at.0 - x) / z, (at.1 - y) / z) };
        let before = under(&v);
        v.zoom_by(at, 1.15, pic, win);
        let after = under(&v);
        assert!((before.0 - after.0).abs() < 1e-6 && (before.1 - after.1).abs() < 1e-6);
        for _ in 0..100 { v.zoom_by(at, 1.15, pic, win) }
        assert_eq!(v.zoom, Some(MOST_ZOOM));
        for _ in 0..100 { v.zoom_by(at, 0.87, pic, win) }
        assert!(v.zoom.is_none());
    }

    #[test]
    fn small_pictures_are_not_enlarged_and_panning_stops_at_the_edge() {
        assert_eq!(View::default().place((100.0, 50.0), (1000.0, 800.0)), (1.0, 450.0, 375.0));
        let mut v = View { zoom: Some(1.0), off: (0.0, 0.0), fill: false };
        v.pan((9999.0, 9999.0), (2000.0, 500.0), (1000.0, 800.0));
        assert_eq!(v.off, (500.0, 0.0));
    }
}
