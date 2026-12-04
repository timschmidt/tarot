# Tarot's Android image

Additions to [Lepton](https://gitlab.steamos.cloud/frame-public/lepton)'s Android 14
image (`image-14`, at 4eab54e). The plan and status are in
[docs/LEPTON.md](../docs/LEPTON.md). Nothing here has been built yet.

- `device/` goes to `device/tarot` in the Android tree. It is Lepton's 64-bit
  product for plain ARMv8.0 processors, with Mesa's Panfrost.
- `patches/PROJECT/` holds patches for that project, applied after Lepton's own.
