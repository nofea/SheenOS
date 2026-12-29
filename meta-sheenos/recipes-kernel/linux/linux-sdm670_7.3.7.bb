SUMMARY = "Mainline Linux with SDM670 (Pixel 3a) support"
DESCRIPTION = "The sdm670-mainline kernel and config that postmarketOS ships for sargo \
(pmaports linux-postmarketos-qcom-sdm670 7.3.7), plus the SheenOS fragment sheen.cfg."
LICENSE = "GPL-2.0-only"
LIC_FILES_CHKSUM = "file://COPYING;md5=6bc538ed5bd9a7fc9398086aedcd7e46"

inherit kernel kernel-yocto

# The tag pmaports builds, pinned to its commit, so the pmaports config
# (files/defconfig) matches the source exactly. The fetcher checks that the
# tag still points at SRCREV.
SRC_URI = " \
    git://gitlab.com/sdm670-mainline/linux.git;protocol=https;nobranch=1;tag=sdm670-v${PV} \
    file://defconfig \
    file://sheen.cfg \
"
SRCREV = "9f87d772b90731ed8d602bd27e0ce9202450da15"

# Fetch only that commit; the full kernel history is several GB.
BB_GIT_SHALLOW = "1"

# The config signs modules, and the signing tools link against OpenSSL.
DEPENDS += "openssl-native"

# As pmaports does: the config keeps debug information, which would make the
# modules many times larger. It has to happen before they are signed.
EXTRA_OEMAKE += "INSTALL_MOD_STRIP=1"

# Every module package pulls in this one, which would add the kernel image to the
# rootfs. The phone boots it from boot_b.
RRECOMMENDS:${KERNEL_PACKAGE_NAME}-base = ""

# The check for known flaws (decision 45) leaves out flaws in files that aren't compiled,
# which it learns from the debug information. The modules lose theirs before they are
# packaged (INSTALL_MOD_STRIP), so all of the Wi-Fi and modem code would count as not
# compiled, and its flaws would be hidden. This adds the sources of every module from the
# build folder, where they still have it.
SPDX_INCLUDE_COMPILED_SOURCES = "1"
PACKAGEFUNCS += "add_module_sources"

def module_sources(module, d):
    """Returns a module's path and the source files named in its debug information."""
    import oe.package

    return module, oe.package.source_info(module, d)

python add_module_sources() {
    import pathlib
    import oe.package
    import oe.utils

    image = oe.package.read_debugsources_info(d)
    modules = [str(path) for path in pathlib.Path(d.getVar("B")).rglob("*.ko")]

    if not image or not modules:
        bb.fatal("no debug information of the kernel image or its modules: the check for known flaws needs both")

    found = oe.utils.multiprocess_launch(module_sources, modules, d, extraargs=(d,))
    oe.package.save_debugsources_info(list(image.items()) + found, d)
}

KCONFIG_MODE = "alldefconfig"
KMETA_AUDIT = "0"
COMPATIBLE_MACHINE = "sargo"
