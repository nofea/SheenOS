#!/bin/sh
# Gets the newest databases of known flaws, the one source that isn't pinned (decision
# 45). Without a connection it keeps the ones that are there, but fails when a database is
# older than 7 days, also if its publisher has stopped updating it.
# Usage: update-flaw-data.sh FOLDER
set -eu

FOLDER=${1:?usage: update-flaw-data.sh FOLDER}
MAX_DAYS=7
# Only the host test sets these.
NVD_URL=${NVD_URL:-https://github.com/fkie-cad/nvd-json-data-feeds.git}
CVELIST_URL=${CVELIST_URL:-https://github.com/CVEProject/cvelistV5.git}

# Stops with a message. Arguments: message.
stop() {
    echo "update-flaw-data: $1" >&2
    exit 1
}

# Brings one database up to date, without its history. The names are the folders that
# sbom-cve-check looks for. Arguments: name, URL.
update() {
    if [ ! -d "$FOLDER/$1/.git" ]; then
        rm -rf "$FOLDER/$1.unfinished"
        git clone --quiet --depth 1 --single-branch --branch main "$2" "$FOLDER/$1.unfinished" \
            || stop "can't download $1"
        mv "$FOLDER/$1.unfinished" "$FOLDER/$1"
    elif git -C "$FOLDER/$1" fetch --quiet --depth 1 origin main; then
        git -C "$FOLDER/$1" reset --quiet --hard FETCH_HEAD
    else
        echo "update-flaw-data: can't update $1, using what is there" >&2
    fi

    published=$(git -C "$FOLDER/$1" log -1 --format=%ct)
    echo "$1 is from $(date -u -d "@$published" '+%Y-%m-%d %H:%M') UTC ($(git -C "$FOLDER/$1" rev-parse HEAD))"

    if [ $(($(date +%s) - published)) -gt $((MAX_DAYS * 86400)) ]; then
        stop "$1 is older than $MAX_DAYS days"
    fi
}

mkdir -p "$FOLDER"
update nvd-fkie "$NVD_URL"
update cvelist "$CVELIST_URL"
