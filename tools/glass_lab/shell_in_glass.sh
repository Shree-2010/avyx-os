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
    dbus dbus-bin dbus-user-session fonts-inter adwaita-icon-theme librsvg2-common procps wlrctl foot swayidle python3-gi gir1.2-gtk-4.0 >/dev/null 2>&1 || echo "apt install failed"

( cd "$REPO/rust" && cargo build --release -p avyx-shell -p avyx-session -p avyx-ctl -p avyx-wm -p avyx-apps --bin avyx-shell --bin avyx-session --bin avyx-ctl --bin avyx-wm --bin avyx-files --bin avyx-store --bin avyx-settings --bin avyx-firewall --bin avyx-vault 2>&1 | tail -40 ) | tee "$OUT/shell-cargo.log" | tail -25
B="$REPO/rust/target/release"
for b in avyx-shell avyx-session avyx-ctl avyx-wm avyx-mark avyx-files avyx-store avyx-settings avyx-firewall avyx-vault; do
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
rule = '<windowRules><windowRule identifier="backdrop"><action name="MoveTo" x="250" y="380"/></windowRule></windowRules>\n'
open(p, "w").write(s.replace("</labwc_config>", rule + "</labwc_config>"))
PY
mkdir -p /run/avyx
# the icon pack: (1) the code that the Settings button runs fetches it into a throw-away folder; (2) the script that the ISO
# build runs installs it into /usr/share/icons the way the image has it, and every session below uses it as the default
PACKHOME="$(mktemp -d)"
( export HOME="$PACKHOME"; AVYX_TEST=1 timeout 900 avyx-settings --fetch-icon-pack "$PACKHOME/icons" ) > "$OUT/iconpack.log" 2>&1
{ echo "apps_svg=$(ls "$PACKHOME/icons/MacTahoe/apps/scalable" 2>/dev/null | wc -l)"; echo "$(grep '^Inherits=' "$PACKHOME/icons/MacTahoe/index.theme" 2>/dev/null)"; echo "variants=$(ls "$PACKHOME/icons" 2>/dev/null | tr '\n' ' ')"; } > "$OUT/iconpack-stats.txt"
bash "$REPO/tools/fetch-mactahoe.sh" /usr/share/icons /usr/share/doc/avyx > "$OUT/mactahoe-image.log" 2>&1
{ echo "image_theme=$(ls -d /usr/share/icons/MacTahoe 2>/dev/null)"; echo "variants=$(ls -d /usr/share/icons/MacTahoe-light /usr/share/icons/MacTahoe-dark 2>/dev/null | wc -l)"; echo "start_here=$(find /usr/share/icons/MacTahoe -name 'start-here*' | wc -l)"; echo "$(grep '^Inherits=' /usr/share/icons/MacTahoe/index.theme 2>/dev/null)"; echo "apps_svg=$(ls /usr/share/icons/MacTahoe/apps/scalable 2>/dev/null | wc -l)"; echo "default_pack=$(HOME="$(mktemp -d)" AVYX_TEST=1 avyx-settings --print-icon-theme 2>&1 | tail -1)"; echo "build=$(tr '\n' ' ' < /usr/share/doc/avyx/MACTAHOE-BUILD.txt 2>/dev/null)"; } > "$OUT/mactahoe-image-stats.txt"

# the pointer onto the red close button of the window in screenshot $1, and a screenshot named $2 with the pointer there
# (the hover pictures: a symbol in the button, and no grey square around it); the pointer then goes back to the corner
hover_dot() {
    local pos x y
    pos=$(python3 "$HERE/dotpos.py" "$1" 2>/dev/null)
    if [ -z "$pos" ] || [ "$pos" = none ] || ! command -v wlrctl >/dev/null 2>&1; then echo "[$tag] hover: not done for $1 (${pos:-no position})"; return; fi
    x=${pos% *}; y=${pos#* }
    wlrctl pointer move -5000 -5000 >>"$OUT/$tag-hover.log" 2>&1; sleep 0.5
    wlrctl pointer move "$x" "$y" >>"$OUT/$tag-hover.log" 2>&1; sleep 2.5
    grim "$OUT/$tag-$2.png" 2>>"$OUT/grim.log"
    echo "[$tag] hover: pointer on ($x,$y) for $2"
    wlrctl pointer move -5000 -5000 >>"$OUT/$tag-hover.log" 2>&1; sleep 1
}

session() {   # session TAG GLASS(1|0) AUTOHIDE(1|0) APPEARANCE(dark|light)
    local tag="$1" glass="$2" autohide="${3:-0}" appearance="${4:-dark}"
    export AVYX_APPEARANCE="$appearance"
    pkill -x labwc 2>/dev/null; pkill -x avyx-shell 2>/dev/null; pkill -x avyx-session 2>/dev/null; pkill -x dbus-daemon 2>/dev/null; pkill -x avyx-files 2>/dev/null; sleep 1
    unset DBUS_SESSION_BUS_ADDRESS   # the previous session's bus must not leak into this one
    rm -f /run/avyx/*
    export XDG_RUNTIME_DIR; XDG_RUNTIME_DIR="$(mktemp -d)"; chmod 700 "$XDG_RUNTIME_DIR"
    export HOME; HOME="$(mktemp -d)"
    export XDG_SESSION_TYPE=wayland GSK_RENDERER=cairo AVYX_GFX_OVERRIDE=full AVYX_GLASS="$glass"
    # auto-hide is off for the sessions that compare the glass material (the bars must be on screen); the auto-hide
    # session switches it on. AVYX_TEST shows the Bluetooth/battery buttons and allows the stand-in battery below.
    if [ "$autohide" = 1 ]; then unset AVYX_NO_AUTOHIDE; else export AVYX_NO_AUTOHIDE=1; fi
    export AVYX_TEST=1 AVYX_FAKE_BATTERY=73,charging
    echo hello > "$HOME/visible.txt"; echo hidden > "$HOME/.hidden-test"
    # no icon pack is chosen here: every session starts with the default pack of the image (MacTahoe)
    env avyx-session >"$OUT/$tag-session.log" 2>&1 &
    for i in $(seq 1 60); do ls "$XDG_RUNTIME_DIR"/wayland-[0-9] >/dev/null 2>&1 && break; sleep 0.5; done
    export WAYLAND_DISPLAY; WAYLAND_DISPLAY="$(basename "$(ls "$XDG_RUNTIME_DIR"/wayland-[0-9] 2>/dev/null | head -1)")"
    echo "[$tag] display: ${WAYLAND_DISPLAY:-none}; compositor file: $(cat /run/avyx/compositor 2>/dev/null)"
    if [ "$autohide" = 1 ]; then
        # the first seconds with auto-hide on: the dock is shown once, then it tucks away (evidence for the log)
        for n in 1 2 3 4 5 6; do sleep 2; grim "$OUT/$tag-early-$n.png" 2>>"$OUT/grim.log"; done
        sleep 2
    else
        sleep 14
    fi
    glass_client back >"$OUT/$tag-back.log" 2>&1 &
    sleep 3
    grim "$OUT/$tag-desktop.png" 2>>"$OUT/grim.log" && echo "[$tag] screenshot taken"
    # the other glass surfaces: launcher, a top bar panel, a notification, an application window
    export DBUS_SESSION_BUS_ADDRESS
    DBUS_SESSION_BUS_ADDRESS="$(tr '\0' '\n' < /proc/$(pgrep -x avyx-shell | head -1)/environ 2>/dev/null | sed -n 's/^DBUS_SESSION_BUS_ADDRESS=//p')"
    echo "[$tag] bus: ${DBUS_SESSION_BUS_ADDRESS:-none}"
    ctl() { timeout 10 avyx-ctl "$@" >>"$OUT/$tag-ctl.log" 2>&1 || echo "ctl $* failed" >>"$OUT/$tag-ctl.log"; }
    if [ "$autohide" = 1 ]; then
        # auto-hide scenario: the dock starts out of sight, comes back on command and with the pointer, and leaves again; the top bar stays
        cp "$OUT/$tag-desktop.png" "$OUT/$tag-1-hidden.png"
        ctl reveal:6; sleep 2; grim "$OUT/$tag-2-revealed-by-command.png" 2>>"$OUT/grim.log"
        sleep 9; grim "$OUT/$tag-3-hidden-again.png" 2>>"$OUT/grim.log"
        if command -v wlrctl >/dev/null 2>&1; then
            # to the middle of the bottom edge: first into the top left corner (the position is then known), then down and right
            wlrctl pointer move -5000 -5000 >"$OUT/$tag-pointer.log" 2>&1; sleep 1
            grim "$OUT/$tag-3b-pointer-at-corner.png" 2>>"$OUT/grim.log"
            wlrctl pointer move 640 5000 >>"$OUT/$tag-pointer.log" 2>&1; sleep 2.5; grim "$OUT/$tag-4-dock-by-pointer.png" 2>>"$OUT/grim.log"
            wlrctl pointer move 0 -3000 >>"$OUT/$tag-pointer.log" 2>&1; sleep 3; grim "$OUT/$tag-5-bar-by-pointer.png" 2>>"$OUT/grim.log"
            wlrctl pointer move 0 600 >>"$OUT/$tag-pointer.log" 2>&1; sleep 4; grim "$OUT/$tag-6-after-leaving.png" 2>>"$OUT/grim.log"
        else
            echo "wlrctl is not available: the pointer part of the test did not run" > "$OUT/$tag-pointer.log"
        fi
        cp "$XDG_RUNTIME_DIR/avyx-shell.log" "$OUT/$tag-shell.log" 2>/dev/null
        pkill -x glass_client 2>/dev/null; pkill -x labwc 2>/dev/null; pkill -x avyx-shell 2>/dev/null; pkill -x avyx-session 2>/dev/null; sleep 1
        return
    fi
    # the launcher fades in (six times slower in the lab): one photograph right after it opens, one when it has settled
    ctl launcher; grim "$OUT/$tag-launcher-early.png" 2>>"$OUT/grim.log"; sleep 3; grim "$OUT/$tag-launcher.png" 2>>"$OUT/grim.log"; ctl launcher; sleep 0.5; grim "$OUT/$tag-launcher-closing.png" 2>>"$OUT/grim.log"; sleep 2
    # Search or Ask: the resting capsule is in the desktop shot; switched off, a quick action shown on it, and the launcher's answer line
    ctl pill:off; sleep 2; grim "$OUT/$tag-pill-off.png" 2>>"$OUT/grim.log"
    ctl pill:on; sleep 2; grim "$OUT/$tag-pill-on.png" 2>>"$OUT/grim.log"
    ctl pill:flash; sleep 1; grim "$OUT/$tag-pill-flash.png" 2>>"$OUT/grim.log"; sleep 2.5
    ctl "ask:12*(3+4)"; sleep 3; grim "$OUT/$tag-ask-calc.png" 2>>"$OUT/grim.log"; ctl launcher; sleep 1.5
    ctl "ask:weather today"; sleep 3; grim "$OUT/$tag-ask-web.png" 2>>"$OUT/grim.log"; ctl launcher; sleep 1.5
    ctl "ask:> echo hi"; sleep 3; grim "$OUT/$tag-ask-run.png" 2>>"$OUT/grim.log"; ctl launcher; sleep 1.5
    ctl panel:wifi; sleep 2.5; grim "$OUT/$tag-panel.png" 2>>"$OUT/grim.log"; ctl launcher; sleep 1; ctl launcher; sleep 1.5
    ctl "notify:Glass test|The notification card is glass too"; sleep 2.5; grim "$OUT/$tag-notify.png" 2>>"$OUT/grim.log"
    # the AVYX menu, and the sound / brightness / Bluetooth panels with their sliders
    ctl menu:0; sleep 2; grim "$OUT/$tag-menu-avyx.png" 2>>"$OUT/grim.log"; ctl menu:close; sleep 1
    ctl panel:volume; sleep 2.5; grim "$OUT/$tag-panel-volume.png" 2>>"$OUT/grim.log"; ctl launcher; sleep 1; ctl launcher; sleep 1.5
    ctl panel:brightness; sleep 2.5; grim "$OUT/$tag-panel-brightness.png" 2>>"$OUT/grim.log"; ctl launcher; sleep 1; ctl launcher; sleep 1.5
    ctl panel:bluetooth; sleep 2.5; grim "$OUT/$tag-panel-bluetooth.png" 2>>"$OUT/grim.log"; ctl launcher; sleep 1; ctl launcher; sleep 1.5
    ctl panel:notifications; sleep 2.5; grim "$OUT/$tag-panel-notifications.png" 2>>"$OUT/grim.log"; ctl launcher; sleep 1; ctl launcher; sleep 1.5
    pkill -x avyx-files 2>/dev/null; sleep 1
    # started directly (its output is kept); a software-GL start of a GTK window takes a while
    GSK_RENDERER=cairo GTK_A11Y=none avyx-files >"$OUT/$tag-files-app.log" 2>&1 &
    sleep 18
    grim "$OUT/$tag-files.png" 2>>"$OUT/grim.log"
    pgrep -x avyx-files >/dev/null && echo "[$tag] avyx-files running" || echo "[$tag] avyx-files NOT running"
    hover_dot "$OUT/$tag-files.png" hover-files
    # the menu bar belongs to the application in front: its Go menu, and "Show Hidden Files" called over D-Bus
    ctl menu:5; sleep 2; grim "$OUT/$tag-files-menu.png" 2>>"$OUT/grim.log"; ctl menu:close; sleep 1
    ctl act:toggle-hidden; sleep 3; grim "$OUT/$tag-files-hidden.png" 2>>"$OUT/grim.log"
    # the app's output can be huge (a warning in a loop); keep what shows the cause, never the whole file
    pkill -x avyx-files 2>/dev/null; sleep 1
    # what the shell wrote for programs that are not AVYX programs: Light and Dark in the user's GTK settings
    cat "$HOME/.config/gtk-4.0/settings.ini" > "$OUT/$tag-gtk4-settings.txt" 2>&1
    fl="$OUT/$tag-files-app.log"
    echo "[$tag] files log: $(stat -c%s "$fl" 2>/dev/null) bytes, $(wc -l < "$fl" 2>/dev/null) lines"
    { echo "== most repeated lines"; sort "$fl" | uniq -c | sort -rn | head -15 | cut -c1-300; echo "== first 60 lines"; head -60 "$fl" | cut -c1-300; echo "== last 20 lines"; tail -20 "$fl" | cut -c1-300; } > "$fl.summary" 2>&1
    rm -f "$fl"
    # window frames of programs that are not AVYX programs: foot asks the compositor for the frame, the GTK 4 program draws
    # its own title bar; both must show the red, yellow and green buttons on the left. The runtime configuration is kept too.
    cp "$XDG_RUNTIME_DIR/avyx-labwc/rc.xml" "$OUT/$tag-rc.xml" 2>/dev/null
    if command -v foot >/dev/null 2>&1; then
        foot -T "Terminal window" sleep 120 >"$OUT/$tag-foot.log" 2>&1 &
        sleep 12; grim "$OUT/$tag-frame-foot.png" 2>>"$OUT/grim.log"
        hover_dot "$OUT/$tag-frame-foot.png" hover-foot
        pgrep -x foot >/dev/null && echo "[$tag] foot running" || echo "[$tag] foot NOT running"
        pkill -x foot; sleep 1
    else
        echo "foot is not installed in the lab" > "$OUT/$tag-foot.log"
    fi
    if python3 -c "import gi; gi.require_version('Gtk','4.0')" 2>>"$OUT/$tag-csd.log"; then
        GSK_RENDERER=cairo GTK_A11Y=none python3 "$HERE/csd_client.py" >>"$OUT/$tag-csd.log" 2>&1 &
        sleep 14; grim "$OUT/$tag-frame-csd.png" 2>>"$OUT/grim.log"
        hover_dot "$OUT/$tag-frame-csd.png" hover-csd
        pkill -f csd_client.py; sleep 1
    else
        echo "python3-gi / GTK 4 typelib not available: the client-side frame was not tested" >> "$OUT/$tag-csd.log"
    fi
    cat "$HOME/.config/gtk-4.0/gtk.css" > "$OUT/$tag-gtk4-css.txt" 2>&1
    # the Store, alone on the desktop, to see its "programs from other systems" section (statuses read "Not installed"
    # here because the lab container has no Wine/Flatpak/Waydroid; the layout and the honest Mac row are what is checked)
    pkill -x avyx-store 2>/dev/null; sleep 1
    GSK_RENDERER=cairo GTK_A11Y=none avyx-store >"$OUT/$tag-store-app.log" 2>&1 &
    sleep 18
    grim "$OUT/$tag-store.png" 2>>"$OUT/grim.log"
    pgrep -x avyx-store >/dev/null && echo "[$tag] avyx-store running" || echo "[$tag] avyx-store NOT running"
    pkill -x avyx-store 2>/dev/null; sleep 1
    echo "[$tag] store log: $(stat -c%s "$OUT/$tag-store-app.log" 2>/dev/null) bytes"
    head -c 4000 "$OUT/$tag-store-app.log" > "$OUT/$tag-store-app.log.head" 2>/dev/null; rm -f "$OUT/$tag-store-app.log"
    for page in firewall encryption wallpaper lock; do
        pkill -x avyx-settings 2>/dev/null; sleep 1
        GSK_RENDERER=cairo GTK_A11Y=none avyx-settings "$page" >"$OUT/$tag-settings-$page.log" 2>&1 &
        sleep 20
        grim "$OUT/$tag-settings-$page.png" 2>>"$OUT/grim.log"
        pgrep -x avyx-settings >/dev/null && echo "[$tag] avyx-settings $page running" || echo "[$tag] avyx-settings $page NOT running"
        head -c 3000 "$OUT/$tag-settings-$page.log" > "$OUT/$tag-settings-$page.log.head"; rm -f "$OUT/$tag-settings-$page.log"
    done
    pkill -x avyx-settings 2>/dev/null; sleep 1
    if [ "$tag" = light ]; then
        # idle lock: the setting is written to the file Settings writes, the shell reloads it, swayidle runs, and the screen
        # locks by itself while nothing is touched (six seconds in the lab; the choices in Settings start at one minute)
        python3 - <<'PY'
import json, os
p = os.path.expanduser("~/.config/avyx/shell.json")
try:
    d = json.load(open(p))
except Exception:
    d = {}
d["lock_after"] = 6
d["lock_message"] = "If found, call 555-0100"
os.makedirs(os.path.dirname(p), exist_ok=True)
json.dump(d, open(p, "w"))
PY
        ctl reload; sleep 3
        pgrep -a swayidle > "$OUT/$tag-swayidle.txt" 2>&1 || echo "swayidle is not running" > "$OUT/$tag-swayidle.txt"
        sleep 14; grim "$OUT/$tag-idle-locked.png" 2>>"$OUT/grim.log"
        ctl "lockpw:"; sleep 3; grim "$OUT/$tag-idle-unlocked.png" 2>>"$OUT/grim.log"
    fi
    cp "$XDG_RUNTIME_DIR"/*.log "$OUT/" 2>/dev/null
    cp "$XDG_RUNTIME_DIR"/labwc*.log "$OUT/" 2>/dev/null
    for f in "$XDG_RUNTIME_DIR"/labwc-glass.log "$XDG_RUNTIME_DIR"/labwc.log; do [ -f "$f" ] && cp "$f" "$OUT/$tag-$(basename "$f")"; done
    cp "$XDG_RUNTIME_DIR/avyx-shell.log" "$OUT/$tag-shell.log" 2>/dev/null
    cat /run/avyx/compositor > "$OUT/$tag-compositor.txt" 2>/dev/null
    ls /run/avyx > "$OUT/$tag-run-avyx.txt" 2>/dev/null; ls "$XDG_RUNTIME_DIR" >> "$OUT/$tag-run-avyx.txt"
    pkill -x glass_client 2>/dev/null; pkill -x labwc 2>/dev/null; pkill -x avyx-shell 2>/dev/null; pkill -x avyx-session 2>/dev/null; sleep 1
}
session glass 1
session stock 0
session autohide 1 1
session light 1 0 light

REPO="$REPO" python3 - "$OUT" <<'PY' | tee "$OUT/SHELL-RESULT.txt"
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
    # the bar is a thin dark strip: the compositor only adds the rim at its lower edge, so count changed pixels there
    topbar_all = d[0:int(h * 0.05), :]
    check("the top bar differs with the glass material", int((topbar_all > 3).sum()) >= 100, "%d pixels differ by more than 3 (mean %.2f)" % (int((topbar_all > 3).sum()), topbar_left.mean()))
    check("the rest of the screen is unchanged", float(wall.mean()) < 0.5, "wallpaper region change %.2f" % wall.mean())
    Image.fromarray(np.clip(d * 6, 0, 255).astype(np.uint8)).save(os.path.join(out, "shell-diff.png"))
# the other surfaces: how much of each frame changes with the glass material (everything else in the frame is identical)
def shot(tag, n):
    p = os.path.join(out, "%s-%s.png" % (tag, n))
    return np.asarray(Image.open(p).convert("RGB")).astype(np.float32) if os.path.exists(p) else None
for n in ("launcher", "panel", "notify", "files"):
    a, b = shot("glass", n), shot("stock", n)
    if a is None or b is None:
        check("[%s] screenshots exist for both sessions" % n, False, "missing")
        continue
    dd = np.abs(a - b).mean(axis=2)
    changed = int((dd > 6).sum())
    print("INFO  %s: pixels changed by the glass material %d (mean change %.2f)" % (n, changed, dd.mean()))
    Image.fromarray(np.clip(dd * 6, 0, 255).astype(np.uint8)).save(os.path.join(out, "diff-%s.png" % n))
    Image.fromarray(np.concatenate([b, a], axis=1).astype(np.uint8)).save(os.path.join(out, "side-%s.png" % n))
    check("[%s] the glass material changes the picture (rim of the surface)" % n, changed >= 150, "%d pixels differ by more than 6" % changed)
# auto-hide (Dock only; the top bar never hides): where the dock is, the hidden and the shown states must differ clearly,
# the top bar must stay put, and the dock must be gone again after the pointer left
def part(a, name):
    h, w = a.shape[:2]
    return {"dock": a[int(h * 0.84):h, int(w * 0.2):int(w * 0.8)], "bar": a[0:int(h * 0.04), 0:int(w * 0.45)]}[name]
def ah(n):
    p = os.path.join(out, "autohide-%s.png" % n)
    return np.asarray(Image.open(p).convert("RGB")).astype(np.float32) if os.path.exists(p) else None
hid = ah("1-hidden")
if hid is None:
    check("auto-hide session produced its screenshots", False, "missing")
else:
    def diff(a, b, region):
        return float(np.abs(part(a, region) - part(b, region)).mean())
    rev = ah("2-revealed-by-command"); again = ah("3-hidden-again")
    ref = shot("glass", "desktop")
    if ref is not None:
        check("auto-hide: the top bar stays visible while the dock is hidden", diff(hid, ref, "bar") < 2.5 and float(part(hid, "bar").std()) > 8.0, "top bar differs from the always-visible one by %.2f, contrast %.1f" % (diff(hid, ref, "bar"), float(part(hid, "bar").std())))
    if rev is not None:
        check("auto-hide: reveal shows the dock", diff(hid, rev, "dock") > 3.0, "dock change %.2f" % diff(hid, rev, "dock"))
        check("auto-hide: the top bar does not move on reveal", diff(hid, rev, "bar") < 2.5, "top bar change %.2f" % diff(hid, rev, "bar"))
    if again is not None:
        check("auto-hide: the dock hides again by itself", diff(hid, again, "dock") < 1.5, "dock change %.2f" % diff(hid, again, "dock"))
    d4, d5, d6 = ah("4-dock-by-pointer"), ah("5-bar-by-pointer"), ah("6-after-leaving")
    if d4 is None:
        print("INFO  auto-hide with the real pointer was not tested: %s" % open(os.path.join(out, "autohide-pointer.log"), errors="ignore").read().strip()[:200])
    else:
        check("auto-hide: pointer at the bottom edge brings the dock back", diff(hid, d4, "dock") > 3.0, "dock change %.2f" % diff(hid, d4, "dock"))
        if d5 is not None:
            check("auto-hide: the dock left again after the pointer moved to the top", diff(hid, d5, "dock") < 1.5, "dock change %.2f" % diff(hid, d5, "dock"))
            check("auto-hide: pointer at the top edge changes nothing on the top bar", diff(hid, d5, "bar") < 2.5, "top bar change %.2f" % diff(hid, d5, "bar"))
        if d6 is not None:
            check("auto-hide: the dock is gone after the pointer left", diff(hid, d6, "dock") < 1.5, "dock change %.2f" % diff(hid, d6, "dock"))
# the session must not force a GTK theme (it made every list dark in Light); the shell keeps the user's GTK settings in step
def textfile(name):
    try:
        return open(os.path.join(out, name), errors="ignore").read()
    except OSError:
        return ""
src = open(os.path.join(os.environ.get("REPO", "."), "rust/crates/avyx-session/src/main.rs"), errors="ignore").read()
check("Light and Dark: the session does not force a GTK theme", "GTK_THEME" not in src, "GTK_THEME present" if "GTK_THEME" in src else "")
check("Light and Dark: GTK settings say light in Light", "gtk-application-prefer-dark-theme=0" in textfile("light-gtk4-settings.txt"), textfile("light-gtk4-settings.txt").strip()[:80])
check("Light and Dark: GTK settings say dark in Dark", "gtk-application-prefer-dark-theme=1" in textfile("glass-gtk4-settings.txt"), textfile("glass-gtk4-settings.txt").strip()[:80])
import re
ip, ist = textfile("iconpack.log"), textfile("iconpack-stats.txt")
m = re.search(r"apps_svg=(\d+)", ist)
check("Icon pack: MacTahoe downloads from its author's repository and installs", "ICONPACK OK" in ip, ip.strip()[-200:])
check("Icon pack: the author's installer produced the application icons", bool(m) and int(m.group(1)) > 100, ist.strip()[:160])
check("Icon pack: icons it does not have come from AVYX Aura", "Inherits=AVYX-Aura,hicolor" in ist, ist.strip()[:160])
check("Icon pack: only the main variant is kept", "MacTahoe-light" not in ist and "MacTahoe-dark" not in ist, ist.strip()[:160])
imst = textfile("mactahoe-image-stats.txt")
check("Image icon pack: installed by the build script as the author's installer makes it", "image_theme=/usr/share/icons/MacTahoe" in imst and "Inherits=AVYX-Aura,hicolor" in imst, imst.strip()[:200])
check("Image icon pack: the application icons are there (more than 100)", bool(re.search(r"apps_svg=(\d{3,})", imst)), imst.strip()[:200])
check("Image icon pack: no light/dark variants and no Apple-logo icon (start-here)", "variants=0" in imst and "start_here=0" in imst, imst.strip()[:200])
check("Image icon pack: it is the icon pack of a new account (default)", "default_pack=MacTahoe" in imst, imst.strip()[:200])
# Window buttons: every kind of window shows red, yellow and green buttons of about 13 px on the left, in that order and
# on one line; and the glass never shows a copy of them at the rim (the compositor redraws too small a margin around the
# glass surface when its blur settings are small: the rim then bends pixels that still hold the buttons of the last frame)
def pic(n):
    p = os.path.join(out, n + ".png")
    return np.asarray(Image.open(p).convert("RGB")).astype(int) if os.path.exists(p) else None
def clusters(mask, lo=40, hi=320):
    pts = set(zip(*np.nonzero(mask)))
    found = []
    while pts:
        start = pts.pop(); stack = [start]; comp = [start]
        while stack:
            y, x = stack.pop()
            for dy in (-1, 0, 1):
                for dx in (-1, 0, 1):
                    q = (y + dy, x + dx)
                    if q in pts:
                        pts.remove(q); stack.append(q); comp.append(q)
        if lo <= len(comp) <= hi:
            ys = [c[0] for c in comp]; xs = [c[1] for c in comp]
            found.append((min(xs), max(xs), min(ys), max(ys), len(comp)))
    return found
def colour_mask(im, col, tol=42):
    return (np.abs(im[..., 0] - col[0]) <= tol) & (np.abs(im[..., 1] - col[1]) <= tol) & (np.abs(im[..., 2] - col[2]) <= tol)
def traffic_lights(im):
    """The first red, yellow, green triple on one line (left to right), as three bounding boxes, or None."""
    sub = im[30:610]
    reds = clusters(colour_mask(sub, (255, 95, 87))); yels = clusters(colour_mask(sub, (254, 188, 46))); grns = clusters(colour_mask(sub, (40, 200, 64)))
    for r in sorted(reds, key=lambda b: (b[2], b[0])):
        cy = (r[2] + r[3]) / 2.0; rx = (r[0] + r[1]) / 2.0
        for y in yels:
            if abs((y[2] + y[3]) / 2.0 - cy) <= 3 and 14 <= (y[0] + y[1]) / 2.0 - rx <= 34:
                for g in grns:
                    if abs((g[2] + g[3]) / 2.0 - cy) <= 3 and 14 <= (g[0] + g[1]) / 2.0 - (y[0] + y[1]) / 2.0 <= 34:
                        return [(b[0], b[1], b[2] + 30, b[3] + 30) for b in (r, y, g)]
    return None
for n, what in (("glass-files", "AVYX Files (Dark)"), ("light-files", "AVYX Files (Light)"), ("glass-store", "AVYX Store (Dark)"), ("light-store", "AVYX Store (Light)"),
                ("glass-frame-foot", "a program that gets its frame from the compositor (Dark)"), ("light-frame-foot", "a program that gets its frame from the compositor (Light)"),
                ("stock-frame-foot", "a program with the compositor's frame, stock compositor"),
                ("glass-frame-csd", "a GTK 4 program with its own title bar (Dark)"), ("light-frame-csd", "a GTK 4 program with its own title bar (Light)")):
    im = pic(n)
    if im is None:
        check("Window buttons: %s: screenshot exists" % what, False, "missing")
        continue
    t = traffic_lights(im)
    if t is None:
        check("Window buttons: %s: red, yellow and green buttons on one line, left to right" % what, False, "not found")
        continue
    wd = [b[1] - b[0] + 1 for b in t]
    check("Window buttons: %s: red, yellow, green, round, 8 to 16 px" % what, all(8 <= x <= 16 for x in wd), "widths %s at x=%d,y=%d" % (wd, t[0][0], t[0][2]))
    if n in ("glass-files", "light-files", "glass-store", "light-store"):
        xl, yt, yb = t[0][0], t[0][2], t[0][3]
        band = im[max(yt - 2, 0):yb + 3, max(xl - 20, 0):max(xl - 2, 1)]
        # a copy of the button has the button's own red; the backdrop can be reddish too (the bridge of the wallpaper), so
        # only that red counts
        red = colour_mask(band, (255, 95, 87), 28)
check("Glass: %s: no copy of the red button at the rim of the glass" % what, int(red.sum()) <= 3, "%d red pixels left of the button" % int(red.sum()))
# the pointer on the close button: a symbol shows in it, the button stays round, and nothing grey is drawn around it
def hover_check(base, hov, what):
    a, b = pic(base), pic(hov)
    if a is None or b is None:
        check("Window buttons, pointer over the close button: %s: screenshots exist" % what, False, "missing: %s" % ", ".join(n for n, x in ((base, a), (hov, b)) if x is None))
        return
    t = traffic_lights(a)
    if t is None:
        return   # reported by the check above
    ix, iy = int(round((t[0][0] + t[0][1]) / 2.0)), int(round((t[0][2] + t[0][3]) / 2.0))
    # the four corners of the button's square (outside the round button) must look the same with and without the pointer on it
    # (the bar can show the wallpaper through its glass, so the bar colour itself cannot be the reference)
    worst = max(int(np.abs(b[iy + dy, ix + dx].astype(int) - a[iy + dy, ix + dx].astype(int)).max()) for dy in (-5, 5) for dx in (-5, 5))
    check("Window buttons, pointer over the close button: %s: no grey square around the round button" % what, worst <= 12, "largest corner change %d with the pointer on the button (at most 12)" % worst)
    box_a, box_b = a[iy - 6:iy + 7, ix - 6:ix + 7].astype(int), b[iy - 6:iy + 7, ix - 6:ix + 7].astype(int)
    d = float(np.abs(box_a - box_b).mean())
    check("Window buttons, pointer over the close button: %s: a symbol shows in the button" % what, d >= 4.0, "mean change inside the button %.1f" % d)
    reds = [c for c in clusters(colour_mask(b[iy - 12:iy + 13, ix - 12:ix + 13], (255, 95, 87), 60), 30, 400)]
    w_h = [(c[1] - c[0] + 1, c[3] - c[2] + 1) for c in reds]
    ok = bool(w_h) and any(8 <= w <= 16 and 8 <= h <= 16 and abs(w - h) <= 2 for w, h in w_h)
    check("Window buttons, pointer over the close button: %s: still round" % what, ok, "sizes %s" % w_h)
for base, hov, what in (("glass-frame-foot", "glass-hover-foot", "compositor frame (Dark)"), ("light-frame-foot", "light-hover-foot", "compositor frame (Light)"),
                        ("glass-frame-csd", "glass-hover-csd", "GTK program with its own title bar (Dark)"), ("light-frame-csd", "light-hover-csd", "GTK program with its own title bar (Light)"),
                        ("glass-files", "glass-hover-files", "AVYX Files (Dark)"), ("light-files", "light-hover-files", "AVYX Files (Light)")):
    hover_check(base, hov, what)
# the Dock: its translucent plate lies behind the icons, so that the icons keep their colours (the plate used to veil them;
# the most colourful fifth of an icon's pixels had a saturation of 0.55 in Light under the plate, 0.85 without it)
from PIL import Image as _Img
def top_sat(im, box):
    x0, y0, x1, y1 = box
    hsv = np.array(_Img.fromarray(im[y0:y1, x0:x1].astype("uint8")).convert("HSV")).astype(float) / 255.0
    sat, val = hsv[..., 1], hsv[..., 2]
    sel = sat[val > 0.5]
    if sel.size < 20:
        return 0.0
    return float(np.sort(sel)[-max(1, int(0.2 * sel.size)):].mean())
for n, what in (("glass-desktop", "Dark"), ("light-desktop", "Light")):
    im = pic(n)
    if im is None or im.shape[0] < 700:
        check("Dock: the icons keep their colours (%s)" % what, False, "screenshot missing")
        continue
    sm, sf = top_sat(im, (742, 668, 784, 708)), top_sat(im, (385, 668, 427, 708))
    check("Dock: the icons keep their colours, the plate does not veil them (%s)" % what, min(sm, sf) >= 0.72, "colour strength of the Music icon %.2f, of the Finder icon %.2f (at least 0.72)" % (sm, sf))
rc_g, rc_l = textfile("glass-rc.xml"), textfile("light-rc.xml")
check("Window frame: the Dark session uses the dark frame theme, the Light one the light theme", "<name>AVYX-Dark</name>" in rc_g and "<name>AVYX</name>" in rc_l, "dark %s, light %s" % ("AVYX-Dark" in rc_g, "<name>AVYX</name>" in rc_l))
check("Window frame: the buttons are on the left (close, minimise, zoom)", "<layout>close,iconify,max:</layout>" in rc_l, "")
check("Glass: the redraw margin around glass surfaces is large enough for the refraction", "<passes>2</passes><radius>3</radius>" in rc_g.replace(" ", ""), "")
gcss = textfile("light-gtk4-css.txt")
check("Window buttons: the shell wrote the traffic-light style sheet for GTK 4 programs", "AVYX window buttons" in gcss and "#ff5f57" in gcss, gcss.strip()[:60])
check("Window buttons: GTK settings put the buttons on the left", "gtk-decoration-layout=close,minimize,maximize:" in textfile("light-gtk4-settings.txt"), "")
# Lock Screen: the settings page exists and opened; the idle timer runs and the screen locks by itself
lp = pic("light-settings-lock")
check("Lock Screen: the settings page opened and drew (no crash)", lp is not None and float(lp.std()) > 12 and "panicked" not in textfile("light-settings-lock.log.head"), "see light-settings-lock.png; log: %s" % textfile("light-settings-lock.log.head").strip()[:100])
sw = textfile("light-swayidle.txt")
check("Lock Screen: the idle timer (swayidle) runs with the chosen time", "swayidle" in sw and "timeout 6" in sw, sw.strip()[:120])
lk, dk = pic("light-idle-locked"), pic("light-desktop")
if lk is not None and dk is not None:
    h, w = lk.shape[:2]
    dock_d = float(np.abs(lk[int(h * 0.84):, int(w * 0.2):int(w * 0.8)] - dk[int(h * 0.84):, int(w * 0.2):int(w * 0.8)]).mean())
    check("Lock Screen: the screen locked by itself after the idle time", dock_d > 4.0, "the dock area changed by %.1f (the lock screen covers it)" % dock_d)
else:
    check("Lock Screen: the idle-lock screenshot exists", False, "missing")
# AVYX Glass in the style sheet: the surfaces of windows are translucent in both appearances (alpha under 0.8)
import re
theme = open(os.path.join(os.environ.get("REPO", "."), "rust/crates/avyx-ui/src/theme.rs"), errors="ignore").read()
for tok in ("win", "side", "group", "menu"):
    alphas = [float(a) for a in re.findall(r'\("%s", "rgba\([^)]*,\s*([0-9.]+)\)"\)' % tok, theme)]
    check("Glass: the '%s' surface is translucent in Light and in Dark" % tok, len(alphas) == 2 and all(a < 0.8 for a in alphas), "alpha %s" % alphas)
# Motion: the launcher is half transparent right after it opens and again while it closes, and solid in between
import numpy as np
le, lf, lc = shot("glass", "launcher-early"), shot("glass", "launcher"), shot("glass", "launcher-closing")
if le is None or lf is None or lc is None:
    check("Motion: the launcher fades in and out", False, "missing screenshots")
else:
    d_open = float(np.abs(le.astype(int) - lf.astype(int)).mean())
    d_close = float(np.abs(lc.astype(int) - lf.astype(int)).mean())
    check("Motion: the launcher fades in (the first photograph differs from the settled one)", d_open > 1.0, "mean difference %.2f" % d_open)
    check("Motion: the launcher fades out (a photograph while it closes differs from the settled one)", d_close > 1.0, "mean difference %.2f" % d_close)
# Light and Dark: the same session in both appearances; the light one is clearly lighter, windows are light, the accent is blue
def lum(a):
    return float((a[..., 0] * 0.2126 + a[..., 1] * 0.7152 + a[..., 2] * 0.0722).mean())
for name in ("desktop", "settings-wallpaper", "files", "launcher", "panel-volume", "store"):
    d, l = shot("glass", name), shot("light", name)
    if d is None or l is None:
        check("Light and Dark: [%s] screenshots exist" % name, False, "missing")
        continue
    check("Light and Dark: [%s] the light appearance is lighter" % name, lum(l) > lum(d) + 15, "light %.0f, dark %.0f" % (lum(l), lum(d)))
sd, sl = shot("glass", "settings-wallpaper"), shot("light", "settings-wallpaper")
if sd is not None and sl is not None:
    h, w = sl.shape[:2]
    mid = lambda a: a[int(h * 0.3):int(h * 0.7), int(w * 0.35):int(w * 0.65)]
    # The page is a translucent AVYX Glass surface (alpha under 0.7), so its brightness depends on what is behind it: the check compares the two
    # appearances with each other (the light page must be much lighter than the dark one) instead of asking for an opaque white page.
    check("Light and Dark: the Settings page is light in Light and dark in Dark", lum(mid(sl)) > lum(mid(sd)) + 60 and lum(mid(sl)) > 100 and lum(mid(sd)) < 110, "light %.0f, dark %.0f" % (lum(mid(sl)), lum(mid(sd))))
    blue = (sl[..., 2] > 200) & (sl[..., 0] < 60) & (sl[..., 1] > 90) & (sl[..., 1] < 170)
    check("Light and Dark: the accent colour is blue", int(blue.sum()) >= 400, "%d accent pixels" % int(blue.sum()))
    orange = (sl[..., 0] > 230) & (sl[..., 1] > 110) & (sl[..., 1] < 170) & (sl[..., 2] < 60)
    check("Light and Dark: no orange accent is left in Settings", int(orange.sum()) < 400, "%d orange pixels" % int(orange.sum()))
# Search or Ask: the capsule under the menu bar is there, goes away with the setting, and the launcher shows its answer line
pon, poff, pfl = shot("glass", "pill-on"), shot("glass", "pill-off"), shot("glass", "pill-flash")
if pon is None or poff is None:
    check("Search or Ask: screenshots exist", False, "missing")
else:
    h, w = pon.shape[:2]
    def cap(a):
        return a[int(h * 0.03):int(h * 0.10), int(w * 0.34):int(w * 0.66)]
    cpx = int((np.abs(cap(pon) - cap(poff)).mean(axis=2) > 6).sum())
    check("Search or Ask: the capsule is drawn under the menu bar and the setting removes it", cpx >= 300, "%d pixels differ between capsule on and off" % cpx)
    # (the left 55% of the bar: the clock and the status icons at the right change when a minute passes between the two pictures)
    bar_same = float(np.abs(pon[0:int(h * 0.03), 0:int(w * 0.55)] - poff[0:int(h * 0.03), 0:int(w * 0.55)]).mean())
    check("Search or Ask: the menu bar does not change with the capsule", bar_same < 2.0, "menu bar change %.2f" % bar_same)
    if pfl is not None:
        fpx = int((np.abs(cap(pfl) - cap(pon)).mean(axis=2) > 6).sum())
        check("Search or Ask: a quick action is shown on the capsule", fpx >= 150, "%d pixels differ" % fpx)
lau = shot("glass", "launcher")
for n in ("ask-calc", "ask-web", "ask-run"):
    a = shot("glass", n)
    if a is None or lau is None:
        check("Search or Ask: [%s] screenshot exists" % n, False, "missing")
        continue
    hh, ww = a.shape[:2]
    reg = (slice(int(hh * 0.08), int(hh * 0.30)), slice(int(ww * 0.25), int(ww * 0.75)))
    cpx = int((np.abs(a[reg] - lau[reg]).mean(axis=2) > 6).sum())
    check("Search or Ask: [%s] the launcher shows an answer line" % n, cpx >= 400, "%d pixels differ from the empty launcher" % cpx)
# Files: "Show Hidden Files" called over D-Bus must change the window
fa, fb = shot("glass", "files"), shot("glass", "files-hidden")
if fa is not None and fb is not None:
    ch = int((np.abs(fa - fb).mean(axis=2) > 6).sum())
    check("menu action over D-Bus (Files: Show Hidden Files) changes the window", ch >= 100, "%d pixels changed" % ch)
for n in ("pill-on", "ask-calc", "ask-web", "ask-run", "menu-avyx", "panel-volume", "panel-brightness", "panel-bluetooth", "panel-notifications", "files-menu", "settings-firewall", "settings-encryption"):
    print("INFO  screenshot %s: %s" % (n, "present" if shot("glass", n) is not None else "MISSING"))
def read(n):
    p = os.path.join(out, n)
    return open(p, errors="ignore").read().strip() if os.path.exists(p) else ""
check("the session started the AVYX compositor and kept it (no fallback)", read("glass-compositor.txt") == "glass", "marker: '%s'" % read("glass-compositor.txt"))
check("the reference session used no glass", read("stock-compositor.txt") == "stock", "marker: '%s'" % read("stock-compositor.txt"))
print("OVERALL: " + ("PASS" if ok else "FAIL"))
PY
