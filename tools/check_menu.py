"""The right button's menu and Resize, in the real window: python check_menu.py <exe> <out folder>"""
import ctypes, os, shutil, sys, tempfile, time
sys.argv = sys.argv[:3]
from drive import V, u, N, ESC
from ctypes import wintypes as W
from PIL import Image
d = tempfile.mkdtemp(prefix="rustview-check-"); bad = []
def ok(what, true, *more):
    print(("ok   " if true else "FAIL ") + what, *([] if true else more))
    if not true: bad.append(what)
for i, c in enumerate(("red", "green", "blue")): Image.new("RGB", (900, 600), c).save(f"{d}/a{i}.jpg", quality=95)
cfg = os.path.join(os.environ["LOCALAPPDATA"], "rustview", "bars.txt"); old = open(cfg).read() if os.path.exists(cfg) else ""; open(cfg, "w").write("")
v = V(d + "\\a0.jpg"); s = u.GetDpiForWindow(v.h) / 96
lp = lambda x, y: (int(y) << 16) | (int(x) & 0xFFFF)
def send(m, x, y, w=0, wait=.15): u.PostMessageW(v.h, m, w, lp(x * s, y * s)); time.sleep(wait)
def menu(x, y): p = W.POINT(int(x * s), int(y * s)); u.ClientToScreen(v.h, ctypes.byref(p)); u.PostMessageW(v.h, 0x7B, 0, lp(p.x, p.y)); time.sleep(.3)
def click(x, y, wait=.3): send(0x200, x, y); send(0x201, x, y, 1); send(0x202, x, y, wait=wait)
px = lambda x, y: v.grab().getpixel((int(x * s), int(y * s)))
near = lambda a, b, n=12: all(abs(p - q) <= n for p, q in zip(a, b))
PANEL = (43, 43, 43); X, Y = 400, 200
row = lambda i: Y + 6 + 58 + 9 + [17, 51, 85, 128, 162, 205, 239][i]
menu(X, Y); ok("menu opens", near(px(X + 150, Y + 3), PANEL), px(X + 150, Y + 3))
send(0x200, X + 100, row(1), wait=1.2); v.shot("m-openwith"); ok("second list opens", near(px(X + 304 + 200, row(1)), PANEL), px(X + 504, row(1)))
send(0x200, X + 100, row(4), wait=.3); v.shot("m-setas"); send(0x200, X + 320, row(4)); ok("the second list stays while the mouse goes there", near(px(X + 304 + 200, row(4) + 34), PANEL))
click(X - 100, Y + 100); ok("a click beside it closes it", not near(px(X + 150, Y + 3), PANEL))
menu(X, Y); click(X + 100, row(5), .8); ok("filmstrip from the menu", v.grab().getpixel((5, int((v.rect()[3] - v.rect()[1]) - 100 * s))) == (32, 32, 32)); v.key(0x46, .3)
menu(X, Y); v.key(0x28); v.key(0x28); v.key(ESC); ok("Esc closes only the menu", u.IsWindow(v.h) and not near(px(X + 150, Y + 3), PANEL))
menu(X, Y); click(X + 100, row(2)); u.OpenClipboard(None); ctypes.windll.user32.GetClipboardData.restype = ctypes.c_void_p; h = u.GetClipboardData(13); g = ctypes.windll.kernel32.GlobalLock; g.restype = ctypes.c_void_p; g.argtypes = [ctypes.c_void_p]; t = ctypes.wstring_at(g(h)) if h else ""; u.CloseClipboard()
ok("copy as path", t.endswith("a0.jpg"), t)
menu(X, Y); click(X + 100, row(3)); v.shot("m-resize"); w, hh = [(b - a) / s for a, b in zip(v.rect()[:2], v.rect()[2:])]; bx, by = (w - 380) / 2, (hh - 236) / 2
for k in "450": v.key(ord(k), .05)
time.sleep(.2); v.shot("m-resize2"); u.PostMessageW(v.h, 0x8000 + 20, 0, 0); time.sleep(1.2)
f = d + "/a0 resized.jpg"; ok("resized, the height followed", os.path.exists(f) and Image.open(f).size == (450, 300), os.listdir(d), os.path.exists(f) and Image.open(f).size)
menu(X, Y); click(X + 100, row(3)); click(bx + 20 + 87 + 40, by + 140); click(bx + 100, by + 200); ok("cancel", v.title().startswith("a0 resized"), v.title())
menu(w - 20, hh - 20); v.shot("m-corner"); v.key(ESC); v.close(); open(cfg, "w").write(old); shutil.rmtree(d)
print("PROBLEMS: " + ", ".join(bad) if bad else "all good")
