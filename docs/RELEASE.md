# Releases and reliability

How Tarot's packages are made and checked, what happens when something fails, and how
to measure what it costs.

## Packages that anyone can build again

```sh
scripts/make-builder.sh                 # once: the image, from packaging/builder
scripts/build-package.sh                # the packages, in target/apk
scripts/check-reproducible.sh           # build twice and compare; about half an hour
```

Two builds of one commit give the same files, byte for byte, in the same order and with
the same times: those of the commit, or of `SOURCE_DATE_EPOCH`. Only the signature
differs, as each builder image has a key of its own. `scripts/compare-packages.py A B`
compares any two folders of packages and names each difference. Beside the packages are
`source-manifest.json`, with the commit and a checksum of every source file, and
`build-packages.txt`, with the version of every tool and library of the image. A build
is the same again only with the same versions of those.

Packages that phones are to trust are signed with a lasting key, which stays out of the
repository and of the image:

```sh
TAROT_SIGNING_KEY=/safe/place/tarot.rsa scripts/build-package.sh     # tarot.rsa.pub is beside it
```

## Upgrade, going back and removal

`scripts/check-package-lifecycle.sh OLD NEW SESSION_BUS_APK` does this in a container,
with the phone's own programs:

- An upgrade changes nothing in `/etc` and nothing in anyone's home. A choice to start
  directly in Tarot, and the sleep setting, stay.
- An upgrade that is cut off, at whatever moment, leaves each program whole, the old one
  or the new one. The next `apk add` or `apk fix` repairs the rest.
- Removing Tarot selects the login screen again, restores greetd's configuration byte for
  byte and takes back the sleep setting. If that fails, Tarot is removed all the same, and
  greetd's configuration still starts the login screen.

**Settings** ([format](ARCHITECTURE.md)). Files of every older version load. A file of a
newer Tarot, after going back, is used as far as this version understands it, and is not
written: changes last until logout, and the newer version finds its settings as it left
them. A damaged file is treated in the same way. `tests/settings` holds a file of each
version; a new version adds one and changes none.

**Messages, calls, contacts and alarms.** Contacts and alarms are written to a new file
that then replaces the old one. Messages and calls are added line by line, each safely on
the disk before it is shown. A line cut off by an empty battery is passed over, and all
others stay. Tests kill the writers at random moments.

## When a program crashes

| What | Then |
| --- | --- |
| The shell (`tarot`) | All apps end with it, as they must on Wayland. `tarot-session` ends what is left and closes the login; the login screen appears. No session is started again by itself, and a new one starts locked |
| `tarot-session` | The shell is told to end with it; as above |
| Lock screen | The screen stays covered. It starts again after 0.25, 0.5, 1, 2 and 4 s; then a button offers another try |
| Keyboard | The same delays; then when someone asks for the keyboard |
| Portals, phone service, chat helper, other programs started at login | The same delays; then every ten minutes. A program that ends without an error, or is not installed, is left alone |
| X server for X11 programs | It waits for the next program that needs it: 0.25 s at first, then ever longer, up to a minute |
| PipeWire and its two helpers | The same delays, all three together, as none works without the others |

`tests/session_crash_container.py` crashes the shell under the packaged `tarot-session`;
`tests/supervision_replay.py`, `lock_policy_replay.py` and `locker_session_replay.py`
crash the others. Thirty seconds without a crash reset the count. When memory runs out, the kernel ends
apps first, then helpers, and the shell last.

## A report for finding a fault

```sh
tarot-report              # writes tarot-report-DATE.txt in the home folder
```

It holds the versions, the settings, what the phone has and how it is doing, what each
Tarot program uses, and the end of the last three logs. It is meant to be sent to someone:
phone numbers, texts, names of people, networks and Bluetooth devices, addresses and
identifiers are left out. Of the logs only lines of Tarot's own programs are taken, as
nobody knows what apps print. Read it before sending it all the same.
`tests/report_test.py` fills a home with private things and looks for them in the report.

Logs are in `~/.local/state/tarot/sessions`: the last ten logins, at most 8 MiB each.

## What Tarot costs

```sh
cargo build --workspace --bins --examples
python3 tests/with_xvfb.py --log FILE -- python3 tests/performance_replay.py --output DIR
python3 tests/with_xvfb.py --log FILE -- python3 tests/endurance_replay.py --output DIR
```

`performance_replay.py` measures at rest: every program below 1 % of a core and below one
wake-up a second, and nothing drawn. It then times each movement of the shell.
`endurance_replay.py` opens and closes apps, opens the menus, turns the screen, locks and
unlocks, and kills helpers, and fails if memory, open files, threads or textures grow with
the rounds. Both also run on a phone; their first lines say how. A computer that draws in
software says nothing about the frame rate or the memory of a phone's graphics.
