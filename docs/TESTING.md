# Testing

| What | Command | Needs |
| --- | --- | --- |
| Unit and protocol tests | `cargo test --workspace` | — |
| The same under AddressSanitizer and LeakSanitizer | `scripts/sanitize.sh` | nightly Rust |
| Fuzzing, with AddressSanitizer | `scripts/fuzz.sh [SECONDS] [TARGET...]` | nightly Rust, cargo-fuzz |
| Nested replays | `tests/*_replay.py` | debug binaries, Xvfb |
| Packages | `scripts/check-reproducible.sh`, `scripts/check-package-lifecycle.sh`, `tests/session_crash_container.py` | Podman |
| A report without private content | `tests/report_test.py` | debug binaries |
| On a phone | `tests/phone_*.py` | root on the phone |

Plain `cargo test` covers only the root package; always pass `--workspace`.

## Fuzz targets

[`fuzz/`](../fuzz) covers the input that other programs and people control:

| Target | Input | Beyond crashes, checks that |
| --- | --- | --- |
| `apk` | Android app packages | names are safe in paths and commands, and labels are one line |
| `desktop_exec` | `Exec` lines of desktop entries | a launch always has a real program, and expansion is bounded |
| `device` | `deviceinfo` and device profiles | names stay file names, and every layout covers its panel |
| `icon` | PNG and SVG icons | rasters have the requested size |
| `keyboard` | any fingers on every keyboard layout | a contact types one thing at most, and private entry no words |
| `notifications` | any order of notification service calls | entries stay bounded and unique, and no timer is overdue |
| `search` | Just type text | URIs stay one escaped parameter of an https address |
| `shell` | windows, commands and touches interleaved | shown and selected cards exist, and stacks stay consistent |
| `swipe` | finger paths, key layouts and word lists | words are unique, typeable and within the limit |

A failing input is written to `fuzz/artifacts`. After fixing the bug, add it to
`fuzz/seeds/<target>` so it is replayed in every run.

## Nested replays

Replays that take `--xvfb` start their own X server. Run the others through
`tests/with_xvfb.py --xvfb PATH --log FILE -- python3 tests/NAME.py ...`.

- `xwayland_replay.py`: X11 programs as cards, with the real Xwayland and
  xwayland-satellite: titles, a menu, a dialog, typing, the clipboard, closing, a
  crash, the lock and stopping when unused. See [X11 programs](X11_APPS.md).
- `device_geometry_replay.py`: the locker in every orientation and the shell's
  views at each [phone's](DEVICES.md) panel size and scale, in every theme and with the
  largest text. It also takes the made-up phones in `tests/devices`.
- `theme_replay.py`: [the theme and text size](THEMES.md#checks) changed in a running
  session, by touch too, and that everybody is still again afterwards.
- `accessibility_replay.py`: the session used through AT-SPI alone, and what a locked
  one keeps to itself; see [Accessibility](ACCESSIBILITY.md). It needs `at-spi2-core`,
  its Python bindings and `gcc`.
- `swipe_replay.py`: [gesture typing](GESTURE_TYPING.md) into a real client.
- `drag_replay.py`: [drag and drop](DRAG_AND_DROP.md) within and between real GTK 4
  windows, by touch and mouse, and every way to end it.
- `idle_notify_replay.py`: [idle notification](APPLICATION_COMPATIBILITY.md#idle-notification),
  under the lock too, and that it wakes nobody.
- `minimum_size_replay.py`: [windows that cannot be as small as a
  card](APPLICATION_COMPATIBILITY.md#windows-that-cannot-be-as-small-as-a-card), with their menus.
- `protocols_replay.py`: who may come forward, dialogs of another app, primary selection
  and Qt's title bars. It needs GTK 4 and Qt 6 for Python.
- `firefox_keys_replay.py`: Firefox gets [every key](KEYBOARD_CONTEXT.md#enabled-again-under-a-held-key)
  that is pressed while it enables its field again. It uses a new profile and no network.
- `two_sessions_replay.py`: two sessions of one user on one message bus. The second waits,
  asleep, for the notifications, and one session's lock and end do not touch the other.
- `client_churn_replay.py`: the compositor's memory and descriptors stay level
  while 160 windows, each with a keyboard, come and go.
- `supervision_replay.py`, `performance_replay.py`, `endurance_replay.py`: crashing
  helpers, the cost at rest and in movement, and whether anything grows; see
  [releases and reliability](RELEASE.md).
- `sensor_replay.py`, `proximity_replay.py` and `airplane_replay.py`: rotation, the
  screen at an ear during a call, and all radios off, against stand-in services on a
  private bus.

The control socket takes `touch` with `phase`, `slot`, `x` and `y`, because a private X
display has no touchscreen. It is refused while the session is locked.

Each of these can check another build. For a live session under AddressSanitizer:

```sh
CARGO_TARGET_DIR=target/asan RUSTFLAGS=-Zsanitizer=address \
    cargo +nightly build --workspace --bins --examples --target x86_64-unknown-linux-gnu
export TAROT_PROGRAMS=target/asan/x86_64-unknown-linux-gnu/debug ASAN_OPTIONS=detect_leaks=0
```

## Tarot's apps

`tests/apps_nested_replay.py` drives Phone, Messages and Contacts in a nested
Tarot against a stand-in ModemManager and CallAudio (`tests/modem_fixture.py`),
with the phone service running, and `tests/phone_trouble_replay.py` does so when things
go wrong. Build `tarot-apps` first: `cargo build -p
tarot-apps --bins`. `scripts/test-purple.sh` tests the chat helper in an Alpine
container. The phone checks are `tests/phone_apps_replay.py` and
`tests/phone_chat_replay.py`; see [Tarot's apps](APPS.md#checks).

## On a phone

`tests/phone_port_replay.py` is the first acceptance run on any supported
phone. With a locked `tarot-session --diagnostics` login it checks protected
startup, unlocks by touch through PAM, finds every platform service, opens an
app, swipes and taps a command in the terminal, rotates, cycles the panel with the power key, and suspends and resumes. The
other `phone_*.py` files belong to the PinePhone Pro evidence runs, except for
`tests/phone_android_replay.py`. That one installs the small app that is built beside
the Android image and [uses it as a person would](LEPTON.md#checks).

Stand-in services answer at once; real ones may not. The Jelly Star's sensor hub needs 3
seconds for a first proximity reading, which only a run on the phone showed.

## For every change

[check.yml](../.github/workflows/check.yml) runs formatting, clippy, the
[licence list](LICENCES.md), all unit tests, the oldest supported Rust with the phone's
display path, and nested replays. All jobs were first tried in an Ubuntu 24.04
container. The replays must run as an ordinary user: Tarot refuses stand-in system
services that belong to root.
