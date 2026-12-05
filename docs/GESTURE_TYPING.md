# Gesture typing

Draw a line through a word's letters instead of tapping them. The word appears
when the finger lifts, and the row above the keys offers up to three other
likely words.

| Swiping | Suggestions |
| :---: | :---: |
| <img src="recordings/gesture-typing/trail.png" alt="A finger trail from h through e and l to o on Tarot's keyboard" width="240"> | <img src="recordings/gesture-typing/suggestions.png" alt="The word world, with worked, wield and world's as alternatives" width="240"> |

- A swiped word gets a space before it when the text before the cursor ends in a
  letter, a digit or closing punctuation, whoever wrote it. A letter tapped after a
  swiped word gets one too. Web and e-mail address fields never do.
  Punctuation follows the word directly.
- Tapping a suggestion replaces the word. Backspace right after a swipe takes
  the whole word back and keeps the space before it.
- Shift capitalizes the next swiped word.
- In a terminal only letters and digits call for a space, so `notes.` and `--` join
  the word that follows. After Tab, an arrow key or a shortcut the next word gets no
  space. While Ctrl or Alt is chosen, a swipe types nothing.

It works in every ordinary text field, in terminals and in Just type. Password and
numeric layouts never follow a path. Nothing typed is stored or learned, and no word
leaves the keyboard process.

## Taps

On every layout a key is typed when the finger lifts on the key it landed on, or
within 6 units of it. It may roll or rest there. When a second finger lands before
the first has lifted, the first key is typed at once, so fast thumbs may overlap.
[`keyboard/finger.rs`](../crates/tarot-ui/src/keyboard/finger.rs) and
[`contacts.rs`](../crates/tarot-ui/src/contacts.rs) do this for the keyboard, the lock
screen and Just type.

## How it works

[`tarot-swipe`](../crates/tarot-swipe) is a small crate without dependencies,
state or input code. It takes the key positions, the finger's path and a word
list:

1. Only words whose first and last keys are near the ends of the path are
   considered.
2. Each word's ideal line through its keys is compared with the path, in
   key-sized units, so the panel's size and the keys' shape do not matter. The
   score combines the gap between the lines, how closely each key is visited in
   order, the length ratio and the gaps at both ends.
3. How common a word is settles near ties.

[`keyboard/swipe.rs`](../crates/tarot-ui/src/keyboard/swipe.rs) follows the
pointer, draws the trail and the suggestions, and turns a choice into ordinary
keyboard actions. In a text field that reports its text, a replacement is one
atomic edit; if the app moves the cursor or edits the text, the suggestions are
dropped.

The word list holds 43,941 common English words with frequency classes from
Android's open-source keyboard (Apache-2.0), without entries marked offensive.
[`scripts/build-lexicon.py`](../scripts/build-lexicon.py) rebuilds it.

## Evidence

- `cargo test -p tarot-swipe`: on 1,500 common words swiped with simulated
  errors (a standard deviation of 0.22 keys at every letter, rounded corners),
  the intended word is first for 95.4% and offered for 99.5%. The weights were
  chosen on other words. These are simulated paths; accuracy with real fingers
  has not been measured.
- `cargo test -p tarot-ui`: spacing, replacement, taking back, cancelled touches,
  drifting and overlapping taps, terminals and their shortcuts, and no recognition in
  private or numeric entry.
- The `keyboard` fuzz target: any fingers on any layout.
- `tests/phone_port_replay.py`: swiped words and overlapping taps in Just type and as
  a command in the terminal, on the phone.
- `tests/swipe_replay.py`: the real keyboard process types swiped words into a
  text-input client at both phones' panel sizes and scales.

Other languages, learning new words and next-word prediction are not built.
