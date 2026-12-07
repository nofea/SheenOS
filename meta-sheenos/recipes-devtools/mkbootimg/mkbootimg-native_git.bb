SUMMARY = "AOSP mkbootimg: packs kernel, ramdisk and DTB into an Android boot image"
LICENSE = "Apache-2.0"
LIC_FILES_CHKSUM = "file://LICENSE;md5=TODO-first-build"

SRC_URI = "git://android.googlesource.com/platform/system/tools/mkbootimg;protocol=https;branch=main"
# TODO(first build): pin to the commit that builds; AUTOREV is not reproducible.
SRCREV = "${AUTOREV}"
PV = "0+git"

inherit native python3native

do_install() {
    install -d ${D}${datadir}/mkbootimg ${D}${bindir}
    cp -r ${S}/mkbootimg.py ${S}/gki ${D}${datadir}/mkbootimg/
    printf '#!/bin/sh\nexec python3 %s/mkbootimg/mkbootimg.py "$@"\n' "${datadir}" > ${D}${bindir}/mkbootimg
    chmod 0755 ${D}${bindir}/mkbootimg
}
