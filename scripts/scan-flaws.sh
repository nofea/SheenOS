#!/bin/sh
# Has sbom-cve-check compare the built image's list of contents (SBOM) with the flaw
# databases and writes a report for check-flaws.sh (decision 45). Runs inside
# kas-container, in the build folder. It isn't part of the image build, because an
# unchanged image has to be checked again when only the databases are newer.
# Usage: scan-flaws.sh
set -eu

DEPLOY=$PWD/tmp/deploy/images/sargo
NAME=sheenos-image-dev-sargo
SBOM=$DEPLOY/$NAME.rootfs.spdx.json
export SBOM_CVE_CHECK_DATABASES_DIR="$PWD/flaw-data"

# Stops with a message. Arguments: message.
stop() {
    echo "scan-flaws: $1" >&2
    exit 1
}

image=$(basename "$(readlink "$DEPLOY/$NAME.rootfs.ext4")" .ext4)
test "$(basename "$(readlink "$SBOM")" .spdx.json)" = "$image" || stop "the SBOM belongs to another build than the image"

# A kernel flaw in a file that isn't listed as compiled is left out. This file is always
# built, as a module; without it, the modules are missing and their flaws would be hidden.
grep -qE '"[^"]*/net/qrtr/af_qrtr\.c"' "$SBOM" || stop "the SBOM doesn't list the sources of the kernel modules"

bitbake -c addto_recipe_sysroot python3-sbom-cve-check-native
oe-run-native python3-sbom-cve-check-native sbom-cve-check --sbom-path "$SBOM" --disable-auto-updates \
    --export-process-native target --export-type yocto-cve-check-manifest --export-path "$DEPLOY/$NAME.flaws.json"
