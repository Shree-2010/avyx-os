#!/usr/bin/env bash
# Usage: run_lab.sh OUTDIR   (inside the glass-lab CI job; labwc fork + glass_client are already built)
# Proves, with screenshots and numbers, whether the compositor renders a LIVE material behind a panel:
#   1. the same panel with no effect / blur / liquid over the same window  -> detail behind it must drop with blur
#   2. the window behind is moved (compositor MoveTo)                      -> what is seen through the glass must change
set -u
OUT="$(realpath "$1")"; mkdir -p "$OUT"
HERE="$(cd "$(dirname "$0")" && pwd)"
export XDG_RUNTIME_DIR="$(mktemp -d)"; chmod 700 "$XDG_RUNTIME_DIR"
export WLR_BACKENDS=headless WLR_LIBINPUT_NO_DEVICES=1 WLR_RENDERER=gles2
CFG="$(mktemp -d)"; cp "$HERE/rc.xml" "$CFG/rc.xml"

labwc -C "$CFG" >"$OUT/labwc.log" 2>&1 &
LPID=$!
for i in $(seq 1 50); do ls "$XDG_RUNTIME_DIR"/wayland-* >/dev/null 2>&1 && break; sleep 0.2; done
export WAYLAND_DISPLAY="$(basename "$(ls "$XDG_RUNTIME_DIR"/wayland-* | grep -v lock | head -1)")"
echo "display: $WAYLAND_DISPLAY"; sleep 1
shot() { grim "$OUT/$1.png" 2>>"$OUT/grim.log"; echo "shot $1"; }
key() { wtype "$@" 2>>"$OUT/wtype.log"; }

glass_client back >"$OUT/back.log" 2>&1 &
BPID=$!
sleep 2
shot 00-backdrop-only

for mode in none blur liquid; do
    glass_client glass $mode >"$OUT/glass-$mode.log" 2>&1 &
    GPID=$!
    sleep 2.5
    shot "10-$mode"
    if [ "$mode" = liquid ]; then
        key -M logo -k 2 -m logo          # compositor MoveTo: the window behind the glass jumps away
        sleep 2
        shot "11-liquid-after-window-moved"
        key -M logo -k 1 -m logo          # and back
        sleep 2
        shot "12-liquid-window-back"
    fi
    kill $GPID 2>/dev/null; sleep 0.5
done

kill $BPID 2>/dev/null; kill $LPID 2>/dev/null
echo "--- labwc log (tail)"; tail -15 "$OUT/labwc.log"
python3 "$HERE/measure.py" "$OUT" | tee "$OUT/RESULT.txt"
