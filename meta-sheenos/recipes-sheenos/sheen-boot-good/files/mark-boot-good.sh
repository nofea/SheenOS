#!/bin/sh
# Marks slot B as successfully booted, once this boot has proven itself good
# (decision 30). Without it the bootloader gives up on the slot after about
# three boots and stops in fastboot. Good means: the root filesystem is system_b,
# and every watched service kept running for 30 seconds. A service that is missing,
# or whose file is broken, doesn't run, so the slot stays unmarked. The ones after
# --dev are watched in developer images only: release images don't have them.
# Usage: mark-boot-good.sh SERVICE... [--dev SERVICE...]
set -eu

# Only the host test sets these; services start with an empty environment.
SYS=${SYS:-/sys}
PROC=${PROC:-/proc}
LINKS=${LINKS:-/run/sheen/boot-slot}
DEV_IMAGE=${DEV_IMAGE:-/etc/sheen/dev-image}
WATCH_SECONDS=30

watched=""

for service in "$@"; do
    if [ "$service" != --dev ]; then
        watched="$watched $service"
    elif [ ! -e "$DEV_IMAGE" ]; then
        break
    fi
done

if [ -z "$watched" ]; then
    echo "usage: mark-boot-good.sh SERVICE... [--dev SERVICE...]" >&2
    exit 1
fi

# Service names contain no spaces or wildcards.
# shellcheck disable=SC2086
set -- $watched

# Prints the kernel name of the one partition with the given GPT name.
# Arguments: GPT partition name.
partition() {
    found=""

    for uevent in "$SYS"/class/block/*/uevent; do
        if grep -qx "PARTNAME=$1" "$uevent"; then
            test -z "$found" || { echo "more than one $1 partition" >&2; return 1; }
            found=$(basename "$(dirname "$uevent")")
        fi
    done

    test -n "$found" || { echo "no $1 partition" >&2; return 1; }
    echo "$found"
}

# Prints the PIDs that the supervisor, this script's parent, started for a
# service. Other processes in its cgroup don't count: SSH sessions stay there
# after their listener has died.
# Arguments: service name.
service_process() {
    while read -r pid; do
        if grep -qx "PPid:[[:space:]]*$PPID" "$PROC/$pid/status" 2>/dev/null; then
            echo "$pid"
        fi
    done < "$SYS/fs/cgroup/$1/cgroup.procs"
}

# Prints one line per watched service with its process.
# Arguments: service names.
service_processes() {
    for service in "$@"; do
        echo "$service $(service_process "$service")"
    done
}

system_b=$(partition system_b)

# A RAM boot says nothing about whether slot B can boot.
if [ "$(mountpoint -d /)" != "$(cat "$SYS/class/block/$system_b/dev")" ]; then
    echo "not running from system_b: leaving the slot as it is"
    exit 0
fi

echo "watching for $WATCH_SECONDS s: $*"

# A service that restarts gets a new PID, so the same PIDs before and after mean
# that none of them crashed in between.
before=$(service_processes "$@")

for service in "$@"; do
    if ! echo "$before" | grep -q "^$service [0-9]"; then
        echo "$service is not running: not marking this boot as good" >&2
        exit 1
    fi
done

sleep "$WATCH_SECONDS"
after=$(service_processes "$@")

if [ "$before" != "$after" ]; then
    echo "a service stopped or restarted: not marking this boot as good" >&2
    echo "before: $before; after: $after" >&2
    exit 1
fi

# qbootctl only sees the partitions linked here, so it can't change the entry
# of any other one.
boot_a=$(partition boot_a)
boot_b=$(partition boot_b)
rm -rf "$LINKS"
mkdir -p "$LINKS"
ln -s "/dev/$boot_a" "$LINKS/boot_a"
ln -s "/dev/$boot_b" "$LINKS/boot_b"

# Tells a mark that this boot makes from one that was there before.
if qbootctl -n b | grep -q "is marked successful"; then
    echo "slot b was already marked successful"
    exit 0
fi

# A failure here still exits with success, because a failure exit makes the
# supervisor try again, and a partition table that won't take the flag must not be
# rewritten in a loop.
if ! qbootctl -m b || ! qbootctl -n b | grep -q "is marked successful"; then
    echo "slot b could not be marked successful; not trying again until the next boot" >&2
fi
