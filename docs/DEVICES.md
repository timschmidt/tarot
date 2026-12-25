# Phones

Tarot runs on the PinePhone Pro and the [Unihertz Jelly Star](JELLY_STAR.md). This page says
what it takes from a phone, how it learns that, and how to add another.

## What a phone has

Three things are kept apart:

- **Which phone it is.** The codename in postmarketOS's `deviceinfo`. It only selects a file.
- **The profile**, `packaging/devices/CODENAME.toml`: how to use the phone (scale, sound
  server, a flashlight program, names of lights), and under `verified` what somebody has
  seen working on it.
- **What is there now.** `tarot-session` looks in `/sys`, `/dev/dri` and
  `/proc/bus/input/devices` at every start.

| In profile | Found | State | Shown |
| --- | --- | --- | --- |
| verified | yes | `verified` | normally |
| not verified | yes | `untried` | normally |
| yes | no | `missing` | no control; the Buttons & lights page says it was not found |
| no | no | `absent` | nothing |

The words for `verified`: `touchscreen`, `graphics` (a render node), `brightness`,
`battery`, `vibration`, `wake-clock`, `programmable-key`, `flashlight`,
`notification-light`, `lamps`. The last four change what is offered. The others are only
reported, because their services tell the shell themselves.

`tarot-session --describe-device` prints all this. It needs no login and changes nothing.

## Where Tarot counts on hardware

| What | Where | On another phone |
| --- | --- | --- |
| Panel: the one connected DSI output, its first mode | `src/bin/session/main.rs` | No DSI panel, or two: no session starts |
| Scale | Profile, else from the panel's width | Works for any panel |
| Rendering: GBM, EGL and GLES through Mesa | `src/drm.rs` | Needs a DRM driver with page flips; there is no software fallback |
| Touch, rotation of touch | libinput | Works for any touchscreen libinput knows |
| Power, volume and media keys | `src/hardware.rs` | Standard key codes |
| Programmable key: `KEY_PROG1` | Profile and kernel | Not offered |
| Brightness: exactly one backlight | `src/power.rs` | None or several: the page says unknown |
| Battery, Wi-Fi, Bluetooth, sound | UPower, NetworkManager, BlueZ, PulseAudio's protocol | Each page says when its service is away |
| Rotation, light, proximity | iio-sensor-proxy | "Rotation sensor unavailable" |
| Vibration, sounds | feedbackd | No feedback |
| Waking for alarms: `rtc0` | `src/bin/wake_alarm_hook.rs` | Alarms do not wake a sleeping phone |
| USB unbound for sleep | `src/bin/usb_sleep_hook.rs` | Does nothing without a gadget |
| Sleep with the panel on | Profile: `panel_off_before_sleep` | |
| Flashlight | Profile: a program | Not offered |
| Calls, texts, camera, radio, NFC, infrared, fingerprints | Tarot's apps, see [Apps](APPS.md) | Each app says what is unavailable |
| Login, seat, sleep | greetd, elogind and OpenRC, in `packaging/nura` | Another init system needs its own packaging |
| Compiler target | Profile: `build.architecture` | See below |

Who may be trusted never depends on the phone. A kernel without pidfds or
`SO_PEERPIDFD` loses the features that need them; it does not get a weaker check.

## Building for a phone

`TAROT_DEVICE` names the profile, or a path to one. Its architecture chooses the compiler's
target and the SDK's folder. Without it everything is for AArch64, as always.

```sh
TAROT_DEVICE=unihertz-jellystar ./scripts/make-phone-sdk.sh
TAROT_DEVICE=unihertz-jellystar ./scripts/build-phone.sh --release
```

`aarch64` is used every day. `armv7` has its names filled in and has never been compiled.
`build-package.sh` refuses it, because its builder image and recipe are for AArch64. A
package installs the profiles of its own architecture, and the phone picks one.

## Adding a phone

1. **Prepare the way back.** The stock image, a way to flash it, and what the phone runs now.
2. **Look.** Copy a `tarot-session` to the phone and keep the output of
   `--describe-device`. No panel or no `graphics` ends it here: that is the kernel's and
   Mesa's work, not Tarot's.
3. **Describe.** Write `packaging/devices/CODENAME.toml` with the name, architecture, panel
   and scale. Leave `verified` empty. At least 320 × 533 units must remain at the scale.
4. **Draw.** Add the panel to `tarot_ui::check::PANELS`; a test says so if you forget. Run
   the `screens` tests and `tests/device_geometry_replay.py`, and look at the pictures in
   every theme with the largest text.
5. **Build.** The SDK, `build-phone.sh`, then the package. Install Tarot beside the desktop
   that is there, and keep SSH on.
6. **Try each part by hand**, and add its word to `verified` when it works: touch at all four
   edges and in all rotations, every key, brightness, charging, vibration, sound out and in,
   each radio.
7. **Lock and sleep.** The lock comes before sleep, after waking and after a crash of the
   locker. Sleep for hours on battery. An alarm wakes it.
8. **Measure** memory, frames, idle wake-ups and a day's battery on this phone. Numbers from
   another phone say nothing.
9. **Write it down** in a page like [the Jelly Star's](JELLY_STAR.md): versions, results,
   failures, and what nobody has tried.

`tests/devices` has three files that are no supported phones: the LG Fx0 and the HP Pre3 as
their packets draw them, and one with an odd size and parts that no computer has. They need
no code, which is what step 3 promises. They prove nothing about the real phones.
