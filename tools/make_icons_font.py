"""The few Phosphor icons the bars use, out of the whole font: python make_icons_font.py <Phosphor.ttf from @phosphor-icons/web>"""
import re, sys
from fontTools import subset
used = sorted({int(x, 16) for x in re.findall(r"\\u\{([0-9A-Fa-f]{4})\}", open("src/bars.rs", encoding="utf8").read())})
o = subset.Options(); o.layout_features = []; o.hinting = False; o.name_IDs = [1, 2, 4, 6]; o.notdef_outline = True
f = subset.load_font(sys.argv[1], o); s = subset.Subsetter(o); s.populate(unicodes=used); s.subset(f)
subset.save_font(f, "assets/fonts/phosphor-subset.ttf", o); print(len(used), "icons", [hex(u) for u in used if u not in f.getBestCmap()])
