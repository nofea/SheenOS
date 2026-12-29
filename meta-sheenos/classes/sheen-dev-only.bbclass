# Fails the build of any image that contains a package meant for developers, unless
# the image says that it is one (FR-12). Every SheenOS image inherits this through
# IMAGE_CLASSES in sheenos.conf, so a new image is checked without asking for it.

# Set to "1" only in developer images.
SHEEN_DEV_IMAGE ?= "0"

SHEEN_DEV_ONLY_PACKAGES = "dbus-tools dropbear sheen-dev-access sheen-test-app sheen-verify"

ROOTFS_POSTPROCESS_COMMAND += "sheen_refuse_dev_packages"

python sheen_refuse_dev_packages() {
    from oe.rootfs import image_list_installed_packages

    if d.getVar("SHEEN_DEV_IMAGE") == "1":
        return

    installed = set(image_list_installed_packages(d))
    found = sorted(installed & set(d.getVar("SHEEN_DEV_ONLY_PACKAGES").split()))

    if found:
        bb.fatal("%s is not a developer image but contains: %s" % (d.getVar("PN"), " ".join(found)))
}
