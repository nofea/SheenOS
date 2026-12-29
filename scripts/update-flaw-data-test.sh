#!/bin/sh
# Proves that the flaw databases are the newest ones, or at least not older than 7 days
# (decision 45), on small local repositories.
# Usage: update-flaw-data-test.sh
set -eu

SCRIPT=$(cd "$(dirname "$0")" && pwd)/update-flaw-data.sh
WORK=$(mktemp -d)
trap 'rm -rf "$WORK"' EXIT
export NVD_URL="file://$WORK/nvd" CVELIST_URL="file://$WORK/list"
export GIT_AUTHOR_NAME=test GIT_AUTHOR_EMAIL=test GIT_COMMITTER_NAME=test GIT_COMMITTER_EMAIL=test
export GIT_CONFIG_GLOBAL=/dev/null
failures=0

# Publishes a new state of an upstream database. Arguments: repository, content, age in days.
publish() {
    git -C "$WORK/$1" rm -rqf --ignore-unmatch . >/dev/null
    echo "$2" > "$WORK/$1/$2"
    git -C "$WORK/$1" add .
    when=$(($(date +%s) - $3 * 86400))
    GIT_AUTHOR_DATE="$when +0000" GIT_COMMITTER_DATE="$when +0000" git -C "$WORK/$1" commit -qm "$2"
}

# Runs the script and compares its exit status, one line of its output and the files.
# Arguments: test name, expected exit status, text in the output, expected files.
expect() {
    status=0
    "$SCRIPT" "$WORK/data" > "$WORK/output" 2>&1 || status=$?
    files=$(cd "$WORK/data" && echo nvd-fkie/* cvelist/*)

    if [ "$status" -ne "$2" ] || ! grep -qF -- "$3" "$WORK/output" || [ "$files" != "$4" ]; then
        echo "update-flaw-data: $1: expected status $2, '$3' and files '$4', got $status and '$files'" >&2
        cat "$WORK/output" >&2
        failures=$((failures + 1))
    fi
}

for repository in nvd list; do
    git init -q -b main "$WORK/$repository"
    publish "$repository" "$repository-1" 1
done

expect "first download" 0 "cvelist is from" "nvd-fkie/nvd-1 cvelist/list-1"

publish nvd nvd-2 0
publish list list-2 0
expect "newer data" 0 "cvelist is from" "nvd-fkie/nvd-2 cvelist/list-2"

mv "$WORK/list" "$WORK/away"
expect "no connection, fresh data" 0 "can't update cvelist" "nvd-fkie/nvd-2 cvelist/list-2"
mv "$WORK/away" "$WORK/list"

publish list list-3 6
expect "six days old" 0 "cvelist is from" "nvd-fkie/nvd-2 cvelist/list-3"

publish list list-4 8
expect "nothing new upstream for 8 days" 1 "older than 7 days" "nvd-fkie/nvd-2 cvelist/list-4"

mv "$WORK/list" "$WORK/away"
expect "no connection, old data" 1 "older than 7 days" "nvd-fkie/nvd-2 cvelist/list-4"
rm -rf "$WORK/data/cvelist"
expect "no connection, no data" 1 "can't download cvelist" "nvd-fkie/nvd-2 cvelist/*"

if [ "$failures" -ne 0 ]; then
    exit 1
fi

echo "update-flaw-data: all cases passed"
