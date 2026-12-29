#!/bin/sh
# Waits until the bus takes connections, because its clients give up if it doesn't. They
# start after this one: a bus that runs isn't ready yet.
set -eu

# Only the host test sets these.
SOCKETS=${SOCKETS:-/proc/net/unix}
TRIES=${TRIES:-100}

# The kernel's list has the flag 00010000 for a socket that something listens on. A socket
# left by a bus that crashed is only a file.
until grep -qE '^[^ ]+ [^ ]+ [^ ]+ 00010000 .* /run/dbus/system_bus_socket$' "$SOCKETS"; do
    TRIES=$((TRIES - 1))

    if [ "$TRIES" -le 0 ]; then
        echo "the bus doesn't answer" >&2
        exit 1
    fi

    sleep 0.1
done
