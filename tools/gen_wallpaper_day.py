#!/usr/bin/env python3
"""AVYX 'Daylight' wallpaper: soft layered ribbons of colour on a pale sky, drawn entirely from code.

No photograph and no third-party artwork. usage: gen_wallpaper_day.py OUT.jpg [WIDTH HEIGHT]
"""
import sys
import numpy as np
from PIL import Image, ImageFilter

W = int(sys.argv[2]) if len(sys.argv) > 2 else 1920
H = int(sys.argv[3]) if len(sys.argv) > 3 else int(W * 9 / 16)
OUT = sys.argv[1] if len(sys.argv) > 1 else "daylight.jpg"
rng = np.random.default_rng(2701)

yy, xx = np.mgrid[0:H, 0:W].astype(np.float32)
fx, fy = xx / W, yy / H


def smooth(a, lo, hi):
    t = np.clip((a - lo) / (hi - lo), 0, 1)
    return t * t * (3 - 2 * t)


def mix(a, b, t):
    return a * (1 - t[..., None]) + b * t[..., None]


# pale sky: light blue at the top left, nearly white in the middle, a warm tint at the bottom right
d = np.clip(fx * 0.55 + fy * 0.75, 0, 1.4)
sky = np.zeros((H, W, 3), np.float32)
sky[:] = (158, 204, 250)
sky = mix(sky, np.full((H, W, 3), (244, 247, 255), np.float32), smooth(d, 0.15, 0.75))
sky = mix(sky, np.full((H, W, 3), (255, 226, 208), np.float32), smooth(d, 0.80, 1.35))
img = sky

# ribbons: (centre line, amplitude, wavelength, phase, thickness, colour A, colour B, opacity)
ribbons = [
    (0.78, 0.10, 1.10, 0.3, 0.30, (70, 130, 245), (120, 110, 238), 0.92),
    (0.70, 0.09, 1.35, 1.4, 0.22, (130, 190, 255), (80, 150, 250), 0.80),
    (0.86, 0.07, 0.95, 2.6, 0.26, (255, 150, 190), (255, 190, 130), 0.80),
    (0.62, 0.06, 1.60, 4.0, 0.14, (176, 140, 255), (110, 170, 255), 0.62),
    (0.95, 0.05, 1.20, 0.9, 0.20, (90, 120, 235), (140, 100, 230), 0.90),
]
for (c, amp, wl, ph, th, ca, cb, op) in ribbons:
    curve = c + amp * np.sin(fx * 2 * np.pi / wl + ph) + 0.35 * amp * np.sin(fx * 2 * np.pi / (wl * 0.43) + ph * 1.7)
    dist = (fy - curve) / th
    body = smooth(1.0 - np.abs(dist), 0.0, 0.55)
    # light runs along the ribbon: a gradient across its width and along its length
    t = np.clip(0.5 + 0.5 * dist + 0.35 * np.sin(fx * 5.0 + ph), 0, 1)
    col = mix(np.full((H, W, 3), ca, np.float32), np.full((H, W, 3), cb, np.float32), t)
    edge = smooth(1.0 - np.abs(dist), 0.0, 0.12)[..., None] * 18.0
    img = mix(img, col + edge, body * op)

# a soft glow in the upper right, like morning light
glow = np.exp(-(((xx - 0.82 * W) / (0.35 * W)) ** 2 + ((yy - 0.12 * H) / (0.35 * H)) ** 2))
img = img + glow[..., None] * np.array([40, 30, 10], np.float32)
img = np.clip(img + rng.normal(0, 1.2, img.shape).astype(np.float32), 0, 255).astype(np.uint8)
Image.fromarray(img).filter(ImageFilter.GaussianBlur(0.6)).save(OUT, quality=88, optimize=True)
print("wrote", OUT, W, H)
