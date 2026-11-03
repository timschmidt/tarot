# Android apps through Waydroid

This page records the [M6A](DEVELOPMENT_PLAN.md#m6a-android-applications-as-cards-through-waydroid)
investigation. The plan allows its first two steps (platform audit and window
model) to start before M6; no Tarot code integrates Android yet.

## Platform audit, October 31, 2026

On the development PinePhone Pro, running postmarketOS 26.06 with kernel 7.0.0:

| Requirement | Finding |
| --- | --- |
| Packaging | `waydroid` 1.6.2 with `waydroid-openrc` from the distribution, pulling LXC 7.0.0, libgbinder 1.1.45, gbinder-python and iptables |
| Binder | `CONFIG_ANDROID_BINDER_IPC=y` with fixed `binder`, `hwbinder` and `vndbinder` devices; binderfs is not built, and Waydroid uses the fixed devices |
| Containers | Device cgroups, PSI, memfd, veth, bridge and NAT are available; loop and FUSE load as modules |
| Image | `waydroid init -s VANILLA` fetched LineageOS 20.0 (Android 13), system build 2026-09-27 (912 MB download, 1.99 GB image), and the MAINLINE vendor image 2026-10-22 (148 MB, 422 MB) from Waydroid's OTA channel on SourceForge. VANILLA carries no Google applications |
| Rendering | Hardware accelerated. SurfaceFlinger reports `Mali-T860 MC4 (Panfrost)`, OpenGL ES 3.1 with Mesa 26.0.8; buffers come from minigbm (`gbm_mesa`) on `/dev/dri/renderD128`, and `ro.hardware.vulkan` is `panfrost`. Tarot keeps `card1` (rockchip-drm) for the display |
| Boot | Android reported `sys.boot_completed` about 24 s after the session started |
| Memory | 303 MB in use before; 1,700 MB with Android and one app running (the container cgroup reports 2.8 GB including page cache); 333 MB after stopping it, on a 3.8 GB phone |
| Storage | 2.3 GB of images under `/var/lib/waydroid/images`; 88 GB were free |

Image license and updates: the images are LineageOS builds published by the
Waydroid project, mostly Apache 2.0 and GPL components; a full license
inventory of the image has not been made. They update through the OTA URLs in
`/var/lib/waydroid/waydroid.cfg`, and `waydroid upgrade` applies them. Choosing the
VANILLA type is how a Google-free image is selected. Tarot neither ships nor
modifies the image.

### Networking on postmarketOS

The container got no address at first: Android's DHCP requests went
unanswered. postmarketOS's `inet filter` table drops input and forwarding by
default, and nftables requires every base chain on a hook to accept a packet,
so Waydroid's own accepting `lxc` table is not enough. The fix is the
distribution's `waydroid-nftrules`, but installing it only places
`51_waydroid.nft` in `/usr/share/nftables.avail`. It must be linked into
`/etc/nftables.d`, like `50_sshd.nft`, and nftables reloaded.

A reload flushes the `lxc` tables that Waydroid's network script created, so
NAT stops until the container restarts. After restarting it, Android got
192.168.240.112 and reached the internet (about 14 ms to 1.1.1.1, with DNS).
Tarot's Settings integration must order these steps, or recover the container
after any firewall reload.

### Power behavior

With `suspend_action = freeze` (the default), Android asks the container
manager to suspend when it has nothing on screen, and the whole container is
frozen through `lxc-freeze`. While frozen, `waydroid app install` silently does
nothing and `waydroid prop` thaws it briefly. `waydroid` commands that talk to
the session need the session bus, so tools must run with Tarot's environment.

## Window model

`persist.waydroid.multi_windows` set to `true` gives each Android task its own
Wayland window instead of one full Android screen. F-Droid 1 (APK from
f-droid.org, signature verified against F-Droid's key
`37D2 C987 89D8 3119 4839 4E3E 41E7 044E 1DBA 2E89`) was installed with
`waydroid app install`.

`tests/phone_waydroid_replay.py` checks Tarot's side in a diagnostic session on
signed revision 66, through the frozen native controller. It launches
`waydroid.org.fdroid.fdroid.desktop` from Tarot's catalog with the Waydroid
session stopped, reads Tarot's cards and Android's tasks, closes the card
through Tarot and stops the session again. Three runs; each restored the normal
session exactly and passed an independent normal audit:

| Run | Result |
| --- | --- |
| 1 | A card titled "Waydroid" appeared after 6.5 s. Android was still booting (its only task was `FallbackHome`); the replay read the cards too early. The screenshot shows the LineageOS boot animation inside a Tarot card |
| 2 | Boot card "Waydroid" after 8 s. Android reported the F-Droid task after 52 s, by which time Tarot showed exactly **one card, titled "F-Droid", with app_id `waydroid.org.fdroid.fdroid`**; the boot card was gone. Closing the card in Tarot removed the Android task. Evidence `f8dde1966aa798425a86c38c9bbf924db6e581642d6a5ac2df340b7036eaab8e` (run 2's normal audit initially checked the wrong replay key; a corrected copy outside the frozen payload passed) |
| 3 | Same card behavior (task after 48 s, one "F-Droid" card, closing removes the task), plus geometry: Tarot's surface was the full card, 360×604 logical, while Android ran the task **freeform** at `Rect(162, 292 - 559, 1012)` on a 720×728 display. Evidence `6c396cd17d88e82f7407483b0203af0535f88bf7ff64dae342387b2269b85582` |

<img src="recordings/waydroid/fdroid-card-freeform.png" alt="An F-Droid card in Tarot: a small freeform Android window with its notification prompt, clipped at the bottom, over Tarot's wallpaper" width="240">

What works: one card per Android task with Android's app name as the title,
a temporary "Waydroid" card while Android boots, Android's launcher never
appearing as a card, the permission prompt staying inside its app's card, and
close ending the Android task (`removeTask`, Android's semantics). Rendering is
accelerated.

What does not yet:
- **Apps do not fill their card.** In multi-window mode Android launches tasks
  in freeform mode at its default size, so the app sits small in the middle of
  the card with Android's caption bar, and Tarot's wallpaper shows around it.
  Waydroid's composer ([`wayland-hwc.cpp`](https://github.com/waydroid/android_hardware_waydroid/blob/HEAD/hwcomposer/wayland-hwc.cpp))
  sizes one Android display from its first window and gives every task window
  that size; its task interface offers `setFocusedTask`, `removeTask`,
  `getAppName` and `removeAllVisibleRecentTasks`, but no resize. `am task
  resize <id> 0 0 <w> <h>` inside Android (root) does make the task fill the
  display, and Waydroid's F11 patch toggles freeform and fullscreen. The clean
  fix is upstream: resize a task window's Android task to the size the
  compositor configures, or launch tasks fullscreen on phone-sized displays.
  Sending F11 from Tarot would be a special case and is not planned.

  Where the freeform mode comes from: Android's display is fullscreen, but its
  task display area carries a freeform override in multi-window mode, and
  Waydroid's `PlatformService.launchApp` (in its `lineage-sdk` patch) starts the
  app with a plain `startActivity` and no launch options. Nothing at runtime
  (`cmd window`, `enable_freeform_support`, Waydroid properties) changes this.
  The smallest upstreamable change is in that method: when
  `persist.waydroid.multi_windows` is on, pass `ActivityOptions` with
  `setLaunchBounds` set to the display bounds (or fullscreen windowing), behind
  a property such as `persist.waydroid.launch_maximized` so desktop users keep
  freeform. It only takes effect in a rebuilt LineageOS system image, which
  this development host cannot build (its disk is full), so it is not yet
  written or tested.
- **The Android display size varied, fixed in revision 70.** Run 3 calibrated
  to 720×728 and clipped the window. Revision 69 records each window's
  acknowledged configure sizes in diagnostic status. Its run showed Waydroid's
  boot window acknowledging 360×412 twice before 360×652: 240 points (the
  on-screen keyboard) shorter. The keyboard was still up for the previous
  card when the boot window appeared, Tarot reserved keyboard space for every
  card, and Waydroid fixed Android's display from that first configure.
  Revision 70 reserves keyboard space only for the card family that owns the
  keyboard, as fullscreen windows already did; a new window gets the full card.
  In the revision 70 run the boot window and the F-Droid card acknowledged only
  360×652. Evidence `efcbd685bdcd85f882ebb2ba89bc4720d02c4987e00b09364d882c4f56af4d8a`.

  In that run F-Droid also filled its card. That is partly because Android
  remembers an app's last freeform bounds, and the earlier `am task resize`
  experiment left F-Droid's at the full display; a newly installed app still
  opens at Android's small default size until the launch fix below exists.
  The revision 69 run itself passed but its controller aborted restoration:
  NetworkManager briefly kept runtime profiles for Waydroid's bridge and veth,
  which the strict baseline compared. The replay now waits for the network
  state to match its start before the session ends.
- Android's app icon is not yet shown on the card, and popups other than the
  permission prompt, fullscreen and the keyboard reservation are untested.

<img src="recordings/waydroid/fdroid-card-r70.png" alt="F-Droid filling its Tarot card, with Android's freeform caption bar at the top" width="240">

## Launch and catalog, first observations

Waydroid writes one desktop entry per Android app to
`~/.local/share/applications/waydroid.<package>.desktop`, for example:

```
Name=F-Droid
Exec=waydroid app launch org.fdroid.fdroid
Icon=/home/user/.local/share/waydroid/data/icons/org.fdroid.fdroid.png
Categories=X-WayDroid-App;
```

Tarot's launcher reads these like any other entry, from the next compositor
start. `waydroid app launch` starts the Android session itself when none is
running, which is the lazy start the plan asks for, but it needs the root
container manager. That service is enabled on the development phone for this
evaluation (`rc-update add waydroid-container default`); Android itself only
boots on the first launch. Undo with `rc-update del waydroid-container
default`, or remove the packages and `/var/lib/waydroid`.

## Text input

Measured on revision 71 in two native diagnostic runs that opened F-Droid's
Search tab and tapped its search field by OCR (both restored the normal session
and passed independent audits):

- **No Tarot keyboard.** Waydroid's composer implements no Wayland
  text-input protocol; it forwards only `wl_keyboard` key events. Tarot's
  keyboard shows only while a client has an active input-method context, so a
  focused Android field never brings it up, and the gesture strip's
  **Keyboard** button does not show it either.
- **Android's keyboard, as a separate card.** With the field focused, Android
  showed its own keyboard (`mInputShown=true`); the image already sets
  `show_ime_with_hard_keyboard=1`. Waydroid's multi-window mode maps Android's
  input-method layer to its own toplevel, `app_id` "InputMethod", with no
  parent ([`multi-window.cpp`](https://github.com/waydroid/android_hardware_waydroid/blob/HEAD/hwcomposer/modes/multi-window.cpp)).
  Tarot therefore made it a card and switched to it, so the keyboard appears
  over the wallpaper and the field being typed into is out of sight. The two
  keyboards never competed.
- Run 1 tapped only the Search tab, focused no field, and saw neither keyboard;
  run 2 tapped the field.

<img src="recordings/waydroid/android-keyboard-card.png" alt="Android's keyboard shown as a separate Tarot card titled InputMethod, over Tarot's wallpaper" width="240">

The owner chose Tarot's own keyboard sending key events (option 1 below) now,
with the upstream fix (option 2) perhaps later.

**Tarot's keyboard in key-event mode (revisions 72–75).** With Android's own
keyboards disabled, the gesture strip's **Keyboard** button shows Tarot's
keyboard for a focused client that has no text-input object, and taps become
virtual-keyboard key presses. Getting there on the phone took three findings:

- Revision 72: the keyboard closed itself when the compositor reported no
  active text field. It now stays open until hidden.
- Revisions 73–74: a timeline of the view showed F-Droid's window destroyed and
  recreated twice within a second of opening the keyboard. Android's log gave
  the cause: Tarot shrank the card for the keyboard, Waydroid resized Android's
  whole display to match (720×1304 → 720×824 and back), and each display
  change relaunched F-Droid's activity. The keyboard, owned by the vanished
  window, hid itself. Tarot now overlays a hand-opened keyboard over a client
  without text-input instead of resizing it.
- Revision 74's overlay never applied: it was set on a keyboard surface the
  keyboard process creates only when asked to show. Revision 75 keeps the
  request until the surface exists.

In the revision 75 run (package
`dd6ddb0ec36fa763fb03ebe0e58bcf79576c658690348243f7479370430736f9`, evidence
`ebea87c4f2db110523684df30b3ce8082ca255c4ba1d5d4c62b240d0ee262ddc`), F-Droid
kept one window at full size, the keyboard stayed up, and "fdroid" typed by
touch appeared in its search field. `tests/key_event_keyboard_replay.py` covers
the overlay on the host with a client without text-input.

<img src="recordings/waydroid/tarot-keyboard-in-fdroid.png" alt="Tarot's keyboard over F-Droid, before and after typing fdroid into its search field" width="480">

Limits: the keyboard does not follow Android focus, so it is opened by hand;
characters outside the US layout are dropped; Android's word suggestions are
not available; and the test disables Android's keyboards for the run, which a
user would set once. The upstream option remains:

1. **Upstream: parent the keyboard window.** Waydroid could call
   `xdg_toplevel.set_parent` on its "InputMethod" window with the focused
   task's window, so Android's own keyboard stays in that card.

## Back

Revision 84 adds Back from the gesture strip, as the interaction design
specifies: a right-to-left swipe of at least the packet's 54 units within the
strip. It closes an open System Menu step or the notification dashboard, and
for a Waydroid task sends `KEY_BACK` (158) to the focused window; Waydroid
forwards Linux key codes and Android's generic layout maps that key to Back.
Other apps keep their own Back control; nothing is injected for them.
`tests/back_gesture_replay.py` checks a probe posing as a Waydroid task receives
`KEY_BACK` and an ordinary app receives nothing.

On the phone (package
`577abe933c10accf5ce5d806d7eb5bda5a42234222efb84a09ce4f9b0f8c12dc`), after
"fdroid" was typed into F-Droid's search, the strip swipe returned F-Droid to
its main screen and its card stayed in view; the normal session was restored
and an independent audit passed. Evidence
`a66e1bc926dfab89aa09968edbcf14e885cb277a9f8b48f32df977daef46b9cc`.

<img src="recordings/waydroid/back-from-strip.png" alt="F-Droid search with fdroid typed, then F-Droid's main screen after the Back swipe" width="480">

## Lock and suspend with Android running

With F-Droid shown in its card, revision 84 ran one real lock, kernel
suspend (9.7 s), RTC wake and PAM unlock in a diagnostic session. After
unlocking, Tarot showed the same cards and view, Waydroid reported the
session and container running, F-Droid's Android task was still present and
the card redrew live. The session then stopped cleanly and the normal session
was restored; an independent audit passed. Evidence
`6c5986d3e1b5d98be00f6c774e9005f77ea3eee8de170af4d18aa502fa537d9f`.

<img src="recordings/waydroid/fdroid-after-suspend.png" alt="F-Droid's main screen in its card after a real suspend and unlock" width="240">

A second run slept for 119 s with F-Droid shown: the same checks passed
(session and container running, F-Droid's task present, cards and view
unchanged), Android stopped cleanly afterwards, the normal session was
restored and an independent audit passed. It needed the suspend helper to
accept a longer, explicitly bounded wake (`--max-wake-seconds`, default still
35 s). Evidence
`514881b8b82295c5560972b0cd4804f38b64daf5ef76252956a4f82eec3a824f`.

Audio while asleep (owner-approved, VLC 3.7.2 arm64 from F-Droid, SHA-256
checked against F-Droid's index on the host and on the phone; revision 85):
Android's playback reaches the host as one PulseAudio stream, and Tarot holds
its login1 sleep block while it plays. A real sleep request during playback
is refused ("A non-root sleep block is active"), so the phone stays awake and
the sound continues. Stopping playback releases the block within seconds, and a
real 25 s lock/suspend/wake/unlock with Android running then passes. The run
removed VLC and the tone and restored the session with settings and controls
unchanged. Earlier attempts with Fossify Music never started playback from a
script (its library stayed empty), and one run was cut short when the phone's
battery ran flat. Not covered: Android wakelocks without audio, and automatic
sleep with Android active.

## Idle cost

With the screen locked and dark, CPU busy time (percent of one core) and
interrupts over 60 s windows on revision 70:

| State | Busy | Interrupts/s | Memory available |
| --- | --- | --- | --- |
| Stopped (container manager only) | 9.7% | 449 | 2989 MB |
| Session running, nothing shown (container frozen) | 16.7% | 2164 | 1955 MB |
| F-Droid open | 14.0% | 2104 | 1883 MB |
| Stopped again | 7.5% | 394 | 3137 MB |

Most of the frozen state's extra cost was not Android: Tarot's Wi-Fi adapter
reread NetworkManager on every signal, and Waydroid's bridge and veth devices
made each reread bigger. Revision 71 fixes that
([measurements](recordings/network-idle/README.md)); with the container frozen,
polkitd dropped out of the busy list. Memory stays about 1 GB lower while a
session runs, frozen or not. No energy figure is claimed: the phone was on USB
power.

## Battery cost

Measured on battery (USB unplugged), screen off and the session awake (automatic
sleep off), sampling the fuel gauge every 10 s for 10 minutes per state after a
2-minute settle, by a script running on the phone with SSH idle:

| Waydroid | Mean draw | Median | Power |
| --- | --- | --- | --- |
| Stopped | 496 mA | 486 mA | 2.01 W |
| Session running, container frozen | 517 mA | 499 mA | 2.07 W |
| F-Droid open, container running | 524 mA | 508 mA | 2.08 W |

Android adds about 20–30 mA (4–6%) while the screen is off. The phone itself
dominates: awake with the screen off it draws about 0.5 A, and the battery fell
from 99% to 85% in 36 minutes. Automatic sleep, not Android, decides battery
life. Raw samples: `artifacts/m6a/battery/battery.jsonl`.

## Keep Android ready

Implemented November 2, 2026 at the owner's request; not yet verified on the
phone. **Keep Android ready** is a switch on the **Android apps** page of the
device menu, off by default. Its secondary text says what it costs: "Starts
Android in the background after you log in, so Android apps open quickly. Uses
about 1.4 GB of memory." It is saved in `~/.config/tarot/settings.toml`
(settings schema version 7; older files migrate on the next save):

```toml
[android]
keep_ready = true
```

- The page and switch appear only when `/usr/bin/waydroid` exists and Waydroid
  has been initialised (`/var/lib/waydroid/waydroid.cfg` exists), checked at
  login, and only in a session with the real system services. Without
  Waydroid, or with the switch off, Tarot runs nothing.
- When the switch is on at login, or is turned on later, Tarot runs
  `waydroid session start` as the session user, with the session's Wayland
  environment and no shell. Waydroid 1.6.2 starts Android with no window
  until an app is launched, so no card, loading screen or notification
  appears. The command stays running while Android does; Tarot reaps it when
  it exits and logs failures. If a session is already running it exits with a
  harmless error. `waydroid app launch` then reuses the running session.
- Turning the switch off runs `waydroid session stop`, but only if no Android
  card is open (no card whose app_id starts with `waydroid.`). With an Android
  app open, Tarot leaves the session running, just like a session started by
  launching an app: closing the app later does not stop it, and Waydroid
  freezes the container once no Android window is open.
- Locking, sleep and the compositor behave exactly as without it; Waydroid
  freezes the container by itself while no Android window is open.
- The development control socket reports it as `android` in `status`
  (`available`, `keep_ready` and the save state) and sets it with
  `{"command":"keep_android_ready","enabled":true}`.

## Next

Android's title bar stays for now: the owner chose to treat it as an upstream
limitation rather than crop it in Tarot. It, the launch size, the keyboard and
related fixes inside Waydroid are planned as one patch series in
[WAYDROID_PATCHES.md](WAYDROID_PATCHES.md).

1. That plan's first stage (W0) is done: Android ignores
   `am start --windowingMode 1` and keeps every task freeform, so fullscreen
   apps without a title bar need a rebuilt image. W1 is done: an unmodified
   image built from source boots on the phone in place of the official one and
   passes the replay. Android's data is kept, and everything is restored
   afterwards. With three patches of ours (W2 to W4), apps relaunched from
   Tarot open fullscreen in their card without Android's title bar, follow the
   card when it changes size, and type with Tarot's own trusted keyboard: it
   opens when an Android field is tapped and makes room inside the app, and
   Android's keyboard is never used.
2. Suspend while Android holds a wakelock without playing audio.
3. **Keep Android ready** (owner request, November 2, 2026): an optional
   setting that starts Waydroid silently at boot and keeps it resident, so
   Android apps open without waiting for Android to boot. See M6A step 6 in the
   [development plan](DEVELOPMENT_PLAN.md#m6a-android-applications-as-cards-through-waydroid).
   Implemented ([above](#keep-android-ready)); launch latency, memory and
   battery with it on and off remain to be measured on the phone.
