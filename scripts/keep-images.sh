#!/bin/sh
# Copies the built images out of the build output, with their checksums, so that the
# images that were tested are the ones that get installed (decision 24).
# Usage: keep-images.sh DEPLOY_DIR
set -eu

DEPLOY=${1:?usage: keep-images.sh DEPLOY_DIR}
NAME=sheenos-image-dev-sargo
# Only the host test sets this.
KEPT=${KEPT:-$HOME/.local/share/sheenos/known-good}

# The link's target has the build's timestamp in its name.
target=$(basename "$(readlink "$DEPLOY/$NAME.rootfs.ext4")")
timestamp=${target#"$NAME.rootfs-"}
timestamp=${timestamp%.ext4}

case $timestamp in
    '' | *[!0-9]*) echo "no timestamp in the name of the rootfs image: '$target'" >&2; exit 1 ;;
esac

# `make check-flaws` writes the name of the image that passed (decision 45).
if [ "$(cat "$DEPLOY/$NAME.flaws-passed" 2>/dev/null)" != "$target" ]; then
    echo "$target hasn't passed the check for known flaws: see 'make check-flaws'" >&2
    exit 1
fi

if [ -e "$KEPT/$timestamp" ]; then
    echo "$KEPT/$timestamp already exists" >&2
    exit 1
fi

# It gets its name at the end, so an unfinished copy can't be mistaken for a good one.
unfinished=$KEPT/$timestamp.unfinished
rm -rf "$unfinished"
mkdir -p "$unfinished"

for image in "$NAME-boot.img" "$NAME-ramboot.img" "$NAME.rootfs.ext4"; do
    cp -L "$DEPLOY/$image" "$unfinished/$image"
    cmp "$DEPLOY/$image" "$unfinished/$image"
done

cd "$unfinished"
sha256sum "$NAME-boot.img" "$NAME-ramboot.img" "$NAME.rootfs.ext4" > SHA256SUMS
sync
sha256sum --check --strict SHA256SUMS
chmod a-w ./*
mv "$unfinished" "$KEPT/$timestamp"
echo "Kept. Use it with: DEPLOY=$KEPT/$timestamp"
