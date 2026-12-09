SUMMARY = "AVYX OS: base system (boot, network, audio, storage, tools)"
LICENSE = "MIT"
# These groups name packages that get renamed at packaging time (dbus -> dbus-1, libdrm -> libdrm2 ...), so
# they cannot be allarch. PACKAGE_ARCH has to be set BEFORE packagegroup.bbclass is inherited, because the
# class decides about allarch from the value at that moment.
PACKAGE_ARCH = "${TUNE_PKGARCH}"

inherit packagegroup


RDEPENDS:${PN} = " \
    packagegroup-core-boot \
    kernel-modules \
    linux-firmware \
    systemd-analyze \
    systemd-extra-utils \
    kmod \
    udev-extraconf \
    networkmanager networkmanager-nmcli networkmanager-wifi \
    wpa-supplicant iw wireless-regdb-static \
    bluez5 \
    pipewire pipewire-pulse pipewire-alsa wireplumber \
    alsa-utils alsa-ucm-conf \
    polkit \
    upower \
    dbus \
    shadow sudo util-linux util-linux-mount util-linux-fdisk util-linux-lsblk \
    e2fsprogs e2fsprogs-mke2fs e2fsprogs-e2fsck dosfstools exfatprogs parted \
    rsync zstd xz unzip zip tar \
    squashfs-tools \
    syslinux syslinux-extlinux syslinux-mbr grub-efi efibootmgr \
    coreutils findutils grep gawk sed less nano procps psmisc \
    iproute2 iputils-ping curl ca-certificates tzdata \
    bash \
    avyx-branding avyx-fonts avyx-icon-theme avyx-hardening nftables \
"
