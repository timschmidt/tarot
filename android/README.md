# Tarot's Android image

Additions to [Lepton](https://gitlab.steamos.cloud/frame-public/lepton)'s Android 14
image (`image-14`, at 4eab54e). [docs/LEPTON.md](../docs/LEPTON.md) describes how
Tarot uses it.

- `build-image.sh` builds the image from a Lepton checkout and the Android
  sources, in the container that `Containerfile` describes. `package-inside.sh` is
  its last step and turns the built images into a directory.
  `scripts/build-image-package.sh` makes the phone's package from that.
- `device/` goes to `device/tarot` in the Android tree. `tarot_arm64` is Lepton's
  64-bit product for plain ARMv8.0 processors, with Mesa's Panfrost. `hostinput`
  is the input method that hands text fields to Tarot's keyboard. `home` is an empty
  home screen, and leaves out apps that have no use here. `check` is the app for
  `tests/phone_android_replay.py`; it is built beside the image.
- `manifests/` goes to `.repo/local_manifests` beside Lepton's own.
- `patches/PROJECT/` holds patches for that project, applied after Lepton's own.

The Waydroid image needed five framework patches. Three kept several tasks on one
display apart, which separate containers do not need. The keyboard's and
notification area's inset now uses Android 14's system overlays instead of the
fourth. The fifth, which keeps the phone awake while an app holds a wake lock, now
tells the host through a file that `tarot-android` watches.
