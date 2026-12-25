#!/bin/sh
# Build Tarot for a phone. TAROT_DEVICE names it; without one, for AArch64.
set -eu
tarot_repo=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
. "$tarot_repo/scripts/target.sh"
export PKG_CONFIG_ALLOW_CROSS=1
export PKG_CONFIG_SYSROOT_DIR="$tarot_sdk"
export PKG_CONFIG_LIBDIR="$tarot_sdk/usr/lib/pkgconfig:$tarot_sdk/usr/share/pkgconfig"
# For the compiler and linker scripts that cargo calls.
export TAROT_SYSROOT="$tarot_sdk"
export TAROT_RUST_TARGET=${TAROT_RUST_TARGET:-"$tarot_rust_target"}
export TAROT_CLANG_TARGET="$tarot_rust_target"
tarot_cc=CC_$(echo "$tarot_rust_target" | tr - _)
eval "export $tarot_cc=\${$tarot_cc:-\"\$tarot_repo/scripts/aarch64-cc.sh\"}"
cd "$tarot_repo"
exec cargo build --target "$tarot_rust_target" --workspace --features drm --bins "$@"
