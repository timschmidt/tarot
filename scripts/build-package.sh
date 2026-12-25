#!/bin/sh
# Build and sign the AArch64 Nura packages from this working tree.
# TAROT_DEVICE names a phone to check that they are for it.
# Usage: scripts/build-package.sh [OUTPUT_DIRECTORY]   (default: target/apk)
#
# The builder image holds Alpine 3.24's abuild, Rust and clang, the AArch64 target
# root and the development signing key; docs/PACKAGING.md describes it. Sources
# are vendored from Cargo.lock first, so the build itself runs without a network.
#
# The same source gives the same packages, except for their signatures
# (scripts/check-reproducible.sh). Their time is that of the last commit.
#   TAROT_SIGNING_KEY  sign with this abuild key (its .pub beside it), not the image's
#   TAROT_BUILD_JOBS   how many compilers to run at once
set -eu
tarot_repo=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
tarot_output=${1:-"$tarot_repo/target/apk"}
. "$tarot_repo/scripts/target.sh"
[ "$tarot_arch" = aarch64 ] || {
    echo "$tarot_device is an $tarot_arch phone; the recipe and builder image are only for AArch64 so far. See docs/DEVICES.md." >&2
    exit 1
}
tarot_image=${TAROT_BUILDER_IMAGE:-localhost/tarot-package-builder:3.24}

SOURCE_DATE_EPOCH=${SOURCE_DATE_EPOCH:-$(git -C "$tarot_repo" log -1 --format=%ct 2>/dev/null || echo 0)}
export SOURCE_DATE_EPOCH

podman image exists "$tarot_image" || {
    echo "Missing builder image $tarot_image; see docs/PACKAGING.md." >&2; exit 1;
}
[ -f "$tarot_sdk/usr/lib/libxkbcommon.so.0" ] || {
    echo "Missing phone SDK at $tarot_sdk; see docs/BUILDING.md." >&2; exit 1;
}
mkdir -p "$tarot_output" "$tarot_repo/target"
# Cargo can miss changed sources under fixed timestamps, so start clean each time.
tarot_stage=$(mktemp -d "$tarot_repo/target/package.XXXXXX")
trap 'podman unshare rm -rf "$tarot_stage"' EXIT
trap 'exit 1' INT TERM

cd "$tarot_repo"
cargo vendor --locked --versioned-dirs "$tarot_stage/vendor" >/dev/null 2>&1
python3 -B scripts/package-source.py --vendor "$tarot_stage/vendor" --output "$tarot_stage/aport"
rm -rf "$tarot_stage/vendor"
mkdir "$tarot_stage/packages"
set --
if [ -n "${TAROT_SIGNING_KEY:-}" ]; then
    tarot_key=$(realpath "$TAROT_SIGNING_KEY")
    [ -f "$tarot_key" ] && [ -f "$tarot_key.pub" ] || { echo "No key and .pub at $tarot_key" >&2; exit 1; }
    set -- -v "$tarot_key:/key/${tarot_key##*/}:ro" -v "$tarot_key.pub:/key/${tarot_key##*/}.pub:ro" \
        -e TAROT_KEY_NAME="${tarot_key##*/}"
fi
[ -z "${TAROT_BUILD_JOBS:-}" ] || set -- "$@" -e CARGO_BUILD_JOBS="$TAROT_BUILD_JOBS"
podman run --rm --network=none --security-opt label=disable "$@" -e SOURCE_DATE_EPOCH \
    -v "$tarot_stage/aport:/input:ro" -v "$tarot_sdk:/sdk:ro" -v "$tarot_stage/packages:/output" \
    -e CBUILD=x86_64-alpine-linux-musl -e CHOST=aarch64-alpine-linux-musl \
    -e CTARGET=aarch64-alpine-linux-musl -e CARCH=aarch64 -e CBUILDROOT=/opt/aarch64-root \
    -e TAROT_RUST_TARGET=aarch64-alpine-linux-musl -e TAROT_SYSROOT=/sdk \
    -e AR_aarch64_alpine_linux_musl=llvm-ar -e STRIP=llvm-strip -e CARGO_INCREMENTAL=0 \
    "$tarot_image" sh -euc '
        install -d -o builder -g abuild /home/builder/build/tarot
        install -o builder -g abuild -m 644 /input/APKBUILD /input/tarot.p* /input/*.tar.gz /home/builder/build/tarot/
        # Where the image keeps the start files: its present place, or that of old images.
        for runtime in /opt/gcc-runtime /opt/gcc-aarch64/usr/lib/gcc/aarch64-alpine-linux-musl/*; do
            [ ! -f "$runtime/libgcc.a" ] || { export TAROT_GCC_RUNTIME="$runtime"; break; }
        done
        if [ -n "${TAROT_KEY_NAME:-}" ]; then
            install -d -o builder -g abuild -m 700 /home/builder/key
            install -o builder -g abuild -m 600 "/key/$TAROT_KEY_NAME" "/key/$TAROT_KEY_NAME.pub" /home/builder/key/
            install -m 644 "/key/$TAROT_KEY_NAME.pub" /etc/apk/keys/
            export PACKAGER_PRIVKEY="/home/builder/key/$TAROT_KEY_NAME"
        fi
        cat /etc/tarot-builder-packages > /output/build-packages.txt 2>/dev/null ||
            { apk list -I; apk --root /opt/aarch64-root --arch aarch64 list -I; } 2>/dev/null | sort -u > /output/build-packages.txt
        su builder -c "cd ~/build/tarot && REPODEST=/home/builder/out abuild -d -f"
        cp /home/builder/out/build/aarch64/*.apk /output/'
cp "$tarot_stage"/packages/*.apk "$tarot_output/"
cp "$tarot_stage/aport/source-manifest.json" "$tarot_stage/packages/build-packages.txt" "$tarot_output/"
ls -l "$tarot_output"/*.apk
