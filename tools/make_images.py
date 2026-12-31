"""Makes the benchmark pictures (photo-like detail and a magenta centre the harness looks for): python make_images.py <folder>"""
import io, os, struct, sys
from concurrent.futures import ProcessPoolExecutor
import numpy as np
from PIL import Image, ImageFilter

def photo(w, h, seed):
    r = np.random.default_rng(seed)
    out = np.zeros((h, w, 3), np.float32)
    for size, weight in ((6, 90), (40, 50), (300, 30), (1500, 14)):
        small = Image.fromarray(r.integers(0, 256, (size * h // w + 1, size, 3), np.uint8))
        out += np.asarray(small.resize((w, h), Image.BICUBIC), np.float32) * (weight / 184)
    out += r.integers(-4, 5, (h, w, 1), np.int8)
    a = np.clip(out, 0, 255).astype(np.uint8)
    a[h * 3 // 8:h * 5 // 8, w * 3 // 8:w * 5 // 8] = (255, 0, 255)
    return Image.fromarray(a)

def camera(img, orientation=1):
    """A JPEG as a camera writes it: EXIF, and a Multi-Picture block naming a 1620 px preview."""
    def jpg(i, q):
        b = io.BytesIO(); i.save(b, "JPEG", quality=q); return b.getvalue()
    big = jpg(img, 92)[2:]
    p = img.copy(); p.thumbnail((1620, 1620)); small = jpg(p, 85)
    ent = lambda t, k, c, v: struct.pack("<HHII", t, k, c, v)
    exif = b"Exif\0\0II*\0\x08\0\0\0\x01\0" + ent(0x112, 3, 1, orientation) + b"\0" * 4
    seg = lambda m, b: b"\xff" + bytes([m]) + struct.pack(">H", len(b) + 2) + b
    head = b"\xff\xd8" + seg(0xE1, exif)
    tiff_at, mpf_len = len(head) + 8, 4 + 26 + 32
    second = len(head) + 4 + mpf_len + len(big)
    mpf = b"MPF\0II*\0\x08\0\0\0\x01\0" + ent(0xB002, 7, 32, 26) + b"\0" * 4
    mpf += struct.pack("<IIIHH", 0x030000, second, 0, 0, 0) + struct.pack("<IIIHH", 0x010002, len(small), second - tiff_at, 0, 0)
    assert len(mpf) == mpf_len
    return head + seg(0xE2, mpf) + big + small

def make(job):
    path, kind, w, h, seed = job
    if os.path.exists(path): return
    os.makedirs(os.path.dirname(path), exist_ok=True)
    i = photo(w, h, seed)
    if kind == "camera": open(path, "wb").write(camera(i))
    elif kind == "png": i.save(path, compress_level=3)
    else: i.save(path, "JPEG", quality=92)

if __name__ == "__main__":
    d = sys.argv[1]
    jobs = [(f"{d}/12mp/12mp.jpg", "jpg", 4000, 3000, 1), (f"{d}/50mp/50mp.jpg", "jpg", 8660, 5774, 2),
            (f"{d}/camera/24mp-camera.jpg", "camera", 6000, 4000, 3), (f"{d}/png/12mp.png", "png", 4000, 3000, 4)]
    jobs += [(f"{d}/album/photo{i}.jpg", "jpg", 4000, 3000, 10 + i) for i in range(1, 21)]
    with ProcessPoolExecutor(4) as ex: list(ex.map(make, jobs))
