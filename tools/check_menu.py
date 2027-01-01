"""The right button's list, Resize, and the question whether this should be the program for pictures, in the real window:
python check_menu.py <exe> <out folder>"""
import os, shutil, sys, tempfile, time
from drive import *
ok, bad = checks(); X, Y = 400, 120
def begin():
    global v, k, w, d; d = tempfile.mkdtemp(prefix="rustview-check-")
    for i, c in enumerate(("red", "green", "blue")): Image.new("RGB", (900, 600), c).save(f"{d}/a{i}.jpg", quality=95)
    v = V(d + "\\a0.jpg"); w = Where(v); k = w.k
px = lambda x, y: v.grab().getpixel((int(x * k), int(y * k)))
def menu(x=X, y=Y): p = W.POINT(int(x * k), int(y * k)); u.ClientToScreen(v.h, ctypes.byref(p)); u.PostMessageW(v.h, 0x7B, 0, (p.y << 16) | (p.x & 0xFFFF)); time.sleep(.3)
row = lambda n: Y + 20 + 32 * n + 9 * sum(n >= g for g in (3, 7, 10, 12))  # copy, path, save | edit, cut, larger, resize | with, share, set as | strip, slides | delete
click = lambda x, y, wait=.3: v.click(x * k, y * k, wait); move = lambda x, y, wait=.3: v.move(x * k, y * k, wait)
is_open = lambda: near(px(X + 128, Y + 3), SHEET, 3)
def lists():
    begin(); menu(); ok("the list opens", is_open(), px(X + 128, Y + 3)); move(X + 100, row(7), .9); v.shot("m-openwith"); sub = lambda n: near(px(X + 256 + 8 + 170, row(n) + 4), (35, 35, 35), 9); ok("a second one beside it", sub(7), px(X + 434, row(7)))
    move(X + 100, row(9)); v.shot("m-setas"); move(X + 300, row(9)); ok("it stays while the mouse goes there", sub(9)); move(X + 100, row(8)); ok("and goes with its entry", not sub(9)); click(X - 100, Y + 100); ok("a click beside it closes all", not is_open())
    menu(); click(X + 100, row(10), .5); v.move(300, 300, .3); b = Where(v, film=False); ok("the strip goes", near(px(b.x + 300, b.row + 20), SHEET, 3) and not near(px(b.x + 300, b.y - 40), SHEET, 3)); v.key(0x46, .3)
    menu(); v.key(0x28); v.key(0x28); v.key(0x0D, .3); ok("arrows and Enter: the path is copied", not is_open()); ok("only the list goes with Esc", (menu(), v.key(ESC), u.IsWindow(v.h) and not is_open())[2])
    menu(); click(X + 100, row(12), .5); ok("Delete", until(lambda: not os.path.exists(d + "/a0.jpg") and "(1/2)" in v.title(), 5), v.title()); v.shot("m-deleted")
    menu(w.w - 20, w.h - 20); i = v.grab(); v.shot("m-corner"); ok("in the corner it stays inside", near(i.getpixel((int((w.w - 150) * k), int((w.h - 24) * k))), SHEET, 16)); v.key(ESC); v.close(); shutil.rmtree(d); return bad
def resize():
    begin(); menu(); click(X + 100, row(6)); v.shot("m-resize"); [v.key(ord(c), .05) for c in "450"]; time.sleep(.2); v.shot("m-resize2"); u.PostMessageW(v.h, 0x8000 + 20, 0, 0); f = d + "/a0 resized.jpg"; until(lambda: os.path.exists(f) and v.title().startswith("a0 res"), 4)
    ok("resized, the height followed", os.path.exists(f) and Image.open(f).size == (450, 300), os.listdir(d)); menu(); click(X + 100, row(6)); bx, by = (w.w - 360) / 2, (w.h - 232) / 2; ok("the question is there", near(px(bx + 180, by + 8), SHEET, 3)); click(bx + 20 + 82 + 37, by + 140); click(bx + 160, by + 196); ok("Cancel", not near(px(bx + 180, by + 8), SHEET, 3) and v.title().startswith("a0 resized"), v.title()); v.close(); shutil.rmtree(d); return bad
def default():
    begin(); u.PostMessageW(v.h, 0x8000 + 22, 0, 0); card = lambda: near(px(w.w - 176, 72), SHEET, 3); ok("the card comes", until(card, 5)); time.sleep(.3); v.shot("m-default"); v.key(N, .4); ok("and holds nobody up", v.title().startswith("a1.jpg") and card()); click(w.w - 336 + 180, 64 + 248); ok("Not now", not card()); v.close()
    v2 = V(""); time.sleep(.6); v2.shot("m-empty"); i = v2.grab(); ok("the empty window has its button", sum(1 for c in i.resize((158, 99)).get_flattened_data() if near(c, ORANGE, 12)) > 40); v2.close(); shutil.rmtree(d); return bad
together(lists=lists, resize=resize, default=default)
