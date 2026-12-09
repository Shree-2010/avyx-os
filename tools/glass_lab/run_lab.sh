#!/usr/bin/env bash
# Usage: run_lab.sh OUTDIR   (inside the glass-lab container; compositor and glass_client are already built)
# One compositor session per config. In each: the same translucent panel over the same busy window, with no effect
# and with the effect, so the screenshots can be compared pixel by pixel.
set -u
OUT="$(realpath "$1")"; mkdir -p "$OUT"
HERE="$(cd "$(dirname "$0")" && pwd)"
export XDG_RUNTIME_DIR="$(mktemp -d)"; chmod 700 "$XDG_RUNTIME_DIR"
export WLR_HEADLESS_OUTPUTS=1 WLR_BACKENDS=headless WLR_LIBINPUT_NO_DEVICES=1 WLR_RENDERER=gles2 WLR_RENDERER_ALLOW_SOFTWARE=1
# The virtual device (vgem) has no hardware driver: Mesa's software rasteriser has to allocate its buffers as "dumb" buffers,
# which a render node refuses, so the lab points the renderer at the primary node of the same device (minor = render minor - 128).
if ls /dev/dri/renderD* >/dev/null 2>&1; then
    rn="$(ls /dev/dri/renderD* | head -1)"; minor=$(( ${rn##*renderD} - 128 ))
    if [ -e "/dev/dri/card$minor" ]; then export WLR_RENDER_DRM_DEVICE="/dev/dri/card$minor"; else export WLR_RENDER_DRM_DEVICE="$rn"; fi
fi
echo "render device: ${WLR_RENDER_DRM_DEVICE:-none}"

session() {   # session NAME RC
    local name="$1" rc="$2"
    local cfg; cfg="$(mktemp -d)"
    cp "$HERE/$rc" "$cfg/rc.xml"; cp "$HERE/avyx-liquid.frag" "$cfg/"
    rm -f "$XDG_RUNTIME_DIR"/wayland-*
    # the software device has no hardware driver: try the Mesa software drivers in turn until the compositor survives
    local variant
    for variant in "" "MESA_LOADER_DRIVER_OVERRIDE=kms_swrast" "MESA_LOADER_DRIVER_OVERRIDE=swrast" "GALLIUM_DRIVER=llvmpipe MESA_LOADER_DRIVER_OVERRIDE=kms_swrast"; do
        rm -f "$XDG_RUNTIME_DIR"/wayland-*
        env $variant labwc -d -C "$cfg" >"$OUT/$name-labwc.log" 2>&1 &
        LPID=$!
        for i in $(seq 1 40); do ls "$XDG_RUNTIME_DIR"/wayland-[0-9] >/dev/null 2>&1 && break; sleep 0.2; done
        sleep 1.5
        if kill -0 $LPID 2>/dev/null && ls "$XDG_RUNTIME_DIR"/wayland-[0-9] >/dev/null 2>&1; then echo "[$name] compositor up with env: '${variant:-default}'"; break; fi
        echo "[$name] compositor did not survive with env '${variant:-default}': $(grep -E 'ERROR|libEGL|MESA' "$OUT/$name-labwc.log" | head -3 | tr '\n' '|')"
        kill $LPID 2>/dev/null; wait $LPID 2>/dev/null
        cp "$OUT/$name-labwc.log" "$OUT/$name-labwc-failed-${variant//[^A-Za-z0-9]/_}.log" 2>/dev/null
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
