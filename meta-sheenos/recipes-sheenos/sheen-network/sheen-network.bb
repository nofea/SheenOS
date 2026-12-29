SUMMARY = "Rules of the message bus and of the firewall"
DESCRIPTION = "What the services in services/base need for D-Bus and the network \
(decisions 38 and 42)."
LICENSE = "CLOSED"

SRC_URI = "file://bus-dir.sh file://bus-ready.sh file://dbus.conf file://firewall.nft"
S = "${UNPACKDIR}"

RDEPENDS:${PN} = "busybox dbus nftables"

do_install() {
    install -d ${D}${libexecdir}/sheen ${D}${sysconfdir}/sheen/firewall.d
    install -m 0755 ${S}/bus-dir.sh ${S}/bus-ready.sh ${D}${libexecdir}/sheen/
    install -m 0644 ${S}/dbus.conf ${S}/firewall.nft ${D}${sysconfdir}/sheen/
}

FILES:${PN} = "${libexecdir}/sheen ${sysconfdir}/sheen"
