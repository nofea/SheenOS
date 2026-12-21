SUMMARY = "AOSP mkbootimg: packs kernel, ramdisk and DTB into an Android boot image"
LICENSE = "Apache-2.0"
# The repository has no LICENSE file; the license is the header of mkbootimg.py.
LIC_FILES_CHKSUM = "file://mkbootimg.py;beginline=2;endline=15;md5=ffa4c67a1ebe5ac0a76f7731c911cbc3"

SRC_URI = "git://android.googlesource.com/platform/system/tools/mkbootimg;protocol=https;branch=main"
SRCREV = "d2bb0af5ba6d3198a3e99529c97eda1be0b5a093"
PV = "0+git"

inherit native python3native

do_install() {
    install -d ${D}${datadir}/mkbootimg ${D}${bindir}
    cp -r ${S}/mkbootimg.py ${S}/gki ${D}${datadir}/mkbootimg/
    printf '#!/bin/sh\nexec python3 %s/mkbootimg/mkbootimg.py "$@"\n' "${datadir}" > ${D}${bindir}/mkbootimg
    chmod 0755 ${D}${bindir}/mkbootimg
}
