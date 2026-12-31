//! Small pictures for the strip, from Windows' own thumbnail cache.
use crate::{decode::{self, Img}, gpu::Picture, loader, wide};
use std::{collections::HashMap, path::{Path, PathBuf}, sync::{Arc, Condvar, Mutex, Once}};
use windows::{Win32::{Foundation::SIZE, Graphics::Gdi::*, UI::Shell::*}, core::PCWSTR};

#[derive(Default)]
struct State { wanted: Vec<PathBuf>, done: HashMap<PathBuf, Option<Arc<Picture>>> }
static STATE: Mutex<Option<State>> = Mutex::new(None);
static WORK: Condvar = Condvar::new();
static BEGIN: Once = Once::new();

/// Those on screen, nearest first. The others are not waited for any more.
pub fn want(paths: Vec<PathBuf>) {
    BEGIN.call_once(|| for _ in 0..2 { std::thread::spawn(worker); });
    let mut g = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let s = g.get_or_insert_default();
    if s.done.len() > 500 { s.done.retain(|p, _| paths.contains(p)) }
    s.wanted = paths.into_iter().filter(|p| !s.done.contains_key(p)).collect();
    if !s.wanted.is_empty() { WORK.notify_all() }
}

pub fn get(path: &Path) -> Option<Arc<Picture>> {
    STATE.lock().unwrap_or_else(|e| e.into_inner()).as_ref()?.done.get(path)?.clone()
}

/// The graphics driver was reset, or the file `path` was changed.
pub fn forget(path: Option<&Path>) {
    if let Some(s) = STATE.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        match path { Some(p) => { s.done.remove(p); } None => s.done.clear() }
    }
}

fn worker() {
    decode::com_init();
    let mut g = STATE.lock().unwrap_or_else(|e| e.into_inner());
    loop {
        let Some(p) = g.as_mut().and_then(|s| (!s.wanted.is_empty()).then(|| s.wanted.remove(0))) else {
            g = WORK.wait(g).unwrap_or_else(|e| e.into_inner());
            continue;
        };
        drop(g);
        let t = std::panic::catch_unwind(|| small(&p)).ok().flatten().and_then(|i| Picture::upload(&i, None).ok()).map(Arc::new);
        g = STATE.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(s) = g.as_mut() { s.done.insert(p, t); }
        loader::tell();
    }
}

/// From Windows; for what it has no small picture of, our own; at last the icon of its kind.
fn small(path: &Path) -> Option<Img> {
    shell(path, SIIGBF_BIGGERSIZEOK | SIIGBF_THUMBNAILONLY).or_else(|| ours(path)).or_else(|| shell(path, SIIGBF_BIGGERSIZEOK))
}

fn ours(path: &Path) -> Option<Img> {
    let i = decode::whole(path, 64_000_000).ok()?;
    let e = crate::edit::Edit::default();
    let (_, (w, h)) = crate::view::upright(i.orientation, i.w as f64, i.h as f64);
    // the short side fills the square
    let z = (160.0 / w.min(h)).min(1.0);
    let b = crate::early::boxed(&i, ((w * z).ceil() as u32, (h * z).ceil() as u32));
    Some(crate::edit::render(&b, &e))
}

fn shell(path: &Path, how: SIIGBF) -> Option<Img> {
    unsafe {
        let f: IShellItemImageFactory = SHCreateItemFromParsingName(PCWSTR(wide(path).as_ptr()), None).ok()?;
        let b = f.GetImage(SIZE { cx: 160, cy: 160 }, how).ok()?;
        let mut m = BITMAP::default();
        GetObjectW(b.into(), size_of::<BITMAP>() as i32, Some((&raw mut m).cast()));
        let (w, h) = (m.bmWidth, m.bmHeight.abs());
        let mut bi = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: 40, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..Default::default() }, ..Default::default() };
        let mut bgra = vec![0u8; (w * h * 4).max(0) as usize];
        let dc = GetDC(None);
        let n = GetDIBits(dc, b, 0, h as u32, Some(bgra.as_mut_ptr().cast()), &mut bi, DIB_RGB_COLORS);
        ReleaseDC(None, dc);
        let _ = DeleteObject(b.into());
        if n == 0 || bgra.is_empty() { return None }
        // pictures without alpha come with zeros there
        if bgra.as_chunks::<4>().0.iter().all(|p| p[3] == 0) { for p in bgra.as_chunks_mut::<4>().0 { p[3] = 255 } }
        Some(Img { w: w as u32, h: h as u32, bgra, orientation: 1 })
    }
}
