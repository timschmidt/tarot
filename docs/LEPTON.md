# Android apps with Lepton

Tarot runs Android apps on the [Jelly Star](JELLY_STAR.md) with
[Lepton](https://gitlab.steamos.cloud/frame-public/lepton), Valve's open-source
Android runtime (MIT; its Android image is GPL-3.0). Each app is an ordinary card
with Tarot's keyboard, scale and Back gesture. The PinePhone Pro still uses
[Waydroid](WAYDROID.md); see [what is left](#what-is-left).

| Typing | Landscape |
| :---: | :---: |
| <img src="recordings/lepton/android-typing.png" alt="An Android text field above Tarot's keyboard with a swiped word" width="200"> | <img src="recordings/lepton/android-landscape.png" alt="The same app with the phone turned" width="200"> |

## Using it

Install `tarot-android` and `tarot-android-image`, then open an `.apk` file, or run
`tarot-android install FILE`. The first app also starts Android once by itself, so
it takes a little longer. The app then is in the launcher. **Android apps** in the
device menu removes one, and so does `tarot-android remove PACKAGE`.

## Why

| | Waydroid | Lepton |
| --- | --- | --- |
| Privileges | A root service runs the container | Everything runs as the phone's user, with no root helper |
| Isolation | All apps share one Android | One container per app |
| Lifetime | A resident Android session, about 1.4 GB | Android runs only while its app does |
| Android | 13 (LineageOS 20) | 14, or 11 |
| Cards | One card per task needs multi-window patches | One container is one window |

The price is a start per app: its window appears after about 1.6 seconds and the
app is usable after about 7, on the Jelly Star. Until then the window is dark. An
open app uses about 800 MB, most of it Android itself, so two apps cost twice that.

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

## How an app runs

1. **Install.** `tarot-android` reads the package and gives the app a directory in
   `~/.local/share/tarot/android`. A container without a window starts Android,
   which installs the package and ends.
2. **Open.** A container starts Android from that state and then the app. Root
   inside is the phone's user outside. The container has the GPU's render node,
   Tarot's Wayland and audio sockets, a private network, and nothing else of the
   phone.
3. **Close.** Closing the card sends the app to Android's home screen, so that it
   saves, and then ends the container, after about 2.5 seconds.

The user's files are kept apart from Android's: `private/` holds the app's own and
`storage/` the shared storage. A new image replaces everything else, and the app is
set up again at its next start. Android empties the data folder of an app that it
does not know, so the user's files are not there while it installs.

While an app holds a wake lock, the phone does not sleep. Android tells
`tarot-android` through a file, and that takes an elogind lock in the app's name.

## Checks

`tests/phone_android_replay.py` drives a small app of our own
([`android/device/check`](../android/device/check)) on the phone, through Tarot's
real input. It passed on the Jelly Star on December 4, 2026, with Tarot r96 and image
14.20261204.191211 ([result](recordings/lepton/android-result.json)):

| Area | Checked |
| --- | --- |
| Install, open, close, remove | With times, and that the app ends by itself |
| Text | Tapped and swiped words reach Android's field, with the right spaces |
| Files | Typed text survives closing and a new image; the app's folder in the shared storage works |
| Wake lock | The phone's sleep is blocked exactly while the app holds one |
| Sound | A 440 Hz tone from the app is what the speaker's output carries |
| Back | The first swipe closes the keyboard, the next one reaches the app |
| Rotation | The app fills the turned screen and keeps its text |
| Scale | Android's units are Tarot's units |
| Screen | Android stays on while nobody touches it |

Two real apps, Fossify Calculator and Notes, also ran, one after the other and at
the same time.

## What is left

- **The wait before an app is usable.** The window is dark until Android is up.
- **Sleep with an Android app open** has been checked with Waydroid only. The
  kernel refuses to sleep on the USB cable that the test needs.
- **Cameras, sensors, location, Bluetooth and Google services** are not connected.
- **Notifications** of Android apps stay inside Android.
- **The PinePhone Pro.** Its kernel lacked only binderfs, which the Nura fork now
  enables; that kernel has not been built or tried. Waydroid support is removed once
  Lepton works there.
