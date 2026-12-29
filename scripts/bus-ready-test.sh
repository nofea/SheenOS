#!/bin/sh
# Proves that bus-ready.sh waits for a bus that listens, not for one that left its socket.
# Usage: bus-ready-test.sh
set -eu

SCRIPT=$(cd "$(dirname "$0")/.." && pwd)/meta-sheenos/recipes-sheenos/sheen-network/files/bus-ready.sh
WORK=$(mktemp -d)
trap 'rm -rf "$WORK"' EXIT
export SOCKETS="$WORK/sockets" TRIES=2
failures=0

# Runs the script on a list of sockets. Arguments: test name, expected exit status, the list.
expect() {
    { echo "Num       RefCount Protocol Flags    Type St Inode Path"; echo "$3"; } > "$SOCKETS"
    status=0
    sh "$SCRIPT" 2> "$WORK/output" || status=$?

    if [ "$status" -ne "$2" ]; then
        echo "bus-ready: $1: expected status $2, got $status" >&2
        failures=$((failures + 1))
    fi
}

start="0000000000000000: 00000002 00000000"
expect "listening" 0 "$start 00010000 0001 01 4711 /run/dbus/system_bus_socket"
expect "nothing" 1 ""
expect "only a connection" 1 "$start 00000000 0001 03 4711 /run/dbus/system_bus_socket"
expect "another socket" 1 "$start 00010000 0001 01 4711 /run/dbus/system_bus_socket2"
expect "a socket elsewhere" 1 "$start 00010000 0001 01 4711 /tmp/run/dbus/system_bus_socket"

# A bus that is a little slow.
export TRIES=50
(sleep 1; echo "$start 00010000 0001 01 4711 /run/dbus/system_bus_socket" >> "$SOCKETS") &
expect "listens after a second" 0 ""
wait

if [ "$failures" -ne 0 ]; then
    exit 1
fi

echo "bus-ready: all cases passed"
