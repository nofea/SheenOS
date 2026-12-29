#!/bin/sh
# Erases the phone's data partition, userdata, and encrypts it with a passphrase that is
# typed here (FR-51, decision 44). Talks only to the installed system, whose host key is
# checked, because the passphrase goes over this connection (T19). The phone's side is
# sheen-data, which refuses every other partition.
# Usage: setup-data.sh
set -eu

# shellcheck source=scripts/phone-lib.sh
. "$(dirname "$0")/phone-lib.sh"

# Reads a line without showing it. The terminal is put right again however this ends.
# Arguments: what to ask for. Sets: REPLY.
ask_secretly() {
    printf '%s: ' "$1"
    stty -echo
    IFS= read -r REPLY || REPLY=""
    stty echo
    echo
}

test -t 0 || stop "the passphrase has to be typed: run this in a terminal"
trap 'stty echo' EXIT
trap 'exit 130' INT TERM

shown=$(phone_checked sheen-data show)
read -r device sectors state rest <<EOF
$shown
EOF

if [ -n "$rest" ] || [ -z "$state" ]; then
    stop "unexpected answer from the phone: '$shown'"
fi

must_be_partition "$device"
must_be_number "$sectors"

echo "This erases the phone's partition userdata: /dev/$device, $((sectors / 2097152)) GiB."

case $state in
    not-set-up) echo "It isn't encrypted yet. What is on it now is lost for good." ;;
    *) echo "It is ALREADY ENCRYPTED. Everything that SheenOS saved on it is lost for good." ;;
esac

echo "There is no recovery: if you forget the passphrase, the data is gone."
printf 'Type "erase userdata" to go on: '
IFS= read -r answer || answer=""
test "$answer" = "erase userdata" || stop "stopped; nothing was changed"

echo "The passphrase needs 12 to 128 letters, digits, spaces or signs of a US keyboard."
ask_secretly "Passphrase"
passphrase=$REPLY
ask_secretly "The same again"
test "$passphrase" = "$REPLY" || stop "they differ; nothing was changed"

# printf is part of the shell, so the passphrase is in no process's arguments. The phone
# checks its length and characters before it changes anything.
printf '%s\n' "$passphrase" | phone_checked sheen-data setup "$device" "$sectors"
echo "Done. The phone asks for the passphrase now."
