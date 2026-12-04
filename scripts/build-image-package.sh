#!/bin/sh
# Build and sign the Nura package of Tarot's Android image.
# Usage: scripts/build-image-package.sh IMAGE [OUTPUT_DIRECTORY]   (default: target/apk)
#
# IMAGE is the output of android/build-image.sh. The builder image is the one that
# scripts/build-package.sh uses.
set -eu
[ "$#" -ge 1 ] || { sed -n '2,3s/^# //p' "$0" >&2; exit 2; }
tarot_repo=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
tarot_android=$(realpath "$1")
tarot_output=${2:-"$tarot_repo/target/apk"}
tarot_image=${TAROT_BUILDER_IMAGE:-localhost/tarot-package-builder:3.24}

# "20261204180245 7bf5931726ad" becomes 14.20261204.180245.
read -r tarot_stamp tarot_patches < "$tarot_android/version"
tarot_version=14.${tarot_stamp%??????}.${tarot_stamp#????????}
mkdir -p "$tarot_output"
tarot_output=$(realpath "$tarot_output")
echo "Packaging Android image $tarot_version ($tarot_patches)"
podman run --rm --network=none --security-opt label=disable \
    -v "$tarot_repo/packaging/nura/tarot-android-image:/input:ro" \
    -v "$tarot_android:/image:ro" -v "$tarot_output:/output" \
    -e CBUILD=x86_64-alpine-linux-musl -e CHOST=aarch64-alpine-linux-musl -e CARCH=aarch64 \
    -e TAROT_IMAGE=/image -e TAROT_IMAGE_VERSION="$tarot_version" \
    "$tarot_image" sh -euc '
        install -d -o builder -g abuild /home/builder/build/tarot-android-image
        install -o builder -g abuild -m 644 /input/APKBUILD /home/builder/build/tarot-android-image/
        su builder -c "cd ~/build/tarot-android-image && REPODEST=/home/builder/out abuild -d -f"
        cp /home/builder/out/build/aarch64/*.apk /output/'
ls -l "$tarot_output/tarot-android-image-$tarot_version"*.apk
