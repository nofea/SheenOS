SUMMARY = "Wayland test app: draws with the GPU and shows where it is touched"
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
