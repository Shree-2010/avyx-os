SUMMARY = "AVYX OS hardening: kernel sysctl, default-deny inbound firewall, module blacklist, no core dumps, MAC privacy, security self-audit"
DESCRIPTION = "Configuration only (plus one Python script). Nothing here hides code: security does not depend on secrecy. \
The settings are measured on the running system by avyx-security-audit."
LICENSE = "MIT"
LIC_FILES_CHKSUM = "file://${COREBASE}/meta/COPYING.MIT;md5=3da9cfbcb788c80a0384361b4de20420"

SRC_URI = " \
    file://90-avyx-hardening.conf \
    file://nftables.conf \
    file://avyx-firewall.service \
    file://avyx-modprobe.conf \
    file://10-avyx-nocore.conf \
    file://coredump.conf \
    file://10-avyx-nocore.limits \
    file://00-avyx-privacy.conf \
    file://05-avyx-sudo-defaults \
    file://avyx-security-audit \
"
S = "${WORKDIR}"
inherit systemd allarch

SYSTEMD_SERVICE:${PN} = "avyx-firewall.service"
SYSTEMD_AUTO_ENABLE = "enable"

do_install() {
    install -d ${D}${nonarch_libdir}/sysctl.d ${D}${nonarch_libdir}/modprobe.d
    install -m 0644 ${WORKDIR}/90-avyx-hardening.conf ${D}${nonarch_libdir}/sysctl.d/90-avyx-hardening.conf
    install -m 0644 ${WORKDIR}/avyx-modprobe.conf ${D}${nonarch_libdir}/modprobe.d/avyx-hardening.conf

    install -d ${D}${sysconfdir}
    install -m 0600 ${WORKDIR}/nftables.conf ${D}${sysconfdir}/nftables.conf
    install -d ${D}${systemd_system_unitdir}
    install -m 0644 ${WORKDIR}/avyx-firewall.service ${D}${systemd_system_unitdir}/avyx-firewall.service

    # no core dumps: system manager, user managers, systemd-coredump and PAM limits
    install -d ${D}${nonarch_libdir}/systemd/system.conf.d ${D}${nonarch_libdir}/systemd/user.conf.d ${D}${nonarch_libdir}/systemd/coredump.conf.d
    install -m 0644 ${WORKDIR}/10-avyx-nocore.conf ${D}${nonarch_libdir}/systemd/system.conf.d/10-avyx-nocore.conf
    install -m 0644 ${WORKDIR}/10-avyx-nocore.conf ${D}${nonarch_libdir}/systemd/user.conf.d/10-avyx-nocore.conf
    install -m 0644 ${WORKDIR}/coredump.conf ${D}${nonarch_libdir}/systemd/coredump.conf.d/10-avyx.conf
    install -d ${D}${sysconfdir}/security/limits.d
    install -m 0644 ${WORKDIR}/10-avyx-nocore.limits ${D}${sysconfdir}/security/limits.d/10-avyx-nocore.conf

    install -d ${D}${sysconfdir}/NetworkManager/conf.d
    install -m 0644 ${WORKDIR}/00-avyx-privacy.conf ${D}${sysconfdir}/NetworkManager/conf.d/00-avyx-privacy.conf

    install -d ${D}${sysconfdir}/sudoers.d
    install -m 0440 ${WORKDIR}/05-avyx-sudo-defaults ${D}${sysconfdir}/sudoers.d/05-avyx-defaults

    install -d ${D}${bindir}
    install -m 0755 ${WORKDIR}/avyx-security-audit ${D}${bindir}/avyx-security-audit
}

FILES:${PN} = " \
    ${nonarch_libdir}/sysctl.d ${nonarch_libdir}/modprobe.d ${nonarch_libdir}/systemd ${sysconfdir} \
    ${systemd_system_unitdir}/avyx-firewall.service ${bindir}/avyx-security-audit \
"
CONFFILES:${PN} = "${sysconfdir}/nftables.conf"
RDEPENDS:${PN} = "nftables systemd iproute2 findutils python3-core python3-io python3-misc"
