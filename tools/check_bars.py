"""The controls, the details, the editor and text recognition, by clicking in the real window: python check_bars.py <exe> <out folder>"""
import os, shutil, sys, tempfile, time
from drive import *
from PIL import ImageDraw, ImageFont
ok, bad = checks()
def folder():
    d = tempfile.mkdtemp(prefix="rustview-check-")
    for i, c in enumerate(("red", "green", "blue", "orange", "purple", "teal", "navy", "gold")): Image.new("RGB", (900, 600), c).save(f"{d}/a{i}.jpg", quality=95)
    i = Image.new("RGB", (900, 600), "red"); i.paste("blue", (450, 0, 900, 600)); i.save(f"{d}/a0.jpg", quality=95)
    t = Image.new("RGB", (1200, 700), "white"); g = ImageDraw.Draw(t); f = ImageFont.truetype("C:/Windows/Fonts/segoeui.ttf", 60)
    g.text((90, 120), "Fast picture viewer", font=f, fill="black"); g.text((90, 380), "Invoice number 48213", font=f, fill="black"); t.save(f"{d}/b-text.png")
    return d
RED, BLUE, GREEN = (254, 0, 0), (0, 0, 254), (0, 128, 0)
def controls():
    d = folder(); v = V(d + "\\a0.jpg"); w = Where(v); k = w.k; px = lambda x, y: v.grab().getpixel((int(x * k), int(y * k))); mid = (w.w / 2, w.h / 2)
    there = lambda: near(px(w.x + 300, w.row + 20), SHEET, 3)
    ok("at first only the photo", not there() and near(px(mid[0] - 60, mid[1]), RED) and near(px(mid[0] + 60, mid[1]), BLUE)); v.shot("b-view")
    v.move(300, 300, .3); v.shot("b-controls"); ok("the controls come with the mouse", there()); ok("the frame in the middle is the first picture's", near(px(w.mid, w.film - 25), ORANGE), px(w.mid, w.film - 25)); time.sleep(2.3); ok("and go when it rests", not there())
    z = lambda: int(v.title().split(" %")[0].split()[-1]); z0 = z()
    v.move(310, 300, .2); v.click(*w["right"]); ok("rotate", "600 × 900" in v.title(), v.title()); [v.key(0x52, .1) for _ in range(3)]; ok("and round again", "900 × 600" in v.title())
    v.click(*w["in"]); ok("zoom in", z() > z0, z0, z()); v.click(*w["out"]); ok("zoom out", z() == z0, z0, z())
    v.click(*w["zoom"]); v.shot("b-zoom"); v.click(w["zoom"][0], (w.row - 24 - 20 - 32 * 2) * k); ok("200 % from the list", z() == 200, z()); v.key(0x30); ok("0 fits it again", z() == z0)
    v.mouse(0x203, 600 * k, 300 * k, 1); v.mouse(0x202, 600 * k, 300 * k); ok("double click", z() == 100 if z0 != 100 else True, z()); v.key(0x30)
    v.click(*w["next"]); ok("next", v.title().startswith("a1.jpg"), v.title()); v.click(*w["prev"]); ok("previous", v.title().startswith("a0.jpg"), v.title())
    time.sleep(.6); v.shot("b-strip"); ok("the strip has small pictures", near(px(w.mid + 70, w.film), GREEN), px(w.mid + 70, w.film)); v.click(*w.frame(2)); ok("click in the strip", v.title().startswith("a2.jpg"), v.title())
    x0, y0, _, _ = v.rect(); u.PostMessageW(v.h, 0x20A, (-120 & 0xFFFF) << 16, (int(y0 + w.film * k) << 16) | int(x0 + w.mid * k)); time.sleep(.3); ok("the wheel over it goes on", v.title().startswith("a3.jpg"), v.title()); v.key(HOME)
    v.close()
    shutil.rmtree(d); return bad
def details():
    d = folder(); v = V(d + "\\a0.jpg"); w = Where(v); k = w.k; px = lambda x, y: v.grab().getpixel((int(x * k), int(y * k))); mid = (w.w / 2, w.h / 2)
    v.click(*w["info"], .8); v.shot("b-info"); card = lambda: near(px(w.w - 60, 190), SHEET, 3) and near(px(w.w - 320 - 8, 400), CANVAS, 3) or near(px(w.w - 60, 190), SHEET, 3); ok("the card with the details", card(), px(w.w - 60, 190)); ok("and the photo beside it", near(px((w.w - 336) / 2 - 60, mid[1]), RED) and near(px((w.w - 336) / 2 + 60, mid[1]), BLUE))
    b = Where(v, beside=336); v.move(300, 310, .2); ok("the dock goes along", near(px(b.x + 300, b.row + 20), SHEET, 3))
    def field():
        found = []
        @ctypes.WINFUNCTYPE(W.BOOL, W.HWND, W.LPARAM)
        def cb(h, _):
            p = W.DWORD(); u.GetWindowThreadProcessId(h, ctypes.byref(p)); c = ctypes.create_unicode_buffer(60); u.GetClassNameW(h, c, 60); found.append(h) if p.value == v.p.pid and c.value == "Edit" else None; return True
        u.EnumWindows(cb, 0); return found[0] if found else None
    v.key(0x71, .4); e = field(); ok("F2 opens a field for the name", bool(e)); [u.PostMessageW(e, 0x102, ord(c), 1) for c in "first one"]; time.sleep(.2); u.PostMessageW(e, 0x100, 0x0D, 1); time.sleep(.6)
    ok("renamed, the ending stays", os.path.exists(d + "/first one.jpg") and not os.path.exists(d + "/a0.jpg") and v.title().startswith("first one.jpg"), os.listdir(d), v.title()); v.shot("b-renamed")
    v.key(0x71, .4); e = field(); [u.PostMessageW(e, 0x102, ord(c), 1) for c in "a1"]; time.sleep(.2); u.PostMessageW(e, 0x100, 0x0D, 1); time.sleep(.4); ok("never over another file", os.path.exists(d + "/first one.jpg") and os.path.exists(d + "/a1.jpg"))
    v.key(0x71, .4); e = field(); [u.PostMessageW(e, 0x102, ord(c), 1) for c in "no"]; u.PostMessageW(e, 0x100, 0x1B, 1); time.sleep(.3); ok("Esc leaves the name as it was", os.path.exists(d + "/first one.jpg") and v.title().startswith("first one.jpg") and not field()); os.rename(d + "/first one.jpg", d + "/a0.jpg"); v.key(0x49, .3)
    v.close(); v = V(d + "\\a0.jpg"); ok("what was open is open again the next time", "info" not in open(BARS).read(), open(BARS).read())
    v.key(F11, .6); full = Where(v); ok("full screen", abs(full.w * k - u.GetSystemMetrics(0)) < 2); v.move(500, 500, .3); v.shot("b-full"); ok("with the controls", near(v.grab().getpixel((int((full.x + 300) * k), int((full.row + 20) * k))), SHEET, 3)); v.click(*full["full"], .6); ok("its button leads back", abs(Where(v).w - w.w) < 2)
    v.close()
    shutil.rmtree(d); return bad
def editor():
    d = folder(); v = V(d + "\\a0.jpg"); w = Where(v); k = w.k; px = lambda x, y: v.grab().getpixel((int(x * k), int(y * k))); mid = (w.w / 2, w.h / 2)
    v.key(0x45, .4); v.shot("b-edit"); e = Where(v, edit=True, beside=304); ok("arrows wait while editing", (v.key(N), v.title().startswith("a0"))[1])
    area = (24, 64, w.w - 352, w.h - 152); c = (area[0] + area[2] / 2, area[1] + area[3] / 2)
    v.click(*e["fliph"]); q = px(c[0] - 60, c[1]); ok("flip", near(q, BLUE), q)
    def adj(i, t): x0, x1, y = w.w - 16 - 288 + 24, w.w - 16 - 24, 64 + 84 + 56 * i; a, b = (x0 + x1) / 2, (x0 + x1) / 2 + t * (x1 - x0) / 2; v.move(a * k, y * k); v.mouse(0x201, a * k, y * k, 1); v.move((a + b) / 2 * k, y * k); v.move(b * k, y * k); v.mouse(0x202, b * k, y * k, 0, .2)
    adj(2, -1); q = px(c[0] - 60, c[1]); ok("saturation on screen", max(q) - min(q) < 8, q); v.shot("b-grey")
    v.click((w.w - 16 - 38) * k, (64 + 28) * k); q = px(c[0] - 60, c[1]); ok("reset", near(q, RED), q)
    v.click(*e["crop"]); i = v.grab(); v.shot("b-crop"); y = int(c[1] * k); xs = [x for x in range(int((w.w - 326) * k)) if near(i.getpixel((x, y)), RED) or near(i.getpixel((x, y)), BLUE)]; l, r = xs[0], xs[-1]
    v.move(r + 1, y); v.mouse(0x201, r + 1, y, 1); v.move((l + 3 * r) // 4, y); v.move((l + r) // 2, y); v.mouse(0x202, (l + r) // 2, y, 0, .2); v.shot("b-cropped"); q = v.grab().getpixel((r - 20, y)); ok("cropping darkens the rest", sum(q) < 170, q)
    v.key(ESC, .3); v.shot("b-leave"); ok("leaving asks first", near(px(c[0], 20), (0, 0, 0), 30) or sum(px(5, 400)) < 40, px(5, 400)); v.key(ESC, .3); ok("staying keeps it", near(v.grab().getpixel((r - 20, y)), q, 4)); u.PostMessageW(v.h, 0x10, 0, 0); time.sleep(.4); ok("closing the window asks too", v.p.poll() is None and sum(px(5, 400)) < 40); v.key(ESC, .3); u.ShowWindow(v.h, 6); time.sleep(.4); u.PostMessageW(v.h, 0x10, 0, 0); time.sleep(.7); ok("also when it was minimized", v.p.poll() is None and not u.IsIconic(v.h) and sum(px(5, 400)) < 40); v.key(ESC, .3)
    u.PostMessageW(v.h, 0x8000 + 20, 0, 0); until(lambda: v.title().startswith("a0 edited"), 4); names = sorted(os.listdir(d)); ok("saved beside it", "a0 edited.jpg" in names, names)
    if "a0 edited.jpg" in names: i = Image.open(d + "/a0 edited.jpg"); ok("only the red half is in the file", abs(i.width - 450) < 6 and i.height == 600 and near(i.getpixel((i.width - 8, 300)), RED), i.size, i.getpixel((i.width - 8, 300)))
    ok("the new picture is shown", until(lambda: v.title().startswith("a0 edited.jpg") and " × " in v.title(), 4), v.title())
    v.key(0x45, .3); v.key(R, .3); v.key(ESC, .3); v.key(0x0D, .4); ok("Enter leaves without saving", near(px(w.w - 60, 190), CANVAS, 3) and v.title().startswith("a0 edited.jpg"), v.title())
    v.close()
    shutil.rmtree(d); return bad
def rest():
    d = folder(); v = V(d + "\\a0.jpg"); w = Where(v); k = w.k; px = lambda x, y: v.grab().getpixel((int(x * k), int(y * k))); mid = (w.w / 2, w.h / 2)
    v.key(HOME, .3); v.key(0x09, .2); v.shot("b-focus"); v.key(0x0D, .4); ok("Tab and Enter press the first button", near(px(w.w - 60, 200), SHEET, 3), px(w.w - 60, 200)); v.key(ESC, .3)
    v.key(END, .4); v.key(0x54, .2); until(lambda: sum(1 for c in v.grab().resize((100, 60)).get_flattened_data() if near(c, (249, 216, 203), 14)) > 20, 6); v.shot("b-text"); n = sum(1 for c in v.grab().resize((100, 60)).get_flattened_data() if near(c, (249, 216, 203), 14)); ok("lines of text are found", n > 20, n); v.close()
    settings("pin nostrip"); v = V(d + "\\a0.jpg"); time.sleep(2.2); v.shot("b-pin"); w = Where(v, film=False); i = v.grab(); ok("pinned, the controls stay", near(i.getpixel((int((w.x + 300) * k), int((w.row + 20) * k))), SHEET, 3)); ok("and the photo fits between them", near(i.getpixel((int(w.w / 2 * k), int(50 * k))), CANVAS, 3) and near(i.getpixel((int((w.w / 2 - 60) * k), int(w.h / 2 * k))), RED)); v.close()
    shutil.rmtree(d); return bad
together(controls=controls, details=details, editor=editor, rest=rest)
