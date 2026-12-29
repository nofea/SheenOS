#!/bin/sh
# Stops the modem and then starts rmtfs, which starts it again. What the modem writes stays
# in the memory of rmtfs, so a modem that outlived the last rmtfs would get old data from
# the new one (decision 41).
# Usage: start-modem.sh PROGRAM ARGUMENT...
set -eu

# Only the host test sets these; services start with an empty environment.
SYS=${SYS:-/sys/class/remoteproc}
TRIES=${TRIES:-100}

modem=""

for processor in "$SYS"/*; do
    # The other processors, for sound and computing, have other drivers.
    if grep -q 'mss-pil' "$processor/device/modalias" 2>/dev/null; then
        modem=$processor
    fi
done

test -n "$modem" || { echo "there is no modem" >&2; exit 1; }

if [ "$(cat "$modem/state")" != offline ]; then
    echo "stopping the modem first"
    echo stop > "$modem/state"
fi

until [ "$(cat "$modem/state")" = offline ]; do
    TRIES=$((TRIES - 1))
    test "$TRIES" -gt 0 || { echo "the modem doesn't stop" >&2; exit 1; }
    sleep 0.1
done

exec "$@"
