//! The first picture, drawn without the graphics card: its driver takes longer to start than a photo takes to decode.
use crate::{decode::Img, view};
use windows::Win32::{Foundation::HWND, Graphics::Gdi::*};

/// Window background, blue first.
const BG: [u32; 3] = [24, 22, 22];

/// A picture shrunk to about the window's size, upright and opaque.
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
    let b = boxed(i, win);
    let (sw, mut small) = (b.w as usize, b.bgra);
    let (m, (w, h)) = view::upright(i.orientation, b.w as f64, b.h as f64);
    let (w, h) = (w as usize, h as usize);
    if i.orientation > 1 {
        let mut turned = vec![0u8; small.len()];
        for (n, p) in small.as_chunks::<4>().0.iter().enumerate() {
            let (u, v) = m.at((n % sw) as f64 + 0.5, (n / sw) as f64 + 0.5);
            let at = (v as usize * w + u as usize) * 4;
            turned[at..at + 4].copy_from_slice(p);
        }
        small = turned;
    }
    Early { w, h, px: small, full: view::upright(i.orientation, full.0 as f64, full.1 as f64).1 }
}

impl Early {
    /// In `area`; the bars around it get their colour, their buttons come with the graphics card.
    pub fn draw(&self, hwnd: HWND, area: crate::bars::R, win: (f64, f64)) {
        let (z, x, y) = view::View::default().place(self.full, (area.w, area.h));
        let (x, y) = (x + area.x, y + area.y);
        let (w, h) = ((self.full.0 * z).round() as i32, (self.full.1 * z).round() as i32);
        let bi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER { biSize: 40, biWidth: self.w as i32, biHeight: -(self.h as i32), biPlanes: 1, biBitCount: 32, ..Default::default() }, ..Default::default()
        };
        unsafe {
            let dc = GetDC(Some(hwnd));
            let brush = CreateSolidBrush(windows::Win32::Foundation::COLORREF(0x0020_2020));
            for r in [(0.0, 0.0, win.0, area.y), (0.0, area.y + area.h, win.0, win.1), (area.x + area.w, area.y, win.0, area.y + area.h)] {
                FillRect(dc, &windows::Win32::Foundation::RECT { left: r.0 as i32, top: r.1 as i32, right: r.2 as i32, bottom: r.3 as i32 }, brush);
            }
            let _ = DeleteObject(brush.into());
            SetStretchBltMode(dc, HALFTONE);
            let _ = SetBrushOrgEx(dc, 0, 0, None);
            StretchDIBits(dc, x.round() as i32, y.round() as i32, w, h, 0, 0, self.w as i32, self.h as i32, Some(self.px.as_ptr().cast()), &bi, DIB_RGB_COLORS, SRCCOPY);
            ReleaseDC(Some(hwnd), dc);
        }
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
        assert_eq!((&e.px[..3], &e.px[e.px.len() - 4..e.px.len() - 1]), (&[255, 255, 255][..], &[24, 22, 22][..]));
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
