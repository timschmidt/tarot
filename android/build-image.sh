#!/bin/sh
# Build Tarot's Android image.
# Usage: android/build-image.sh LEPTON_CHECKOUT ANDROID_TREE OUTPUT_DIRECTORY
#
# ANDROID_TREE holds the sources that Lepton's image-14/.buildscripts/
# update_repositories.sh fetches, with manifests/ added. The output is what
# tarot-android expects in /usr/share/lepton: rootfs/, seccomp.json and version.
# A first build takes hours and about 200 GB with the sources; later ones reuse
# ANDROID_TREE/out.
# KEEP_GOING=1 collects every error instead of stopping at the first.
set -eu
[ "$#" -eq 3 ] || { sed -n '2,3s/^# //p' "$0" >&2; exit 2; }
here=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
lepton=$(realpath "$1")
tree=$(realpath "$2")
mkdir -p "$3" "$tree/out/ccache"
output=$(realpath "$3")

podman image exists localhost/tarot-android-builder ||
    podman build -t localhost/tarot-android-builder -f "$here/Containerfile" "$here"
exec podman run --rm --userns=keep-id --security-opt label=disable --pids-limit=-1 \
    -v "$here:/tarot:ro" -v "$lepton:/lepton:ro" -v "$tree:/src" -v "$output:/output" \
    -e HOME=/tmp -e CCACHE_DIR=/src/out/ccache -e JOBS="${JOBS:-$(nproc)}" -e KEEP_GOING \
    -w /src localhost/tarot-android-builder bash /tarot/build-inside.sh
