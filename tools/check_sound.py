"""The sound of videos: that it comes out, as loud as it should, and that every order for it is carried out while it plays. What is measured is what the
program gives to the loudspeakers (examples/listen.rs); the tone is so quiet that nobody hears it. Needs ffmpeg and the example of the same profile.
python check_sound.py <exe> <out folder>"""
import os, shutil, subprocess, sys, tempfile, time
from drive import *
ok, bad = checks(); LISTEN = os.path.join(os.path.dirname(exe), "examples", "listen.exe"); FULL = .0025; LIKE = lambda n, want: abs(n - want) < max(want * .15, .0002)
def folder():
    d = tempfile.mkdtemp(prefix="rustview-check-"); f = ["ffmpeg", "-v", "error", "-y", "-f", "lavfi", "-i", "testsrc2=s=640x360:r=30:d=20"]; end = ["-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p"]
    subprocess.run(f + ["-f", "lavfi", "-i", "sine=frequency=440:duration=20:sample_rate=48000,volume=-34dB"] + end + ["-c:a", "aac", "-shortest", d + "/b.mp4"], check=True); subprocess.run(f + end + [d + "/c-silent.mp4"], check=True)
    Image.new("RGB", (900, 600), "red").save(d + "/a.jpg"); return d
def hear(v, s=.5):
    r = subprocess.run([LISTEN, str(v.p.pid), str(s)], capture_output=True, text=True); n = [float(l) for l in r.stdout.split()]; return max(n) if n else -1
def begin(words, name="b.mp4"):
    global d, w; d = folder(); settings(words); v = V(d + "\\" + name, 1.0); w = Where(v, film=False, video=True); v.move(300, 300, .15); return v
def done(v): ok("it is still there", v.p.poll() is None, v.p.poll()); v.close(); shutil.rmtree(d); return bad
def buttons():
    v = begin("volume=1.00 nostrip"); ok("there is sound", LIKE(hear(v), FULL)); v.click(*w["mute"]); ok("the loudspeaker: none", hear(v) < .0002); v.click(*w["mute"]); ok("and again", LIKE(hear(v), FULL))
    x, y = w["volume"]; v.move(x + 30, y); v.mouse(0x201, x + 30, y, 1); [v.move(x + 30 - 3 * i, y, .01) for i in range(25)]; [v.move(x - 45 + 2 * i, y, .01) for i in range(23)]; v.mouse(0x202, x, y, 0, .3); t = float(open(BARS).read().split("volume=")[1]); ok("the slider: as loud as it says", .4 < t < .7 and LIKE(hear(v), FULL * t), t, hear(v)); return done(v)
def keys():
    v = begin("volume=1.00 nostrip"); v.key(0x4D); ok("M: none", hear(v) < .0002); v.key(0x4D); ok("and again", LIKE(hear(v), FULL)); [v.key(0x28, .05) for _ in range(5)]; time.sleep(.2); ok("five times down: half", LIKE(hear(v), FULL / 2)); [v.key(0x26, .05) for _ in range(9)]; time.sleep(.2); ok("up: all of it", LIKE(hear(v), FULL))
    [v.key(0x4D, .02) for _ in range(20)]; time.sleep(.3); ok("M twenty times in a row", LIKE(hear(v), FULL)); return done(v)
def moving():
    v = begin("volume=1.00 nostrip"); v.key(0x20, .4); ok("held: none", hear(v) < .0002); v.key(0x20, .4); ok("and on", LIKE(hear(v), FULL)); v.key(0x4C, .5); ok("ten seconds on", LIKE(hear(v), FULL)); v.key(0x4A, .5); ok("ten back", LIKE(hear(v), FULL))
    a, b, y = w.seek; v.move(a + 40, y); v.mouse(0x201, a + 40, y, 1); [v.move(a + 40 + 6 * i, y, .02) for i in range(30)]; v.mouse(0x202, a + 220, y, 0, .6); ok("pulled along", LIKE(hear(v), FULL)); v.click(*w["loop"]); ok("repeat", LIKE(hear(v), FULL)); return done(v)
def between():
    v = begin("volume=0.50", "a.jpg"); ok("a photo makes none", hear(v) < .0002); v.key(N, 1.0); ok("the video beside it does", LIKE(hear(v), FULL / 2)); v.key(N, 1.0); v.move(310, 300, .3); v.shot("s-silent"); b = Where(v, film=True, video=True); x, y = b["mute"]; i = v.grab(); ink = max(sum(i.getpixel((int(x + dx), int(y + dy)))) for dx in range(-9, 10) for dy in range(-9, 10)); ok("one without sound has a grey loudspeaker", ink < 330, ink)
    v.key(0x4D, .3); v.shot("s-words"); v.key(0x28, .2); ok("its keys change nothing", "volume=0.50" in open(BARS).read() and "muted" not in open(BARS).read(), open(BARS).read()); v.key(P, 1.0); ok("the one before has sound as before", LIKE(hear(v), FULL / 2)); v.key(P, .5); ok("and it ends with the video", hear(v) < .0002); return done(v)
together(buttons=buttons, keys=keys, moving=moving, between=between)
