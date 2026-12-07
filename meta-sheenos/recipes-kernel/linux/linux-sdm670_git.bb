SUMMARY = "Mainline Linux with SDM670 (Pixel 3a) support"
LICENSE = "GPL-2.0-only"
LIC_FILES_CHKSUM = "file://COPYING;md5=6bc538ed5bd9a7fc9398086aedcd7e46"

inherit kernel kernel-yocto

# UNVERIFIED: the sdm670-mainline tree postmarketOS builds from. Confirm the
# repository, branch and commit against pmaports' linux-postmarketos-qcom-sdm670
# APKBUILD, then pin SRCREV to that commit.
SRC_URI = " \
    git://gitlab.com/sdm670-mainline/linux.git;protocol=https;branch=TODO-verify \
    file://sheen.cfg \
"
SRCREV = "${AUTOREV}"
PV = "6.x+git"

KBUILD_DEFCONFIG = "defconfig"
KCONFIG_MODE = "alldefconfig"
COMPATIBLE_MACHINE = "sargo"
