SUMMARY = "Library for QRTR, the protocol of Qualcomm's modems"
DESCRIPTION = "Only the library that rmtfs and tqftpserv need. The name server is part of the kernel."
HOMEPAGE = "https://github.com/linux-msm/qrtr"
LICENSE = "BSD-3-Clause"
LIC_FILES_CHKSUM = "file://LICENSE;md5=15329706fbfcb5fc5edcc1bc7c139da5"

SRC_URI = "git://github.com/linux-msm/qrtr.git;protocol=https;nobranch=1;tag=v${PV}"
SRCREV = "b51ffaf22707b6000ecfb894c5b750f3bb7843b2"

inherit meson pkgconfig

EXTRA_OEMESON = "-Dqrtr-ns=disabled -Dsystemd-service=disabled"

# qrtr-cfg and qrtr-lookup would only be tools for getting around the bus (T17).
do_install:append() {
    rm -rf ${D}${bindir}
}
