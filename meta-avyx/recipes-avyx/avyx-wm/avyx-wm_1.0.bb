SUMMARY = "AVYX window list and window control helper (wlr-foreign-toplevel-management)"
DESCRIPTION = "Small C program that gives the AVYX shell the list of open windows and lets it focus, minimise, maximise and close them."
LICENSE = "MIT"
LIC_FILES_CHKSUM = "file://${COREBASE}/meta/COPYING.MIT;md5=3da9cfbcb788c80a0384361b4de20420"

DEPENDS = "wayland wayland-native"

# The sources live in the repository root (src/native), shared with the fast UI-preview CI job.
FILESEXTRAPATHS:prepend := "${THISDIR}/../../../src:"
SRC_URI = "file://native"
S = "${WORKDIR}/native"

inherit pkgconfig

EXTRA_OEMAKE = "WAYLAND_SCANNER='${STAGING_BINDIR_NATIVE}/wayland-scanner' BINDIR='${bindir}'"

do_compile() {
    oe_runmake
}

do_install() {
    oe_runmake install DESTDIR=${D}
}
