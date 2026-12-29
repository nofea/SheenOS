#!/bin/sh
# Proves that the copies made before an install are complete, or refused: the images
# (keep-images.sh), the phone's slot B, EFS data and partition tables (save-phone.sh),
# and the comparison of two tables (compare-tables.sh) and of the EFS data
# (check-efs.sh) (NFR-01, FR-38, T14, T18).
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

# Changes one byte for certain: the files are random, so any fixed value could be there
# already. Arguments: file, offset.
flip_byte() {
    value=$(od -An -tu1 -j "$2" -N 1 "$1" | tr -d ' ')
    # shellcheck disable=SC2059 # the format is the byte
    printf "\\$(printf %o $((255 - value)))" | dd of="$1" bs=1 seek="$2" conv=notrunc 2>/dev/null
}

# --- Images ------------------------------------------------------------------

mkdir -p "$WORK/deploy" "$WORK/bin"
head -c 1024 /dev/zero > "$WORK/deploy/$NAME-boot.img"
echo ramboot > "$WORK/deploy/$NAME-ramboot.img"
echo rootfs > "$WORK/deploy/$NAME.rootfs-20261229055209.ext4"
ln -s "$NAME.rootfs-20261229055209.ext4" "$WORK/deploy/$NAME.rootfs.ext4"
expect "an image that wasn't checked for known flaws" 1 "known flaws" "$SCRIPTS/keep-images.sh" "$WORK/deploy"
echo "$NAME.rootfs-20261228000000.ext4" > "$WORK/deploy/$NAME.flaws-passed"
expect "an image after one that passed" 1 "known flaws" "$SCRIPTS/keep-images.sh" "$WORK/deploy"
test ! -e "$KEPT" || fail "an image that wasn't checked: something was kept"
echo "$NAME.rootfs-20261229055209.ext4" > "$WORK/deploy/$NAME.flaws-passed"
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

if [ "$1 $2" = "sh -s" ]; then
    fake | "$@"
else
    echo "$*" | fake > "$WORK/command"
    echo "$*" >> "$WORK/commands"
    sh "$WORK/command" || exit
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
    add_partition mmcblk0p13 boot_a 259:5
    add_partition mmcblk0p12 fsg 259:4
    add_partition mmcblk0p42 fsc 259:34
    add_partition mmcblk0p46 modemst1 259:38
    add_partition mmcblk0p47 modemst2 259:39
}

new_phone
expect "save slot B" 0 "Saved in $SAVED/" "$SCRIPTS/save-phone.sh" system
folder=$(echo "$SAVED"/*-system)
cmp "$folder/$NAME-boot.img" "$WORK/phone/dev/mmcblk0p14" || fail "save slot B: wrong boot image"
cmp "$folder/$NAME.rootfs.ext4" "$WORK/phone/dev/mmcblk0p69" || fail "save slot B: wrong rootfs"
cmp "$folder/boot_a.img" "$WORK/phone/dev/mmcblk0p13" || fail "save slot B: wrong boot_a"
cmp "$folder/fsg.img" "$WORK/phone/dev/mmcblk0p12" || fail "save slot B: wrong fsg"
cmp "$folder/fsc.img" "$WORK/phone/dev/mmcblk0p42" || fail "save slot B: wrong fsc"
cmp "$folder/modemst1.img" "$WORK/phone/dev/mmcblk0p46" || fail "save slot B: wrong modemst1"
cmp "$folder/modemst2.img" "$WORK/phone/dev/mmcblk0p47" || fail "save slot B: wrong modemst2"
grep -q table "$folder/gpt-primary.bin" || fail "save slot B: wrong table"
grep -q backup "$folder/gpt-backup.bin" || fail "save slot B: wrong backup table"
test "$(stat -c %a "$SAVED")" = 700 || fail "save slot B: others can read the folder"
test "$(wc -l < "$folder/SHA256SUMS")" -eq 9 || fail "save slot B: wrong checksums"

# Nothing that writes may ever be sent. Arguments: test name.
only_reads() {
    if grep -vE '^(dd if=/dev/[^ ]*( (bs|skip|count)=[0-9M]+)* 2>/dev/null|sha256sum /dev/[a-z0-9]+|cat /sys/class/block/mmcblk0/size)$' "$WORK/commands"; then
        fail "$1: an unexpected command was sent"
    fi
}

only_reads "save slot B"

new_phone
echo 259:61 > "$WORK/phone/root"
expect "slot B in use" 1 "a partition is in use" "$SCRIPTS/save-phone.sh" system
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
expect "a size with a command in it" 1 "unexpected answer" "$SCRIPTS/save-phone.sh" system

new_phone
echo '40x96' > "$WORK/phone/sys/class/block/mmcblk0p69/size"
expect "a size that isn't a number" 1 "unexpected number" "$SCRIPTS/save-phone.sh" system

for mode in system tables; do
    new_phone
    rm "$WORK/phone/dev-image"
    expect "another system, $mode" 1 "not a SheenOS dev image" "$SCRIPTS/save-phone.sh" "$mode"
done

new_phone
truncate -s 1000 "$WORK/phone/dev/mmcblk0p69"
expect "an incomplete copy" 1 "is incomplete" "$SCRIPTS/save-phone.sh" system
test "$(cd "$SAVED" && echo *-system*)" = "$(cd "$SAVED" && echo *.unfinished)" || fail "an incomplete copy: looks finished"

new_phone
: > "$WORK/phone/unstable"
expect "a table that changes" 1 "two readings of gpt-primary.bin differ" "$SCRIPTS/save-phone.sh" system

for name in modemst1 fsc boot_a; do
    new_phone
    rm -r "$(dirname "$(grep -lx "PARTNAME=$name" "$WORK"/phone/sys/class/block/*/uevent)")"
    expect "no $name partition" 1 "no $name" "$SCRIPTS/save-phone.sh" system
done

expect "unknown mode" 1 "usage" "$SCRIPTS/save-phone.sh" other

# --- EFS data ----------------------------------------------------------------

new_phone
expect "EFS check without a copy" 1 "no copy of the EFS data" "$SCRIPTS/check-efs.sh"
expect "EFS check: first copy" 0 "Saved in $SAVED/" "$SCRIPTS/save-phone.sh" system
first=$SAVED/20260101-000000-system
mv "$SAVED"/*-system "$first"
rm "$WORK/commands"
expect "EFS data unchanged" 0 "the EFS data is unchanged" "$SCRIPTS/check-efs.sh"
grep -qF "$first" "$WORK/output" || fail "EFS data unchanged: the reference isn't named"
only_reads "EFS data unchanged"

echo 259:61 > "$WORK/phone/root"
expect "EFS check on the installed system" 0 "the EFS data is unchanged" "$SCRIPTS/check-efs.sh"

# A copy made after a change must not become the reference.
echo 0:2 > "$WORK/phone/root"
flip_byte "$WORK/phone/dev/mmcblk0p47" 77
expect "EFS check: a later copy" 0 "Saved in $SAVED/" "$SCRIPTS/save-phone.sh" system
expect "EFS data changed" 1 "modemst2 DIFFERS" "$SCRIPTS/check-efs.sh"
grep -qF "STOP" "$WORK/output" || fail "EFS data changed: no instruction to stop"
grep -qF "modemst1 is unchanged" "$WORK/output" || fail "EFS data changed: the others aren't reported"

new_phone
"$SCRIPTS/save-phone.sh" system > /dev/null
folder=$(echo "$SAVED"/*-system)
chmod u+w "$folder/fsg.img"
flip_byte "$folder/fsg.img" 0
expect "EFS check: a damaged reference" 1 "is damaged" "$SCRIPTS/check-efs.sh"

new_phone
mkdir -p "$SAVED/20250101-000000-system.unfinished" "$SAVED/20250101-000001-system"
: > "$SAVED/20250101-000000-system.unfinished/modemst1.img"
expect "EFS check: older folders without a finished EFS copy" 1 "no copy of the EFS data" "$SCRIPTS/check-efs.sh"
"$SCRIPTS/save-phone.sh" system > /dev/null
expect "EFS check: skips them" 0 "the EFS data is unchanged" "$SCRIPTS/check-efs.sh"

rm -r "$WORK/phone/sys/class/block/mmcblk0p42"
expect "EFS check: a partition is missing" 1 "no fsc" "$SCRIPTS/check-efs.sh"

# --- Verification ------------------------------------------------------------

# Stands in for the mounts and the comparison, which take a real system (make vm-test).
# It checks that the script and the image arrive unchanged.
fake_system() {
    cat > "$WORK/bin/mktemp" <<'EOF'
#!/bin/sh
case ${2:-} in
    /tmp/verify.*) mkdir "$WORK/on-phone"; echo "$WORK/on-phone" ;;
    *) exec /usr/bin/env -i PATH="${PATH#*:}" mktemp "$@" ;;
esac
EOF
    # shellcheck disable=SC2016 # expanded when it runs
    printf '#!/bin/sh\necho "$*" >> "$WORK/mounts"\n' > "$WORK/bin/mount"
    printf '#!/bin/sh\n' > "$WORK/bin/umount"
    # shellcheck disable=SC2016 # expanded when it runs
    printf '#!/bin/sh\ncmp "$WORK/on-phone/kept.ext4" "$WORK/set/%s.rootfs.ext4" && test ! -e "$WORK/phone/changed"\n' \
        "$NAME" > "$WORK/bin/sheen-verify"
    chmod +x "$WORK/bin/"*
}

# Sets the slot flags of boot_a and boot_b on the fake phone. Arguments: two octal values.
set_flags() {
    # shellcheck disable=SC2059 # the format is the byte
    printf "\\$1" | dd of="$WORK/phone/dev/mmcblk0" bs=1 seek=2614 conv=notrunc 2>/dev/null
    # shellcheck disable=SC2059 # the format is the byte
    printf "\\$2" | dd of="$WORK/phone/dev/mmcblk0" bs=1 seek=2742 conv=notrunc 2>/dev/null
}

# Makes a phone in a RAM boot whose slot B holds the kept images, with a saved copy.
installed_phone() {
    new_phone
    # Entries 13 and 14 of the table, with their names in UTF-16.
    printf 'b\0o\0o\0t\0_\0a\0' | dd of="$WORK/phone/dev/mmcblk0" bs=1 seek=2616 conv=notrunc 2>/dev/null
    printf 'b\0o\0o\0t\0_\0b\0' | dd of="$WORK/phone/dev/mmcblk0" bs=1 seek=2744 conv=notrunc 2>/dev/null
    set_flags 032 127
    "$SCRIPTS/save-phone.sh" system > /dev/null
    dd if="$WORK/set/$NAME-boot.img" of="$WORK/phone/dev/mmcblk0p14" conv=notrunc 2>/dev/null
    rm -f "$WORK/commands" "$WORK/mounts"
}

mkdir "$WORK/set"
head -c 8192 /dev/urandom > "$WORK/set/$NAME-boot.img"
echo ramboot > "$WORK/set/$NAME-ramboot.img"
head -c 100000 /dev/urandom > "$WORK/set/$NAME.rootfs.ext4"
(cd "$WORK/set" && sha256sum -- *.img *.ext4 > SHA256SUMS)
fake_system

installed_phone
expect "verify: unchanged" 0 "The installed system is unchanged" "$SCRIPTS/verify-phone.sh" "$WORK/set"
test "$(cut -d ' ' -f 1-4 "$WORK/mounts" | tr '\n' ' ')" \
    = "-t ext4 -o ro,loop,nosuid,nodev,noexec -t ext4 -o ro,noload,nosuid,nodev,noexec " || fail "verify: something is mounted writable"

if grep -E 'of=/dev|mkfs|flash|reboot' "$WORK/commands"; then
    fail "verify: a command that writes was sent"
fi

# A slot flag that the bootloader or boot-good changed is fine.
set_flags 032 27
expect "verify: other slot flags" 0 "is unchanged" "$SCRIPTS/verify-phone.sh" "$WORK/set"

set_flags 036 123
expect "verify: slot A is active" 1 "the active slot isn't B" "$SCRIPTS/verify-phone.sh" "$WORK/set"
grep -qF "Don't type the passphrase" "$WORK/output" || fail "verify: no warning"

installed_phone
printf X | dd of="$WORK/phone/dev/mmcblk0" bs=1 seek=1500 conv=notrunc 2>/dev/null
expect "verify: the table changed" 1 "DIFFERENT: the partition table" "$SCRIPTS/verify-phone.sh" "$WORK/set"
grep -qF "don't restart" "$WORK/output" || fail "verify: wrong advice for a changed table"

installed_phone
flip_byte "$WORK/phone/dev/mmcblk0p13" 2000000
expect "verify: boot_a changed" 1 "DIFFERENT: boot_a" "$SCRIPTS/verify-phone.sh" "$WORK/set"

installed_phone
flip_byte "$WORK/phone/dev/mmcblk0p14" 8191
expect "verify: boot_b changed" 1 "DIFFERENT: boot_b" "$SCRIPTS/verify-phone.sh" "$WORK/set"

installed_phone
: > "$WORK/phone/changed"
expect "verify: a file changed" 1 "DIFFERENT: system_b" "$SCRIPTS/verify-phone.sh" "$WORK/set"

installed_phone
echo 259:61 > "$WORK/phone/root"
expect "verify: the installed system runs" 1 "boot with 'make boot-ram'" "$SCRIPTS/verify-phone.sh" "$WORK/set"

installed_phone
echo >> "$WORK/set/$NAME.rootfs.ext4"
expect "verify: damaged kept images" 1 "isn't a complete set" "$SCRIPTS/verify-phone.sh" "$WORK/set"
rm "$WORK/bin/mktemp" "$WORK/bin/mount" "$WORK/bin/umount" "$WORK/bin/sheen-verify"

new_phone
expect "verify: nothing saved" 1 "isn't a complete set" "$SCRIPTS/verify-phone.sh" "$WORK/set"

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
