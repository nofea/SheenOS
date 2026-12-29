#!/bin/sh
# Proves that no modem service can start while the EFS partitions are writable, and that a
# running modem is stopped before it gets new data (FR-38, T18).
# Usage: modem-scripts-test.sh
set -eu

FILES=$(cd "$(dirname "$0")/.." && pwd)/meta-sheenos/recipes-sheenos/sheen-modem/files
WORK=$(mktemp -d)
trap 'rm -rf "$WORK"' EXIT
export WORK PATH="$WORK/bin:$PATH" DEV="$WORK/dev" TRIES=3
failures=0

# Runs a script and compares its exit status and one line of its output.
# Arguments: test name, expected exit status, text in the output, script, arguments.
expect() {
    name=$1
    wanted=$2
    text=$3
    script=$4
    shift 4
    status=0
    sh "$FILES/$script" "$@" > "$WORK/output" 2>&1 || status=$?

    if [ "$status" -ne "$wanted" ] || ! grep -qF -- "$text" "$WORK/output"; then
        echo "modem-scripts: $name: expected status $wanted and '$text', got $status" >&2
        cat "$WORK/output" >&2
        failures=$((failures + 1))
    fi
}

# --- Guard -------------------------------------------------------------------

mkdir -p "$WORK/bin"
# Sets the kernel's flag, except for a device that is said to be stubborn.
cat > "$WORK/bin/blockdev" <<'EOF'
#!/bin/sh
echo "$*" >> "$WORK/calls"
[ "$1" = --setro ] || exit 1
device=$(basename "$2")
[ -e "$WORK/stubborn-$device" ] || echo 1 > "$WORK/block/$device/ro"
EOF
chmod +x "$WORK/bin/blockdev"

# Fakes the phone's four partitions, and others next to them.
new_disk() {
    rm -rf "$WORK/block" "$WORK/calls" "$WORK"/stubborn-*
    set -- 46 modemst1 47 modemst2 12 fsg 42 fsc 48 persist 69 system_b

    while [ $# -gt 0 ]; do
        mkdir -p "$WORK/block/mmcblk0p$1"
        printf 'DEVTYPE=partition\nPARTNAME=%s\n' "$2" > "$WORK/block/mmcblk0p$1/uevent"
        echo 0 > "$WORK/block/mmcblk0p$1/ro"
        shift 2
    done
}

export SYS="$WORK/block"
new_disk
expect "guard" 0 "are read-only" efs-guard.sh
test "$(sort "$WORK/calls" | sed "s#$DEV/##" | tr '\n' ' ')" \
    = "--setro mmcblk0p12 --setro mmcblk0p42 --setro mmcblk0p46 --setro mmcblk0p47 " \
    || { echo "modem-scripts: guard: wrong partitions" >&2; cat "$WORK/calls" >&2; failures=1; }

for partition in 12 42 46 47; do
    new_disk
    : > "$WORK/stubborn-mmcblk0p$partition"
    expect "guard: p$partition stays writable" 1 "still writable" efs-guard.sh

    new_disk
    rm -r "$WORK/block/mmcblk0p$partition"
    expect "guard: p$partition is missing" 1 "the modem stays off" efs-guard.sh
done

new_disk
cp -r "$WORK/block/mmcblk0p12" "$WORK/block/mmcblk0p99"
expect "guard: two fsg partitions" 1 "more than one fsg" efs-guard.sh

# --- Start -------------------------------------------------------------------

# Fakes the phone's processors. Arguments: state of the modem.
new_processors() {
    rm -rf "$WORK/remoteproc"
    mkdir -p "$WORK/remoteproc/remoteproc0/device" "$WORK/remoteproc/remoteproc1/device"
    echo "of:NremoteprocT(null)Cqcom,sdm670-adsp-pas" > "$WORK/remoteproc/remoteproc0/device/modalias"
    echo running > "$WORK/remoteproc/remoteproc0/state"
    echo "of:NremoteprocT(null)Cqcom,sdm670-mss-pil" > "$WORK/remoteproc/remoteproc1/device/modalias"
    echo "$1" > "$WORK/remoteproc/remoteproc1/state"
}

export SYS="$WORK/remoteproc"
new_processors offline
expect "start" 0 "started with -r -P" start-modem.sh echo started with -r -P
grep -q "stopping" "$WORK/output" && { echo "modem-scripts: start: stopped a modem that was off" >&2; failures=1; }

# The kernel takes a moment to report the new state.
new_processors running
(sleep 0.2; echo offline > "$WORK/remoteproc/remoteproc1/state") &
expect "start: the modem still runs" 0 "started" start-modem.sh echo started
grep -q "stopping the modem" "$WORK/output" || { echo "modem-scripts: start: didn't say so" >&2; failures=1; }
test "$(cat "$WORK/remoteproc/remoteproc0/state")" = running \
    || { echo "modem-scripts: start: stopped another processor" >&2; failures=1; }
wait

new_processors running
expect "start: the modem doesn't stop" 1 "doesn't stop" start-modem.sh echo started
grep -q "^started" "$WORK/output" && { echo "modem-scripts: start: started all the same" >&2; failures=1; }

rm -r "$WORK/remoteproc/remoteproc1"
expect "start: no modem" 1 "there is no modem" start-modem.sh echo started

if [ "$failures" -ne 0 ]; then
    exit 1
fi

echo "modem-scripts: all cases passed"
