# Builds two Android boot images from the kernel with its device tree appended:
#   <image>-<machine>-boot.img     an empty ramdisk; mounts the rootfs from
#                                  system_b. For `fastboot flash boot_b`.
#   <image>-<machine>-ramboot.img  the whole rootfs as the ramdisk; runs from RAM
#                                  and writes nothing. For `fastboot boot`, and to
#                                  install system_b, which the bootloader refuses
#                                  to flash (decision 23).
# Layout values come from the machine config (SHEEN_BOOTIMG_*). The machine's
# IMAGE_FSTYPES must include cpio.gz.

do_sheen_bootimg[depends] += "mkbootimg-native:do_populate_sysroot virtual/kernel:do_deploy"

# Writes one boot image.
#   $1  output file
#   $2  ramdisk file
sheen_mkbootimg() {
    mkbootimg \
        --header_version ${SHEEN_BOOTIMG_HEADER_VERSION} \
        --pagesize ${SHEEN_BOOTIMG_PAGESIZE} \
        --base ${SHEEN_BOOTIMG_BASE} \
        --kernel_offset ${SHEEN_BOOTIMG_KERNEL_OFFSET} \
        --ramdisk_offset ${SHEEN_BOOTIMG_RAMDISK_OFFSET} \
        --second_offset ${SHEEN_BOOTIMG_SECOND_OFFSET} \
        --tags_offset ${SHEEN_BOOTIMG_TAGS_OFFSET} \
        --kernel ${WORKDIR}/${KERNEL_IMAGETYPE}-dtb \
        --ramdisk "$2" \
        --output "$1"

    size=$(stat -c %s "$1")

    if [ "$size" -gt ${SHEEN_BOOTIMG_MAX_SIZE} ]; then
        bbfatal "$1 is $size bytes, but the bootloader accepts only ${SHEEN_BOOTIMG_MAX_SIZE}"
    fi
}

do_sheen_bootimg() {
    dtb_name=$(basename ${KERNEL_DEVICETREE})
    ramdisk=${IMGDEPLOYDIR}/${IMAGE_NAME}.cpio.gz

    # The bootloader finds the DTB right after the compressed kernel.
    cat ${DEPLOY_DIR_IMAGE}/${KERNEL_IMAGETYPE} ${DEPLOY_DIR_IMAGE}/${dtb_name} > ${WORKDIR}/${KERNEL_IMAGETYPE}-dtb

    if [ ! -f "$ramdisk" ]; then
        bbfatal "$ramdisk missing: add cpio.gz to IMAGE_FSTYPES"
    fi

    # The bootloader won't run an image without a ramdisk: it silently boots
    # the other slot instead (seen 2026-12-21). An empty archive has no /init,
    # so the kernel goes on to mount root= from the forced command line.
    empty_ramdisk=${WORKDIR}/empty-ramdisk.cpio.gz
    : | cpio --quiet -o -H newc | gzip -n -9 > ${empty_ramdisk}

    sheen_mkbootimg ${IMGDEPLOYDIR}/${IMAGE_BASENAME}-${MACHINE}-boot.img ${empty_ramdisk}
    sheen_mkbootimg ${IMGDEPLOYDIR}/${IMAGE_BASENAME}-${MACHINE}-ramboot.img "$ramdisk"
}

# Runs after the rootfs is packed as cpio.gz and before do_image_complete, so
# the boot images are deployed (and cached) together with the rootfs.
addtask sheen_bootimg after do_image_cpio before do_image_complete

# The cpio.gz name carries the build timestamp, and a cached do_image_cpio
# leaves no file under this run's name. Rerun it whenever this task changes.
do_image_cpio[vardeps] += "do_sheen_bootimg sheen_mkbootimg"
