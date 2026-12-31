"""One picture of several: python sheet.py <folder> <names...>"""
from PIL import Image; import sys
d, f = sys.argv[1], sys.argv[2:]; s = Image.new("RGB", (1290, 405 * ((len(f) + 1) // 2)), "white")
for i, n in enumerate(f): s.paste(Image.open(f"{d}/{n}.png"), ((i % 2) * 645, (i // 2) * 405))
s.save(d + "/sheet.png")
