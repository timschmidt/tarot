# Waydroid patch series: plan

Status: started November 1, 2026. W0 is done (negative). W1 is done: our
unmodified build boots on the phone and passes the replay. On the phone, #1,
#2, #3 and #4a now pass (see [Where the series stands](#where-the-series-stands)),
each behind its own `persist.waydroid.*` property. #4b, revised at the owner's
request so that Tarot's trusted keyboard is Android's only keyboard, passed on
the phone, including number and password fields and two apps at once. Tarot's
notification well no longer restarts Android apps (host insets). The image is
packaged with all its properties on, but is not installed. #6 remains.

Tarot runs Android apps through Waydroid in multi-window mode: one Tarot card
per Android task (see [WAYDROID.md](WAYDROID.md)). Several problems that remain
are inside Waydroid's Android image or its Wayland composer, not in Tarot. This
plan collects them into one patch series. Tarot carries the series in a fork,
and each patch is offered upstream.

## Principles

- **Behind a property, off by default.** Each change is gated by a
  `persist.waydroid.*` property. Desktop Waydroid users see no difference, and
  each patch can be proposed upstream on its own.
- **Smallest change first.** If a runtime setting or a change on the Tarot side
  solves a problem, use that instead of rebuilding the image.
- **Verified on the phone.** Every patch is accepted only after
  `tests/phone_waydroid_replay.py` passes on the PinePhone, extended with that
  patch's own checks, and the normal session is restored.

## Problems to solve

| # | Problem today | Where it lives | Proposed change |
| --- | --- | --- | --- |
| 1 | Apps open small, in a floating window in the middle of their card | `lineage-sdk` patch, `PlatformService.launchApp` (plain `startActivity`, no launch options) | Launch fullscreen when `persist.waydroid.launch_maximized` is set |
| 2 | An app does not follow its card's size when the card is resized | Composer ([`wayland-hwc.cpp`](https://github.com/waydroid/android_hardware_waydroid/blob/HEAD/hwcomposer/wayland-hwc.cpp)); the task interface has no resize call | Add `resizeTask(id, w, h)` to the platform service, and call it when the window's size change is acknowledged |
| 3 | Android's title bar (back, minimise, maximise, close) duplicates Tarot's own controls | `frameworks/base`, the title bar drawn on floating windows | Likely solved by #1, since fullscreen tasks have no title bar. If not, skip drawing it when `persist.waydroid.hide_caption` is set |
| 4a | Android's keyboard opens as a separate card ("InputMethod"), away from the field being typed into | Composer ([`multi-window.cpp`](https://github.com/waydroid/android_hardware_waydroid/blob/HEAD/hwcomposer/modes/multi-window.cpp)) | Draw the input method's window inside the focused task's window, so it never becomes a card of its own |
| 4b | Tarot's own keyboard cannot follow Android's text focus; it is opened by hand and sends US key events only | The composer supports no Wayland text-input protocol | **Tarot's trusted keyboard is the only keyboard** for Android: an input method in the image reports Android's text focus to the composer, which speaks the standard text-input protocol to Tarot (see W4) |
| 5 | Cards show no Android app icon | Composer and platform service | Send each app's icon over the Wayland toplevel-icon protocol; Tarot must support that protocol too |
| 6 | Android's wakelocks (without audio) do not keep the phone awake | Waydroid's container manager (untested) | Measure first; if needed, map Android wakelocks to a sleep block on the phone |

Already working without patches: Back (the strip swipe sends `KEY_BACK`),
closing a card ends its Android task, audio holds Tarot's sleep block, and
sleeping with Android open.

## Stages

**W0: Try runtime settings first: done, negative (November 1, 2026).**
Android 13's `am start --windowingMode 1` asks for a fullscreen task. Two phone
runs on revision 85 used a new probe in `tests/phone_waydroid_replay.py`
(`waydroid_windowing`); both restored the session and passed their audits:

| Attempt | Android's task afterwards |
| --- | --- |
| Start on F-Droid's existing task | Same task #7, `mode=freeform`; title bar shown |
| Start with `NEW_TASK | CLEAR_TASK` | Android reused task #7, `mode=freeform` |
| Close the card (task removed), then start | New task #8, still `mode=freeform` |

Android ignores the launch option: in multi-window mode the task display area
forces freeform for every task. So #1 and #3 need a change inside the image,
either to the display area's windowing mode or to how Waydroid launches tasks.
Tarot's card stayed one "F-Droid" card at 360×652 throughout.

**W1: Build infrastructure.**
- Fork `waydroid/android_vendor_waydroid` (which carries the `lineage-sdk` and
  `frameworks/base` patches) and `waydroid/android_hardware_waydroid` (the
  composer). Change the host `waydroid` tool only if a property needs host
  support.
- Rebuild the stock LineageOS 20 Waydroid image unchanged, following Waydroid's
  build guide, and confirm it boots on the phone and passes the existing replay
  before adding any patch.
- Install on the phone as custom images (Waydroid's `waydroid-extra/images`
  directory, or our own update channel through `waydroid init` with system and
  vendor channel URLs), packaged for postmarketOS the same way Tarot itself is.

**W2: Launch fullscreen and follow the card's size (#1, #2, and with luck #3).**
Add phone checks: the window fills its card on first launch of a newly
installed app; resizing the card makes Android resize the task and does not
restart the activity; no title bar appears.

**W3: Hide the title bar (#3)**, only if W2 leaves it showing.

**W4: Tarot's trusted keyboard for Android text (#4a, #4b).** Owner decision,
November 2, 2026: with Waydroid forked, Android apps always use Tarot's trusted
keyboard, never Android's own. The design is set out under
[W4 revised](#w4-revised-tarots-trusted-keyboard-is-the-only-keyboard).
#4a (done) keeps the Android input method's window out of the card list.

**W5: Icons and wakelocks (#5, #6).**

## Owner decisions (November 1, 2026)

1. **Build machine:** this development host, with the tree on its external
   1.9 TB btrfs drive (`waydroid-build/` there: `src/` for the source tree,
   `bin/` for the `repo` launcher, `dl/` for scripts and logs). The host has 16
   cores and 125 GB of RAM.
2. **Forks private until the series is stable;** offer patches upstream after
   that.
3. **Waydroid's test keys,** as its official images use, and **images shipped as
   a postmarketOS package,** packaged like Tarot itself.

The phone runs Waydroid's official `waydroid_arm64` VANILLA image (LineageOS 20
system, MAINLINE vendor), which corresponds to the build target
`lineage_waydroid_arm64-userdebug`.

## W1 build notes (November 1–2, 2026)

The unmodified image builds. The source is the LineageOS 20 tree with Waydroid's
manifests, from Waydroid's build guide. The manifest script was read before it
ran, and the `repo` launcher's signature was checked against its maintainers'
key. The sync is 110 GB.

The build runs in a podman Ubuntu 22.04 container (`waydroid-build/dl/` on the
build drive: `Containerfile`, `build.sh`, `build-inner.sh`). `lunch
lineage_waydroid_arm64-userdebug`, then `make systemimage` (2 h 54 min cold on
16 cores) and `make vendorimage`. Problems met on the way:

- **An interrupted sync left broken checkouts.** The first sync stopped with a
  network error. Eight projects were left half checked out, with most files
  deleted from the index (`external/clang`, `external/autotest` and others), and
  the Chromium WebView prebuilts lacked their LFS file. The symptom was Soong
  failing on an undefined `libclangLibclang`. Fix: `git reset --hard` in each
  dirty project (`repo forall -c 'git status --porcelain'` lists them).
- **Waydroid's patch script is safe to run only once.** It decides "already
  applied" from `repo info`'s *Current revision*, which is the checked-out commit,
  so a second run re-applies patches and leaves duplicate commits. It also needs
  `repo` on `PATH`. Patches are applied once after a sync (to re-apply, first
  reset every patched project to `refs/remotes/m/lineage-20.0`). `build-inner.sh`
  does not run the script.
- **Waydroid's Mesa (26.0.8) needs newer host tools than Ubuntu 22.04 has:**
  Meson ≥ 1.4 (installed from pip), glslang ≥ 12.2 for the AMD and software
  Vulkan drivers (built from tag 15.1.0, with CMake from pip), and Python's
  `pycparser`, `yaml` and `packaging`. Mesa's makefile puts `/usr/bin` first on
  `PATH`, so Ubuntu's own `meson` and `glslang-tools` are left out of the image.

The result (`system.img` 1.99 GB, `vendor.img` 423 MB) is signed with the same
AOSP test keys as Waydroid's official image: the certificates in
`plat_mac_permissions.xml` are byte-identical. The Android build ID
(TQ3A.230901.001), the build type and the set of Mesa drivers also match the
official September 27 build the phone runs.

**Trying an image on the phone** (`tests/phone_waydroid_image.py`): with the
Waydroid container stopped, the images are copied into
`/var/lib/waydroid/images-tarot` and checked against their hashes. Android's data
is renamed aside, and Android gets a full copy (owners, modes, times, extended
attributes, hard links). `images_path` in `waydroid.cfg` is switched, and the
container manager restarts. Afterwards, the configuration and properties files
get their original bytes back. The copy is deleted, and the untouched original
is renamed back and compared with its manifest from before the run. The
replay records `ro.build.display.id`, `ro.build.date.utc` and
`ro.vendor.build.fingerprint`, which prove which image booted.

**On the phone (November 2, 2026): passed.** Revision 85 with our images
passed the replay: Waydroid booted, F-Droid opened as one card, and closing the
card ended its task. Android reported our build (`ro.build.display.id`
`lineage_waydroid_arm64-userdebug 13 TQ3A.230901.001 eng.tim.20261102.052016
test-keys`). Android's existing data (2,948 entries, 228 MB, 222 with extended
attributes) worked unchanged under the new image, since the keys match, and
copying it took 8 s. The restore matched its records: configuration,
properties, the original data (compared with its manifest) and the official
images. The normal session came back, and the independent normal audit passed.
Evidence: `artifacts/m4/session-idle-native/native-ww1-r85-evidence.tar.gz`.

Two earlier attempts changed nothing that needed fixing on the phone:

- The first refused to start. `waydroid status` prints no container line while
  the session is stopped, so the stopped check now asks LXC.
- The second booted the image and passed the replay, but the screen
  brightness came back as 15 instead of the user's 17. The switch then ran
  while the greeter was on screen. Copying 2.4 GB of images kept the greeter up
  for about two minutes, and it dims the screen while idle. Waydroid's lights
  service and a manager restart did not change brightness when tried alone. The
  controller now switches images before the user's session ends and restores
  them after it is back, so the greeter is up for only a moment, as in other
  runs. The brightness was set back to 17.

## W2: first findings (November 2, 2026)

**F11 on the official image** (`waydroid_windowing='key'` in the replay; Android's
data snapshotted with `ImageSwitch()` and restored afterwards, so nothing the
probe changed stayed). The run passed and restored the session.

| Step | Android's task | Card |
| --- | --- | --- |
| F-Droid as opened | #7 `mode=freeform`, bounds 720×1304 (the whole display) | 360×652, title bar shown |
| F11 injected | #7 `mode=fullscreen` | unchanged, **title bar still shown** |
| Card closed, relaunched from Tarot | new #8, `mode=fullscreen` | unchanged, title bar shown |
| F11 again | #8 `mode=freeform` | unchanged |

What this shows:

- **Why W0's launch option was ignored.** Android's `LaunchParamsPersister`
  remembers each app's last windowing mode on a freeform display, and
  `TaskLaunchParamsModifier` lets that remembered mode override the mode asked
  for at launch. After F11, the relaunch came back fullscreen with no option at
  all.
- **The title bar is not tied to freeform.** In Android 13,
  `WindowConfiguration.hasWindowDecorCaption()` is true for every standard app
  window while the *display* is freeform. Fullscreen tasks keep it too, so #3
  needs its own change (W3), whatever W2 does.
- **F-Droid already fills its card.** Since revision 70, Android's display is
  sized from the card, and F-Droid's remembered freeform bounds cover the whole
  display. Apps without remembered bounds still get Android's default smaller
  freeform window, so the launch property is still needed.

**Patches** (local branch `tarot` of `frameworks/base` in the build tree; no
hosted fork yet):

1. `TaskLaunchParamsModifier`: with `persist.waydroid.launch_maximized`, new
   standard tasks on a freeform display open fullscreen, also over a remembered
   freeform mode. An explicit freeform mode or launch bounds in the options
   still win.
2. `DecorView`: with `persist.waydroid.hide_caption`, no title bar. Only the two
   `DecorView` checks change. The window manager's size-compatibility test, which
   uses the same method, is left alone.

Both properties are `persist.*`, so they live in Android's data, like
`persist.waydroid.multi_windows`. The phone run sets them with `setprop` inside
the snapshotted data.

**On the phone with both patches (November 2, 2026): passed.** Our image
(`eng.tim.20261102.085822`) booted in place of the official one. F-Droid first
opened as before: freeform, with the title bar (Android's `DecorCaptionView` in
its view hierarchy). With both properties set, the card was closed and F-Droid
relaunched from Tarot's catalog. It came back as a new task (#8),
`mode=fullscreen`, with no `DecorCaptionView`, and the screenshot shows F-Droid's
own toolbar at the top of the card. Afterwards the official images,
configuration and original data matched their records, and the normal session,
the independent audit and collection passed. Evidence:
`artifacts/m4/session-idle-native/native-ww2-maximized-r85-evidence.tar.gz`
(the F11 run: `native-ww2-f11-r85-evidence.tar.gz`).

So #1 and #3 are solved in the image. To turn them on for the user, the two
properties must be set once in Android's data (for example by Tarot's Android
setup, alongside `persist.waydroid.multi_windows`), and the image must be shipped
(W1's packaging item).

**Card resizing (#2) needs no patch once tasks are fullscreen.** The same
image, with F-Droid fullscreen, rotated through Tarot's control socket
(November 2, 2026). Waydroid already resizes Android's whole display when its
window's size changes, and a fullscreen task follows the display:

| Card | Android display | F-Droid's task | `wm_relaunch` events |
| --- | --- | --- | --- |
| 360×604 portrait | | fullscreen | 4 |
| 720×244 landscape | 1440×488 | fullscreen | 5 |
| 360×604 portrait again | 720×1208 | fullscreen | 6 |

F-Droid redrew in its landscape layout and back. Each change restarts the
activity, as rotating an ordinary Android phone does for apps that do not handle
the change themselves. The `resizeTask` plan in the table is not needed. The
first rotation run lost its record: the phone idle-locked while Waydroid
stopped, and a locked session's status has no card list. The replay now records
that instead of failing.

## W4: Android's keyboard inside the app's card (#4a): passed (November 2, 2026)

A composer patch (local branch `tarot` of `hardware/waydroid`, in the vendor
image) puts Android's keyboard in the window of the task that last had Wayland
keyboard focus, behind `persist.waydroid.ime_in_task`. Layers are placed at
their display position inside each task's window, so this fits tasks that fill
the display (`launch_maximized`). The vendor image's build properties do not
change with the patch, so the run identifies the image by its hash.

One phone run on our image (system with both framework patches, vendor with
the composer patch) did W2 to W4 in turn. F-Droid's search field was focused by
Android taps; the tap points come from OCR of Tarot's screenshot, because
`uiautomator` is killed on this phone.

| Step | Cards | Android's keyboard |
| --- | --- | --- |
| Field focused, as Waydroid ships | F-Droid and **InputMethod** (the keyboard's own card, covering F-Droid) | shown |
| Back, property set, field focused again | F-Droid only | shown, inside F-Droid's card under its search field |

The run also repeated the rotation (display 1440×488 in landscape and 720×1208
in portrait again, task fullscreen). Afterwards the official images, configuration
and original data matched their records, and the normal session, the
independent audit and collection passed. Evidence:
`artifacts/m4/session-idle-native/native-ww4-keyboard-r85-evidence.tar.gz`.

Getting there needed three fixes to the test itself:

- The probe runs longer than Tarot's two-minute idle lock, and a locked session
  hides its cards. The replay now raises both delays to 30 minutes while it
  probes. It puts them back only after its last status read, because setting
  120 s again after more than 120 s without input locks at once.
- After Back, the cursor sits against the field's placeholder text and OCR no
  longer reads it. The second focus reuses the first tap point.
- A locked status at the very end is recorded as `locked_at_end` and does not
  fail the run.

## Where the series stands

| # | Status |
| --- | --- |
| 1 Launch size | Done: `persist.waydroid.launch_maximized` (frameworks/base) |
| 2 Follow the card's size | Done without a patch, once tasks are fullscreen |
| 3 Title bar | Done: `persist.waydroid.hide_caption` (frameworks/base) |
| 4a Keyboard window stays in the task | Done: `persist.waydroid.ime_in_task` (hardware/waydroid) |
| 4b Tarot's trusted keyboard as Android's only keyboard | Done: `persist.waydroid.host_keyboard` (hardware/waydroid, device/waydroid, vendor/extra) |
| 5 Icons | No Waydroid patch needed: card app IDs match Waydroid's desktop entries; card icons are a Tarot feature for all apps |
| 6 Wakelocks | Done: app wakelocks become a host sleep block (frameworks, lineage-sdk, patched host `waydroid` package) |
| Two apps at once | Done: every app keeps its card; height changes (keyboard, notification well) are insets, never display resizes or restarts |

The patches are exported as files under `waydroid-build/patches/` on the build
drive.

## Packaged image (November 2, 2026)

A fourth change (local branch `tarot` of `vendor/extra`) turns the three
properties on by default in Tarot's image, so no setting has to be written into
Android's data. The patches themselves stay off by default, as they would be
upstream. [`packaging/waydroid-images`](../packaging/waydroid-images/APKBUILD)
packaged the images as `tarot-waydroid-images-20.20261102-r0` (aarch64,
975 MB, 2.3 GB installed). Revision r1 replaces them with the images from
the host-keyboard run below (system `168b4cf3…`, vendor `8806b1cc…`).
Package SHA-256 `f0ca95d3fd832fb96b7e2d8018215b506f056bf7a4028c2aa6ad16c3fda9c5f5`. It was built in the same Alpine builder as Tarot and
signed with the same development key. It installs the images where Waydroid looks
for preinstalled ones (`/usr/share/waydroid-extra/images`), with the series'
patches and the pinned source manifest under `/usr/share/doc`. The images in
the package are byte-identical to the ones checked on the phone:

| Image | SHA-256 |
| --- | --- |
| `system.img` | `a0699f9f133ab094efa963180462cfd330a5468421492f18031a375fbc000f19` |
| `vendor.img` | `cbb4e4384083735794fcac69b98fa7459c98f8e0a9ab5c5f910e10b260b3dadb` |

**On the phone: passed.** With nothing set by the test, the three properties
read `true`. F-Droid's first launch from Tarot was a fullscreen task without a
title bar, even though the user's data remembers F-Droid as freeform. Focusing
its search field kept Android's keyboard inside F-Droid's card. Official images,
configuration and data were restored and matched their records. The audit and
collection passed. Evidence:
`artifacts/m4/session-idle-native/native-ww-packaged-r85-evidence.tar.gz`.

The package is **not installed** on the phone. Switching the user's Waydroid to
it permanently is the owner's call: install the package, point `images_path` at
`/usr/share/waydroid-extra/images` and restart `waydroid-container`. Android's
data carries over, because the signing keys match.

## W4 revised: Tarot's trusted keyboard is the only keyboard

Owner decision (November 2, 2026). Android never draws a keyboard. When an
Android text field takes focus, Tarot's trusted keyboard opens for it. Tarot
already serves `text-input-v3`, with its keyboard as the `input-method-v2`
client, and the keyboard already has number, phone, PIN, password and terminal
layouts and a secure mode for passwords. Android's apps only ever receive
committed text, never touches on keys.

**Signalling, Android → Tarot.** Three parts, each behind
`persist.waydroid.host_keyboard`:

1. **An input method in the image** (a small system app). It is Android's only
   enabled input method and its default. A frameworks patch keeps it that way,
   so apps and settings cannot switch to another keyboard while the property is
   set. Android's own keyboard stays in the image but is never enabled. The input
   method draws nothing. It reports:
   - focus entering a field (`onStartInputView`) and leaving it (`onFinishInput`);
   - the field's kind, from `EditorInfo.inputType` and `imeOptions`, mapped to
     text-input-v3 purposes and hints. Password variations become `password`
     with `sensitive_data` and `hidden_text`, and number passwords become `pin`.
     Number, phone, email, URL, date and time map to their own purposes. "No
     suggestions" turns off completion and spell check, and the capitalisation
     flags map to capitalisation hints;
   - the text around the cursor and the selection (`onUpdateSelection`);
   - the cursor's rectangle (`onUpdateCursorAnchorInfo`), in the task window's
     coordinates.
2. **A vendor interface between that input method and the composer**: a stable
   AIDL service in the composer process, with its SELinux rules, following
   the channel Waydroid's frameworks patches already use to send pointer capture
   and idle-inhibit status to the composer. It carries `enable` (with the above),
   `update` and `disable` one way, and Tarot's edits back.
3. **The composer as a `text-input-v3` client.** It binds
   `zwp_text_input_manager_v3` and enables text input on the focused task's
   surface (the task with Wayland keyboard focus, already tracked for #4a). It
   sends content type, surrounding text and cursor rectangle, and commits.

**Signalling, Tarot → Android.** The composer turns each `done` from Tarot
into input-connection calls: `commit_string` → `commitText`, `preedit_string` →
`setComposingText`, `delete_surrounding_text` → `deleteSurroundingText`
(converted from the protocol's UTF-8 byte counts to UTF-16 units). A committed
newline in a single-line field becomes the field's editor action (search, go,
send, done).

**Room for the keyboard.** Today Tarot lays its keyboard over Android apps,
because shrinking the card resized Android's whole display and restarted the
app (revision 75). With an input method of our own, Android can make room the
way it does for any on-screen keyboard. The input method's (empty, transparent)
view takes the keyboard's height, and apps pan or resize inside Android, with
no display change and no restart. Two ways to learn the height, to be tried in
order:
(a) Tarot shrinks the card's configure while text input is enabled, as for
native apps. The composer passes the difference to the input method instead of
resizing Android's display. (b) A fixed height per orientation, set as a
property. With `ime_in_task` (#4a), that transparent window stays inside the
card and never becomes a card of its own.

**Trust.** Tarot's keyboard is trusted because it is built from our own
source. No new keyboard mode is needed. Every kind of field must work with it
as it is: text, numbers, phone numbers, email, URLs, passwords and PINs, each
getting the layout Tarot's keyboard already has for that purpose. Android sees
only committed text, as it would from a hardware keyboard. The text of hidden
fields is not sent to Tarot, because nothing needs it. The key-event fallback
(the Keyboard button, US layout) stays for the official image.

**Phone checks** (each in a data snapshot, as before):

- Tapping F-Droid's search field opens Tarot's keyboard on its own, owned by
  F-Droid's card, with no InputMethod card and no Android keyboard drawn.
- Typing "fdroid" on Tarot's keyboard by touch puts it in the field; backspace
  removes a character, and Enter runs the search.
- Number and password fields take typed text and Backspace.
- The keyboard hides when the field loses focus (Back) and when the card closes.
- While the keyboard is up, the field stays visible above it. `wm_relaunch`
  does not move and Android's display size does not change.

**Order:** (1) the composer's text-input client, driven at first by a test
command in place of the input method; (2) the input method and its
default-only enablement; (3) room for the keyboard; (4) the phone checks above.

## W4 revised on the phone: passed (November 2, 2026)

What was built (local `tarot` branches; patches under `waydroid-build/patches/`):

- `hardware/waydroid`: `IWaydroidWindow@1.3` (`enableTextInput`,
  `updateTextInput`, `disableTextInput`) and `IWaydroidTextInputCallback`
  (`done` with delete, commit and preedit, `left`, `keyboardInset`). The composer
  is a `zwp_text_input_v3` client (`text-input.cpp`) on the focused task's
  surface. While a field has text input, a configure that keeps the width but
  shortens the window is room for Tarot's keyboard. The window geometry follows
  it, Android's display keeps its size, and the input method gets the inset.
- `device/waydroid`: the VINTF manifest declares `window@1.3`.
- `vendor/extra`: `WaydroidHostInput`, a platform-signed system app. It draws no
  keys. It maps `EditorInfo` to text-input purposes and hints, sends the text
  around the cursor (never for hidden fields), the cursor rectangle and updates,
  and applies Tarot's edits. Byte counts become UTF-16 lengths, and deletes in
  hidden fields become Backspace keys. Its only view is an empty strip as tall as
  the inset. At boot it makes itself the only enabled input method and the
  default, and allows itself with Waydroid's hardware-keyboard configuration.
  It logs only the lengths of the text around the cursor, never the text.
  `persist.waydroid.host_keyboard` is on by default in Tarot's image.

Tarot needed no change: it already serves `text-input-v3`, and its keyboard
sends text with `commit_string`, Backspace as `delete_surrounding_text` (or a key
when the text is unknown) and Enter as a key.

**Phone run** (`waydroid_windowing='host_keyboard'`, real touch through the
replay; Android's data snapshotted and restored):

| Check | Result |
| --- | --- |
| Android's input methods | only `org.waydroid.hostinput/.HostInputMethodService`, also the default |
| F-Droid's search field tapped | Tarot's keyboard opened, owned by F-Droid's card; no InputMethod card; Android reports our input method shown |
| Room for the keyboard | card 360×604 → 360×364; Android's display stayed 720×1208; F-Droid resized its content above the keyboard |
| "fdroid" typed by touch | in the field (OCR); 6 characters before the cursor |
| Backspace | 5 characters |
| Enter | ran F-Droid's search; Android and Tarot both hid the keyboard |
| Back | keyboard stayed hidden |
| Restarts | `wm_relaunch` 2 before and after; display size unchanged |

Official images, configuration and data were restored and matched their records.
The normal session, the independent audit and collection passed. Evidence:
`artifacts/m4/session-idle-native/native-ww4-host-keyboard-r85-evidence.tar.gz`.

The first attempt found a mistake. Tarot's notification strip appeared below
F-Droid's card after its first size and shortened it, and the composer took that
for the keyboard. Android's display kept its old height, and the strip covered
F-Droid's bottom bar. A shorter window now means keyboard room only while a
field has text input; any other shortening resizes the display as before.

Not covered by this run: number and password fields, and the keyboard
following focus between cards. A second run with a test app covers these (see
below). Also not covered: keeping another input method from being enabled after
boot. The boot receiver sets the defaults again at every boot, but nothing
stops a change made in Android's settings until the next one.

## Two Android apps at once (November 2, 2026)

The first run with a second Android app open (a test app with plain, number
and password fields, built in the tree as `WaydroidHostInputTextFields`,
installed only into the snapshot) found two problems that one app could not
show. Both are fixed in the image; their combined phone run is still pending.

1. **Opening a second app took the first app's card away.** A fullscreen task
   makes every task behind it invisible. An invisible task draws nothing, the
   composer destroys windows without layers, and Tarot loses the card. Patch
   (frameworks/base, `TaskFragment`): on a freeform display with
   `launch_maximized`, a fullscreen root task does not hide other standard root
   tasks, as freeform tasks never did. They stay visible and paused. On the
   phone, F-Droid's card then survived the test app opening, and switching to
   F-Droid hid Tarot's keyboard.
2. **A card height change recreated every Android window.** Every task window
   shares Android's one display. Tarot's notification well comes and goes with
   notifications and changes every card's height by 48 points, and the composer
   resized the display each time. That restarts every app's activity, and in the
   run it replaced both Android cards with new ones. Resizing on notifications
   was considered and rejected for that reason. Fixes:
   - composer: with `host_keyboard`, a change of height alone never resizes the
     display. Only a new width (rotation) does. On the phone, the display then
     stayed 720×1304 and both cards kept their identity while switching.
   - **host insets** (owner asked whether our fork can make room without
     restarts; it can). The composer reports a height-only shortening outside
     text input through `IWaydroidWindow@1.3.setInsetsCallback`. The host-input
     app keeps an invisible, untouchable bottom window of that height that
     provides the extra navigation bar inset, so apps fit above the well as
     above a navigation bar. A frameworks patch (`DisplayPolicy`) leaves that
     bar out of the decor insets behind `persist.waydroid.host_insets`. Stock
     Android 13 counts navigation bars toward the display configuration, which
     would restart every app.

Also learned: Android does not show the keyboard again by itself when a task
with a focused field comes back; a person taps the field. The probe now does.

**On the phone: passed (November 2, 2026).** Images `eng.tim.20261102.202906`
(system `1d27b9e6…`, vendor `34308df9…`), `waydroid_windowing='host_all'`,
Android's data snapshotted and restored:

| Check | Result |
| --- | --- |
| Second Android app opens | F-Droid's card stays |
| Switch to F-Droid, then back | keyboard hides; tapping the still-focused field brings it back; "c" appends (3 characters) |
| Number field (tapped) | composer gets purpose 2; Tarot shows its numeric pad; "12" arrives, Backspace leaves 1 |
| Password field (tapped) | composer gets purpose 8 with hidden and sensitive hints; Tarot shows its "Private entry" letters; "secret" arrives, Backspace leaves 5 |
| Back | keyboard hides; test app uninstalled |
| Notification well cleared, posted, cleared | card area 604 → 652 → 604 → 652; Android's display stays 720×1304; `wm_relaunch` unchanged; cards unchanged; band 96 → 0 → 96 → 0; F-Droid's bottom bar visible above the well |

The normal session, the independent audit and collection passed. Evidence:
`artifacts/m4/session-idle-native/native-ww8-host-keyboard-insets-r85-evidence.tar.gz`.

Getting there took five runs. The phone first dropped off Wi-Fi mid-copy, and
the address it was reached on over USB turned out to be another postmarketOS
device (its host key did not match), so logins now check the phone's host key.
The other fixes were to the test or to the input method:
- tap the field after switching back, through Tarot and below the test app's
  action bar;
- tap the number and password fields rather than starting the activity again
  (without `singleTop` that made a new instance whose focus request came too
  early);
- the input method now describes a newly focused field from `onStartInput`
  while the keyboard stays shown, since there is no new `onStartInputView` then.

Package `tarot-waydroid-images-20.20261102-r2` holds these images (SHA-256
`1c7abaeb1ae37a6d41ba85f70e51df8a3e2ff52f9253d8e4c4901ece90ca042a`), with the
16 patches (`waydroid-build/patches-w8/`) and the pinned manifest. It is not
installed on the phone.

## Installed on the phone (November 2, 2026)

At the owner's request, `tarot-waydroid-images-20.20261102-r2` is installed on
the phone and Waydroid uses it. `install-waydroid-images-r2.py`
(`artifacts/m4/session-idle-native/`, run as root once, while Android was
stopped) did the following:

- checked the package's SHA-256;
- installed it with `apk add --allow-untrusted` (development key, as for Tarot);
- checked the installed images against the tested hashes;
- kept the previous configuration as `/var/lib/waydroid/waydroid.cfg.tarot-before-images`;
- set `images_path = /usr/share/waydroid-extra/images`;
- restarted `waydroid-container`.

The official images remain in `/var/lib/waydroid/images`. **Rollback:** put
`images_path = /var/lib/waydroid/images` back and restart `waydroid-container`.
Android's data carries over in both directions, because the keys match.

**Installed image checked (W9, November 2, 2026): passed.** With Android's
data snapshotted, Android booted the package's build (`eng.tim.20261102.202906`).
Its only and default input method was the host keyboard. "fdroid" typed by touch
on Tarot's keyboard reached F-Droid's search (6 characters, Backspace 5), and
there were no relaunches. The normal session, audit and collection passed.
Evidence: `native-ww9-installed-r85-evidence.tar.gz`. The run's own audit
looked for the typed-text flag one level too high; a corrected copy, run beside
the frozen one, passed.

## #6 measured: Android wakelocks do not reach the host (W10)

On the installed image, a test app held a partial Android wakelock for 180 s.
Android's data was snapshotted, and nothing suspended the phone. (The first
attempt, in W9, was invalid: the app let its wakelock be garbage-collected after
2 s.)

| Moment | Android's wake locks (`dumpsys power`) | logind inhibitors | Container |
| --- | --- | --- | --- |
| Before | none | ModemManager, NetworkManager, Tarot, UPower (all `delay`) | running |
| App window open | `PARTIAL_WAKE_LOCK 'tarot:test'` | the same four | running |
| App's card closed (held 28 s) | still held | the same four | running |
| App stopped | none | the same four | running |

Nothing from Android ever appears among the host's inhibitors, so the phone's
idle sleep would suspend it and pause an Android download or sync in the middle.
Evidence: `native-ww10-wakelock-r85-evidence.tar.gz`. A fix needs the host side:
Waydroid's container manager (the `waydroid` Python tool) would have to take a
visible logind sleep block while Android holds a partial wakelock. Android's
side can report it through the platform's existing hardware service. That is a
fork of the host package, so it is the owner's decision.

## #6 fixed: app wakelocks hold off sleep (November 2, 2026)

Owner decision: fork the host tool. Three parts:

- **Android** (`frameworks/base` and `lineage-sdk`, `tarot` branches):
  `PowerManagerService` watches for partial wakelocks held by apps, owned by an
  app uid or held for one through its work source (JobScheduler, WorkManager).
  Disabled wakelocks do not count. System services' short wakelocks are not
  forwarded. A hold is reported after 3 s and a release at once, through a new
  `IHardware.setWakeLock(boolean)` (transaction 8, added last). Gated by
  `persist.waydroid.forward_wakelocks`, on in Tarot's image.
- **Host** ([`packaging/waydroid-host`](../packaging/waydroid-host/APKBUILD)):
  Alpine's community `waydroid` 1.6.2 recipe plus one patch, as
  `waydroid-1.6.2-r101`. Its container manager holds a logind `sleep:idle`
  **block** inhibitor ("Waydroid: An Android app is working") while apps hold a
  wakelock, and drops it when they stop or the session ends. (`r100` was built
  without `coreutils`, Alpine's build dependency, and shipped a broken
  `/usr/bin/waydroid` link. The link was repaired on the phone and `r101`
  replaced it.)
- **Installed:** `waydroid-1.6.2-r101` and `tarot-waydroid-images-20.20261102-r3`
  (system `20593a00…`, vendor `34308df9…`, package SHA-256
  `b12a1e778da7ca93638011837462dd63b5c086c2595e5bc1477c048025403382`, 21
  patches in five projects).

**On the phone.** A test app held a partial wakelock. The table is W12b, on
the installed r3 image and host package; the audit and collection passed
(`native-ww12-installed-wakelock-r85-evidence.tar.gz`). W11b showed the same
sequence on test images identical to r3's system image.

| Moment | Android's wake locks | "Waydroid" block |
| --- | --- | --- |
| Before | none | no |
| App window open | `tarot:test` | **yes** |
| App's card closed | `tarot:test` | yes |
| App stopped | none | no |

The host log shows each hold and release. In the first run (W11), Android
disabled the wakelock of the now-cached app shortly after its card closed, and
the block followed Android and went. On the installed r3 (W12), a block was
already there before the test: one of the owner's apps (in the snapshot of
their data) held a wakelock as Android finished starting. It stayed while the
test app held its wakelock and went when that stopped (23:18:23 to 23:20:15).
That run's "no block before" condition was too strict for real data.

**What the block does here.** Automatic sleep is off on this phone (Tarot
setting `automatic = false`; elogind's `IdleAction` unset). So the block
affects an explicit sleep request from the session, as Tarot's audio block
does. If automatic sleep is turned on, elogind also skips its idle action while
the block holds. A sleep request from the test replay cannot show the block's
effect, because polkit refuses a caller outside the active session before
logind consults inhibitors (`InteractiveAuthorizationRequired` with and
without the block). That check was dropped. An end-to-end idle-sleep test needs
automatic sleep on and a window without SSH (an open SSH session counts as
never idle).

**End-to-end automatic sleep with an Android wakelock: passes (W15).** The run
installed `tarot-automatic-sleep` (elogind `IdleAction=suspend`, 10 s) and
rebooted, because elogind arms its idle action only at startup. In a
diagnostic session with automatic sleep on (screen off and lock after 15 s),
Android ran with the test app holding a partial wakelock for 400 s. With no
SSH session open, the phone **stayed awake for the full 90 s check**, with
Waydroid's block ("An Android app is working") as the only one. After the app
was force-stopped, **it suspended by itself 23 s later** through elogind's
idle action, with no explicit suspend call. The RTC alarm then woke it, and the
session came back locked and protected. The test app was uninstalled, the
subpackage removed (`IdleAction` back to `ignore`), and the owner's session
and settings restored. The independent audit and collection pass. The first
attempt failed on a test race: Android's boot left the session without input
for minutes, so the 15 s lock applied at once and the next status had no
display settings; the replay now accepts that lock as confirmation. Evidence:
`native-ww15-automatic-sleep-android-r85-evidence.tar.gz`.

Records: `native-ww11-r85-record.tar.gz`, `native-ww11b-r85-record.tar.gz`,
`native-ww12-r85-record.tar.gz`. Audits and collection could not run for these,
because each run's audit compares against the normal session that the next run
replaced.

## Next step

- Wi-Fi: see `DEVICE_BASELINE.md` (power saving off fixed the failed
  reconnects; firmware roaming caused the "connected, no traffic" failures).
- **Keep Android ready** (M6A step 6): built (Tarot r87), phone run W17 next.
- Card icons need no
Waydroid patch: Android card app IDs (`waydroid.<package>`) match Waydroid's
desktop entries, so icons are a Tarot feature for all cards.
