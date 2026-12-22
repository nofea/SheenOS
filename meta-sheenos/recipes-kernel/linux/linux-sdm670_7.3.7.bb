SUMMARY = "Mainline Linux with SDM670 (Pixel 3a) support"
DESCRIPTION = "The sdm670-mainline kernel and config that postmarketOS ships for sargo \
(pmaports linux-postmarketos-qcom-sdm670 7.3.7), plus the SheenOS fragment sheen.cfg."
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
SRCREV = "9f87d772b90731ed8d602bd27e0ce9202450da15"

# Fetch only that commit; the full kernel history is several GB.
BB_GIT_SHALLOW = "1"

# The config signs modules, and the signing tools link against OpenSSL.
DEPENDS += "openssl-native"

# As pmaports does: the config keeps debug information, which would make the
# modules many times larger. It has to happen before they are signed.
EXTRA_OEMAKE += "INSTALL_MOD_STRIP=1"

# Every module package pulls in this one, which would add the kernel image to the
# rootfs. The phone boots it from boot_b.
RRECOMMENDS:${KERNEL_PACKAGE_NAME}-base = ""

KCONFIG_MODE = "alldefconfig"
KMETA_AUDIT = "0"
COMPATIBLE_MACHINE = "sargo"
