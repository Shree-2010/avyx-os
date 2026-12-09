#!/usr/bin/env bash
# Runs inside a debian:trixie container (privileged, /dev shared with the host so that a DRM device is visible).
# Builds the compositor with the same recipe as the image (plus the lab-only patches), builds the test client and runs the lab.
# Usage: in_container.sh OUTDIR
set -eu
export DEBIAN_FRONTEND=noninteractive
OUT="$1"; mkdir -p "$OUT"
HERE="$(cd "$(dirname "$0")" && pwd)"
REPO="$(cd "$HERE/../.." && pwd)"

# run-time and test packages (the build installs its own build dependencies)
apt-get update -qq
apt-get install -y -qq --no-install-recommends \
    libgl1-mesa-dri libegl1 libegl-mesa0 libgles2 libgbm1 libglx-mesa0 mesa-libgallium \
    grim wtype python3 python3-pil python3-numpy gcc libwayland-dev wayland-protocols libwayland-bin pkgconf

echo "render nodes visible in the container:"; ls -l /dev/dri 2>&1 || true

export OUT AVYX_COMPOSITOR_PRE_SETUP="$HERE/lab-patches.sh"
bash "$REPO/tools/build-compositor.sh" /tmp/avyx-root 2>&1 | tee "$OUT/build-compositor.log" | tail -40
cp /tmp/avyx-compositor-build/meson-setup.log /tmp/avyx-compositor-build/ninja.log "$OUT/" 2>/dev/null || true
cp /tmp/avyx-root/usr/share/doc/avyx-compositor/runtime-packages.txt "$OUT/" 2>/dev/null || true
cp /tmp/avyx-root/usr/share/doc/avyx-compositor/SOURCE.txt "$OUT/compositor-SOURCE.txt" 2>/dev/null || true
ls -l /tmp/avyx-root/opt/avyx/compositor/bin/labwc | tee "$OUT/compositor-size.txt"
ln -sf /tmp/avyx-root/opt/avyx/compositor/bin/labwc /usr/local/bin/labwc
labwc --version

# the test client
mkdir -p /tmp/cb && cd /tmp/cb
P=/tmp/avyx-compositor-build/src/protocols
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
bash "$HERE/shell_in_glass.sh" "$OUT" || true
