//! Carrying a dragged item to another card. One card fills the screen, so the held finger
//! reaches the others by resting: on the gesture strip to see the cards, at a side of the
//! card view to move along it, on a card to open it. A finger that keeps moving changes nothing.
use crate::{Command, Layout, ShellModel, View, WindowId, motion::Presentation};
use std::time::Duration;

/// How long the finger rests before the card view opens or moves on.
pub const REST: Duration = Duration::from_millis(400);
/// Longer on a card: it is easily crossed on the way to another one.
pub const OPEN: Duration = Duration::from_millis(700);
/// A finger that went further than this was not resting.
const MOVED: f32 = 12.0;
/// The width at each side that moves the card view, as when a card is rearranged.
const SIDE: f32 = 28.0;

#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize)]
pub enum Place {
    Strip,
    Side(i32),
    Card(WindowId),
}

impl Place {
    fn at(
        (x, y): (f32, f32),
        layout: Layout,
        model: &ShellModel,
        presentation: &Presentation,
    ) -> Option<Self> {
        if model.system_menu_open || model.notifications_open || model.card_menu_open {
            return None;
        }
        match model.view {
            View::App(_) => layout.gesture().contains(x, y).then_some(Self::Strip),
            View::Overview if layout.content().contains(x, y) => {
                let selected = model
                    .cards
                    .iter()
                    .position(|card| Some(card.id) == model.selected)?;
                if x < SIDE && selected > 0 {
                    Some(Self::Side(-1))
                } else if x > layout.width - SIDE && selected + 1 < model.cards.len() {
                    Some(Self::Side(1))
                } else {
                    presentation
                        .card_at(x, y, model.selected)
                        .filter(|id| model.cards.iter().any(|c| c.id == *id && !c.closing))
                        .map(Self::Card)
                }
            }
            _ => None,
        }
    }

    fn rest(self) -> Duration {
        match self {
            Self::Card(_) => OPEN,
            _ => REST,
        }
    }

    fn command(self) -> Command {
        match self {
            Self::Strip => Command::Overview,
            Self::Side(step) => Command::BrowseCards(step),
            Self::Card(id) => Command::Activate(id),
        }
    }
}

/// Where the finger rests, and since when.
#[derive(Clone, Copy, Debug, Default)]
pub struct Rest {
    place: Option<(Place, Duration)>,
    from: (f32, f32),
}

impl Rest {
    /// Follow the finger. Returns what a long enough rest does.
    pub fn follow(
        &mut self,
        position: (f32, f32),
        now: Duration,
        layout: Layout,
        model: &ShellModel,
        presentation: &Presentation,
    ) -> Option<Command> {
        let place = Place::at(position, layout, model, presentation);
        let (dx, dy) = (position.0 - self.from.0, position.1 - self.from.1);
        if self.place() != place || dx.hypot(dy) > MOVED {
            self.place = place.map(|place| (place, now));
            self.from = position;
        }
        let (place, since) = self.place?;
        if now.saturating_sub(since) < place.rest() {
            return None;
        }
        // Staying at a side moves on again after another rest.
        self.place = Some((place, now));
        Some(place.command())
    }

    /// When to look again although the finger does not move.
    pub fn due(&self) -> Option<Duration> {
        self.place.map(|(place, since)| since + place.rest())
    }

    pub fn place(&self) -> Option<Place> {
        self.place.map(|(place, _)| place)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(value: u64) -> Duration {
        Duration::from_millis(value)
    }

    #[test]
    fn a_resting_finger_reaches_every_card_and_a_moving_one_changes_nothing() {
        let layout = Layout {
            width: 360.0,
            height: 720.0,
            notification_height: 0.0,
            keyboard_height: 0.0,
        };
        let mut model = ShellModel::default();
        for id in 1..=3 {
            model.add_window(WindowId(id), id.to_string(), "test".into());
        }
        assert_eq!(model.view, View::App(WindowId(3)));
        let mut rest = Rest::default();
        let mut at = |model: &ShellModel, x: f32, y: f32, now: u64| {
            let shown = Presentation::settled(model, layout);
            let command = rest.follow((x, y), ms(now), layout, model, &shown);
            (command, rest.due())
        };
        // Inside the app the finger belongs to the app, however long it rests.
        assert_eq!(at(&model, 100.0, 300.0, 0), (None, None));
        assert_eq!(at(&model, 100.0, 300.0, 5000), (None, None));
        let strip = layout.gesture().y + 5.0;
        assert_eq!(at(&model, 100.0, strip, 5000), (None, Some(ms(5400))));
        assert_eq!(at(&model, 105.0, strip, 5399).0, None);
        // Leaving the strip starts the rest again.
        assert_eq!(at(&model, 200.0, 300.0, 5399), (None, None));
        assert_eq!(at(&model, 200.0, strip, 5500).0, None);
        // Neither does a slow slide along it count as resting.
        assert_eq!(at(&model, 220.0, strip, 5901).0, None);
        assert_eq!(at(&model, 220.0, strip, 6301).0, Some(Command::Overview));
        model.apply(Command::Overview);
        // Still on the strip: nothing more happens there.
        assert_eq!(at(&model, 200.0, strip, 9000), (None, None));
        assert_eq!(at(&model, 5.0, 300.0, 9000).0, None);
        let step = at(&model, 5.0, 300.0, 9400).0;
        assert_eq!(step, Some(Command::BrowseCards(-1)));
        model.apply(step.unwrap());
        let step = at(&model, 5.0, 300.0, 9800).0;
        assert_eq!(step, Some(Command::BrowseCards(-1)));
        model.apply(step.unwrap());
        // The first card: its side has nowhere further to go.
        assert_eq!(model.selected, Some(WindowId(1)));
        assert_ne!(
            at(&model, 5.0, 300.0, 11000).0,
            Some(Command::BrowseCards(-1))
        );
        assert_eq!(at(&model, 180.0, 300.0, 12000).0, None);
        assert_eq!(at(&model, 185.0, 305.0, 12699).0, None);
        assert_eq!(
            at(&model, 185.0, 305.0, 12700).0,
            Some(Command::Activate(WindowId(1)))
        );
        // A menu over the cards takes the rest away.
        model.apply(Command::SystemMenuOpen(true));
        assert_eq!(at(&model, 190.0, 310.0, 20000), (None, None));
    }
}
