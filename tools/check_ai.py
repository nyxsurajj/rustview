"""The AI tools in the real window: python check_ai.py <exe> <out folder> <a photo with something in front of a background>
The model for backgrounds has to be there already (the program asks before it fetches it)."""
import ctypes, io, os, shutil, sys, tempfile, time
photo = os.path.abspath(sys.argv[3]); sys.argv = sys.argv[:3]
from drive import V, u, N, ESC
from PIL import Image
bad = []
def ok(what, true, *more):
    print(("ok   " if true else "FAIL ") + what, *([] if true else more), flush=True)
    if not true: bad.append(what)
d = tempfile.mkdtemp(prefix="rustview-check-"); Image.open(photo).convert("RGB").save(d + "/a.jpg", quality=95); Image.new("RGB", (900, 600), "gold").save(d + "/b.jpg"); w0, h0 = Image.open(d + "/a.jpg").size
v = V(d + "\\a.jpg"); s = u.GetDpiForWindow(v.h) / 96
def wait(f, most=15):
    t = time.time()
    while not f() and time.time() - t < most: time.sleep(.05)
    return time.time() - t
def click(x, y):
    w, h = [b - a for a, b in zip(v.rect()[:2], v.rect()[2:])]; p = (int(y * s if y >= 0 else h + y * s) << 16) | int(x * s if x >= 0 else w + x * s)
    for m, k in ((0x200, 0), (0x201, 1), (0x202, 0)): u.PostMessageW(v.h, m, k, p); time.sleep(.06)
save_button = lambda: v.grab().getpixel((v.grab().width - int(20 * s), int(24 * s)))
editing = lambda: all(abs(a - b) < 8 for a, b in zip(save_button(), (232, 98, 47)))
think = lambda n: u.PostMessageW(v.h, 0x8000 + 21, n, 0)
think(0); time.sleep(.4); v.shot("i-busy"); t = wait(editing); ok(f"the background goes in {t + .4:.1f} s", editing()); time.sleep(.3); v.shot("i-cut")
u.PostMessageW(v.h, 0x8000 + 20, 0, 0); f = d + "/a edited.png"; wait(lambda: os.path.exists(f), 6); time.sleep(.5); p = Image.open(f); a = p.getchannel("A") if p.mode == "RGBA" else None
ok("saved as a PNG that is clear around it", p.mode == "RGBA" and p.size == (w0, h0) and a.getextrema() == (0, 255), p.mode, p.size); ok("and it is shown", v.title().startswith("a edited.png"), v.title())
v.key(0x24, .4); think(2); t = wait(lambda: f"{2 * w0} × {2 * h0}" in v.title()); ok(f"twice as large in {t:.1f} s", editing(), v.title())
v.key(ESC, .1); wait(lambda: u.FindWindowW("#32770", "rustview"), 3); q = u.FindWindowW("#32770", "rustview"); ok("leaving asks first", bool(q)); u.PostMessageW(q, 0x111, 1, 0); time.sleep(.6)
ok("then the file itself is back", f"{w0} × {h0}" in v.title() and not editing(), v.title())
think(4); time.sleep(.05); v.key(N, 1.6); ok("going on gives it up", "(2/3)" in v.title() and not editing(), v.title())
v.close(); shutil.rmtree(d); print("PROBLEMS: " + ", ".join(bad) if bad else "all good")
