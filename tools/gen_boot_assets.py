#!/usr/bin/env python3
"""Derive the boot-menu branding (BIOS syslinux + UEFI GRUB) from the supplied AVYX boot-logo artwork.

Input : branding/avyx-boot-logo-original.png  (1672x941, logo + flare on pure black)
        Inter (SIL OFL) from /usr/share/fonts/opentype/inter, rendered into GRUB's own bitmap font format
Output: meta-avyx/recipes-core/images/files/boot/
          syslinux-splash.png   640x480 background of the BIOS (syslinux/vesamenu) boot menu
          avyx-bg.png           background of the UEFI (GRUB gfxmenu) boot menu
          avyx-regular.pf2      GRUB bitmap fonts (Inter Regular / SemiBold)
          avyx-semibold.pf2
          avyx-sel_c.png        highlight bar of the selected GRUB entry

The files are committed, this script only has to be re-run when the artwork changes.
"""
import struct
import sys
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw, ImageFont

root = Path(__file__).resolve().parent.parent
out = root / "meta-avyx/recipes-core/images/files/boot"
out.mkdir(parents=True, exist_ok=True)

src = Image.open(root / "branding/avyx-boot-logo-original.png").convert("RGB")
a = np.asarray(src).astype(np.int32)
a[a < 4] = 0                                   # pure black around the logo, so every background blends seamlessly
clean = Image.fromarray(a.astype(np.uint8))

# ---- UEFI: full artwork (GRUB scales it to the screen with letter-boxing, see the theme)
clean.save(out / "avyx-bg.png", optimize=True)

# ---- BIOS: 640x480 (the default vesamenu mode every VESA BIOS supports); logo in the upper half, menu below it
crop = clean.crop((130, 320, 1542, 640))        # logo + flare + slogan, 1412x320
w = 560
crop = crop.resize((w, round(crop.height * w / crop.width)), Image.LANCZOS)
canvas = Image.new("RGB", (640, 480), (0, 0, 0))
canvas.paste(crop, ((640 - w) // 2, 70))
canvas.save(out / "syslinux-splash.png", optimize=True)
print("splash", canvas.size, "logo block", crop.size)

# ---- selected-entry bar: translucent silver
Image.new("RGBA", (8, 8), (235, 235, 240, 46)).save(out / "avyx-sel_c.png")


# ---- GRUB PF2 bitmap font -------------------------------------------------------------------------------------
def make_pf2(ttf, px, name, family, weight, path):
    font = ImageFont.truetype(str(ttf), px, layout_engine=ImageFont.Layout.BASIC)
    ascent, descent = font.getmetrics()
    glyphs = []            # (codepoint, width, height, xoff, yoff, dev_w, bitmap_bytes)
    max_w = 0
    for cp in list(range(0x20, 0x7F)) + [0xA0, 0xB7, 0x2022, 0x2026, 0x2190, 0x2191, 0x2192, 0x2193]:
        ch = chr(cp)
        adv = int(round(font.getlength(ch)))
        l, t, r, b = font.getbbox(ch, anchor="ls")
        w, h = r - l, b - t
        if w <= 0 or h <= 0 or ch == " ":
            glyphs.append((cp, 0, 0, 0, 0, adv, b""))
            max_w = max(max_w, adv)
            continue
        img = Image.new("L", (w, h), 0)
        d = ImageDraw.Draw(img)
        d.fontmode = "L"
        d.text((-l, -t), ch, font=font, fill=255, anchor="ls")
        px_ = np.asarray(img) >= 110
        bits = px_.flatten()
        pad = (-len(bits)) % 8
        packed = np.packbits(np.concatenate([bits, np.zeros(pad, bool)]).astype(np.uint8))
        glyphs.append((cp, w, h, l, -b, adv, packed.tobytes()))
        max_w = max(max_w, w + max(l, 0), adv)

    def section(tag, data):
        return tag.encode() + struct.pack(">I", len(data)) + data

    def string(s):
        return s.encode() + b"\0"

    head = b"FILE" + struct.pack(">I", 4) + b"PFF2"
    body = b""
    body += section("NAME", string(name))
    body += section("FAMI", string(family))
    body += section("WEIG", string(weight))
    body += section("SLAN", string("normal"))
    body += section("PTSZ", struct.pack(">H", px))
    body += section("MAXW", struct.pack(">H", max_w))
    body += section("MAXH", struct.pack(">H", ascent + descent))
    body += section("ASCE", struct.pack(">H", ascent))
    body += section("DESC", struct.pack(">H", descent))
    chix_len = 9 * len(glyphs)
    data_start = len(head) + len(body) + 8 + chix_len + 8          # after CHIX section and the DATA header
    chix = b""
    blobs = b""
    off = data_start
    for cp, w, h, xo, yo, dw, bm in glyphs:
        chix += struct.pack(">IBI", cp, 0, off)
        blob = struct.pack(">HHhhh", w, h, xo, yo, dw) + bm
        blobs += blob
        off += len(blob)
    body += section("CHIX", chix)
    body += b"DATA" + struct.pack(">I", 0xFFFFFFFF)
    Path(path).write_bytes(head + body + blobs)
    print("font", name, px, "px:", len(glyphs), "glyphs,", len(head + body + blobs), "bytes")


inter = Path("/usr/share/fonts/opentype/inter")
if not (inter / "Inter-Regular.otf").exists():
    sys.exit("Inter fonts are needed to build the GRUB fonts")
make_pf2(inter / "Inter-Regular.otf", 24, "Inter Regular 24", "Inter", "normal", out / "avyx-regular.pf2")
make_pf2(inter / "Inter-SemiBold.otf", 24, "Inter SemiBold 24", "Inter", "bold", out / "avyx-semibold.pf2")
