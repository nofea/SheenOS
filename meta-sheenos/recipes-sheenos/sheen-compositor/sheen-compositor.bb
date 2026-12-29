SUMMARY = "SheenOS Wayland compositor and shell"
DESCRIPTION = "Builds sheen-compositor from the in-tree Rust workspace. Its service file is in sheen-services."
LICENSE = "CLOSED"

inherit externalsrc cargo pkgconfig

SRC_URI = "file://70-sheen-compositor.rules"

EXTERNALSRC = "${SHEEN_REPO_DIR}/rust"
EXTERNALSRC_BUILD = "${B}"
CARGO_BUILD_FLAGS += "-p sheen-compositor"

# One Cargo.lock for the whole workspace, so one crate list (`make crates`).
require recipes-sheenos/sheen-core/sheen-core-crates.inc

DEPENDS = "libinput libxkbcommon udev virtual/libgbm"
# These are opened at run time, so the build can't see that they are needed.
RDEPENDS:${PN} = "libegl-mesa libgles2-mesa liberation-sans-regular tzdata-core"

do_install:append() {
    install -D -m 0644 ${UNPACKDIR}/70-sheen-compositor.rules \
        ${D}${nonarch_base_libdir}/udev/rules.d/70-sheen-compositor.rules
}

FILES:${PN} += "${nonarch_base_libdir}/udev/rules.d"
