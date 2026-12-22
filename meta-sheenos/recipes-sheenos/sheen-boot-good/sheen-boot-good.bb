SUMMARY = "Marks slot B as successfully booted after a good boot"
DESCRIPTION = "The script behind the boot-good service (decision 30). Without it the \
bootloader stops choosing slot B after about three boots."
LICENSE = "CLOSED"

SRC_URI = "file://mark-boot-good.sh"
S = "${UNPACKDIR}"

RDEPENDS:${PN} = "busybox qbootctl"

do_install() {
    install -D -m 0755 ${S}/mark-boot-good.sh ${D}${libexecdir}/sheen/mark-boot-good.sh
}

FILES:${PN} = "${libexecdir}/sheen"
