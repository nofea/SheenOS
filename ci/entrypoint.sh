#!/bin/sh
# Runs a command inside the SheenOS toolchain saved at image build time.
set -eu
# shellcheck disable=SC1091 # generated inside the image by ci/Containerfile
. /env/profile.sh
exec "$@"
