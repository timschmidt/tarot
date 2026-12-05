//! Turns a touch surface's contacts into egui's one pointer.
use egui::{Event, Modifiers, PointerButton, Pos2};
use std::collections::BTreeSet;

/// What a finger that touches down does to the one already on the surface.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Second {
    /// Typing: the earlier key is struck and the new finger takes over, so fast
    /// thumbs may overlap.
    Finishes,
    /// Anything else: neither finger acts until all have lifted.
    Cancels,
}

#[derive(Default)]
pub struct Contacts {
    down: BTreeSet<i32>,
    owner: Option<(i32, Pos2)>,
}

impl Contacts {
    pub fn len(&self) -> usize {
        self.down.len()
    }

    pub fn is_empty(&self) -> bool {
        self.down.is_empty()
    }

    pub fn down(&mut self, id: i32, pos: Pos2, second: Second, events: &mut Vec<Event>) {
        let alone = self.down.is_empty();
        self.down.insert(id);
        if second == Second::Cancels && !alone {
            if self.owner.take().is_some() {
                crate::cancel_pointer_input(events);
            }
            return;
        }
        if let Some((_, last)) = self.owner.take() {
            release(last, events);
        }
        self.owner = Some((id, pos));
        events.push(Event::PointerMoved(pos));
        events.push(button(pos, true));
    }

    pub fn motion(&mut self, id: i32, pos: Pos2, events: &mut Vec<Event>) {
        if let Some((owner, last)) = &mut self.owner
            && *owner == id
        {
            *last = pos;
            events.push(Event::PointerMoved(pos));
        }
    }

    pub fn up(&mut self, id: i32, events: &mut Vec<Event>) {
        if let Some((_, last)) = self.owner.take_if(|(owner, _)| *owner == id) {
            release(last, events);
        }
        self.down.remove(&id);
    }

    /// Whatever is held ends without acting. Its fingers may still be down.
    pub fn suspend(&mut self, events: &mut Vec<Event>) {
        crate::cancel_pointer_input(events);
        self.owner = None;
    }

    /// The surface lost its contacts, and no further events come for them.
    pub fn cancel(&mut self, events: &mut Vec<Event>) {
        crate::cancel_pointer_input(events);
        *self = Self::default();
    }
}

fn button(pos: Pos2, pressed: bool) -> Event {
    Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    }
}

fn release(pos: Pos2, events: &mut Vec<Event>) {
    events.push(button(pos, false));
    events.push(Event::PointerGone);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Presses and releases on the surface, in order.
    fn buttons(events: &[Event]) -> Vec<(f32, bool)> {
        events
            .iter()
            .filter_map(|event| match event {
                Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    ..
                } => Some((pos.x, *pressed)),
                _ => None,
            })
            .filter(|(x, _)| *x >= 0.0)
            .collect()
    }

    fn at(x: f32) -> Pos2 {
        egui::pos2(x, 5.0)
    }

    #[test]
    fn overlapping_thumbs_type_in_the_order_they_landed() {
        let (mut contacts, mut events) = (Contacts::default(), Vec::new());
        contacts.down(0, at(10.0), Second::Finishes, &mut events);
        contacts.motion(0, at(12.0), &mut events);
        contacts.down(1, at(50.0), Second::Finishes, &mut events);
        // The first finger has had its say.
        contacts.motion(0, at(90.0), &mut events);
        contacts.up(0, &mut events);
        contacts.down(0, at(70.0), Second::Finishes, &mut events);
        contacts.up(1, &mut events);
        contacts.up(0, &mut events);
        assert_eq!(
            buttons(&events),
            [
                (10.0, true),
                (12.0, false),
                (50.0, true),
                (50.0, false),
                (70.0, true),
                (70.0, false)
            ]
        );
        assert!(contacts.is_empty());
    }

    #[test]
    fn a_second_finger_cancels_gestures_until_all_have_lifted() {
        let (mut contacts, mut events) = (Contacts::default(), Vec::new());
        contacts.down(0, at(10.0), Second::Cancels, &mut events);
        contacts.down(1, at(50.0), Second::Cancels, &mut events);
        contacts.up(0, &mut events);
        contacts.down(0, at(20.0), Second::Cancels, &mut events);
        contacts.up(0, &mut events);
        contacts.up(1, &mut events);
        assert_eq!(buttons(&events), [(10.0, true)]);
        contacts.down(0, at(30.0), Second::Cancels, &mut events);
        contacts.up(0, &mut events);
        assert_eq!(buttons(&events)[1..], [(30.0, true), (30.0, false)]);
    }

    #[test]
    fn a_held_finger_never_acts_after_its_field_is_gone() {
        for second in [Second::Finishes, Second::Cancels] {
            let (mut contacts, mut events) = (Contacts::default(), Vec::new());
            contacts.down(0, at(10.0), second, &mut events);
            contacts.suspend(&mut events);
            contacts.motion(0, at(11.0), &mut events);
            contacts.up(0, &mut events);
            assert_eq!(buttons(&events), [(10.0, true)]);
            contacts.down(0, at(20.0), second, &mut events);
            contacts.cancel(&mut events);
            contacts.up(0, &mut events);
            assert_eq!(buttons(&events)[1..], [(20.0, true)]);
            assert!(contacts.is_empty());
        }
    }
}
