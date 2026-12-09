#!/bin/bash
# Builds the AVYX OS live ISO. Runs as root inside a debian:trixie container, repository mounted at /work.
# 1. builds every Rust program of AVYX (cargo, release, locked)  2. stages them into the live-build tree
# 3. runs live-build (Debian 13 packages + the staged AVYX files).
set -euxo pipefail
cd "$(dirname "$0")/.."

VER="${AVYX_VERSION:-27A1}"
export DEBIAN_FRONTEND=noninteractive
mkdir -p out build-logs

for f in /etc/apt/sources.list.d/debian.sources; do
  [ -f "$f" ] && sed -i 's/^Components: main$/Components: main contrib non-free non-free-firmware/' "$f"
done
apt-get update
apt-get install -y --no-install-recommends \
  live-build debootstrap squashfs-tools xorriso mtools dosfstools ca-certificates \
  grub-pc-bin grub-efi-amd64-bin syslinux syslinux-common syslinux-utils isolinux gnupg curl \
  cargo rustc pkg-config build-essential libgtk-4-dev libgtk4-layer-shell-dev libwayland-dev binutils

# ---------------------------------------------------------------- Rust programs
( cd rust && cargo build --release --workspace --locked 2>&1 | tee ../build-logs/cargo-build.log ) || \
( cd rust && cargo build --release --workspace 2>&1 | tee ../build-logs/cargo-build.log )
BIN=rust/target/release
OUT=config/includes.chroot_after_packages
mkdir -p "$OUT/usr/bin"
for b in avyx-shell avyx-ctl avyx-install avyx-session avyx-mark avyx-ci avyx-audit avyx-update avyx-browser avyx-wm \
         avyx-settings avyx-files avyx-editor avyx-calculator avyx-photos avyx-media avyx-screenshot avyx-installer avyx-monitor avyx-store; do
  [ -x "$BIN/$b" ] && install -m 0755 "$BIN/$b" "$OUT/usr/bin/$b" || echo "note: $b not built yet"
done
# measured hardening of the Rust binaries (PIE, RELRO, NX, stack protector are the toolchain defaults)
{
  for f in "$OUT"/usr/bin/avyx-*; do
    echo "== $(basename "$f")"; readelf -lW "$f" | grep -E 'GNU_RELRO|GNU_STACK' || true
    readelf -hW "$f" | grep -E 'Type:' || true
    readelf -dW "$f" | grep -E 'BIND_NOW|FLAGS' || true
  done
} > build-logs/elf-hardening.txt 2>&1 || true

# ---------------------------------------------------------------- data
mkdir -p "$OUT/usr/share" "$OUT/usr/share/icons"
cp -a data/share/avyx "$OUT/usr/share/"
rm -rf "$OUT/usr/share/icons/AVYX-Aura"; cp -a data/icons/AVYX-Aura "$OUT/usr/share/icons/"
mkdir -p "$OUT/etc"; printf '%s\n' "$VER" > "$OUT/etc/avyx-version"
mkdir -p "$OUT/usr/share/doc/avyx"
( cd data/icons/AVYX-Aura && find . -type f | sort | xargs sha256sum ) > "$OUT/usr/share/doc/avyx/aura-icons.sha256"

lb clean --purge || true
lb config \
  --mode debian \
  --distribution trixie \
  --architectures amd64 \
  --binary-images iso-hybrid \
  --bootloaders "grub-efi,syslinux" \
  --linux-flavours amd64 \
  --archive-areas "main contrib non-free non-free-firmware" \
  --apt-recommends false \
  --apt-indices false \
  --debian-installer none \
  --memtest none \
  --win32-loader false \
  --security true --updates true --backports false \
  --image-name avyx-os \
  --iso-application "AVYX OS" \
  --iso-publisher "AVYX; https://github.com/Shree-2010/avyx-os" \
  --iso-volume "AVYX_OS" \
  --chroot-squashfs-compression-type zstd \
  --chroot-squashfs-compression-level 19 \
  --bootappend-live "boot=live components quiet splash noeject username=avyx hostname=avyx locales=en_US.UTF-8 timezone=Asia/Kolkata keyboard-layouts=us plymouth.ignore-serial-consoles console=ttyS0,115200 console=tty0 slab_nomerge init_on_alloc=1 init_on_free=1 page_alloc.shuffle=1 randomize_kstack_offset=on vsyscall=none debugfs=off lockdown=integrity"

bash tools/brand-bootloaders.sh 2>&1 | tee build-logs/bootloaders.log
bash tools/filter-packages.sh build-logs/dropped-packages.txt config/package-lists/*.list.chroot

echo "== effective package list =="
cat config/package-lists/*.list.chroot | grep -v '^#' | tr ' ' '\n' | sort -u | tee build-logs/package-list.txt | wc -l

set +e
lb build 2>&1 | tee build-logs/lb-build.log
rc=${PIPESTATUS[0]}
set -e
if [ "$rc" -ne 0 ]; then
  echo "lb build failed with exit code $rc"
  tail -n 80 build-logs/lb-build.log || true
  exit "$rc"
fi

iso="$(ls -1 ./*.iso | head -n1)"
final="out/AVYX-OS-${VER}-amd64.iso"
mv "$iso" "$final"
( cd out && sha256sum "$(basename "$final")" > "$(basename "$final").sha256" )
ls -l out
cp -f build-logs/dropped-packages.txt out/ || true
ls ./*.packages >/dev/null 2>&1 && cp -f ./*.packages out/packages.txt || true
# what Python (if any) the image carries: AVYX's own programs are Rust
chroot_py="$(ls chroot/usr/bin/python3* 2>/dev/null | head -3 | tr '\n' ' ' || true)" || chroot_py=""
echo "python in image: ${chroot_py:-none}" > build-logs/python-in-image.txt
grep -E '^(Package: python3|Package: libpython3)' chroot/var/lib/dpkg/status | sort -u >> build-logs/python-in-image.txt || true
gzip -9 -k build-logs/lb-build.log && mv build-logs/lb-build.log.gz out/ || true
if [ -n "${HOST_UID:-}" ]; then chown -R "${HOST_UID}:${HOST_GID:-$HOST_UID}" out build-logs config || true; fi
echo "BUILD OK: $final"
