#!/bin/sh
# Proves that settle-devices.sh waits for the devices, but that one stuck device
# can't keep the services that start after it, such as the screen, from starting (FR-03).
# Usage: settle-devices-test.sh

# The stubs' bodies must reach their files unexpanded.
# shellcheck disable=SC2016
set -eu

SCRIPT=$(dirname "$0")/../meta-sheenos/recipes-sheenos/sheen-services/files/settle-devices.sh
WORK=$(mktemp -d)
trap 'rm -rf "$WORK"' EXIT
export WORK
mkdir "$WORK/bin"
failures=0

# Writes a stand-in for a command. Arguments: command name, script body.
stub() {
    printf '#!/bin/sh\n%s\n' "$2" > "$WORK/bin/$1"
    chmod +x "$WORK/bin/$1"
}

# Runs the script with a udevadm that fails at one step, and compares the result.
# Arguments: test name, the udevadm command that fails (or "none"), expected exit
# status, expected calls to udevadm, expected output.
expect() {
    rm -f "$WORK/calls"
    : > "$WORK/calls"
    export FAILING="$2"
    status=0
    PATH="$WORK/bin:$PATH" sh "$SCRIPT" > "$WORK/output" 2>&1 || status=$?
    calls=$(tr '\n' ' ' < "$WORK/calls")

    if [ "$status" -ne "$3" ] || [ "$calls" != "$4 " ] || [ "$(cat "$WORK/output")" != "$5" ]; then
        echo "settle-devices: $1: got status $status, calls: $calls" >&2
        cat "$WORK/output" >&2
        failures=$((failures + 1))
    fi
}

stub udevadm 'echo "$1" >> "$WORK/calls"; [ "$1" != "$FAILING" ]'
stub sleep ':'

expect "devices ready" none 0 "control trigger trigger settle" ""
expect "a device is stuck" settle 0 "control trigger trigger settle" \
    "some devices still aren't ready after 30 s: going on without them"
expect "udevd doesn't answer" control 1 \
    "control control control control control control control control control control" "udevd doesn't answer"
expect "events can't be sent" trigger 1 "control trigger" ""

if [ "$failures" -ne 0 ]; then
    exit 1
fi

echo "settle-devices: all cases passed"
