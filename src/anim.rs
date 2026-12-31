//! Animated GIFs. One thread puts the frames together and sends each to the window when its turn comes, so that only one of
//! them is in memory. It works on a copy of the file: the file itself stays free to be moved or deleted.
//! Derived from WinRust's photoview (MIT OR Apache-2.0).
use crate::{decode::{Img, MAX_PIXELS, com_init}, gpu::Picture};
use std::{path::PathBuf, sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed}, time::{Duration, Instant}};
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, WPARAM},
        Graphics::Imaging::*, System::Com::*,
        UI::WindowsAndMessaging::{IsIconic, PostMessageW, WM_APP},
    },
    core::{PCWSTR, w},
};

pub const WM_FRAME: u32 = WM_APP + 3; // lparam = Box<Frame>
pub type Frame = (u32, Picture);
const MAX_FILE: u64 = 256 << 20;

/// Which animation may play: the newest.
pub static GEN: AtomicU32 = AtomicU32::new(0);
/// A frame is on its way to the window; the next one waits for it.
pub static SENT: AtomicBool = AtomicBool::new(false);

struct Gif {
    dec: IWICBitmapDecoder,
    all: IWICImagingFactory,
    canvas: Vec<u8>, // premultiplied BGRA, what the frames so far have left
    size: (usize, usize),
    count: u32,
    next: u32,
    _file: Vec<u8>, // read by `dec` until it is dropped
}

unsafe fn number(q: &IWICMetadataQueryReader, name: PCWSTR) -> usize {
    let mut v = StructuredStorage::PROPVARIANT::default();
    unsafe { q.GetMetadataByName(name, &mut v) }.ok().and_then(|()| u16::try_from(&v).ok()).unwrap_or(0) as usize
}

/// A part of the canvas: left, top, width, height.
type Part = (usize, usize, usize, usize);

/// The rows of `part` that are on a canvas of this size: where each starts, in bytes, and how long it is.
fn rows((w, h): (usize, usize), (x, y, pw, ph): Part) -> impl Iterator<Item = (usize, usize)> {
    let len = pw.min(w.saturating_sub(x)) * 4;
    (y..(y + ph).min(h)).map(move |r| ((r * w + x) * 4, len)).filter(|r| r.1 > 0)
}

/// Draws `px`, a frame that fills `part`, over the canvas. A GIF's pixel is either there or not.
fn draw(canvas: &mut [u8], size: (usize, usize), part: Part, px: &[u8]) {
    for ((at, len), row) in rows(size, part).zip(px.chunks_exact(part.2 * 4)) {
        for (to, from) in canvas[at..at + len].as_chunks_mut::<4>().0.iter_mut().zip(row.as_chunks::<4>().0) {
            if from[3] != 0 {
                *to = *from;
            }
        }
    }
}

/// How long a frame stays. Files that ask for no time at all get what browsers give them.
fn delay(hundredths: usize) -> Duration {
    Duration::from_millis(if hundredths < 2 { 100 } else { hundredths as u64 * 10 })
}

impl Gif {
    /// None: not a GIF, or one with a single picture.
    fn open(file: Vec<u8>) -> Option<Gif> {
        if !file.starts_with(b"GIF8") {
            return None;
        }
        unsafe {
            let all: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
            let bytes = all.CreateStream().ok()?;
            bytes.InitializeFromMemory(&file).ok()?;
            let dec = all.CreateDecoderFromStream(&bytes, std::ptr::null(), WICDecodeMetadataCacheOnDemand).ok()?;
            let count = dec.GetFrameCount().ok().filter(|&n| n > 1)?;
            let q = dec.GetMetadataQueryReader().ok()?;
            let size = (number(&q, w!("/logscrdesc/Width")), number(&q, w!("/logscrdesc/Height")));
            let pixels = size.0 * size.1;
            (pixels > 0 && pixels as u64 <= MAX_PIXELS / 8).then(|| Gif { dec, all, canvas: vec![0; pixels * 4], size, count, next: 0, _file: file })
        }
    }

    /// The next picture and how long it stays.
    fn step(&mut self) -> windows::core::Result<(Img, Duration)> {
        unsafe {
            if self.next == 0 {
                self.canvas.fill(0);
            }
            let frame = self.dec.GetFrame(self.next)?;
            self.next = (self.next + 1) % self.count;
            let q = frame.GetMetadataQueryReader()?;
            let conv = self.all.CreateFormatConverter()?;
            conv.Initialize(&frame, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
            let (mut fw, mut fh) = (0, 0);
            conv.GetSize(&mut fw, &mut fh)?;
            let part = (number(&q, w!("/imgdesc/Left")), number(&q, w!("/imgdesc/Top")), fw as usize, fh as usize);
            // a few bytes may claim gigabytes, and a failed allocation ends the program
            if fw as u64 * fh as u64 > MAX_PIXELS / 8 {
                return Err(crate::decode::too_big());
            }
            let mut px = vec![0; part.2 * part.3 * 4];
            conv.CopyPixels(std::ptr::null(), fw * 4, &mut px)?;
            // what the canvas is afterwards: this picture stays (0, 1), its place is empty (2), or as it was before (3)
            let after = number(&q, w!("/grctlext/Disposal"));
            let before = (after == 3).then(|| self.canvas.clone());
            draw(&mut self.canvas, self.size, part, &px);
            let bgra = self.canvas.clone();
            if let Some(b) = before {
                self.canvas = b;
            } else if after == 2 {
                rows(self.size, part).for_each(|(at, len)| self.canvas[at..at + len].fill(0));
            }
            Ok((Img { w: self.size.0 as u32, h: self.size.1 as u32, bgra, orientation: 1 }, delay(number(&q, w!("/grctlext/Delay")))))
        }
    }
}

/// Plays `path` until another picture is loaded; the thread ends at once when it does not move.
pub fn play(hwnd: HWND, path: PathBuf) {
    let (g, h) = (GEN.load(Relaxed), hwnd.0 as isize);
    std::thread::spawn(move || {
        let current = || GEN.load(Relaxed) == g;
        com_init();
        if std::fs::metadata(&path).map_or(u64::MAX, |m| m.len()) > MAX_FILE { return }
        let Some(mut gif) = std::fs::read(&path).ok().and_then(Gif::open) else { return };
        let hwnd = HWND(h as _);
        let mut due = Instant::now();
        SENT.store(false, Relaxed);
        while current() {
            let Ok((img, stay)) = gif.step() else { return };
            let Ok(pic) = Picture::upload(&img, None) else { return };
            // a window that is busy or minimized gets the frames later, not all at once
            while current() && (Instant::now() < due || SENT.load(Relaxed) || unsafe { IsIconic(hwnd) }.as_bool()) {
                std::thread::sleep(due.saturating_duration_since(Instant::now()).clamp(Duration::from_millis(1), Duration::from_millis(50)));
            }
            if !current() { return }
            SENT.store(true, Relaxed);
            due = Instant::now() + stay;
            let ptr = Box::into_raw(Box::new((g, pic) as Frame));
            if unsafe { PostMessageW(Some(hwnd), WM_FRAME, WPARAM(0), LPARAM(ptr as isize)) }.is_err() {
                drop(unsafe { Box::from_raw(ptr) });
                return; // the window is gone
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    // 4 x 2: all red, 50 ms; blue at (1, 1) and (2, 1), no time given, its place emptied afterwards; green at (0, 0),
    // 200 ms, taken back afterwards
    const FILE: &[u8] = &[
        71, 73, 70, 56, 57, 97, 4, 0, 2, 0, 240, 0, 0, 255, 0, 0, 0, 0, 0, 33, 255, 11, 78, 69, 84, 83, 67, 65, 80, 69, 50, 46, 48, 3, 1, 0, 0, 0,
        33, 249, 4, 4, 5, 0, 0, 0, 44, 0, 0, 0, 0, 4, 0, 2, 0, 0, 2, 3, 132, 111, 5, 0,
        33, 249, 4, 8, 0, 0, 0, 0, 44, 1, 0, 1, 0, 2, 0, 1, 0, 128, 0, 0, 255, 0, 0, 0, 2, 2, 4, 10, 0,
        33, 249, 4, 12, 20, 0, 0, 0, 44, 0, 0, 0, 0, 1, 0, 1, 0, 128, 0, 255, 0, 0, 0, 0, 2, 2, 68, 1, 0, 59,
    ];

    #[test]
    fn frames_build_on_what_the_ones_before_left() {
        com_init();
        let mut gif = Gif::open(FILE.to_vec()).unwrap();
        let mut next = || {
            let (i, stay) = gif.step().unwrap();
            let letter = |p: &[u8; 4]| match p { [0, 0, 255, 255] => 'r', [255, 0, 0, 255] => 'b', [0, 255, 0, 255] => 'g', [0, 0, 0, 0] => '.', _ => '?' };
            (i.bgra.as_chunks::<4>().0.iter().map(letter).collect::<String>(), stay.as_millis())
        };
        for _ in 0..2 {
            assert_eq!(next(), ("rrrrrrrr".into(), 50));
            assert_eq!(next(), ("rrrrrbbr".into(), 100));
            assert_eq!(next(), ("grrrr..r".into(), 200));
        }
    }

    #[test]
    fn a_still_or_broken_gif_is_left_to_the_decoder() {
        com_init();
        assert!(Gif::open([&FILE[..62], &[59]].concat()).is_none());
        assert!(Gif::open(b"\x89PNG".to_vec()).is_none());
        assert!(Gif::open(FILE[..30].to_vec()).is_none());
    }
}
