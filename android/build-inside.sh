#!/bin/bash
# The part of build-image.sh that runs in the builder container, with the Android
# tree at /src, Lepton at /lepton and this directory at /tarot.
set -euo pipefail
export GIT_AUTHOR_NAME=build GIT_AUTHOR_EMAIL=build@localhost
export GIT_COMMITTER_NAME=build GIT_COMMITTER_EMAIL=build@localhost
revision=refs/remotes/m/android-14.0.0_r75
image=/lepton/image-14
series=$image/android_vendor_valve/patches/base-patches-34

# Place a project Lepton keeps in its own repository, with Tarot's patches.
# Checksums, so that unchanged files are not built again.
place() {
    local staged=out/staged
    rm -rf "$staged"
    cp -r "$1" "$staged"
    if [ -d "/tarot/patches/$2" ]; then
        cat "/tarot/patches/$2"/*.patch | patch -s -p1 -d "$staged"
    fi
    mkdir -p "$2"
    rsync -rlc --delete "$staged/" "$2/"
    rm -rf "$staged"
}

# A project's patches in order: Lepton's, then Tarot's.
patches_for() {
    local patch
    for patch in "$series/$1"/*.patch /tarot/patches/"$1"/*.patch; do
        if [ -e "$patch" ]; then echo "$patch"; fi
    done
}

# Patch each project from its fetched revision, once for a given set of patches.
# Projects whose patches did not change keep their files, and so their builds.
apply_patches() {
    local project stamp patch digest
    mkdir -p out/patches
    for project in $( (cd "$series" && find . -name '*.patch'
                       cd /tarot/patches && find . -name '*.patch') |
                      xargs -n1 dirname | sed 's|^\./||' | sort -u); do
        case $project in hardware/waydroid|device/waydroid/waydroid) continue ;; esac
        stamp=out/patches/${project//\//_}
        digest=$(cat $(patches_for "$project") | sha256sum | cut -d' ' -f1)
        [ "$(cat "$stamp" 2>/dev/null)" != "$digest" ] || continue
        echo "Patching $project"
        rm -f "$stamp"
        git -C "$project" am --abort 2>/dev/null || true
        git -C "$project" checkout -qf --detach "$revision"
        git -C "$project" clean -qfd
        for patch in $(patches_for "$project"); do
            git -C "$project" am -q -3 "$patch" || {
                echo "$patch does not apply" >&2
                exit 1
            }
        done
        echo "$digest" > "$stamp"
    done
}

mkdir -p out
place "$image/android_device_valve_lepton" device/waydroid/waydroid
place "$image/android_hardware_waydroid" hardware/waydroid
place "$image/android_vendor_valve" vendor/extra
place /tarot/device device/tarot
apply_patches
# Lepton replaces the kernel's bpf calls, which a container may not make.
for target in packages/modules/Connectivity/staticlibs/native/bpf_syscall_wrappers/include \
              external/libbpf/src; do
    rsync -c "$image/android_device_valve_lepton/ubpf/ubpf_syscall.h" "$target/"
done

set +eu
. build/envsetup.sh
lunch tarot_arm64-ap2a-userdebug || exit 1
set -e
m ${KEEP_GOING:+-k} -j"$JOBS" systemimage vendorimage
set -u

BUILD_NUMBER=$(get_build_var BUILD_NUMBER) bash /tarot/package-inside.sh "$OUT"
