# X11 programs

Programs that know only X11 open as ordinary Tarot cards. Two packages make this possible, and
without them nothing changes:

    apk add xwayland xwayland-satellite

Tarot finds them at login, or at the next launch of a program if they are installed later. Programs
that D-Bus starts learn of X11 only at the next login.

## Why xwayland-satellite

Smithay, which Tarot is built on, can be an X11 window manager itself. `xwayland-satellite` is a
separate program that does this work instead, and shows every X11 window as a normal xdg-shell window.

| | Smithay's X11 support | xwayland-satellite |
| --- | --- | --- |
| Change to Tarot | Every place that asks a window for its xdg toplevel: families, focus, popups, window states, rendering, the lock | One module that starts it, and a few small corrections |
| Sizes such as 1.5 | X11 windows share one whole-number scale, so they are blurred or tiny | Windows are drawn at the panel's own pixels; GTK is told the size of text |
| Menus | Tarot would place unmanaged windows itself | xdg popups, kept inside the card like any other |
| Dialogs | From X11 hints, in Tarot | xdg parents, so they join their owner's card |
| Clipboard | A second one to keep in step, also under the lock | The ordinary one, with the lock's ordinary rules |
| A fault in it | Can take the session down | Closes the X11 programs only |

The lock settles it. Everything that keeps a locked session private works on Wayland clients; with the
satellite, X11 programs are behind one such client and there is no second path to guard. It is also
what niri uses. Its licence is MPL-2.0; Tarot runs it and contains none of it. Alpine 3.24 has version
0.8.1 in `community`.

## How it works

- Tarot takes the first free display number, with the usual lock file and sockets in `/tmp`, and waits.
  The first program that connects starts the satellite, which starts Xwayland. Nothing runs before that.
- Thirty seconds after the last X11 window closes, Tarot looks once whether any program is still
  connected, and otherwise stops both. A program that stays connected without a window keeps them running
  until another X11 window closes.
- If Xwayland crashes, its programs close, as with any X server. The next one starts it again. Repeated
  failures wait longer each time, up to a minute.
- Programs get `DISPLAY` only when there is a display. The same variables tell GTK, Qt, SDL, Firefox and
  Electron to keep preferring Wayland.
- A window's class, such as `XTerm`, is matched with the installed applications, so that favourites and
  Just Type find the open card.

## Privacy

- The socket file belongs to the session's user with mode 0600. The abstract socket, which has no
  permissions, is guarded by Xwayland: it admits only its own user. Another user can at most cause
  Xwayland to start.
- X11 programs can watch and disturb each other. That is how X11 works. They cannot see Wayland programs
  or the shell.
- Under the lock X11 programs have no focus, no input and no clipboard, and are not drawn.

## Typing

X11 programs cannot tell Tarot that a text field is active, so the keyboard does not open by itself: use
the Keyboard button. It has the row with Ctrl, Alt, Tab, Esc and the arrows, since most of these programs
expect a desktop keyboard, and the window makes room for it. Paste sends Shift+Insert.

Every key arrives as a key press. The keys that a US keyboard lacks, such as é and €, are in the keymap
that Tarot sends along.

## Known limits

- Programs that take the size of text from neither XSETTINGS nor their own settings, such as xterm and Tk
  programs, show small text. From version 0.8.3 the satellite also sets `Xft.dpi`, which helps some.
- Programs that wait for the window manager's `WM_TAKE_FOCUS`, mostly Java ones, may take no typed text
  before version 0.8.3, by its change log. Not tested here.
- Only the clipboard is shared with Wayland programs, not the selection that the middle button pastes.

Tested by `tests/xwayland_replay.py`.
