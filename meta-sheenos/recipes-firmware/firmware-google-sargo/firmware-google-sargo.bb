SUMMARY = "Pixel 3a firmware that is signed by Google and not in linux-firmware"
DESCRIPTION = "Only the GPU's zap shader so far (decision 26): it takes the GPU out of secure \
mode at boot, and the phone accepts only Google's signed version. M3 adds the rest."
# Google's proprietary files, taken from the phone's stock Android image.
LICENSE = "CLOSED"

SRCREV_VENDOR = "c631f0f2aa24ea60cfb505d327cd4ae56ca27f16"
VENDOR_URL = "https://raw.githubusercontent.com/TheMuppets/proprietary_vendor_google_sargo/${SRCREV_VENDOR}/proprietary/vendor/firmware"
SRC_URI = " \
    ${VENDOR_URL}/a615_zap.mdt;name=mdt \
    ${VENDOR_URL}/a615_zap.b02;name=b02 \
"
SRC_URI[mdt.sha256sum] = "25487bfa1522db87ab5abd8aed82d322f1eda06226c39ef6181af407166d743b"
SRC_URI[b02.sha256sum] = "61be42f041eb6051eb9f56beb1f98ed97ab21faf2ef2df6b9151ba1a46aae878"
S = "${UNPACKDIR}"

PACKAGE_ARCH = "${MACHINE_ARCH}"

# The device tree asks for a615_zap.mbn. The kernel sees that this header lacks
# the code segment and loads that from the .b02 file next to it, so the parts
# don't have to be joined. The .mdt holds the other two parts (.b00 and .b01).
do_install() {
    firmware=${D}${nonarch_base_libdir}/firmware/qcom/sdm670/sargo
    install -D -m 0644 ${S}/a615_zap.mdt $firmware/a615_zap.mbn
    install -D -m 0644 ${S}/a615_zap.b02 $firmware/a615_zap.b02
}

FILES:${PN} = "${nonarch_base_libdir}/firmware"

# Signed ELF files for the GPU's own processor: leave them exactly as they are.
INHIBIT_PACKAGE_STRIP = "1"
INHIBIT_PACKAGE_DEBUG_SPLIT = "1"
INSANE_SKIP:${PN} = "arch"
