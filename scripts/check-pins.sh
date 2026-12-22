#!/bin/sh
# Fails if an upstream source can move between two builds (NFR-05): a kas repo
# with a url: but no full commit:, or a recipe that follows a branch (AUTOREV).
# Usage: check-pins.sh [ROOT], where ROOT holds kas/ and meta-sheenos/.
set -eu

ROOT=${1:-.}
status=0
found=0

for file in "$ROOT"/kas/*; do
    case $file in
        *.yml|*.yaml|*.json) ;;
        *) continue ;;
    esac

    found=1

    # A repo without a url: is this repository itself, so git already pins it.
    unpinned=$(yq '.repos // {} | to_entries | .[]
        | select(.value.url != null)
        | select(.value.commit // "" | tostring | test("^[0-9a-f]{40}$") | not)
        | .key' "$file")

    if [ -n "$unpinned" ]; then
        echo "$file: no full 40-hex commit: for:" "$unpinned" >&2
        status=1
    fi
done

if [ "$found" -eq 0 ]; then
    echo "$ROOT/kas has no kas files to check" >&2
    exit 1
fi

# grep exits 1 for "no match" and 2 for an error, such as a missing directory.
grep_status=0
grep -rn AUTOREV "$ROOT/kas" "$ROOT/meta-sheenos" >&2 || grep_status=$?

case $grep_status in
    0) echo "AUTOREV follows a branch: set SRCREV to a commit" >&2; status=1 ;;
    1) ;;
    *) status=1 ;;
esac

exit "$status"
