#!/usr/bin/env bash
# Runs inside a debian:trixie container (privileged, /dev shared with the host so that a DRM render node is visible).
# Builds the pinned compositor fork and the test client, then runs the lab. Usage: in_container.sh OUTDIR
set -eu
export DEBIAN_FRONTEND=noninteractive
OUT="$1"; mkdir -p "$OUT"
HERE="$(cd "$(dirname "$0")" && pwd)"
LABWC_FORK="${LABWC_FORK:-https://github.com/singularityos-lab/labwc.git}"
LABWC_REV="${LABWC_REV:-56dbcff215f2af31afb9331e9523e2e2959dbcaa}"

apt-get update -qq
apt-get install -y -qq --no-install-recommends \
    git ca-certificates gcc g++ meson ninja-build pkgconf cmake scdoc gettext \
    libwayland-dev libwayland-bin wayland-protocols libxkbcommon-dev libinput-dev libdrm-dev libgbm-dev \
    libpixman-1-dev libegl-dev libgles-dev libseat-dev libudev-dev libdisplay-info-dev libliftoff-dev hwdata \
    libxml2-dev liblzma-dev libglib2.0-dev libcairo2-dev libpango1.0-dev libpng-dev librsvg2-dev \
    bison flex xkb-data libgl1-mesa-dri libegl1 libegl-mesa0 libgles2 libgbm1 libglx-mesa0 mesa-libgallium \
    grim wtype python3 python3-pil python3-numpy

echo "render nodes visible in the container:"; ls -l /dev/dri 2>&1 || true

git clone -q "$LABWC_FORK" /tmp/lw
git -C /tmp/lw checkout -q "$LABWC_REV"
# LAB ONLY: the CI machine's virtual DRM device (vgem) has no hardware driver, so the software rasteriser must allocate its buffers
# through the primary node; the compositor insists on a render node. Fetch the bundled SceneFX and let it accept the primary node.
(cd /tmp/lw && meson subprojects download scenefx wlroots >/dev/null 2>&1 || true)
E=/tmp/lw/subprojects/wlroots/render/egl.c
if [ -f "$E" ]; then
    grep -n "RENDER_NODE\|DRM_DEVICE_FILE\|drmGetNodeType" "$E" > "$OUT/wlroots-egl-before.txt" 2>&1 || true
    sed -i 's/EGL_DRM_RENDER_NODE_FILE_EXT/EGL_DRM_DEVICE_FILE_EXT/g' "$E"
    grep -n "RENDER_NODE\|DRM_DEVICE_FILE\|drmGetNodeType" "$E" > "$OUT/wlroots-egl-after.txt" 2>&1 || true
fi
U=/tmp/lw/subprojects/scenefx/render/fx_renderer/util.c
if [ -f "$U" ]; then
    sed -n 55,110p "$U" > "$OUT/scenefx-util-before.txt"
    python3 - "$U" <<'PY'
import re, sys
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
    sed -n 55,110p "$U" > "$OUT/scenefx-util-after.txt"
fi
# Debian 13 has pixman 0.44, wlroots 0.20 needs 0.46: build it as a bundled static subproject.
cat > /tmp/lw/subprojects/pixman.wrap <<'WRAP'
[wrap-git]
url = https://gitlab.freedesktop.org/pixman/pixman.git
revision = pixman-0.46.4
depth = 1

[provide]
dependency_names = pixman-1
WRAP
meson setup /tmp/lw/build /tmp/lw -Dxwayland=disabled -Dman-pages=disabled -Dnls=disabled -Dlabnag=disabled \
    -Dsystemd-session=disabled --force-fallback-for=pixman-1 -Ddefault_library=static --prefix=/usr/local --wrap-mode=default >"$OUT/meson-setup.log" 2>&1 || { tail -40 "$OUT/meson-setup.log"; exit 1; }
tail -25 "$OUT/meson-setup.log"
ninja -C /tmp/lw/build >"$OUT/ninja.log" 2>&1 || { tail -60 "$OUT/ninja.log"; exit 1; }
tail -3 "$OUT/ninja.log"
ninja -C /tmp/lw/build install >"$OUT/ninja-install.log" 2>&1 || { tail -30 "$OUT/ninja-install.log"; exit 1; }
ldconfig
{ echo '--- installed libraries'; find /usr/local -name '*.so*' | sort; echo '--- ldd labwc'; ldd /usr/local/bin/labwc; } > "$OUT/compositor-files.txt" 2>&1 || true
cat "$OUT/compositor-files.txt" | head -60
labwc --version

mkdir -p /tmp/cb && cd /tmp/cb
P=/tmp/lw/protocols
for x in singularity-blur-unstable-v1 wlr-layer-shell-unstable-v1; do
    wayland-scanner client-header "$P/$x.xml" "$x-client-protocol.h"
    wayland-scanner private-code "$P/$x.xml" "$x-protocol.c"
done
X=/usr/share/wayland-protocols/stable/xdg-shell/xdg-shell.xml
wayland-scanner client-header $X xdg-shell-client-protocol.h
wayland-scanner private-code $X xdg-shell-protocol.c
gcc -O2 -o /usr/local/bin/glass_client "$HERE/glass_client.c" ./*-protocol.c -I. $(pkg-config --cflags --libs wayland-client) -lm

cd /
bash "$HERE/run_lab.sh" "$OUT"
