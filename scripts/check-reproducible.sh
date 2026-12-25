#!/bin/sh
# Build the packages twice and check that both builds are the same but for signatures.
# Usage: scripts/check-reproducible.sh [BUILT_BEFORE]
#
# With a folder of packages that were built from this same source before, on this
# computer or another, only one more build is made. Takes as long as one or two builds.
set -eu
tarot_repo=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
mkdir -p "$tarot_repo/target"
tarot_work=$(mktemp -d "$tarot_repo/target/reproducible.XXXXXX")
trap 'rm -rf "$tarot_work"' EXIT
trap 'exit 1' INT TERM
tarot_first=${1:-"$tarot_work/first"}
[ -n "${1:-}" ] || "$tarot_repo/scripts/build-package.sh" "$tarot_first"
# Another number of jobs shows what depends on the order in which they end.
TAROT_BUILD_JOBS=3 "$tarot_repo/scripts/build-package.sh" "$tarot_work/second"
python3 "$tarot_repo/scripts/compare-packages.py" "$tarot_first" "$tarot_work/second"
