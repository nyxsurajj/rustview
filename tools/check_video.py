"""Videos in the real window: python check_video.py <exe> <out folder> <folder of test videos (see make_videos.py)>"""
import os, shutil, sys, tempfile, time
src = os.path.abspath(sys.argv[3]); sys.argv = sys.argv[:3]
from drive import V, u, N, P, ESC, F11
from PIL import Image
bad = []
def ok(what, true, *more):
    print(("ok   " if true else "FAIL ") + what, *([] if true else more), flush=True)
    if not true: bad.append(what)
near = lambda a, b, n=45: all(abs(p - q) <= n for p, q in zip(a, b))
RED, GREEN, BLUE, WHITE = (254, 0, 0), (0, 128, 0), (0, 0, 254), (255, 255, 255)
d = tempfile.mkdtemp(prefix="rustview-check-")
for f in os.listdir(src): shutil.copy(os.path.join(src, f), d)
Image.new("RGB", (900, 600), "gold").save(d + "/a.jpg", quality=95)
cfg = os.path.join(os.environ["LOCALAPPDATA"], "rustview", "bars.txt"); old = open(cfg).read() if os.path.exists(cfg) else ""
open(cfg, "w").write("volume=0.00 muted")
first = d + "\\b clip #1 50%.mp4"; t0 = time.time(); v = V(first); s = u.GetDpiForWindow(v.h) / 96
size = lambda: (lambda r: (r[2] - r[0], r[3] - r[1]))(v.rect())
def at(x, y): w, h = size(); return int(x * s if x >= 0 else w + x * s), int(y * s if y >= 0 else h + y * s)
lp = lambda p: (p[1] << 16) | (p[0] & 0xFFFF)
def send(m, p, w=0, wait=.08): u.PostMessageW(v.h, m, w, lp(p)); time.sleep(wait)
def click(x, y, wait=.3): p = at(x, y); send(0x200, p); send(0x201, p, 1); send(0x202, p, wait=wait)
def colour():
    """The field beside the arrow."""
    i = v.grab(); w, h = i.size; return i.getpixel((w // 2 - int(h * .1) - int(100 * s), int(h * .75)))
name = lambda c: next((n for n, k in (("red", RED), ("green", GREEN), ("blue", BLUE)) if near(c, k)), str(c))
seen = [name(colour())]
while time.time() - t0 < 5: seen.append(name(colour())); time.sleep(.15)
order = [c for i, c in enumerate(seen) if i == 0 or c != seen[i - 1]]
v.shot("v-play"); ok("plays by itself: red, green, blue", order == ["red", "green", "blue"], order)
time.sleep(2.2); v.shot("v-end"); ok("stays on the last frame", name(colour()) == "blue", colour())
v.key(0x20, .5); ok("Space plays it again", name(colour()) == "red", colour())
v.key(0x20, .2); held = colour(); time.sleep(2.2); print("   then", name(held)); ok("Space holds it", name(colour()) == "red", colour())
w = size()[0] / s; x0 = 6 + 44 * 3 + 112 + 8 if w > 680 else 6 + 44 * 2 + 112 + 8; x1 = w - 46 - 44 - (100 if w > 680 else 0) - 44 - 8 - 8
click(x0 + (x1 - x0) * .5, -20, .9); ok("the slider goes to the middle", name(colour()) == "green", colour())
v.shot("v-seek")
p, q = at(x0 + (x1 - x0) * .5, -20), at(x0 + (x1 - x0) * .9, -20); send(0x200, p); send(0x201, p, 1); send(0x200, q, wait=.5); held = name(colour()); send(0x202, q, wait=.6)
ok("pulling it shows where it is", held == "blue" and name(colour()) == "blue", held, colour())
v.key(0x25, .1) if False else None
v.key(0x4A, .8); ok("J goes back", name(colour()) == "red", colour())  # ten seconds back: the beginning
v.key(F11, .7); low = lambda: v.grab().getpixel((3, u.GetSystemMetrics(1) - 5)); ok("full screen", v.grab().size[0] == u.GetSystemMetrics(0))
send(0x200, (300, 300)); send(0x200, (310, 310), wait=.3); v.shot("v-full"); ok("its bar comes with the mouse", near(low(), (30, 30, 30), 6), low())
t = time.time()
while near(low(), (30, 30, 30), 5) and time.time() - t < 9: time.sleep(.2)
ok("and goes again when the mouse rests", not near(low(), (30, 30, 30), 5), low()); v.key(ESC, .6)
# from file to file, videos and pictures mixed
names = sorted(os.listdir(d)); result = {}
v.key(0x24, .5); ok("to a picture beside it", v.title().startswith("a.jpg") and near(v.grab().getpixel((size()[0] // 2, size()[1] // 2)), (255, 215, 0)), v.title())
for f in names[1:]:
    v.key(N, 1.1); i = v.grab(); c = name(colour()); result[f] = c; v.shot("v-" + os.path.splitext(f)[1][1:] + f[0])
    if not f.startswith("h-") and " × " not in v.title(): print("   trace:", [l.strip() for l in open(v.trace) if "video" in l or "step" in l][-9:])
    if not f.startswith("h-"): ok("plays " + f, v.title().startswith(f) and " × " in v.title(), v.title())
    else: ok("a damaged video says so", v.title().startswith(f) and " × " not in v.title(), v.title())
i = Image.open(sys.argv[2] + "/v-mp4e.png"); ok("a turned video stands upright", i.getpixel((i.width // 2, i.height // 2)) == (255, 255, 255) or near(i.getpixel((i.width // 2, i.height // 2)), WHITE), i.getpixel((i.width // 2, i.height // 2)))
# deleting one that plays
v.key(0x24, .4); v.key(N, .8); v.key(0x2E, .3); t = time.time()
while os.path.exists(first) and time.time() - t < 6: time.sleep(.1)
ok("delete while it plays", not os.path.exists(first)); time.sleep(.8); ok("the next one is shown", v.title().startswith("c.mkv"), v.title())
for _ in range(6): v.key(N, .05); v.key(P, .05)
time.sleep(1); ok("quick steps back and forth", v.title().startswith("c.mkv") and " × " in v.title(), v.title())
v.close(); open(cfg, "w").write(old); shutil.rmtree(d, ignore_errors=True)
print("PROBLEMS: " + ", ".join(bad) if bad else "all good")
