#!/bin/sh
# Keeps the time across a reboot (decision 37). Linux can read the phone's RTC but
# not set it, so the RTC counts from 1970. This stores what the RTC read when the
# clock was set, and works out the time from that at boot.
# Usage: clock.sh set SECONDS_SINCE_1970 | clock.sh restore
set -eu

# Only the host test sets these; services start with an empty environment.
RTC=${RTC:-/sys/class/rtc/rtc0/since_epoch}
# One line: the time, and what the RTC read at that time, both in seconds.
STORE=${STORE:-/var/lib/sheen/clock}

# Start of 2026. An earlier time is always wrong; the status bar has the same limit.
EARLIEST=1767225600

# Succeeds if the argument is a whole number that the shell can calculate with.
# Arguments: text.
is_number() {
    case $1 in
        # A leading zero would make it octal; more than 10 digits is after 2286.
        '' | *[!0-9]* | 0?* | ???????????*) return 1 ;;
    esac
}

# Prints the RTC's reading in seconds.
read_rtc() {
    reading=$(cat "$RTC" 2>/dev/null) || reading=""
    is_number "$reading" || { echo "can't read the RTC" >&2; return 1; }
    echo "$reading"
}

# Stores the time. A power loss never leaves half a line.
# Arguments: seconds since 1970, the RTC's reading at that time.
store() {
    mkdir -p "$(dirname "$STORE")"
    echo "$1 $2" > "$STORE.new"
    sync
    mv "$STORE.new" "$STORE"
    sync
}

# Sets the clock and stores the time for the next boots.
# Arguments: seconds since 1970.
set_clock() {
    if ! is_number "$1" || [ "$1" -lt "$EARLIEST" ]; then
        echo "not a time after 2025, in seconds since 1970: '$1'" >&2
        exit 1
    fi

    date -u -s "@$1" > /dev/null
    # If storing the new time fails, the old one must not come back at the next boot.
    rm -f "$STORE"
    rtc=$(read_rtc) || { echo "the time will be lost at the next reboot" >&2; exit 1; }
    store "$1" "$rtc"
    echo "the clock is set"
}

# Sets the clock from the stored time, or leaves it unset if that can't be trusted.
restore_clock() {
    if [ ! -e "$STORE" ]; then
        echo "the clock has not been set yet"
        exit 0
    fi

    read -r time stored_rtc < "$STORE" || true

    if ! is_number "$time" || ! is_number "$stored_rtc" || [ "$time" -lt "$EARLIEST" ]; then
        echo "$STORE is damaged: the clock stays unset" >&2
        exit 1
    fi

    rtc=$(read_rtc) || exit 1

    # It only counts up, so it lost power and nobody knows for how long.
    if [ "$rtc" -lt "$stored_rtc" ]; then
        rm "$STORE"
        echo "the RTC started again from zero: the clock stays unset" >&2
        exit 0
    fi

    time=$((time + rtc - stored_rtc))
    date -u -s "@$time" > /dev/null
    # The newest reading, so that the next boot notices an RTC that lost power.
    store "$time" "$rtc"
    echo "the clock is restored"
}

case "$#:${1:-}" in
    2:set) set_clock "$2" ;;
    1:restore) restore_clock ;;
    *) echo "usage: clock.sh set SECONDS_SINCE_1970 | clock.sh restore" >&2; exit 1 ;;
esac
