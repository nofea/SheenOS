# shellcheck shell=sh
# Shared by the scripts that read the phone's partitions over SSH. Sourced, never run.

PHONE=root@172.16.42.1
# The partitions that hold the modem's identity and calibration (FR-38).
# shellcheck disable=SC2034 # used by the scripts that source this file
EFS_PARTITIONS="modemst1 modemst2 fsg fsc"

# The Pixel 3a's eMMC. Another size means another device or a wrong reading.
DISK_SECTORS=122142720

# Runs a command on the phone, without checking its host key: every RAM boot has a new
# one, and it must not get into known_hosts. Never send a secret this way (T3).
# Arguments: the command.
phone_unchecked() {
    ssh -o StrictHostKeyChecking=no -o UserKnownHostsFile=/dev/null -o LogLevel=ERROR -o ConnectTimeout=10 \
        "$PHONE" "$@"
}

# Runs a command on the installed system, which keeps its host key (decision 22).
# Arguments: the command.
phone_checked() {
    ssh -o LogLevel=ERROR -o ConnectTimeout=10 "$PHONE" "$@"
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

# Stops unless a value from the phone is the kernel name of a partition of its disk, as it
# goes into commands. Arguments: value.
must_be_partition() {
    case $1 in
        mmcblk0p[0-9] | mmcblk0p[0-9][0-9]) ;;
        *) stop "unexpected device name from the phone: '$1'" ;;
    esac
}

# Prints one line for each partition: name, kernel name, sectors, and "in-use" or "free".
# Stops if the phone doesn't run a SheenOS developer image, or if a partition isn't there
# exactly once. The kernel names are checked, because they go into commands.
# Arguments: phone_checked or phone_unchecked, partition names.
find_partitions() {
    run=$1
    shift
    # The root filesystem is listed as /dev/root, so its device number is compared too.
    found=$("$run" sh -s -- "$@" <<'EOF'
set -eu
test -f /etc/sheen/dev-image || { echo "not a SheenOS dev image" >&2; exit 1; }
root=$(mountpoint -d /)

for name in "$@"; do
    device=""

    for uevent in /sys/class/block/*/uevent; do
        if grep -qx "PARTNAME=$name" "$uevent"; then
            test -z "$device" || { echo "more than one $name partition" >&2; exit 1; }
            device=$(basename "$(dirname "$uevent")")
        fi
    done

    test -n "$device" || { echo "no $name partition" >&2; exit 1; }

    if grep -q "^/dev/$device " /proc/mounts || [ "$root" = "$(cat "/sys/class/block/$device/dev")" ]; then
        state=in-use
    else
        state=free
    fi

    echo "$name $device $(cat "/sys/class/block/$device/size") $state"
done
EOF
    ) || exit 1

    for expected in "$@"; do
        read -r name device sectors state rest || stop "the phone's answer is incomplete"

        if [ "$name" != "$expected" ] || [ -n "$rest" ]; then
            stop "unexpected answer from the phone: '$name $device $sectors $state $rest'"
        fi

        must_be_number "$sectors"
        must_be_partition "$device"

        echo "$name $device $sectors $state"
    done <<EOF
$found
EOF
}

# Reads a part of the phone's disk twice and stops if the copies differ.
# Arguments: phone_checked or phone_unchecked, first sector, number of sectors, file name.
save_table() {
    for copy in "$4" again; do
        "$1" "dd if=/dev/mmcblk0 bs=512 skip=$2 count=$3 2>/dev/null" > "$copy"
        test "$(stat -c %s "$copy")" -eq $(($3 * 512)) || stop "$4 is incomplete"
    done

    cmp "$4" again || stop "two readings of $4 differ"
    rm again
}

# Saves the partition table and its backup into the current folder.
# Arguments: phone_checked or phone_unchecked.
save_tables() {
    # The first 34 sectors hold the table, the last 33 its backup.
    save_table "$1" 0 34 gpt-primary.bin
    save_table "$1" $((DISK_SECTORS - 33)) 33 gpt-backup.bin
}

# Stops unless the phone has the disk of a Pixel 3a.
# Arguments: phone_checked or phone_unchecked.
check_disk() {
    disk_sectors=$("$1" "cat /sys/class/block/mmcblk0/size")
    must_be_number "$disk_sectors"
    test "$disk_sectors" -eq "$DISK_SECTORS" || stop "the disk has $disk_sectors sectors, not $DISK_SECTORS"
}

# Prints the oldest finished copy that has a file, or nothing. Later ones may have been
# made after a change, so they must never become the reference (T2, T18).
# Arguments: file name. Uses SAVED.
oldest_copy() {
    # The names start with the date. Unfinished copies have another ending.
    for folder in "$SAVED"/*-system; do
        if [ -e "$folder/$1" ]; then
            echo "$folder"
            break
        fi
    done
}
