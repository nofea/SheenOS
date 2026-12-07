# Builds an Android boot image (boot.img) from the kernel with its device tree
# appended, for `fastboot boot` or `fastboot flash boot_b`.
# Layout values come from the machine config (SHEEN_BOOTIMG_*).

do_sheen_bootimg[depends] += "mkbootimg-native:do_populate_sysroot virtual/kernel:do_deploy"

do_sheen_bootimg() {
    dtb_name=$(basename ${KERNEL_DEVICETREE})
    kernel_dtb=${WORKDIR}/${KERNEL_IMAGETYPE}-dtb

    # The bootloader finds the DTB right after the compressed kernel.
    cat ${DEPLOY_DIR_IMAGE}/${KERNEL_IMAGETYPE} ${DEPLOY_DIR_IMAGE}/${dtb_name} > ${kernel_dtb}

    mkbootimg \
        --header_version ${SHEEN_BOOTIMG_HEADER_VERSION} \
        --pagesize ${SHEEN_BOOTIMG_PAGESIZE} \
        --base ${SHEEN_BOOTIMG_BASE} \
        --kernel_offset ${SHEEN_BOOTIMG_KERNEL_OFFSET} \
        --ramdisk_offset ${SHEEN_BOOTIMG_RAMDISK_OFFSET} \
        --second_offset ${SHEEN_BOOTIMG_SECOND_OFFSET} \
        --tags_offset ${SHEEN_BOOTIMG_TAGS_OFFSET} \
        --kernel ${kernel_dtb} \
        --output ${IMGDEPLOYDIR}/${IMAGE_BASENAME}-${MACHINE}-boot.img
}

# Runs before do_image_complete so the boot image is deployed (and cached)
# together with the rootfs.
addtask sheen_bootimg after do_image before do_image_complete
