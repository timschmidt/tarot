# Accessibility

Tarot tells screen readers, switch programs and other assistive programs what is on its screens, and does what they ask. It uses AT-SPI, as GNOME and KDE do, so Orca and other readers work with it.

## What is described

The shell, the lock screen, the on-screen keyboard and all of Tarot's apps give each control a name, a role, a state, its place, and its value where it has one. Painted parts such as cards, launcher icons, notifications, the status bar and the lock are described too. A new notification, the volume, and messages such as "Password not accepted" are read aloud as they appear.

An assistive program can press, focus and scroll to a control, and move a slider. Text goes in through a keyboard, Tarot's own or another. Its request becomes input to the same control that a finger would touch, so it runs the same command and passes the same checks. A dark display only wakes, and a display at an ear does nothing.

Places are given within the window. Wayland does not tell a program where its window is.

## What is never described

- **While the session is locked, or being locked**, the shell, the apps and the keyboard say only "Locked". The lock screen describes itself. Requests made before the lock are dropped, not kept for later.
- **Passwords and PINs.** A field says how many characters it holds, as its dots do.
- **Hidden previews.** With "Hide banner previews" on, a banner names the app and nothing else.

The names of keys are not secret, so a screen reader can say each letter as the person types a password on Tarot's keyboard. Use headphones.

This covers Tarot's own programs. Other apps, such as GTK ones, publish what they like, locked or not.

AT-SPI has no permissions: any program of the same user may read and press what is described. Tarot cannot change that. Programs in a Flatpak without access to the accessibility bus cannot.

That includes the shell's questions, such as whether an app may take a picture of the screen: a person who cannot see them must be able to answer them. An answer that allows something waits as long as it does for a finger.

## What it costs

Each of Tarot's programs has one thread that sleeps on the session bus until an assistive program starts. Nothing is described, and the accessibility bus is not started. A session without either bus works as before and says nothing about it.

When an assistive program sets `org.a11y.Status.IsEnabled`, `accesskit_unix` starts with two threads of its own and egui describes each frame that is drawn. No frames are drawn for this alone. When the program ends, the description stops. The two threads stay, asleep, until the program they belong to ends.

If the accessibility registry cannot be started at the moment a reader starts, as with a broken `at-spi2-core`, `accesskit_unix` gives up: that program stays silent until it is started again, and works as usual otherwise.

If the accessibility bus dies, the screens stay as they are, and are described again on the next one.

## Using it

The package `at-spi2-core` is needed, and a reader such as `orca` with `speech-dispatcher`. Start the reader within the session. There is no switch for it in Tarot's settings yet.

## How it is made

- `crates/tarot-access` watches for assistive programs, follows the lock and holds the adapter.
- `src/access.rs` joins it to the shell. The shell owns `org.tarot.Access` on the session bus, where the apps and the keyboard learn whether the session is locked.
- `crates/tarot-ui/src/access.rs` has the helpers that name painted controls. Every control needs a name: a test looks at each state of the shell and fails on one without.

A new control that is painted by hand needs `widget_info` on the response that takes its clicks. If it looks at the pointer itself, it must also ask `access::pressed`.

`tests/accessibility_replay.py` uses the whole session through AT-SPI alone, on private buses, with the library that Orca uses.
