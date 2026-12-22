SUMMARY = "SheenOS developer image: own init and supervisor, USB networking, key-only SSH"
LICENSE = "CLOSED"

# Allows SSH and the test app (sheen-dev-only.bbclass).
SHEEN_DEV_IMAGE = "1"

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
    sheen-test-app \
    ${MACHINE_EXTRA_RDEPENDS} \
"
