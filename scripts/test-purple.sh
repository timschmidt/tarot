#!/bin/sh
# Build tarot-purple and test it against a stand-in IRC server, in an Alpine container.
set -eu
repo=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
podman run --rm --arch amd64 --security-opt label=disable -v "$repo/helpers/purple:/src:ro" docker.io/library/alpine:3.24 sh -euc '
    apk add -q build-base pkgconf pidgin-dev libpurple purple-xmpp json-glib-dev python3
    cc -O2 -Wall -Wextra -Werror /src/tarot-purple.c -o /tmp/tarot-purple $(pkg-config --cflags --libs purple json-glib-1.0)
    python3 /src/test-purple.py /tmp/tarot-purple
'
