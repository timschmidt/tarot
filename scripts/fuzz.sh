#!/bin/sh
# Fuzz every target with AddressSanitizer. Usage: scripts/fuzz.sh [SECONDS] [TARGET...]
# Needs a nightly toolchain and cargo-fuzz. A failure leaves its input under
# fuzz/artifacts; after a fix, keep it as a seed in fuzz/seeds/TARGET.
set -eu
tarot_repo=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
tarot_seconds=${1:-60}
[ "$#" -eq 0 ] || shift
tarot_toolchain=${TAROT_NIGHTLY:-nightly}
cd "$tarot_repo/fuzz"
[ "$#" -gt 0 ] || set -- $(cargo "+$tarot_toolchain" fuzz list)
tarot_failed=
for tarot_target in "$@"; do
    mkdir -p "corpus/$tarot_target" "seeds/$tarot_target"
    echo "== $tarot_target: $tarot_seconds s"
    cargo "+$tarot_toolchain" fuzz run "$tarot_target" "corpus/$tarot_target" "seeds/$tarot_target" -- \
        -max_total_time="$tarot_seconds" -timeout=10 -rss_limit_mb=3000 -print_final_stats=0 -verbosity=0 ||
        tarot_failed="$tarot_failed $tarot_target"
done
rmdir seeds/* 2>/dev/null || true
[ -z "$tarot_failed" ] || { echo "Failed:$tarot_failed" >&2; exit 1; }
echo "All fuzz targets passed."
