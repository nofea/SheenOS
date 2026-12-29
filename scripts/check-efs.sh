#!/bin/sh
# Compares the modem's EFS data on the phone with the first copy on the PC, which is the
# only reference (FR-38, T18). Only reads. Works in a RAM boot and on the installed system.
# Usage: check-efs.sh
set -eu

# Only the host test sets this.
SAVED=${SAVED:-$HOME/.local/share/sheenos/phone}
# shellcheck source=scripts/phone-lib.sh
. "$(dirname "$0")/phone-lib.sh"

reference=$(oldest_copy modemst1.img)
test -n "$reference" || stop "no copy of the EFS data in $SAVED: run 'make save-phone' from the known-good image first"
echo "Reference: $reference"
(cd "$reference" && sha256sum --check --strict --quiet SHA256SUMS) || stop "the reference $reference is damaged"

# shellcheck disable=SC2086 # several names
partitions=$(find_partitions phone_unchecked $EFS_PARTITIONS)
result=0

while read -r name device _ _; do
    # Without -n, ssh would read the list that this loop reads.
    actual=$(phone_unchecked "sha256sum /dev/$device" < /dev/null)
    expected=$(sha256sum < "$reference/$name.img")

    if [ "${actual%% *}" = "${expected%% *}" ]; then
        echo "$name is unchanged"
    else
        echo "$name DIFFERS from the reference"
        result=1
    fi
done <<EOF
$partitions
EOF

if [ "$result" -ne 0 ]; then
    echo "STOP: turn the phone off, install nothing, boot no M3 image again, and ask." >&2
    exit 1
fi

echo "the EFS data is unchanged"
