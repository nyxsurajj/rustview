"""Formats, broken files, GIF, copy, delete, files that change: python check.py <exe> <out folder>"""
import os, shutil, sys, tempfile, time
sys.argv = sys.argv[:3]
from drive import V, u, N, HOME, END, exe, out
from PIL import Image, ImageDraw, ImageGrab
sys.path.insert(0, os.path.dirname(__file__)); from make_images import camera
d = tempfile.mkdtemp(prefix="rustview-check-")
def arrow(w=1200, h=800, mode="RGB", bg=(40, 90, 160)):
    i = Image.new(mode, (w, h), bg if mode == "RGB" else (0, 0, 0, 0)); g = ImageDraw.Draw(i)
    g.polygon([(w // 2, h // 10), (w * 4 // 5, h // 2), (w // 5, h // 2)], fill="orange"); g.rectangle((w * 2 // 5, h // 2, w * 3 // 5, h * 9 // 10), fill="orange"); g.ellipse((0, 0, h // 6, h // 6), fill="red")
    return i
save = lambda i, n, **k: i.save(os.path.join(d, n), **k)
back = {2: 0, 3: 3, 4: 1, 5: 5, 6: 2, 7: 6, 8: 4}  # how to store the arrow so that the orientation turns it upright
for o in range(1, 9):
    i = arrow(); i = i if o == 1 else i.transpose(Image.Transpose(back[o])); open(f"{d}/o{o}.jpg", "wb").write(camera(i, o))
save(arrow(mode="RGBA"), "p1.png"); save(arrow(), "p2.bmp"); save(arrow(), "p3.tif"); save(arrow(), "p4.webp"); save(arrow().convert("CMYK"), "p5.jpg"); save(arrow().convert("L"), "p6.jpg")
save(arrow(256, 256), "p7.ico"); save(arrow(256, 256, "RGBA"), "p7b.ico"); save(arrow(20000, 300), "p8.png"); save(arrow(), "p9.jpg", progressive=True)
try: save(arrow(), "q1.avif")
except Exception as e: print("no avif writer", e)
f = [Image.new("RGB", (300, 200), c) for c in ("red", "green", "blue")]; f[0].save(f"{d}/q2.gif", save_all=True, append_images=f[1:], duration=120, loop=0)
b = open(f"{d}/o1.jpg", "rb").read(); open(f"{d}/x1-cut.jpg", "wb").write(b[:len(b) // 5]); open(f"{d}/x2-empty.jpg", "wb").write(b""); open(f"{d}/x3-text.png", "wb").write(b"hello")
# colour profiles: this Display P3 orange is (255, 128, 0) in sRGB
import subprocess; subprocess.run([os.path.join(os.path.dirname(exe), "examples", "inspect.exe"), "--p3", d + "/p3.icc"], check=True); icc = open(d + "/p3.icc", "rb").read(); os.remove(d + "/p3.icc")
p3 = Image.new("RGB", (900, 600), (239, 136, 52))
save(p3, "r1.jpg", icc_profile=icc, quality=100); save(p3, "r2.png", icc_profile=icc); save(p3, "r3.tif", icc_profile=icc); save(p3, "r4.jpg", quality=100); save(p3, "r5.webp", icc_profile=icc, quality=100)
v = V(d + "\\o1.jpg"); scale = u.GetDpiForWindow(v.h) / 96; names = sorted(os.listdir(d)); bad = []
for k, name in enumerate(names):
    if k: v.key(N, .22)
    i = v.grab(); s = v.title(); v.shot(name)
    if name[0] in "opq" and " × " not in s: time.sleep(1); v.shot(name); s = v.title(); print("  slow:", s); bad += [] if " × " in s or name == "q1.avif" else [("not opened", name)]
    if not s.startswith(name): bad.append(("title", name, s))
    if name[0] == "r":
        c = i.getpixel((i.width // 2, i.height // 2)); want = (239, 136, 52) if name == "r4.jpg" else (255, 128, 0)
        if max(abs(a - b) for a, b in zip(c, want)) > 8: bad.append(("colour", name, c))
    if name[0] == "o":
        w, h = i.size; t, b = 48 * scale, 40 * scale; h -= t + b; z = min(w / 1200, h / 800, 1); at = lambda x, y: i.getpixel((int((w - 1200 * z) / 2 + x * z), int(t + (h - 800 * z) / 2 + y * z)))
        if not (at(60, 60)[0] > 200 and at(60, 60)[1] < 60 and at(600, 200)[1] > 120 and at(600, 780)[2] > 120): bad.append(("orientation", name))
colours = set(); v.key(HOME, .2)
for _ in range(names.index("q2.gif")): v.key(N, .08)
for _ in range(12): time.sleep(.05); i = v.grab(); colours.add(i.getpixel((i.width // 2, i.height // 2)))
if len(colours) < 3: bad.append(("gif does not move", colours))
# a file replaced on disk is read again when it is come back to
v.key(HOME, .3); save(Image.new("RGB", (640, 480), "lime"), "o2.jpg"); v.key(N, .3)
if "640" not in v.title(): bad.append(("changed file", v.title()))
# a file that is gone gives a message, and the rest goes on
os.remove(d + "/o3.jpg"); v.key(N, .3); v.shot("gone"); v.key(N, .3)
if "1200" not in v.title(): bad.append(("after a missing file", v.title()))
v.close()
one = tempfile.mkdtemp(prefix="rustview-check-"); shutil.copy(d + "/p2.bmp", one + "/rustview-test.bmp"); shutil.copy(d + "/o1.jpg", one)
v = V(one)  # a folder
if not v.title().startswith("o1.jpg  (1/2)"): bad.append(("folder", v.title()))
v.key(N, .3); v.key(0x2E, .3); t = time.time()
while "(1/1)" not in v.title() and time.time() - t < 8: time.sleep(.1)
if os.path.exists(one + "/rustview-test.bmp") or "(1/1)" not in v.title(): bad.append(("delete", v.title()))
v.close()
empty = tempfile.mkdtemp(prefix="rustview-check-"); v = V(empty); v.shot("emptyfolder"); v.close()
for x in (d, one, empty): shutil.rmtree(x)
print("PROBLEMS:" if bad else "all good", *bad, sep="\n")
