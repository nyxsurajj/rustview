"""Drives the real window and saves what it shows: python drive.py <exe> <out folder>. Prints step times from the program's own trace."""
import ctypes, os, subprocess, sys, tempfile, time, statistics as st
from ctypes import wintypes as W
from PIL import Image
u = ctypes.windll.user32; u.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))
u.PostMessageW.argtypes = [W.HWND, W.UINT, W.WPARAM, W.LPARAM]
exe, out = os.path.abspath(sys.argv[1]), sys.argv[2]; os.makedirs(out, exist_ok=True)
root = os.path.abspath("bench-images")
def window(pid):
    found = []
    @ctypes.WINFUNCTYPE(W.BOOL, W.HWND, W.LPARAM)
    def cb(h, _):
        p = W.DWORD(); u.GetWindowThreadProcessId(h, ctypes.byref(p))
        if p.value == pid and u.IsWindowVisible(h): found.append(h)
        return True
    u.EnumWindows(cb, 0); return found[0] if found else None
class V:
    def __init__(s, path):
        s.trace = tempfile.mktemp(); s.p = subprocess.Popen([exe, path], env={**os.environ, "RUSTVIEW_TRACE": s.trace})
        while not (h := window(s.p.pid)): time.sleep(.02)
        s.h = h; time.sleep(.9)
    def key(s, vk, wait=.25, repeat=0): u.PostMessageW(s.h, 0x100, vk, 0x40000001 if repeat else 1); time.sleep(wait)
    def title(s): b = ctypes.create_unicode_buffer(300); u.GetWindowTextW(s.h, b, 300); return b.value
    def rect(s): r = W.RECT(); u.GetClientRect(s.h, ctypes.byref(r)); p = W.POINT(0, 0); u.ClientToScreen(s.h, ctypes.byref(p)); return p.x, p.y, p.x + r.right, p.y + r.bottom
    def grab(s):
        """Only this window, also when others cover it."""
        if s.p.poll() is not None: raise SystemExit(f"the program has ended with {s.p.poll()}")
        if u.IsIconic(s.h): print("(the window was minimized by someone: brought back)"); u.ShowWindow(s.h, 4); time.sleep(.5)
        x0, y0, x1, y1 = s.rect(); w, h = x1 - x0, y1 - y0; g = ctypes.windll.gdi32
        for f in (u.GetDC, g.CreateCompatibleDC, g.CreateCompatibleBitmap, g.SelectObject): f.restype = ctypes.c_void_p
        P = ctypes.c_void_p; dc = P(u.GetDC(None)); m = P(g.CreateCompatibleDC(dc)); b = P(g.CreateCompatibleBitmap(dc, w, h)); g.SelectObject(m, b)
        u.PrintWindow(W.HWND(s.h), m, 3); buf = ctypes.create_string_buffer(w * h * 4)
        bi = (ctypes.c_int32 * 10)(40, w, -h, 1 | 32 << 16, 0, 0, 0, 0, 0, 0); g.GetDIBits(m, b, 0, h, buf, bi, 0)
        g.DeleteDC(m); g.DeleteObject(b); u.ReleaseDC(None, dc)
        return Image.frombuffer("RGB", (w, h), buf, "raw", "BGRX", 0, 1).copy()
    def shot(s, name): i = s.grab(); i.save(f"{out}/{name}.png"); print(f"{name:12} {s.title()}")
    def wheel(s, n, wait=.02): x0, y0, x1, y1 = s.rect(); u.PostMessageW(s.h, 0x20A, (n & 0xFFFF) << 16, (((y0 + y1) // 2) << 16) | ((x0 + x1) // 2)); time.sleep(wait)
    def events(s, what): return [float(l.split()[-1]) for l in open(s.trace) if what in l]
    def close(s): u.PostMessageW(s.h, 0x10, 0, 0); c = s.p.wait(5); assert c == 0, c
N, P, HOME, END, R, F11, ESC, ONE = 0x27, 0x25, 0x24, 0x23, 0x52, 0x7A, 0x1B, 0x31
if __name__ == "__main__":
    v = V(root + "\\album\\photo1.jpg"); v.shot("open")
    for _ in range(8): v.key(N, .3)
    print("next, a picture every 0.3 s: ms", v.events("step took")[1:])
    v.shot("next8"); n = len(v.events("step took"))
    t = time.time()
    for _ in range(60): v.key(N, .033, 1)
    time.sleep(.3); s = v.events("step took")[n:]
    print("held key:", len(s), "pictures, ms each", [round(x) for x in s]); v.shot("held")
    v.key(HOME); v.key(R, .3); v.shot("rotated"); v.key(ONE, .3); v.shot("actual")
    n = len(v.events("drawn in"))
    for _ in range(40): v.wheel(60, .012)
    for _ in range(60): v.wheel(-60, .012)
    d = v.events("drawn in")[n:]; print("zoom frames", len(d), "median", st.median(d), "max", max(d))
    v.key(F11, .5); v.shot("full"); v.key(ESC, .4); v.shot("back"); v.close()
