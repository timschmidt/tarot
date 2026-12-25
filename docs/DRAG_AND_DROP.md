# Drag and drop

Apps start drags themselves: usually with a held finger, or by moving a pressed mouse button.
Tarot carries the item, shows its picture beside the finger, and tells the app below where it
is. This works within a window and between windows, by touch and by mouse.

Only one card is on the screen, so an item reaches another card through the card view:

1. Rest on the gesture strip for 0.4 seconds. The card view opens.
2. Rest at the left or right side to move along the cards.
3. Rest on a card for 0.7 seconds. It opens, and the item can be dropped in it.

A finger that only crosses these places changes nothing. The strip keeps its other gestures;
during a drag there is no other finger to make them with.

Letting go over the card view, the strip or the keyboard cancels the drag. So do Escape, a
second finger on the strip, going home, a rotation, a cancelled touch, the lock, and the end
of either app. The app that the item came from is told in each case, and nothing is dropped.
Another finger inside the app does nothing during a drag.

While the session is locked or being locked no drag can start, continue or drop, and its
picture is not drawn.

## Limits

- A drag with the mouse from inside a popup menu is refused, because Smithay checks the
  serial of the menu's own grab. By touch it works.
- Apps that speak version 1 or 2 of `wl_data_device_manager` never agree on an action, so
  their drops are cancelled. GTK 3 and 4, Qt 6, Firefox and Chromium speak version 3.
- Folded groups of cards are not opened during a drag. A rest on the group opens its front
  card.

## Parts

`crates/tarot-core/src/drag.rs` decides what a resting finger means. `src/drag.rs` follows
the finger and draws the picture. Smithay's grab talks to the apps, with the changes in
[third-party/README.md](../third-party/README.md#drag-and-drop). `tests/drag_replay.py` checks all of
this with real GTK 4 windows; [TESTING.md](TESTING.md) says how to run it.
