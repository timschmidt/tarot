#!/bin/sh
# Build the tarot-purple package (GPL, apart from Tarot) for the phone, natively in an
# arm64 Alpine container. Needs qemu-user binfmt on an x86 host.
set -eu
repo=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
output=${1:-"$repo/target/apk"}
mkdir -p "$output"
podman run --rm --arch arm64 --security-opt label=disable \
    -v "$repo/helpers/purple:/input:ro" -v "$output:/output" docker.io/library/alpine:3.24 sh -euc '
        # abuild cannot install them itself: rootless containers refuse its setuid helper.
        apk add -q alpine-sdk pidgin-dev json-glib-dev
        adduser -D builder; addgroup builder abuild
        install -d -o builder /home/builder/aport
        cp /input/APKBUILD /input/tarot-purple.c /home/builder/aport/
        chown -R builder /home/builder/aport
        su builder -c "abuild-keygen -a -n -q >/dev/null 2>&1"
        cp /home/builder/.abuild/*.rsa.pub /etc/apk/keys/
        su builder -c "cd ~/aport && abuild checksum && abuild -d"
        cp /home/builder/packages/*/aarch64/tarot-purple-*.apk /output/'
ls -l "$output"/tarot-purple-*.apk
