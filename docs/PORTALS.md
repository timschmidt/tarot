# Portals: what sandboxed apps may ask for

A Flatpak app cannot see the person's files, the screen or other apps. It asks
`xdg-desktop-portal` (the frontend, the same program on every desktop), and the frontend asks
a backend that belongs to the desktop. `tarot-portal` is Tarot's backend. Apps outside a
sandbox may use the same portals.

## Who answers what

| Portal | Answered by | Notes |
| --- | --- | --- |
| Settings | Tarot | Dark colour scheme, normal contrast, the accent of the chosen theme and the text size. Apps hear of a change at once. The GTK backend adds fonts and themes if it is installed. |
| File chooser | Tarot | `tarot-apps choose-file`: open one or several, a folder, save, save several. |
| Screenshot | Tarot | Always asks, every time. The colour picker is left out. |
| Access (camera, location and others) | Tarot | A question in the shell. The frontend remembers the answer, not Tarot. |
| App chooser | Tarot | A list in the shell. |
| Notification | Tarot | Handed to Tarot's own notification server under the name of the app. |
| Inhibit | Tarot | Screen and sleep, see below. |
| Open URI, documents, trash, network state | The frontend itself | It needs a backend only for the app chooser. |
| Account, Email, Print, web app install | `xdg-desktop-portal-gtk`, if installed | Rare on a phone. Its windows are made for a desktop. |
| Secret | `gnome-keyring`, if installed | |
| Screen cast, remote desktop, input capture, clipboard, global shortcuts | Nobody | See below. |
| Background, wallpaper, USB, lockdown | Nobody | An app gets the error that there is no such portal. |

`packaging/portal/tarot-portals.conf` says the same to the frontend. Its default is `none`, so
another desktop's backend that happens to be installed never answers for Tarot: neither
`xdg-desktop-portal-wlr` nor Phosh's could take a picture here.

## Trust

Two doors are guarded.

- **Tarot to `tarot-portal`.** Tarot starts the program with one end of a private socket pair,
  as it does the lock screen and the keyboard. There is no name to connect to: neither a client
  of the session bus nor a holder of the control socket can ask for a picture this way. The
  program cannot be traced or dumped by others.
- **The bus to `tarot-portal`.** It serves only the owner of `org.freedesktop.portal.Desktop`,
  and only if that process runs the installed `xdg-desktop-portal`: a file that belongs to root,
  the same file that is at that path for Tarot. Anyone else gets `AccessDenied`. The frontend
  finds out which app asks, from its sandbox.

The limit: a program *outside* a sandbox runs as the person. It could start the real frontend
with a changed environment, and it can read the home folder without asking. The app names in
questions can be relied on for sandboxed apps only. There is no screen capture protocol for
Wayland clients, so even such a program gets no picture without the question. X11 programs can
see each other, as on any X server, but not the rest of the screen.

## Questions

Tarot itself draws the questions, in the panel that also asks for passwords. An app cannot draw
over it or press its buttons.

- The panel names the app and shows its ID. The app's own words come below that.
- Allow does nothing for the first 0.7 s, so that a tap meant for the app is not an answer.
- Back, a tap outside, home and another card all mean no.
- One question at a time, one per app, and at most four wait.
- After a no to a picture, the same app is refused for five seconds without a question.
- If the app gives up or ends, its question goes away.
- Locking answers the question that is open, and all that wait, with a refusal. While the phone
  is locked or about to be, new ones are refused at once.

## Screenshots

**The person's.** Power and volume down together, in either order. The first of the two waits
150 ms for the other, so either key alone acts at most that much later. The picture is saved
in `Pictures/Screenshots` (the person's own Pictures folder, as `user-dirs.dirs` says) with the
date and time as its name, readable by its owner only, and a notification says so. It is
upright when the phone is turned.

**An app's.** After "Take the picture" the panel closes. The picture is taken 300 ms later, so
it shows what was behind the panel. It is saved in the same folder, and only then given to the
app.

**Never:**

- while the phone is locked, or is locking; the check is made again with the frame at hand;
- while Tarot asks for a password, a PIN or a Bluetooth code;
- while an app's password or PIN field is being typed into. Tarot knows this from the text
  field's own description. An app that does not describe its field, or that uses no text input
  at all, is not recognised. Nor is a password that is on the screen but not being typed into.

## Files

The dialog looks like Tarot's own apps and joins the card stack of the app that asked. It starts
in the folder that the app names, or the one used last, or a short list of places. Rows are made
for a finger, pictures have previews, and the newest can come first. Saving over a file
asks first. A sandboxed app gets only the files that were chosen, through the document portal.

## Keeping the screen on

- **Idle:** the screen stays on only while a card of that app is in front and the phone is
  unlocked. The power key and the lock work as always.
- **Suspend:** `tarot-portal` holds a `sleep` inhibitor of elogind in the app's name until the app
  lets go, or is gone.
- **Log out and switch user:** accepted and without effect. Tarot has no way to hold these up.

## Screen sharing

It is left out, not half built. To do it well needs:

1. A PipeWire stream made by the compositor, with DMA-BUF frames and damage, which costs nothing
   while nobody shares. PipeWire is not the sound server on every phone that Tarot runs on.
2. A question each time that offers one card or the whole screen; one card is the safer default.
3. A mark in the status bar for as long as it lasts, with a way to stop it.
4. The stream ends, not pauses, when the phone locks. Password prompts, the panel and
   notifications are left out of it.

Until then an app is told that there is no such portal.

## Installing

The Alpine package `tarot-portal` holds:

- `/usr/libexec/tarot-portal`
- `/usr/share/xdg-desktop-portal/portals/tarot.portal`
- `/usr/share/xdg-desktop-portal/tarot-portals.conf`

It needs `tarot-apps`, `xdg-desktop-portal`, `xdg-document-portal` and `shared-mime-info`.
`flatpak`, `xdg-desktop-portal-gtk` and `gnome-keyring` are optional. `tarot-session` starts the
program if it is installed. It also adds Flatpak's two folders of exported apps to
`XDG_DATA_DIRS`, so that the launcher finds them.

## Testing

    cargo build --workspace --bins && cargo build --example lock-probe
    python3 tests/with_xvfb.py --xvfb PATH --log FILE -- \
        python3 tests/portal_replay.py --output DIR [--flatpak APP]

The replay runs the real `xdg-desktop-portal` and Tarot on private buses, with a home folder of
its own. `--flatpak` names an installed app on `org.gnome.Platform`; a small test program then
runs inside that app's real sandbox. `--only` runs some of the steps.
