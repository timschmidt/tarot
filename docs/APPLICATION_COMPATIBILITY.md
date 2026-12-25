# Native application compatibility

This is an execution record, not a promise that every application works. The initial phone baseline is 26.06, kernel 7.0.0 and Mesa 26.1.6. Native clients retain their own buffers; Tarot transforms their surface trees into cards.

| Application | Phone version/toolkit | Observed behavior | Remaining checks |
| --- | --- | --- | --- |
| GTK demo | GTK 3.24.52 | Renders in nested and direct sessions; owner verified touch selection, gesture-strip overview and card activation. A real uinput/libinput replay now follows its native surface into overview, browses it beside foot and closes it cooperatively | Popup grabs, clipboard, broader toolkit drag checks, sustained animation and text-input matrix |
| Calculator | 50.0, GTK 4.22.4 | Launched from a real desktop entry on host and phone, including typing `calc` on the shell keyboard and touching its filtered tile; DMA-BUF/Panfrost allocations verified. Its menu renders and receives a popup grab; touch replay verifies outside dismissal, reopening and overview dismissal, with captures inspected | Phone text entry, menu actions/dialogs and sustained client rendering need broader verification |
| Kalk | 26.04.2, Qt 6.11.1 | Installed, launched from its desktop entry, rendered correctly on direct DRM, and switched independently among four native cards | Touch/text input, menu/dialog behavior and detailed lifecycle checks pending; Kirigami logged a binding-loop warning |
| foot | 1.27.0, built with IME/graphemes | Revision-25 touch keyboard enters real ash commands/Unicode and supports one-shot Ctrl/Alt, navigation, Home/End, history, Tab/Escape and Paste. Actual Ctrl+C terminates a foreground child; raw PTY Alt/Escape bytes and completion match exactly. Managed helper replacement clears pending selections. GTK ↔ foot Unicode/newline clipboard exchange uses touch Paste. Fullscreen 360×396 reservation, hide/reopen, overview and PAM pass; a fresh same-package replay additionally requires actual keyboard pixels. Clients remain in the ordinary login cgroup and exit cooperatively | [Exact scope](TERMINAL_CONTROLS.md). Wider bindings/layouts, selection gestures, primary selection, formats/source lifetime and sustained compatibility remain open. The installed build enables text-input-v3; other optional protocol coverage remains incomplete |
| Ordinary Rust/egui application | `tarot-egui-probe`, eframe/egui 0.33.3, winit 0.30.13 | Real xdg-shell application renders with Panfrost; nested replay verifies independent cards/close. Phone replay verifies repeated Unicode commits, virtual Backspace, masked password entry with private keyboard presentation, text in two windows, overview/return, cooperative close and isolation after process kill. Uses the shared egui host adapter for bare commits | Unadapted egui 0.33 clients can drop later bare IME commits. Clipboard, accessibility, dialogs, resize/rotation and other egui releases remain unverified; the default font lacks the tested emoji glyph even though committed bytes are correct |
| GNOME Text Editor | 50.1, GTK 4.22.4, GtkSourceView 5.20; host 49.2/GTK 4.20.4/GtkSourceView 5.18 | Real unsaved document retains its card; native touch keyboard enters fixture text, Cancel refuses close, Save writes exact edited bytes and closes cooperatively; actual PAM login cgroup and original Calculator survive. Native actual-frame captures are retained | This is an in-window GTK dialog; arbitrary transient-toplevel parenting, file pickers, clipboard and broader editing remain unverified |
| Firefox ESR | 140.12.0-r0; mobile-config-firefox 5.4.1-r0 | Revision-26 real native touch replay passes rendering/input, text/Backspace, overview/PAM, password masking, navigation/history, popup input/close and fullscreen Unicode entry above the keyboard. Standard viewports correct the reproduced revision-25 scale/input mismatch. Isolated profile and loopback pages; sandbox and password manager retained | [Exact scope and captures](BROWSER_COMPATIBILITY.md). Revision-34 repeat 19 loses a character when a context reset occurs during a held keyboard touch; this remains open. Media, camera/microphone, permissions/portals, downloads, accessibility and broad site compatibility remain open |
| GTK3 / Qt6 separate-dialog fixtures | GTK 3.24.52; Qt/PySide 6.11.1 | Revision-23 native touch keyboard enters exact text; separate parented toplevel stays in one card; child popup owns the root card, selects a recognized long-menu item outside conservative dialog bounds and dismisses; retained modal content survives root close and overview; actual Cancel/Apply and final cooperative close; real Maximize/Fullscreen/Restore widgets pass. Fullscreen bottom entries negotiate 360×720 → 360×444 above the keyboard, retain exact `tarotxza` through hide/reopen, overview and actual PAM, then restore full size. Both run as UID 10000 in the real login cgroup | Diagnostic widgets do not certify all apps. Revision 19 corrects Qt's initial fullscreen sizing and verifies 280×240 at Cancel/Apply; broader fullscreen IME, wider window constraints and toolkit scenarios remain open. GTK/Qt select actual recognized items beyond the conservative bound; Qt's input-panel resize settles before capture/tap. GTK3 uses toolkit-side modality while Qt sends xdg-dialog modal hint |
| Native input probe | Tarot Rust diagnostic, wayland-client 0.31.15 | Real client logs verify scaled root/child drags, movement of a held child's origin, multitouch, cancellation, expansion and touchscreen replacement. Popup mode verifies nested focus/grabs, dismissal, fitted constraints and isolation of a late-grab client. Revision 26 adds parent-only positioning plus viewport crop/scale/input coverage on host and phone | Diagnostic coverage; popup repositioning, broader pointer integration and protocol/toolkit cases remain |
| GNOME Audio Player (Decibels) | decibels on Nura 26.06, GJS/GTK 4 | Exports MPRIS: Tarot's dashboard shows "Audio Player", the file title and its offered controls. A real touch on Pause in the dashboard corks its actual stream; playback went to an owned null sink with a generated silent file, so nothing was audible. The player disappears when the app exits | [Media controls](recordings/media/README.md). Play by touch, Next/Previous with a playlist, and real audible output remain to be tried. GJS logs a 64-bit position rounding warning |
| GTK4 Undo and Redo demo | gtk4.0-demo 4.22.4 | The diagnostic method verified preedit/commit and background isolation. The native touch keyboard now visibly types `qé🙂`, deletes the emoji and retains `qéw` after overview/return; the resized field stays above the keyboard | Rotation/resize variants, password/purpose behavior, candidate popups and more layouts remain |
| Native text probe | Tarot Rust diagnostic, wayland-client 0.31.15 | Nested and native replays pass Unicode composition, UTF-8 deletion, stale transactions, disable/enable, two-client focus isolation, explicit privileged-global bind denial and helper exit | A synthetic diagnostic, not an external egui app or a usable keyboard |
| Tarot keyboard | egui/egui_glow 0.33.3, glutin 0.32.3 | Separate Rust client renders with Panfrost on a real layer-shell surface. Native client logs verify letter/symbol input, Unicode deletion and Enter key press/release; real touch replay covers cancellation, geometry, navigation, same-field reopening and recovery after a held-key process crash. The ordinary egui fixture verifies virtual Backspace without surrounding text and password-purpose presentation. Shared key view also supports launcher search and touch launching. Terminal-purpose controls and actual helper-death modifier reset now pass native acceptance. A nested crash-loop check verifies bounded retries | Additional locales, numeric/PIN and broader private-field modes, clients without text-input-v3, wider terminal bindings/layouts, accessibility, rotation and manual retry after exhaustion remain |

## Installed-app launching

The new [transient family policy](TRANSIENT_WINDOWS.md) has nested GLES protocol acceptance: mapped-parent ownership, modal hints, nested focus, late attach/detach, orphan/remap semantics and actual scale-1/2 input/pixels in every orientation. Protected mapping uses a trusted protocol-lock probe. Revisions 19–20 add real device touch/PAM, configure/remap history, four-orientation overflow pixels/input and GTK3/Qt6 long-menu selection beyond conservative dialog bounds. Revision 21 adds real root maximize/fullscreen/restore widgets and protocol negotiation/protection. Revision 22 adds real fullscreen bottom-field reservation, keyboard hide/reopen, overview/return and PAM restoration. Broader IME, wider constraints and arbitrary toolkit applications remain open.

The catalog applies XDG directory priority before visibility filtering, so a hidden user entry suppresses the corresponding system entry. Nested IDs remain stable. It retains localized metadata and reports missing executables or unsupported launch requirements. The first phone scan found 29 entries; the inspected host found 442. Counts depend on the installed applications and desktop visibility rules.

The metadata decoder is pinned `freedesktop-desktop-entry` 0.8.4 with gettext disabled. Tarot parses Exec into argv separately, expands name/path/icon and literal-percent fields, removes absent file/URI arguments, rejects unsupported or ambiguous codes, and passes arguments directly to `std::process::Command`. Shell syntax is literal unless the desktop entry explicitly selects a shell executable. `Terminal=true` entries use a typed foot command wrapper when available. D-Bus-only activation and live catalog refresh remain incomplete. [Desktop Exec specification](https://xdg.pages.freedesktop.org/xdg-specs/desktop-entry/latest/exec-variables.html), [decoder package](https://docs.rs/crate/freedesktop-desktop-entry/0.8.4/source/Cargo.toml)

The launcher has a searchable, virtualized three-column grid with preliminary letter icons. It deduplicates an application's pending startup and reports spawn/early-exit errors or a twenty-second window timeout. A later window clears pending feedback. pidfd readiness reaps child processes; a wait worker is the fallback when pidfd registration fails. No permanent process-polling timer is needed.

Cards and application focus are now created on the first committed root buffer, rather than the creation of an xdg-toplevel role. The real protocol regression in `tests/wayland_lifecycle.rs` passed in a nested session and directly on the PinePhone Pro. It verifies that an unbuffered second window cannot steal focus, a close request retains the card until the app cooperates, null-buffer unmapping removes it, remapping preserves its ID, and both explicit destruction and abrupt client disconnect remove stale cards. The post-change phone run again rendered GTK3, GTK4, Qt and foot together. This does not yet cover transient/dialog parenting or popup grabs.

Later popup tests are independent of that lifecycle coverage. The phone's unprivileged Rust probe exercises nested keyboard focus and touch targets, active-parent serial reuse after five seconds, parent restoration after child destruction, reverse-order dismissal through shell navigation, invalid-serial denial, fitted edge constraints and an intentionally late grab. The last case disconnects the invalid client while retaining other cards and the compositor. Calculator's GTK4 menu also passes real touch open/dismiss/reopen/overview checks. Pointer grabs, popup repositioning, Qt menus and transient dialogs still require dedicated coverage.

The ordinary eframe test exposed a callback starvation failure: its immediate secondary viewport shares a render thread with the hidden primary, so withholding the primary's callback blocked EGL swap and prevented the visible window from processing touch release. Callback eligibility now includes all windows sharing a visible Wayland connection; unrelated hidden clients progress at a four-Hz limit when they request frames. The real lifecycle fixture verifies both classes on desktop and phone. These callbacks permit drawing; they do not certify presentation of hidden content or sustained power/performance behavior.

Manual stack replay now groups GTK3 and an egui window while retaining the second egui window as another card. Real touches select either exposed member, reorder within the stack, extract/reorder a standalone card and flick only GTK closed while preserving its egui sibling's window and stack identity. Timed hold, edge paging, second-contact cancellation and the menu alternative are exercised. Shell menus now render above native content on a separate transparent layer. Automatic parent-based grouping, arbitrary transient dialogs and preserving group metadata across unmap/remap or a session restart remain outside this proof.

Development wrappers use `dbus-run-session` to keep single-instance applications in Tarot's session. On the host, first Calculator launch waited roughly thirty seconds for portal activation; the private session encountered portal/keyring/mount/accessibility-service conflicts with the parent desktop. The window eventually rendered correctly. These are interoperability issues to resolve; do not claim portal or accessibility support from this test, or change the host's global services to hide the problem.

## Native notification compatibility

The installed `notify-send`/libnotify 0.8.8-r0 client and an independent Rust D-Bus fixture run against the standard `org.freedesktop.Notifications` interface in Tarot's isolated phone session. No Tarot application SDK is required. The fixture verifies replacement IDs, revision-safe actions, directed signals, close reasons, explicit expiry, transient/resident behavior, critical retention, field/capacity limits and sender isolation. The real touch replay verifies banner/dashboard actions and settings, an arrival during card hold, typing with a banner above the native keyboard, and restoration of the same field after modal dismissal. A short-lived sender's entry stays visible with unavailable actions.

Advertised capabilities are `actions`, `body` and `persistence` (live retention until acknowledgement, not storage across restarts). Bodies are plain text; markup, icons/images, sounds, action icons and `inline-reply` are not advertised. An invoked action comes with an `ActivationToken` signal, so that the app [may come forward](#coming-forward). An action named Reply is an ordinary action signal, not inline text entry. Owner checks use unique D-Bus connections within a connection epoch, so replacement across a client's reconnect is not supported. Nested regressions verify retention of an existing server, recovery after name release and bus replacement, stale-owner isolation, and usable settings/clean exit while offline. Old entries lose remote actions on bus replacement; local history remains in memory. DND/preview preferences persist through versioned atomic TOML saves with real phone restart evidence. Other toolkits' actual notification APIs, activation/focus integration, native bus-restart, durable history, packaging and authenticated lock redaction need further checks.

See [replay instructions](BUILDING.md#native-notifications) and the [implementation evidence](IMPLEMENTATION_STATUS.md#native-notification-service).

## Native network compatibility

The NetworkManager adapter uses standard system-bus methods, so native applications continue using the platform's existing network stack. A real UID-10000 phone session passed touch scan, saved-network activation, disconnect and software Wi-Fi radio off/on, while retaining USB and its GTK card. The exact original connection profile returned without administrative recovery. That initial checkpoint covered saved profiles; the subsequent new-network/secret-agent evidence appears below. Hidden-network setup and a Polkit agent remain unfinished.

The private D-Bus fixture additionally checks duplicate AP grouping, an open network sharing a protected network's name, nonsecret profile compatibility, stale identities, delayed confirmation, timeout, denied/auth-required actions, credential-needed state, hardware-unavailable feedback and service/bus recovery. These are protocol/adapter checks, not a physical RF-kill test, enterprise interoperability matrix, native service-outage test or completed Settings application. Captures can expose network names and remain ignored private evidence. [Replay instructions](BUILDING.md#wi-fi-controls), [implementation evidence](IMPLEMENTATION_STATUS.md#wi-fi-system-controls).

Visible open/personal setup and a restricted secret agent now extend that initial saved-profile checkpoint. Private-bus tests verify profile persistence options, private user permissions, password validation/redaction, foreign-caller/noninteractive rejection, cancellation and loss/shutdown with a populated prompt. The actual phone activated a new volatile profile and answered a real NetworkManager missing-password request for a memory-only QA profile. Both test profiles were removed, the original network and GTK card returned, and USB remained available. The existing credential was read only by root QA into memory and supplied through private control; a touch letter/delete and Enter submission were exercised. This is not complete touch transcription, enterprise/SAE interoperability, persistent personal-password reconnection across a native restart or general agent-owned secret storage. [Password evidence](IMPLEMENTATION_STATUS.md#connection-setup-and-secret-agent).

The subsequent persistence replay completes touch transcription of the personal password and reconnects a private disk-backed profile without entry in a different compositor process. Root QA verifies the new credential in memory only; NetworkManager remains running. The test profile/keyfile is removed and the original network restored. This adds compositor-restart evidence; daemon/reboot persistence, additional security modes and general agent-owned storage remain outside the proof. The shared keyboard also delivers all 95 printable ASCII characters by native touches. [Persistence and rendering evidence](IMPLEMENTATION_STATUS.md#remembered-profiles-printable-keyboard-and-resize-recovery).

A hidden shared-memory client resize regression now checks fresh pixels after grow/shrink while unmapped from view. It reproduced an out-of-bounds partial texture upload in pinned Smithay 0.7; the attributed upstream clipping backport passes on desktop Mesa and native Panfrost, as do the previously failing keyboard-to-launcher sequence and ordinary lifecycle/callback checks. The wrapper rejects GL errors even when the protocol test and compositor exit successfully.

## Native audio compatibility

Playback controls use the ordinary user's standard PulseAudio-compatible server rather than a Tarot application API. The phone's PulseAudio 17 internal-speaker volume/mute and default output pass native UI touches with independent `pactl` readback. Only a temporary null sink is used for the second-output/default test; it and the QA subscription client are removed, and exact channel values/mute/default restored. No acoustic playback or capture is claimed. A private real-PulseAudio daemon exercises balance, zero/same-value completion, external changes, hotplug, delay/timeout, daemon replacement and exit while pending. PipeWire runtime, physical devices/profiles/ports, microphones, per-app routing and call audio remain separate checks.

New native windows no longer dismiss an open system/notification panel or replace the panel's underlying selection. First-map preservation has a failing pre-fix Wayland regression and passing corrected desktop/native runs. Explicit egui panel/scrim ordering also preserves interactive controls after outside dismissal and reopening; the final audio → power → notification native sequence passes. These focus/layering changes do not certify transient-parent, activation-token, authenticated lock or general accessibility policy. [Audio and modal evidence](IMPLEMENTATION_STATUS.md#playback-audio-and-modal-recovery), [reproduction](BUILDING.md#audio-controls).

## DMA-BUF evidence

The first successful four-client phone run recorded seven renderer-validated DMA-BUF imports and zero rejections. GTK4 Calculator's process exposed Panfrost DRM client IDs 170 and 172 with resident allocations; repeated descriptors for the same ID must be deduplicated. Screenshots of GTK4 Calculator, Qt/Kalk and foot were inspected. Native-client GPU support is now more than protocol advertisement, but format/modifier coverage, malformed-client isolation, explicit synchronization and presentation timing still require tests.

The session publishes the active renderer's import formats. Where EGL identifies a DRM device, clients receive version-4 device feedback; otherwise version 3 is available when import formats exist. Every creation request is checked with the actual renderer. Failed imports notify the client and increment diagnostic counters. [Pinned Smithay DMA-BUF implementation](https://docs.rs/smithay/0.7.0/smithay/wayland/dmabuf/index.html)

## Experimental session protection

The opt-in synthetic locker has nested and native protocol evidence; it is not an authenticated user lock screen. While protected, normal clients receive no fresh keyboard/touch input, ordinary shell commands/captures and card metadata are denied, cached clipboard receive requests are blocked, and normal app rendering/frame callbacks are withheld. Existing clipboard content and app focus return after a valid owning unlock. New app mapping/unmapping and normal keyboard-helper replacement preserve an active locker touch. Owner death, rejected second-lock unlock and destroyed lock-surface role retain opaque protection; trusted replacement recovers without exposing the scene. The direct test also covers VT release/reacquisition.

This does not sandbox native Linux processes or revoke previously transferred clipboard bytes. Physical mouse-held variants, arbitrary toolkit grabs, rotation, multi-output, sustained suspend and authenticated startup remain unverified. [Evidence and exact scope](IMPLEMENTATION_STATUS.md#session-lock-protocol-foundation)

## Authenticated client follow-up

The actual `tarot-lock` egui/EGL client now requests the real lock role through the trusted connection, uses a private embedded keyboard instead of the normal input method, and verifies the current UID through Linux-PAM. Native tests cover an incorrect physical-keyboard entry, correct touch entry followed by Cancel, then complete touch re-entry and authenticated unlock. Normal GTK/chrome captures return afterward. A separate normal-session replay verifies notification/modal/power and native-field typing after extraction of the shared EGL renderer. This does not establish automatic locking, repeated user Lock actions, startup privacy, suspend/resume, all password layouts or application process sandboxing. [Evidence](IMPLEMENTATION_STATUS.md#authenticated-rustegui-locker)

## Repeated-lock and startup policy

With a locker configured, ordinary application mapping can occur behind startup protection without taking foreground focus or exposing app metadata. Native evidence now covers a protected first KMS frame, automatic real-locker recovery and a second user-triggered lock/authentication preserving card IDs, view and closed-panel state. Host protocol evidence additionally covers stale timers, destroyed roles, missing executables, startup hangs, missing first UI buffers and bounded retry exhaustion. Diagnostic protocol fixtures use the explicit unlocked-start option; normal sessions retain the protected default. Suspend, packaged greeter restart, exhausted-recovery UI and broader application/input cases remain separate gates.


## Surface idle inhibition

`zwp_idle_inhibit_manager_v1` is now available to ordinary Wayland clients. Actual protocol tests cover two objects for one surface, explicit release, hidden/restored windows, an opaque child fully covering its parent, unmapping and abrupt client death. Inhibition requires a mapped surface with nonzero renderer-visible area on the active output. A late inhibitor cannot wake an already idled panel or override explicit locking/sleep preparation. Resource handles are retired even with automatic idle disabled. Objects/counts are not exposed in protected diagnostics. Native evidence and limits are recorded in the [idle/panel checkpoint](IMPLEMENTATION_STATUS.md#idle-locking-and-panel-power).

This is surface-scoped idle inhibition, not general media/background scheduling. D-Bus ScreenSaver/portal inhibition, audio/call inhibitors, proximity and automatic suspend policy remain separate work. Renderer visibility uses declared opaque regions; arbitrary translucent overlays and all toolkit-specific media behaviors still need broader coverage.

## Idle notification

`ext_idle_notifier_v1` version 2 tells an app when nobody has used the phone for the time it
asked for, and when somebody uses it again. It hears of the same touches, keys and pointer
movements as Tarot's own idle policy, whether or not one is set. A visible idle inhibitor
holds back the ordinary notification, not the one for input alone.

Activity only writes down the time. One timer waits for the earliest notification that is
due, so an app that waits costs a phone in use one wake-up per timeout at most, and a phone
that lies still none. Under the lock an app learns the same two things and nothing else: the
phone is used, or it is not. `tests/idle_notify_replay.py` checks all of this.

## Windows that cannot be as small as a card

Some apps set a minimum size that is wider or taller than the card. Tarot draws such a window
smaller. It offers the window its minimum, enlarged to the shape of the card, so that the
window fills the card: a minimum of 480×100 on a card of 320×502 becomes 480×753, drawn at
two thirds. Text is that much smaller, but nothing is cut off. A minimum above four times the
card is not followed.

A window that keeps a size of its own against the one it was offered is fitted whole into
the card, larger or smaller, and the rest of the card is black. Before, the wallpaper showed
there. Touches, popups and dragged items are translated in all cases.
`tests/minimum_size_replay.py` checks this with real GTK 4 windows.

## Wayland protocols

What Tarot offers to every app, besides the core protocol and `xdg_shell`:

| Protocol | What it does here |
| --- | --- |
| `wl_data_device_manager` | Clipboard, and [drag and drop](DRAG_AND_DROP.md) |
| `zwp_primary_selection_v1` | Text selected in one app is pasted in another with a middle click. For a connected mouse, and for terminals, which copy this way. It follows the keyboard focus and the lock as the clipboard does |
| `xdg_activation_v1` | An app comes forward for the user, see below |
| `zxdg_exporter_v2`, `zxdg_importer_v2` | A window of one app becomes a dialog of another. A portal's file chooser then belongs to the card of the app that asked, instead of opening a card of its own |
| `zxdg_decoration_manager_v1` | Qt apps draw no title bar on their card: the status bar shows the title, and a flick closes the card. A dialog keeps its title bar with the close button, and an app that asks to draw its own may |
| `xdg_dialog_v1` | Modal dialogs |
| `ext_idle_notifier_v1`, `zwp_idle_inhibit_manager_v1` | [Idle notification](#idle-notification) and [inhibition](#surface-idle-inhibition) |
| `wp_fractional_scale_v1`, `wp_viewporter` | Sharp drawing at a scale such as 1.5 |
| `zwp_linux_dmabuf_v1` | Buffers from the GPU without a copy |
| `zwp_text_input_v3` | The on-screen keyboard |
| `gtk_shell1` | App menus and modal hints of GTK apps |
| `xdg_output_manager_v1` | Logical size of the screen |

The input method, virtual keyboard, layer shell and session lock protocols are there only for
Tarot's own keyboard and locker.

### Coming forward

An app cannot put itself in front. It needs a token, and Tarot honours one only if

- the app in front asked for it within five seconds of a touch, click or key that it got
  itself, or Tarot gave it with an app that the user started or a notification action that
  they touched (`XDG_ACTIVATION_TOKEN`, `DESKTOP_STARTUP_ID` and the `ActivationToken` signal);
- it is used once, within twenty seconds;
- the user has not gone elsewhere since, the system menu is closed, and the session is not
  locked or being locked.

Every other request is ignored without a sign. A new window still opens in front, as before.
This is what lets a notification or a link open the right window of an app that already runs.

### Not offered

| Protocol | Why not |
| --- | --- |
| `wp_cursor_shape_v1` | Tarot draws no pointer, so there is no shape to choose |
| `wp_content_type_v1` | It is a hint for monitors with several picture modes. Nothing here would use it |
| `wp_presentation` | Video players use it to keep time. It must report the real time of each page flip, which has to be built into and measured with the display driver on a phone. Wrong times are worse than none, and players do without |
| `wp_linux_drm_syncobj_v1` | Depends on kernel and driver support that the phones have not been checked for |
| `wp_single_pixel_buffer_v1` | Apps fall back to a small ordinary buffer, with no visible difference |
| `xdg_toplevel_icon_v1`, `xdg_system_bell_v1` | Icons come from desktop entries, sounds from notifications |
| Pointer constraints, relative pointer, pointer gestures, tablet | For games, touchpads and pens |
| `org_kde_kwin_server_decoration` | GTK 4 would drop the title bar of simple windows, dialogs too, and has no way to keep it on those |
| `wp_security_context_v1` | Useful with sandboxed apps. The protocols that matter are already kept for Tarot's own programs, so it would change nothing yet |
| Screen capture, clipboard managers, window lists (`wlr` and `ext` protocols) | They let any app read the screen, the clipboard or the other apps |

`tests/protocols_replay.py` checks activation, foreign windows, primary selection and title
bars with real GTK 4 and Qt 6 clients.
