#!/bin/sh
# Replays the kernel's "device added" events for udevd and waits until it has
# handled them all, which includes loading the devices' modules.
set -eu

# The supervisor starts this right after udevd, which may not be listening yet:
# events sent now would be lost, and "settle" calls it a success if there is no
# udevd. A reload fails without one, and otherwise returns once udevd has replied.
tries=10

until udevadm control --reload; do
    tries=$((tries - 1))

    if [ "$tries" -eq 0 ]; then
        echo "udevd doesn't answer" >&2
        exit 1
    fi

    sleep 1
done

# Subsystems first, so their rules apply before any of their devices appear.
udevadm trigger --type=subsystems --action=add
udevadm trigger --type=devices --action=add
udevadm settle --timeout=30
