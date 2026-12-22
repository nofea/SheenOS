#!/bin/sh
# Proves that mark-boot-good.sh marks the slot only after a good boot from
# system_b, and gives qbootctl nothing but the two boot partitions (NFR-01).
# Usage: mark-boot-good-test.sh

# The stubs' bodies must reach their files unexpanded.
# shellcheck disable=SC2016
set -eu

SCRIPT=$(dirname "$0")/../meta-sheenos/recipes-sheenos/sheen-boot-good/files/mark-boot-good.sh
WORK=$(mktemp -d)
trap 'rm -rf "$WORK"' EXIT
export SYS="$WORK/sys" PROC="$WORK/proc" LINKS="$WORK/links" WORK
failures=0

# Fakes a partition in sysfs. Arguments: kernel name, GPT name, device number.
add_partition() {
    mkdir -p "$SYS/class/block/$1"
    printf 'DEVNAME=%s\nPARTNAME=%s\n' "$1" "$2" > "$SYS/class/block/$1/uevent"
    echo "$3" > "$SYS/class/block/$1/dev"
}

# Fakes a running process. Arguments: service, PID, parent PID.
add_process() {
    mkdir -p "$PROC/$2" "$SYS/fs/cgroup/$1"
    printf 'Name:\tx\nPPid:\t%s\n' "$3" > "$PROC/$2/status"
    echo "$2" >> "$SYS/fs/cgroup/$1/cgroup.procs"
}

# Writes a stand-in for a command. Arguments: command name, script body.
stub() {
    printf '#!/bin/sh\n%s\n' "$2" > "$WORK/bin/$1"
    chmod +x "$WORK/bin/$1"
}

# Resets the fakes to a healthy boot from system_b.
healthy_boot() {
    rm -rf "$SYS" "$PROC" "$LINKS" "${WORK:?}/bin" "$WORK/calls" "$WORK/sleeps"
    mkdir -p "$WORK/bin"
    # The script's parent, the supervisor on the phone, is this test here.
    add_process sshd 100 $$
    add_process sshd 200 100
    add_process dhcpd 101 $$
    add_partition mmcblk0p13 boot_a 259:5
    add_partition mmcblk0p14 boot_b 259:6
    add_partition mmcblk0p22 modem_b 259:14
    add_partition mmcblk0p69 system_b 259:61
    stub mountpoint 'echo 259:61'
    stub sleep 'echo "$1" >> "$WORK/sleeps"'
    stub qbootctl 'echo "$*" >> "$WORK/calls"; ls "$LINKS" | tr "\n" " " >> "$WORK/calls"
if [ "$1" = -n ]; then echo "SLOT _b: is marked successful"; fi'
}

# Runs the script and compares the result.
# Arguments: test name, expected exit status, "marked" or "untouched".
expect() {
    status=0
    PATH="$WORK/bin:$PATH" "$SCRIPT" dhcpd sshd > "$WORK/output" 2>&1 || status=$?
    slot=untouched

    if grep -q '^-m b' "$WORK/calls" 2>/dev/null; then
        slot=marked
    fi

    if [ "$status" -ne "$2" ] || [ "$slot" != "$3" ]; then
        echo "mark-boot-good: $1: expected status $2 and $3, got $status and $slot" >&2
        cat "$WORK/output" >&2
        failures=$((failures + 1))
    fi
}

healthy_boot
expect "good boot" 0 marked

if [ "$(sed -n 2p "$WORK/calls")" != "boot_a boot_b -n b" ] || [ "$(cat "$WORK/sleeps")" != 30 ]; then
    echo "mark-boot-good: good boot: wrong links or watch time" >&2
    failures=$((failures + 1))
fi

if [ "$(readlink "$LINKS/boot_b")" != /dev/mmcblk0p14 ]; then
    echo "mark-boot-good: good boot: boot_b links to the wrong partition" >&2
    failures=$((failures + 1))
fi

healthy_boot
stub mountpoint 'echo 0:2'
expect "RAM boot" 0 untouched

healthy_boot
: > "$SYS/fs/cgroup/sshd/cgroup.procs"
expect "service down" 1 untouched

healthy_boot
stub sleep ': > "$SYS/fs/cgroup/dhcpd/cgroup.procs"'
expect "service crashing later" 1 untouched

healthy_boot
stub sleep 'mv "$PROC/101" "$PROC/102"; echo 102 > "$SYS/fs/cgroup/dhcpd/cgroup.procs"'
expect "service restarted" 1 untouched

# The SSH session outlives its listener, and init adopts it.
healthy_boot
rm -r "$PROC/100" "$PROC/200" "$SYS/fs/cgroup/sshd"
add_process sshd 200 1
expect "only an SSH session left" 1 untouched

healthy_boot
rm -r "$SYS/fs/cgroup/sshd"
expect "service never started" 1 untouched

healthy_boot
add_partition sda1 boot_b 8:1
expect "two boot_b partitions" 1 untouched

healthy_boot
stub qbootctl 'echo "$*" >> "$WORK/calls"; echo "SLOT _b: is not marked successful"'
expect "flag did not stick" 0 marked
grep -q "not trying again" "$WORK/output" || { echo "mark-boot-good: failure not logged" >&2; failures=$((failures + 1)); }

healthy_boot
stub qbootctl 'echo "$*" >> "$WORK/calls"; exit 1'
expect "write failed" 0 marked

if [ "$failures" -ne 0 ]; then
    exit 1
fi

echo "mark-boot-good: all cases passed"
