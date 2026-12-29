SUMMARY = "Pixel 3a firmware that is signed by Google and not in linux-firmware"
DESCRIPTION = "The phone's processors accept only Google's signed versions: the GPU's zap shader, which \
takes the GPU out of secure mode at boot (decision 26), the modem, the part that carries mobile \
data (IPA) and Wi-Fi (decision 41). Sound and camera follow with their milestones."
# Google's proprietary files, taken from the phone's stock Android image.
LICENSE = "CLOSED"

SRCREV_VENDOR = "c631f0f2aa24ea60cfb505d327cd4ae56ca27f16"
SRCREV_MODEM = "34bbe2c27f35537f13747c9eba67ece6ae141806"
VENDOR_URL = "https://raw.githubusercontent.com/TheMuppets/proprietary_vendor_google_sargo/${SRCREV_VENDOR}/proprietary/vendor/firmware"
MODEM_URL = "https://gitlab.com/flamingradian/firmware-google-sargo-modem/-/raw/${SRCREV_MODEM}/modemfw"
SRC_URI = " \
    ${VENDOR_URL}/a615_zap.mdt;name=mdt \
    ${VENDOR_URL}/a615_zap.b02;name=b02 \
    ${VENDOR_URL}/ipa_fws.mdt;name=ipa_mdt \
    ${VENDOR_URL}/ipa_fws.b02;name=ipa_b02 \
    ${VENDOR_URL}/ipa_fws.b03;name=ipa_b03 \
    ${VENDOR_URL}/ipa_fws.b04;name=ipa_b04 \
    ${VENDOR_URL}/wlanmdsp.mbn;name=wlan \
    ${MODEM_URL}/mba.mbn;name=mba \
    ${MODEM_URL}/modem.mbn;name=modem \
"
SRC_URI[mdt.sha256sum] = "25487bfa1522db87ab5abd8aed82d322f1eda06226c39ef6181af407166d743b"
SRC_URI[b02.sha256sum] = "61be42f041eb6051eb9f56beb1f98ed97ab21faf2ef2df6b9151ba1a46aae878"
SRC_URI[ipa_mdt.sha256sum] = "2a3b23d1cd7a643d80ca1b3ed0c3543c66b7b83854e9b40625684e5d0a6d0625"
SRC_URI[ipa_b02.sha256sum] = "fc00e78a3e73909eb33e01591cb8758c66bb58d91283c8396fc3ffac97fd17ab"
SRC_URI[ipa_b03.sha256sum] = "14024088f436ebd24b097cb113b2177e12c939efdac0211d560c7cc498611507"
SRC_URI[ipa_b04.sha256sum] = "8d572c4b4dee9572d90ab90137ec030331856bbfd8bf2e6ee315da4a5bab3373"
SRC_URI[wlan.sha256sum] = "2242bf300366d266d902416f00a0cb0c1ae91dd4629eb73766482600120a5e8a"
SRC_URI[mba.sha256sum] = "c5b9ebadd1385e4940b8c6254b65772906fb83939106c1bfba6eb59d09072555"
SRC_URI[modem.sha256sum] = "e8c3b67a416227adafb51191a9d8ae0ed7f770b0b495558e75cf69c830fa243c"
S = "${UNPACKDIR}"

PACKAGE_ARCH = "${MACHINE_ARCH}"

# The device tree asks for a615_zap.mbn. The kernel sees that this header lacks
# the code segment and loads that from the .b02 file next to it, so the parts
# don't have to be joined. The .mdt holds the other two parts (.b00 and .b01). The same goes
# for the IPA. tqftpserv gives the modem the Wi-Fi firmware from the modem's own folder.
do_install() {
    firmware=${D}${nonarch_base_libdir}/firmware/qcom/sdm670/sargo
    install -D -m 0644 ${S}/a615_zap.mdt $firmware/a615_zap.mbn
    install -D -m 0644 ${S}/a615_zap.b02 $firmware/a615_zap.b02
    install -m 0644 ${S}/ipa_fws.mdt $firmware/ipa_fws.mbn
    install -m 0644 ${S}/ipa_fws.b02 ${S}/ipa_fws.b03 ${S}/ipa_fws.b04 $firmware/
    install -m 0644 ${S}/mba.mbn ${S}/modem.mbn ${S}/wlanmdsp.mbn $firmware/
}

FILES:${PN} = "${nonarch_base_libdir}/firmware"

# Signed ELF files for the GPU's own processor: leave them exactly as they are.
INHIBIT_PACKAGE_STRIP = "1"
INHIBIT_PACKAGE_DEBUG_SPLIT = "1"
INSANE_SKIP:${PN} = "arch"
