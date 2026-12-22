SUMMARY = "SheenOS developer image: own init and supervisor, USB networking, key-only SSH"
LICENSE = "CLOSED"

inherit image

IMAGE_FEATURES = ""
IMAGE_LINGUAS = ""
IMAGE_INSTALL = " \
    base-files \
    base-passwd \
    busybox \
    netbase \
    sheen-boot-good \
    sheen-core \
    sheen-dev-access \
    sheen-services \
    ${MACHINE_EXTRA_RDEPENDS} \
"
