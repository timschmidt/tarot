# Tarot's apps

Tarot ships its own phone apps, written in Rust with egui and drawn from the
[design packet](DESIGN_APPLICATION.md): a header with the app's icon, a pill of
commands at the foot, rows, tabs and fields. All of them are one program,
`tarot-apps`, packaged as `tarot-apps`. The name it is started by chooses the app
(`tarot-music`, `tarot-phone`, …), or the first argument does (`tarot-apps music`).

| App | What it does | What it needs from the phone |
| --- | --- | --- |
| Phone | Keypad, recent calls, contacts, the call screen with speaker, mute and tones, the SIM card's PIN and PUK; opens `tel:` links | ModemManager's voice interface; CallAudio for speaker and microphone |
| Messages | Texts and chats in one list of conversations; chat accounts; opens `sms:` links, with `?body=`; `--conversation SERVICE ACCOUNT PEER` opens that conversation | ModemManager's messaging interface; `tarot-purple` for chat |
| Contacts | The address book as vCard files; takes in `.vcf` files without doubling people, and saves everyone to one; `--new TEXT` begins a card with that name or number | Nothing |
| Camera | Finder, photos with the right way up written in, video, front and rear, flash | A camera service on a socket; the Jelly Star's is in its port |
| Music | Library of `~/Music` by artist and album, queue, shuffle and repeat; MPRIS | ffmpeg; PulseAudio or PipeWire |
| Podcasts | Search, follow, download to `~/Podcasts`, play with resume; MPRIS | Internet; ffmpeg; PulseAudio or PipeWire |
| Radio | AM and FM as the tuner has them; tuning by steps, kept stations, station names and signal | A radio service on a socket that says its bands; the Jelly Star's, in its port, has FM. Headphones are the FM antenna |
| Alarms | Alarms on chosen days or once, with snooze; a pomodoro timer with focus, short and long breaks | Nothing; the phone service rings them, and a sleep hook wakes the phone for them |
| Calculator | The usual keys, the result as you type, percent of the total after + and − | Nothing |
| Fingerprints | Add a finger, check one, forget one | fprintd's interface: fprintd, or on the Jelly Star the port's service in its place |
| Remote | A universal infrared remote: 1,763 devices and 33,615 buttons from Flipper-IRDB (CC0) plus Tarot's own additions (`assets/remotes-extra`), 14 protocols | A LIRC transmitter (`/dev/lirc*`) |
| Tags | Read NFC tags, write text and links to them | neard |

Podcast search asks Apple's public iTunes directory, the one most podcast apps use.
Nothing else leaves the phone except the downloads and the chat accounts you add.

## The phone service

`tarot-apps service` runs from login to logout without a window, from an
[autostart](../packaging/apps/org.tarot.PhoneService.desktop) entry that Tarot
starts even while the screen is locked. It rings and vibrates through feedbackd
for calls, pauses music players, notifies with Answer and Decline, and keeps the
call list and every message in JSON lines under `~/.local/share/tarot-phone` and
`~/.local/share/tarot-messages`. A text is taken off the SIM once it is kept; one that
the SIM will not let go of is still kept and announced only once. Delivery reports are
not shown as texts: Tarot does not ask for them, because modems and operators differ in
what they answer.

The service, the lock screen and the apps wait for the modem's signals. They look by
themselves only during a call, and otherwise every two minutes in case a signal was
lost, so that a phone at rest is not kept busy.

A message that goes out is written down first and again when the modem answers. If the
window closes in between, it stays in the conversation as one that may not have been
sent. **Send again** is under every message that did not go. The writing bar says how
many texts a long one becomes.

During a call through the earpiece the screen goes black and takes no touches while the
proximity sensor says that something is close. That is Tarot itself, not the app, so it
holds over the lock screen and every card. A ringing phone and the speaker leave the
screen on. The sensor runs only during such a call.

The lock screen answers, declines and ends calls itself, without an unlock, through
the same modem client (the `tarot-tel` crate). Nothing else of the phone becomes
reachable from it.

## Alarms and the pomodoro timer

The Alarms app keeps alarms and the timer under `~/.local/share/tarot-alarms`; the
phone service rings them, so they keep time with the app closed. A ringing alarm
shows over the lock screen with Snooze (ten minutes) and Stop, rings through
feedbackd's `alarm-clock-elapsed` event, and stops by itself after ten minutes. A
finished focus or break chimes (`timeout-completed`) and the timer goes on to the
next. While an alarm is within a minute and a half, or ringing, the service holds a
logind sleep inhibitor.

To ring on a sleeping phone, the service publishes the next time due in
`$XDG_RUNTIME_DIR/tarot-alarms/next`. Tarot's elogind sleep hook,
`/usr/libexec/elogind/system-sleep/tarot-wake-alarm`, reads it before each sleep and
sets the real-time clock to wake the phone fifteen seconds early; after sleep it
clears the clock. It trusts a file only when the file and its runtime folder belong
to the same user.

## Chat accounts

libpurple is GPL, so it lives in a program of its own, `tarot-purple`
([source](../helpers/purple/tarot-purple.c)), packaged apart from Tarot under
GPL-2.0-or-later. The phone service runs it and talks to it in JSON lines, keeps
what arrives with the texts, and offers it to Messages on the session bus as
`org.tarot.Chat` (`Protocols`, `Accounts`, `Add`, `Remove`, `Send`). The package
brings XMPP; other `purple-*` plugins add their networks. Accounts and their
passwords are kept by libpurple, as Pidgin keeps them, in a folder only the user
can read. When libpurple asks a question, such as whether to trust an unknown
certificate, the careful answer is given and the question is shown as a
notification.

`scripts/build-purple-package.sh` builds the package for aarch64 in an Alpine
container (an x86 host needs qemu-user).

## Checks

| Where | Test | What it shows |
| --- | --- | --- |
| Host | `cargo test -p tarot-apps -p tarot-tel` | Decoders, feeds, infrared encodings, vCards, numbers, links, EXIF orientation |
| Host, nested Tarot | `tests/apps_nested_replay.py` | Phone, Messages and Contacts against a stand-in ModemManager and CallAudio, with the phone service: calls out, in and missed, the speaker, the call list, texts in and out |
| Host, nested Tarot | `tests/phone_trouble_replay.py` | The SIM's PIN; the modem leaving during a ring; a text stuck on the SIM; a refused text sent again; nothing asked and nothing leaked at rest, with a modem and without |
| Host, container | `scripts/test-purple.sh` | `tarot-purple` against a stand-in IRC server |
| Phone | `tests/phone_apps_replay.py` | Music and Podcasts are heard at the sound server, with MPRIS; Remote drives the transmitter; Tags switches the reader on and off |
| Phone | `tests/phone_chat_replay.py` | A chat account connects, a message in is kept and shown, a word swiped in Messages goes out |

## On the Jelly Star

Checked on December 5, 2026, with Tarot r99:

- **Music, Podcasts:** pass; sound measured at the sound server.
- **Remote:** the transmitter sends; not yet pointed at a television. Its first real target is the Anker Nebula Capsule II, whose bootloader enters USB burning mode when Home is held at power-on (Home repeats while held).
- **Tags:** the reader switches on and off; no tag has been read yet.
- **Camera:** finder and stills from both cameras, the right way up. Recording
  video in the app has not been checked yet.
- **Radio:** tunes and streams with signal strength. At the desk only noise came
  in.
- **Chat:** passes `tests/phone_chat_replay.py`.
- **Phone, Messages:** the phone registers on T-Mobile's LTE with IMS. A call out
  rings the other phone and hangs up through the same interface the Phone app
  uses. A text reaches the network, which answers that the test SIM's plan does
  not include the service; receiving calls and texts has not been tried yet.
- **Alarms:** an alarm rang on time with its label and switched itself off, and a
  pomodoro focus ended with a chime and went on to a break, with the app closed. The
  sleep hook set the clock fifteen seconds ahead of the alarm and cleared it after.
  Waking from real sleep needs the cable out and has not been tried.
- **Fingerprints:** the list, choosing a finger, and starting and cancelling an
  enrollment work on the phone's reader; no finger has been enrolled yet.
- **Radio:** the tuner reports FM only (76–108 MHz). AM shows where a tuner has it.
- **Firefox:** installed with `mobile-config-firefox`, which fits it to small
  screens. It opens as a card and types with Tarot's keyboard.
