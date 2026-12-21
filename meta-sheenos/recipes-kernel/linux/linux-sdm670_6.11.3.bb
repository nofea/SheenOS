SUMMARY = "Mainline Linux with SDM670 (Pixel 3a) support"
DESCRIPTION = "The sdm670-mainline kernel and config that postmarketOS ships for sargo \
(pmaports linux-postmarketos-qcom-sdm670 6.11.3), plus the SheenOS fragment sheen.cfg."
LICENSE = "GPL-2.0-only"
LIC_FILES_CHKSUM = "file://COPYING;md5=6bc538ed5bd9a7fc9398086aedcd7e46"

inherit kernel kernel-yocto

# The tag pmaports builds, pinned to its commit, so the pmaports config
# (files/defconfig) matches the source exactly. The fetcher checks that the
# tag still points at SRCREV.
SRC_URI = " \
    git://gitlab.com/sdm670-mainline/linux.git;protocol=https;nobranch=1;tag=sdm670-v${PV} \
    file://defconfig \
    file://sheen.cfg \
"
SRCREV = "f1ea922c858bc5aa6a6c28b4ff10cfb25ce73cad"

# Fetch only that commit; the full kernel history is several GB.
BB_GIT_SHALLOW = "1"

KCONFIG_MODE = "alldefconfig"
KMETA_AUDIT = "0"
COMPATIBLE_MACHINE = "sargo"
