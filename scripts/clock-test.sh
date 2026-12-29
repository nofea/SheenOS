#!/bin/sh
# Proves that clock.sh brings the time back after a reboot, and leaves the clock
# unset rather than wrong when the RTC lost power or the stored time is damaged (FR-22).
# Usage: clock-test.sh

set -eu

SCRIPT=$(dirname "$0")/../meta-sheenos/recipes-sheenos/sheen-services/files/clock.sh
WORK=$(mktemp -d)
trap 'rm -rf "$WORK"' EXIT
export RTC="$WORK/rtc" STORE="$WORK/lib/clock" WORK
mkdir "$WORK/bin"
# The stub's body must reach its file unexpanded.
# shellcheck disable=SC2016
printf '#!/bin/sh\necho "$*" >> "$WORK/dates"\n[ ! -e "$WORK/broken" ]\n' > "$WORK/bin/date"
chmod +x "$WORK/bin/date"
failures=0

# Sets up a phone. Arguments: RTC reading or "none", stored line or "none".
phone() {
    rm -rf "$RTC" "${WORK:?}/lib" "$WORK/broken"
    : > "$WORK/dates"

    if [ "$1" != none ]; then
        echo "$1" > "$RTC"
    fi

    if [ "$2" != none ]; then
        mkdir "$WORK/lib"
        echo "$2" > "$STORE"
    fi
}

# Runs the script and compares the result.
# Arguments: test name, expected exit status, expected time set or "unset",
# expected stored line afterwards or "none", the script's arguments.
expect() {
    name=$1
    want="status $2, clock $3, stored $4"
    shift 4
    status=0
    PATH="$WORK/bin:$PATH" sh "$SCRIPT" "$@" > "$WORK/output" 2>&1 || status=$?
    clock=$(sed -n 's/^-u -s @//p' "$WORK/dates")
    stored=$(cat "$STORE" 2>/dev/null || echo none)
    got="status $status, clock ${clock:-unset}, stored $stored"

    if [ "$got" != "$want" ]; then
        echo "clock: $name: expected $want; got $got" >&2
        cat "$WORK/output" >&2
        failures=$((failures + 1))
    fi
}

phone 5000 none
expect "set from the PC" 0 1798000000 "1798000000 5000" set 1798000000

phone 9000 "1798000000 5000"
expect "set again" 0 1799000000 "1799000000 9000" set 1799000000

phone 5000 none
expect "2026 is the earliest" 0 1767225600 "1767225600 5000" set 1767225600

for wrong in 1767225599 0 -1 12x "" 01798000000 17980000000 "1798000000 1"; do
    phone 5000 "1798000000 4000"
    expect "refuse to set '$wrong'" 1 unset "1798000000 4000" set "$wrong"
done

phone none none
expect "set without an RTC" 1 1798000000 none set 1798000000

phone none "1797000000 5000"
expect "an old time is not kept without an RTC" 1 1798000000 none set 1798000000

phone 5000 none
: > "$WORK/broken"
expect "the clock can't be set" 1 1798000000 none set 1798000000

phone 5600 "1798000000 5000"
expect "restore" 0 1798000600 "1798000600 5600" restore

phone 5000 "1798000000 5000"
expect "restore within a second" 0 1798000000 "1798000000 5000" restore

phone 30 none
expect "never set" 0 unset none restore

# The time is lost for good: a later boot must not take the old one again.
phone 4999 "1798000000 5000"
expect "the RTC lost power" 0 unset none restore

phone none "1798000000 5000"
expect "restore without an RTC" 1 unset "1798000000 5000" restore

for damaged in "" 1798000000 "1798000000 x" "x 5000" "1798000000 5000 1" "1000 5000" "1798000000 010"; do
    phone 5600 "$damaged"
    expect "damaged file '$damaged'" 1 unset "$damaged" restore
done

phone 5600 "1798000000 5000"
expect "unknown command" 1 unset "1798000000 5000" other

if [ "$failures" -ne 0 ]; then
    exit 1
fi

echo "clock: all cases passed"
