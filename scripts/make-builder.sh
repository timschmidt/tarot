#!/bin/sh
# Make the container image that scripts/build-package.sh builds packages in.
# Usage: scripts/make-builder.sh [IMAGE]   (default: localhost/tarot-package-builder:3.24)
set -eu
tarot_repo=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
tarot_image=${1:-localhost/tarot-package-builder:3.24}
! podman image exists "$tarot_image" || {
    echo "$tarot_image is there already; remove it first, or name another." >&2; exit 1;
}
exec podman build --pull=newer --no-cache --tag "$tarot_image" "$tarot_repo/packaging/builder"
