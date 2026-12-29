SUMMARY = "Services that every SheenOS image runs"
DESCRIPTION = "Service files from services/base and the scripts they start. Services for \
dev images only are in sheen-dev-access."
LICENSE = "CLOSED"

inherit useradd

SRC_URI = "file://clock.sh file://settle-devices.sh"
S = "${UNPACKDIR}"

RDEPENDS:${PN} = "busybox eudev sheen-boot-good sheen-compositor sheen-core"

# Service files live at the repo root, shared with `make check`; track them so
# edits trigger a rebuild.
SHEEN_BASE_SERVICES = "${SHEEN_REPO_DIR}/services/base"
do_install[file-checksums] += "${SHEEN_BASE_SERVICES}/*.toml:True"

# The accounts that services and apps run as (decisions 27, 29 and 32). Apps must
# never get the compositor's group: it owns the display and input devices. The IDs
# are fixed because files on the phone will outlive an image.
USERADD_PACKAGES = "${PN}"
GROUPADD_PARAM:${PN} = "--system --gid 800 compositor; --system --gid 801 app"
USERADD_PARAM:${PN} = " \
    --system --uid 800 --gid compositor --no-create-home --home-dir / --shell /bin/false compositor; \
    --system --uid 801 --gid app --no-create-home --home-dir / --shell /bin/false app \
"

do_install() {
    install -d ${D}${libexecdir}/sheen
    install -m 0755 ${S}/clock.sh ${S}/settle-devices.sh ${D}${libexecdir}/sheen/
    install -d ${D}${sysconfdir}/sheen/services
    install -m 0644 ${SHEEN_BASE_SERVICES}/*.toml ${D}${sysconfdir}/sheen/services/
    # Packages of apps add their files here (decision 36).
    install -d ${D}${sysconfdir}/sheen/apps
}

FILES:${PN} = "${libexecdir}/sheen ${sysconfdir}/sheen"
