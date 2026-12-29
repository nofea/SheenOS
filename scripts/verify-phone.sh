#!/bin/sh
# Finds out whether the system installed on the phone was changed (FR-53, T2). The phone
# must have been started with `make boot-ram` from the same kept images, so that nothing on
# its storage has a say in the result. Only reads from the phone.
# Usage: verify-phone.sh KEPT_DIR
set -eu

KEPT=${1:?usage: verify-phone.sh KEPT_DIR}
SCRIPTS=$(cd "$(dirname "$0")" && pwd)
NAME=sheenos-image-dev-sargo
# Only the host test sets this.
SAVED=${SAVED:-$HOME/.local/share/sheenos/phone}
# shellcheck source=scripts/phone-lib.sh
. "$SCRIPTS/phone-lib.sh"

# Entries of boot_a and boot_b in the partition table, and the bit of byte 54 that says
# which slot starts.
BOOT_A=13
BOOT_B=14
ACTIVE=4

# Prints the flags of a partition's entry. Arguments: entry, counted from 1.
slot_flags() {
    od -An -tu1 -j $((1024 + ($1 - 1) * 128 + 54)) -N 1 "$LOCAL/new/gpt-primary.bin" | tr -d ' '
}

# Reports one kind of difference with what to do about it. Arguments: what differs, advice.
differs() {
    echo "DIFFERENT: $1" >&2
    echo "    $2" >&2
    result=1
}

(cd "$KEPT" && sha256sum --check --strict --quiet SHA256SUMS) || stop "$KEPT isn't a complete set of kept images"
reference=$(oldest_copy boot_a.img)
test -n "$reference" || stop "no copy of boot_a in $SAVED: 'make save-phone' has to run before an install"
(cd "$reference" && sha256sum --check --strict --quiet SHA256SUMS) || stop "the copy $reference is damaged"

check_disk phone_unchecked
partitions=$(find_partitions phone_unchecked boot_a boot_b system_b)

case $partitions in
    *" in-use"*) stop "the phone runs the installed system: boot with 'make boot-ram' first" ;;
esac

# Prints the kernel name of a partition. Arguments: its name.
device_of() {
    echo "$partitions" | sed -n "s/^$1 \([^ ]*\) .*/\1/p"
}

LOCAL=$(mktemp -d)
trap 'rm -rf "$LOCAL"' EXIT
result=0

echo "Comparing the partition tables with $reference"
mkdir "$LOCAL/new"
(cd "$LOCAL/new" && save_tables phone_unchecked)

if ! "$SCRIPTS/compare-tables.sh" "$reference" "$LOCAL/new"; then
    differs "the partition table" "Write nothing, don't restart the phone, and ask."
elif [ $(($(slot_flags $BOOT_B) & ACTIVE)) -eq 0 ] || [ $(($(slot_flags $BOOT_A) & ACTIVE)) -ne 0 ]; then
    differs "the active slot isn't B" "Reinstall slot B: make install-b, then make flash-b."
fi

echo "Comparing boot_a and boot_b"
expected=$(sha256sum < "$reference/boot_a.img")
actual=$(phone_unchecked "sha256sum /dev/$(device_of boot_a)")
test "${expected%% *}" = "${actual%% *}" || differs "boot_a" "Ask before doing anything else."

# The rest of the partition isn't part of the image, and the bootloader doesn't load it.
size=$(stat -c %s "$KEPT/$NAME-boot.img")
test $((size % 4096)) -eq 0 || stop "the kept boot image has an odd size"
expected=$(sha256sum < "$KEPT/$NAME-boot.img")
actual=$(phone_unchecked "dd if=/dev/$(device_of boot_b) bs=4096 count=$((size / 4096)) 2>/dev/null | sha256sum")
test "${expected%% *}" = "${actual%% *}" || differs "boot_b" "Reinstall slot B: make install-b, then make flash-b."

echo "Comparing every file of system_b"
expected=$(sha256sum < "$KEPT/$NAME.rootfs.ext4")
# The script goes to the phone as an argument, because its input is the image.
phone_unchecked "sh -c '$(sed "s/'/'\\\\''/g" "$SCRIPTS/verify-system.sh")' verify-system $(device_of system_b) ${expected%% *}" \
    < "$KEPT/$NAME.rootfs.ext4" || differs "system_b, or it can't be read" "Reinstall slot B: make install-b, then make flash-b."

if [ "$result" -ne 0 ]; then
    echo "The phone was CHANGED. Don't type the passphrase on it." >&2
    exit 1
fi

echo "The installed system is unchanged: $KEPT"
