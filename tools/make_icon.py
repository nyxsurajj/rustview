"""assets/icon/app.ico, as in app.svg: this photo and the next one share a corner. Edges are on whole pixels at every size."""
from PIL import Image, ImageChops, ImageDraw
import io, struct
RUST, WHITE = (217, 74, 27, 255), (255, 255, 255, 255)
def icon(n):
    k = 16; side = round(n * .68); at = n - side; r = max(1, round(n * .12)) * k
    def photo(o): m = Image.new("L", (n * k, n * k)); ImageDraw.Draw(m).rounded_rectangle((o * k, o * k, (o + side) * k - 1, (o + side) * k - 1), radius=r, fill=255); return m
    a, b = photo(0), photo(at); i = Image.new("RGBA", (n * k, n * k), RUST[:3] + (0,))
    i.paste(RUST, mask=ImageChops.lighter(a, b)); i.paste(WHITE, mask=ImageChops.darker(a, b))
    return i.resize((n, n), Image.BOX)
sizes = (16, 20, 24, 32, 40, 48, 64, 128, 256); data = []
for n in sizes: b = io.BytesIO(); icon(n).save(b, "PNG"); data.append(b.getvalue())
at = 6 + 16 * len(sizes); out = struct.pack("<HHH", 0, 1, len(sizes))
for n, b in zip(sizes, data): out += struct.pack("<BBBBHHII", n % 256, n % 256, 0, 0, 1, 32, len(b), at); at += len(b)
open("assets/icon/app.ico", "wb").write(out + b"".join(data))
sheet = Image.new("RGB", (760, 300), "#f3f3f3"); sheet.paste("#1c1c1c", (0, 150, 760, 300))
for y in (0, 150):
    x = 15
    for n in (16, 24, 32, 48, 128): j = icon(n); sheet.paste(j, (x, y + 75 - n // 2), j); x += n + 20
    j = icon(16).resize((128, 128), 0); sheet.paste(j, (x + 20, y + 11), j)
import sys; sheet.save(sys.argv[1])
