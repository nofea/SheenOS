SUMMARY = "SheenOS init (PID 1), service supervisor and app launcher"
DESCRIPTION = "Builds the in-tree Rust workspace: sheen-init, sheen-supervisor and sheen-launcher."
# TODO: choose a license for SheenOS; CLOSED only satisfies bitbake for now.
LICENSE = "CLOSED"

inherit externalsrc cargo cargo-update-recipe-crates

EXTERNALSRC = "${SHEEN_REPO_DIR}/rust"
EXTERNALSRC_BUILD = "${B}"

# Not the whole workspace: the compositor has its own recipe, so PID 1 never
# waits for the graphics libraries.
CARGO_BUILD_FLAGS += "-p sheen-init -p sheen-supervisor -p sheen-launcher"

# Crate sources, generated with: bitbake -c update_crates sheen-core
# (do_compile has no network access, so every crate must be fetched up front.)
require sheen-core-crates.inc

# The cargo class installs into ${bindir}; system daemons belong in ${sbindir},
# where sheen-init looks for the supervisor and /sbin/init points.
do_install:append() {
    install -d ${D}${sbindir} ${D}${base_sbindir} ${D}${sysconfdir}/sheen/services
    mv ${D}${bindir}/sheen-init ${D}${bindir}/sheen-supervisor ${D}${bindir}/sheen-launcher ${D}${sbindir}/
    rmdir ${D}${bindir}
    ln -sf ${sbindir}/sheen-init ${D}${base_sbindir}/init

    # A dangling /sbin/init means a kernel panic on the phone; fail the build instead.
    test -x ${D}$(readlink ${D}${base_sbindir}/init) || bbfatal "/sbin/init does not point at an executable"
}

FILES:${PN} += "${base_sbindir}/init ${sysconfdir}/sheen"
