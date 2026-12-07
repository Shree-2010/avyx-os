"""Numbers for the glass lab screenshots (CI only). Plain-text output; the PASS/FAIL lines are what the claims rest on.

For each compositor session the same translucent panel sits over the same busy window, once without an effect (baseline)
and once with it. What is measured:
  * no blur  : detail (edge energy) of the backdrop seen through the interior of the panel stays close to the baseline
  * refraction: the pixels along the rim of the panel differ strongly from the baseline, the interior does not
  * live     : moving the window behind the panel changes what is seen through it, and moving it back restores it
  * crisp    : opaque content drawn on the glass is not touched
"""
import os
import sys

import numpy as np
from PIL import Image

out = sys.argv[1]
lines, ok_all = [], True


def load(name):
    p = os.path.join(out, name + ".png")
    return np.asarray(Image.open(p).convert("RGB")).astype(np.float32) if os.path.exists(p) else None


def lum(a):
    return a @ np.array([0.2126, 0.7152, 0.0722], dtype=np.float32)


def check(name, cond, txt):
    global ok_all
    ok_all = ok_all and cond
    lines.append("%s  %s  (%s)" % ("PASS" if cond else "FAIL", name, txt))


def geometry(img, pw, ph):
    h, w = img.shape[:2]
    return (w - pw) // 2, (h - ph) // 2


def sdf_inside(shape, gx, gy, pw, ph, r):
    """Signed distance (negative inside) to the panel's rounded rectangle for every pixel."""
    h, w = shape[:2]
    ys, xs = np.mgrid[0:h, 0:w].astype(np.float32)
    px, py = xs + 0.5 - (gx + pw / 2.0), ys + 0.5 - (gy + ph / 2.0)
    qx, qy = np.abs(px) - pw / 2.0 + r, np.abs(py) - ph / 2.0 + r
    return np.hypot(np.maximum(qx, 0), np.maximum(qy, 0)) + np.minimum(np.maximum(qx, qy), 0) - r


def detail(a, mask):
    g = lum(a)
    gx = np.abs(np.diff(g, axis=1, append=g[:, -1:]))
    gy = np.abs(np.diff(g, axis=0, append=g[-1:, :]))
    return float(((gx + gy) / 2)[mask].mean())


def mad(a, b, mask):
    return float(np.abs(a - b)[mask].mean())


def pool(a, k=4):
    h, w = a.shape[0] - a.shape[0] % k, a.shape[1] - a.shape[1] % k
    return a[:h, :w].reshape(h // k, k, w // k, k, *a.shape[2:]).mean(axis=(1, 3))


def mad_low(a, b, mask, k=4):
    """Difference of the 4x4 averaged images over the pixels of `mask` (whole 4x4 blocks only)."""
    m = pool(mask.astype(np.float32), k) > 0.99
    d = np.abs(pool(a, k) - pool(b, k)).mean(axis=2)
    return float(d[m].mean()) if m.any() else 0.0


def sheet(name, session, tags, gx, gy, pw, ph):
    """Side by side crops (3x) of the given shots, for looking at."""
    crops = []
    for t in tags:
        a = load("%s-%s" % (session, t))
        if a is None:
            return
        c = Image.fromarray(a[gy - 24:gy + ph + 24, gx - 24:gx + pw + 24].astype(np.uint8))
        crops.append(c)
    w = sum(c.width for c in crops) + 8 * (len(crops) - 1)
    im = Image.new("RGB", (w, crops[0].height), (0, 0, 0))
    x = 0
    for c in crops:
        im.paste(c, (x, 0))
        x += c.width + 8
    im.save(os.path.join(out, name + ".png"))


PW, PH, PR = 560, 240, 44
for session in ("default", "avyx0", "avyx1"):
    if session == "avyx0":
        # informational: with 0 blur passes the compositor skips the material altogether, so the image uses 1 pass
        a0, b0 = load("avyx0-panel-none"), load("avyx0-panel-liquid")
        if a0 is not None and b0 is not None:
            lines.append("== session avyx0 (info only): blur passes 0 -> rim change %.1f (expected ~0: the material is skipped; not used)" % mad_low(a0, b0, np.ones(a0.shape[:2], bool)))
        continue
    none, liq = load(session + "-panel-none"), load(session + "-panel-liquid")
    lines.append("== session %s" % session)
    if none is None or liq is None:
        check("[%s] screenshots exist" % session, False, "panel-none or panel-liquid missing")
        continue
    gx, gy = geometry(none, PW, PH)
    d = sdf_inside(none.shape, gx, gy, PW, PH, PR)
    pill = (slice(gy + PH // 2 - 20, gy + PH // 2 + 20), slice(gx + PW // 2 - 94, gx + PW // 2 + 94))
    interior = d < -60
    interior[pill] = False
    ring = (d < -1) & (d > -12)          # the refracting rim of the glass is about 10 px wide
    ring[pill] = False

    dn, dl = detail(none, interior), detail(liq, interior)
    check("[%s] the window behind is visible through the panel (baseline)" % session, dn > 2.0, "detail %.2f" % dn)
    if session == "default":
        blur = load("default-panel-blur")
        if blur is not None:
            db = detail(blur, interior)
            check("[default] blur mode removes detail (platform check, stock look)", db < dn * 0.6, "blur %.2f vs none %.2f" % (db, dn))
        lines.append("stock liquid: interior detail %.2f vs baseline %.2f" % (dl, dn))
    else:
        check("[%s] no blur: the interior keeps its detail" % session, dl >= dn * 0.85, "liquid %.2f vs none %.2f" % (dl, dn))
        # edge energy cannot tell a 2-pixel softening from the original (the total variation stays), so compare the pixels
        ex = mad(none, liq, interior)
        check("[%s] no blur: the backdrop seen through the interior is pixel-identical to the baseline" % session, ex < 1.5, "mean pixel change %.2f (a blur of 2 px gives about 9)" % ex)
        di = mad_low(none, liq, interior)
        rim = (d < -1) & (d > -6)            # where the lens bends the backdrop the most
        rim[pill] = False
        beyond = (d < -14) & (d > -30)       # just inside the rim: must be untouched
        er, eb = mad(none, liq, rim), mad(none, liq, beyond)
        check("[%s] refraction: the rim bends the backdrop, the area just inside it is untouched" % session,
              er >= 5.0 and eb < 1.0 and di < 1.0, "rim change %.1f (pixels), just inside the rim %.2f, interior %.2f" % (er, eb, di))
        moved, back = load(session + "-panel-liquid-moved"), load(session + "-panel-liquid-back")
        if moved is not None and back is not None:
            dm = mad_low(liq, moved, interior | ring)
            db2 = mad_low(liq, back, interior | ring)
            check("[%s] live: moving the window behind the glass changes what is seen" % session, dm > 6.0, "change %.1f" % dm)
            check("[%s] live: moving it back restores the view" % session, db2 < dm * 0.4, "after return %.1f" % db2)
        else:
            check("[%s] moved-window shots exist" % session, False, "missing")
        ps = mad(none, liq, pill)
        check("[%s] opaque content on the glass stays crisp (same as without the effect)" % session, ps < 6, "pill change %.1f" % ps)
    sheet("compare-" + session, session, ["panel-none", "panel-liquid"] + (["panel-blur"] if session == "default" else []), gx, gy, PW, PH)

for session in ("avyx0", "avyx1"):
    none, liq = load(session + "-dock-none"), load(session + "-dock-liquid")
    if none is None or liq is None:
        continue
    gx, gy = geometry(none, 640, 84)
    d = sdf_inside(none.shape, gx, gy, 640, 84, 28)
    ring = (d < -2) & (d > -22)
    lines.append("[%s] dock-shaped panel: rim change %.1f, interior change %.1f" % (session, mad(none, liq, ring), mad(none, liq, d < -30)))
    sheet("compare-dock-" + session, session, ["dock-none", "dock-liquid"], gx, gy, 640, 84)

lines.append("OVERALL: " + ("PASS" if ok_all else "FAIL"))
print("\n".join(lines))
