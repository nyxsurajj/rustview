//! How everything that floats over the photo looks. Nothing is changed here but what is found out on the way: where things are whose place
//! depends on their text (`spots`, `cards`, `name_at`).
use super::{App, Ask, List, Question, Resize, video};
use crate::{bars::{self, Act, Id, Input, Item, R}, edit::{self, Edit}, gpu::{Align, Painter}, look::*, setup, thumbs, tools};

pub(super) fn over(p: &Painter, a: &App, b: &Input) {
    a.spots.borrow_mut().clear();
    a.cards.borrow_mut().clear();
    let (s, far) = (b.scale, if a.calm { 0.0 } else { 1.0 });
    on_photo(p, a, b);
    if a.pic.is_none() { instead(p, a, b) }
    let c = if b.empty { 1.0 } else { a.chrome.v };
    if c > 0.0 {
        // from above and from below, all at once
        let (up, down) = ((0.0, -8.0 * s * (1.0 - c) * far), (0.0, 8.0 * s * (1.0 - c) * far));
        let all = R::new(0.0, 0.0, b.win.0, b.win.1);
        p.group(c, 1.0, (0.0, 0.0), up, R { h: 90.0 * s, ..all }, || { name(p, a, b); caps(p, a, b) });
        let t = a.docked.v;
        if !b.empty { for (edit, seen) in [(false, c * (1.0 - t)), (true, c * t)] {
            let b = Input { edit, ..*b };
            let r = b.dock();
            p.group(seen, 1.0, (0.0, 0.0), down, R::new(r.x - 60.0 * s, r.y - 60.0 * s, r.w + 120.0 * s, r.h + 120.0 * s), || dock(p, a, &b));
        } }
    }
    beside(p, a.side.v, far, b.card(bars::INFO, 560.0), s, || info(p, a, b));
    beside(p, a.tools.v, far, b.light_card(), s, || if let Some(e) = &a.edit { light(p, a, e, b) });
    beside(p, a.offered.v, far, bars::offer(b).0, s, || offer(p, a, b));
    message(p, a, b, c, far);
    tip(p, a, b, far);
    for l in [&a.left, &a.list].into_iter().flatten() { list(p, b, l, far) }
    if let Some(q) = &a.question && a.dim.seen() {
        p.fill(R::new(0.0, 0.0, b.win.0, b.win.1), 0.0, faded(DIMMED, a.dim.v));
        let r = match q { Question::Size(_) => bars::resize_box(b.win, s).0, Question::Ask(q) => asked(q, b).0 };
        p.group(a.dim.v, 1.0 - 0.04 * (1.0 - a.dim.v) * far, r.middle(), (0.0, 0.0), r.inset(-60.0 * s), || match q { Question::Size(q) => size(p, q, b), Question::Ask(q) => question(p, q, b) });
    }
}

/// A colour, less of it.
fn faded(c: u32, seen: f64) -> u32 { ((c >> 24) as f64 * seen).round() as u32 * 0x100_0000 + (c & 0xFF_FFFF) }
/// Between two colours without alpha.
fn between(a: u32, b: u32, t: f64) -> u32 { [0, 8, 16].iter().fold(0xFF00_0000, |c, n| { let (x, y) = ((a >> n & 255) as f64, (b >> n & 255) as f64); c | ((x + (y - x) * t).round() as u32) << n }) }

/// A card that comes from the right and goes there again.
fn beside(p: &Painter, seen: f64, far: f64, r: R, s: f64, f: impl FnOnce()) { p.group(seen, 1.0, (0.0, 0.0), (16.0 * s * (1.0 - seen) * far, 0.0), r.inset(-60.0 * s), f) }

// ---- on the photo itself

pub(super) fn line_on(pic: R, l: &tools::Line) -> R { R::new(pic.x + l.at[0] * pic.w, pic.y + l.at[1] * pic.h, (l.at[2] - l.at[0]) * pic.w, (l.at[3] - l.at[1]) * pic.h) }

fn on_photo(p: &Painter, a: &App, b: &Input) {
    let (Some(pic), s) = (a.seen(), b.scale) else { return };
    // while it turns they would lie askew
    if a.see.is_some_and(|f| f.now().turn != f.goal().turn) { return }
    let area = b.area();
    if let Some(e) = &a.edit && (e.cropping || e.crop != [0.0, 0.0, 1.0, 1.0]) { p.clip(area.inset(-4.0 * s), || crop(p, e, pic, s)) }
    if let Some(lines) = &a.lines {
        p.clip(area, || for l in lines {
            let r = line_on(pic, l).inset(-2.0 * s);
            p.fill(r, FRAME * s, faded(ACCENT, if r.has(a.mouse.0, a.mouse.1) { 0.5 } else { 0.25 }));
            p.frame(r, FRAME * s, s, faded(ACCENT, 0.75));
        });
    }
}

fn crop(p: &Painter, e: &Edit, pic: R, s: f64) {
    let c = e.crop_on(pic);
    for r in [R::new(pic.x, pic.y, pic.w, c.y - pic.y), R::new(pic.x, c.y + c.h, pic.w, pic.y + pic.h - c.y - c.h), R::new(pic.x, c.y, c.x - pic.x, c.h), R::new(c.x + c.w, c.y, pic.x + pic.w - c.x - c.w, c.h)] { p.fill(r, 0.0, SHADE) }
    p.frame(c, 0.0, s, 0xE6FF_FFFF);
    if !e.cropping { return }
    for t in [1.0 / 3.0, 2.0 / 3.0] {
        p.fill(R::new(c.x + c.w * t, c.y, s, c.h), 0.0, 0x48FF_FFFF);
        p.fill(R::new(c.x, c.y + c.h * t, c.w, s), 0.0, 0x48FF_FFFF);
    }
    // an angle at each corner and a bar at each side: these are taken
    let (t, n) = (3.0 * s, (22.0 * s).min(c.w / 3.0).min(c.h / 3.0));
    for (x, left) in [(c.x - t, true), (c.x + c.w, false)] { for (y, top) in [(c.y - t, true), (c.y + c.h, false)] {
        p.fill(R::new(if left { x } else { x + t - n }, y, n, t), 0.0, 0xFFFF_FFFF);
        p.fill(R::new(x, if top { y } else { y + t - n }, t, n), 0.0, 0xFFFF_FFFF);
    } }
    let (mx, my) = (c.x + (c.w - n) / 2.0, c.y + (c.h - n) / 2.0);
    for r in [R::new(mx, c.y - t, n, t), R::new(mx, c.y + c.h, n, t), R::new(c.x - t, my, t, n), R::new(c.x + c.w, my, t, n)] { p.fill(r, 0.0, 0xFFFF_FFFF) }
}

/// What is there in place of a photo: what happened and what one can do, or where to begin.
fn instead(p: &Painter, a: &App, b: &Input) {
    if a.note.is_empty() { return }
    let (s, r) = (b.scale, b.area());
    let why = &a.why;
    let wide = (r.w - 48.0 * s).min(440.0 * s);
    let (_, high) = if why.is_empty() { (0.0, 0.0) } else { p.measure(why, TEXT * s, false, Align::Middle, wide) };
    let mark = if b.empty { 160.0 * s } else { 0.0 };
    // the program is not the one for pictures yet: that can be changed from here
    let more = b.empty && a.owners.as_ref().is_some_and(|o| o[0].is_some());
    let buttons = b.empty || a.help.is_some();
    let all = mark + 20.0 * s + 6.0 * s + high + if buttons { 52.0 * s } else { 0.0 };
    let (x, mut y) = (r.x + (r.w - wide) / 2.0, (r.y + (r.h - all) / 2.0).round());
    if b.empty { logo(p, R::new((r.middle().0 - 66.0 * s).round(), y, 132.0 * s, 132.0 * s), s) }
    y += mark;
    p.bold(&a.note, R::new(x, y, wide, 20.0 * s), HEAD * s, Align::Centre, INK);
    y += 26.0 * s;
    p.text(why, R::new(x, y, wide, high + 2.0), TEXT * s, Align::Middle, INK2);
    y += high + 20.0 * s;
    let mid = r.middle().0;
    if b.empty {
        let (w, w2) = (122.0 * s, if more { 116.0 * s } else { 0.0 });
        let x = (mid - (w + if more { w2 + 8.0 * s } else { 0.0 }) / 2.0).round();
        word(p, a, Id::Do(Act::Open), R::new(x, y, w, 32.0 * s), "Open…", "Ctrl+O", true, s);
        if more { word(p, a, Id::Do(Act::Default), R::new(x + w + 8.0 * s, y, w2, 32.0 * s), "Make default…", "", false, s) }
    } else if let Some((label, _)) = &a.help {
        let w = p.measure(label, TEXT * s, true, Align::Left, wide).0.ceil() + 28.0 * s;
        word(p, a, Id::Do(Act::Help), R::new((mid - w / 2.0).round(), y, w, 32.0 * s), label, "", true, s);
    }
}

/// The logo as two frames of film: this photo and the next share a corner, and that is where yours comes in.
fn logo(p: &Painter, r: R, s: f64) {
    let k = r.w / 200.0;
    for d in [0.0, 64.0] { p.frame(R::new(r.x + d * k, r.y + d * k, 136.0 * k, 136.0 * k), 24.0 * k, 1.5 * s, 0xFF4C_4C4C) }
    let c = R::new(r.x + 64.0 * k, r.y + 64.0 * k, 72.0 * k, 72.0 * k);
    // two of its corners are round
    let bow = |x: f64, y: f64, from: f64| (0..=12).map(move |i| { let t = from + i as f64 / 12.0 * std::f64::consts::FRAC_PI_2; (x + 24.0 * k * t.cos(), y + 24.0 * k * t.sin()) });
    let pi = std::f64::consts::PI;
    let points: Vec<_> = [(c.x, c.y + c.h)].into_iter().chain(bow(c.x + 24.0 * k, c.y + 24.0 * k, pi)).chain([(c.x + c.w, c.y)]).chain(bow(c.x + c.w - 24.0 * k, c.y + c.h - 24.0 * k, 0.0)).collect();
    p.shape(&points, ACCENT, 0, 0.0);
}

// ---- buttons

/// The ground of a button under the mouse, and everything on it a little smaller while it is pressed.
#[allow(clippy::too_many_arguments)]
fn pushed(p: &Painter, a: &App, id: Id, r: R, round: f64, colours: (u32, u32, u32), s: f64, f: impl FnOnce()) {
    let can = if let Id::Do(what) = id { a.can(what) } else { true };
    let (hot, down) = if can { (a.hot(id), a.down(id)) } else { (0.0, 0.0) };
    let (rest, up, held) = colours;
    p.group(1.0, 1.0 - if a.calm { 0.0 } else { 0.03 * down }, r.middle(), (0.0, 0.0), r, || {
        if rest >> 24 == 0 {
            if hot > 0.0 || down > 0.0 { p.fill(r, round * s, faded(between(up, held, down), hot.max(down))) }
        } else { p.fill(r, round * s, between(between(rest, up, hot), held, down)) }
        f();
    });
    if a.focus == Some(id) { p.frame(r.inset(-2.0 * s), (round + 2.0) * s, 2.0 * s, ACCENT) }
}

const QUIET: (u32, u32, u32) = (0, RAISED, HELD);

fn icon(p: &Painter, a: &App, i: &Item, c: char, on: bool, s: f64) {
    let open = on || a.list.as_ref().is_some_and(|l| l.of.is_some_and(|o| i.id == Id::Do(o)));
    let can = if let Id::Do(what) = i.id { a.can(what) } else { true };
    pushed(p, a, i.id, i.r, BUTTON, if open { (RAISED, RAISED, HELD) } else { QUIET }, s, || p.icon(c, i.r, ICON * s, if !can { OFF } else if on { ACCENT } else { INK }));
}

/// A button with a word on it, and the key that does the same.
#[allow(clippy::too_many_arguments)]
fn word(p: &Painter, a: &App, id: Id, r: R, label: &str, key: &str, main: bool, s: f64) {
    a.spots.borrow_mut().push((id, r));
    let ink = if main { ON_ACCENT } else { INK };
    pushed(p, a, id, r, BUTTON, if main { (ACCENT, ACCENT_UP, ACCENT_DOWN) } else { (RAISED, HELD, HELD) }, s, || if key.is_empty() { if main { p.bold(label, r, TEXT * s, Align::Centre, ink) } else { p.text(label, r, TEXT * s, Align::Centre, ink) } } else {
        let (w, k) = (p.measure(label, TEXT * s, true, Align::Left, r.w).0, p.measure(key, SMALL * s, false, Align::Left, r.w).0);
        let x = r.x + (r.w - w - 10.0 * s - k) / 2.0;
        p.bold(label, R::new(x, r.y, w + 2.0, r.h), TEXT * s, Align::Left, ink);
        p.text(key, R::new(x + w + 10.0 * s, r.y, k + 2.0, r.h), SMALL * s, Align::Left, faded(ink, 0.75));
    });
}

/// Where the knob of a slider can go, out of the place the slider has.
pub(super) fn way(id: Id, r: R, s: f64) -> R { if id == Id::Volume { R::new(r.x + 2.0 * s, r.y, r.w - 12.0 * s, r.h) } else { r } }

fn slider(p: &Painter, a: &App, id: Id, r: R, from: f64, at: f64, s: f64) {
    let can = id != Id::Volume || !a.silent();
    let (r, hot) = (way(id, r, s), if can { a.hot(id).max(a.down(id)) } else { 0.0 });
    let (y, x) = ((r.y + r.h / 2.0).round(), |t: f64| r.x + 8.0 * s + t * (r.w - 16.0 * s));
    let small = id == Id::Volume;
    let line = |from: f64, to: f64, c| p.fill(R::new(from, y - 2.0 * s, to - from, 4.0 * s), 2.0 * s, c);
    line(r.x, r.x + r.w, REST);
    let end = |t: f64| if t <= 0.0 { r.x } else if t >= 1.0 { r.x + r.w } else { x(t) };
    if from != at && can { line(end(from.min(at)), end(from.max(at)), ACCENT) }
    let d = (if small { 6.0 } else { 8.0 } + hot) * s;
    let dot = |d: f64, c| p.fill(R::new(x(at) - d, y - d, 2.0 * d, 2.0 * d), d, c);
    dot(d + 4.0 * s, SHEET);
    dot(d, if can { INK } else { OFF });
    if a.focus == Some(id) { let d = d + 4.0 * s; p.frame(R::new(x(at) - d, y - d, 2.0 * d, 2.0 * d), d, 2.0 * s, ACCENT) }
}

// ---- what comes with the mouse

fn name(p: &Painter, a: &App, b: &Input) {
    let (s, most) = (b.scale, b.name());
    let Some(file) = a.path().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned()).or(b.empty.then(|| crate::APP_NAME.into())) else { return };
    let mut more = match (a.size(), &a.pic) { (Some(z), Some(p)) if !p.preview && a.shown.as_ref() == a.path() => format!("{} × {} · ", z.0, z.1), _ => String::new() };
    if !b.empty { more += &a.kind.1 }
    let (w, k) = (p.measure(&file, TEXT * s, true, Align::Left, 10_000.0).0.ceil(), if more.is_empty() { 0.0 } else { p.measure(&more, SMALL * s, false, Align::Left, 10_000.0).0.ceil() + 12.0 * s });
    // where there is no room for both the name has it
    let k = if 28.0 * s + w.min(160.0 * s) + k > most.w { 0.0 } else { k };
    let w = w.min(most.w.min(620.0 * s) - 28.0 * s - k);
    let r = R { w: (w + k + 28.0 * s).round(), ..most };
    p.sheet(r, BAR * s, s);
    p.bold(&file, R::new(r.x + 14.0 * s, r.y, w + 1.0, r.h), TEXT * s, Align::Name, INK);
    if k > 0.0 { p.text(&more, R::new(r.x + 14.0 * s + w + 12.0 * s, r.y, k, r.h), SMALL * s, Align::Left, INK2) }
    a.cards.borrow_mut().push(r);
}

fn caps(p: &Painter, a: &App, b: &Input) {
    let (Some(r), s) = (b.caps(), b.scale) else { return };
    p.sheet(r, BAR * s, s);
    for i in b.items().iter().take(3) {
        let shut = i.id == Id::Do(Act::Shut);
        pushed(p, a, i.id, i.r, BUTTON, if shut { (0, SHUT, SHUT) } else { QUIET }, s, || if let Some(c) = i.icon { p.icon(c, i.r, HEAD * s, if shut && a.hot(i.id) > 0.5 { 0xFFFF_FFFF } else { INK }) });
    }
}

fn dock(p: &Painter, a: &App, b: &Input) {
    let (s, items) = (b.scale, b.items());
    p.sheet(b.dock(), ROUND * s, s);
    if let Some(f) = b.strip() { film(p, a, b, f, &items) }
    for i in items.iter().skip(if b.full { 0 } else { 3 }) {
        let Id::Do(what) = i.id else { match i.id {
            Id::Seek => { let t = a.pulled.unwrap_or_else(|| a.video.as_ref().map_or(0.0, |v| (v.time() / v.length().max(0.001)).clamp(0.0, 1.0))); slider(p, a, i.id, i.r, 0.0, t, s) }
            Id::Volume => slider(p, a, i.id, i.r, 0.0, if a.muted { 0.0 } else { a.volume }, s),
            _ => {}
        } continue };
        let on = match what { Act::Loop => a.looped, Act::Info => a.info, Act::Crop => a.edit.is_some_and(|e| e.cropping), _ => false };
        match (i.icon, what) {
            (_, Act::ZoomMenu) => {
                let open = a.list.as_ref().is_some_and(|l| l.of == Some(Act::ZoomMenu));
                let z = a.place().map_or(1.0, |z| z.0);
                pushed(p, a, i.id, i.r, BUTTON, if open { (RAISED, RAISED, HELD) } else { QUIET }, s, || p.text(&format!("{:.0}%", z * 100.0), i.r, TEXT * s, Align::Centre, if a.pic.is_some() { INK } else { OFF }));
            }
            (None, Act::Save) => pushed(p, a, i.id, i.r, BUTTON, (ACCENT, ACCENT_UP, ACCENT_DOWN), s, || p.bold(i.label, i.r, TEXT * s, Align::Centre, ON_ACCENT)),
            (None, _) => pushed(p, a, i.id, i.r, BUTTON, QUIET, s, || p.text(i.label, i.r, TEXT * s, Align::Centre, INK)),
            (Some(c), _) => icon(p, a, i, match what {
                Act::Play => a.video.as_ref().map_or(bars::PLAY, |v| if v.ended() { bars::REPLAY } else if v.paused() { bars::PLAY } else { bars::PAUSE }),
                Act::Mute if a.muted || a.volume == 0.0 || a.silent() => bars::SILENT,
                _ => c,
            }, on, s),
        }
    }
    if let Some(r) = b.count() {
        // "12 / 348", with the stroke in the middle of what is there
        let (one, all) = ((b.idx + 1).to_string(), format!(" / {}", b.count));
        let (w, k) = (p.measure(&one, TEXT * s, false, Align::Left, r.w).0, p.measure(&all, TEXT * s, false, Align::Left, r.w).0);
        let x = r.x + (r.w - w - k) / 2.0;
        p.text(&one, R::new(x, r.y, w + 2.0, r.h), TEXT * s, Align::Left, INK);
        p.text(&all, R::new(x + w, r.y, k + 2.0, r.h), TEXT * s, Align::Left, INK3);
    }
    if let Some((l, r)) = b.times() {
        let (at, all) = a.video.as_ref().map_or((0.0, 0.0), |v| (a.pulled.map_or_else(|| v.time(), |t| t * v.length()), v.length()));
        p.text(&video::clock(at), l, SMALL * s, Align::Left, INK2);
        p.text(&video::clock(all), r, SMALL * s, Align::Right, INK2);
    }
}

/// The strip: it runs under a frame that stays where it is, and each picture has its number, as on a film.
fn film(p: &Painter, a: &App, b: &Input, f: R, items: &[Item]) {
    let s = b.scale;
    p.fill(f, BUTTON * s, FILM);
    p.clip(f, || for i in items {
        let Id::Thumb(n) = i.id else { continue };
        match a.files.get(n).and_then(|f| thumbs::get(f)) { Some(t) => p.thumb(&t, i.r, FRAME * s), None => p.fill(i.r, FRAME * s, 0xFF26_2626) }
        let hot = a.hot(i.id);
        if hot > 0.0 && n != b.idx { p.fill(i.r, FRAME * s, faded(0xFFFF_FFFF, 0.14 * hot)) }
        let under = R::new(i.r.x, i.r.y + i.r.h + 3.0 * s, i.r.w, 16.0 * s);
        if n == b.idx { p.bold(&(n + 1).to_string(), under, SMALL * s, Align::Centre, ACCENT) } else { p.text(&(n + 1).to_string(), under, SMALL * s, Align::Centre, INK3) }
    });
    let end = R::new(f.x, f.y + 7.0 * s, 40.0 * s, 64.0 * s);
    p.fade(end, true);
    p.fade(R { x: f.x + f.w - end.w, ..end }, false);
    if let Some(g) = b.gate() { p.frame(g, 6.0 * s, 2.0 * s, ACCENT) }
}

// ---- cards

fn ground(p: &Painter, a: &App, r: R, s: f64) { a.cards.borrow_mut().push(r); p.sheet(r, ROUND * s, s) }

fn info(p: &Painter, a: &App, b: &Input) {
    let (s, c) = (b.scale, b.card(bars::INFO, 0.0));
    let none = tools::Facts::default();
    let f = a.facts.as_ref().filter(|f| Some(&f.0) == a.path()).map_or(&none, |f| &f.1);
    let (x, w) = (c.x + 46.0 * s, c.w - 62.0 * s);
    let name = a.path().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let size = a.size().filter(|_| a.shown.as_ref() == a.path()).map(|z| format!("{} × {}", z.0, z.1)).unwrap_or_default();
    let way = a.path().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    // each line with what goes with it; a file without a camera has none
    let rows: Vec<(usize, &str, &str)> = [(0, &*name, &*f.when), (if b.video { 4 } else { 1 }, &*size, &*f.more), (2, &*f.camera, &*f.how)].into_iter().filter(|r| !r.1.is_empty() || !r.2.is_empty()).collect();
    let high = |t: &str, bold: bool, w: f64| if t.is_empty() { 0.0 } else { p.measure(t, TEXT * s, bold, Align::Lines, w).1 };
    let room = |n: usize| if n == 0 { w - 32.0 * s } else { w };
    let heights: Vec<(f64, f64)> = rows.iter().map(|r| (high(r.1, true, room(r.0)), high(r.2, false, w))).collect();
    let last = high(&way, false, w);
    let top = 16.0 + 24.0 + 8.0 + 60.0 + 8.0 + 16.0;
    let all = top * s + heights.iter().map(|h| h.0 + h.1 + 14.0 * s).sum::<f64>() + last + 16.0 * s;
    // in a low window there is no room for it
    let graph = a.pic.as_ref().and_then(|p| p.graph.as_ref()).filter(|_| c.y + all + 108.0 * s <= b.win.1);
    let all = all + if graph.is_some() { 92.0 * s } else { 0.0 };
    let c = R { h: all.round(), ..c };
    ground(p, a, c, s);
    p.bold("Info", c.part(16.0, 16.0, 120.0, 24.0, s), TEXT * s, Align::Left, INK);
    spot(p, a, Id::Hide, c.part(bars::INFO - 40.0, 12.0, 32.0, 32.0, s), bars::SHUT, ICON, INK, s);
    for (i, (icon, label, what)) in bars::TILES.into_iter().enumerate() {
        let r = c.part(8.0 + 72.0 * i as f64, 48.0, 72.0, 60.0, s);
        a.spots.borrow_mut().push((Id::Do(what), r));
        let can = a.can(what);
        pushed(p, a, Id::Do(what), r, BUTTON, QUIET, s, || {
            p.icon(icon, R::new(r.x, r.y + 9.0 * s, r.w, 20.0 * s), ICON * s, if can { INK } else { OFF });
            p.text(label, R::new(r.x, r.y + 34.0 * s, r.w, 16.0 * s), SMALL * s, Align::Centre, if can { INK } else { OFF });
        });
    }
    p.fill(c.part(8.0, 116.0, bars::INFO - 16.0, 1.0, s), 0.0, LINE);
    let mut y = c.y + top * s;
    for ((n, one, two), (h1, h2)) in rows.into_iter().zip(heights) {
        p.icon(bars::FACTS[n], R::new(c.x + 16.0 * s, y, 18.0 * s, 18.0 * s), ICON * s, INK3);
        if n == 0 {
            a.name_at.set(R::new(x, y, room(0), h1.max(18.0 * s)));
            if a.renaming.is_some() { p.frame(R::new(x - 6.0 * s, y - 5.0 * s, room(0) + 12.0 * s, h1.max(18.0 * s) + 10.0 * s), 6.0 * s, 2.0 * s, ACCENT) }
            else { spot(p, a, Id::Do(Act::Rename), R::new(c.x + c.w - 38.0 * s, y - 5.0 * s, 28.0 * s, 28.0 * s), bars::PEN, 16.0, INK2, s) }
        }
        if n != 0 || a.renaming.is_none() { p.bold(one, R::new(x, y, room(n), h1 + 2.0), TEXT * s, Align::Lines, INK) }
        p.text(two, R::new(x, y + h1, w, h2 + 2.0), TEXT * s, Align::Lines, INK2);
        y += h1 + h2 + 14.0 * s;
    }
    p.icon(bars::FACTS[3], R::new(c.x + 16.0 * s, y, 18.0 * s, 18.0 * s), ICON * s, INK3);
    let r = R::new(x, y, w, last);
    a.spots.borrow_mut().push((Id::Way, r));
    let hot = a.hot(Id::Way);
    p.link(&way, R { h: last + 2.0, ..r }, TEXT * s, between(INK, ACCENT_UP, hot));
    if a.focus == Some(Id::Way) { p.frame(r.inset(-4.0 * s), 6.0 * s, 2.0 * s, ACCENT) }
    if let Some(g) = graph {
        let r = R::new(c.x + 16.0 * s, c.y + c.h - 92.0 * s, c.w - 32.0 * s, 76.0 * s);
        p.fill(r, BUTTON * s, FILM);
        p.clip(r.inset(s), || for (n, fill, line) in [(3, 0x5796_9696, 0), (0, 0x38E5_484D, 0xFFE5_484D), (1, 0x384C_C38A, 0xFF4C_C38A), (2, 0x3D4A_90E2, 0xFF4A_90E2)] {
            let at = |i: usize| (r.x + r.w * i as f64 / 127.0, r.y + r.h - g[n][i] as f64 / 255.0 * (r.h - 6.0 * s));
            let points: Vec<_> = (0..128).map(at).collect();
            p.shape(&[&points[..], &[(r.x + r.w, r.y + r.h), (r.x, r.y + r.h)]].concat(), fill, 0, 0.0);
            p.shape(&points, 0, line, 1.25 * s);
        });
    }
}

/// A small button that stands somewhere in a card.
#[allow(clippy::too_many_arguments)]
fn spot(p: &Painter, a: &App, id: Id, r: R, c: char, size: f64, ink: u32, s: f64) {
    a.spots.borrow_mut().push((id, r));
    pushed(p, a, id, r, BUTTON, QUIET, s, || p.icon(c, r, size * s, between(ink, INK, a.hot(id))));
}

fn light(p: &Painter, a: &App, e: &Edit, b: &Input) {
    let (s, c) = (b.scale, b.light_card());
    ground(p, a, c, s);
    p.bold("Light and colour", c.part(16.0, 16.0, 160.0, 24.0, s), TEXT * s, Align::Left, INK);
    let r = c.part(bars::LIGHT - 66.0, 14.0, 58.0, 28.0, s);
    let (id, can) = (Id::Do(Act::Reset), e.changed());
    if can { a.spots.borrow_mut().push((id, r)) }
    pushed(p, a, id, r, BUTTON, QUIET, s, || p.text("Reset", r, TEXT * s, Align::Centre, if can { INK2 } else { OFF }));
    for (n, (name, r)) in edit::NAMES.iter().zip(b.light()).enumerate() {
        let line = R::new(r.x, r.y - 20.0 * s, r.w, 16.0 * s);
        let v = (e.adjust[n] * 100.0).round();
        p.text(name, line, TEXT * s, Align::Left, INK);
        p.text(&if v > 0.0 { format!("+{v:.0}") } else if v < 0.0 { format!("−{:.0}", -v) } else { "0".into() }, line, TEXT * s, Align::Right, if v == 0.0 { INK2 } else { INK });
        a.spots.borrow_mut().push((Id::Adjust(n), r));
        slider(p, a, Id::Adjust(n), r, 0.5, e.adjust[n] as f64 / 2.0 + 0.5, s);
    }
}

fn offer(p: &Painter, a: &App, b: &Input) {
    let (s, (c, kinds, buttons)) = (b.scale, bars::offer(b));
    ground(p, a, c, s);
    let none = Vec::new();
    let who = a.owners.as_ref().unwrap_or(&none);
    let all = !who.is_empty() && who.iter().all(Option::is_none);
    p.bold(if all { "Photos open with rustview" } else { "Open photos with rustview?" }, c.part(20.0, 20.0, 280.0, 20.0, s), HEAD * s, Align::Left, INK);
    p.text("Windows sets each file type on its own. Those with a tick open here already.", c.part(20.0, 46.0, 280.0, 40.0, s), TEXT * s, Align::Lines, INK2);
    for ((kind, r), who) in setup::KINDS.iter().zip(kinds).zip(who) {
        p.fill(r, BUTTON * s, 0xFF24_2424);
        p.bold(&kind.to_uppercase(), R::new(r.x + 10.0 * s, r.y, 44.0 * s, r.h), TEXT * s, Align::Left, INK);
        match who {
            None => p.icon(bars::TICK, R::new(r.x + r.w - 30.0 * s, r.y, 24.0 * s, r.h), 16.0 * s, ACCENT),
            Some(n) => p.text(if n.is_empty() { "nobody" } else { n }, R::new(r.x + 50.0 * s, r.y, r.w - 60.0 * s, r.h), SMALL * s, Align::Right, INK3),
        }
    }
    word(p, a, Id::Do(Act::Settings), buttons[0], "Open Settings", "", !all, s);
    word(p, a, Id::Do(Act::NotNow), buttons[1], if all { "Close" } else { "Not now" }, "", false, s);
}

// ---- words, names, lists, questions

fn message(p: &Painter, a: &App, b: &Input, chrome: f64, far: f64) {
    if !a.said.seen() { return }
    let (s, d) = (b.scale, b.dock());
    let most = b.area().w - 48.0 * s;
    let w = (p.measure(&a.words, TEXT * s, false, Align::Left, 10_000.0).0.ceil() + 32.0 * s).min(most);
    // over the dock when that is there; over the photo while it is edited
    let low = 24.0 + (if b.edit { 116.0 } else { (b.win.1 - d.y) / s + 12.0 } - 24.0) * chrome;
    let r = R::new((d.middle().0 - w / 2.0).round(), (b.win.1 - (low + 36.0) * s).round(), w, 36.0 * s);
    p.group(a.said.v, 1.0, (0.0, 0.0), (0.0, 8.0 * s * (1.0 - a.said.v) * far), r.inset(-60.0 * s), || {
        p.sheet(r, BAR * s, s);
        p.text(&a.words, r.inset(8.0 * s), TEXT * s, Align::Centre, INK);
    });
}

/// What something is called, and the key that does the same.
pub(super) fn named(a: &App, id: Id) -> Option<(&'static str, &'static str)> {
    if id == Id::Do(Act::Mute) && a.silent() { return Some((super::NO_SOUND, "")) }
    let i = a.bars().items().into_iter().find(|i| i.id == id).map(|i| (i.tip, i.key));
    i.or(match id { Id::Do(Act::Rename) => Some(("Rename", "F2")), Id::Hide => Some(("Close", "I")), Id::Way => Some(("Show in Explorer", "")), _ => None }).filter(|i| !i.0.is_empty())
}

fn tip(p: &Painter, a: &App, b: &Input, far: f64) {
    let (Some(id), v, s) = (a.tip.0, a.tip.1.v, b.scale) else { return };
    if v <= 0.0 || a.list.is_some() { return }
    let (Some((name, key)), Some(at)) = (named(a, id), a.things().into_iter().find(|t| t.0 == id).map(|t| t.1)) else { return };
    let (w, k) = (p.measure(name, SMALL * s, false, Align::Left, 400.0 * s).0.ceil(), if key.is_empty() { 0.0 } else { p.measure(key, SMALL * s, false, Align::Left, 400.0 * s).0.ceil() + 10.0 * s });
    let (w, h) = (w + k + 20.0 * s, 28.0 * s);
    let above = at.y > 200.0 * s;
    let r = R::new((at.middle().0 - w / 2.0).clamp(8.0 * s, (b.win.0 - w - 8.0 * s).max(8.0 * s)).round(), (if above { at.y - 8.0 * s - h } else { at.y + at.h + 8.0 * s }).round(), w, h);
    p.group(v, 1.0 - 0.03 * (1.0 - v) * far, (at.middle().0, if above { r.y + r.h } else { r.y }), (0.0, 0.0), r.inset(-60.0 * s), || {
        p.sheet(r, BUTTON * s, s);
        p.fill(r.inset(s), (BUTTON - 1.0) * s, RAISED);
        p.text(name, R::new(r.x + 10.0 * s, r.y, r.w, r.h), SMALL * s, Align::Left, INK);
        p.text(key, R::new(r.x, r.y, r.w - 10.0 * s, r.h), SMALL * s, Align::Right, INK3);
    });
}

fn list(p: &Painter, b: &Input, l: &List, far: f64) {
    let (s, at, v) = (b.scale, l.laid(b), l.show.v);
    p.group(v, 1.0 - 0.04 * (1.0 - v) * far, at.out_of, (0.0, 0.0), at.r.inset(-60.0 * s), || {
        p.sheet(at.r, LIST * s, s);
        let icons = l.rows.iter().flatten().any(|r| r.icon != ' ');
        let mut y = at.r.y + 4.0 * s;
        for (n, (row, r)) in l.rows.iter().zip(&at.rows).enumerate() {
            let (Some(row), Some(r)) = (row, r) else { p.fill(R::new(at.r.x + 12.0 * s, (y + 4.0 * s).round(), at.r.w - 24.0 * s, s), 0.0, LINE); y += 9.0 * s; continue };
            y = r.y + r.h;
            if l.sel == Some(n) { p.fill(*r, BUTTON * s, RAISED) }
            if row.icon != ' ' { p.icon(row.icon, R::new(r.x + 10.0 * s, r.y, 18.0 * s, r.h), ICON * s, INK) }
            let x = r.x + if icons { 40.0 } else { 10.0 } * s;
            p.text(&row.name, R::new(x, r.y, r.x + r.w - x - if row.key.is_empty() { 28.0 } else { 12.0 } * s, r.h), TEXT * s, Align::Left, INK);
            p.text(row.key, R::new(r.x, r.y, r.w - if row.on { 32.0 } else { 12.0 } * s, r.h), SMALL * s, Align::Right, INK3);
            if matches!(row.does, bars::Does::Sub(_)) { p.icon(bars::INTO, R::new(r.x + r.w - 26.0 * s, r.y, 16.0 * s, r.h), TINY * s, INK3) }
            if row.on { p.icon(bars::TICK, R::new(r.x + r.w - 28.0 * s, r.y, 18.0 * s, r.h), 16.0 * s, ACCENT) }
        }
    });
    if let Some((_, sub)) = &l.sub { list(p, b, sub, far) }
}

/// Where the question is, and its answers. What its text takes is known for the widths it has: it is broken into lines here.
fn asked(q: &Ask, b: &Input) -> (R, [R; 2]) { bars::question(b.win, lines(q.text).len() as f64 * 18.0, 28.0 + wide(q.yes), 28.0 + wide(q.no), b.scale) }
pub(super) fn answers(q: &Ask, b: &Input) -> [R; 2] { asked(q, b).1 }

/// About as wide as the word is drawn.
fn wide(s: &str) -> f64 { s.chars().count() as f64 * 7.0 }
fn lines(text: &str) -> Vec<String> {
    let mut v = vec![String::new()];
    for w in text.split(' ') {
        let l = v.last_mut().expect("there is one");
        if !l.is_empty() && l.len() + 1 + w.len() > 50 { v.push(w.into()) } else { if !l.is_empty() { l.push(' ') } l.push_str(w) }
    }
    v
}

fn answer(p: &Painter, r: R, label: &str, main: bool, hot: bool, can: bool, s: f64) {
    p.fill(r, BUTTON * s, match (main && can, hot && can) { (true, true) => ACCENT_UP, (true, false) => ACCENT, (false, true) => HELD, _ => RAISED });
    if main { p.bold(label, r, TEXT * s, Align::Centre, if can { ON_ACCENT } else { OFF }) } else { p.text(label, r, TEXT * s, Align::Centre, INK) }
}

fn question(p: &Painter, q: &Ask, b: &Input) {
    let (s, (r, [yes, no])) = (b.scale, asked(q, b));
    p.sheet(r, ROUND * s, s);
    p.bold(q.title, r.part(20.0, 20.0, 320.0, 20.0, s), HEAD * s, Align::Left, INK);
    for (n, l) in lines(q.text).iter().enumerate() { p.text(l, r.part(20.0, 48.0 + 18.0 * n as f64, 330.0, 18.0, s), TEXT * s, Align::Left, INK2) }
    answer(p, yes, q.yes, true, q.sel == Some(true), true, s);
    answer(p, no, q.no, false, q.sel == Some(false), true, s);
    // Enter takes the one with the ring
    let at = if q.sel == Some(false) { no } else { yes };
    p.frame(at.inset(-3.0 * s), (BUTTON + 3.0) * s, 1.5 * s, faded(INK, 0.5));
}

fn size(p: &Painter, q: &Resize, b: &Input) {
    let (s, (r, items)) = (b.scale, bars::resize_box(b.win, b.scale));
    p.sheet(r, ROUND * s, s);
    p.bold("Resize", r.part(20.0, 20.0, 320.0, 20.0, s), HEAD * s, Align::Left, INK);
    for (id, i) in items {
        let hot = q.sel == Some(id);
        let field = match id { bars::Ask::Width => Some(0), bars::Ask::Height => Some(1), _ => None };
        if let Some(n) = field {
            p.text(["Width", "Height"][n], R::new(i.x, i.y - 20.0 * s, i.w, 16.0 * s), SMALL * s, Align::Left, INK2);
            p.fill(i, BUTTON * s, FILM);
            let on = q.field == n;
            p.frame(i, BUTTON * s, if on { 2.0 } else { 1.0 } * s, if on { ACCENT } else { 0x30FF_FFFF });
            let inside = R::new(i.x + 12.0 * s, i.y, i.w - 40.0 * s, i.h);
            let (w, _) = p.measure(&q.text[n], TEXT * s, false, Align::Left, inside.w);
            if on && q.fresh { p.fill(R::new(inside.x - 2.0 * s, i.y + 8.0 * s, w + 4.0 * s, i.h - 16.0 * s), 2.0 * s, faded(ACCENT, 0.45)) }
            else if on { p.fill(R::new(inside.x + w + s, i.y + 9.0 * s, 1.5 * s, i.h - 18.0 * s), 0.0, INK) }
            p.text(&q.text[n], inside, TEXT * s, Align::Left, INK);
            p.text("px", R::new(i.x + i.w - 32.0 * s, i.y, 22.0 * s, i.h), SMALL * s, Align::Right, INK3);
            continue;
        }
        match id {
            bars::Ask::Link => { if hot { p.fill(i, BUTTON * s, RAISED) } p.icon(bars::LINKED[q.linked as usize], i, ICON * s, if q.linked { ACCENT } else { INK3 }) }
            bars::Ask::Percent(n) => answer(p, i, &format!("{n}%"), false, hot, true, s),
            bars::Ask::Cancel => answer(p, i, "Cancel", false, hot, true, s),
            _ => answer(p, i, "Save as…", true, hot, q.size().is_some(), s),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_are_mixed() {
        assert_eq!((between(0xFF00_0000, 0xFF64_C8FF, 0.5), faded(0xFF12_3456, 0.5), faded(0x80FF_FFFF, 1.0)), (0xFF32_6480, 0x8012_3456, 0x80FF_FFFF));
    }

    #[test]
    fn a_question_fits_its_box() {
        let text = "Removing backgrounds needs a model of 170 MB, once, from github.com. Your pictures stay on this computer: only the model is fetched.";
        let l = lines(text);
        assert!(l.len() == 3 && l.iter().all(|l| l.len() <= 50) && l.join(" ") == text, "{l:?}");
        let q = Ask { title: "", text, yes: "Get it", no: "Cancel", then: None, sel: None };
        let b = Input { win: (1264.0, 792.0), scale: 1.0, ..Default::default() };
        let (r, [yes, no]) = asked(&q, &b);
        assert!(r.has(yes.x, yes.y) && r.has(no.x + no.w, no.y + no.h) && yes.x + yes.w < no.x);
    }
}
