SUMMARY = "Wayland test app, and a tool that asks the launcher for apps"
DESCRIPTION = "Developer images only; sheen-dev-only.bbclass fails any other image that contains it."
LICENSE = "CLOSED"

inherit externalsrc cargo pkgconfig

EXTERNALSRC = "${SHEEN_REPO_DIR}/rust"
EXTERNALSRC_BUILD = "${B}"
CARGO_BUILD_FLAGS += "-p sheen-test-app"

# One Cargo.lock for the whole workspace, so one crate list (`make crates`).
require recipes-sheenos/sheen-core/sheen-core-crates.inc

DEPENDS = "wayland"
# The app opens EGL and OpenGL ES at run time, so the build can't see that they are needed.
RDEPENDS:${PN} = "libegl-mesa libgles2-mesa"

# App files live at the repo root, shared with `make check`; track them so edits
# trigger a rebuild.
SHEEN_DEV_APPS = "${SHEEN_REPO_DIR}/apps/dev"
do_install[file-checksums] += "${SHEEN_DEV_APPS}/*.toml:True"

do_install:append() {
    install -d ${D}${sysconfdir}/sheen/apps
    install -m 0644 ${SHEEN_DEV_APPS}/*.toml ${D}${sysconfdir}/sheen/apps/
}

FILES:${PN} += "${sysconfdir}/sheen"
