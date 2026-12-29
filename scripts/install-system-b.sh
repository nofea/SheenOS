#!/bin/sh
# Writes the dev rootfs (ext4) raw to the phone's system_b partition over SSH.
# The phone must be running the RAM-boot image (`make boot-ram`): the bootloader
# refuses to flash system_b, and the RAM-boot system does not mount it
# (decision 23). Usage: install-system-b.sh ROOTFS.ext4
set -eu

IMAGE=${1:?usage: install-system-b.sh ROOTFS.ext4}
PHONE=root@172.16.42.1

# Runs a command on the phone. Every RAM boot generates a new dropbear host key,
# so there is no key to pin; the link is a direct USB cable. Keeping these keys
# out of known_hosts also keeps them from clashing with the installed system's
# own key, which is checked normally (decision 22).
phone() {
    ssh -o StrictHostKeyChecking=no -o UserKnownHostsFile=/dev/null -o LogLevel=ERROR \
        -o ConnectTimeout=10 "$PHONE" "$@"
}

if [ ! -f "$IMAGE" ]; then
    echo "$IMAGE not found: run 'make build' first" >&2
    exit 1
fi

image_bytes=$(stat -L -c %s "$IMAGE")

# The read-back below counts 512-byte sectors (busybox head has no -c).
# ext4 images are whole blocks, so this only fails on a broken file.
if [ $((image_bytes % 512)) -ne 0 ]; then
    echo "$IMAGE is not a whole number of 512-byte sectors" >&2
    exit 1
fi

# Finds system_b by its GPT name in sysfs, which works even if udevd doesn't run.
# Refuses anything but an unmounted partition on a SheenOS dev system.
target=$(phone sh -s <<'EOF'
set -eu
test -f /etc/sheen/dev-image || { echo "not a SheenOS dev image" >&2; exit 1; }
found=""

for uevent in /sys/class/block/*/uevent; do
    if grep -qx PARTNAME=system_b "$uevent"; then
        test -z "$found" || { echo "more than one system_b partition" >&2; exit 1; }
        found=$(basename "$(dirname "$uevent")")
    fi
done

test -n "$found" || { echo "no system_b partition" >&2; exit 1; }

# The root filesystem is listed as /dev/root, so its device number is compared too.
root=$(mountpoint -d /)

if grep -q "^/dev/$found " /proc/mounts || [ "$root" = "$(cat "/sys/class/block/$found/dev")" ]; then
    echo "/dev/$found is mounted: boot with 'make boot-ram' first" >&2
    exit 1
fi

echo "$found $(cat "/sys/class/block/$found/size")"
EOF
)

device=${target% *}
sectors=${target#* }

# The device name comes from the phone and goes into a command line below.
case $device in
    mmcblk[0-9]p[0-9]*) ;;
    *) echo "unexpected device name '$device'" >&2; exit 1 ;;
esac

case $sectors in
    ''|*[!0-9]*) echo "unexpected partition size '$sectors'" >&2; exit 1 ;;
esac

if [ "$image_bytes" -gt $((sectors * 512)) ]; then
    echo "$IMAGE ($image_bytes bytes) is larger than system_b ($((sectors * 512)) bytes)" >&2
    exit 1
fi

echo "Writing $IMAGE ($image_bytes bytes) to system_b (/dev/$device)"
phone dd "of=/dev/$device" bs=4M < "$IMAGE"
phone sync

# Read back from the device, not the page cache, so the check covers the eMMC.
echo "Verifying"
expected=$(sha256sum < "$IMAGE")
expected=${expected%% *}
actual=$(phone "echo 3 > /proc/sys/vm/drop_caches && dd if=/dev/$device bs=512 count=$((image_bytes / 512)) 2>/dev/null | sha256sum")
actual=${actual%% *}

if [ "$expected" != "$actual" ]; then
    echo "verification failed: system_b has $actual, image has $expected" >&2
    exit 1
fi

echo "system_b verified ($expected)"
