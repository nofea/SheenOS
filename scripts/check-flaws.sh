#!/bin/sh
# Fails if an image has a known flaw above the limits of decision 45 (NFR-06, T7):
#   packages that handle radio or network data   7.0 or higher, or without a score
#   the kernel's network code                    the same
#   everything else                              9.0 or higher
# A flaw that the configuration lists as an exception passes. Everything that is still
# open gets printed, so the list can be summed up for the owner.
#
# Usage: check-flaws.sh REPORT CONFIG CVELIST
#   REPORT   the image's report from sbom-cve-check, in the format of oe-core's cve-check
#   CONFIG   the network packages and the exceptions (meta-sheenos/conf/known-flaws.toml)
#   CVELIST  a checkout of CVEProject/cvelistV5, which says what files a kernel flaw is in
set -eu

REPORT=${1:?usage: check-flaws.sh REPORT CONFIG CVELIST}
CONFIG=${2:?usage: check-flaws.sh REPORT CONFIG CVELIST}
CVELIST=${3:?usage: check-flaws.sh REPORT CONFIG CVELIST}
NETWORK_LIMIT=7.0
OTHER_LIMIT=9.0

# Stops with a message. Arguments: message.
stop() {
    echo "check-flaws: $1" >&2
    exit 1
}

for path in "$REPORT" "$CONFIG" "$CVELIST/cves"; do
    test -e "$path" || stop "$path not found"
done

WORK=$(mktemp -d)
trap 'rm -rf "$WORK"' EXIT

# --- Configuration -----------------------------------------------------------

KERNEL=$(yq -p toml -o yaml '.kernel' "$CONFIG")
export KERNEL
yq -p toml -o yaml '.network_packages[]' "$CONFIG" > "$WORK/network"

# An exception has to name one flaw in one package, and say why and since when.
bad=$(yq -p toml -o json -I 0 '.exception // [] | .[] | select(
    ((keys | sort | join(",")) != "cve,date,package,reason")
    or ((.cve | test("^CVE-[0-9]{4}-[0-9]{4,}$")) | not)
    or ((.date | test("^[0-9]{4}-[0-9]{2}-[0-9]{2}$")) | not)
    or .package == "" or .reason == "")' "$CONFIG")
test -z "$bad" || stop "bad exception in $CONFIG: $bad"

yq -p toml -o tsv '[.exception // [] | .[] | [.package, .cve, .date, .reason]]' "$CONFIG" > "$WORK/exceptions"

# --- Report ------------------------------------------------------------------

yq -p json -o yaml '.package[].name' "$REPORT" > "$WORK/packages"

# A report that lacks a package says nothing about its flaws.
while read -r package; do
    grep -qxF -- "$package" "$WORK/packages" || stop "the report has no package $package"
done <<EOF
$KERNEL
$(cat "$WORK/network")
EOF

# Any status but these two counts as open, also one that the tool may add later.
# shellcheck disable=SC2016 # $name belongs to yq
yq -p json -o tsv '[.package[] | .name as $name | .issue[]
    | select(.status != "Patched" and .status != "Ignored")
    | [$name, .id, .scorev2, .scorev3, .scorev4]]' "$REPORT" > "$WORK/open"

# --- Kernel flaws in network code --------------------------------------------

# Prints "network" if a kernel flaw is in network code, or if nobody says where it is.
# Arguments: flaw.
kernel_area() {
    year=${1#CVE-}
    number=${year#*-}
    file=$CVELIST/cves/${year%%-*}/${number%???}xxx/$1.json
    sources=""

    if [ -f "$file" ]; then
        sources=$(yq -p json -o yaml '.containers.cna.affected[].programFiles // [] | .[]' "$file")
    fi

    if [ -z "$sources" ] || echo "$sources" | grep -qE '^(net|drivers/net|include/net|include/uapi/linux/netfilter)/'; then
        echo network
    fi
}

while read -r package flaw _; do
    if [ "$package" = "$KERNEL" ] && [ -n "$(kernel_area "$flaw")" ]; then
        echo "$flaw"
    fi
done < "$WORK/open" > "$WORK/kernel-network"

# --- Verdict -----------------------------------------------------------------

awk -F '\t' -v network_limit="$NETWORK_LIMIT" -v other_limit="$OTHER_LIMIT" -v kernel="$KERNEL" -v work="$WORK" '
    FILENAME == work "/network" { network[$1] = 1; next }
    FILENAME == work "/kernel-network" { network[kernel, $1] = 1; next }
    FILENAME == work "/exceptions" { reason[$1, $2] = $4 " (" $3 ")"; next }
    {
        # CVSS 2 is only used if there is nothing newer.
        score = ($4 + 0 > $5 + 0) ? $4 : $5

        if (score + 0 == 0) {
            score = $3
        }

        parses_network_data = ($1 in network) || (($1, $2) in network)
        above = score + 0 >= (parses_network_data ? network_limit : other_limit) + 0

        if (score + 0 == 0) {
            score = "unscored"
            above = parses_network_data
        }

        line = $1 " " $2 " " score (parses_network_data ? " network" : "")

        if (($1, $2) in reason) {
            used[$1, $2] = 1
            print "excepted  " line ": " reason[$1, $2]
        } else if (above) {
            failed++
            print "FAIL  " line
        } else {
            print "open  " line
        }
    }
    END {
        for (key in reason) {
            if (!(key in used)) {
                split(key, parts, SUBSEP)
                print "no longer needed: " parts[2] " for " parts[1]
            }
        }

        if (failed) {
            print "check-flaws: FAILED, " failed " flaws above the limits" > "/dev/stderr"
            exit 1
        }

        print "check-flaws: passed"
    }' "$WORK/network" "$WORK/kernel-network" "$WORK/exceptions" "$WORK/open"
