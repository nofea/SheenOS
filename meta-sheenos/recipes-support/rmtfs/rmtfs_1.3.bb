SUMMARY = "Serves the modem its EFS data"
DESCRIPTION = "The modem keeps its identity and calibration in four partitions and asks for them over \
QRTR. SheenOS always runs this read-only (-r), so nothing is ever written to them (decision 41, T18)."
HOMEPAGE = "https://github.com/linux-msm/rmtfs"
LICENSE = "BSD-3-Clause"
LIC_FILES_CHKSUM = "file://LICENSE;md5=ca25dbf5ebfc1a058bfc657c895aac2f"

SRC_URI = "git://github.com/linux-msm/rmtfs.git;protocol=https;nobranch=1;tag=v${PV}"
SRCREV = "b30a3eb38f9af283f18dbd3c7755653efc52c094"

DEPENDS = "qrtr udev"

# Its Makefile compiles without the linker flags that Yocto's checks ask for.
do_compile() {
    oe_runmake rmtfs CC="${CC} ${LDFLAGS}"
}

do_install() {
    install -D -m 0755 ${S}/rmtfs ${D}${bindir}/rmtfs
}
