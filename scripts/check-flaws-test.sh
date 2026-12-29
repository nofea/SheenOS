#!/bin/sh
# Proves that check-flaws.sh applies every rule of decision 45, on small made-up
# reports (NFR-06, T7). The flaw numbers don't exist.
# Usage: check-flaws-test.sh
set -eu

SCRIPT=$(cd "$(dirname "$0")" && pwd)/check-flaws.sh
WORK=$(mktemp -d)
trap 'rm -rf "$WORK"' EXIT
failures=0

# Adds a flaw to the report. Arguments: package, flaw, status, CVSS 3 score, CVSS 4 score, CVSS 2 score.
flaw() {
    PKG=$1 ID=$2 STATUS=$3 V3=$4 V4=${5:-0.0} V2=${6:-0.0} yq -p json -o json -i '
        (.package[] | select(.name == strenv(PKG)) | .issue) += [{
            "id": strenv(ID), "status": strenv(STATUS), "summary": "a \"summary\"\twith\nlines",
            "scorev2": strenv(V2), "scorev3": strenv(V3), "scorev4": strenv(V4)}]' "$WORK/report.json"
}

# Says which source files a kernel flaw is in. Arguments: flaw, files.
files() {
    number=${1##*-}
    folder=$WORK/cvelist/cves/2099/${number%???}xxx
    mkdir -p "$folder"
    id=$1
    shift
    printf '"%s"\n' "$@" | paste -sd, | sed 's/.*/{"containers":{"cna":{"affected":[{"programFiles":[&]},{"programFiles":[&]}]}}}/' \
        > "$folder/$id.json"
}

# Starts a new case: a report without flaws and a configuration without exceptions.
new_case() {
    rm -rf "$WORK/cvelist"
    mkdir -p "$WORK/cvelist/cves"
    cat > "$WORK/report.json" <<'EOF'
{"version": "1", "package": [
    {"name": "linux-sdm670", "version": "7.3.7", "issue": []},
    {"name": "wpa-supplicant", "version": "2.11", "issue": []},
    {"name": "ncurses", "version": "6.6", "issue": []}]}
EOF
    cat > "$WORK/config.toml" <<'EOF'
kernel = "linux-sdm670"
network_packages = ["wpa-supplicant"]
EOF
}

# Adds an exception. Arguments: flaw, package, reason, date.
except() {
    printf '\n[[exception]]\ncve = "%s"\npackage = "%s"\nreason = "%s"\ndate = "%s"\n' "$@" >> "$WORK/config.toml"
}

# Runs the gate and compares its exit status and one line of its output.
# Arguments: test name, expected exit status, text in the output.
expect() {
    status=0
    "$SCRIPT" "$WORK/report.json" "$WORK/config.toml" "$WORK/cvelist" > "$WORK/output" 2>&1 || status=$?

    if [ "$status" -ne "$2" ] || ! grep -qF -- "$3" "$WORK/output"; then
        echo "check-flaws: $1: expected status $2 and '$3', got $status" >&2
        cat "$WORK/output" >&2
        failures=$((failures + 1))
    fi
}

# --- Limits ------------------------------------------------------------------

new_case
expect "no flaws" 0 "passed"

new_case
flaw wpa-supplicant CVE-2099-0001 Unpatched 6.9
flaw ncurses CVE-2099-0002 Unpatched 8.9
expect "below both limits" 0 "passed"
grep -qF "CVE-2099-0002" "$WORK/output" || { echo "check-flaws: a flaw below the limit isn't listed" >&2; failures=1; }

new_case
flaw wpa-supplicant CVE-2099-0001 Unpatched 7.0
expect "network package at 7.0" 1 "FAIL  wpa-supplicant CVE-2099-0001 7.0"

new_case
flaw ncurses CVE-2099-0001 Unpatched 9.0
expect "other package at 9.0" 1 "FAIL  ncurses CVE-2099-0001 9.0"

new_case
flaw ncurses CVE-2099-0001 Unpatched 10.0
expect "a score with two digits" 1 "FAIL  ncurses CVE-2099-0001 10.0"

new_case
flaw ncurses CVE-2099-0001 Unpatched 5.0 9.3
expect "the higher of two scores counts" 1 "FAIL  ncurses CVE-2099-0001 9.3"

new_case
flaw wpa-supplicant CVE-2099-0001 Unpatched 0.0 0.0 7.5
expect "an old score counts if there is no other" 1 "FAIL  wpa-supplicant CVE-2099-0001 7.5"

new_case
flaw wpa-supplicant CVE-2099-0001 Unpatched 0.0
expect "network package without a score" 1 "FAIL  wpa-supplicant CVE-2099-0001 unscored"

new_case
flaw ncurses CVE-2099-0001 Unpatched 0.0
expect "other package without a score" 0 "passed"

new_case
flaw wpa-supplicant CVE-2099-0001 Patched 9.8
flaw wpa-supplicant CVE-2099-0002 Ignored 9.8
expect "fixed or not affected" 0 "passed"

new_case
flaw wpa-supplicant CVE-2099-0001 Unknown 9.8
expect "an unknown status counts as open" 1 "FAIL  wpa-supplicant CVE-2099-0001 9.8"

# --- Kernel ------------------------------------------------------------------

new_case
flaw linux-sdm670 CVE-2099-1001 Unpatched 7.8
files CVE-2099-1001 fs/ext4/inode.c include/net.h
expect "kernel flaw outside the network code" 0 "passed"

for file in net/qrtr/af_qrtr.c drivers/net/wireless/ath/ath10k/wmi.c include/net/tcp.h; do
    new_case
    flaw linux-sdm670 CVE-2099-1001 Unpatched 7.8
    files CVE-2099-1001 fs/ext4/inode.c "$file"
    expect "kernel flaw in $file" 1 "FAIL  linux-sdm670 CVE-2099-1001 7.8"
done

new_case
flaw linux-sdm670 CVE-2099-1001 Unpatched 0.0
files CVE-2099-1001 net/ipv6/route.c
expect "unscored kernel flaw in the network code" 1 "FAIL  linux-sdm670 CVE-2099-1001 unscored"

new_case
flaw linux-sdm670 CVE-2099-1001 Unpatched 9.1
files CVE-2099-1001 fs/ext4/inode.c
expect "kernel flaw at the general limit" 1 "FAIL  linux-sdm670 CVE-2099-1001 9.1"

new_case
flaw linux-sdm670 CVE-2099-1001 Unpatched 7.8
expect "kernel flaw that nothing is known about" 1 "FAIL  linux-sdm670 CVE-2099-1001 7.8"

# --- Exceptions --------------------------------------------------------------

new_case
flaw wpa-supplicant CVE-2099-0001 Unpatched 9.8
except CVE-2099-0001 wpa-supplicant "The part isn't built" 2026-12-29
expect "an exception" 0 "passed"
grep -qF "The part isn't built" "$WORK/output" || { echo "check-flaws: an exception isn't shown" >&2; failures=1; }

new_case
flaw wpa-supplicant CVE-2099-0001 Unpatched 9.8
except CVE-2099-0001 ncurses "The part isn't built" 2026-12-29
expect "an exception for another package" 1 "FAIL  wpa-supplicant CVE-2099-0001"

new_case
except CVE-2099-0001 wpa-supplicant "The part isn't built" 2026-12-29
expect "an exception that nothing needs" 0 "no longer needed: CVE-2099-0001"

new_case
except CVE-2099-0001 wpa-supplicant "" 2026-12-29
expect "an exception without a reason" 1 "bad exception"

new_case
except CVE-2099-0001 wpa-supplicant "The part isn't built" soon
expect "an exception without a date" 1 "bad exception"

new_case
except "CVE-2099-*" wpa-supplicant "The part isn't built" 2026-12-29
expect "an exception for many flaws" 1 "bad exception"

new_case
except CVE-2099-0001 wpa-supplicant "The part isn't built" 2026-12-29
echo 'until = "2027-01-01"' >> "$WORK/config.toml"
expect "an exception with an unknown key" 1 "bad exception"

# --- Reports that prove nothing ----------------------------------------------

new_case
echo '{"version": "1", "package": []}' > "$WORK/report.json"
expect "an empty report" 1 "no package linux-sdm670"

new_case
echo 'not json' > "$WORK/report.json"
expect "a broken report" 1 ""

new_case
rm "$WORK/report.json"
expect "a missing report" 1 "not found"

new_case
sed -i 's/"wpa-supplicant"/"wpa-suplicant"/' "$WORK/config.toml"
expect "a misspelt network package" 1 "no package wpa-suplicant"

new_case
rm -r "$WORK/cvelist"
expect "a missing database" 1 "not found"

if [ "$failures" -ne 0 ]; then
    exit 1
fi

echo "check-flaws: all cases passed"
