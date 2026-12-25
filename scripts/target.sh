# Sourced by the build scripts, after tarot_repo is set: what to build for.
#
# TAROT_DEVICE is the codename of a profile in packaging/devices, or the path of one
# elsewhere. The profile's architecture decides the compiler's target and the SDK; the
# profile itself is chosen on the phone, so one build serves all phones of that kind.
tarot_device=${TAROT_DEVICE:-unihertz-jellystar}
case $tarot_device in
    */*) tarot_profile=$tarot_device ;;
    *) tarot_profile="$tarot_repo/packaging/devices/$tarot_device.toml" ;;
esac
[ -f "$tarot_profile" ] || {
    echo "No profile for $tarot_device; packaging/devices has: $(cd "$tarot_repo/packaging/devices" && ls | sed 's/\.toml$//' | tr '\n' ' ')" >&2
    exit 1
}
tarot_arch=$(sed -n 's/^architecture = "\([a-z0-9_]*\)"$/\1/p' "$tarot_profile")
tarot_sdk_default="$tarot_repo/target/phone-sysroot"
case $tarot_arch in
    aarch64)
        tarot_rust_target=aarch64-unknown-linux-musl
        tarot_loader=ld-musl-aarch64.so.1
        ;;
    armv7)
        tarot_rust_target=armv7-unknown-linux-musleabihf
        tarot_loader=ld-musl-armhf.so.1
        tarot_sdk_default=$tarot_sdk_default-armv7
        ;;
    *) echo "$tarot_profile: no build target for the architecture \"$tarot_arch\"." >&2; exit 1 ;;
esac
tarot_sdk=${TAROT_SYSROOT:-"$tarot_sdk_default"}
