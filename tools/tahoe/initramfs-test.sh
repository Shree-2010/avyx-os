#!/bin/bash
# Runs in a debian:trixie container: what does installing KDE from Debian testing (config/desktops.conf, as the AVYX installer does)
# change in the base system, and does the initramfs that is built afterwards still contain what is needed to find the root disk?
MODE=${MODE:-plain}   # plain | A (also take initramfs-tools from testing) | B (keep systemd and udev on Debian 13)
OUT=${OUT:-/out}/$MODE
mkdir -p "$OUT"
exec > >(tee "$OUT/initramfs.log") 2>&1
export DEBIAN_FRONTEND=noninteractive
echo "== start $(date -u +%FT%TZ)"
sed -i 's/^Components: main$/Components: main contrib non-free non-free-firmware/' /etc/apt/sources.list.d/debian.sources 2>/dev/null
apt-get update -qq
apt-get install -y -qq --no-install-recommends linux-image-amd64 initramfs-tools udev systemd systemd-sysv kmod dbus cpio zstd binutils ca-certificates >/dev/null 2>"$OUT/apt-base.err" || tail -5 "$OUT/apt-base.err"
update-initramfs -c -k all 2>&1 | tail -3
dpkg-query -W -f='${Package} ${Version}\n' | sort > "$OUT/pkgs-before.txt"
K0=$(ls /lib/modules | head -1)
sh -x /usr/sbin/mkinitramfs -o /tmp/trace-before.img "$K0" > "$OUT/trace-before.txt" 2>&1
sed -n '/^auto_add_modules/,/^}/p' /usr/share/initramfs-tools/hook-functions > "$OUT/auto_add_modules.sh"
I=$(ls /boot/initrd.img-* | head -1); echo "initrd: $I"
lsinitramfs "$I" | sort > "$OUT/initrd-before.txt"; wc -l "$OUT/initrd-before.txt"
cat > /etc/apt/sources.list.d/avyx-forky.sources <<'SRC'
Types: deb
URIs: http://deb.debian.org/debian
Suites: forky
Components: main
Signed-By: /usr/share/keyrings/debian-archive-keyring.gpg
SRC
printf 'Package: *\nPin: release n=forky\nPin-Priority: 100\n' > /etc/apt/preferences.d/avyx-forky.pref
apt-get update -qq
case "$MODE" in
  B) printf 'Package: systemd systemd-* libsystemd* libudev1 udev libnss-systemd libpam-systemd\nPin: release n=forky\nPin-Priority: -1\n' > /etc/apt/preferences.d/avyx-hold-systemd.pref;;
esac
line=$(grep '^kde|' /work/config/desktops.conf); pkgs=$(echo "$line" | cut -d'|' -f7); suite=$(echo "$line" | cut -d'|' -f8)
[ "$MODE" = A ] && pkgs="$pkgs initramfs-tools initramfs-tools-core"
[ "$MODE" = G ] && pkgs="libc6 libc-bin"
echo "mode $MODE, kde packages: $pkgs  suite: $suite"
apt-get -s --no-install-recommends -t "$suite" install $pkgs > "$OUT/sim.txt" 2>&1
grep '^Inst ' "$OUT/sim.txt" | grep '\[' > "$OUT/upgrades.txt"; echo "upgrades of installed packages: $(wc -l < "$OUT/upgrades.txt")"; cut -c1-140 "$OUT/upgrades.txt" | head -60
apt-get -y --no-install-recommends -t "$suite" install $pkgs > "$OUT/install.txt" 2>&1; echo "install exit $?"; tail -3 "$OUT/install.txt" | cut -c1-200
dpkg-query -W -f='${Package} ${Version}\n' | sort > "$OUT/pkgs-after.txt"
echo "== changed versions of packages that were there before"
join <(sort "$OUT/pkgs-before.txt") <(sort "$OUT/pkgs-after.txt") | awk '$2!=$3 {print $1" "$2" -> "$3}' > "$OUT/changed.txt"; wc -l < "$OUT/changed.txt"
grep -E "^(udev|systemd|libsystemd|libudev|initramfs|kmod|libkmod|linux-image|libc6|cpio|zstd|dbus)" "$OUT/changed.txt"
echo "== initramfs config after the install"
grep -v '^#' /etc/initramfs-tools/initramfs.conf | grep -v '^$'; ls -la /etc/initramfs-tools/conf.d /usr/share/initramfs-tools/conf-hooks.d 2>&1 | head -20
for f in /etc/initramfs-tools/conf.d/* /usr/share/initramfs-tools/conf-hooks.d/*; do [ -f "$f" ] && { echo "-- $f"; grep -v '^#' "$f" | head -10; }; done
echo "== verbose rebuild"
update-initramfs -u -v -k all > "$OUT/verbose.txt" 2>&1; echo "exit $?"
grep -c "^Adding module" "$OUT/verbose.txt"; grep -n -i "warn\|error\|W:\|E:\|not found\|MODULES\|dep" "$OUT/verbose.txt" | cut -c1-200 | head -20
grep -n "ahci\|ata_piix\|libata" "$OUT/verbose.txt" | head -3
if [ "$MODE" = H ]; then
  echo "== AVYX fix: name the storage drivers"
  sh /work/config/includes.chroot_after_packages/usr/libexec/avyx-initramfs-storage; grep -v '^#' /etc/initramfs-tools/modules | tr '\n' ' '; echo
  update-initramfs -u -k all 2>&1 | tail -3
  L=$(lsinitramfs /boot/initrd.img-* ); echo "files: $(echo "$L" | wc -l)"
  for m in ahci ata_piix virtio_blk virtio_pci nvme sd_mod sr_mod usb-storage xhci_pci ext4; do echo "$m: $(echo "$L" | grep -c "/${m}.ko")"; done
  echo "$L" | grep -c "drivers/ata/"
fi
echo "== direct checks"
K=$(ls /lib/modules | head -1)
modinfo -k "$K" ahci 2>&1 | head -3
modprobe -S "$K" --show-depends ahci 2>&1 | head -4
xz -t /lib/modules/$K/kernel/drivers/ata/ahci.ko.xz && echo "xz ok"
mkdir -p /tmp/dr; /usr/lib/dracut/dracut-install -D /tmp/dr --kerneldir /lib/modules/$K -m ahci 2>&1 | tail -3; find /tmp/dr -name '*.ko*' | head -3
/usr/lib/dracut/dracut-install -D /tmp/dr --kerneldir /lib/modules/$K -v -s 'ata_scsi_ioctl|scsi_add_host' 2>&1 | head -5; find /tmp/dr -name '*.ko*' | wc -l
ldd /usr/lib/dracut/dracut-install | head -12
echo "== trace of mkinitramfs"
K=$(ls /lib/modules | head -1)
sh -x /usr/sbin/mkinitramfs -o /tmp/trace.img "$K" > "$OUT/trace.txt" 2>&1; echo "exit $?"
grep -n "auto_add_modules\|copy_modules_dir\|MODULES\|modules.dep\|depmod" "$OUT/trace.txt" | cut -c1-220 | head -40
echo "== is it kmod/libc? try the testing versions of kmod and the initramfs tools"
apt-get -y --no-install-recommends -t "$suite" install kmod libkmod2 initramfs-tools initramfs-tools-core initramfs-tools-bin klibc-utils > "$OUT/install-kmod.txt" 2>&1; echo "exit $?"; tail -2 "$OUT/install-kmod.txt" | cut -c1-160
dpkg-query -W -f='${Package} ${Version}\n' kmod libkmod2 initramfs-tools klibc-utils
update-initramfs -u -k all 2>&1 | tail -2
echo "ata drivers in the initramfs now: $(lsinitramfs /boot/initrd.img-* | grep -c 'drivers/ata/')   files: $(lsinitramfs /boot/initrd.img-* | wc -l)"
echo "== forcing MODULES=most"
MODULES=most update-initramfs -u -k all 2>&1 | tail -2
lsinitramfs /boot/initrd.img-* | grep -c "drivers/ata/"
echo "== initramfs after"
update-initramfs -u -k all 2>&1 | tail -8
I=$(ls /boot/initrd.img-* | head -1)
lsinitramfs "$I" | sort > "$OUT/initrd-after.txt"; wc -l "$OUT/initrd-after.txt"
echo "-- only before:"; comm -23 "$OUT/initrd-before.txt" "$OUT/initrd-after.txt" | head -40
echo "-- only after:"; comm -13 "$OUT/initrd-before.txt" "$OUT/initrd-after.txt" | head -40
echo "-- storage drivers in the new initramfs:"; grep -cE "drivers/ata/|ahci" "$OUT/initrd-after.txt"; grep -E "ahci.ko|virtio_blk|sd_mod|nvme.ko" "$OUT/initrd-after.txt" | head
echo "files before/after: $(wc -l < "$OUT/initrd-before.txt") / $(wc -l < "$OUT/initrd-after.txt")"
echo "== unpack and check the binaries"
rm -rf /tmp/irfs && mkdir /tmp/irfs && unmkinitramfs "$I" /tmp/irfs 2>&1 | tail -2
R=/tmp/irfs; [ -d /tmp/irfs/main ] && R=/tmp/irfs/main
for f in $(find "$R" -type f \( -path '*/bin/*' -o -path '*/sbin/*' -o -path '*/lib/systemd/*' -o -path '*/lib*/*.so*' \) 2>/dev/null | head -500); do
  if file -b "$f" 2>/dev/null | grep -q ELF; then
    miss=$(LD_LIBRARY_PATH="$R/usr/lib/x86_64-linux-gnu:$R/usr/lib:$R/lib/x86_64-linux-gnu:$R/lib:$R/usr/lib/systemd" ldd "$f" 2>&1 | grep -i "not found")
    [ -n "$miss" ] && echo "$f: $miss"
  fi
done | sed "s#$R##" | head -30
ls -la "$R/usr/lib/systemd" "$R/lib/systemd" 2>/dev/null | head -20
echo "== end $(date -u +%FT%TZ)"
