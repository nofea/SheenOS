#!/bin/sh
# Copies what an install changes from the phone to the PC. Only reads from the phone.
#   system  both partition tables, boot_b and system_b, as a set that install-b and
#           flash-b can put back, boot_a (FR-53) and the modem's EFS data (FR-38). The
#           phone must run the RAM-boot image, so that system_b isn't in use.
#   tables  only the partition tables, from the installed system, to compare them.
# Usage: save-phone.sh system|tables
set -eu

MODE=${1:-}
NAME=sheenos-image-dev-sargo
# Only the host test sets this.
SAVED=${SAVED:-$HOME/.local/share/sheenos/phone}
# shellcheck source=scripts/phone-lib.sh
. "$(dirname "$0")/phone-lib.sh"

case $MODE in
    # Every RAM boot has a new host key; the installed system keeps its own.
    system) phone=phone_unchecked; names="boot_b system_b boot_a $EFS_PARTITIONS" ;;
    tables) phone=phone_checked; names=boot_b ;;
    *) echo "usage: save-phone.sh system|tables" >&2; exit 1 ;;
esac

# Saves a whole partition and compares its checksum with one made on the phone.
# Arguments: kernel name, number of sectors, file name.
save_partition() {
    echo "Reading $3 ($(($2 / 2048)) MiB)"
    "$phone" "dd if=/dev/$1 bs=4M 2>/dev/null" > "$3"
    test "$(stat -c %s "$3")" -eq $(($2 * 512)) || stop "$3 is incomplete"
    expected=$("$phone" "sha256sum /dev/$1")
    actual=$(sha256sum < "$3")
    test "${expected%% *}" = "${actual%% *}" || stop "$3 differs from the phone's /dev/$1"
}

check_disk "$phone"
# shellcheck disable=SC2086 # several names
partitions=$(find_partitions "$phone" $names)

if [ "$MODE" = system ]; then
    case $partitions in
        *" in-use"*) stop "a partition is in use, system_b on the installed system: boot with 'make boot-ram' first" ;;
    esac
fi

# system_b holds the phone's SSH host key, and the EFS data its identity.
umask 077
mkdir -p "$SAVED"
folder=$SAVED/$(date +%Y%m%d-%H%M%S)-$MODE
# It gets its name at the end, so an unfinished copy can't be mistaken for a good one.
mkdir "$folder.unfinished"
cd "$folder.unfinished"

save_tables "$phone"

if [ "$MODE" = system ]; then
    sectors=$(echo "$partitions" | awk '{ sum += $3 } END { printf "%d", sum }')
    # 1 GiB is left over for the PC itself.
    needed=$((sectors / 2 + 1048576))
    available=$(df -Pk . | awk 'NR == 2 { print $4 }')
    test "$available" -gt "$needed" || stop "not enough space here: $needed KiB needed, $available KiB free"

    while read -r name device size _; do
        case $name in
            # The names that install-b and flash-b look for.
            boot_b) file=$NAME-boot.img ;;
            system_b) file=$NAME.rootfs.ext4 ;;
            *) file=$name.img ;;
        esac

        # ssh would otherwise read the list that this loop reads.
        save_partition "$device" "$size" "$file" < /dev/null
    done <<EOF
$partitions
EOF
fi

checksums=$(sha256sum -- *)
echo "$checksums" > SHA256SUMS
sync
sha256sum --check --strict SHA256SUMS
chmod a-w ./*
mv "$folder.unfinished" "$folder"
echo "Saved in $folder"
