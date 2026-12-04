#!/bin/bash
# Turn the built system and vendor images into the directory that tarot-android
# runs. Part of build-inside.sh; takes the directory with the images.
set -euo pipefail
trap 'echo "package-inside.sh stopped at line $LINENO" >&2' ERR
images=$1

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
# has one: Mesa's, with its buffers allocated through Mesa as well. The tracing
# service goes too; it needs kernel files that a container does not get.
choose_graphics() {
    local vendor=$1/vendor init=$1/vendor/etc/init manifest=$1/vendor/etc/vintf/manifest
    local service=android.hardware.graphics.allocator@4.0-service.minigbm_gbm_mesa
    rm -f "$vendor"/bin/hw/*minigbm_msm "$init"/*minigbm_msm.rc \
        "$vendor"/bin/hw/vendor.qti.hardware.display.allocator-service \
        "$init"/vendor.qti.hardware.display.allocator-service.rc \
        "$vendor"/bin/hw/android.hardware.graphics.allocator@2.0-service \
        "$init"/android.hardware.graphics.allocator@2.0-service.rc \
        "$vendor"/bin/hw/android.hardware.atrace@1.0-service \
        "$init"/android.hardware.atrace@1.0-service.rc "$manifest"/*atrace* \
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

root=/output/rootfs.new
rm -rf "$root" && mkdir -p "$root"
for part in system vendor; do
    simg2img "$images/$part.img" "out/$part.raw"
    target=$root
    [ "$part" = system ] || target=$root/$part
    rdsquashfs -q --chmod -u / -p "$target" "out/$part.raw"
    rm "out/$part.raw"
done
flatten_modules "$root/system/apex"
flatten_modules "$root/vendor/apex"
# Scripts and services that Lepton lays over its image.
cp -a /lepton/compat_tool/images/rootfs_overlay/. "$root/"
choose_graphics "$root"
find "$root" -iname '*bluetooth*.apk' -delete
# It needs the kernel's memory pressure files, which a container does not get, and
# would start and fail every five seconds. The phone has its own.
rm "$root/system/etc/init/lmkd.rc"
# tarot-android mounts these over the image, which it cannot change.
mkdir -p "$root"/{data,dev,proc,sys,tmp,var,run,waydroid/xdg}
ln -sf /proc/mounts "$root/system/etc/mtab"
touch "$root/vendor/waydroid.prop" "$root/vendor/etc/init/lepton_app_launch.rc"
# The installed files belong to root, and containers run as the phone's user, so
# nothing may depend on Android's owners and groups. Set-ID programs would be ones
# on the phone as well, where the image belongs to root.
chmod -R u+w,a+rX,ug-s "$root"
rm -rf /output/rootfs && mv "$root" /output/rootfs
cp /lepton/compat_tool/liblepton/lepton.seccomp.json /output/seccomp.json
# The app that tests/phone_android_replay.py installs.
cp "$images/testcases/TarotCheck/arm64/TarotCheck.apk" /output/check.apk
printf '%s %s\n' "$(date -u +%Y%m%d%H%M%S)" "$(cat out/patches/* | sha256sum | cut -c1-12)" > /output/version
du -sh /output/rootfs
