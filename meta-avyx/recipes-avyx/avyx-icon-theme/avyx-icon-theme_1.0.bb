SUMMARY = "AVYX Aura icon theme: the default icon theme of AVYX OS"
DESCRIPTION = "Freedesktop icon theme (SVG + PNG) installed as /usr/share/icons/AVYX-Aura and selected through the system-wide GTK settings."
# The artwork was supplied by the project owner without a licence text, see NOTICE-AURA.txt.
LICENSE = "CLOSED"

SRC_URI = "file://AVYX-Aura file://NOTICE-AURA.txt file://gtk-settings.ini"
S = "${WORKDIR}"
inherit allarch

do_install() {
    install -d ${D}${datadir}/icons
    cp -r ${WORKDIR}/AVYX-Aura ${D}${datadir}/icons/
    install -d ${D}${datadir}/doc/${PN}
    install -m 0644 ${WORKDIR}/NOTICE-AURA.txt ${D}${datadir}/doc/${PN}/
    for v in gtk-3.0 gtk-4.0; do
        install -d ${D}${sysconfdir}/$v
        install -m 0644 ${WORKDIR}/gtk-settings.ini ${D}${sysconfdir}/$v/settings.ini
    done
}

FILES:${PN} = "${datadir}/icons/AVYX-Aura ${datadir}/doc/${PN} ${sysconfdir}/gtk-3.0 ${sysconfdir}/gtk-4.0"
# librsvg-gtk is the gdk-pixbuf SVG loader; without it GTK cannot draw the scalable icons
RDEPENDS:${PN} = "librsvg-gtk hicolor-icon-theme adwaita-icon-theme"
