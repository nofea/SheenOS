#!/bin/sh
# Proves that the copies made before an install are complete, or refused: the images
# (keep-images.sh), the phone's slot B and partition tables (save-phone.sh), and the
# comparison of two tables (compare-tables.sh) (NFR-01, T14).
# Usage: phone-copies-test.sh
set -eu

SCRIPTS=$(cd "$(dirname "$0")" && pwd)
NAME=sheenos-image-dev-sargo
SECTORS=122142720
WORK=$(mktemp -d)
trap 'rm -rf "$WORK"' EXIT
export WORK KEPT="$WORK/kept" SAVED="$WORK/saved" PATH="$WORK/bin:$PATH"
failures=0

# Reports a failed case. Arguments: what went wrong.
fail() {
    echo "phone-copies: $1" >&2
    cat "$WORK/output" >&2
    failures=$((failures + 1))
}

# Runs a script and compares its exit status and one line of its output.
# Arguments: test name, expected exit status, text in the output, command.
expect() {
    name=$1
    wanted=$2
    text=$3
    shift 3
    status=0
    "$@" > "$WORK/output" 2>&1 || status=$?

    if [ "$status" -ne "$wanted" ] || ! grep -qF -- "$text" "$WORK/output"; then
        fail "$name: expected status $wanted and '$text', got $status"
    fi
}

# --- Images ------------------------------------------------------------------

mkdir -p "$WORK/deploy" "$WORK/bin"
head -c 1024 /dev/zero > "$WORK/deploy/$NAME-boot.img"
echo ramboot > "$WORK/deploy/$NAME-ramboot.img"
echo rootfs > "$WORK/deploy/$NAME.rootfs-20261229055209.ext4"
ln -s "$NAME.rootfs-20261229055209.ext4" "$WORK/deploy/$NAME.rootfs.ext4"
expect "keep images" 0 "DEPLOY=$KEPT/20261229055209" "$SCRIPTS/keep-images.sh" "$WORK/deploy"

if [ "$(cat "$KEPT/20261229055209/$NAME.rootfs.ext4")" != rootfs ] || [ -L "$KEPT/20261229055209/$NAME.rootfs.ext4" ]; then
    fail "keep images: the rootfs wasn't copied"
fi

expect "keep the same build twice" 1 "already exists" "$SCRIPTS/keep-images.sh" "$WORK/deploy"
ln -sf other.ext4 "$WORK/deploy/$NAME.rootfs.ext4"
expect "a rootfs without a timestamp" 1 "no timestamp" "$SCRIPTS/keep-images.sh" "$WORK/deploy"

# --- Phone -------------------------------------------------------------------

# Runs what the script sends to the phone here, on the fake phone's files.
cat > "$WORK/bin/ssh" <<'EOF'
#!/bin/sh
while [ "$1" = -o ]; do shift 2; done
shift
fake() { sed "s#/dev/mmc#$WORK/phone/dev/mmc#g; s#/sys/class#$WORK/phone/sys/class#g; s#/etc/sheen#$WORK/phone#g; s#/proc/mounts#$WORK/phone/mounts#g"; }

if [ "$*" = "sh -s" ]; then
    fake | sh -s
else
    echo "$*" | fake > "$WORK/command"
    echo "$*" >> "$WORK/commands"
    sh "$WORK/command"
fi

if [ -e "$WORK/phone/unstable" ]; then date +%N | dd of="$WORK/phone/dev/mmcblk0" bs=1 seek=600 conv=notrunc 2>/dev/null; fi
EOF
# shellcheck disable=SC2016 # expanded when it runs
printf '#!/bin/sh\ncat "$WORK/phone/root"\n' > "$WORK/bin/mountpoint"
chmod +x "$WORK/bin/ssh" "$WORK/bin/mountpoint"

# Fakes a partition with 4096 sectors. Arguments: kernel name, GPT name, device number.
add_partition() {
    mkdir -p "$WORK/phone/sys/class/block/$1"
    echo "PARTNAME=$2" > "$WORK/phone/sys/class/block/$1/uevent"
    echo 4096 > "$WORK/phone/sys/class/block/$1/size"
    echo "$3" > "$WORK/phone/sys/class/block/$1/dev"
    head -c 2097152 /dev/urandom > "$WORK/phone/dev/$1"
}

# Resets the fake phone to one that runs from RAM.
new_phone() {
    rm -rf "$WORK/phone" "$WORK/commands"
    chmod -R u+w "$SAVED" 2>/dev/null || true
    rm -rf "${SAVED:?}"
    mkdir -p "$WORK/phone/dev" "$WORK/phone/sys/class/block/mmcblk0"
    : > "$WORK/phone/dev-image"
    : > "$WORK/phone/mounts"
    echo 0:2 > "$WORK/phone/root"
    echo "$SECTORS" > "$WORK/phone/sys/class/block/mmcblk0/size"
    truncate -s $((SECTORS * 512)) "$WORK/phone/dev/mmcblk0"
    echo table | dd of="$WORK/phone/dev/mmcblk0" bs=512 seek=1 conv=notrunc 2>/dev/null
    echo backup | dd of="$WORK/phone/dev/mmcblk0" bs=512 seek=$((SECTORS - 1)) conv=notrunc 2>/dev/null
    add_partition mmcblk0p14 boot_b 259:6
    add_partition mmcblk0p69 system_b 259:61
}

new_phone
expect "save slot B" 0 "Saved in $SAVED/" "$SCRIPTS/save-phone.sh" system
folder=$(echo "$SAVED"/*-system)
cmp "$folder/$NAME-boot.img" "$WORK/phone/dev/mmcblk0p14" || fail "save slot B: wrong boot image"
cmp "$folder/$NAME.rootfs.ext4" "$WORK/phone/dev/mmcblk0p69" || fail "save slot B: wrong rootfs"
grep -q table "$folder/gpt-primary.bin" || fail "save slot B: wrong table"
grep -q backup "$folder/gpt-backup.bin" || fail "save slot B: wrong backup table"
test "$(stat -c %a "$SAVED")" = 700 || fail "save slot B: others can read the folder"
test "$(wc -l < "$folder/SHA256SUMS")" -eq 4 || fail "save slot B: wrong checksums"

# Nothing that writes may ever be sent.
if grep -vE '^(dd if=/dev/[^ ]*( (bs|skip|count)=[0-9M]+)* 2>/dev/null|sha256sum /dev/[a-z0-9]+)$' "$WORK/commands"; then
    fail "save slot B: an unexpected command was sent"
fi

new_phone
echo 259:61 > "$WORK/phone/root"
expect "slot B in use" 1 "system_b is in use" "$SCRIPTS/save-phone.sh" system
test ! -e "$SAVED" || fail "slot B in use: something was saved"
expect "install on slot B in use" 1 "is mounted" "$SCRIPTS/install-system-b.sh" "$WORK/deploy/$NAME-boot.img"
expect "tables of the installed system" 0 "Saved in $SAVED/" "$SCRIPTS/save-phone.sh" tables

new_phone
add_partition mmcblk0p70 system_b 259:62
expect "two system_b partitions" 1 "more than one system_b" "$SCRIPTS/save-phone.sh" system

new_phone
rm -r "$WORK/phone/sys/class/block/mmcblk0p14"
expect "no boot_b partition" 1 "no boot_b" "$SCRIPTS/save-phone.sh" system

new_phone
echo 1000 > "$WORK/phone/sys/class/block/mmcblk0/size"
expect "another disk" 1 "the disk has 1000 sectors" "$SCRIPTS/save-phone.sh" system

new_phone
echo '4096; reboot' > "$WORK/phone/sys/class/block/mmcblk0p69/size"
expect "a size that isn't a number" 1 "unexpected number" "$SCRIPTS/save-phone.sh" system

new_phone
truncate -s 1000 "$WORK/phone/dev/mmcblk0p69"
expect "an incomplete copy" 1 "is incomplete" "$SCRIPTS/save-phone.sh" system
test "$(cd "$SAVED" && echo *-system*)" = "$(cd "$SAVED" && echo *.unfinished)" || fail "an incomplete copy: looks finished"

new_phone
: > "$WORK/phone/unstable"
expect "a table that changes" 1 "two readings of gpt-primary.bin differ" "$SCRIPTS/save-phone.sh" system

expect "unknown mode" 1 "usage" "$SCRIPTS/save-phone.sh" other

# --- Tables ------------------------------------------------------------------

# Makes two equal copies of empty tables.
new_tables() {
    rm -rf "$WORK/old" "$WORK/new"
    mkdir "$WORK/old"
    head -c 17408 /dev/zero > "$WORK/old/gpt-primary.bin"
    head -c 16896 /dev/zero > "$WORK/old/gpt-backup.bin"
    # Entry 14, and entry 3 as one that belongs to no slot. The names are in UTF-16.
    printf 'b\0o\0o\0t\0_\0b\0' | dd of="$WORK/old/gpt-primary.bin" bs=1 seek=2744 conv=notrunc 2>/dev/null
    printf 'e\0f\0s\0' | dd of="$WORK/old/gpt-primary.bin" bs=1 seek=1336 conv=notrunc 2>/dev/null
    cp -r "$WORK/old" "$WORK/new"
}

# Changes one byte in the new copy. Arguments: file, offset from 0, octal value.
change() {
    # shellcheck disable=SC2059 # the format is the byte
    printf "\\$3" | dd of="$WORK/new/$1" bs=1 seek="$2" conv=notrunc 2>/dev/null
}

new_tables
expect "equal tables" 0 "boot_b is NOT marked" "$SCRIPTS/compare-tables.sh" "$WORK/old" "$WORK/new"

# The offsets are the ones seen on the phone on 2026-12-22, there counted from 1.
change gpt-primary.bin 2742 127
change gpt-primary.bin 528 1
change gpt-primary.bin 603 1
change gpt-backup.bin 1718 127
change gpt-backup.bin 16400 1
change gpt-backup.bin 16475 1
expect "boot_b marked" 0 "boot_b is marked successful" "$SCRIPTS/compare-tables.sh" "$WORK/old" "$WORK/new"
grep -qF "gpt-primary.bin: byte 2742: octal 0 -> 127: slot flags of entry 14" "$WORK/output" || fail "boot_b marked: not shown"

for place in "gpt-primary.bin 1334" "gpt-backup.bin 310" "gpt-primary.bin 2743" "gpt-primary.bin 532" "gpt-primary.bin 0" "gpt-backup.bin 16384" "gpt-backup.bin 100"; do
    new_tables
    # shellcheck disable=SC2086 # file and offset
    change $place 1
    expect "a change at $place" 1 "STOP" "$SCRIPTS/compare-tables.sh" "$WORK/old" "$WORK/new"
done

new_tables
printf X | dd of="$WORK/old/gpt-primary.bin" bs=1 seek=2744 conv=notrunc 2>/dev/null
expect "boot_b somewhere else" 1 "not boot_b" "$SCRIPTS/compare-tables.sh" "$WORK/old" "$WORK/new"

new_tables
echo >> "$WORK/new/gpt-backup.bin"
expect "a table with another size" 1 "the sizes differ" "$SCRIPTS/compare-tables.sh" "$WORK/old" "$WORK/new"

if [ "$failures" -ne 0 ]; then
    exit 1
fi

echo "phone-copies: all cases passed"
