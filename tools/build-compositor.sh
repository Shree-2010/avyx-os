#!/usr/bin/env bash
# Builds the AVYX compositor: a pinned labwc fork (wlroots 0.20 + SceneFX) that can draw a glass material behind
# surfaces. Runs as root in a debian:trixie container (the same base as the ISO).
#
#   build-compositor.sh ROOT
#
# installs ROOT/opt/avyx/compositor/bin/labwc (stripped, wlroots, SceneFX, libsfdo, pixman, libxkbcommon and libwayland
# are linked in statically) and ROOT/usr/share/doc/avyx-compositor/ (licences, the exact source revisions).
# AVYX_COMPOSITOR_PRE_SETUP may name a script that is run on the checkout before it is configured (used by the CI lab
# only; the image is built without it).
set -euo pipefail
ROOT="$(realpath -m "$1")"
LABWC_FORK="${LABWC_FORK:-https://github.com/singularityos-lab/labwc.git}"
LABWC_REV="${LABWC_REV:-56dbcff215f2af31afb9331e9523e2e2959dbcaa}"
WORK="${WORK:-/tmp/avyx-compositor-build}"
export DEBIAN_FRONTEND=noninteractive

apt-get update -qq
apt-get install -y -qq --no-install-recommends \
    git ca-certificates gcc g++ meson ninja-build pkgconf cmake scdoc gettext binutils \
    libwayland-dev libwayland-bin wayland-protocols libxkbcommon-dev libinput-dev libdrm-dev libgbm-dev \
    libpixman-1-dev libegl-dev libgles-dev libseat-dev libudev-dev libdisplay-info-dev libliftoff-dev hwdata \
    libxml2-dev liblzma-dev libglib2.0-dev libcairo2-dev libpango1.0-dev libpng-dev librsvg2-dev \
    bison flex xkb-data

rm -rf "$WORK"; mkdir -p "$WORK"
git clone -q "$LABWC_FORK" "$WORK/src"
git -C "$WORK/src" checkout -q "$LABWC_REV"

# Debian 13 has pixman 0.44 and wlroots 0.20 needs 0.46: build it as a bundled static subproject.
cat > "$WORK/src/subprojects/pixman.wrap" <<'WRAP'
[wrap-git]
url = https://gitlab.freedesktop.org/pixman/pixman.git
revision = pixman-0.46.4
depth = 1

[provide]
dependency_names = pixman-1
WRAP

# The one AVYX patch (MIT, like SceneFX): the glass material copies the backdrop as it is instead of taking the blurred
# one. SceneFX applies it after the patches of the labwc fork when it fetches itself (wrap diff_files).
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
cp "$HERE/compositor-patches/scenefx-avyx-clear-glass.patch" "$WORK/src/subprojects/packagefiles/"
grep -q '^diff_files = ' "$WORK/src/subprojects/scenefx.wrap" || { echo "scenefx.wrap has no diff_files line"; exit 1; }
sed -i 's/^diff_files = \(.*\)$/diff_files = \1, scenefx-avyx-clear-glass.patch/' "$WORK/src/subprojects/scenefx.wrap"
grep '^diff_files' "$WORK/src/subprojects/scenefx.wrap"

if [ -n "${AVYX_COMPOSITOR_PRE_SETUP:-}" ]; then
    echo "pre-setup hook: $AVYX_COMPOSITOR_PRE_SETUP"
    bash "$AVYX_COMPOSITOR_PRE_SETUP" "$WORK/src"
fi

# Hardening of the compiled code, the flags Debian's own packages are built with: stack protector, stack-clash protection, control-flow
# protection (IBT/SHSTK), checked libc calls, a position independent executable and full RELRO. tools/elf-check.sh measures the result on
# the finished program (the build of the image and the glass lab both fail when a property is missing). Warnings never fail this build:
# the checked libc calls add warnings (ignored results of read/write) that the upstream sources do not have with their own flags.
HARDEN_C="-fstack-protector-strong -fstack-clash-protection -fcf-protection=full -U_FORTIFY_SOURCE -D_FORTIFY_SOURCE=3"
export CFLAGS="${CFLAGS:-} $HARDEN_C" CXXFLAGS="${CXXFLAGS:-} $HARDEN_C"
export LDFLAGS="${LDFLAGS:-} -Wl,-z,relro -Wl,-z,now -Wl,-z,noexecstack"

meson setup "$WORK/build" "$WORK/src" -Dxwayland=disabled -Dman-pages=disabled -Dnls=disabled -Dlabnag=disabled \
    -Dsystemd-session=disabled --force-fallback-for=pixman-1 -Ddefault_library=static \
    --prefix=/opt/avyx/compositor --buildtype=release --strip -Db_lto=false -Db_pie=true -Dwerror=false >"$WORK/meson-setup.log" 2>&1 \
    || { tail -60 "$WORK/meson-setup.log"; exit 1; }
tail -22 "$WORK/meson-setup.log"
ninja -C "$WORK/build" >"$WORK/ninja.log" 2>&1 || { tail -80 "$WORK/ninja.log"; exit 1; }

install -d "$ROOT/opt/avyx/compositor/bin" "$ROOT/usr/share/doc/avyx-compositor"
install -m 0755 "$WORK/build/labwc" "$ROOT/opt/avyx/compositor/bin/labwc"
strip --strip-unneeded "$ROOT/opt/avyx/compositor/bin/labwc" || true

# licences and the exact corresponding sources
D="$ROOT/usr/share/doc/avyx-compositor"
cp "$WORK/src/LICENSE" "$D/LICENSE.labwc" 2>/dev/null || true
for sp in wlroots scenefx libsfdo; do
    f="$(ls "$WORK/src/subprojects/$sp"/LICENSE* "$WORK/src/subprojects/$sp"/COPYING* 2>/dev/null | head -1 || true)"
    [ -n "$f" ] && cp "$f" "$D/LICENSE.$sp" || true
done
{
    echo "AVYX compositor: labwc fork with a compositor-side glass material."
    echo "Source: $LABWC_FORK"
    echo "Revision: $LABWC_REV"
    echo
    echo "Bundled (linked statically), fetched by the build from the revisions below:"
    # every wrap of the tree, nested ones included (wlroots and SceneFX carry their own), and the commit that was fetched
    find "$WORK/src/subprojects" -name '*.wrap' | sort | while read -r w; do
        echo "--- ${w#"$WORK/src/"}"
        grep -E "^(url|revision|source_url|directory)" "$w" || true
    done
    echo
    echo "Commits actually fetched:"
    find "$WORK/src/subprojects" -maxdepth 2 -name .git | sort | while read -r g; do
        d="$(dirname "$g")"
        echo "${d#"$WORK/src/"} $(git -C "$d" rev-parse HEAD 2>/dev/null || echo unknown)"
    done
    echo
    echo "Patches applied by the build: the patches that the labwc fork itself carries in subprojects/packagefiles, plus one AVYX patch to SceneFX (tools/compositor-patches/scenefx-avyx-clear-glass.patch in https://github.com/Shree-2010/avyx-os): the glass material samples the backdrop without blur."
    echo "The AVYX refraction shader is loaded at run time from /usr/share/avyx/labwc/avyx-liquid.frag."
    echo "Licences: labwc GPL-2.0-only; wlroots, SceneFX, pixman, libxkbcommon, wayland MIT; libsfdo BSD-2-Clause."
} > "$D/SOURCE.txt"
# the dynamic libraries this binary needs from the system (for the image's package list)
ldd "$ROOT/opt/avyx/compositor/bin/labwc" | awk '/=> \//{print $3}' | while read -r lib; do dpkg -S "$(readlink -f "$lib")" 2>/dev/null | cut -d: -f1; done | sort -u > "$WORK/runtime-packages.txt" || true
cp "$WORK/runtime-packages.txt" "$D/runtime-packages.txt" || true
"$ROOT/opt/avyx/compositor/bin/labwc" --version || true
echo "compositor built: $ROOT/opt/avyx/compositor/bin/labwc"
