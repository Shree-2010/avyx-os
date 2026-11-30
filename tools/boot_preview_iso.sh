#!/bin/bash
# Rebuild an existing AVYX ISO with the current boot-menu files (BIOS syslinux + UEFI GRUB), without a Yocto build.
# Only used to look at the boot menus quickly in CI (boot-preview.yml); the real image gets the same files
# through meta-avyx/recipes-core/images/avyx-image.bb and meta-avyx/recipes-bsp/grub/grub-efi_%.bbappend.
#   usage: boot_preview_iso.sh BASE.iso OUT.iso
set -euo pipefail
base="$1"; out="$2"
repo="$(cd "$(dirname "$0")/.." && pwd)"
boot="$repo/meta-avyx/recipes-core/images/files/boot"
work="$(mktemp -d)"

xorriso -osirrox on -indev "$base" -extract / "$work/iso" 2>&1 | tail -3
chmod -R u+rwX "$work/iso"
rm -f "$work/iso/isolinux/boot.cat"
echo "--- base ISO"; ls -la "$work/iso" "$work/iso/EFI/BOOT" "$work/iso/isolinux"

# BIOS
install -m 0644 "$boot/isolinux.cfg" "$work/iso/isolinux/isolinux.cfg"
install -m 0644 "$boot/syslinux-splash.png" "$work/iso/isolinux/splash.png"

# UEFI: GRUB with the same module list as the Yocto grub-efi recipe (its default + our bbappend)
extra="$(sed -n 's/^GRUB_BUILDIN:append = "\(.*\)"/\1/p' "$repo/meta-avyx/recipes-bsp/grub/grub-efi_%.bbappend")"
mods="boot linux ext2 fat serial part_msdos part_gpt normal efi_gop iso9660 configfile search loadenv test $extra"
echo "--- grub modules: $mods"
cat > "$work/cfg" <<'CFG'
search --file --set=root --hint-efi=$cmdpath /EFI/BOOT/grub.cfg
set prefix=($root)/EFI/BOOT
CFG
efi="$(ls "$work/iso/EFI/BOOT" | grep -i '^bootx64\.efi$' | head -1)"
[ -n "$efi" ] || { echo "no bootx64.efi in the base ISO"; exit 1; }
if [ "${GRUB_FROM:-iso}" = ubuntu ]; then
    echo "--- using Ubuntu's GRUB build with the module list above"
    grub-mkimage -O x86_64-efi -p /EFI/BOOT -c "$work/cfg" -d /usr/lib/grub/x86_64-efi -o "$work/iso/EFI/BOOT/$efi" $mods
else
    echo "--- keeping the GRUB (BOOTX64.EFI) of the base ISO (the one Yocto built): $(ls -la "$work/iso/EFI/BOOT/$efi")"
fi
install -m 0644 "$boot/grub.cfg" "$boot/avyx-theme.txt" "$boot/avyx-bg.png" "$boot/avyx-sel_c.png" \
    "$boot"/avyx-*.pf2 "$work/iso/EFI/BOOT/"

# optional: put the current CI marker script into the root file system (fast Brave / lock-screen diagnosis without Yocto)
if [ "${PATCH_ROOTFS:-0}" = 1 ]; then
    echo "--- patching rootfs.img"
    sudo rm -rf "$work/rootfs"
    sudo unsquashfs -no-progress -d "$work/rootfs" "$work/iso/rootfs.img" > /dev/null
    sudo install -m 0755 "$repo/meta-avyx/recipes-avyx/avyx-session/files/avyx-boot-marker" "$work/rootfs/usr/libexec/avyx/avyx-boot-marker"
    sudo rm -f "$work/iso/rootfs.img"
    sudo mksquashfs "$work/rootfs" "$work/iso/rootfs.img" -comp zstd -Xcompression-level 3 -noappend -no-progress > /dev/null
    sudo rm -rf "$work/rootfs"
    sudo chown "$(id -u):$(id -g)" "$work/iso/rootfs.img"
fi

# efi.img: what UEFI firmware boots from the CD (BOOTX64.EFI + grub.cfg + theme + kernel + initrd), as poky builds it
mkdir -p "$work/efiroot"
cp -r "$work/iso/EFI" "$work/efiroot/"
cp "$work/iso/bzImage" "$work/efiroot/"
[ -f "$work/iso/initrd" ] && cp "$work/iso/initrd" "$work/efiroot/"
[ -f "$work/iso/startup.nsh" ] && cp "$work/iso/startup.nsh" "$work/efiroot/"
kb=$(( $(du -sk "$work/efiroot" | cut -f1) + 3072 ))
rm -f "$work/iso/efi.img"
mkfs.vfat -C -S 512 "$work/iso/efi.img" "$kb" > /dev/null
mcopy -s -i "$work/iso/efi.img" "$work/efiroot"/* ::/
rm -rf "$work/efiroot"

xorriso -as mkisofs -r -V AVYX_LIVE -o "$out" \
    -b isolinux/isolinux.bin -c isolinux/boot.cat -no-emul-boot -boot-load-size 4 -boot-info-table \
    -eltorito-alt-boot -e efi.img -no-emul-boot "$work/iso" 2>&1 | tail -4
ls -la "$out"
rm -rf "$work"
