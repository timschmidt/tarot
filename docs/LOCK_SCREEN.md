# Lock screen

What the locked phone shows, after the packet's studies 11, 12 and 20. How the lock is enforced is in [interaction design](INTERACTION_DESIGN.md) and `src/lock.rs`; nothing here can open it.

## While Tarot starts

The compositor draws the mark and the name itself, from the first frame until the lock screen is on the panel. After 2.5 seconds it says "Starting the lock screen…". A locker that is not ready after five seconds, or that ends, is replaced, and the picture says "Starting the lock screen again…". When Tarot gives up, the recovery view with Try again takes over. Later locks go from the running session to black and then to the lock screen; the picture is for the start only.

With `--verify-lock-blank` every frame is read back, and each pixel must come from this picture.

## The cover

Clock, date, and the puck. Dragging up anywhere lifts the puck; from 48 units on its edge lights up, and letting go opens the password. A tap on the puck does too.

A row says how many notifications wait. The compositor counts them and writes the number into a pipe that only the locker has (`TAROT_LOCK_COUNT_FD`). The locker gets no name, text or picture, so it has none to show.

A wide panel has the clock on the left and the puck on the right. During a call the cover uses what the call leaves free.

## Password

Tarot cannot know whether the account's password is made of digits. It starts with the keyboard and offers "Use the number pad" where there is room (480 units high, upright). After a successful unlock the choice is kept in `~/.local/state/tarot-lock/number-pad`, an empty file that is there or not. The pad shows a dot for each digit typed and never how many there should be, so it has an Unlock button.

There is no emergency call button yet: it needs a policy and checks of its own, and a button that does nothing would be worse than none.

## Tests

`tests/lock_cover_replay.py` shows a hanging locker and its replacement, the cover at three sizes, the number, the drag and the pad. It takes its pictures from its own X server, because Tarot refuses captures while locked. It does not test the password.
