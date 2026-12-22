#!/bin/sh
# Proves that check-pins.sh accepts pinned sources and rejects each way a
# source can be left unpinned (NFR-05). Usage: check-pins-test.sh
set -eu

CHECK=$(dirname "$0")/check-pins.sh
COMMIT=0123456789abcdef0123456789abcdef01234567
WORK=$(mktemp -d)
trap 'rm -rf "$WORK"' EXIT
failures=0

# Runs the check on a fresh tree and compares the result.
# Arguments: test name, "pass" or "fail", kas file content, recipe content.
expect() {
    root=$WORK/tree
    rm -rf "$root"
    mkdir -p "$root/kas" "$root/meta-sheenos/recipes"
    printf '%s\n' "$3" > "$root/kas/test.yml"
    printf '%s\n' "$4" > "$root/meta-sheenos/recipes/test.bb"
    actual=pass
    "$CHECK" "$root" > "$WORK/output" 2>&1 || actual=fail

    if [ "$actual" != "$2" ]; then
        echo "check-pins: $1: expected $2, got $actual" >&2
        cat "$WORK/output" >&2
        failures=$((failures + 1))
    fi
}

# Prints a kas file with a local repo and one upstream repo.
# Arguments: extra lines for the upstream repo.
kas_file() {
    printf 'repos:\n  local:\n    layers:\n      meta-x:\n  upstream:\n    url: https://example.org/x\n%s\n' "$1"
}

PINNED=$(kas_file "    commit: $COMMIT")
RECIPE="SRCREV = \"$COMMIT\""

expect "pinned repo and local repo" pass "$PINNED" "$RECIPE"
expect "missing commit" fail "$(kas_file '    branch: main')" "$RECIPE"
expect "tag instead of a commit" fail "$(kas_file '    tag: v1')" "$RECIPE"
expect "short commit" fail "$(kas_file '    commit: 0123456')" "$RECIPE"
expect "branch name as commit" fail "$(kas_file '    commit: main')" "$RECIPE"
expect "invalid YAML" fail 'repos: [' "$RECIPE"
# shellcheck disable=SC2016 # ${AUTOREV} is bitbake syntax, not a shell variable
expect "AUTOREV in a recipe" fail "$PINNED" 'SRCREV = "${AUTOREV}"'
# shellcheck disable=SC2016
expect "AUTOREV in a kas file" fail "$PINNED
local_conf_header:
  x: |
    SRCREV:pn-x = \"\${AUTOREV}\"" "$RECIPE"

if [ "$failures" -ne 0 ]; then
    exit 1
fi

echo "check-pins: all cases passed"
