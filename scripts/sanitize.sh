#!/bin/sh
# Run the workspace tests under AddressSanitizer and LeakSanitizer.
# Usage: scripts/sanitize.sh [cargo test arguments]   Needs a nightly toolchain.
set -eu
tarot_repo=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
tarot_toolchain=${TAROT_NIGHTLY:-nightly}
cd "$tarot_repo"
export CARGO_TARGET_DIR="$tarot_repo/target/asan"
export RUSTFLAGS="-Zsanitizer=address -Cforce-frame-pointers=yes"
export ASAN_OPTIONS="detect_stack_use_after_return=1:strict_string_checks=1:abort_on_error=0${ASAN_OPTIONS:+:$ASAN_OPTIONS}"
export LSAN_OPTIONS="suppressions=$tarot_repo/scripts/lsan.supp:print_suppressions=0"
# An explicit target keeps build scripts and macros uninstrumented.
tarot_target=$(rustc "+$tarot_toolchain" -vV | sed -n 's/^host: //p')
exec cargo "+$tarot_toolchain" test --workspace --target "$tarot_target" "$@"
