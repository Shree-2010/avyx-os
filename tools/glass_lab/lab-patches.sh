#!/usr/bin/env bash
# LAB ONLY (never used for the image). The CI machine's virtual DRM device (vgem) has no hardware driver, so Mesa's software
# rasteriser has to allocate its buffers through the primary node, while the compositor insists on a render node.
# Fetches the bundled SceneFX and wlroots and lets them use the primary node. Usage: lab-patches.sh SRC
set -u
SRC="$1"; OUT="${OUT:-/tmp}"
(cd "$SRC" && meson subprojects download scenefx wlroots >/dev/null 2>&1 || true)
U="$SRC/subprojects/scenefx/render/fx_renderer/util.c"
if [ -f "$U" ]; then
    python3 - "$U" <<'PY'
import sys
p = sys.argv[1]
lines = open(p).read().split("\n")
for i, l in enumerate(lines):
    if "is not a DRM render node" in l:
        j = i
        while j > 0 and not lines[j].lstrip().startswith("if ("):
            j -= 1
        print("lab patch: replacing line %d: %s" % (j + 1, lines[j].strip()))
        lines[j] = lines[j].split("if (")[0] + "if (0) {"
        break
open(p, "w").write("\n".join(lines))
PY
fi
E="$SRC/subprojects/wlroots/render/egl.c"
[ -f "$E" ] && sed -i 's/EGL_DRM_RENDER_NODE_FILE_EXT/EGL_DRM_DEVICE_FILE_EXT/g' "$E"
exit 0
