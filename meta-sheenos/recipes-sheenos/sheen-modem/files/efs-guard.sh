#!/bin/sh
# Makes the kernel refuse writes to the partitions that hold the modem's identity and
# calibration, which can't be made again (FR-38, T18). The modem's services start after
# this one, so without the guard none of them does. Changes nothing on the disk.
# Usage: efs-guard.sh
set -eu

# Only the host test sets these; services start with an empty environment.
SYS=${SYS:-/sys/class/block}
DEV=${DEV:-/dev}

for name in modemst1 modemst2 fsg fsc; do
    found=""

    for uevent in "$SYS"/*/uevent; do
        if grep -qx "PARTNAME=$name" "$uevent"; then
            test -z "$found" || { echo "more than one $name partition: the modem stays off" >&2; exit 1; }
            found=$(basename "$(dirname "$uevent")")
        fi
    done

    test -n "$found" || { echo "no $name partition: the modem stays off" >&2; exit 1; }
    blockdev --setro "$DEV/$found"

    # The kernel's own word for it.
    test "$(cat "$SYS/$found/ro")" = 1 || { echo "$name is still writable: the modem stays off" >&2; exit 1; }
done

echo "the EFS partitions are read-only"
