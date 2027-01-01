"""What moves: that it comes to where it should, without jumps, can be turned round half way, and that nothing is drawn when nothing moves.
python check_motion.py <exe> <out folder>   SHOW=1 on the screen itself, where the time of each frame can be measured too."""
import math, os, re, shutil, sys, tempfile, time
os.environ["RUSTVIEW_MOTION"] = "1"
from drive import *
ok, bad = checks(); ALBUM = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "bench-images")
def frames(v, since=0):
    """Each frame of a movement: when, zoom, x, y, turn, film, controls, and how many frames of the screen it is after the one before."""
    f = [[float(n) for n in re.findall(r"-?[\d.]+(?:e-?\d+)?", l)] for l in open(v.trace) if " moves zoom " in l]; return f[since:]
def even(f, i, way, log=False):
    """Never a step that a spring with `way` to go could not make in that time: at most a tenth of it in a frame, at 75 a second."""
    g = math.log if log else float; return all(abs(g(b[i]) - g(a[i])) <= way * .104 * b[7] for a, b in zip(f, f[1:]))
def picture(n="50mp/50mp.jpg"): v = V(os.path.join(ALBUM, n), 1.6); return v, Where(v), lambda x, y: (int(y * Where(v).k) << 16) | int(x * Where(v).k)
def wheel(v, x, y, n): x0, y0, _, _ = v.rect(); u.PostMessageW(v.h, 0x20A, (n & 0xFFFF) << 16, (int(y0 + y) << 16) | int(x0 + x))
def zoom():
    v, w, _ = picture(); z0 = float(frames(v)[-1][1]) if frames(v) else None; n = len(frames(v)); at = (w.w * w.k * .3, w.h * w.k * .4)
    for _ in range(4): wheel(v, *at, 120); time.sleep(.07)
    time.sleep(.9); f = frames(v, n); ok("four notches of the wheel: 1.2 four times", abs(f[-1][1] / f[0][1] - 1.2 ** 4) < .12 and len(f) > 15, f[0][1], f[-1][1], len(f)); ok("it only grows, and evenly", all(b[1] >= a[1] - 1e-5 for a, b in zip(f, f[1:])) and even(f, 1, math.log(1.2 ** 4), True))
    under = [((at[0] - a[2]) / a[1], (at[1] - a[3]) / a[1]) for a in f[3:]]; d = max(max(p[i] for p in under) - min(p[i] for p in under) for i in (0, 1)); ok("what is under the mouse stays there", d * f[-1][1] < 2.5, d * f[-1][1])
    mid = [(b[1] / a[1]) ** (1 / b[7]) - 1 for a, b in zip(f[3:], f[4:]) if b[0] - f[0][0] < 230]; ok("and never stops in between", min(mid) > .25 * max(mid), min(mid), max(mid))
    print(f"     at rest {f[-1][0] - f[0][0] - 210:.0f} ms after the last notch, {len(f)} frames, one each {(f[-1][0] - f[0][0]) / (len(f) - 1):.1f} ms, the slowest {max(b[0] - a[0] for a, b in zip(f, f[1:])):.1f} ms, left out {sum(x[7] - 1 for x in f):.0f}")
    # a double click, and another one before it has arrived
    n = len(frames(v)); v.key(0x30, .8); n = len(frames(v)); k = w.k; a = lambda m: v.mouse(m, at[0], at[1], 1, 0); a(0x203); time.sleep(.11); a(0x202); a(0x203); time.sleep(1); f = frames(v, n); top = max(x[1] for x in f); ok("turned round half way", .2 < top < .999 and abs(f[-1][1] - f[0][1]) < .05 and even(f, 1, 2 * math.log(1 / f[-1][1]), True), top, f[0][1], f[-1][1])
    n = len(frames(v)); v.key(R, .12); v.shot("o-turn"); time.sleep(.7); f = frames(v, n); ok("a turn is seen", any(5 < x[4] < 85 for x in f) and f[-1][4] == 90 and even(f, 4, 90), [x[4] for x in f][:6])
    n = len(v.events("drawn in")); time.sleep(1.2); ok("nothing moves, nothing is drawn", len(v.events("drawn in")) == n, len(v.events("drawn in")) - n); v.close(); return bad
def film():
    v, w, _ = picture("album/photo1.jpg"); v.key(N, .05); f = frames(v); ok("arrow keys: the film is there at once", not f or all(x[5] in (0, 1) for x in f), [x[5] for x in f][:4]); v.move(300, 300, .5); n = len(frames(v)); v.shot("o-there")
    v.click(*w.frame(3), .07); v.shot("o-film"); time.sleep(.7); f = frames(v, n); r = [x[5] for x in f]; ok("by the mouse it runs", v.title().startswith("photo5") and any(1.2 < x < 3.8 for x in r) and r[-1] == 4 and even(f, 5, 3), r[:5], r[-1:], v.title())
    n = len(frames(v)); v.click(*w["next"], .05); v.click(*w["next"], .05); v.click(*w["prev"], .8); f = frames(v, n); ok("clicked quickly it ends where the last click leads", f[-1][5] == 5 and v.title().startswith("photo6"), f[-1][5], v.title()); v.close(); return bad
def controls():
    v, w, _ = picture("album/photo1.jpg"); v.move(300, 300, .07); v.shot("o-coming"); time.sleep(.4); c = [x[6] for x in frames(v)]; ok("the controls come softly", len(c) > 4 and c[0] > .1 and c[-1] == 1 and all(b >= a for a, b in zip(c, c[1:])), c)
    t = time.time(); time.sleep(2.25); c = [x[6] for x in frames(v)]; v.move(310, 300, .5); d = [x[6] for x in frames(v)]; low = min(d[len(c) // 2:]); ok("go, and come back from where they are", 0 < low < 1 or min(d[4:]) == 0, low); v.close(); return bad
def hand():
    v, w, _ = picture(); k = w.k; x, y = w.w * k / 2, w.h * k / 2; v.key(0x31, .8); n = len(frames(v)); v.move(x, y, 0); v.mouse(0x201, x, y, 1, 0)
    for i in range(1, 9): v.move(x + 25 * i, y, .008)
    a = len(frames(v)); v.mouse(0x202, x + 200, y, 0, .8); f = frames(v, n); ok("thrown, it runs on and stops", len(f) > 5 and f[-1][2] - f[0][2] > 20, len(f), f and f[-1][2] - f[0][2]); ok("evenly", even(f, 2, 1000))
    n = len(frames(v)); v.move(x, y, 0); v.mouse(0x201, x, y, 1, 0); [v.move(x + 25 * i, y, .008) for i in range(1, 9)]; time.sleep(.12); v.mouse(0x202, x + 200, y, 0, .5); f = frames(v, n); ok("a hand that rested throws nothing", not f or abs(f[-1][2] - f[0][2]) < 3, f and f[-1][2] - f[0][2])
    v.key(0x30, .8); n = len(frames(v)); v.move(x, y, 0); v.mouse(0x201, x, y, 1, 0); [v.move(x + 40 * i, y, .008) for i in range(1, 9)]; time.sleep(.1); v.shot("o-pulled"); v.mouse(0x202, x + 320, y, 0, .8); f = frames(v, n); ok("pulled over its edge it comes back", len(f) > 5 and 30 < f[0][2] - f[-1][2] < 320, f and (f[0][2], f[-1][2])); v.close(); return bad
def slides():
    v, w, _ = picture("album/photo1.jpg"); v.key(0x74, .8); ok("a slide show has the whole screen", abs(Where(v).w * w.k - u.GetSystemMetrics(0)) < 2); n = len(frames(v)); t = time.time(); ok("the next one after five seconds", until(lambda: v.title().startswith("photo2"), 7), v.title()); v.shot("o-melt"); time.sleep(.8); f = frames(v, n)
    ok("it melts into it, and nothing is drawn before and after", 20 < len(f) < 60 and f[-1][0] - f[0][0] < 800, len(f), f and f[-1][0] - f[0][0]); v.key(ESC, .8); ok("Esc ends it", abs(Where(v).w - w.w) < 2 and v.p.poll() is None); n = v.title(); time.sleep(5.3); ok("for good", v.title() == n); v.close(); return bad
def editor():
    v, w, _ = picture("album/photo1.jpg"); n = len(frames(v)); v.key(0x45, .07); v.shot("o-toedit"); time.sleep(.7); f = frames(v, n); ok("into the editor it goes evenly", len(f) > 12 and f[-1][1] < f[0][1] and even(f, 1, 2 * math.log(f[0][1] / f[-1][1]), True), len(f), f and (f[0][1], f[-1][1])); e = Where(v, edit=True, beside=304); i = v.grab(); ok("and lies beside the card", near(i.getpixel((int((e.at["save"][0] - 38) * e.k), int(e.row * e.k))), ORANGE, 8) and near(i.getpixel((int((w.w - 340 + 24) * w.k), int(w.h / 2 * w.k))), CANVAS, 3)); v.key(ESC, .8); v.close(); return bad
together(slides=slides, editor=editor, zoom=zoom, film=film, controls=controls, hand=hand)
