#!/bin/sh
# Make the phone SDK from the distribution's signed AArch64 packages, without a phone.
# Usage: scripts/make-phone-sdk.sh [DIRECTORY]   (default: target/phone-sysroot)
#
# The phones run Alpine 3.24 underneath; its libraries and headers are what Tarot is
# linked against. Nothing of the target runs here: packages are only unpacked.
# scripts/sync-phone-sdk.sh copies the same files from a phone instead.
set -eu
tarot_repo=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
tarot_sdk=${1:-${TAROT_SYSROOT:-"$tarot_repo/target/phone-sysroot"}}
# Named by architecture: the plain name may stand for an emulated AArch64 image here.
tarot_image=${TAROT_ALPINE_IMAGE:-docker.io/amd64/alpine:3.24}
[ ! -e "$tarot_sdk/usr" ] || { echo "$tarot_sdk is there already; remove it first." >&2; exit 1; }
mkdir -p "$tarot_sdk"
podman run --rm --security-opt label=disable -v "$tarot_sdk:/sdk" \
    "$tarot_image" sh -euc '
        mkdir -p /root-of-target/etc/apk
        cp /etc/apk/repositories /root-of-target/etc/apk/
        cp -rL /usr/share/apk/keys/aarch64 /root-of-target/etc/apk/keys
        apk --root /root-of-target --arch aarch64 --initdb --no-scripts --no-cache --quiet add \
            musl-dev libgcc libxkbcommon-dev mesa-dev libinput-dev libseat-dev eudev-dev \
            libdrm-dev wayland-dev libffi-dev pulseaudio-dev
        cd /root-of-target
        # Links to elsewhere in the root become the files themselves.
        tar -chf - lib/ld-musl-aarch64.so.1 $(find lib usr/lib -maxdepth 1 -name "*.so*" ! -name "libLLVM*" ! -name "libgallium*" ! -name "libSPIRV*" ! -name "libicu*") \
            usr/lib/pulseaudio usr/lib/*.a usr/lib/*.o \
            usr/include usr/lib/pkgconfig \
            $([ -d usr/share/pkgconfig ] && echo usr/share/pkgconfig) 2>/tmp/lost |
            tar -C /sdk --no-same-owner -xf - || { cat /tmp/lost >&2; exit 1; }
        apk --root /root-of-target --arch aarch64 list -I 2>/dev/null | sort > /sdk/packages.txt'
[ -e "$tarot_sdk/usr/lib/libgcc_s.so" ] || ln -s libgcc_s.so.1 "$tarot_sdk/usr/lib/libgcc_s.so"
[ -f "$tarot_sdk/usr/lib/libxkbcommon.so.0" ]
echo "Prepared SDK: $tarot_sdk ($(wc -l < "$tarot_sdk/packages.txt") packages, $(du -sh "$tarot_sdk" | cut -f1))"
