#!/usr/bin/env python3
"""Derive boot/login branding images from the supplied AVYX boot-logo artwork.

Input : branding/avyx-boot-logo-original.png  (1672x941, logo + flare on pure black)
Output: meta-avyx/recipes-avyx/avyx-plymouth-theme/files/{logo.png,bar-track.png,bar-fill.png,bar-glow.png}
        meta-avyx/recipes-avyx/avyx-branding/files/avyx-logo.png (same crop, for the lock/login screens)
"""
import sys
from pathlib import Path
import numpy as np
from PIL import Image

root = Path(__file__).resolve().parent.parent
src = Image.open(root / "branding/avyx-boot-logo-original.png").convert("RGB")
a = np.asarray(src).astype(np.int32)
a[a < 4] = 0                       # clean up near-black noise so the crop blends with a pure-black screen
crop = Image.fromarray(a.astype(np.uint8)).crop((130, 320, 1542, 640))   # 1412x320, logo + flare + slogan

pl = root / "meta-avyx/recipes-avyx/avyx-plymouth-theme/files"
br = root / "meta-avyx/recipes-avyx/avyx-branding/files"
pl.mkdir(parents=True, exist_ok=True)
br.mkdir(parents=True, exist_ok=True)
crop.save(pl / "logo.png", optimize=True)
crop.save(br / "avyx-logo.png", optimize=True)

# progress bar parts: 1-px-wide images that the Plymouth script scales
def solid(path, rgba, size=(4, 4)):
    Image.new("RGBA", size, rgba).save(path)

solid(pl / "bar-track.png", (255, 255, 255, 38))
# fill: orange -> warm white gradient 256x4
g = np.zeros((4, 256, 4), np.uint8)
for x in range(256):
    t = x / 255
    g[:, x] = (255, int(150 + 80 * t), int(40 + 150 * t), 255)
Image.fromarray(g, "RGBA").save(pl / "bar-fill.png")
# shimmer glow: soft horizontal highlight 96x4
s = np.zeros((4, 96, 4), np.uint8)
for x in range(96):
    v = max(0.0, 1 - abs(x - 48) / 48.0) ** 1.6
    s[:, x] = (255, 235, 200, int(220 * v))
Image.fromarray(s, "RGBA").save(pl / "bar-glow.png")
print("ok", crop.size)

# top-bar wordmark: only the AVYX letters (no flare, no slogan), on a transparent background.
# alpha comes from the brightness of the artwork, colour is the un-premultiplied silver, so it sits on any dark bar.
letters = np.asarray(Image.open(root / "branding/avyx-boot-logo-original.png").convert("RGB").crop((498, 388, 1172, 489))).astype(np.float32)
mx = letters.max(axis=2)
alpha = np.clip((mx - 6.0) / (255.0 - 6.0), 0.0, 1.0)
rgb = np.clip(letters * (255.0 / np.maximum(mx, 1.0))[..., None], 0, 255)
wm = Image.fromarray(np.dstack([rgb, alpha * 255.0]).astype(np.uint8), "RGBA")
wm = wm.resize((420, round(420 * wm.height / wm.width)), Image.LANCZOS)
icons = root / "src/data/share/avyx/icons"
wm.save(icons / "avyx-wordmark.png", optimize=True)
print("wordmark", wm.size)
