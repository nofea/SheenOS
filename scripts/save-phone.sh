#!/bin/sh
# Copies what an install changes from the phone to the PC. Only reads from the phone.
#   system  both partition tables, boot_b and system_b, as a set that install-b and
#           flash-b can put back. The phone must run the RAM-boot image, so that
#           system_b isn't in use.
#   tables  only the partition tables, from the installed system, to compare them.
# Usage: save-phone.sh system|tables
set -eu

MODE=${1:-}
PHONE=root@172.16.42.1
NAME=sheenos-image-dev-sargo
# Only the host test sets this.
SAVED=${SAVED:-$HOME/.local/share/sheenos/phone}

# The Pixel 3a's eMMC. Another size means another device or a wrong reading.
DISK_SECTORS=122142720
# The first 34 sectors hold the table, the last 33 its backup.
BACKUP_START=$((DISK_SECTORS - 33))

case $MODE in
    # Every RAM boot has a new host key, which must not get into known_hosts.
    system) KEY_OPTIONS="-o StrictHostKeyChecking=no -o UserKnownHostsFile=/dev/null" ;;
    # The installed system keeps its key, so that is checked (decision 22).
    tables) KEY_OPTIONS="" ;;
    *) echo "usage: save-phone.sh system|tables" >&2; exit 1 ;;
esac

# Runs a command on the phone.
# Arguments: the command.
phone() {
    # shellcheck disable=SC2086 # several options, or none
    ssh $KEY_OPTIONS -o LogLevel=ERROR -o ConnectTimeout=10 "$PHONE" "$@"
}

# Stops with a message. Arguments: message.
stop() {
    echo "$1" >&2
    exit 1
}

# Stops unless a value from the phone is a plain number, as it goes into commands.
# Arguments: value.
must_be_number() {
    case $1 in
        '' | *[!0-9]*) stop "unexpected number from the phone: '$1'" ;;
    esac
}

# Reads a part of the phone's disk twice and stops if the copies differ.
# Arguments: first sector, number of sectors, file name.
save_table() {
    for copy in "$3" again; do
        phone "dd if=/dev/mmcblk0 bs=512 skip=$1 count=$2 2>/dev/null" > "$copy"
        test "$(stat -c %s "$copy")" -eq $(($2 * 512)) || stop "$3 is incomplete"
    done

    cmp "$3" again || stop "two readings of $3 differ"
    rm again
}

# Saves a whole partition and compares its checksum with one made on the phone.
# Arguments: kernel name, number of sectors, file name.
save_partition() {
    echo "Reading $3 ($(($2 / 2048)) MiB)"
    phone "dd if=/dev/$1 bs=4M 2>/dev/null" > "$3"
    test "$(stat -c %s "$3")" -eq $(($2 * 512)) || stop "$3 is incomplete"
    expected=$(phone "sha256sum /dev/$1")
    actual=$(sha256sum < "$3")
    test "${expected%% *}" = "${actual%% *}" || stop "$3 differs from the phone's /dev/$1"
}

# Prints the number of sectors of the disk, then kernel name and sectors of boot_b
# and of system_b. Refuses if one of the partitions isn't there exactly once.
answer=$(phone sh -s <<'EOF'
set -eu
test -f /etc/sheen/dev-image || { echo "not a SheenOS dev image" >&2; exit 1; }
answer=$(cat /sys/class/block/mmcblk0/size)

for name in boot_b system_b; do
    found=""

    for uevent in /sys/class/block/*/uevent; do
        if grep -qx "PARTNAME=$name" "$uevent"; then
            test -z "$found" || { echo "more than one $name partition" >&2; exit 1; }
            found=$(basename "$(dirname "$uevent")")
        fi
    done

    test -n "$found" || { echo "no $name partition" >&2; exit 1; }
    answer="$answer $found $(cat "/sys/class/block/$found/size")"
done

# The root filesystem is listed as /dev/root, so its device number is compared too.
root=$(mountpoint -d /)

if grep -q "^/dev/$found " /proc/mounts || [ "$root" = "$(cat "/sys/class/block/$found/dev")" ]; then
    echo "$answer in-use"
else
    echo "$answer free"
fi
EOF
)

read -r disk_sectors boot boot_sectors system system_sectors state rest <<EOF
$answer
EOF

for number in "$disk_sectors" "$boot_sectors" "$system_sectors"; do
    must_be_number "$number"
done

for device in "$boot" "$system"; do
    case $device in
        mmcblk0p[0-9] | mmcblk0p[0-9][0-9]) ;;
        *) stop "unexpected device name from the phone: '$device'" ;;
    esac
done

test -z "$rest" || stop "unexpected answer from the phone: '$answer'"
test "$disk_sectors" -eq "$DISK_SECTORS" || stop "the disk has $disk_sectors sectors, not $DISK_SECTORS"

if [ "$MODE" = system ] && [ "$state" != free ]; then
    stop "system_b is in use: boot with 'make boot-ram' first"
fi

# system_b holds the phone's SSH host key.
umask 077
mkdir -p "$SAVED"
folder=$SAVED/$(date +%Y%m%d-%H%M%S)-$MODE
# It gets its name at the end, so an unfinished copy can't be mistaken for a good one.
mkdir "$folder.unfinished"
cd "$folder.unfinished"

save_table 0 34 gpt-primary.bin
save_table "$BACKUP_START" 33 gpt-backup.bin

if [ "$MODE" = system ]; then
    # 1 GiB is left over for the PC itself.
    needed=$(((boot_sectors + system_sectors) / 2 + 1048576))
    available=$(df -Pk . | awk 'NR == 2 { print $4 }')
    test "$available" -gt "$needed" || stop "not enough space here: $needed KiB needed, $available KiB free"

    save_partition "$boot" "$boot_sectors" "$NAME-boot.img"
    save_partition "$system" "$system_sectors" "$NAME.rootfs.ext4"
fi

checksums=$(sha256sum -- *)
echo "$checksums" > SHA256SUMS
sync
sha256sum --check --strict SHA256SUMS
chmod a-w ./*
mv "$folder.unfinished" "$folder"
echo "Saved in $folder"
