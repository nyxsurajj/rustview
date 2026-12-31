"""The bars, the editor and text recognition, by clicking in the real window: python check_bars.py <exe> <out folder>"""
import ctypes, os, shutil, sys, tempfile, time
sys.argv = sys.argv[:3]
from drive import V, u, N, ESC, out
from PIL import Image, ImageDraw, ImageFont
d = tempfile.mkdtemp(prefix="rustview-check-"); bad = []
def ok(what, true, *more):
    print(("ok   " if true else "FAIL ") + what, *([] if true else more))
    if not true: bad.append(what)
for i, c in enumerate(("red", "green", "blue", "orange", "purple", "teal", "navy", "gold")): Image.new("RGB", (900, 600), c).save(f"{d}/a{i}.jpg", quality=95)
i = Image.new("RGB", (900, 600), "red"); i.paste("blue", (450, 0, 900, 600)); i.save(f"{d}/a0.jpg", quality=95)
t = Image.new("RGB", (1200, 700), "white"); g = ImageDraw.Draw(t); f = ImageFont.truetype("C:/Windows/Fonts/segoeui.ttf", 60)
g.text((90, 120), "Fast picture viewer", font=f, fill="black"); g.text((90, 380), "Invoice number 48213", font=f, fill="black"); t.save(f"{d}/b-text.png")
cfg = os.path.join(os.environ["LOCALAPPDATA"], "rustview", "bars.txt"); old = open(cfg).read() if os.path.exists(cfg) else None
if old is not None: os.remove(cfg)
v = V(d + "\\a0.jpg"); s = u.GetDpiForWindow(v.h) / 96
size = lambda: (lambda r: (r[2] - r[0], r[3] - r[1]))(v.rect())
def at(x, y): w, h = size(); return int(x * s if x >= 0 else w + x * s), int(y * s if y >= 0 else h + y * s)
lp = lambda p: (p[1] << 16) | (p[0] & 0xFFFF)
def move(p, wait=.05): u.PostMessageW(v.h, 0x200, 0, lp(p)); time.sleep(wait)
def down(p): u.PostMessageW(v.h, 0x201, 1, lp(p)); time.sleep(.05)
def up(p, wait=.25): u.PostMessageW(v.h, 0x202, 0, lp(p)); time.sleep(wait)
def click(x, y, wait=.25): p = at(x, y); move(p); down(p); up(p, wait)
def drag(a, b): down(a); move(((a[0] + b[0]) // 2, (a[1] + b[1]) // 2)); move(b); up(b)
px = lambda x, y: v.grab().getpixel(at(x, y))
near = lambda a, b, n=40: all(abs(p - q) <= n for p, q in zip(a, b))
RED, BLUE = (254, 0, 0), (0, 0, 254)
def mid(): w, h = size(); return w / s / 2, (h / s + 8) / 2
v.shot("b-view"); ok("bars leave the picture whole", near(px(mid()[0] - 60, mid()[1]), RED) and near(px(mid()[0] + 60, mid()[1]), BLUE))
click(118, 24); ok("rotate button", "600 × 900" in v.title(), v.title()); [v.key(0x52, .1) for _ in range(3)]
z = lambda: int(v.title().split(" %")[0].split()[-1]); z0 = z(); click(-74, -20); ok("zoom in button", z() > z0, z0, z()); click(-238, -20); click(-280 + 0, -20, .05) if False else None
p = at(-204, -20); down(p); move(at(-130, -20)); a = z(); move(at(-110, -20)); b = z(); up(at(-110, -20)); ok("zoom slider", b > a > z0, z0, a, b)
click(-366, -20); ok("back to fit", z() == z0, z()); 
click(26, -20, 1.5); v.shot("b-strip"); ok("strip shows", near(px(mid()[0] + 74, -80), (0, 128, 0)), px(mid()[0] + 74, -80))
click(mid()[0] + 148, -80, .4); ok("click in the strip", v.title().startswith("a2.jpg"), v.title()); v.key(0x24)
w = size()[0] / s; click(w / 2 - 22, -20, 1.2); v.shot("b-info"); ok("details at the side", near(px(-280, 100), (32, 32, 32), 3), px(-280, 100)); click(w / 2 - 22, -20); click(26, -20)
# full screen has no bars
click(-26, -20, .6); ok("full screen", size()[0] == u.GetSystemMetrics(0) and px(5, 5) != (32, 32, 32)); v.key(ESC, .5)
# editing
v.key(0x45); v.shot("b-edit"); ok("arrows wait while editing", (v.key(N), v.title().startswith("a0"))[1])
c = lambda: (mid()[0] - 150, (size()[1] / s + 48) / 2)
click(174, 24); q = px(c()[0] - 60, c()[1]); ok("flip", near(q, BLUE), q)
def adj(i, t): x0, x1 = -276, -24; y = 48 + 46 + i * 60; drag(at((x0 + x1) / 2, y), at((x0 + x1) / 2 + t * (x1 - x0) / 2, y))
adj(2, -1); q = px(c()[0] - 60, c()[1]); ok("saturation on screen", max(q) - min(q) < 8, q); v.shot("b-grey")
click(-240, 48 + 16 + 240 + 18); q = px(c()[0] - 60, c()[1]); ok("reset", near(q, RED), q)
click(26, 24); g0 = v.grab(); v.shot("b-crop")
e = v.grab(); y = int(c()[1] * s); xs = [x for x in range(e.width - int(300 * s)) if near(e.getpixel((x, y)), RED) or near(e.getpixel((x, y)), BLUE)]
l, r = xs[0], xs[-1]; drag((r, y), ((l + r) // 2, y)); v.shot("b-cropped"); q = v.grab().getpixel((r - 20, y)); ok("cropping darkens the rest", sum(q) < 170, q)
class S: pass
u.PostMessageW(v.h, 0x8000 + 20, 0, 0); time.sleep(1.2); names = sorted(os.listdir(d)); ok("saved beside it", "a0 edited.jpg" in names, names)
if "a0 edited.jpg" in names: i = Image.open(d + "/a0 edited.jpg"); ok("only the red half is in the file", abs(i.width - 450) < 6 and i.height == 600 and near(i.getpixel((i.width - 8, 300)), RED), i.size, i.getpixel((i.width - 8, 300)))
ok("the new picture is shown", v.title().startswith("a0 edited.jpg"), v.title())
# text
v.key(END := 0x23, .4); v.key(0x54, 2.5); v.shot("b-text"); v.close()
if old is None: os.path.exists(cfg) and os.remove(cfg)
else: open(cfg, "w").write(old)
shutil.rmtree(d); print("PROBLEMS: " + ", ".join(bad) if bad else "all good")
