# Unihertz Jelly Star

The Jelly Star has a 3-inch 480×854 panel, a MediaTek Helio G99 (MT6789) with a
Mali-G57 GPU, 8 GB of memory and a 2,000 mAh battery. Tarot runs on the Nura
port in the separate `jellystar` repository: postmarketOS 26.06 with an Android
16 GKI kernel (6.12.69) and Panfrost.

| Cards | Launcher | Terminal | Typing |
| :---: | :---: | :---: | :---: |
| <img src="recordings/jellystar/overview.png" alt="A terminal card in card view" width="200"> | <img src="recordings/jellystar/launcher.png" alt="Launcher with four applications" width="200"> | <img src="recordings/jellystar/application.png" alt="The foot terminal above Tarot's terminal keyboard" width="200"> | <img src="recordings/jellystar/gesture-typing.png" alt="hello world swiped into Just type" width="200"> |

## Status

Checked on the handset with `tests/phone_port_replay.py` on December 4, 2026
(the code of Tarot r92, kernel package r61 and device package r79; [result](recordings/jellystar/result.json)).
Tarot r97 passed it again on a fresh installation with kernel r62 and device package
r80, except for the sleep, which needs the cable out
([result](recordings/jellystar/result-fresh-install.json)). Tarot r114 did so too on December 25,
on a fresh installation with kernel r63 and nothing placed by hand; there the cards missed 0.06% of
the refreshes, 60 sound clips played without a fault, and the Android test passed:

| Area | Result |
| --- | --- |
| Boot | Cold boot goes straight to a locked Tarot through greetd; the first frame is the lock screen |
| Display | Native DRM on the MediaTek display driver, GLES on Panfrost, scale 1.5 |
| Unlock | Swipe, password by touch, PAM |
| Services | Battery, brightness, audio through PipeWire, Bluetooth, Wi-Fi through NetworkManager and vibration are all found by Tarot's standard adapters |
| Apps, card view, rotation | Pass; a terminal's card appears in 0.1–0.2 s |
| Android apps | [Pass](LEPTON.md#checks), through Lepton: typing, sound, files, wake locks, Back, rotation |
| Typing | Pass with simulated touches that drift by a millimetre and overlap, and with swiped words, in Just type and the terminal (Tarot r98, [result](recordings/jellystar/result-finger-typing.json)) |
| Power key | Panel off and locked, then on; unlock works again |
| Sleep on battery | Lock, panel off, 24.7 seconds in hardware suspend, woken by the clock, still locked, unlock works |
| Two hours on battery | December 25, by itself with the screen off: 99.3% of the time in suspend, the last stretch of 1 h 58 min in one piece, three suspends, none failed; the battery still read 99% |
| Rotation sensor | Reports through iio-sensor-proxy. Device package r81 corrects its axes, which turned the screen upside down; not yet seen with the phone in hand |
| Sound output | Headphones while plugged in; pulled out, the phone moves to its speaker profile by itself and plays there |
| Wi-Fi, Bluetooth | Wi-Fi joins a WPA2 network and reaches the internet (-32 dBm, 65 Mbit/s); Bluetooth pairs and bonds with a computer |
| Mobile network | Registered on LTE with IMS from boot (port package r26), with the APN found by itself; data works. A VoLTE call out rings; the test SIM's network refuses texts as not subscribed |
| Tarot's apps | Music, Podcasts, Camera, Radio, Remote, Tags and chat work ([details](APPS.md#on-the-jelly-star)) |
| Buttons & lights | The red key's press, double press and hold each do what the device menu says (flashlight, camera, music, silent, lock); while locked only the safe ones work. The RGB light shows notifications with the panel off and charging; the lamp belt can follow either or stay on |
| Fingerprints | Tarot's Fingerprints app works through the port's fprintd-compatible service; starting and cancelling an enrollment work, no finger enrolled yet |
| Firefox | Opens as a card, fitted to the small screen by `mobile-config-firefox`, and types with Tarot's keyboard |
| Lock screen (r111) | The puck by touch, the password on the keyboard or the number pad through PAM, wrong digits first, also after the panel was off |
| Themes (r109) | All four, with larger text, in the shell |
| X11 programs (r111) | xterm has a card after 0.5 seconds; Xwayland starts for it and stops afterwards |
| KDE's calculator (r111) | A card after 0.3 seconds, its menus in Tarot's application menu |
| Screenshot (r109) | Power and volume down together; the sandbox portal answers |
| Repeated use (r109) | 40 rounds with 280 app starts, turning, locking and crashed helpers: nothing grows, no answer takes longer than 0.11 seconds |

All touches in these tests are simulated: they enter through the kernel's input
layer, as a second touchscreen. The owner has unlocked the phone and opened a terminal
with real fingers. That showed what the simulated ones had missed: Tarot dropped every
press that drifted by 0.7 mm, and the terminal took no swipes. Revision 98 fixes both
and has not been tried by hand yet.

Tarot r112 at rest, locked with the panel off, on the cable for ten minutes: `tarot` uses
0.013% of one core and wakes once a second (r111: 0.05% and 4, r108: 0.15% and 16). Unlocked,
with an app open, it uses 0.04% and wakes less than once a second. The wakes come from bus messages
about Wi-Fi and the battery, in bursts: r114, locked, had 1.5 a second in one five-minute window
and 0.5 in the next three minutes. Its processors spend 99% of that time in the deepest idle state. Most of what is left is the
port's telephony service with 0.64%.

Not checked yet: standby for hours and what it costs, incoming
calls, a call answered at the other end, texts in either direction, and daily battery life. Sound was measured
at the sound server, not by ear.

### Moving cards

`tests/phone_card_motion_replay.py` swipes among three cards for a minute with a simulated finger
and counts frames that miss a refresh. The plan allows 1%.

| Tarot r114 | Frames that miss a refresh |
| --- | --- |
| With the port's GPU power driver as it was | 15–20% |
| With the correction below, 60 seconds, 3,586 frames | **0.03%** |

With the correction, 95 of 100 touches are visible within 33 ms (limit 80) and 95 of 100 frames
are ready within 13.6 ms, graphics included (limit 16.7). Both come from a trace of ten strokes
and end at the refresh, not at the glass.

**The cause was the kernel's idle states.** While the shell waits for the graphics chip, every
processor can fall idle, and then the kernel switches off a whole processor cluster
(`clusteroff`). A finished graphics job then went unnoticed for 25 to 50 ms. With that state
forbidden 0 to 0.2% of the frames were late, at the same clocks; forbidding only the deeper system states
changed nothing. Higher clocks had only hidden part of it.

The correction is in the port's `kernel/mt6789-gpu-domain.c`: while the chip has power, only idle
states that end within 300 µs are allowed. The chip loses power 50 ms after its last job, so the
phone at rest sleeps as before. The port has had the correction since commit 27e9d06, and its kernel
package since r63. Other devices that wait on a sleeping cluster could be affected in the same way;
that has not been examined.

Two smaller faults of Tarot itself were found on the way and corrected. They did not show in the
totals:

- Cards that settle after the finger lifts were moved by a timer of 16 ms, which did not keep step
  with the panel. They now follow the panel (r113).
- The shell used an app's picture before the graphics chip had finished it, and would have waited
  with it. It now waits for the picture without stopping (r114).

### Crashes of the kernel

On December 5 and again on December 25 the kernel stopped in `snd_pcm_format_set_silence`:
`memset` clears the playback buffer with the instruction `dc zva`, which arm64 does not allow on
device memory, and the audio SRAM was mapped as such (`Oops 96000061`). Playing short silent
clips straight to the sound device brings it about at once. **Corrected on the phone:** a rebuilt
`snd-soc-mtk-common.ko` maps the SRAM write-combined, and 225 clips played without a fault. The
module lies in the kernel's `updates` directory. Its patch and recipe
(`kernel/jellystar-audio-sram-wc.patch`, `kernel/build-jellystar-audio.py`) are in the port since
commit c22bf68, and its kernel package has held the module since r63.

One more restart is unexplained. On December 25, while a test held the shell's thread at a high
speed, the phone restarted; its log was lost. The reason it names, `kernel_panic`, says nothing: it
stays the same after an ordinary restart. The same test
then ran for ten minutes, and in further rounds, without a fault.

The kernel used to refuse suspend while USB is attached; on December 25 it accepted forced ones,
which ended within seconds. The port's
`diagnostics/suspend-stages.sh` runs every phase except the hardware's own sleep
with the cable in.

## What the port needed from Tarot

- **A fractional scale.** 480×854 at scale 1 makes targets too small, at scale 2
  only 240 units remain. At 1.5 the canvas is 320×570. See
  [packaging](PACKAGING.md#device-profiles).
- **A device profile** ([`unihertz-jellystar.toml`](../packaging/devices/unihertz-jellystar.toml)):
  scale 1.5, PipeWire, and the panel off before sleep.
- **More than 32 network devices.** The modem adds 22 data channels.
- **Screen capture through a GPU buffer.** The GPU driver cannot map the display
  driver's buffers. Only diagnostics used that path.
- **Do not clear a display that nothing has set up.** Tarot's first commit used to
  say that the display is off. The driver believed it without turning off the
  bootloader's picture, powered the pipeline twice and crashed the kernel after
  the first suspend.
- **elogind must ignore the power key.** Its default shuts the phone down at the
  first press. Tarot's package now ships that setting.

## Setting up a phone

The port's README describes a fresh installation, with Tarot and its Android support
in the image. The phone then boots into Tarot, locked, once the account has a
password. To change an installed system instead:

1. Upgrade the port's packages and boot image as its README describes. If the root
   filesystem was not assembled as root, run its `diagnostics/check-package-modes.py`:
   password checks fail without the setgid bit on `unix_chkpwd` and the `shadow` group
   on `/etc/shadow`.
2. Remove `device-unihertz-jellystar-weston`, then install `elogind`,
   `polkit-elogind`, `greetd-phrog`, `networkmanager-wifi`, `upower`,
   `pipewire-pulse` and Tarot's packages, with `tarot-android` and
   `tarot-android-image` for Android apps.
3. Give the account a password, make it a member of `wheel` (only its members may approve
   protected settings, such as automatic sleep), set `cfgfile="/etc/phrog/greetd-config.toml"` in
   `/etc/conf.d/greetd`, and enable `elogind`, `networkmanager` and `greetd`.
   Disable `seatd`.
4. Choose Tarot at startup in **Power & display**, or run
   `PKEXEC_UID=1000 /usr/libexec/tarot-boot-destination set tarot` as root.

A phone that is shut down while USB supplies power starts its charging screen.
Hold the power key for two seconds to boot from there.
