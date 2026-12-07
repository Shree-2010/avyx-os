#!/usr/bin/env bash
# Phase 2 of the lab: the real AVYX session (avyx-session -> AVYX compositor -> avyx-shell) on a software OpenGL device,
# once with the glass material and once without, with a colourful window behind the dock. Usage: shell_in_glass.sh OUTDIR
set -u
OUT="$(realpath "$1")"; mkdir -p "$OUT"
HERE="$(cd "$(dirname "$0")" && pwd)"
REPO="$(cd "$HERE/../.." && pwd)"
export DEBIAN_FRONTEND=noninteractive
export WLR_HEADLESS_OUTPUTS=1 WLR_BACKENDS=headless WLR_LIBINPUT_NO_DEVICES=1 WLR_RENDERER_ALLOW_SOFTWARE=1
# the device phase 1 found usable (see dri.sh); else the first candidate
. "$HERE/dri.sh"
if [ -s "$OUT/working-device.txt" ]; then
    export WLR_RENDER_DRM_DEVICE="$(cat "$OUT/working-device.txt")"
else
    dev="$(dri_candidates | head -1)"; [ -n "$dev" ] && export WLR_RENDER_DRM_DEVICE="$dev"
fi
if [ -s "$OUT/working-variant.txt" ]; then export $(cat "$OUT/working-variant.txt"); fi
echo "phase 2 render device: ${WLR_RENDER_DRM_DEVICE:-none} ${MESA_LOADER_DRIVER_OVERRIDE:-}"

apt-get install -y -qq --no-install-recommends cargo rustc pkg-config build-essential \
    libgtk-4-dev libgtk4-layer-shell-dev libglib2.0-dev libcairo2-dev libpango1.0-dev libgdk-pixbuf-2.0-dev libgraphene-1.0-dev \
    dbus dbus-bin dbus-user-session fonts-inter adwaita-icon-theme librsvg2-common procps >/dev/null 2>&1 || echo "apt install failed"

( cd "$REPO/rust" && cargo build --release -p avyx-shell -p avyx-session -p avyx-ctl -p avyx-wm 2>&1 | tail -40 ) | tee "$OUT/shell-cargo.log" | tail -25
B="$REPO/rust/target/release"
for b in avyx-shell avyx-session avyx-ctl avyx-wm avyx-mark; do
    [ -x "$B/$b" ] && install -m 0755 "$B/$b" /usr/local/bin/$b || echo "missing binary: $b" | tee -a "$OUT/shell-cargo.log"
done
[ -x /usr/local/bin/avyx-shell ] || { echo "SHELL FAIL  the shell did not build" | tee "$OUT/SHELL-RESULT.txt"; exit 0; }

# the image's data, the way the ISO build stages it
cp -a "$REPO/data/share/avyx" /usr/share/
mkdir -p /usr/share/icons && cp -a "$REPO/data/icons/AVYX-Aura" /usr/share/icons/
cp -a "$REPO/config/includes.chroot_after_packages/usr/share/." /usr/share/
mkdir -p /opt/avyx/compositor && cp -a /tmp/avyx-root/opt/avyx/compositor/. /opt/avyx/compositor/
# test window behind the dock: the lab client's colourful window, placed so that the dock overlaps it
python3 - <<'PY'
p = "/usr/share/avyx/labwc/rc.xml"
s = open(p).read()
rule = '<windowRules><windowRule identifier="glasslab-back"><action name="MoveTo" x="250" y="380"/></windowRule></windowRules>\n'
open(p, "w").write(s.replace("</labwc_config>", rule + "</labwc_config>"))
PY
mkdir -p /run/avyx

session() {   # session TAG GLASS(1|0)
    local tag="$1" glass="$2"
    pkill -x labwc 2>/dev/null; pkill -x avyx-shell 2>/dev/null; pkill -x avyx-session 2>/dev/null; sleep 1
    rm -f /run/avyx/*
    export XDG_RUNTIME_DIR; XDG_RUNTIME_DIR="$(mktemp -d)"; chmod 700 "$XDG_RUNTIME_DIR"
    export HOME; HOME="$(mktemp -d)"
    export XDG_SESSION_TYPE=wayland GSK_RENDERER=cairo AVYX_GFX_OVERRIDE=full AVYX_GLASS="$glass"
    env avyx-session >"$OUT/$tag-session.log" 2>&1 &
    for i in $(seq 1 60); do ls "$XDG_RUNTIME_DIR"/wayland-[0-9] >/dev/null 2>&1 && break; sleep 0.5; done
    export WAYLAND_DISPLAY; WAYLAND_DISPLAY="$(basename "$(ls "$XDG_RUNTIME_DIR"/wayland-[0-9] 2>/dev/null | head -1)")"
    echo "[$tag] display: ${WAYLAND_DISPLAY:-none}; compositor file: $(cat /run/avyx/compositor 2>/dev/null)"
    sleep 14
    glass_client back >"$OUT/$tag-back.log" 2>&1 &
    sleep 3
    grim "$OUT/$tag-desktop.png" 2>>"$OUT/grim.log" && echo "[$tag] screenshot taken"
    cp "$XDG_RUNTIME_DIR"/labwc*.log "$OUT/" 2>/dev/null
    for f in "$XDG_RUNTIME_DIR"/labwc-glass.log "$XDG_RUNTIME_DIR"/labwc.log; do [ -f "$f" ] && cp "$f" "$OUT/$tag-$(basename "$f")"; done
    cp "$XDG_RUNTIME_DIR/avyx-shell.log" "$OUT/$tag-shell.log" 2>/dev/null
    cat /run/avyx/compositor > "$OUT/$tag-compositor.txt" 2>/dev/null
    ls /run/avyx > "$OUT/$tag-run-avyx.txt" 2>/dev/null; ls "$XDG_RUNTIME_DIR" >> "$OUT/$tag-run-avyx.txt"
    pkill -x glass_client 2>/dev/null; pkill -x labwc 2>/dev/null; pkill -x avyx-shell 2>/dev/null; pkill -x avyx-session 2>/dev/null; sleep 1
}
session glass 1
session stock 0

python3 - "$OUT" <<'PY' | tee "$OUT/SHELL-RESULT.txt"
import os, sys
import numpy as np
from PIL import Image
out = sys.argv[1]
def load(n):
    p = os.path.join(out, n + "-desktop.png")
    return np.asarray(Image.open(p).convert("RGB")).astype(np.float32) if os.path.exists(p) else None
g, s = load("glass"), load("stock")
ok = True
def check(name, cond, txt):
    global ok
    ok = ok and cond
    print("%s  %s  (%s)" % ("PASS" if cond else "FAIL", name, txt))
check("both sessions produced a screenshot", g is not None and s is not None, "")
if g is not None and s is not None:
    h, w = g.shape[:2]
    d = np.abs(g - s).mean(axis=2)
    dock = d[int(h * 0.84):h, int(w * 0.2):int(w * 0.8)]
    topbar_left = d[0:int(h * 0.04), 0:int(w * 0.45)]
    wall = d[int(h * 0.15):int(h * 0.45), 0:int(w * 0.15)]
    check("the dock differs with the glass material", float(dock.mean()) > 1.0, "dock region change %.2f" % dock.mean())
    check("the top bar differs with the glass material", float(topbar_left.mean()) > 0.5, "top bar change %.2f" % topbar_left.mean())
    check("the rest of the screen is unchanged", float(wall.mean()) < 0.5, "wallpaper region change %.2f" % wall.mean())
    Image.fromarray(np.clip(d * 6, 0, 255).astype(np.uint8)).save(os.path.join(out, "shell-diff.png"))
def read(n):
    p = os.path.join(out, n)
    return open(p, errors="ignore").read().strip() if os.path.exists(p) else ""
check("the session started the AVYX compositor and kept it (no fallback)", read("glass-compositor.txt") == "glass", "marker: '%s'" % read("glass-compositor.txt"))
check("the reference session used no glass", read("stock-compositor.txt") == "stock", "marker: '%s'" % read("stock-compositor.txt"))
print("OVERALL: " + ("PASS" if ok else "FAIL"))
PY
