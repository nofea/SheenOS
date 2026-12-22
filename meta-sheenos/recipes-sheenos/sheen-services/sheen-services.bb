SUMMARY = "Services that every SheenOS image runs"
DESCRIPTION = "Service files from services/base and the scripts they start. Services for \
dev images only are in sheen-dev-access."
LICENSE = "CLOSED"

SRC_URI = "file://settle-devices.sh"
S = "${UNPACKDIR}"

RDEPENDS:${PN} = "busybox eudev sheen-core"

# Service files live at the repo root, shared with `make check`; track them so
# edits trigger a rebuild.
SHEEN_BASE_SERVICES = "${SHEEN_REPO_DIR}/services/base"
do_install[file-checksums] += "${SHEEN_BASE_SERVICES}/*.toml:True"

do_install() {
    install -D -m 0755 ${S}/settle-devices.sh ${D}${libexecdir}/sheen/settle-devices.sh
    install -d ${D}${sysconfdir}/sheen/services
    install -m 0644 ${SHEEN_BASE_SERVICES}/*.toml ${D}${sysconfdir}/sheen/services/
}

FILES:${PN} = "${libexecdir}/sheen ${sysconfdir}/sheen"
