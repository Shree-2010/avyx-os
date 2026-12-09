#!/usr/bin/env bash
# Usage: run_lab.sh OUTDIR   (inside the glass-lab container; compositor and glass_client are already built)
# One compositor session per config. In each: the same translucent panel over the same busy window, with no effect
# and with the effect, so the screenshots can be compared pixel by pixel.
set -u
OUT="$(realpath "$1")"; mkdir -p "$OUT"
HERE="$(cd "$(dirname "$0")" && pwd)"
export XDG_RUNTIME_DIR="$(mktemp -d)"; chmod 700 "$XDG_RUNTIME_DIR"
export WLR_HEADLESS_OUTPUTS=1 WLR_BACKENDS=headless WLR_LIBINPUT_NO_DEVICES=1 WLR_RENDERER=gles2 WLR_RENDERER_ALLOW_SOFTWARE=1
# Which DRM node the software renderer can use differs between CI machines (see dri.sh): every candidate is tried in turn.
. "$HERE/dri.sh"
mapfile -t DEVICES < <(dri_candidates)
echo "DRM nodes:"; dri_describe
echo "candidates: ${DEVICES[*]:-none}"
[ ${#DEVICES[@]} -gt 0 ] || DEVICES=("")

session() {   # session NAME RC
    local name="$1" rc="$2"
    local cfg; cfg="$(mktemp -d)"
    cp "$HERE/$rc" "$cfg/rc.xml"; cp "$HERE/avyx-liquid.frag" "$cfg/"
    rm -f "$XDG_RUNTIME_DIR"/wayland-*
    # the software device has no hardware driver: try the Mesa software drivers in turn until the compositor survives
    local variant dev ok=0
    for dev in "${DEVICES[@]}"; do
      for variant in "" "MESA_LOADER_DRIVER_OVERRIDE=kms_swrast" "MESA_LOADER_DRIVER_OVERRIDE=swrast" "GALLIUM_DRIVER=llvmpipe MESA_LOADER_DRIVER_OVERRIDE=kms_swrast"; do
        rm -f "$XDG_RUNTIME_DIR"/wayland-*
        if [ -n "$dev" ]; then export WLR_RENDER_DRM_DEVICE="$dev"; else unset WLR_RENDER_DRM_DEVICE; fi
        env $variant labwc -d -C "$cfg" >"$OUT/$name-labwc.log" 2>&1 &
        LPID=$!
        for i in $(seq 1 40); do ls "$XDG_RUNTIME_DIR"/wayland-[0-9] >/dev/null 2>&1 && break; sleep 0.2; done
        sleep 1.5
        if kill -0 $LPID 2>/dev/null && ls "$XDG_RUNTIME_DIR"/wayland-[0-9] >/dev/null 2>&1 && ! grep -q "Failed to allocate buffer\|failed test" "$OUT/$name-labwc.log"; then
            echo "[$name] compositor up on '${dev:-default}' with env: '${variant:-default}'"
            echo "$dev" > "$OUT/working-device.txt"; echo "$variant" > "$OUT/working-variant.txt"
            ok=1; break 2
        fi
        echo "[$name] compositor not usable on '${dev:-default}' with env '${variant:-default}': $(grep -E 'ERROR|libEGL|MESA' "$OUT/$name-labwc.log" | head -3 | tr '\n' '|')"
        kill $LPID 2>/dev/null; wait $LPID 2>/dev/null
        cp "$OUT/$name-labwc.log" "$OUT/$name-labwc-failed-$(basename "${dev:-none}")-${variant//[^A-Za-z0-9]/_}.log" 2>/dev/null
      done
    done
    export WAYLAND_DISPLAY="$(basename "$(ls "$XDG_RUNTIME_DIR"/wayland-[0-9] 2>/dev/null | head -1)")"
    echo "[$name] display: ${WAYLAND_DISPLAY:-none}"
    sleep 1
    shot() { grim "$OUT/$name-$1.png" 2>>"$OUT/grim.log"; echo "[$name] shot $1"; }
    glass_client back >"$OUT/$name-back.log" 2>&1 & BPID=$!
    sleep 2; shot 00-backdrop
    one() {   # one TAG MODE STRENGTH W H R
        glass_client glass "$2" "$3" "$4" "$5" "$6" >"$OUT/$name-glass-$1.log" 2>&1 & GPID=$!
        sleep 2.5; shot "$1"
        if [ "${7:-}" = move ]; then
            wtype -M logo -k 2 -m logo 2>>"$OUT/wtype.log"; sleep 2; shot "$1-moved"
            wtype -M logo -k 1 -m logo 2>>"$OUT/wtype.log"; sleep 2; shot "$1-back"
        fi
        kill $GPID 2>/dev/null; sleep 0.6
    }
    one panel-none  none   100 560 240 44
    one dock-none   none   100 640 84 28
    if [ "$name" = default ]; then
        one panel-blur   blur   100 560 240 44
        one panel-liquid liquid 100 560 240 44 move
    else
        one panel-liquid liquid 100 560 240 44 move
        one dock-liquid  liquid 100 640 84 28
    fi
    kill $BPID 2>/dev/null; kill $LPID 2>/dev/null; wait 2>/dev/null
    echo "--- [$name] labwc log (tail)"; grep -E "GL |renderer|liquid|shader|ERROR|blur|effect" "$OUT/$name-labwc.log" | head -20
}

session default rc-default.xml
session avyx0   rc-avyx0.xml
session avyx1   rc-avyx1.xml
python3 "$HERE/measure.py" "$OUT" | tee "$OUT/RESULT.txt"
