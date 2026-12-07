#!/usr/bin/env bash
# Lab only. Sourced by run_lab.sh and shell_in_glass.sh.
#
# The CI machine has a virtual GPU of its own (hyperv/virtio/bochs...) next to the "vgem" device the workflow loads, and
# which of them is card0 or card1 differs from one runner to the next. Mesa's software rasteriser has to allocate its
# buffers as dumb buffers, which only a modesetting primary node accepts (a render node refuses). So the candidates are
# listed with the nodes of a real driver first, the vgem one after them, the render nodes last, and the lab uses the first
# one on which the compositor actually survives.
dri_driver() {   # dri_driver /dev/dri/cardN -> kernel driver name, empty when unknown
    local n; n="$(basename "$1")"
    sed -n 's/^DRIVER=//p' "/sys/class/drm/$n/device/uevent" 2>/dev/null | head -1
}
dri_candidates() {
    local c d real=() virt=()
    for c in /dev/dri/card*; do
        [ -e "$c" ] || continue
        d="$(dri_driver "$c")"
        if [ -n "$d" ] && [ "$d" != vgem ]; then real+=("$c"); else virt+=("$c"); fi
    done
    printf '%s\n' "${real[@]:-}" "${virt[@]:-}" /dev/dri/renderD* 2>/dev/null | grep -E '^/dev/dri/' || true
}
dri_describe() {
    local c
    for c in /dev/dri/card* /dev/dri/renderD*; do
        [ -e "$c" ] && echo "$c driver='$(dri_driver "$c")' $(stat -c '%A %U:%G' "$c")"
    done
}
