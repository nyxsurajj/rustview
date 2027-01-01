//! Movement: how a value gets from where it is to where it should be. Arithmetic only; the window asks for the values of the next frame.
//! Everything can be turned round half way, and goes on from where it is on the screen.
use std::time::{Duration, Instant};

/// How long things take, in seconds. What comes does so a little slower than what goes.
pub const PRESS: f64 = 0.12;
pub const TIP: f64 = 0.125;
pub const SHOW: f64 = 0.16;
pub const HIDE: f64 = 0.24;
pub const GONE: f64 = 0.1;
pub const CARD: f64 = 0.24;
pub const MELT: f64 = 0.5;
/// The photo on its way: a zoom, a turn, more or less room for it.
pub const GLIDE: f64 = 0.32;
pub const THROW: f64 = 0.4;

/// Without overshoot, and with the speed it has when the goal changes: a wheel turned on makes one movement and not a row of jerks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spring { pub v: f64, pub to: f64, speed: f64, rate: f64 }

impl Default for Spring { fn default() -> Spring { Spring::at(0.0) } }
impl Spring {
    pub const fn at(v: f64) -> Spring { Spring { v, to: v, speed: 0.0, rate: 20.0 } }
    pub fn set(&mut self, v: f64) { *self = Spring::at(v) }
    /// On the way to `to`, which takes about `time`.
    pub fn go(&mut self, to: f64, time: f64) { (self.to, self.rate) = (to, std::f64::consts::TAU / time) }
    pub fn throw(&mut self, to: f64, time: f64, speed: f64) { self.go(to, time); self.speed = speed; }
    /// `dt` seconds later. False: it is there, `near` enough that nobody sees the rest.
    pub fn step(&mut self, dt: f64, near: f64) -> bool {
        let (x, e) = (self.v - self.to, (-self.rate * dt).exp());
        let c = self.speed + self.rate * x;
        (self.v, self.speed) = (self.to + (x + c * dt) * e, (self.speed - self.rate * c * dt) * e);
        let there = (self.v - self.to).abs() < near && self.speed.abs() < near * 20.0;
        if there { self.set(self.to) }
        !there
    }
}

/// Something that comes and goes: 0 when it is not there, 1 when it is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fade { pub v: f64, from: f64, to: f64, t: f64, time: f64 }

impl Default for Fade { fn default() -> Fade { Fade::at(false) } }
impl Fade {
    pub const fn at(on: bool) -> Fade { let v = if on { 1.0 } else { 0.0 }; Fade { v, from: v, to: v, t: 0.0, time: 0.0 } }
    pub fn on(&self) -> bool { self.to == 1.0 }
    pub fn seen(&self) -> bool { self.v > 0.0 }
    /// Comes or goes from now on. At once when `time` is 0.
    pub fn turn(&mut self, on: bool, time: f64) {
        if on == self.on() && time > 0.0 { return }
        *self = if time > 0.0 { Fade { v: self.v, from: self.v, to: f64::from(on), t: 0.0, time } } else { Fade::at(on) };
    }
    pub fn step(&mut self, dt: f64) -> bool {
        if self.v == self.to { return false }
        self.t += dt;
        self.v = if self.t >= self.time { self.to } else { self.from + (self.to - self.from) * ease(self.t / self.time) };
        true
    }
}

/// cubic-bezier(0.23, 1, 0.32, 1): at once on its way, and a long soft end.
fn ease(x: f64) -> f64 {
    let at = |t: f64, a: f64, b: f64| 3.0 * (1.0 - t) * (1.0 - t) * t * a + 3.0 * (1.0 - t) * t * t * b + t * t * t;
    let (mut lo, mut hi) = (0.0, 1.0);
    for _ in 0..24 { let t = (lo + hi) / 2.0; if at(t, 0.23, 0.32) < x { lo = t } else { hi = t } }
    at((lo + hi) / 2.0, 1.0, 1.0)
}

/// How the photo is on the screen: how large, where its middle is, and how far it is turned, in degrees.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose { pub zoom: f64, pub x: f64, pub y: f64, pub turn: f64 }

/// The photo on its way from one pose to another.
#[derive(Clone, Copy, Debug)]
pub struct Flight { zoom: Spring, x: Spring, y: Spring, turn: Spring, goal: Pose, /** Zoom and middle where it began, while the zoom changes. */ line: Option<(f64, f64, f64)> }

impl Flight {
    pub fn at(p: Pose) -> Flight { Flight { zoom: Spring::at(p.zoom.ln()), x: Spring::at(p.x), y: Spring::at(p.y), turn: Spring::at(p.turn), goal: p, line: None } }
    pub fn goal(&self) -> Pose { self.goal }
    pub fn now(&self) -> Pose { Pose { zoom: if self.zoom.v == self.zoom.to { self.goal.zoom } else { self.zoom.v.exp() }, x: self.x.v, y: self.y.v, turn: self.turn.v } }
    pub fn there(&self) -> bool { self.now() == self.goal }
    pub fn go(&mut self, p: Pose, time: f64) {
        let was = self.now();
        // the middle goes along with the zoom, on a line: so the point under the mouse stays where it is all the way
        self.line = ((was.zoom / p.zoom).ln().abs() > 1e-4).then_some((was.zoom, was.x, was.y));
        self.goal = p;
        self.zoom.go(p.zoom.ln(), time);
        self.x.go(p.x, time);
        self.y.go(p.y, time);
        self.turn.go(p.turn, time);
    }
    /// Let go with a speed, in pixels a second. `from`: how far it was pulled over its edge.
    pub fn throw(&mut self, p: Pose, time: f64, speed: (f64, f64), from: (f64, f64)) {
        let was = self.now();
        *self = Flight::at(Pose { x: was.x + from.0, y: was.y + from.1, ..p });
        (self.goal, self.x.to, self.y.to) = (p, p.x, p.y);
        self.x.throw(p.x, time, speed.0);
        self.y.throw(p.y, time, speed.1);
    }
    pub fn step(&mut self, dt: f64) -> bool {
        let zooms = self.zoom.step(dt, 1e-4);
        let moves = [self.x.step(dt, 0.05), self.y.step(dt, 0.05), self.turn.step(dt, 0.02)];
        if let Some((z, x, y)) = self.line {
            if zooms {
                let k = (self.zoom.v.exp() - z) / (self.goal.zoom - z);
                (self.x.v, self.y.v) = (x + (self.goal.x - x) * k, y + (self.goal.y - y) * k);
            } else {
                self.x.set(self.goal.x);
                self.y.set(self.goal.y);
                self.line = None;
            }
            return zooms || moves[2];
        }
        zooms || moves.contains(&true)
    }
}

/// The turn nearest to `from` that looks like `quarters` quarter turns: a turn to the right goes on to the right, also over a whole one.
pub fn nearest(from: f64, quarters: u8) -> f64 { from + (quarters as f64 * 90.0 - from + 180.0).rem_euclid(360.0) - 180.0 }

/// How far the photo follows when it is pulled `over` its edge: less and less.
pub fn soft(over: f64, room: f64) -> f64 { 0.33 * over * room / (room + 0.55 * over.abs()) }

/// How far it runs on with this speed when it is let go.
pub fn run_on(speed: f64) -> f64 { speed * 0.099 }

/// Where the hand was lately: how fast it was when it let go.
#[derive(Clone, Copy, Debug)]
pub struct Hand { at: (f64, f64), when: Instant, speed: (f64, f64) }
impl Hand {
    pub fn new(at: (f64, f64), when: Instant) -> Hand { Hand { at, when, speed: (0.0, 0.0) } }
    pub fn moved(&mut self, at: (f64, f64), when: Instant) {
        let t = when.duration_since(self.when).as_secs_f64().max(0.008);
        *self = Hand { at, when, speed: ((at.0 - self.at.0) / t, (at.1 - self.at.1) / t) };
    }
    /// A hand that rested before it let go throws nothing.
    pub fn speed(&self, now: Instant) -> (f64, f64) { if now.duration_since(self.when) > Duration::from_millis(50) { (0.0, 0.0) } else { self.speed } }
}

/// Time goes on by whole frames of the screen, however unevenly the window gets its turn: uneven steps are what one sees as jerks.
#[derive(Clone, Copy, Debug, Default)]
pub struct Clock { last: Option<Instant> }
impl Clock {
    /// Seconds since the frame before; the first frame of a movement is one frame on its way already.
    pub fn tick(&mut self, now: Instant, frame: f64) -> f64 {
        let past = self.last.replace(now).map_or(0.0, |l| now.duration_since(l).as_secs_f64());
        ((past / frame).round().max(1.0) * frame).min(frame.max(0.05))
    }
    pub fn stop(&mut self) { self.last = None }
    /// Something moved in the frame before.
    pub fn runs(&self) -> bool { self.last.is_some() }
}

#[cfg(test)]
mod tests {
    use super::*;
    const DT: f64 = 1.0 / 75.0;

    #[test]
    fn a_spring_arrives_without_overshoot_and_in_time() {
        let mut s = Spring::at(0.0);
        s.go(100.0, GLIDE);
        let mut seen = vec![0.0];
        while s.step(DT, 0.05) { seen.push(s.v); assert!(seen.len() < 200) }
        assert!(seen.windows(2).all(|w| w[1] >= w[0]) && seen.iter().all(|v| *v <= 100.0) && s.v == 100.0);
        // 95 of 100 after three quarters of the time, and it is on its way in the first frame
        assert!(seen[(GLIDE * 0.76 / DT) as usize] > 93.0 && seen[1] > 2.0, "{seen:?}");
    }

    #[test]
    fn notches_of_the_wheel_make_one_movement() {
        let (mut s, mut speeds) = (Spring::at(0.0), Vec::new());
        for n in 1..=4 {
            s.go(n as f64, GLIDE);
            for _ in 0..5 { let was = s.v; s.step(DT, 1e-4); speeds.push((s.v - was) / DT) }
        }
        let most = speeds.iter().cloned().fold(0.0, f64::max);
        assert!(speeds[3..].iter().all(|v| *v > 0.4 * most), "it never comes to a halt in between: {speeds:?}");
    }

    #[test]
    fn turned_round_half_way_it_goes_on_from_where_it_is() {
        let mut f = Fade::default();
        f.turn(true, SHOW);
        for _ in 0..4 { f.step(DT); }
        let half = f.v;
        assert!(half > 0.3 && half < 1.0);
        f.turn(false, HIDE);
        assert_eq!(f.v, half);
        f.step(DT);
        assert!(f.v < half && f.v > half * 0.5, "{} {half}", f.v);
        for _ in 0..40 { f.step(DT); }
        assert!(!f.seen() && !f.step(DT));
    }

    #[test]
    fn the_curve_starts_fast_and_ends_softly() {
        assert!(ease(0.0) < 1e-6 && ease(1.0) > 1.0 - 1e-6);
        assert!((ease(0.25) - 0.76).abs() < 0.03 && ease(0.5) > 0.93, "{} {}", ease(0.25), ease(0.5));
    }

    #[test]
    fn what_is_under_the_mouse_stays_there_while_it_zooms() {
        // the middle at (600, 400), twice as large about (200, 300), and on again before it is there
        let about = |p: Pose, k: f64| Pose { zoom: p.zoom * k, x: 200.0 + (p.x - 200.0) * k, y: 300.0 + (p.y - 300.0) * k, turn: 0.0 };
        let mut f = Flight::at(Pose { zoom: 0.5, x: 600.0, y: 400.0, turn: 0.0 });
        let under = |p: Pose| ((200.0 - p.x) / p.zoom, (300.0 - p.y) / p.zoom);
        let want = under(f.now());
        for k in [2.0, 2.0, 0.25] {
            f.go(about(f.goal(), k), GLIDE);
            for _ in 0..9 { f.step(DT); let u = under(f.now()); assert!((u.0 - want.0).abs() < 1e-6 && (u.1 - want.1).abs() < 1e-6, "{u:?} {want:?}") }
        }
        while f.step(DT) {}
        assert!(f.there() && f.now().zoom == f.goal().zoom);
    }

    #[test]
    fn a_turn_goes_the_short_way() {
        assert_eq!((nearest(270.0, 0), nearest(0.0, 3), nearest(360.0, 1), nearest(-90.0, 2), nearest(90.0, 1)), (360.0, -90.0, 450.0, -180.0, 90.0));
    }

    #[test]
    fn thrown_it_runs_on_and_stops_at_its_goal() {
        let mut f = Flight::at(Pose { zoom: 1.0, x: 0.0, y: 0.0, turn: 0.0 });
        f.throw(Pose { zoom: 1.0, x: run_on(1500.0), y: 0.0, turn: 0.0 }, THROW, (1500.0, 0.0), (0.0, 0.0));
        f.step(DT);
        assert!(f.now().x > 15.0 && f.now().x < 21.0, "at first as fast as the hand: {}", f.now().x);
        while f.step(DT) {}
        assert_eq!(f.now(), f.goal());
        let now = Instant::now();
        let mut h = Hand::new((0.0, 0.0), now);
        h.moved((20.0, 0.0), now + Duration::from_millis(10));
        assert_eq!((h.speed(now + Duration::from_millis(20)).0.round(), h.speed(now + Duration::from_millis(90)).0), (2000.0, 0.0));
    }

    #[test]
    fn past_the_edge_it_gives_less_and_less() {
        assert!(soft(10.0, 800.0) > 3.0 && soft(1000.0, 800.0) < 210.0 && soft(-10.0, 800.0) == -soft(10.0, 800.0));
    }

    #[test]
    fn time_goes_by_whole_frames() {
        let (mut c, t) = (Clock::default(), Instant::now());
        let at = |ms: f64| t + Duration::from_secs_f64(ms / 1000.0);
        let f = 1.0 / 75.0;
        let d: Vec<_> = [0.0, 11.0, 27.5, 40.0, 79.0].map(|ms| (c.tick(at(ms), f) / f).round()).to_vec();
        assert_eq!(d, [1.0, 1.0, 1.0, 1.0, 3.0]);
        c.stop();
        assert_eq!((c.tick(at(5000.0), f) / f).round(), 1.0);
    }
}
