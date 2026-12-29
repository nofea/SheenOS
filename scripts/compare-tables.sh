#!/bin/sh
# Compares two saved copies of the phone's partition tables. The slot flags of A and B
# partitions and the checksums that cover them may differ, and nothing else (NFR-01, T14).
# Usage: compare-tables.sh OLD_DIR NEW_DIR
set -eu

OLD=${1:?usage: compare-tables.sh OLD_DIR NEW_DIR}
NEW=${2:?usage: compare-tables.sh OLD_DIR NEW_DIR}
# Counted from 0. An entry has 128 bytes, and byte 54 of it holds the slot flags.
ENTRY=128
FLAGS=54
# In the primary table the entries follow after two sectors. An entry's name is in
# UTF-16 and starts at byte 56.
ENTRIES=1024
NAME=56
BOOT_B=14
SUCCESSFUL=64

# Prints the name of a partition. Arguments: entry, counted from 1.
name_of() {
    dd if="$OLD/gpt-primary.bin" bs=1 skip=$((ENTRIES + ($1 - 1) * ENTRY + NAME)) count=72 2>/dev/null | tr -cd 'a-zA-Z0-9_-'
}

# Prints every difference with what it is, and fails if one isn't allowed.
# Arguments: file name, where the entries start and end, where the header starts.
compare() {
    test "$(stat -c %s "$OLD/$1")" -eq "$(stat -c %s "$NEW/$1")" || { echo "$1: the sizes differ" >&2; return 1; }

    # Status 1 only means that they differ.
    differences=$(cmp -l "$OLD/$1" "$NEW/$1") || test $? -eq 1 || return 1

    # cmp counts from 1 and prints the values in octal.
    echo "$differences" | awk -v file="$1" -v first="$2" -v last="$3" -v header="$4" \
        -v entry="$ENTRY" -v flags="$FLAGS" -v slotted="$slotted" '
        NF {
            at = $1 - 1
            kind = "UNEXPECTED"

            number = int((at - first) / entry) + 1

            if (at >= first && at < last && (at - first) % entry == flags && index(slotted, " " number " ")) {
                kind = "slot flags of entry " number
            } else if ((at >= header + 16 && at < header + 20) || (at >= header + 88 && at < header + 92)) {
                kind = "checksum"
            } else {
                unexpected = 1
            }

            printf "%s: byte %d: octal %s -> %s: %s\n", file, at, $2, $3, kind
        }
        END { exit unexpected }'
}

if [ "$(name_of "$BOOT_B")" != boot_b ]; then
    echo "entry $BOOT_B is '$(name_of "$BOOT_B")', not boot_b" >&2
    exit 1
fi

# The entries of A and B partitions, the only ones whose flags mean anything.
slotted=" "
number=1

while [ "$number" -le 128 ]; do
    case $(name_of "$number") in
        *_a | *_b) slotted="$slotted$number " ;;
    esac

    number=$((number + 1))
done

result=0
compare gpt-primary.bin 1024 17408 512 || result=1
compare gpt-backup.bin 0 16384 16384 || result=1

flags=$(od -An -tu1 -j $((ENTRIES + (BOOT_B - 1) * ENTRY + FLAGS)) -N 1 "$NEW/gpt-primary.bin" | tr -d ' ')

if [ $((flags & SUCCESSFUL)) -ne 0 ]; then
    echo "boot_b is marked successful in the new copy"
else
    echo "boot_b is NOT marked successful in the new copy"
fi

if [ "$result" -ne 0 ]; then
    echo "STOP: don't reboot or flash the phone. Keep both folders and ask." >&2
    exit 1
fi

echo "nothing but slot flags of A and B partitions and checksums differs; boot_b is entry $BOOT_B"
