"""Numbers for the glass lab screenshots. Output is plain text; PASS/FAIL lines are what the claims rest on."""
import os
import sys

from PIL import Image, ImageChops, ImageFilter, ImageStat

out = sys.argv[1]
W, H = 1280, 720                      # headless output default; the layer surface is centred
GW, GH = 560, 240
GX, GY = (W - GW) // 2, (H - GH) // 2
PILL = (GX + GW // 2 - 90, GY + GH // 2 - 16, GX + GW // 2 + 90, GY + GH // 2 + 16)


def load(n):
    p = os.path.join(out, n + ".png")
    if not os.path.exists(p):
        return None
    im = Image.open(p).convert("RGB")
    return im.resize((W, H)) if im.size != (W, H) else im


def region(im, box_inset=60):
    """Inside of the glass panel without its rim and corners, and without the label pill."""
    b = (GX + box_inset, GY + box_inset, GX + GW - box_inset, GY + GH - box_inset)
    return im.crop(b), b


def detail(im):
    """Mean absolute gradient (edge energy) of the region above the label pill: blur lowers it."""
    c = im.crop((GX + 60, GY + 40, GX + GW - 60, GY + 90)).convert("L")
    dx = ImageChops.difference(c, c.transform(c.size, Image.AFFINE, (1, 0, 1, 0, 1, 0)))
    dy = ImageChops.difference(c, c.transform(c.size, Image.AFFINE, (1, 0, 0, 0, 1, 1)))
    return (ImageStat.Stat(dx).mean[0] + ImageStat.Stat(dy).mean[0]) / 2


def diff(a, b):
    ra, _ = region(a)
    rb, _ = region(b)
    return ImageStat.Stat(ImageChops.difference(ra, rb)).mean


lines, ok_all = [], True


def check(name, cond, detail_txt):
    global ok_all
    ok_all = ok_all and cond
    lines.append("%s  %s  (%s)" % ("PASS" if cond else "FAIL", name, detail_txt))


none, blur, liquid = load("10-none"), load("10-blur"), load("10-liquid")
moved, back = load("11-liquid-after-window-moved"), load("12-liquid-window-back")
backdrop = load("00-backdrop-only")
if None in (none, blur, liquid, backdrop):
    print("FAIL  screenshots missing:", [n for n, v in (("10-none", none), ("10-blur", blur), ("10-liquid", liquid), ("00", backdrop)) if v is None])
    sys.exit(0)

dn, db, dl = detail(none), detail(blur), detail(liquid)
lines.append("edge energy above the label: none=%.2f blur=%.2f liquid=%.2f" % (dn, db, dl))
check("the window behind is visible through the panel with no effect", dn > 3.0, "edge energy %.2f" % dn)
check("blur removes detail of what is behind the panel", db < dn * 0.6, "blur %.2f vs none %.2f" % (db, dn))
check("liquid material also reduces detail (blur under refraction)", dl < dn * 0.9, "liquid %.2f vs none %.2f" % (dl, dn))
bg = ImageStat.Stat(blur.crop((GX + 60, GY + 40, GX + GW - 60, GY + 90))).mean
check("colour of the window behind is still recognisable through the blur (not an opaque fill)", max(bg) - min(bg) > 15, "channel spread %.0f" % (max(bg) - min(bg)))

if moved is not None:
    d = diff(liquid, moved)
    check("moving the window behind the glass changes what is seen through it (live backdrop)", max(d) > 8, "mean change per channel %s" % [round(x, 1) for x in d])
else:
    check("moved-window screenshot exists", False, "missing")
if back is not None and moved is not None:
    d2 = diff(liquid, back)
    check("moving it back restores the view (the effect follows the backdrop both ways)", max(d2) < max(diff(liquid, moved)) * 0.4, "difference after return %s" % [round(x, 1) for x in d2])

pill = liquid.crop(PILL)
ps = ImageStat.Stat(pill).stddev
check("opaque content drawn on the glass stays crisp (label pill)", max(ps) < 12, "stddev %s" % [round(x, 1) for x in ps])
lines.append("OVERALL: " + ("PASS" if ok_all else "FAIL"))
print("\n".join(lines))
