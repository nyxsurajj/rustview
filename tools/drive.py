"""Drives the real window and saves what it shows: python drive.py <exe> <out folder>. Prints step times from the program's own trace.
The window is on a desktop of its own, which nobody sees, and has settings of its own: whoever works at this computer is not disturbed.
SHOW=1 puts it on the screen. RUSTVIEW_MOTION=1 lets things move; without it everything is there at once."""
import ctypes, os, sys, tempfile, time, statistics as st
from ctypes import wintypes as W
from PIL import Image
u, k32 = ctypes.WinDLL("user32", use_last_error=True), ctypes.WinDLL("kernel32", use_last_error=True); P_ = ctypes.c_void_p
DESK = None if os.environ.get("SHOW") else f"rustview-check-{os.getpid()}"
if DESK:
    u.CreateDesktopW.restype = P_; u.CreateDesktopW.argtypes = [W.LPCWSTR, P_, P_, W.DWORD, W.DWORD, P_]; u.SetThreadDesktop.argtypes = [P_]
    desk = u.CreateDesktopW(DESK, None, None, 0, 0x10000000, None); assert desk and u.SetThreadDesktop(desk), ctypes.get_last_error()
u.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))
u.PostMessageW.argtypes = [W.HWND, W.UINT, W.WPARAM, W.LPARAM]
exe, out = os.path.abspath(sys.argv[1]), sys.argv[2]; os.makedirs(out, exist_ok=True)
root = os.path.abspath("bench-images")
REAL = os.environ["LOCALAPPDATA"]; HOME_ = tempfile.mkdtemp(prefix="rustview-check-home-"); os.makedirs(HOME_ + "/rustview"); os.environ["LOCALAPPDATA"] = HOME_
# the large model for backgrounds is not copied: it is the same file under a second name
for f in (os.listdir(REAL + "/rustview/models") if os.path.isdir(REAL + "/rustview/models") else []):
    os.makedirs(HOME_ + "/rustview/models", exist_ok=True)
    try: os.link(f"{REAL}/rustview/models/{f}", f"{HOME_}/rustview/models/{f}")
    except OSError: pass
BARS = HOME_ + "/rustview/bars.txt"
def settings(words): open(BARS, "w").write(words)
import atexit, shutil; atexit.register(lambda: shutil.rmtree(HOME_, ignore_errors=True))
class SI(ctypes.Structure): _fields_ = [("cb", W.DWORD), ("r", W.LPWSTR), ("desk", W.LPWSTR), ("title", W.LPWSTR)] + [(n, W.DWORD) for n in ("x", "y", "w", "h", "cx", "cy", "fill", "flags")] + [("show", W.WORD), ("r2", W.WORD), ("r3", P_), ("i", W.HANDLE), ("o", W.HANDLE), ("e", W.HANDLE)]
class PI(ctypes.Structure): _fields_ = [("p", W.HANDLE), ("t", W.HANDLE), ("pid", W.DWORD), ("tid", W.DWORD)]
class Process:
    """What subprocess.Popen cannot do: begin on another desktop. None of them outlives the script: it would hold the file of the program."""
    all = []
    def __init__(s, line, env):
        was = {n: os.environ.get(n) for n in env}; os.environ.update(env); a, b = SI(), PI(); a.cb = ctypes.sizeof(SI); a.desk = "winsta0\\" + DESK if DESK else None
        if not DESK: a.flags, a.show = 1, 4 # on the screen, but whoever types there goes on typing where they are
        k32.CreateProcessW.argtypes = [W.LPCWSTR, W.LPWSTR, P_, P_, W.BOOL, W.DWORD, P_, W.LPCWSTR, P_, P_]; ok = k32.CreateProcessW(None, ctypes.create_unicode_buffer(line), None, None, False, 0, None, None, ctypes.byref(a), ctypes.byref(b)); e = ctypes.get_last_error()
        for n, v in was.items(): os.environ.pop(n) if v is None else os.environ.__setitem__(n, v)
        assert ok, e
        s.h, s.pid = b.p, b.pid; Process.all.append(s)
    def wait(s, most): k32.WaitForSingleObject(s.h, int(most * 1000)); return s.poll()
    def poll(s): c = W.DWORD(); k32.GetExitCodeProcess(s.h, ctypes.byref(c)); return None if c.value == 259 else c.value
    def kill(s): k32.TerminateProcess(s.h, 1); s.wait(3)
atexit.register(lambda: [p.kill() for p in Process.all if p.poll() is None])
def window(pid):
    found = []
    @ctypes.WINFUNCTYPE(W.BOOL, W.HWND, W.LPARAM)
    def cb(h, _):
        p = W.DWORD(); u.GetWindowThreadProcessId(h, ctypes.byref(p)); c = ctypes.create_unicode_buffer(60); u.GetClassNameW(h, c, 60)
        if p.value == pid and c.value == "rustview" and u.IsWindowVisible(h): found.append(h)
        return True
    u.EnumWindows(cb, 0); return found[0] if found else None
class V:
    def __init__(s, path, wait=.9):
        s.trace = tempfile.mktemp(); s.p = Process(f'"{exe}" "{path}"' if path else f'"{exe}"', {"RUSTVIEW_TRACE": s.trace}); t = time.time()
        while not (h := window(s.p.pid)): time.sleep(.02); assert time.time() - t < 10 and s.p.poll() is None, "no window"
        s.h = h; time.sleep(wait)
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
    def mouse(s, m, x, y, w=0, wait=.05): u.PostMessageW(s.h, m, w, (int(y) << 16) | (int(x) & 0xFFFF)); time.sleep(wait)
    def move(s, x, y, wait=.05): s.mouse(0x200, x, y, 0, wait)
    def click(s, x, y, wait=.25): s.move(x, y); s.mouse(0x201, x, y, 1); s.mouse(0x202, x, y, 0, wait)
    def events(s, what): return [float(l.split()[-1]) for l in open(s.trace) if what in l]
    def close(s):
        u.PostMessageW(s.h, 0x10, 0, 0); c = s.p.wait(5); assert c == 0, c
class Where:
    """The middle of everything in the dock, in pixels at 96 dpi: the same arithmetic as in bars.rs. Negative: from the right or from below."""
    def __init__(s, v, film=True, video=False, edit=False, beside=0):
        s.v, k = v, float(os.environ.get("RUSTVIEW_SCALE") or u.GetDpiForWindow(v.h) / 96); s.k = k; x0, y0, x1, y1 = v.rect(); s.w, s.h = (x1 - x0) / k, (y1 - y0) / k
        s.free = s.w - beside; s.wide = min(712, s.free - 24); s.high = 48 + (84 if film and not edit else 0) + (32 if video and not edit else 0); s.x, s.y = (s.free - s.wide) / 2, s.h - 16 - s.high; s.row = s.h - 40; s.mid = s.free / 2
        left = ["play", "mute", "volume", "loop", "delete", "more"] if video else ["crop", "left", "right", "fliph", "flipv"] if edit else ["edit", "cut", "right", "delete", "share", "with", "more"]
        s.at = {}; x = s.x + 8
        for n in left: w = 84 if n == "volume" else 36; s.at[n] = (x + w / 2, s.row); x += w
        x = s.x + s.wide - 8
        for n in (["save", "cancel"] if edit else ["full", "info"] if video else ["full", "in", "zoom", "out", "info"]): w = {"zoom": 52, "save": 88, "cancel": 70}.get(n, 36); s.at[n] = (x - w / 2, s.row); x -= w + (8 if edit else 0)
        if not edit: s.at["prev"], s.at["next"] = (s.mid - 60, s.row), (s.mid + 60, s.row)
        s.at["min"], s.at["max"], s.at["shut"] = [(s.w - 134 + 20 + 40 * i, 30) for i in range(3)]
        if film: s.film = s.y + 37
        s.seek = (s.x + 62, s.x + s.wide - 62, s.h - 16 - 48 - 20)
    def __getitem__(s, n): return tuple(c * s.k for c in s.at[n])
    def frame(s, n): return (s.mid + 70 * n) * s.k, s.film * s.k
def together(**parts):
    """Each part in a process of its own, with a desktop and settings of its own, all at the same time. What they say comes in order."""
    import subprocess
    if len(sys.argv) > 3: bad = parts[sys.argv[3]](); print("PROBLEMS: " + ", ".join(bad) if bad else "all good"); return
    run = [(n, subprocess.Popen([sys.executable, sys.argv[0], exe, out, n], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, env={**os.environ, "LOCALAPPDATA": REAL, "PYTHONIOENCODING": "utf8"})) for n in parts]; bad = []
    for n, p in run: said = p.communicate()[0].decode("utf8", "replace").strip().splitlines(); print(f"-- {n}", *said[:-1], sep="\n"); bad += [] if said and said[-1] == "all good" else [f"{n}: {said[-1] if said else 'nothing said'}"]
    print("PROBLEMS: " + "; ".join(bad) if bad else "all good")
def checks():
    """ok(what, is it so, more to say when it is not), and the list of what is not."""
    bad = []
    def ok(what, true, *more): print(("ok   " if true else "FAIL ") + what, *([] if true else more), flush=True); bad.append(what) if not true else None
    return ok, bad
near = lambda a, b, n=40: all(abs(p - q) <= n for p, q in zip(a, b))
SHEET, CANVAS, ORANGE = (28, 28, 28), (20, 20, 20), (232, 98, 47)
def until(f, most=8):
    t = time.time()
    while not f() and time.time() - t < most: time.sleep(.05)
    return bool(f())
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
