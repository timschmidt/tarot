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

# The container has no loop devices or apexd, so every module is a directory.
flatten_modules() {
    local module name
    for module in "$1"/*.apex; do
        [ -e "$module" ] || continue
        name=${module%.apex}
        mkdir "$name"
        unzip -qo "$module" apex_payload.img -d "$name.unzip"
        debugfs -R "rdump / $name" "$name.unzip/apex_payload.img" 2>/dev/null
        rm -rf "$name/lost+found" "$name.unzip" "$module"
    done
}

# Lepton's image can choose between Qualcomm and software drivers. A phone image
# has one: Mesa's, with its buffers allocated through Mesa as well.
choose_graphics() {
    local vendor=$1/vendor init=$1/vendor/etc/init manifest=$1/vendor/etc/vintf/manifest
    local service=android.hardware.graphics.allocator@4.0-service.minigbm_gbm_mesa
    rm -f "$vendor"/bin/hw/*minigbm_msm "$init"/*minigbm_msm.rc \
        "$vendor"/bin/hw/vendor.qti.hardware.display.allocator-service \
        "$init"/vendor.qti.hardware.display.allocator-service.rc \
        "$vendor"/bin/hw/android.hardware.graphics.allocator@2.0-service \
        "$init"/android.hardware.graphics.allocator@2.0-service.rc \
        "$manifest"/*qti* "$manifest"/android.hardware.graphics.{allocator,mapper}@4.0.xml
    test -x "$vendor/bin/hw/$service"
    mkdir -p "$manifest"
    mv "$vendor"/etc/vintf/manifest.disabled/gbm_mesa.*.xml "$manifest/"
    # It waits for a property, so that Waydroid can choose. Here it always runs.
    sed -i -e '/^    disabled$/d' -e '/^on early-init/,$d' "$init/$service.rc"
    python3 - "$vendor/etc/vintf/manifest.xml" <<'PYTHON'
import sys
import xml.etree.ElementTree as tree

manifest = tree.parse(sys.argv[1])
root = manifest.getroot()
for hal in root.findall('hal'):
    if hal.findtext('name') in ('android.hardware.graphics.allocator',
                                'android.hardware.graphics.mapper'):
        root.remove(hal)
manifest.write(sys.argv[1])
PYTHON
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

root=/output/rootfs.new
rm -rf "$root" && mkdir -p "$root"
for part in system vendor; do
    simg2img "$OUT/$part.img" "out/$part.raw"
    target=$root
    [ "$part" = system ] || target=$root/$part
    rdsquashfs -q -u / -p "$target" "out/$part.raw"
    rm "out/$part.raw"
done
flatten_modules "$root/system/apex"
flatten_modules "$root/vendor/apex"
# Scripts and services that Lepton lays over its image.
cp -a /lepton/compat_tool/images/rootfs_overlay/. "$root/"
choose_graphics "$root"
find "$root" -iname '*bluetooth*.apk' -delete
rm -rf /output/rootfs && mv "$root" /output/rootfs
cp /lepton/compat_tool/liblepton/lepton.seccomp.json /output/seccomp.json
printf '%s %s\n' "$(get_build_var BUILD_NUMBER)" "$(cat out/patches/* | sha256sum | cut -c1-12)" > /output/version
du -sh /output/rootfs
