SUMMARY = "Reads and sets the A/B slot flags of Qualcomm Android phones"
DESCRIPTION = "Marks the running slot as successfully booted, so the bootloader keeps \
choosing it. postmarketOS uses it on sargo too. Patched to reach only boot_a and boot_b."
HOMEPAGE = "https://github.com/linux-msm/qbootctl"
LICENSE = "GPL-3.0-or-later & GPL-2.0-or-later & BSD-3-Clause"
LIC_FILES_CHKSUM = "file://LICENSE;md5=7475d4a045b602c247a1b641ad13d139"

# The commit hash covers the whole source; the fetcher also checks that the
# tag still points at it.
SRC_URI = " \
    git://github.com/linux-msm/qbootctl.git;protocol=https;nobranch=1;tag=${PV} \
    file://0001-only-look-for-slots-in-run-sheen-boot-slot.patch \
"
SRCREV = "39a6e6daaf029fb0a083777679a15ea2c18f72de"

inherit meson
