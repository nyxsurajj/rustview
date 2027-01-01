//! Decoding on worker threads: the picture asked for first, then its neighbours. Finished pictures wait as textures.
use crate::{color, decode, early::{self, Early}, gpu::{self, Picture}, preview, trace};
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::{Arc, Condvar, Mutex, MutexGuard, atomic::{AtomicIsize, Ordering::Relaxed}},
    time::SystemTime,
};
use windows::Win32::{Foundation::{E_OUTOFMEMORY, HWND, LPARAM, WPARAM}, UI::WindowsAndMessaging::{PostMessageW, WM_APP}};

/// Something the window may be waiting for is ready: it looks for itself.
pub const WM_LOADED: u32 = WM_APP + 1;
const WORKERS: usize = 3;
const BUDGET: usize = 512 << 20;
/// Larger pictures are decoded only when they are asked for.
const AHEAD_PIXELS: u64 = 64_000_000;

/// Tells a changed file from the one that was decoded.
type Stamp = (u64, Option<SystemTime>);
pub type Loaded = Result<Arc<Picture>, decode::Trouble>;

#[derive(Default)]
struct State {
    current: Option<PathBuf>,
    /// Most wanted first; the current picture leads.
    wanted: Vec<PathBuf>,
    /// The screen's long side, for a preview of the current picture; taken by the worker that makes it.
    preview: Option<u32>,
    small: Option<(PathBuf, Arc<Picture>)>,
    busy: HashSet<PathBuf>,
    /// Neighbours that are too large or cannot be read: not tried again until they are asked for.
    skipped: HashSet<PathBuf>,
    done: HashMap<PathBuf, (Stamp, Loaded)>,
    /// Goes up when everything made so far is worthless (the graphics driver was reset).
    era: u32,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);
/// The picture asked for, for the time until the graphics card can be used.
static EARLY: Mutex<Option<(PathBuf, Early)>> = Mutex::new(None);
static EARLY_DONE: Mutex<Option<PathBuf>> = Mutex::new(None);
static WORK: Condvar = Condvar::new();
static WINDOW: AtomicIsize = AtomicIsize::new(0);

fn lock() -> MutexGuard<'static, Option<State>> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn stamp(path: &Path) -> Option<Stamp> {
    std::fs::metadata(path).ok().map(|m| (m.len(), m.modified().ok()))
}

pub fn start() {
    lock().get_or_insert_default();
    for _ in 0..WORKERS {
        std::thread::spawn(worker);
    }
}

/// From now on the window is told; what was finished before is announced at once.
pub fn attach(hwnd: HWND) {
    WINDOW.store(hwnd.0 as isize, Relaxed);
    tell();
}

pub fn tell() {
    let h = WINDOW.load(Relaxed);
    if h != 0 {
        let _ = unsafe { PostMessageW(Some(HWND(h as _)), WM_LOADED, WPARAM(0), LPARAM(0)) };
    }
}

/// `path` is what the user looks at. Until it is there nothing else is begun.
pub fn show(path: &Path, screen: u32) {
    let now = stamp(path);
    let mut g = lock();
    let s = g.get_or_insert_default();
    if s.done.get(path).is_some_and(|(was, r)| Some(*was) != now || r.is_err()) {
        s.done.remove(path);
    }
    s.skipped.remove(path);
    // asked for again while it is on its way: what was begun goes on
    let again = s.current.as_deref() == Some(path) && s.wanted.first().is_some_and(|p| p == path);
    s.current = Some(path.into());
    s.wanted = vec![path.into()];
    if !again {
        s.small = None;
        s.preview = (!s.done.contains_key(path)).then_some(screen);
    }
    drop(g);
    WORK.notify_all();
}

/// What is on screen is no picture (a video): only neighbours are wanted.
pub fn rest() {
    let mut g = lock();
    let s = g.get_or_insert_default();
    (s.current, s.small, s.preview) = (None, None, None);
    s.wanted.clear();
}

/// The pictures probably asked for next, most likely first.
pub fn ahead(paths: Vec<PathBuf>) {
    let mut g = lock();
    let s = g.get_or_insert_default();
    s.wanted.truncate(s.current.is_some() as usize);
    s.wanted.extend(paths);
    evict(s);
    drop(g);
    WORK.notify_all();
}

/// The current picture, or a preview of it.
pub fn get(path: &Path) -> Option<Loaded> {
    let g = lock();
    let s = g.as_ref()?;
    s.done.get(path).map(|(_, r)| r.clone()).or_else(|| s.small.as_ref().filter(|(p, _)| p == path).map(|(_, p)| Ok(p.clone())))
}

/// A large picture takes long to reach the graphics card: a small copy of it is there at once.
fn show_small(path: &Path, i: &decode::Img, era: u32) {
    let large = i.w as u64 * i.h as u64 > decode::LARGE;
    if seen(path) || (gpu::ready() && !large) { return }
    if !gpu::ready() { return show_early(path, i, None) }
    let size = *EARLY_SIZE.lock().unwrap_or_else(|e| e.into_inner());
    if let Ok(p) = Picture::upload(&early::boxed(i, size), Some((i.w, i.h))) { deliver(path, p, era) }
}

/// Something of this picture is on its way to the window already.
fn seen(path: &Path) -> bool {
    lock().as_ref().is_some_and(|s| s.small.as_ref().is_some_and(|(p, _)| p == path))
        || EARLY_DONE.lock().unwrap_or_else(|e| e.into_inner()).as_deref() == Some(path)
}

fn deliver(path: &Path, p: Picture, era: u32) {
    if let Some(s) = lock().as_mut() && s.era == era && s.current.as_deref() == Some(path) && !s.done.contains_key(path) {
        s.small = Some((path.into(), Arc::new(p)));
        trace::event("small ready");
        tell();
    }
}

fn show_early(path: &Path, i: &decode::Img, full: Option<(u32, u32)>) {
    if gpu::ready() { return }
    let e = early::shrink(i, full, *EARLY_SIZE.lock().unwrap_or_else(|e| e.into_inner()));
    *EARLY.lock().unwrap_or_else(|e| e.into_inner()) = Some((path.into(), e));
    *EARLY_DONE.lock().unwrap_or_else(|e| e.into_inner()) = Some(path.into());
    trace::event("early ready");
    tell();
}

/// About how large the window will be.
pub static EARLY_SIZE: Mutex<(u32, u32)> = Mutex::new((1280, 800));

pub fn take_early(path: &Path) -> Option<Early> {
    EARLY.lock().unwrap_or_else(|e| e.into_inner()).take().filter(|(p, _)| p == path).map(|(_, e)| e)
}

/// Everything in graphics memory is lost.
pub fn reset() {
    let mut g = lock();
    let s = g.get_or_insert_default();
    s.era += 1;
    s.done.clear();
    s.small = None;
}

fn evict(s: &mut State) {
    let size = |r: &Loaded| r.as_ref().map_or(0, |p| p.bytes());
    let mut left = BUDGET;
    let mut keep = HashSet::new();
    // the wanted ones by rank (the current one always), then whatever else fits
    for (i, p) in s.wanted.iter().enumerate() {
        if let Some((_, r)) = s.done.get(p) {
            if (i == 0 && s.current.as_ref() == Some(p)) || size(r) <= left {
                left = left.saturating_sub(size(r));
                keep.insert(p.clone());
            } else {
                s.skipped.insert(p.clone());
            }
        }
    }
    for (p, (_, r)) in &s.done {
        if !keep.contains(p) && size(r) <= left {
            left -= size(r);
            keep.insert(p.clone());
        }
    }
    s.done.retain(|p, _| keep.contains(p));
    let wanted = &s.wanted;
    s.skipped.retain(|p| wanted.contains(p));
}

enum Job { Small(PathBuf, u32), Whole(PathBuf, bool) }

fn next(s: &mut State) -> Option<Job> {
    let free = |s: &State, p: &PathBuf| !s.busy.contains(p) && !s.done.contains_key(p) && !s.skipped.contains(p);
    if let Some(p) = s.wanted.first().filter(|p| s.current.as_ref() == Some(*p) && free(s, p)).cloned() {
        s.busy.insert(p.clone());
        return Some(Job::Whole(p, true));
    }
    if let (Some(side), Some(p)) = (s.preview.take(), s.current.clone()) && !s.done.contains_key(&p) {
        return Some(Job::Small(p, side));
    }
    // a neighbour already decoded counts against the budget only when it is kept: evict() decides
    let p = s.wanted.iter().find(|p| s.current.as_ref() != Some(*p) && free(s, p)).cloned()?;
    s.busy.insert(p.clone());
    Some(Job::Whole(p, false))
}

/// Only the user's own step may download a picture from the cloud.
fn in_cloud(path: &Path) -> bool {
    use std::os::windows::fs::MetadataExt;
    const OFFLINE_OR_RECALL: u32 = 0x1000 | 0x40000 | 0x400000;
    std::fs::metadata(path).is_ok_and(|m| m.file_attributes() & OFFLINE_OR_RECALL != 0)
}

/// A decoder that panics over a broken file costs only that file.
fn guarded(path: &Path, most: u64) -> windows::core::Result<decode::Img> {
    std::panic::catch_unwind(|| decode::whole(path, most)).unwrap_or_else(|_| Err(windows::core::Error::new(windows::Win32::Foundation::E_FAIL, "The file is damaged.")))
}

fn worker() {
    decode::com_init();
    let mut g = lock();
    loop {
        let Some((job, era)) = g.as_mut().and_then(|s| next(s).map(|j| (j, s.era))) else {
            g = WORK.wait(g).unwrap_or_else(|e| e.into_inner());
            continue;
        };
        drop(g);
        match job {
            Job::Small(path, side) => {
                if let Some(p) = small(&path, side) { deliver(&path, p, era) }
                g = lock();
            }
            Job::Whole(path, asked) => {
                let was = stamp(&path);
                let r = if !asked && in_cloud(&path) { Err(E_OUTOFMEMORY.into()) } else {
                    guarded(&path, if asked { decode::MAX_PIXELS } else { AHEAD_PIXELS }).and_then(|i| {
                        if asked { trace::event("decoded"); show_small(&path, &i, era) }
                        Picture::upload(&i, None)
                    })
                }.map_err(|e| asked.then(|| decode::trouble(&path, &e)));
                g = lock();
                let Some(s) = g.as_mut() else { continue };
                s.busy.remove(&path);
                let current = s.current.as_ref() == Some(&path);
                if s.era == era {
                    match r {
                        Ok(p) => { s.done.insert(path, (was.unwrap_or_default(), Ok(Arc::new(p)))); }
                        Err(Some(t)) => { s.done.insert(path, (was.unwrap_or_default(), Err(t))); }
                        // the user may have come to it meanwhile: then it is taken again without the limits
                        Err(None) if !current => { s.skipped.insert(path); }
                        Err(None) => {}
                    }
                    evict(s);
                }
                if current { tell() }
                WORK.notify_all();
            }
        }
    }
}

fn small(path: &Path, screen: u32) -> Option<Picture> {
    // half the screen's size is enough for the moment it is seen
    let Some(p) = preview::read(path, (screen / 2).clamp(320, 1600)) else {
        let (img, full) = decode::quarter(path, (!gpu::ready()).then(|| *EARLY_SIZE.lock().unwrap_or_else(|e| e.into_inner())))?;
        if seen(path) { return None }
        show_early(path, &img, Some(full));
        // the whole is there long before the graphics card is
        if (full.0 as u64 * full.1 as u64) < decode::LARGE { return None }
        return Picture::upload(&img, Some(full)).ok();
    };
    // as large as the picture itself (some RAWs have only that one): it is being decoded already
    if preview::jpeg_info(&p.jpeg).size.is_none_or(|(w, h)| w.max(h) > 2400) { return None }
    let mut img = decode::jpeg(&p.jpeg, AHEAD_PIXELS).ok()?;
    if let Some(icc) = &p.icc && preview::jpeg_icc(&p.jpeg).is_none() { color::to_srgb(&mut img.bgra, icc); }
    // a RAW's size is not known yet: large enough to be fitted to the window
    let full = p.main.unwrap_or((img.w * 8, img.h * 8));
    let img = decode::Img { orientation: p.orientation, ..img };
    show_early(path, &img, Some(full));
    Picture::upload(&img, Some(full)).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paths(n: &[&str]) -> Vec<PathBuf> { n.iter().map(PathBuf::from).collect() }

    #[test]
    fn the_current_picture_comes_first_then_its_preview_then_neighbours() {
        let mut s = State { current: Some("a".into()), wanted: paths(&["a", "b", "c"]), preview: Some(1000), ..Default::default() };
        assert!(matches!(next(&mut s), Some(Job::Whole(p, true)) if p == Path::new("a")));
        assert!(matches!(next(&mut s), Some(Job::Small(p, 1000)) if p == Path::new("a")));
        assert!(matches!(next(&mut s), Some(Job::Whole(p, false)) if p == Path::new("b")));
        s.skipped.insert("c".into());
        assert!(next(&mut s).is_none());
    }

    #[test]
    fn beside_a_video_pictures_are_only_neighbours() {
        let mut s = State { wanted: paths(&["b", "c"]), ..Default::default() };
        assert!(matches!(next(&mut s), Some(Job::Whole(p, false)) if p == Path::new("b")));
        assert!(matches!(next(&mut s), Some(Job::Whole(p, false)) if p == Path::new("c")));
    }

    #[test]
    fn failed_neighbours_are_forgotten_once_they_are_far_away() {
        let mut s = State { wanted: paths(&["a", "b"]), skipped: paths(&["b", "z"]).into_iter().collect(), ..Default::default() };
        evict(&mut s);
        assert_eq!(s.skipped, paths(&["b"]).into_iter().collect());
    }
}
