#!/bin/sh
# The phone's part of verify-phone.sh: compares system_b with the kept rootfs image, which
# arrives on standard input (FR-53). Runs in a RAM boot. Both are mounted read-only, and
# system_b without replaying its journal, so nothing is written to the phone's storage.
# Usage: verify-system.sh PARTITION IMAGE_SHA256 < IMAGE, where PARTITION is a kernel name
set -eu

PARTITION=$1
EXPECTED=$2
# A new folder in RAM each time.
FOLDER=$(mktemp -d /tmp/verify.XXXXXX)

# Undoes the mounts, whatever happened.
cleanup() {
    umount "$FOLDER/installed" 2>/dev/null || true
    umount "$FOLDER/kept" 2>/dev/null || true
    rm -f "$FOLDER/kept.ext4"
    rmdir "$FOLDER/kept" "$FOLDER/installed" "$FOLDER" || true
}

trap cleanup EXIT
trap 'exit 130' INT TERM

mkdir "$FOLDER/kept" "$FOLDER/installed"
cat > "$FOLDER/kept.ext4"
actual=$(sha256sum < "$FOLDER/kept.ext4")
test "${actual%% *}" = "$EXPECTED" || { echo "the kept image arrived damaged" >&2; exit 1; }

mount -t ext4 -o ro,loop,nosuid,nodev,noexec "$FOLDER/kept.ext4" "$FOLDER/kept"
mount -t ext4 -o ro,noload,nosuid,nodev,noexec "/dev/$PARTITION" "$FOLDER/installed"
sheen-verify "$FOLDER/kept" "$FOLDER/installed"
