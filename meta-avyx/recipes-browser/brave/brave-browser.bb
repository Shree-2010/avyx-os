SUMMARY = "Brave Browser (official Linux release, unmodified)"
DESCRIPTION = "Installs the official Brave Browser release zip published on GitHub by Brave Software. \
The version and SHA-256 are pinned in brave-pin.inc (written by .github/workflows/brave-pin.yml)."
HOMEPAGE = "https://brave.com"
SECTION = "network"
LICENSE = "MPL-2.0"
LIC_FILES_CHKSUM = "file://LICENSE;md5=${BRAVE_LICENSE_MD5}"

require brave-pin.inc

PV = "${BRAVE_VERSION}"

SRC_URI = " \
    https://github.com/brave/brave-browser/releases/download/v${BRAVE_VERSION}/brave-browser-${BRAVE_VERSION}-linux-amd64.zip;subdir=brave;name=zip \
    file://brave-browser \
    file://brave-browser.desktop \
    file://SOURCE-OFFER.txt \
"
SRC_URI[zip.sha256sum] = "${BRAVE_ZIP_SHA256}"

S = "${WORKDIR}/brave"
COMPATIBLE_HOST = "x86_64.*-linux"

do_configure[noexec] = "1"
do_compile[noexec] = "1"

BRAVE_DIR = "/opt/brave.com/brave"

do_install() {
    install -d ${D}${BRAVE_DIR}
    cp -R --no-preserve=ownership ${S}/. ${D}${BRAVE_DIR}/
    chown -R root:root ${D}${BRAVE_DIR}
    # fallback sandbox helper (the kernel has user namespaces, which Brave prefers)
    chmod 4755 ${D}${BRAVE_DIR}/chrome-sandbox

    install -d ${D}${bindir}
    install -m 0755 ${WORKDIR}/brave-browser ${D}${bindir}/brave-browser

    install -d ${D}${datadir}/applications
    install -m 0644 ${WORKDIR}/brave-browser.desktop ${D}${datadir}/applications/brave-browser.desktop

    for s in 16 24 32 48 64 128 256; do
        if [ -e ${S}/product_logo_$s.png ]; then
            install -d ${D}${datadir}/icons/hicolor/${s}x${s}/apps
            install -m 0644 ${S}/product_logo_$s.png ${D}${datadir}/icons/hicolor/${s}x${s}/apps/brave-browser.png
        fi
    done

    install -d ${D}${datadir}/licenses/brave-browser
    install -m 0644 ${S}/LICENSE ${D}${datadir}/licenses/brave-browser/LICENSE
    install -m 0644 ${WORKDIR}/SOURCE-OFFER.txt ${D}${datadir}/licenses/brave-browser/SOURCE-OFFER.txt
    echo "${BRAVE_VERSION}" > ${D}${datadir}/licenses/brave-browser/VERSION
}

FILES:${PN} = "${BRAVE_DIR} ${bindir}/brave-browser ${datadir}/applications ${datadir}/icons ${datadir}/licenses/brave-browser"

# Prebuilt binary: do not strip, split debug info or scan it for shared-library provides.
INHIBIT_PACKAGE_STRIP = "1"
INHIBIT_PACKAGE_DEBUG_SPLIT = "1"
INHIBIT_SYSROOT_STRIP = "1"
EXCLUDE_FROM_SHLIBS = "1"
INSANE_SKIP:${PN} += "already-stripped arch file-rdeps ldflags libdir staticdev textrel dev-so"

# Libraries the release links against (taken from readelf on the release files, see brave-needed.txt)
# or loads at run time. The Qt shims in the release are optional and need Qt, which is not part of AVYX OS.
RDEPENDS:${PN} = " \
    glib-2.0 nss nspr at-spi2-core dbus-lib expat libxkbcommon libgbm libudev alsa-lib cairo pango cups-lib \
    libx11 libxcb libxext libxfixes libxcomposite libxdamage libxrandr libxrender \
    mesa-megadriver libegl-mesa libgles2-mesa fontconfig liberation-fonts gtk4 \
"
