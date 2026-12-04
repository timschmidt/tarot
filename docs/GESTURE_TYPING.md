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
- A tap that drifts but stays on its key still types that key.

It works in every ordinary text field, in apps and in Just type. Password,
numeric and terminal layouts never follow a path. Nothing typed is stored or
learned, and no word leaves the keyboard process.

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
- `cargo test -p tarot-ui keyboard`: spacing, replacement, taking back, cancelled
  touches, drifting taps, and no recognition in private or numeric entry.
- `tests/swipe_replay.py`: the real keyboard process types swiped words into a
  text-input client at both phones' panel sizes and scales.

Other languages, learning new words and next-word prediction are not built.
