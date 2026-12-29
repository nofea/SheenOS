SUMMARY = "Services that every SheenOS image runs"
DESCRIPTION = "Service files from services/base and the scripts they start. Services for \
dev images only are in sheen-dev-access."
LICENSE = "CLOSED"

inherit useradd

SRC_URI = "file://clock.sh file://settle-devices.sh file://70-sheen-disks.rules"
S = "${UNPACKDIR}"

RDEPENDS:${PN} = "busybox eudev sheen-boot-good sheen-compositor sheen-core sheen-modem sheen-network"

# Service files live at the repo root, shared with `make check`; track them so
# edits trigger a rebuild.
SHEEN_BASE_SERVICES = "${SHEEN_REPO_DIR}/services/base"
do_install[file-checksums] += "${SHEEN_BASE_SERVICES}/*.toml:True"

# The accounts that services and apps run as (decisions 27, 29 and 32). Apps must
# never get the compositor's group: it owns the display and input devices. The IDs
# are fixed because files on the phone will outlive an image. Nothing runs as "disks": it
# owns the disk nodes, so that not even root can open them without dac_override (decision 46).
USERADD_PACKAGES = "${PN}"
GROUPADD_PARAM:${PN} = "--system --gid 800 compositor; --system --gid 801 app; --system --gid 802 disks"
USERADD_PARAM:${PN} = " \
    --system --uid 800 --gid compositor --no-create-home --home-dir / --shell /bin/false compositor; \
    --system --uid 801 --gid app --no-create-home --home-dir / --shell /bin/false app; \
    --system --uid 802 --gid disks --no-create-home --home-dir / --shell /bin/false disks \
"

do_install() {
    install -d ${D}${libexecdir}/sheen
    install -m 0755 ${S}/clock.sh ${S}/settle-devices.sh ${D}${libexecdir}/sheen/
    install -D -m 0644 ${S}/70-sheen-disks.rules ${D}${nonarch_base_libdir}/udev/rules.d/70-sheen-disks.rules
    install -d ${D}${sysconfdir}/sheen/services
    install -m 0644 ${SHEEN_BASE_SERVICES}/*.toml ${D}${sysconfdir}/sheen/services/
    # Packages of apps add their files here (decision 36).
    install -d ${D}${sysconfdir}/sheen/apps
}

FILES:${PN} = "${libexecdir}/sheen ${sysconfdir}/sheen ${nonarch_base_libdir}/udev"
