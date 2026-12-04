# Android apps with Lepton

Tarot is moving its Android support from Waydroid to
[Lepton](https://gitlab.steamos.cloud/frame-public/lepton), Valve's open-source
Android runtime (MIT; its Android image is GPL-3.0). This page records the
reasons, the design and how far it is. **Android apps do not run through Lepton
yet;** [Waydroid](WAYDROID.md) remains the working path on the PinePhone Pro.

## Why

| | Waydroid | Lepton |
| --- | --- | --- |
| Privileges | A root service runs the container | Everything runs as the phone's user, with no root helper |
| Isolation | All apps share one Android | One container per app |
| Lifetime | A resident Android session, about 1.4 GB | Android runs only while its app does |
| Android | 13 (LineageOS 20) | 14, or 11 |
| Cards | One card per task needs multi-window patches | One container is one window |

The price is a start per app. Lepton shortens it by booting from saved system
data; what remains has to be measured on the phone.

## What Tarot adds

Lepton's own scripts expect Steam, systemd and gamescope, and the README says
that general Android use is not its goal. Tarot therefore uses its Android image
and its container contract, with a small Rust program in place of the scripts:

- [`tarot-android`](../crates/tarot-android) reads an app package, keeps each
  app's files in its own directory, writes a launcher entry, and starts one
  rootless Podman container per app.
- The image is Lepton's Android 14 recipe with Mesa's Panfrost driver. The
  original builds only for Qualcomm GPUs.
- Tarot's patches from the Waydroid image (its keyboard as the only input
  method, insets, wake locks) move to that image.

## Status, December 4, 2026

| Step | State |
| --- | --- |
| Kernel for rootless containers on the Jelly Star | Done: user and PID namespaces, POSIX message queues and binderfs, with all prebuilt vendor modules compatible |
| A rootless container on the phone | Done: private PID and user namespaces, a read-only root with an overlay, its own binder devices, and the GPU's render node |
| Reading app packages | Done: checked against `aapt` on three real apps, tested and fuzzed |
| Android 14 sources | Downloading; Google limits anonymous fetches, so this takes long |
| App store and launcher entries | Done: install, update, list and remove, one private directory per app |
| Android's first start | Done: the first app starts Android once alone and keeps that `/data` for every app. A new image makes it again; the apps' own files are kept apart and stay |
| Container description | Done and checked on the Jelly Star with a small stand-in for the Android image: a read-only root and package, a private network, the GPU, Tarot's Wayland and audio sockets, its own binder devices, and data that stays with the app |
| Starting, installing, bringing forward and ending an app | Done: `tarot-android launch`. Checked on the Jelly Star against a stand-in that follows Lepton's contract; the real image is still to be built |
| Android image | `android/` has the product and Tarot's hwcomposer changes. Not built yet; the sources are being fetched |
| Tarot's Android settings and card handling | Still Waydroid's |
| PinePhone Pro | Left for a later session, and Waydroid stays for it until then. Its kernel lacked only binderfs, which the Nura fork now enables; that kernel has not been built or tried |

Waydroid support is removed only after Lepton replaces it on both phones.
