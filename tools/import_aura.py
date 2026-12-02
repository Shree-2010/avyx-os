#!/usr/bin/env python3
"""Import the AVYX Aura icon pack into the AVYX OS source tree.

  tools/import_aura.py <dir containing AVYX-Aura/scalable> [--check]

What it does (developer tool, needs rsvg-convert; nothing here runs on the target):
  1. validates every SVG (well-formed XML, no scripts / external references / embedded rasters)
  2. leaves out the icons listed in EXCLUDE (too close to another vendor's artwork, see NOTICE-AURA.txt)
  3. adds the original AVYX icons the pack does not have (ORIGINAL), drawn in the pack's own tile style
  4. writes the freedesktop theme to meta-avyx/recipes-avyx/avyx-icon-theme/files/AVYX-Aura/
     (scalable SVGs + 64/128/256 px PNGs, so the theme also works where no SVG loader is installed)
  5. renders the shell's own icon names (SHELL_MAP) to src/data/share/avyx/icons/*.png
"""
import glob
import os
import re
import shutil
import subprocess
import sys
import xml.etree.ElementTree as ET

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
THEME_DIR = os.path.join(ROOT, "meta-avyx/recipes-avyx/avyx-icon-theme/files/AVYX-Aura")
SHELL_ICONS = os.path.join(ROOT, "src/data/share/avyx/icons")
CATS = ["apps", "places", "status", "devices", "actions"]
PNG_SIZES = [64, 128, 256]

EXCLUDE = {"avyx-finder", "avyx-photos"}

# shell icon name -> (category, name inside the theme)
SHELL_MAP = {
    "avyx-browser": ("apps", "avyx-browser"), "avyx-calculator": ("apps", "avyx-calculator"),
    "avyx-editor": ("apps", "avyx-notes"), "avyx-files": ("apps", "avyx-files"),
    "avyx-imageviewer": ("apps", "avyx-gallery"), "avyx-photos": ("apps", "avyx-gallery"),
    "avyx-launcher": ("apps", "avyx-launcher"), "avyx-music": ("apps", "avyx-music"),
    "avyx-screenshot": ("apps", "avyx-screenshot"), "avyx-settings": ("apps", "avyx-settings"),
    "avyx-store": ("apps", "avyx-store"), "avyx-terminal": ("apps", "avyx-terminal"), "avyx-video": ("apps", "avyx-video"),
    "folder-home": ("places", "user-home"), "folder-downloads": ("places", "folder-download"),
    "folder-music": ("places", "folder-music"), "folder-documents": ("places", "folder-blue"),
    "folder-pictures": ("places", "folder-purple"), "folder-videos": ("places", "folder-orange"),
    "folder": ("places", "folder"), "trash": ("places", "trash"), "this-pc": ("devices", "computer"),
}

TILE = """<svg xmlns="http://www.w3.org/2000/svg" width="128" height="128" viewBox="0 0 100 100">
<defs>
 <linearGradient id="bg" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="%(c1)s"/><stop offset="1" stop-color="%(c2)s"/></linearGradient>
 <linearGradient id="shine" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#ffffff" stop-opacity=".52"/><stop offset=".48" stop-color="#ffffff" stop-opacity=".08"/><stop offset="1" stop-color="#000000" stop-opacity=".13"/></linearGradient>
 <filter id="shadow" x="-30%%" y="-30%%" width="160%%" height="170%%"><feGaussianBlur in="SourceAlpha" stdDeviation="3"/><feOffset dy="3"/><feComponentTransfer><feFuncA type="linear" slope=".32"/></feComponentTransfer><feMerge><feMergeNode/><feMergeNode in="SourceGraphic"/></feMerge></filter>
 <clipPath id="clip"><rect x="5" y="5" width="90" height="90" rx="23"/></clipPath>
</defs>
<g filter="url(#shadow)">
 <rect x="5" y="5" width="90" height="90" rx="23" fill="url(#bg)"/>
 <g clip-path="url(#clip)"><path d="M5 5h90v40Q52 58 5 37z" fill="url(#shine)"/></g>
 <rect x="6.5" y="6.5" width="87" height="87" rx="21.5" fill="none" stroke="#ffffff" stroke-opacity=".48" stroke-width="2"/>
 <g>%(glyph)s</g>
</g>
</svg>
"""

# Original AVYX icons that the pack does not contain, in the pack's tile style.
ORIGINAL = {
    # screen capture: viewfinder corners around a frame with a shutter dot
    ("apps", "avyx-screenshot"): dict(c1="#8b7bff", c2="#4a2fd0", glyph=(
        '<path d="M24 38V27a3 3 0 0 1 3-3h11M62 24h11a3 3 0 0 1 3 3v11M76 62v11a3 3 0 0 1-3 3H62M38 76H27a3 3 0 0 1-3-3V62" '
        'fill="none" stroke="#ffffff" stroke-width="6" stroke-linecap="round" stroke-linejoin="round"/>'
        '<rect x="35" y="37" width="30" height="26" rx="4" fill="#e9e4ff"/><circle cx="50" cy="50" r="6" fill="#4a2fd0"/>'
        '<circle cx="58" cy="43" r="2" fill="#ffb72f"/>')),
}

BAD = re.compile(r"<script|onload=|onclick=|<image|foreignObject|<!ENTITY|<!DOCTYPE|href=\"(?:https?|file|data):|<use\b|@import|url\(\s*https?:", re.I)


def validate(path):
    text = open(path, encoding="utf-8").read()
    if BAD.search(text):
        raise ValueError("unsafe construct in " + path)
    root = ET.fromstring(text)
    if not root.tag.endswith("svg"):
        raise ValueError("not an SVG: " + path)
    return text


def render(svg, png, size):
    subprocess.run(["rsvg-convert", "-w", str(size), "-h", str(size), svg, "-o", png], check=True)


def main():
    if len(sys.argv) < 2:
        print(__doc__)
        return 2
    src = os.path.join(sys.argv[1], "scalable")
    check_only = "--check" in sys.argv
    found = {}
    for cat in CATS:
        for p in sorted(glob.glob(os.path.join(src, cat, "*.svg"))):
            name = os.path.basename(p)[:-4]
            validate(p)
            if name in EXCLUDE:
                continue
            found[(cat, name)] = p
    print("valid icons kept: %d (excluded: %s)" % (len(found), ", ".join(sorted(EXCLUDE))))
    if check_only:
        return 0

    if os.path.isdir(THEME_DIR):
        shutil.rmtree(THEME_DIR)                      # generated output only; sources are in the pack and in git
    for (cat, name), p in found.items():
        os.makedirs(os.path.join(THEME_DIR, "scalable", cat), exist_ok=True)
        shutil.copy(p, os.path.join(THEME_DIR, "scalable", cat, name + ".svg"))
    for (cat, name), spec in ORIGINAL.items():
        os.makedirs(os.path.join(THEME_DIR, "scalable", cat), exist_ok=True)
        out = os.path.join(THEME_DIR, "scalable", cat, name + ".svg")
        with open(out, "w") as f:
            f.write(TILE % spec)
        validate(out)
    count = 0
    for svg in sorted(glob.glob(os.path.join(THEME_DIR, "scalable", "*", "*.svg"))):
        cat, name = os.path.basename(os.path.dirname(svg)), os.path.basename(svg)[:-4]
        for s in PNG_SIZES:
            d = os.path.join(THEME_DIR, "%dx%d" % (s, s), cat)
            os.makedirs(d, exist_ok=True)
            render(svg, os.path.join(d, name + ".png"), s)
            count += 1
    dirs = ["scalable/" + c for c in CATS] + ["%dx%d/%s" % (s, s, c) for s in PNG_SIZES for c in CATS]
    ctx = {"apps": "Applications", "places": "Places", "status": "Status", "devices": "Devices", "actions": "Actions"}
    idx = ["[Icon Theme]", "Name=AVYX Aura", "Comment=AVYX OS icon theme", "Inherits=hicolor,Adwaita",
           "Directories=" + ",".join(dirs), ""]
    for d in dirs:
        c = d.split("/")[1]
        if d.startswith("scalable"):
            idx += ["[%s]" % d, "Size=128", "Type=Scalable", "MinSize=16", "MaxSize=512", "Context=" + ctx[c], ""]
        else:
            s = int(d.split("x")[0])
            idx += ["[%s]" % d, "Size=%d" % s, "Type=Fixed", "Context=" + ctx[c], ""]
    with open(os.path.join(THEME_DIR, "index.theme"), "w") as f:
        f.write("\n".join(idx))
    print("theme written: %d SVG + %d PNG" % (len(glob.glob(os.path.join(THEME_DIR, "scalable", "*", "*.svg"))), count))

    for shell_name, (cat, name) in SHELL_MAP.items():
        svg = os.path.join(THEME_DIR, "scalable", cat, name + ".svg")
        if not os.path.exists(svg):
            print("MISSING for the shell:", shell_name, "->", cat, name)
            return 1
        render(svg, os.path.join(SHELL_ICONS, shell_name + ".png"), 256)
    print("shell icons rendered: %d" % len(SHELL_MAP))
    return 0


if __name__ == "__main__":
    sys.exit(main())
