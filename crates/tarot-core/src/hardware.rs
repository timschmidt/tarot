//! Physical button sequences, independent of a renderer or system service.
use std::{collections::BTreeMap, time::Duration};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Key {
    Power,
    VolumeUp,
    VolumeDown,
    Mute,
}
impl Key {
    /// Both pinned Smithay backends add XKB's eight-code offset to evdev codes.
    pub fn from_xkb(code: u32) -> Option<Self> {
        match code {
            124 => Some(Self::Power),
            123 => Some(Self::VolumeUp),
            122 => Some(Self::VolumeDown),
            121 => Some(Self::Mute),
            _ => None,
        }
    }
    pub fn action(self) -> Action {
        match self {
            Self::Power => Action::TogglePanel,
            Self::VolumeUp => Action::Volume(5),
            Self::VolumeDown => Action::Volume(-5),
            Self::Mute => Action::ToggleMute,
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    TogglePanel,
    Volume(i8),
    ToggleMute,
    /// Power and volume down, pressed together.
    Screenshot,
}

#[derive(Default)]
pub struct Buttons {
    // False means canceled until release, rather than a fresh press on resume.
    held: BTreeMap<(String, Key), bool>,
    repeating: Option<Key>,
    repeat_at: Option<Duration>,
    /// Whether power and volume down together take a picture now. While they do, each
    /// of the two waits a moment for the other, or until it is let go.
    pub chord: bool,
    waiting: Option<(String, Key, Duration)>,
}
impl Buttons {
    /// Two fingers never press at exactly the same time.
    const TOGETHER: Duration = Duration::from_millis(150);
    const HOLD: Duration = Duration::from_millis(400);
    const REPEAT: Duration = Duration::from_millis(150);

    pub fn event(
        &mut self,
        device: &str,
        key: Key,
        pressed: bool,
        now: Duration,
    ) -> Option<Action> {
        let id = (device.to_owned(), key);
        if !pressed {
            self.held.remove(&id);
            self.refresh_repeat(now);
            let let_go = self
                .waiting
                .take_if(|(owner, waiting, _)| owner == device && *waiting == key);
            return let_go.map(|(_, key, _)| key.action());
        }
        if self.held.contains_key(&id) || self.held.len() >= 64 || device.len() > 256 {
            return None;
        }
        self.held.insert(id, true);
        self.refresh_repeat(now);
        if self.chord && matches!(key, Key::Power | Key::VolumeDown) {
            match &self.waiting {
                Some((_, other, until)) if *other != key && now < *until => {
                    // Neither key does anything else until both are pressed anew.
                    self.cancel();
                    return Some(Action::Screenshot);
                }
                Some(_) => {}
                None => {
                    self.waiting = Some((device.to_owned(), key, now + Self::TOGETHER));
                    return None;
                }
            }
        }
        Some(key.action())
    }
    fn refresh_repeat(&mut self, now: Duration) {
        let up = self
            .held
            .iter()
            .any(|((_, k), active)| *active && *k == Key::VolumeUp);
        let down = self
            .held
            .iter()
            .any(|((_, k), active)| *active && *k == Key::VolumeDown);
        let next = match (up, down) {
            (true, false) => Some(Key::VolumeUp),
            (false, true) => Some(Key::VolumeDown),
            _ => None,
        };
        if next != self.repeating {
            self.repeating = next;
            self.repeat_at = next.map(|_| now + Self::HOLD);
        }
    }
    /// The action that is due by now: a key that waited, or a held volume key again.
    pub fn repeat(&mut self, now: Duration) -> Option<Action> {
        if let Some((_, key, _)) = self.waiting.take_if(|(_, _, until)| now >= *until) {
            return Some(key.action());
        }
        if !self.repeat_at.is_some_and(|d| now >= d) {
            return None;
        }
        // Never catch up with a burst after a stalled event loop or suspend.
        self.repeat_at = Some(now + Self::REPEAT);
        self.repeating.map(Key::action)
    }
    pub fn deadline(&self) -> Option<Duration> {
        let waiting = self.waiting.as_ref().map(|(_, _, until)| *until);
        waiting.into_iter().chain(self.repeat_at).min()
    }
    pub fn remove(&mut self, device: &str, now: Duration) {
        self.waiting.take_if(|(owner, _, _)| owner == device);
        self.held.retain(|(owner, _), _| owner != device);
        self.refresh_repeat(now);
    }
    pub fn cancel(&mut self) {
        self.held.values_mut().for_each(|active| *active = false);
        self.waiting = None;
        self.repeating = None;
        self.repeat_at = None;
    }
    pub fn cancel_volume(&mut self) {
        for ((_, key), active) in &mut self.held {
            if *key != Key::Power {
                *active = false;
            }
        }
        self.waiting.take_if(|(_, key, _)| *key != Key::Power);
        self.repeating = None;
        self.repeat_at = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }
    #[test]
    fn power_is_one_action_per_physical_sequence_even_across_cancel() {
        let mut b = Buttons::default();
        assert_eq!(Key::from_xkb(124), Some(Key::Power));
        assert_eq!(Key::from_xkb(38), None);
        assert_eq!(
            b.event("power", Key::Power, true, ms(0)),
            Some(Action::TogglePanel)
        );
        assert_eq!(b.event("power", Key::Power, true, ms(10)), None);
        assert_eq!(b.repeat(ms(5000)), None);
        b.cancel();
        assert_eq!(b.event("power", Key::Power, true, ms(6000)), None);
        assert_eq!(b.event("power", Key::Power, false, ms(6010)), None);
        assert_eq!(
            b.event("power", Key::Power, true, ms(6020)),
            Some(Action::TogglePanel)
        );
        b.remove("power", ms(6030));
        assert_eq!(b.event("power", Key::Power, false, ms(6040)), None);
    }
    #[test]
    fn power_and_volume_down_together_take_a_picture_and_do_nothing_else() {
        for (first, second) in [(Key::Power, Key::VolumeDown), (Key::VolumeDown, Key::Power)] {
            let mut b = Buttons {
                chord: true,
                ..Default::default()
            };
            assert_eq!(b.event("one", first, true, ms(0)), None);
            assert_eq!(b.deadline(), Some(ms(150)));
            assert_eq!(
                b.event("two", second, true, ms(149)),
                Some(Action::Screenshot)
            );
            assert_eq!(b.deadline(), None);
            assert_eq!(b.repeat(ms(5000)), None);
            assert_eq!(b.event("one", first, false, ms(5010)), None);
            assert_eq!(b.event("two", second, false, ms(5020)), None);
            // Pressed anew, each is itself again.
            assert_eq!(b.event("one", first, true, ms(6000)), None);
            assert_eq!(
                b.event("one", first, false, ms(6050)),
                Some(first.action()),
                "A short press acts when it ends"
            );
        }
    }
    #[test]
    fn one_key_alone_acts_after_a_moment_and_once() {
        let mut b = Buttons {
            chord: true,
            ..Default::default()
        };
        assert_eq!(b.event("k", Key::Power, true, ms(0)), None);
        assert_eq!(b.repeat(ms(149)), None);
        assert_eq!(b.repeat(ms(150)), Some(Action::TogglePanel));
        assert_eq!(b.event("k", Key::Power, false, ms(300)), None);
        assert_eq!(b.event("k", Key::VolumeDown, true, ms(400)), None);
        assert_eq!(b.repeat(ms(560)), Some(Action::Volume(-5)));
        assert_eq!(b.repeat(ms(799)), None);
        assert_eq!(b.repeat(ms(800)), Some(Action::Volume(-5)));
        // Too late for a picture: power is power.
        assert_eq!(b.event("k", Key::Power, true, ms(810)), None);
        assert_eq!(b.repeat(ms(960)), Some(Action::TogglePanel));
        assert_eq!(
            b.event("k", Key::VolumeUp, true, ms(1000)),
            Some(Action::Volume(5)),
            "Volume up never waits"
        );
        // A lost keyboard or another session forgets a waiting key.
        b.cancel();
        assert_eq!(b.event("m", Key::Power, true, ms(2000)), None);
        b.remove("m", ms(2010));
        assert_eq!((b.deadline(), b.repeat(ms(3000))), (None, None));
    }
    #[test]
    fn volume_repeat_stops_on_opposition_removal_and_canceled_holds() {
        let mut b = Buttons::default();
        assert_eq!(
            b.event("volume", Key::VolumeUp, true, ms(0)),
            Some(Action::Volume(5))
        );
        assert_eq!(b.repeat(ms(399)), None);
        assert_eq!(b.repeat(ms(400)), Some(Action::Volume(5)));
        assert_eq!(b.repeat(ms(5000)), Some(Action::Volume(5)));
        assert_eq!(b.repeat(ms(5000)), None);
        b.event("volume", Key::VolumeDown, true, ms(5010));
        assert_eq!(b.repeat(ms(9000)), None);
        b.event("volume", Key::VolumeDown, false, ms(9010));
        assert_eq!(b.repeat(ms(9410)), Some(Action::Volume(5)));
        b.cancel_volume();
        assert_eq!(b.event("volume", Key::VolumeUp, true, ms(9500)), None);
        b.remove("volume", ms(9600));
        assert_eq!(b.repeat(ms(20000)), None);
    }
}
