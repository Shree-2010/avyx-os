#!/usr/bin/env python3
"""Where the red close button of the first window with red, yellow and green buttons on one line is in a screenshot.
usage: dotpos.py IMAGE   -> prints "X Y" (centre, in pixels) or "none". Used by the lab to put the pointer on the button."""
import sys
import numpy as np
from PIL import Image


def mask(im, col, tol):
    return (np.abs(im[..., 0] - col[0]) <= tol) & (np.abs(im[..., 1] - col[1]) <= tol) & (np.abs(im[..., 2] - col[2]) <= tol)


def clusters(m, lo=30, hi=400):
    ys, xs = np.nonzero(m)
    pts = set(zip(ys.tolist(), xs.tolist()))
    out = []
    while pts:
        p = pts.pop()
        stack, comp = [p], [p]
        while stack:
            y, x = stack.pop()
            for dy in (-1, 0, 1):
                for dx in (-1, 0, 1):
                    q = (y + dy, x + dx)
                    if q in pts:
                        pts.remove(q)
                        stack.append(q)
                        comp.append(q)
        if lo <= len(comp) <= hi:
            yy = [c[0] for c in comp]
            xx = [c[1] for c in comp]
            out.append((min(xx), max(xx), min(yy), max(yy)))
    return out


def find(path):
    im = np.array(Image.open(path).convert("RGB")).astype(int)
    sub = im[30:610]
    reds, yels = clusters(mask(sub, (255, 95, 87), 42)), clusters(mask(sub, (254, 188, 46), 42))
    for r in sorted(reds, key=lambda b: (b[2], b[0])):
        cy = (r[2] + r[3]) / 2.0
        rx = (r[0] + r[1]) / 2.0
        for y in yels:
            if abs((y[2] + y[3]) / 2.0 - cy) <= 3 and 12 <= (y[0] + y[1]) / 2.0 - rx <= 34:
                return int(round(rx)), int(round(cy + 30))
    return None


if __name__ == "__main__":
    r = find(sys.argv[1])
    print("none" if r is None else "%d %d" % r)
