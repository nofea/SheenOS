SUMMARY = "Serves the modem its firmware files"
DESCRIPTION = "The modem fetches files over QRTR, among them the firmware of the Wi-Fi part (decision 41)."
HOMEPAGE = "https://github.com/linux-msm/tqftpserv"
LICENSE = "BSD-3-Clause"
LIC_FILES_CHKSUM = "file://LICENSE;md5=424e013ed97b36284f3b9ce27bb16a56"

SRC_URI = "git://github.com/linux-msm/tqftpserv.git;protocol=https;nobranch=1;tag=v${PV}"
SRCREV = "b31de6db4f31d09119293203d39636b827f16321"

DEPENDS = "qrtr"

inherit meson pkgconfig

# What the modem writes goes to RAM: the service's own folder, empty at every start.
do_install:append() {
    rm ${D}${bindir}/populate-readwrite.sh
    install -d ${D}${localstatedir}/lib
    ln -s /run/services/tqftpserv ${D}${localstatedir}/lib/tqftpserv
}
