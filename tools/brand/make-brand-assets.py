#!/usr/bin/env python3
"""Makes the AVYX logo pictures for the desktop top bars from the owner's artwork (avyx-logo-source.jpg and data/share/avyx/branding/avyx-wordmark.png).
Writes (next to this file): avyx-wordmark-white.svg, avyx-wordmark-dark.svg (GNOME Shell top bar, about 53x8 px, an embedded
transparent PNG at 3x) and ../../config/includes.chroot_after_packages/usr/share/icons/hicolor/scalable/apps/avyx-logo.svg
(the first letter of the wordmark on a dark tile, for panels that need a square icon). Needs Pillow; used by hand, the
results are committed."""
import base64, io, os
from PIL import Image
here = os.path.dirname(os.path.abspath(__file__))
src = Image.open(os.path.join(here, "avyx-logo-source.jpg")).convert("L")
W, H = src.size
# the wordmark is the bright shape above the horizontal glow line and the tagline
y0 = H // 3
box = src.crop((0, y0, W, 468))   # the wordmark ends at row 467; the glow line starts at 474
px = box.load()
xs, ys = [], []
for y in range(box.height):
    for x in range(box.width):
        if px[x, y] > 70:
            xs.append(x); ys.append(y)
x1, x2, y1, y2 = min(xs), max(xs), min(ys), max(ys)
word = box.crop((x1, y1, x2 + 1, y2 + 1))
print("wordmark box", x1, y0 + y1, x2, y0 + y2, "size", word.size)

# the top-bar wordmark is the AVYX wordmark of the desktop itself (data/share/avyx/branding/avyx-wordmark.png, the owner's logo with
# its metallic shading), embedded in an SVG for the GNOME Shell theme; the dark one is for a panel with dark text
brand = Image.open(os.path.join(here, "..", "..", "data", "share", "avyx", "branding", "avyx-wordmark.png")).convert("RGBA")

def svg(dark, name, target_h=8):
    w3 = round(brand.width * target_h * 3 / brand.height)
    im = brand.resize((w3, target_h * 3), Image.LANCZOS)
    # flat colour from the artwork's shape, a little bolder so that it stays readable at 8 px
    a = im.getchannel("A").point(lambda v: min(255, int(v * 1.5)))
    im = Image.new("RGBA", im.size, (34, 36, 44, 0) if dark else (255, 255, 255, 0)); im.putalpha(a)
    b = io.BytesIO(); im.save(b, "PNG", optimize=True)
    data = base64.b64encode(b.getvalue()).decode()
    tw = round(w3 / 3)
    s = (f'<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="{tw}" height="{target_h}" '
         f'viewBox="0 0 {tw} {target_h}"><image width="{tw}" height="{target_h}" preserveAspectRatio="xMidYMid meet" '
         f'xlink:href="data:image/png;base64,{data}"/></svg>\n')
    open(os.path.join(here, name), "w").write(s)
    print(name, tw, "x", target_h, len(s), "bytes")
    return tw
# PNG versions for the other desktops (KDE plasmoid, Xfce top bar), next to the branding files that go to /usr/share/avyx/branding
bdir = os.path.join(here, "..", "..", "data", "share", "avyx", "branding")
for tint, nm in (((255, 255, 255), "avyx-wordmark-white.png"), ((34, 36, 44), "avyx-wordmark-dark.png")):
    al = brand.getchannel("A").point(lambda v: min(255, int(v * 1.5)))
    t = Image.new("RGBA", brand.size, tint + (0,)); t.putalpha(al); t.save(os.path.join(bdir, nm), optimize=True)
    if nm.endswith("white.png"):
        t.resize((53, 8), Image.LANCZOS).save(os.path.join(bdir, "avyx-wordmark-bar.png"), optimize=True)
tw = svg(False, "avyx-wordmark-white.svg")
svg(True, "avyx-wordmark-dark.svg")
open(os.path.join(here, "wordmark-width.txt"), "w").write(f"{tw}\n")
open(os.path.join(here, "wordmark-height.txt"), "w").write("8\n")

# first letter: the right leg of the A and the left stroke of the V overlap in x, so the letters are separated along the
# diagonal gap between them (measured in the artwork: x = 633 at row 380 and x = 707 at row 460)
from PIL import ImageDraw
ox, oy = x1, y0 + y1
def gap_x(row): return 633 + (row - 380) * (707 - 633) / 80.0
mask = Image.new("L", word.size, 0)
ImageDraw.Draw(mask).polygon([(0, 0), (gap_x(oy) - ox, 0), (gap_x(oy + word.height) - ox, word.height), (0, word.height)], fill=255)
first = Image.composite(word, Image.new("L", word.size, 0), mask)
first = first.crop((0, 0, int(gap_x(oy + word.height) - ox) + 1, word.height))
print("first letter", first.size)
size = 256
pad = 52
inner = size - 2 * pad
fw = inner
fh = round(first.height * inner / first.width)
if fh > inner:
    fh = inner; fw = round(first.width * inner / first.height)
fi = first.resize((fw * 1, fh * 1), Image.LANCZOS)
a = fi.point(lambda v: max(0, min(255, int((v - 12) * 255 / 150))))
m = Image.new("RGBA", fi.size, (238, 240, 247, 0)); m.putalpha(a)
tile = Image.new("RGBA", (size, size), (0, 0, 0, 0))
tile.alpha_composite(m, ((size - fw) // 2, (size - fh) // 2))
b = io.BytesIO(); tile.save(b, "PNG", optimize=True)
d = base64.b64encode(b.getvalue()).decode()
icon = ('<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="64" height="64" viewBox="0 0 256 256">'
        '<defs><linearGradient id="g" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="#1b2030"/><stop offset="1" stop-color="#05060a"/></linearGradient></defs>'
        '<rect width="256" height="256" rx="58" fill="url(#g)"/>'
        f'<image width="256" height="256" xlink:href="data:image/png;base64,{d}"/></svg>\n')
out = os.path.join(here, "..", "..", "config", "includes.chroot_after_packages", "usr", "share", "icons", "hicolor", "scalable", "apps", "avyx-logo.svg")
open(out, "w").write(icon)
print("avyx-logo.svg", len(icon), "bytes")
