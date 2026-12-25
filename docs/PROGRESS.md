# Progress notes

This page holds the detailed revision history and feature notes that used to
live in the repository README. The [implementation status](IMPLEMENTATION_STATUS.md)
holds the evidence up to October 30, 2026, and the [development plan](DEVELOPMENT_PLAN.md)
defines the complete scope. Newer entries come first.

## Revision history

**The power key wakes the screen after sleep** (revision 116). The press that ended the phone's
sleep never reached Tarot, because the seat takes the input devices away around it, and since
revision 104 a panel that was dark stays dark. A second press was needed. Tarot now looks at the
power key itself between going to sleep and waking up. Other wake-ups still leave the screen dark.

**One switch for automatic sleep** (revision 115). The Power page had two, and the first did nothing
without the second. The owner turned on only the first and the phone stayed awake for 36 minutes.
**Sleep after the screen turns off** now turns on the system's policy too, with one password, and
shows on only when both are on. **Let the system sleep when idle** is gone.

**A fresh Jelly Star.** The port's corrections are now in its packages, and on December 25 the phone
was erased and installed anew from an image with them. It passes the acceptance test, the moving
cards test and the Android test with nothing placed by hand. The camera and the mobile network need
the phone's own factory files, a step the port's instructions had left out.

**Cards that follow the finger** (revisions 113 and 114, and the Jelly Star's kernel). Moving cards
was measured on the Jelly Star for the first time: 15 to 20% of the frames missed a refresh, where
the plan allows 1%. The phone switched off its processors while the graphics chip was still
working and then noticed late that it was done. A correction in the port's GPU power driver brings
this to 0.03%, and 95 of 100 touches are visible within 33 ms; see
[Jelly Star](JELLY_STAR.md#moving-cards). Tarot itself now moves settling cards with the panel
instead of a timer, waits for an app's unfinished picture without stopping, and lets an app draw
its next frame when a refresh comes a little early.

**A battery that is quiet** (revision 112). Small changes of the voltage no longer wake the shell.
On the Jelly Star at rest `tarot` now wakes once a second instead of 4 times, and uses 0.013% of
one core with the panel off. The performance check's limit of one wake a second is met, locked and unlocked.

**Releases that can be repeated, and faults that can be found.** Two builds of one commit give
the same packages apart from their signatures; this was checked for five packages of revision
107. In a container, an upgrade cut off at any of 14 moments left every program whole, and
removing Tarot brought the old login screen back. Settings of all eight versions load, and going
back to an older Tarot does not overwrite those of a newer one. Every helper starts again after a
crash, and when memory runs out apps end before the shell. `tarot-report` writes one file for
finding a fault, without numbers, names or messages. See [releases and reliability](RELEASE.md)
and [dependencies](DEPENDENCIES.md).

**A phone away from home rests more** (revision 111). Without a Wi-Fi connection the phone scans
all the time, and each round made the shell read every access point nearby. With the Wi-Fi page
closed, the bus now sends only what the status bar needs, and opening the page reads everything
again. On the unlocked Jelly Star at rest, `tarot` wakes 5 times a second instead of 18 and uses
0.08% of one core instead of 0.26%. What is left is the battery's reports while the cable is in.
Locked with the panel off it is 4 times a second instead of 16, and 0.05% instead of 0.15%.

**The session bus no longer holds the system's D-Bus back** (`tarot-session-bus` 1.16.2-r1). It
asked for exactly one version of `dbus`, which would have kept a phone from updating it. The new
package is on the Jelly Star, hands over process credentials, and the acceptance test passes on it.

**Use without growth on a phone.** 40 rounds on the Jelly Star, with 280 app starts, menus,
turning, locking, unlocking with the password and crashed helpers, left memory, open files,
threads and textures as they were; no answer of the shell took longer than 0.11 seconds.

**X11 programs** open as ordinary cards when the package `tarot-x11` is installed. Nothing
runs until the first one connects, and the server stops half a minute after the last one
closes. Titles, menus, dialogs, the clipboard and closing work as for other programs, at the
panel's own pixels. A crash of Xwayland closes only the X11 programs. Under the lock they get
no input and no clipboard, and are not shown. On the Jelly Star xterm is there after
0.6 seconds. See [X11 programs](X11_APPS.md).

**Flatpak and other sandboxed apps** can ask for files, screenshots, permissions,
notifications, another app to open a link, and a lit screen, through
[xdg-desktop-portal](PORTALS.md) and the package `tarot-portal`. The shell draws each question
and names the app; files are chosen in a dialog made for touch. Power and volume down
together save a screenshot. No picture is taken while the phone is locked or a password field
that Tarot recognizes is in use. Screen sharing is left out; the page says what it would take.

**Accessibility.** The shell, the lock screen, the keyboard and Tarot's apps describe
themselves to screen readers over AT-SPI, and a press or a slider change goes through the same
commands as a touch. Nothing is described until an assistive program runs. A locked session
says only that it is locked, and a password field only how many characters it holds. Orca read
the shell and the calculator in a container; a phone with speech is still to be tried. See
[accessibility](ACCESSIBILITY.md).

**Just Type finds people** in the address book, with buttons to call and write, and text in
conversations. What was typed can start a message or a contact; nothing dials by itself.

**Starting, failing and locking look finished.** An app that is starting has a card; if it
fails, the card says why and offers another try. The lock screen follows the design packet:
clock, date, the number of notifications but not whose, a puck to drag up, and a number pad
for those who want one. Tarot shows its own picture while the lock screen starts. XPM icons
work, and icons and the Launcher follow what is installed and removed without polling.

**Menus of Qt and KDE apps** are in the application menu (revision 111), under the same rule as
GTK's: the menu must come from the window's own process. On the Jelly Star KDE's calculator has
no menu bar in its window any more, and its modes are chosen in Tarot's menu.

**Four themes and three text sizes** ([themes](THEMES.md)): Nocturne, Gold, Heritage and
Vellum, chosen under Appearance in the device menu. The shell, keyboard, locker, Tarot's apps
and apps that use the portal change at once. Tests measure the contrast of all text in every
theme and look for cut or overlapping text on seven panel sizes.

**What a phone really has.** A [profile](DEVICES.md) says what was seen working on that model,
and the session looks for the programmable key, flashlight and lights at every start: what is
missing is named instead of offered. Made-up profiles for the Fx0, the Pre3 and an odd panel
pass the nested layout checks. ARMv7 has never been compiled.

**Apps work together, and a lost key is found.** Things can be
[dragged](DRAG_AND_DROP.md) within a window and to another card, by touch or pointer. Apps can
ask to be told when the phone is idle, come forward only with a token from a recent touch, own
each other's dialogs, share the primary selection, and leave out their title bar. A window that
cannot be as small as a card is scaled to fit. The key press that Firefox sometimes lost was
Tarot's fault: its keyboard took a repeated activation of the same field for a new one. On a
computer, 9 of 160 keys were lost before the correction and none of 120 after it.

**Less work at rest.** Measured for ten minutes on the locked Jelly Star with its panel off,
revision 108 against 107: `tarot` uses 0.15% of one core instead of 0.25% and wakes 16 times a
second instead of 30, `tarot-apps` 0.015% instead of 0.09%, `tarot-lock` 0.002% instead of
0.07%. The bus now filters the modem's signals, and version 1.7.0 of the crate `blocking`, whose
idle threads wake twice a second for ever, is avoided. Signals that woke the power and Wi-Fi
threads for nothing are gone since.

**Calls and radios** (revisions 107 and 108). The screen is black and takes no touches
while the phone is at an ear, and only then; its first version gave up on the sensor
after 2 seconds, and the Jelly Star's needs 3 to 6, which also explains why rotation
there sometimes did not work. Airplane mode is in the device menu. Phone asks for a
SIM's PIN or PUK and no longer polls the modem: with the port's modem service that was
most of Tarot's work at rest. A message is written down before it is sent and can be sent
again. Contacts keeps every line of a card it does not understand, and an import no
longer doubles people. Alarms survive the clock being set, which the Jelly Star does
from 2010 at each start.

**Checks for every change**, a list of all [licences](LICENCES.md) that stops at one
nobody has read, and an SDK for phone packages made from Alpine's signed packages, with no
phone attached.

**The Capsule II remote gets a Bluetooth button** (revision 106). The projector's
light engine reads the remote itself, and NEC command 0x8B, missing from the stock
firmware's tables, switches it to its own Bluetooth speaker; pressed again, the projector
starts up again. Twice is also the way back from its HDMI input.

**The Remote knows the Anker Nebula Capsule II** (revision 105). Devices missing from
Flipper-IRDB now come from Tarot's own folder, in the same format, and the list is
rebuilt from the same IRDB revision plus that folder. The first addition is the Nebula
Capsule II projector (NEC, address 0x08), read from its stock firmware's remote tables.
Home now repeats while held, like the arrows: the projector's bootloader only enters USB
burning mode if it sees Home during the half second it looks, at power-on.

**The Jelly Star sleeps by itself** (revisions 102 to 104). With automatic sleep on,
a panel that is already dark over the lock now stays dark through system sleep and
resume, and through the session's return that elogind makes around each sleep: the
frame shown before it went off proves the lock, and unlock still waits for a fresh
protected frame on the next wake. Before, every wake the user had not asked for (the
modem, an alarm) lit the screen. A resume that keeps the panel dark no longer counts as
sleep being unavailable. On the phone, idle sleep also needed the port's elogind to
stop counting the user service manager's background session (patched there, as
systemd-logind does since v256), the call poller to stop asking the modem every 0.7 s,
and the sensor hub to hold its log while the phone sleeps. Unplugged with the screen
off for ten minutes: 82-89 % of the time suspended, the screen dark throughout.

**More of Tarot's own apps, and the phone's keys and lights** (revision 99). A
Calculator; Alarms with a pomodoro timer, rung by the phone service and woken for by
a new sleep hook that sets the real-time clock; Fingerprints, through fprintd's
interface; and AM next to FM in Radio where a tuner has it. A Buttons & lights page in
the device menu gives a phone's programmable key an action for a press, a double press
and a hold, and sets when its lights show; device profiles say which a phone has. On
the Jelly Star the red key works the flashlight even while locked. A double chop for
the flashlight is wanted only if the motion sensor itself can recognise it with the
phone asleep, which the Jelly Star's sensor hub cannot ([why](DOUBLE_CHOP.md#unihertz-jelly-star)).

**Tarot's own apps** (revision 99): Phone, Messages, Contacts, Camera, Music,
Podcasts, Radio, a universal infrared Remote and NFC Tags, all in one Rust program,
`tarot-apps`. A phone service runs from login, rings for calls and keeps the call
list and the messages. The lock screen answers, declines and ends calls without an
unlock. Messages holds texts and chats together: chat accounts work through
libpurple, in a separate GPL helper, `tarot-purple`. On the Jelly Star, music,
podcasts, the camera, the FM radio, infrared, NFC and a chat account work from
Tarot. Calls and texts pass against a stand-in modem. On the phone, a fix in the
port got the modem onto the network: a VoLTE call goes out, and texts reach the
network, which refuses them for the test SIM. Firefox is installed there too.
[What each app does and what has been checked](APPS.md).

**Typing with real fingers** (revision 98). The first use of the Jelly Star's own touchscreen showed faults that simulated touches had missed. A key was dropped when the finger drifted by 6 units, 0.7 mm on that panel, or rested for 0.8 seconds; only letters in ordinary text fields were exempt, not passwords, terminals, Space or Enter. A second finger that landed before the first had lifted cancelled both. Keys are now typed wherever the finger lifts near them, and overlapping thumbs type in order, on the lock screen too. Words can also be swiped in terminals. [Details](GESTURE_TYPING.md#taps).

**Tarot runs on a second phone.** Revisions 88 to 92 bring it to the [Unihertz Jelly Star](JELLY_STAR.md), a 3-inch phone with a 480×854 panel. The same package serves both phones: a small [device profile](PACKAGING.md#device-profiles) sets the display scale, which can now be fractional, and the sound server. On the handset Tarot boots to its lock screen, unlocks by touch, finds every standard service, opens apps, rotates and turns its panel off and on with the power key. It also sleeps on battery and wakes up locked; until revision 92 the first sleep crashed the phone, because Tarot cleared a display that nothing had set up. The PinePhone Pro's behavior is unchanged in the nested checks; it has not run these revisions yet.

**Gesture typing.** Swipe through a word's letters in any ordinary text field or in Just type, and pick another word from the row above the keys. [Details](GESTURE_TYPING.md).

**Fuzzing and sanitizers.** Eight fuzz targets cover what other programs, files and fingers can feed Tarot, and the whole test suite runs under AddressSanitizer and LeakSanitizer. [Testing](TESTING.md).

**Android apps run on the Jelly Star**, through Valve's Lepton instead of Waydroid (revisions 93 to 96). Opening an `.apk` file installs the app, and it starts from the launcher into an ordinary card with Tarot's keyboard, scale and Back. Each app has its own rootless container, which ends with its card, so Android costs nothing while no app is open. A window appears after about 1.6 seconds and the app is usable after about 7. The phone test covers typing, saved files, sound, wake locks, Back, rotation and a new Android image. The PinePhone Pro stays on Waydroid for now. [How it works and what is left](LEPTON.md).

**A user's first installed app shows up in the launcher at once** (revision 97). Only folders that existed at login were watched, and a new account has none of its own yet. Found by installing the Jelly Star from scratch.

**Swiped words are spaced from any text before them**, not only from other swiped words: a word swiped after tapped letters used to join them.

**Keep Android ready** is implemented, at the owner's request: a new switch under **Android apps** in the device menu, off by default and offered only where Waydroid is set up. When it is on, Android starts in the background as soon as you log in, with no card or notification, so Android apps open without waiting about 24 s for Android to boot; it costs about 1.4 GB of memory. Switching it off stops Android unless an Android app is still open. It has not been checked on the phone yet. [Details](WAYDROID.md#keep-android-ready).

Android apps working in the background now keep the phone awake: when an Android app holds a wakelock (a download, a sync), Waydroid tells the phone, which holds a sleep block named "Waydroid" until the app is done. This needed patches inside Android and a patched build of the phone's `waydroid` package; both are installed on the phone. [Details](WAYDROID_PATCHES.md#6-fixed-app-wakelocks-hold-off-sleep-november-2-2026).

The phone now runs Tarot's own Waydroid image, installed as a package at the owner's request, and it passed its check there: Android apps open fullscreen in their cards and type with Tarot's trusted keyboard. Measured on the same image: an Android app holding a wakelock does not keep the phone awake, because Waydroid passes no wakelock to the host. Fixing that needs a change to Waydroid's host tool. [Details](WAYDROID_PATCHES.md#6-measured-android-wakelocks-do-not-reach-the-host-w10).

Android apps work side by side: a second Android app no longer takes the first one's card, Tarot's keyboard follows when switching between them, and number and password fields work with Tarot's numeric pad and private-entry letters. Tarot's notification band no longer restarts Android apps when it comes and goes; apps move their content above it instead. Verified on the phone with Tarot's Waydroid image (packaged, not installed). [Details](WAYDROID_PATCHES.md#two-android-apps-at-once-november-2-2026).

Android apps now type with Tarot's own trusted keyboard. Tapping a text field in an Android app opens Tarot's keyboard for that card; the app makes room above it without restarting, and Android's own keyboard is never shown. On the phone, "fdroid" typed by touch reached F-Droid's search, and Backspace, Enter and hiding the keyboard all worked. This needs Tarot's Waydroid image, which is packaged but not installed yet. [Details](WAYDROID_PATCHES.md#w4-revised-on-the-phone-passed-november-2-2026).

Waydroid's image with Tarot's patches is now packaged (`tarot-waydroid-images`, signed like Tarot), with its settings on by default. On the phone, Android apps opened fullscreen without a title bar from their very first launch. It is not installed yet. The keyboard plan changes at the owner's request: Android apps will always use Tarot's trusted keyboard, never Android's own. [Plan](WAYDROID_PATCHES.md#w4-revised-tarots-trusted-keyboard-is-the-only-keyboard).

Android's keyboard now opens inside the app's own card instead of as a separate "InputMethod" card covering the app, with a third patch to Waydroid's image. On the phone, F-Droid's search field stayed visible above the keyboard. Rotating the phone also resizes fullscreen Android apps with their card, with no patch needed. [Details](WAYDROID_PATCHES.md#w4-androids-keyboard-inside-the-apps-card-4a-passed-november-2-2026).

Android apps without Android's title bar: two small patches to Waydroid's Android image make apps open fullscreen in their card, with no title bar repeating Tarot's own controls. Each patch is turned on by an Android setting. On the phone, F-Droid relaunched from Tarot came back fullscreen without the title bar, and the official image, Android's data and the normal session were restored afterwards. The images are not shipped yet. [Details](WAYDROID_PATCHES.md#w2-first-findings-november-2-2026).

Android images built from source: Waydroid's LineageOS 20 image now builds on the development host. On the phone, the unmodified build replaced the official one for a test run. Android kept its data, F-Droid opened as one card, and the official image, Android's data and the normal session were all restored afterwards. This is the base for patching Waydroid's launch size, title bar and keyboard. [Details](WAYDROID_PATCHES.md#w1-build-notes-november-12-2026).

While Android plays sound, Tarot keeps the phone awake: a sleep request during playback is refused, and once playback stops the phone sleeps and wakes normally with Android still open. Verified on the phone with VLC. [Details](WAYDROID.md).

Measured on battery: with the screen off, a running Android adds only about 5% to the phone's draw. The phone itself draws about half an amp while awake, so automatic sleep, not Android, decides battery life. [Measurements](WAYDROID.md#battery-cost).

Revision 85 refreshes the launcher's app list as soon as apps are installed or removed, including the Android apps Waydroid adds, instead of at the next login. On the phone it also re-confirmed, on the restyled pages, that changing what the phone starts into asks for the administrator password, works with the right one, and changes nothing when canceled. [Details](DESIGN_APPLICATION.md#design-audit-october-31).

Android apps survive the phone sleeping: with F-Droid open, the phone locked, really suspended for about ten seconds and then for two minutes, woke and unlocked, and F-Droid was still there and drawing, with Android's session intact. [Details](WAYDROID.md#lock-and-suspend-with-android-running).

Revision 84 adds Back: swipe right-to-left along the gesture strip. It closes an open menu step or the notification list, and in Android apps it does what Android's Back does; on the phone it took F-Droid back from its search to its main screen. Other apps keep their own Back buttons. [Details](WAYDROID.md#back).

Revision 83 makes swiping notifications aside reliable on the phone itself: a swipe that arrived all at once, or during a frame egui redraws twice, was being missed. A phone check confirmed the device menu, keyboard, swipe dismissal of a real notification and its banner, swipe unlocking and the clock. [Details](DESIGN_APPLICATION.md#design-audit-october-31).

Revision 76 follows the design packet on the last open points: notifications and banners are dismissed by swiping them sideways instead of an "×", the keyboard shows Shift and Backspace symbols with "?123", device-menu values sit on the right, the clock drops the hour's leading zero, and apps without artwork get the same placeholder icon everywhere. [Details](DESIGN_APPLICATION.md#design-audit-october-31).

Revision 75 lets you type into Android apps with Tarot's keyboard: open it with the Keyboard button and it sends key presses to the app. Getting there showed that Waydroid resizes Android's whole display when Tarot makes room for a keyboard, which restarts the app, so the keyboard now lies over Android apps instead of shrinking them. "fdroid" typed by touch appeared in F-Droid's search on the phone. [Details](WAYDROID.md#text-input).

On October 31, at the owner's request: cards no longer carry close and arrange buttons (close by flicking up; Open, Arrange and Close are in the System Menu), so card view shows them about 11% larger. The dock's fifth position can hold an app instead of Apps. Swiping up on the lock screen now opens password entry; before, only a tap worked, because the swipe was measured on a frame where egui always reports zero movement. A design audit against the packet restyled buttons, switches, glyphs, the status bar, notification rows, media controls, banners, the keyboard and the Just type field. Revision 73 packages these; on revision 75 the phone opened password entry by swipe at startup and after a real suspend. [Audit and open decisions](DESIGN_APPLICATION.md#design-audit-october-31).

Revision 71 stops Tarot's Wi-Fi adapter from rereading NetworkManager's whole inventory, and its permissions, every couple of seconds. Each reread made NetworkManager run about 17 Polkit checks, around 1% of a core all the time, even with the screen off. Rereads are now coalesced to every 10 s while the Wi-Fi page is closed, and permissions are cached until NetworkManager says they changed. On the phone, Polkit checks went from 68 per 10 s to none, and dbus-daemon and NetworkManager load fell by about two thirds. [Measurements](recordings/network-idle/README.md).

Revision 70 fixes Android apps being sized wrongly: Tarot reserved on-screen keyboard space for every card, so a window opening while another card's keyboard was up got a shrunken first size, and Waydroid fixes Android's whole display from that first size. Keyboard space is now reserved only for the card that owns the keyboard. Revision 69 added the diagnostic record of each window's acknowledged sizes that found it. On the phone, F-Droid's card and Waydroid's boot window got only the full card size. [Findings](WAYDROID.md).

Revision 67 adds **Let the system sleep when idle** to the Power page, so automatic sleep no longer needs a separate package. Turning it on asks for administrator authentication and takes effect after a restart, which the page says; turning it off applies at once. The owner tried on, cancel and off by touch, and a reboot confirmed elogind picks it up. With the policy on, the phone also sleeps at the login screen about half a minute after it's left there. Revision 68 rereads the setting whenever the Power page opens, and an automated on/cancel/off run by touch passed on it. A ModemManager "stopped" report turned out to be a distribution D-Bus activation race. [Evidence](recordings/sleep-policy/README.md).

Waydroid platform audit (M6A steps 1–2 started early): the distribution's Waydroid 1.6.2 runs LineageOS 20 (Android 13, VANILLA, no Google apps) on the phone with hardware OpenGL ES 3.1 on Panfrost, boots in about 24 s and uses about 1.4 GB of memory with one app open. Networking needed the separately shipped nftables rules enabled, and a firewall reload requires a container restart. In multi-window mode, F-Droid launched from Tarot's own catalog becomes one card titled "F-Droid" (after a temporary "Waydroid" card while Android boots), and closing the card ends the Android task; three native diagnostic runs restored the normal session exactly. Apps don't yet fill their card: Android keeps them as small freeform windows, which needs an upstream Waydroid change. [Findings](WAYDROID.md).

Revision 66 reworks Sound page choices into **Play sound on** and **Record from** radio lists, with device modes as radio buttons too, so choosing a device never rearranges the page. It also fixes the headset's HFP mode showing as unavailable. The login screen's own services, including a PulseAudio that claimed the headset's hands-free link and microphone, kept running as the greeter user after login. An elogind drop-in now ends them when the greeter's session closes. On the phone, the owner switched outputs and A2DP/HFP from the Sound page after a reboot through Phrog, and next/previous were checked on a playlist. [Evidence](recordings/bluetooth-headset/README.md#sound-page-revision-66).

Revision 65 routes media keys to players. A Bluetooth headset's play and pause buttons, and any play/pause, next or previous key, control the player shown in the dashboard, also while locked, without waking the display. On the phone, the owner's JLab Studio paused and resumed GNOME Audio Player, unlocked and locked with the screen off, read back over MPRIS. The same headset also passes A2DP stereo and HFP wideband voice in both directions by ear, after re-pairing, because it had forgotten the phone's key. [Evidence and limits](recordings/bluetooth-headset/README.md).

Bluetooth pairing by touch passes (revision 64): with the phone near the host's test peer, Tarot discovers it, shows the numeric-comparison code (the peer received the same code), pairs, trusts, connects, disconnects and forgets, each step read back from BlueZ. Normal state was restored exactly, and an independent audit passed. The earlier `Page Timeout` was mostly distance. A separate, now unreproducible state in which Wi-Fi coexistence blocked incoming discovery and pages was cleared by reloading `brcmfmac`. Patch firmware, the 32 kHz clock, UART flow control and power saving were ruled out, and no platform change was needed. New host and phone tools check incoming reachability. Headset audio remains open. [Investigation and evidence](recordings/bluetooth-peer/README.md).

Bluetooth peer testing (on revision 64): with an owner-provided USB Bluetooth adapter on the host as a test peer, Tarot finds and selects it by touch. Pairing fails with `Page Timeout`, which BlueZ reproduces on the phone without Tarot, and the phone also doesn't answer inquiries, so this is a phone controller/firmware problem. Host and phone were restored exactly. [Investigation](recordings/bluetooth-peer/README.md).

Revision 64 follow-up: GNOME Audio Player (Decibels) appears in Tarot's media controls, and pausing it by touch corks its real audio stream. The test played generated silence through an owned null sink, so nothing was audible. [Evidence](recordings/media/README.md#a-real-player-gnome-audio-player).

Revision 64 adds media controls. Any app that exports the standard MPRIS interface appears in the notification dashboard with Previous, Play/Pause and Next. A host matrix covers discovery, text cleaning, stale and unsupported controls, signal floods, hung players and owner replacement. On the phone, Play and Pause work by touch. [Evidence](recordings/media/README.md).

Revision 63 makes direct boot safe to uninstall. greetd 0.10.3 refuses to start when its PAM service is missing, so the boot-destination helper now writes that service itself instead of the package shipping it. On the phone, Tarot was removed with direct boot still selected and the phone still booted to Phrog; reinstalling and choosing the login screen restored the original configuration exactly. [Evidence](recordings/boot-destination/README.md#package-removal-safety-revision-63).

Revision 62 adds the **At startup** choice: the login screen, or a direct, locked Tarot session through greetd's initial session. It was verified by reboot, by finger through Tarot's Polkit agent, and for keyring behavior. [Evidence](recordings/boot-destination/README.md).

Implementation is underway. The workspace contains a Smithay compositor with shared egui/GLES rendering, a platform-independent window/gesture model, a nested desktop backend, and an experimental direct DRM/libseat/libinput backend. The optimized AArch64 build runs on the phone's Panfrost GPU with a real GTK client. Basic touchscreen navigation and VT release/reacquisition have been exercised on hardware.

M0 remains in progress. The phone has been upgraded through supported releases to 26.06; build reproduction, recovery, and the remaining hardware baseline are being recorded. Most planned phone-shell features are still outstanding. See [implementation status](IMPLEMENTATION_STATUS.md) for evidence and limitations.

Tarot is now the default login session on the development phone, with the normal installed entry running and diagnostics disabled. The retained revision 8 → 5 → 8 package round trip passes real PAM, native app/audio and cleanup checks on both revisions.

Revision 62 adds an **At startup** choice on the Power page: show the login screen, or start Tarot directly, still locked behind your password. Changing it asks for administrator authentication. On the phone, direct boot starts Tarot as a proper Wayland session without the greeter, logging out returns to Phrog, and switching back restores the original configuration exactly. [Evidence and limits](recordings/boot-destination/README.md).

Revision 61 achieves the first real automatic sleep. With the opt-in `tarot-automatic-sleep` package (`IdleAction=suspend`, active after a reboot), the session manager suspends the phone once Tarot reports a protected idle session. Tarot resumes protected, and the password restores the same session. Automatic sleep stays off by default and was tested on external power only. [Evidence and limits](recordings/automatic-sleep/README.md).

Revision 60 fixes system sleep on the phone when it is charging with no USB host attached. In that state the USB controller's gadget made every suspend fail with `-11`. A packaged Rust elogind sleep hook now unbinds only detached gadgets and restores them afterward. Ten real RTC-woken deep-sleep cycles succeed in normal Tarot60. [Evidence and limits](recordings/usb-sleep/README.md).

Revision 59 adds persistent **Automatic sleep** Power settings: off by default, a delay after the protected screen turns off, and optional external power. They gate the idle publisher. Native disabled, 10-second delay, battery-only and external-power cases pass, with the saved settings verified across logins. [Evidence and limits](recordings/sleep-settings/README.md).

Revision 58 adds [authenticated-session idle reporting](SESSION_IDLE.md) behind explicit diagnostic flags; the normal launcher keeps it disabled. In real greetd/PAM sessions with manager action `ignore`, the session's login1 idle hint follows protected panel-off. It holds with active audio and across locker replacement, clears on wake and PAM, and is cleared before session teardown. The battery-only default stays false on USB power. At that checkpoint the phone defaulted to normal Tarot58. Automatic system sleep, Power controls and the current USB kernel sleep failure remain separate gates. [Evidence and limits](recordings/session-idle-native/README.md).

Revision 57 adds [audio sleep coordination](AUDIO_INHIBITION.md): observed uncorked playback or recording holds one ordinary-user sleep-block descriptor while lock and screen off still work. Both compilers pass 275 workspace tests and the final private audio, feedback and recovery checks. Native descriptor ownership, combined streams, driver-confirmed panel off/wake, actual PAM and exact restoration pass. At that checkpoint the phone defaults to normal Tarot57 with diagnostics off. Kernel enforcement without other inhibitors, acoustic quality, broader call/media policy and physical Bluetooth remain open. [Evidence and limits](recordings/audio-inhibit/README.md).

Revision 56 adds [audio device modes](AUDIO_MODES.md) and prevents menu explanation text from selecting during touch scrolling. At that checkpoint both compilers pass 273 workspace tests and private audio/feedback matrices; native Speaker/Earpiece/Off recovery, server timeout/replacement, saved mode across fresh login, lock/PAM and exact restoration pass. [Evidence and limits](recordings/audio-modes/README.md).

Revision 55 adds [recording-input and route controls](AUDIO_INPUTS.md): input level/mute, default input and the routes reported by the sound server. Sound-page updates preserve scroll position while retiring stale held controls. At that checkpoint both compilers pass 267 workspace tests and private audio/feedback matrices; native controls, default-input round trip, lock/PAM and exact restoration pass. [Evidence and limits](recordings/audio-input/README.md).

Revision 54 adds [feedback profiles and notification feedback](FEEDBACK.md), including a persistent switch and a one-shot vibration test. Both compilers pass 261 workspace tests and the private rendered lifecycle/recovery matrix. Native profile controls, Silent suppression, successful vibrator-driver requests, daemon recovery, lock/PAM and exact restoration pass. That checkpoint verified normal Tarot54 with diagnostics off. Felt vibration and acoustic quality remain unverified; physical Bluetooth testing stays deferred. [Evidence and limits](recordings/feedback/README.md).

Revision 53 adds [Wi-Fi authentication integration](WIFI_AUTHORIZATION.md): live inventory during prompts, settings return and stale-operation rejection across service/broker replacement. Both supported Rust toolchains pass all 256 workspace tests and the isolated rendered integration. Native authenticated scanning, rejection/cancel/lock and independent normal-session restoration pass. That checkpoint verified normal Tarot53 with diagnostics off. [Evidence and limits](recordings/network-authorization/README.md).

Revision 52 adds a [session-bound Polkit agent and trusted authentication dialog](POLKIT.md). Current/minimum Rust each pass 251 tests, private rendered/credential regressions pass, and the phone passes real authority grant/rejection/cancel/lock/helper-failure cases. The temporary test policy is removed; an independent audit verifies normal default Tarot with diagnostics off. [Exact evidence and remaining gates](recordings/polkit/README.md).

Revision 51 adds [Bluetooth settings and a BlueZ pairing agent](BLUETOOTH.md): discovery, PIN/passkey/confirmation prompts, explicit trust, connection controls and confirmed Forget. Current/minimum Rust each pass 241 tests and isolated rendered/protocol checks; native radio/discovery/visibility/PAM and independent normal-session audits pass. The phone defaults to normal Tarot with diagnostics off. Physical peripheral pairing and audio profiles remain unverified. [Evidence and remaining gates](recordings/bluetooth/README.md).

Revision 50 clears stale pending text-input state across consecutive enables. Current/minimum protocol and workspace checks pass, followed by native keyboard layout/input/PAM acceptance and independently verified normal Tarot with diagnostics off. The retained Firefox activation race remains open. [Current scope and evidence](recordings/text-enable-reset/README.md).

Revision 49 fixes unrelated large broadcasts retiring native app menus by narrowing subscriptions at the broker. Host and phone broadcast/claim/menu/PAM checks pass. [Earlier scope and evidence](recordings/menu-signals/README.md).

Revision 48 bounds native-menu connection setup and cancellation, rejects oversized frames before allocation and marks received descriptors close-on-exec. Eleven host fault/recovery cases pass, followed by native kernel tests and a combined protocol/toolkit/menu/claim/PAM login. [Earlier scope and evidence](recordings/menu-setup/README.md).

Revision 47 fixes a reproduced stale shell tooltip over native app content. Final host pointer/lifecycle checks pass at both scales, and a combined native login passes seven protocol cases, real GTK/Qt dialogs/text/fullscreen, GTK/Rust-egui menus and actual PAM before restoring normal Tarot. All 237 current/minimum-Rust workspace tests pass. [Package evidence and limits](recordings/menu-compat/README.md). The unchanged package also passes native foreign-claim/release/reconnect/held-input/PAM checks; host cases cover exact-name reuse across private bus replacement. [Mapped claim lifecycle evidence](recordings/menu-claims/README.md). The full development plan remains unfinished.

The earlier revision 46 delivered validated GTK/GIO app commands and a cooperating [Rust/egui export example](RUST_APP_MENUS.md). Current/minimum Rust each pass 237 workspace tests; rendered host checks cover typed actions, live state, stale held choices and in-window fallback controls. Scoped native GTK/egui touch, rotation, PAM and cooperative close checks pass, with independent normal-session/restoration audits. The two earlier QA failures and their recoveries remain recorded. GTK capability flags remain zero. [Current evidence and limits](recordings/menu-egui/README.md).

The earlier revision-42 development package fixes repeated touch scrolling, dense result-grid drag ownership, wheel direction and completed-touch gesture handling. All 222 workspace tests pass on current/minimum Rust, plus strict host/ARM checks and thirteen host reports. All fourteen scoped native shell components, Launcher pages and saved restart pass; independent audits verify exact restoration, normal default Tarot and Panfrost. The owner confirms landscape result scrolling and Sound selection with a finger. [Revision-42 evidence and limits](recordings/r42/README.md) · [Menu contract](MENUS.md). Prior failures and a rejected pre-installation candidate remain recorded. The separate [menu-export experiment](../experiments/menu-export/README.md) adds no shell capability by itself. Complete export compatibility, physical calibration, retained browser failures and current-binary endurance remain open; revision 32 is the last accepted complete scoped native checkpoint including the browser. The complete development-plan goal remains unfinished.

Revision 26 introduced [native Firefox acceptance and standard surface viewports](BROWSER_COMPATIBILITY.md), including corrected rendering/input, text/password entry, history, popup windows and fullscreen Unicode entry above the keyboard. It retains native transient families, popup overflow and [explicit maximize/fullscreen negotiation](WINDOW_STATES.md). [Fullscreen text fields](FULLSCREEN_TEXT_INPUT.md) now remain above the trusted keyboard: real GTK/Qt bottom fields resize, accept exact text and survive keyboard hide/reopen, overview and actual PAM unlock. All six native protocol cases (47 input requests) and existing shell regressions pass, with saved restart and independent cleanup. Revision 23 also [blocks virtual keyboard input during protection](VIRTUAL_KEYBOARD_PROTECTION.md), closing a reproduced path from the trusted helper to the locker. [Historical revision-26 evidence and identities](recordings/r26/README.md) retain the exact scope. Broader IME/application coverage and the remaining plan gates stay open.

Revision 14 adds the live local Calendar icon date and retained KMS power-off evidence, with native touch/PAM, favorite persistence, protected rotation and power/volume checks. Visual conformance remains open; isolated captures include pixel checks for status visibility. The phone remains in normal Tarot with diagnostics disabled.

Revision 9 introduced [hardware power and volume buttons](BUILDING.md#hardware-buttons), with native protected panel off/wake and real PAM-worker cancellation tests. The owner confirms the physical buttons and volume indicator work. Revision 8's longer login/suspend results remain scoped to that earlier package.

Real foot/ash [terminal and clipboard acceptance](TERMINAL_CLIPBOARD.md) now covers native touch typing, Backspace/Enter, exact UTF-8 output and Unicode/newline exchange with GTK through real PAM restoration. Revision 25 adds [touch terminal controls](TERMINAL_CONTROLS.md): one-shot Ctrl/Alt, navigation, Escape/Tab and Paste, with actual shell editing, foreground interruption, exact PTY bytes, helper recovery and fullscreen/PAM checks. A reproduced stuck-Control helper-death bug is corrected before installation. Broader bindings, layouts and clipboard coverage remain open.

The additional [Fx0 Gold packet](FX0_GOLD_REFERENCE.md) is reference material for a deferred optional theme and device-support phase after the existing plan.

## Feature notes

On Linux with Rust, a C linker, libxkbcommon development files, and Wayland/EGL/GLES runtimes for the native keyboard:

```sh
cargo test --workspace
cargo run --bin tarot
cargo run --bin tarot -- -- gtk3-demo
```

F1 opens card overview; F2 opens the installed-app launcher. The bottom strip also provides overview access. Client arguments follow `--`. The launcher now discovers desktop entries, searches their metadata and launches them with structured arguments. GTK3, GTK4, Qt/Kalk and foot have rendered together on the phone; the [compatibility record](APPLICATION_COMPATIBILITY.md) distinguishes proven behavior from pending checks.

The interaction prototype now follows a strip drag into overview, browses cards horizontally and requests close with an upward card flick. Canceled drags settle back without opening the card; launcher scrolling stays within the launcher. Motion uses elapsed time, with `--reduced-motion` available. A real phone input replay covers these paths; faithful visual styling and the remaining shell features are still in development. See the [reference board](REFERENCE_BOARD.md).

In overview, hold a card to arrange it, drag onto another card to stack it, or use the separate-card rail to reorder/unstack it. Edge holds page through the deck. Each member remains its own native window; its menu also supplies move/stack/separate actions. These interactions have a [phone replay](BUILDING.md#native-stack-interaction-replay), including cancellation and closing one member while retaining its sibling.

A separate Rust/egui [native keyboard](BUILDING.md#native-egui-keyboard) now types into real GTK4 fields on the phone through the native text bridge. The same key view supports touch search in the launcher and masked Wi-Fi password entry. Letter and two symbol pages cover all 95 printable ASCII characters, with native touch replay coverage. Native typing uses Panfrost/GLES, reserves app space above the gesture strip and preserves app focus. The strip's Keyboard button reopens a hidden keyboard, and bounded process supervision recovers from a helper crash. These paths have real phone replay evidence; broader toolkit input, layouts and visual refinement remain in development.

An ordinary [egui application fixture](BUILDING.md#ordinary-egui-application-fixture) also runs as independent native cards, with phone tests for text/password entry, two windows, cooperative close and app-crash isolation. Its pinned egui host includes a direct-commit adapter. Multiwindow testing exposed and fixed hidden-window frame starvation; hidden clients now receive bounded callbacks while windows sharing a visible client remain responsive.

The development wrappers now enable a Rust [standard notification service](BUILDING.md#native-notifications) on their private session bus. Native notifications appear as bottom banners and remain in a touch dashboard. Revisions 43–44 add a [reserved notification well and source rail](NOTIFICATIONS.md), with exposed foreground interaction and a notification button/count in the gesture strip. Fifteen non-browser shell components now have passing current-package evidence across separate runs, with pages/restart and independent restoration audits. Browser compatibility and physical/visual acceptance remain open. Replacement, actions, expiry, do-not-disturb, preview hiding and input isolation have real phone replay evidence. Notification settings use a versioned TOML file with atomic saves. The service retries unavailable buses/names and retires old actions after a bus disconnect. History, authenticated lock privacy and notification styling remain in development.

The top-right status area now opens a [power and display menu](BUILDING.md#power-and-display-controls). With `--system-services`, battery/charging data comes from UPower and brightness changes go through the active local login session. Real phone taps changed brightness with driver readback, and the menu preserved native text focus on dismissal. Opt-in idle/panel paths and twenty consecutive actual RTC-woken kernel suspend cycles now have native evidence; broader wake/reliability coverage, power policy and a full Settings application remain in development.

The menu's [Audio page](BUILDING.md#audio-controls) now controls playback volume, mute and the default output for new playback through the existing sound server. Native phone taps passed independent server readback, temporary-output selection/removal, exact restoration and same-field typing. Private real-server tests cover hotplug, delayed replies, timeout, service replacement and pending shutdown. Hardware volume keys now have native readback and owner confirmation. Microphone, headset/profile routing, call audio and acoustic validation remain in development.

Its [Wi-Fi page](BUILDING.md#wi-fi-controls) now scans, connects saved or new visible open/personal networks, disconnects Wi-Fi and changes the Wi-Fi radio through NetworkManager. A masked form uses the shared private keyboard, with remembered or temporary profiles; a restricted secret agent answers missing-password requests for user-initiated connections. Native phone tests created a temporary connection, answered a real password request, restored the original network and kept USB available. A remembered personal profile also passed complete touch password entry, private on-disk credential verification and reconnection without entry in a new compositor session. NetworkManager was not restarted. Pending operations require observed service state before reporting completion. Hidden networks, enterprise setup, authorization prompts and broader Settings remain in development.

An opt-in [Rust/egui locker](BUILDING.md#authenticated-locker-experiment) now provides a clock/unlock view and private touch/physical password entry. An unprivileged bounded worker verifies the current account through Linux-PAM. Real phone tests cover wrong-password rejection, Cancel, authenticated touch unlock and trusted crash recovery. The compositor separately protects rendering, input, clipboard and captures. With a locker configured, startup is protected before the first compositor frame, the system menu supplies a reusable Lock action, and bounded automatic recovery replaces a failed locker. Native tests cover startup, crash recovery and a second touch lock/authentication cycle. A separate protected recovery view now retries an exhausted locker, with native touch/keyboard and PAM handoff evidence. Opt-in sleep coordination holds a real elogind inhibitor until protected KMS completion and requires a new protected frame and next-cycle inhibitor before unlock. Native evidence includes twenty consecutive actual RTC-woken kernel suspend cycles with fresh PAM and app/input restoration, in addition to signal-only tests. Opt-in idle locking, visible-surface inhibition and real panel off/wake have native input/PAM evidence. Broader wake/endurance coverage, authentication policy and release packaging remain in development; the authenticated installed session preview is described below.

The inspected NVIDIA desktop driver produces an empty framebuffer with the current integration. For the verified Mesa software path on this host:

```sh
TAROT_SOFTWARE_RENDERER=1 ../scripts/run-nested.sh -- gtk3-demo
```

A source-built [installed session preview](PACKAGING.md) now runs unprivileged through the actual Phrog picker and greetd/PAM/elogind alongside Phosh. Revision 5 passes ten normal login/exit cycles and twenty consecutive actual RTC deep-suspend cycles, with protected resume, fresh PAM, app/audio continuity and forced-crash cgroup/socket cleanup. Independent Phosh restoration and resource/policy checks pass; earlier incomplete attempts remain separate. Broader reliability and release packaging remain under development.

Shared output rotation and the SensorProxy adapter now have native four-orientation KMS/pixel/touch/keyboard evidence, plus real sensor directions and owner-confirmed upright behavior. Native panel-off tests observe accepted sensor release/reclaim and protected wake/authentication. Installed revision 8 also passes persistent rotation/idle settings, actual timeout dropdowns, saved panel-off timing, protected landscape restart and touch/PAM in all four orientations. Fresh ten-login and twenty-suspend runs plus independent Phosh recovery also pass on these exact binaries. Broader hardware keys/wake sources and sustained performance/power measurements remain open. See the [current plan](DEVELOPMENT_PLAN.md#m3-deliver-a-native-pinephone-pro-session) and [evidence](IMPLEMENTATION_STATUS.md#persistent-display-policy-checkpoint).

See [building and diagnostics](BUILDING.md) for cross-compilation, captures, and device access.
