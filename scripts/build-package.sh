#!/bin/sh
# Build and sign the AArch64 Nura packages from this working tree.
# TAROT_DEVICE names a phone to check that they are for it.
# Usage: scripts/build-package.sh [OUTPUT_DIRECTORY]   (default: target/apk)
#
# The builder image holds Alpine 3.24's abuild, Rust and clang, the AArch64 target
# root and the development signing key; docs/PACKAGING.md describes it. Sources
# are vendored from Cargo.lock first, so the build itself runs without a network.
set -eu
tarot_repo=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
tarot_output=${1:-"$tarot_repo/target/apk"}
. "$tarot_repo/scripts/target.sh"
[ "$tarot_arch" = aarch64 ] || {
    echo "$tarot_device is an $tarot_arch phone; the recipe and builder image are only for AArch64 so far. See docs/DEVICES.md." >&2
    exit 1
}
tarot_image=${TAROT_BUILDER_IMAGE:-localhost/tarot-package-builder:3.24}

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
podman run --rm --network=none --security-opt label=disable \
    -v "$tarot_stage/aport:/input:ro" -v "$tarot_sdk:/sdk:ro" -v "$tarot_stage/packages:/output" \
    -e CBUILD=x86_64-alpine-linux-musl -e CHOST=aarch64-alpine-linux-musl \
    -e CTARGET=aarch64-alpine-linux-musl -e CARCH=aarch64 -e CBUILDROOT=/opt/aarch64-root \
    -e TAROT_RUST_TARGET=aarch64-alpine-linux-musl -e TAROT_SYSROOT=/sdk \
    -e TAROT_GCC_RUNTIME=/opt/gcc-aarch64/usr/lib/gcc/aarch64-alpine-linux-musl/15.2.0 \
    -e AR_aarch64_alpine_linux_musl=llvm-ar -e STRIP=llvm-strip -e CARGO_INCREMENTAL=0 \
    "$tarot_image" sh -euc '
        install -d -o builder -g abuild /home/builder/build/tarot
        install -o builder -g abuild -m 644 /input/APKBUILD /input/*.tar.gz /home/builder/build/tarot/
        su builder -c "cd ~/build/tarot && REPODEST=/home/builder/out abuild -d -f"
        cp /home/builder/out/build/aarch64/*.apk /output/'
cp "$tarot_stage"/packages/*.apk "$tarot_output/"
cp "$tarot_stage/aport/source-manifest.json" "$tarot_output/"
ls -l "$tarot_output"/*.apk
