SUMMARY = "Guards the modem's data and starts the modem"
DESCRIPTION = "Scripts, device rules and accounts for the services in services/base that run the modem \
(decision 41)."
LICENSE = "CLOSED"

inherit useradd

SRC_URI = "file://efs-guard.sh file://start-modem.sh file://71-sheen-modem.rules"
S = "${UNPACKDIR}"

RDEPENDS:${PN} = "busybox eudev rmtfs tqftpserv"

USERADD_PACKAGES = "${PN}"
USERADD_PARAM:${PN} = " \
    --system --user-group --no-create-home --home-dir / --shell /bin/false rmtfs; \
    --system --user-group --no-create-home --home-dir / --shell /bin/false tqftpserv \
"

do_install() {
    install -d ${D}${libexecdir}/sheen
    install -m 0755 ${S}/efs-guard.sh ${S}/start-modem.sh ${D}${libexecdir}/sheen/
    install -D -m 0644 ${S}/71-sheen-modem.rules ${D}${nonarch_base_libdir}/udev/rules.d/71-sheen-modem.rules
}

FILES:${PN} = "${libexecdir}/sheen ${nonarch_base_libdir}/udev"
