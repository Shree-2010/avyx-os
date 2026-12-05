SUMMARY = "AVYX OS: live/installable desktop image (labwc + AVYX shell)"
LICENSE = "MIT"

inherit core-image

IMAGE_FEATURES += "splash"
IMAGE_INSTALL = " \
    packagegroup-avyx-base \
    packagegroup-avyx-desktop \
"

# ISO (hybrid BIOS+UEFI): rootfs is a compressed squashfs, RAM overlay added by the initramfs
IMAGE_FSTYPES = "iso"
LIVE_ROOTFS_TYPE = "squashfs-zst"
INITRD_IMAGE_LIVE = "avyx-initramfs"
LABELS_LIVE = "boot"
ROOT_LIVE = "root=/dev/ram0"
APPEND = "ro quiet splash loglevel=3 vt.global_cursor_default=0 console=tty0 console=ttyS0,115200"
GRUB_TIMEOUT = "3"
SYSLINUX_TIMEOUT = "30"
BOOTIMG_VOLUME_ID = "AVYX_LIVE"
EFI_PROVIDER = "grub-efi"

IMAGE_ROOTFS_EXTRA_SPACE = "0"
IMAGE_NAME_SUFFIX = ""
IMAGE_LINGUAS = "en-us en-gb"

# Live user (autologin) and root: password-less for the live session only
inherit extrausers
EXTRA_USERS_PARAMS = " \
    groupadd -f wheel; \
    groupadd -f render; \
    groupadd -f input; \
    groupadd -f plugdev; \
    useradd -m -s /bin/bash -G wheel,video,audio,input,render,plugdev,users avyx; \
    usermod -p '' avyx; \
    usermod -p '*' root; \
"

# gtk4-layer-shell (1.0.x) dlopen()s the unversioned "libwayland-client.so", which normally only exists in
# the -dev package. Without it the AVYX shell dies at start-up with "failed to dlopen libwayland".
avyx_fix_libwayland() {
    if [ -e ${IMAGE_ROOTFS}${libdir}/libwayland-client.so.0 ] && [ ! -e ${IMAGE_ROOTFS}${libdir}/libwayland-client.so ]; then
        ln -s libwayland-client.so.0 ${IMAGE_ROOTFS}${libdir}/libwayland-client.so
    else
        bbwarn "libwayland-client.so link not created"
    fi
}
ROOTFS_POSTPROCESS_COMMAND += "avyx_fix_libwayland;"

# Prebuilt programs (Brave) ask for the dynamic loader at /lib64/ld-linux-x86-64.so.2; Yocto only provides /lib/...
avyx_fix_lib64() {
    ld=""
    for c in ${base_libdir}/ld-linux-x86-64.so.2 ${libdir}/ld-linux-x86-64.so.2; do
        if [ -e ${IMAGE_ROOTFS}$c ]; then ld=$c; break; fi
    done
    if [ -z "$ld" ]; then
        bbwarn "ld-linux-x86-64.so.2 not found, /lib64 link not created"
    elif [ ! -e ${IMAGE_ROOTFS}/lib64/ld-linux-x86-64.so.2 ]; then
        install -d ${IMAGE_ROOTFS}/lib64
        ln -s $ld ${IMAGE_ROOTFS}/lib64/ld-linux-x86-64.so.2
    fi
}
ROOTFS_POSTPROCESS_COMMAND += "avyx_fix_lib64;"

# ---- Account defaults: private home directories and strong password hashes (login.defs) --------------------------
avyx_harden_rootfs() {
    f=${IMAGE_ROOTFS}${sysconfdir}/login.defs
    if [ ! -f $f ]; then
        bbwarn "login.defs not found, account defaults not hardened"
        return
    fi
    for kv in "HOME_MODE 0700" "ENCRYPT_METHOD SHA512" "SHA_CRYPT_MIN_ROUNDS 100000" "SHA_CRYPT_MAX_ROUNDS 100000" "LOGIN_RETRIES 5"; do
        k=${kv%% *}
        sed -i "/^#\?[[:space:]]*$k[[:space:]]/d" $f
        echo "$kv" >> $f
    done
}
ROOTFS_POSTPROCESS_COMMAND += "avyx_harden_rootfs;"

# ---- Branded boot menus ------------------------------------------------------------------------------------------
# The stock image-live menus are plain text. Replace them with the AVYX ones (logo background, two entries):
#   BIOS: syslinux vesamenu   /isolinux/isolinux.cfg + splash.png
#   UEFI: GRUB gfxmenu theme  /EFI/BOOT/grub.cfg + avyx-theme.txt, avyx-bg.png, avyx-*.pf2, avyx-sel_c.png
# (flat files only: efi_iso_populate copies /EFI/BOOT/* to efi.img without -r)
AVYX_BOOT := "${THISDIR}/files/boot"
do_bootimg[file-checksums] += "${AVYX_BOOT}:True"

syslinux_iso_populate:append() {
    install -m 0644 ${AVYX_BOOT}/isolinux.cfg $iso_dir${ISOLINUXDIR}/isolinux.cfg
    install -m 0644 ${AVYX_BOOT}/syslinux-splash.png $iso_dir${ISOLINUXDIR}/splash.png
}

efi_populate:append() {
    install -m 0644 ${AVYX_BOOT}/grub.cfg ${DEST}${EFIDIR}/grub.cfg
    install -m 0644 ${AVYX_BOOT}/avyx-theme.txt ${AVYX_BOOT}/avyx-bg.png ${AVYX_BOOT}/avyx-sel_c.png \
        ${AVYX_BOOT}/avyx-regular.pf2 ${AVYX_BOOT}/avyx-semibold.pf2 ${DEST}${EFIDIR}/
}
