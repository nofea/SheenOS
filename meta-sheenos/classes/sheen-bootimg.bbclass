# Builds an Android boot image (boot.img) from the kernel and device tree,
# for flashing with: fastboot flash boot_b boot.img
# Values come from the machine config (SHEEN_BOOTIMG_*, SHEEN_KERNEL_CMDLINE).

do_sheen_bootimg[depends] += "mkbootimg-native:do_populate_sysroot virtual/kernel:do_deploy"

do_sheen_bootimg() {
    dtb_name=$(basename ${KERNEL_DEVICETREE})

    mkbootimg \
        --header_version ${SHEEN_BOOTIMG_HEADER_VERSION} \
        --pagesize ${SHEEN_BOOTIMG_PAGESIZE} \
        --base ${SHEEN_BOOTIMG_BASE} \
        --kernel_offset ${SHEEN_BOOTIMG_KERNEL_OFFSET} \
        --ramdisk_offset ${SHEEN_BOOTIMG_RAMDISK_OFFSET} \
        --tags_offset ${SHEEN_BOOTIMG_TAGS_OFFSET} \
        --dtb_offset ${SHEEN_BOOTIMG_DTB_OFFSET} \
        --kernel ${DEPLOY_DIR_IMAGE}/${KERNEL_IMAGETYPE} \
        --dtb ${DEPLOY_DIR_IMAGE}/${dtb_name} \
        --cmdline "${SHEEN_KERNEL_CMDLINE}" \
        --output ${DEPLOY_DIR_IMAGE}/${IMAGE_BASENAME}-${MACHINE}-boot.img
}

addtask sheen_bootimg after do_image_complete before do_build
