"""The window without a title of Windows' own: where it is taken, made larger and closed, how small it gets, and that it comes back where it was.
python check_window.py <exe> <out folder>"""
import os, shutil, sys, tempfile, time
from drive import *
ok, bad = checks()
u.SendMessageW.argtypes = [W.HWND, W.UINT, W.WPARAM, W.LPARAM]; u.SendMessageW.restype = ctypes.c_ssize_t
LEFT, RIGHT, TOP, TOPLEFT, TOPRIGHT, BOTTOM, CAPTION, CLIENT, MIN, MAX, SHUT = 10, 11, 12, 13, 14, 15, 2, 1, 8, 9, 20
def begin(path=None, **more):
    global d; d = tempfile.mkdtemp(prefix="rustview-check-"); i = Image.new("RGB", (1500, 1000), "red"); i.paste("blue", (750, 0, 1500, 1000)); i.save(d + "/a0.jpg", quality=95)
    Image.new("RGB", (600, 900), "green").save(d + "/a1.jpg"); v = V(d + "\\" + (path or "a0.jpg")); return v, Where(v)
def outer(v): r = W.RECT(); u.GetWindowRect(v.h, ctypes.byref(r)); return r.left, r.top, r.right, r.bottom
def hit(v, x, y): p = W.POINT(int(x), int(y)); u.ClientToScreen(v.h, ctypes.byref(p)); return u.SendMessageW(v.h, 0x84, 0, (p.y & 0xFFFF) << 16 | (p.x & 0xFFFF))
def cap(v, which): [u.PostMessageW(v.h, m, which, 0) for m in (0xA1, 0xA2)]; time.sleep(.6)
def sized(v, w, h): u.SetWindowPos(v.h, None, 0, 0, w, h, 0x16); time.sleep(.5); return Where(v)
def frame():
    v, w = begin(); k = w.k; cw, ch = w.w * k, w.h * k; v.move(300, 300, .3)
    for what, x, y, want in [("upper edge", cw / 2, 1, TOP), ("upper left corner", 3, 1, TOPLEFT), ("upper right corner", cw - 3, 1, TOPRIGHT), ("lower edge", cw / 2, ch + 3, BOTTOM), ("left edge", -3, ch / 2, LEFT), ("right edge", cw + 2, ch / 2, RIGHT),
            ("top of the photo moves the window", cw / 2, 24 * k, CAPTION), ("minimize", cw - 116 * k, 30 * k, MIN), ("maximize", cw - 76 * k, 30 * k, MAX), ("close", cw - 36 * k, 30 * k, SHUT), ("close reaches the corner", cw - 2, 15 * k, SHUT), ("the photo", cw / 2, ch / 2, CLIENT), ("under the title", cw / 2, 60 * k, CLIENT)]: g = hit(v, x, y); ok(what, g == want, g, want)
    was = outer(v); cap(v, MAX); ok("maximized", bool(u.IsZoomed(v.h))); r = W.RECT(); u.SystemParametersInfoW(0x30, 0, ctypes.byref(r), 0); c = v.rect(); ok("it has all the room beside the taskbar, and no more", c == (r.left, r.top, r.right, r.bottom), c, (r.left, r.top, r.right, r.bottom)); v.shot("w-max")
    ok("there the photo's top edge is no edge", hit(v, 900, 0) == CAPTION, hit(v, 900, 0)); cap(v, MAX); ok("and back", outer(v) == was, outer(v), was)
    cap(v, MIN); ok("minimized", bool(u.IsIconic(v.h))); u.ShowWindow(v.h, 9); time.sleep(.5); ok("and back again", outer(v) == was); i = v.grab(); ok("with the photo in it", near(i.getpixel((int(cw / 2 - 60), int(ch / 2))), (254, 0, 0)), i.getpixel((int(cw / 2 - 60), int(ch / 2))))
    u.SetWindowPos(v.h, None, 40, 60, 900, 640, 0x14); time.sleep(.4); was = outer(v); cap(v, SHUT); ok("closed by its button", v.p.wait(4) == 0, v.p.poll()); v = V(d + "\\a0.jpg"); ok("the next time it is where it was", outer(v) == was, outer(v), was); v.close(); shutil.rmtree(d); return bad
def small():
    v, w = begin(); w = sized(v, 200, 200); ok("never smaller than its controls need", w.w >= 480 and w.h >= 400, w.w, w.h); v.move(200, 200, .3); v.shot("w-small"); v.click(*w["full"], .6) ; ok("the last button is there", abs(Where(v).w * w.k - u.GetSystemMetrics(0)) < 2); v.key(F11, .5)
    v.key(0x49, .5); v.shot("w-small-info"); v.key(0x49, .3); v.key(0x45, .5); v.move(210, 200, .2); v.shot("w-small-edit"); v.key(ESC, .3); w = sized(v, 660, 900); v.key(N, .6); v.move(220, 220, .3); v.shot("w-tall"); v.close(); shutil.rmtree(d); return bad
def large():
    os.environ["RUSTVIEW_SCALE"] = "1.5"; v, w = begin(); w = sized(v, 1700, 1000); v.move(300, 300, .3); v.shot("w-150"); ok("one and a half times as large", near(v.grab().getpixel((int((w.x + 300) * 1.5), int((w.row + 20) * 1.5))), SHEET, 3)); v.click(*w["info"], .8); v.shot("w-150-info"); v.key(0x49, .3); v.key(0x45, .5); v.shot("w-150-edit"); v.close(); shutil.rmtree(d); return bad
together(frame=frame, small=small, large=large)
