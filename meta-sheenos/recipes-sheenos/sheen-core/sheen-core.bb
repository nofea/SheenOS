SUMMARY = "SheenOS init (PID 1) and service supervisor"
DESCRIPTION = "Builds the in-tree Rust workspace: sheen-init and sheen-supervisor."
# TODO: choose a license for SheenOS; CLOSED only satisfies bitbake for now.
LICENSE = "CLOSED"

inherit externalsrc cargo cargo-update-recipe-crates

EXTERNALSRC = "${SHEEN_REPO_DIR}/rust"
EXTERNALSRC_BUILD = "${B}"

# Crate sources, generated with: bitbake -c update_crates sheen-core
# (do_compile has no network access, so every crate must be fetched up front.)
include sheen-core-crates.inc

CARGO_INSTALL_DIR = "${D}${sbindir}"

do_install:append() {
    install -d ${D}${base_sbindir} ${D}${sysconfdir}/sheen/services
    ln -sf ${sbindir}/sheen-init ${D}${base_sbindir}/init
}

FILES:${PN} += "${base_sbindir}/init ${sysconfdir}/sheen"
