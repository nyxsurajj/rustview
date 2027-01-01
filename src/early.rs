//! The first picture, drawn without the graphics card: its driver takes longer to start than a photo takes to decode.
use crate::{decode::Img, look, view};
use windows::Win32::{Foundation::HWND, Graphics::Gdi::*};

/// Around the photo, blue first.
const BG: [u32; 3] = [look::CANVAS & 255, look::CANVAS >> 8 & 255, look::CANVAS >> 16 & 255];

/// A picture as it will be seen in the window, upright and opaque.
pub struct Early { w: usize, h: usize, px: Vec<u8>, full: (f64, f64) }

/// `i` made small enough for the window, opaque, still in stored order.
pub fn boxed(i: &Img, win: (u32, u32)) -> Img {
    let (iw, ih) = (i.w as usize, i.h as usize);
    let (_, up) = view::upright(i.orientation, i.w as f64, i.h as f64);
    // whole pixels are averaged, k x k at a time; GDI does the rest of the way
    let k = ((1.0 / view::fit(up, (win.0.max(1) as f64, win.1.max(1) as f64))) as usize).clamp(1, iw.min(ih));
    let (sw, sh) = (iw / k, ih / k);
    let mut small = vec![0u8; sw * sh * 4];
    let rows = sh.div_ceil(4).max(1);
    std::thread::scope(|s| {
        for (n, part) in small.chunks_mut(rows * sw * 4).enumerate() {
            s.spawn(move || {
                let mut sum = vec![[0u32; 4]; sw];
                for (y, out) in part.chunks_exact_mut(sw * 4).enumerate() {
                    sum.fill([0; 4]);
                    for line in 0..k {
                        let at = ((n * rows + y) * k + line) * iw * 4;
                        for (t, px) in sum.iter_mut().zip(i.bgra[at..at + sw * k * 4].chunks_exact(k * 4)) {
                            for p in px.as_chunks::<4>().0 { for c in 0..4 { t[c] += p[c] as u32 } }
                        }
                    }
                    let n = (k * k) as u32;
                    for (o, t) in out.as_chunks_mut::<4>().0.iter_mut().zip(&sum) {
                        let clear = 255 - t[3] / n;
                        for c in 0..3 { o[c] = (t[c] / n + BG[c] * clear / 255).min(255) as u8 }
                    }
                }
            });
        }
    });
    Img { w: sw as u32, h: sh as u32, bgra: small, orientation: i.orientation }
}

pub fn shrink(i: &Img, full: Option<(u32, u32)>, win: (u32, u32)) -> Early {
    let full = full.unwrap_or((i.w, i.h));
    let full = view::upright(i.orientation, full.0 as f64, full.1 as f64).1;
    let b = boxed(i, win);
    // exactly as large as it will be drawn: then it only has to be copied, and that is done by the thread of the window
    let (w, h) = drawn(full, (win.0.max(1) as f64, win.1.max(1) as f64));
    let (sw, sh) = if i.orientation >= 5 { (h, w) } else { (w, h) };
    let mut small = sized(&b.bgra, (b.w as usize, b.h as usize), (sw, sh));
    if i.orientation > 1 {
        let (m, _) = view::upright(i.orientation, sw as f64, sh as f64);
        // from one pixel to the next, and from one line to the next, it is always as far
        let (first, across, down) = (m.at(0.5, 0.5), m.b as isize * w as isize + m.a as isize, m.d as isize * w as isize + m.c as isize);
        let first = first.1 as isize * w as isize + first.0 as isize;
        let mut turned = vec![[0u8; 4]; w * h];
        for (y, line) in small.as_chunks::<4>().0.chunks_exact(sw).enumerate() {
            let mut at = first + y as isize * down;
            for p in line { turned[at as usize] = *p; at += across; }
        }
        small = turned.into_flattened();
    }
    Early { w, h, px: small, full }
}

/// How large it is in an area of this size, in whole pixels.
fn drawn(full: (f64, f64), area: (f64, f64)) -> (usize, usize) {
    let z = view::fit(full, area);
    (((full.0 * z).round() as usize).max(1), ((full.1 * z).round() as usize).max(1))
}

/// The rest of the way, to exactly this size: each new pixel is what lies under it, in parts of 256.
fn sized(px: &[u8], (sw, sh): (usize, usize), (w, h): (usize, usize)) -> Vec<u8> {
    if (sw, sh) == (w, h) { return px.to_vec() }
    let parts = |from: usize, to: usize| -> Vec<(usize, [u16; 4])> {
        let k = from as f64 / to as f64;
        (0..to).map(|i| {
            // at least as wide as a pixel: enlarged, it is a mixture of two
            let (mid, half) = ((i as f64 + 0.5) * k, k.max(1.0) / 2.0);
            let (a, b) = ((mid - half).max(0.0), (mid + half).min(from as f64));
            let first = (a as usize).min(from - 1);
            let upto = |x: f64| ((x.min(b) - a).max(0.0) / (b - a) * 256.0).round() as u16;
            // the last one has all the rest, so that the sum is always the same
            (first, std::array::from_fn(|j| (if j == 3 { 256 } else { upto((first + j + 1) as f64) }) - if j == 0 { 0 } else { upto((first + j) as f64) }))
        }).collect()
    };
    let (across, down) = (parts(sw, w), parts(sh, h));
    let mut out = vec![0u8; w * h * 4];
    let rows = h.div_ceil(6).max(1);
    std::thread::scope(|s| for (out, down) in out.chunks_mut(rows * w * 4).zip(down.chunks(rows)) {
        let across = &across;
        s.spawn(move || {
            let mut line = vec![0u16; sw * 4];
            for (out, (first, part)) in out.chunks_exact_mut(w * 4).zip(down) {
                line.fill(0);
                for (j, n) in part.iter().enumerate().filter(|p| *p.1 > 0) {
                    let at = (first + j).min(sh - 1) * sw * 4;
                    for (l, p) in line.iter_mut().zip(&px[at..at + sw * 4]) { *l += *p as u16 * n }
                }
                let line = line.as_chunks::<4>().0;
                for (o, (first, part)) in out.as_chunks_mut::<4>().0.iter_mut().zip(across) {
                    let mut sum = [0u32; 4];
                    for (j, n) in part.iter().enumerate() { let p = line[(first + j).min(sw - 1)]; for c in 0..4 { sum[c] += p[c] as u32 * *n as u32 } }
                    *o = sum.map(|v| (v >> 16) as u8);
                }
            }
        });
    });
    out
}

impl Early {
    /// In `area`, with the colour of the window around it: this is all there is to see until the mouse moves.
    pub fn draw(&self, hwnd: HWND, area: crate::bars::R, win: (f64, f64)) {
        let (_, x, y) = view::View::default().place(self.full, (area.w, area.h));
        let (x, y) = ((x + area.x).round() as i32, (y + area.y).round() as i32);
        let (w, h) = drawn(self.full, (area.w, area.h));
        let (same, w, h) = ((w, h) == (self.w, self.h), w as i32, h as i32);
        let bi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER { biSize: 40, biWidth: self.w as i32, biHeight: -(self.h as i32), biPlanes: 1, biBitCount: 32, ..Default::default() }, ..Default::default()
        };
        unsafe {
            let dc = GetDC(Some(hwnd));
            let brush = CreateSolidBrush(windows::Win32::Foundation::COLORREF(look::CANVAS & 0xFF_FFFF));
            let (right, low) = (win.0 as i32, win.1 as i32);
            for (l, t, r, b) in [(0, 0, right, y), (0, y + h, right, low), (0, y, x, y + h), (x + w, y, right, y + h)] {
                if r > l && b > t { FillRect(dc, &windows::Win32::Foundation::RECT { left: l, top: t, right: r, bottom: b }, brush); }
            }
            let _ = DeleteObject(brush.into());
            if same { SetDIBitsToDevice(dc, x, y, w as u32, h as u32, 0, 0, 0, h as u32, self.px.as_ptr().cast(), &bi, DIB_RGB_COLORS); } else {
                // it was there before the window, or the window has another size meanwhile
                SetStretchBltMode(dc, HALFTONE);
                let _ = SetBrushOrgEx(dc, 0, 0, None);
                StretchDIBits(dc, x, y, w, h, 0, 0, self.w as i32, self.h as i32, Some(self.px.as_ptr().cast()), &bi, DIB_RGB_COLORS, SRCCOPY);
            }
            ReleaseDC(Some(hwnd), dc);
        }
        // that takes ten times as long as copying it
        if !same { crate::trace::event(&format!("early stretched from {} x {} to {w} x {h}", self.w, self.h)) }

    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shrinking_averages_turns_and_fills_what_is_clear() {
        // stored 8 x 4: left half white, right half clear; orientation 6: white comes out on top
        let bgra = (0..32).flat_map(|n| if n % 8 < 4 { [255; 4] } else { [0; 4] }).collect();
        let e = shrink(&Img { w: 8, h: 4, bgra, orientation: 6 }, None, (2, 4));
        assert_eq!((e.w, e.h, e.full), (2, 4, (4.0, 8.0)));
        assert_eq!((&e.px[..3], &e.px[e.px.len() - 4..e.px.len() - 1]), (&[255, 255, 255][..], &[20, 20, 20][..]));
    }

    #[test]
    fn it_has_exactly_the_size_it_is_drawn_in() {
        // a ramp from left to right stays one, whatever the size and however it lies in the file
        for (o, win) in [(1, (1264, 792)), (6, (1264, 792)), (3, (333, 777)), (8, (100, 2000))] {
            let (w, h) = (1500u32, 1000u32);
            let bgra = (0..w * h).flat_map(|n| { let v = (n % w * 255 / (w - 1)) as u8; [v, v, v, 255] }).collect();
            let e = shrink(&Img { w, h, bgra, orientation: o }, None, win);
            let (fw, fh) = if o >= 5 { (1000.0, 1500.0) } else { (1500.0, 1000.0) };
            assert_eq!((e.w, e.h), drawn((fw, fh), (win.0 as f64, win.1 as f64)));
            let at = |x: usize, y: usize| e.px[(y * e.w + x) * 4] as i32;
            let (first, last, mid) = match o { 1 => (at(0, 5), at(e.w - 1, 5), at(e.w / 2, 9)), 3 => (at(e.w - 1, 5), at(0, 5), at(e.w / 2, 9)), 6 => (at(5, 0), at(5, e.h - 1), at(9, e.h / 2)), _ => (at(5, e.h - 1), at(5, 0), at(9, e.h / 2)) };
            assert!(first < 3 && last > 251 && (mid - 127).abs() < 4, "{o}: {first} {mid} {last}");
        }
        // enlarged too: a small preview of a large picture
        let e = shrink(&Img { w: 2, h: 1, bgra: vec![0, 0, 0, 255, 200, 200, 200, 255], orientation: 1 }, Some((4000, 2000)), (400, 400));
        assert_eq!((e.w, e.h, e.px[0], e.px[399 * 4], (e.px[200 * 4] as i32 - 100).abs() < 5), (400, 200, 0, 200, true));
    }

    #[test]
    fn any_shape_is_taken() {
        for (w, h) in [(1, 1), (5000, 1), (1, 5000), (333, 777)] {
            let e = shrink(&Img { w, h, bgra: vec![200; (w * h * 4) as usize], orientation: 8 }, None, (100, 100));
            assert_eq!(e.px.len(), e.w * e.h * 4);
            assert!(e.w > 0 && e.h > 0);
        }
    }
}
