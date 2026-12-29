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

# One device whose driver hangs must not keep the screen off, which would happen if
# this failed: services wait for it to succeed, and every retry would hang the same way.
if ! udevadm settle --timeout=30; then
    echo "some devices still aren't ready after 30 s: going on without them" >&2
fi
