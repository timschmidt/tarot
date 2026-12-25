//! The programmable key, the phone's lights and its flashlight: what a phone has, what
//! the person chose, and how presses of the key become gestures.
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, time::Duration};

/// What a gesture on the programmable key does.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum KeyAction {
    #[default]
    Nothing,
    Flashlight,
    Camera,
    PlayPause,
    /// Silent, or back to full sound and vibration.
    Silent,
    Lock,
}

impl KeyAction {
    pub const ALL: [Self; 6] = [
        Self::Nothing,
        Self::Flashlight,
        Self::Camera,
        Self::PlayPause,
        Self::Silent,
        Self::Lock,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Nothing => "Nothing",
            Self::Flashlight => "Flashlight",
            Self::Camera => "Camera",
            Self::PlayPause => "Play or pause",
            Self::Silent => "Silent",
            Self::Lock => "Lock",
        }
    }

    /// Allowed while the phone is locked: nothing here shows or opens anything private.
    pub fn while_locked(self) -> bool {
        matches!(self, Self::Flashlight | Self::PlayPause | Self::Silent)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub enum Gesture {
    Press,
    DoublePress,
    LongPress,
}

impl Gesture {
    pub const ALL: [Self; 3] = [Self::Press, Self::DoublePress, Self::LongPress];

    pub fn label(self) -> &'static str {
        match self {
            Self::Press => "Press",
            Self::DoublePress => "Double press",
            Self::LongPress => "Hold",
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct KeySettings {
    pub press: KeyAction,
    pub double_press: KeyAction,
    pub long_press: KeyAction,
}

impl Default for KeySettings {
    fn default() -> Self {
        Self {
            press: KeyAction::Flashlight,
            double_press: KeyAction::Camera,
            long_press: KeyAction::Silent,
        }
    }
}

impl KeySettings {
    pub fn action(&self, gesture: Gesture) -> KeyAction {
        match gesture {
            Gesture::Press => self.press,
            Gesture::DoublePress => self.double_press,
            Gesture::LongPress => self.long_press,
        }
    }

    fn set(&mut self, gesture: Gesture, action: KeyAction) {
        match gesture {
            Gesture::Press => self.press = action,
            Gesture::DoublePress => self.double_press = action,
            Gesture::LongPress => self.long_press = action,
        }
    }
}

/// When one of the phone's other lights is lit.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum LampMode {
    #[default]
    Off,
    /// While notifications wait to be seen.
    Notifications,
    Charging,
    On,
}

impl LampMode {
    pub const ALL: [Self; 4] = [Self::Off, Self::Notifications, Self::Charging, Self::On];

    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::Notifications => "Notifications",
            Self::Charging => "While charging",
            Self::On => "On",
        }
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    pub key: KeySettings,
    /// The notification light blinks for waiting notifications.
    pub notification_light: bool,
    /// The notification light shows charging: amber, then green when full.
    pub charging_light: bool,
    /// Other lights, by the name the device profile gives them.
    pub lamps: BTreeMap<String, LampMode>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            key: KeySettings::default(),
            notification_light: true,
            charging_light: true,
            lamps: BTreeMap::new(),
        }
    }
}

/// What this phone has, of what its device profile names.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Capabilities {
    pub programmable_key: bool,
    pub flashlight: bool,
    pub notification_light: bool,
    /// Other lights: the name and how it is shown.
    pub lamps: Vec<(String, String)>,
    /// Named by the profile and not found on the phone, as they are shown.
    pub missing: Vec<String>,
}

impl Capabilities {
    pub fn any(&self) -> bool {
        self.programmable_key
            || self.flashlight
            || self.notification_light
            || !self.lamps.is_empty()
            || !self.missing.is_empty()
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Snapshot {
    pub settings: Settings,
    pub capabilities: Capabilities,
    pub flashlight_on: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Change {
    Key(Gesture, KeyAction),
    NotificationLight(bool),
    ChargingLight(bool),
    Lamp(String, LampMode),
    Flashlight(bool),
}

impl Snapshot {
    /// Apply a change; true when the settings changed and should be kept.
    pub fn change(&mut self, change: Change) -> bool {
        let before = self.settings.clone();
        match change {
            Change::Key(gesture, action) => self.settings.key.set(gesture, action),
            Change::NotificationLight(on) => self.settings.notification_light = on,
            Change::ChargingLight(on) => self.settings.charging_light = on,
            Change::Lamp(name, mode) => {
                if self
                    .capabilities
                    .lamps
                    .iter()
                    .any(|(lamp, _)| *lamp == name)
                {
                    self.settings.lamps.insert(name, mode);
                }
            }
            Change::Flashlight(on) => self.flashlight_on = on && self.capabilities.flashlight,
        }
        self.settings != before
    }
}

/// What the lights should show, given what is going on. Red, green, blue and each
/// other light from 0 to 255.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Lights {
    pub notification: Option<[u8; 3]>,
    pub lamps: BTreeMap<String, u8>,
}

/// The lights for this moment. Notifications show only while the panel is off, as a
/// glance from across the room; charging shows at any time.
pub fn lights(
    settings: &Settings,
    capabilities: &Capabilities,
    waiting: bool,
    charging: Option<bool>,
    panel_off: bool,
) -> Lights {
    let mut lights = Lights::default();
    if capabilities.notification_light {
        let shown = if settings.notification_light && waiting && panel_off {
            [0, 90, 255]
        } else if settings.charging_light && charging == Some(true) {
            [255, 100, 0]
        } else if settings.charging_light && charging == Some(false) {
            // Full and still plugged in.
            [0, 255, 0]
        } else {
            [0, 0, 0]
        };
        lights.notification = Some(shown);
    }
    for (name, _) in &capabilities.lamps {
        let lit = match settings.lamps.get(name).copied().unwrap_or_default() {
            LampMode::Off => false,
            LampMode::Notifications => waiting && panel_off,
            LampMode::Charging => charging.is_some(),
            LampMode::On => true,
        };
        lights.lamps.insert(name.clone(), if lit { 255 } else { 0 });
    }
    lights
}

/// KEY_PROG1, which phones with a programmable key send, with XKB's offset of eight.
pub fn is_programmable_key(xkb_code: u32) -> bool {
    xkb_code == 148 + 8
}

/// KEY_LIGHTS_TOGGLE, which a phone sends for a flashlight gesture (the Jelly
/// Star's open sensor hub firmware, on a double chop), with XKB's offset.
pub fn is_flashlight_gesture_key(xkb_code: u32) -> bool {
    xkb_code == 0x21e + 8
}

/// Turns the programmable key's presses and releases into gestures.
#[derive(Debug, Default)]
pub struct Clicks {
    down: Option<Duration>,
    held_fired: bool,
    /// A press finished here, which may yet become a double press.
    pending: Option<Duration>,
}

impl Clicks {
    pub const LONG: Duration = Duration::from_millis(600);
    pub const DOUBLE: Duration = Duration::from_millis(350);

    /// A press or release. A double press is waited for only when it does something,
    /// so that a single press is otherwise immediate.
    pub fn event(&mut self, pressed: bool, now: Duration, double_wanted: bool) -> Option<Gesture> {
        if pressed {
            if self.down.is_none() {
                self.down = Some(now);
                self.held_fired = false;
            }
            return None;
        }
        let down = self.down.take()?;
        if self.held_fired || now.saturating_sub(down) >= Self::LONG {
            let fired = self.held_fired;
            self.held_fired = false;
            self.pending = None;
            return (!fired).then_some(Gesture::LongPress);
        }
        if self.pending.take().is_some() {
            return Some(Gesture::DoublePress);
        }
        if double_wanted {
            self.pending = Some(now);
            None
        } else {
            Some(Gesture::Press)
        }
    }

    /// Time passing: a hold becomes a long press as soon as it is long enough, and a
    /// single press is known once no second one followed.
    pub fn tick(&mut self, now: Duration) -> Option<Gesture> {
        if let Some(down) = self.down
            && !self.held_fired
            && now.saturating_sub(down) >= Self::LONG
        {
            self.held_fired = true;
            self.pending = None;
            return Some(Gesture::LongPress);
        }
        if self.down.is_none()
            && let Some(at) = self.pending
            && now.saturating_sub(at) >= Self::DOUBLE
        {
            self.pending = None;
            return Some(Gesture::Press);
        }
        None
    }

    /// When the next gesture could be known without another press or release.
    pub fn deadline(&self) -> Option<Duration> {
        match (self.down, self.pending) {
            (Some(down), _) if !self.held_fired => Some(down + Self::LONG),
            (None, Some(at)) => Some(at + Self::DOUBLE),
            _ => None,
        }
    }

    /// Whether the host should tick soon.
    pub fn waiting(&self) -> bool {
        self.down.is_some() || self.pending.is_some()
    }

    pub fn cancel(&mut self) {
        *self = Self::default();
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn flashlight_gesture_key_is_lights_toggle() {
        assert!(super::is_flashlight_gesture_key(0x21e + 8));
        assert!(!super::is_flashlight_gesture_key(148 + 8));
    }

    use super::*;

    fn ms(value: u64) -> Duration {
        Duration::from_millis(value)
    }

    #[test]
    fn presses_become_gestures() {
        let mut clicks = Clicks::default();
        // Without a double-press action a press is immediate.
        assert_eq!(clicks.event(true, ms(0), false), None);
        assert_eq!(clicks.event(false, ms(80), false), Some(Gesture::Press));
        // With one, a single press waits to be sure.
        clicks.event(true, ms(1000), true);
        assert_eq!(clicks.event(false, ms(1080), true), None);
        assert_eq!(clicks.tick(ms(1200)), None);
        assert_eq!(clicks.tick(ms(1440)), Some(Gesture::Press));
        // Two quick presses.
        clicks.event(true, ms(2000), true);
        clicks.event(false, ms(2080), true);
        clicks.event(true, ms(2200), true);
        assert_eq!(
            clicks.event(false, ms(2280), true),
            Some(Gesture::DoublePress)
        );
        assert_eq!(clicks.tick(ms(3000)), None);
        // A hold fires while still held, and its release adds nothing.
        clicks.event(true, ms(4000), true);
        assert_eq!(clicks.tick(ms(4300)), None);
        assert_eq!(clicks.tick(ms(4600)), Some(Gesture::LongPress));
        assert_eq!(clicks.event(false, ms(5000), true), None);
        assert!(!clicks.waiting());
    }

    #[test]
    fn lights_follow_what_is_going_on() {
        let capabilities = Capabilities {
            notification_light: true,
            lamps: vec![("belt".into(), "Lamp belt".into())],
            ..Capabilities::default()
        };
        let mut settings = Settings::default();
        assert_eq!(
            lights(&settings, &capabilities, true, None, true).notification,
            Some([0, 90, 255])
        );
        // With the panel on, the person sees the notification already.
        assert_eq!(
            lights(&settings, &capabilities, true, None, false).notification,
            Some([0, 0, 0])
        );
        assert_eq!(
            lights(&settings, &capabilities, false, Some(true), false).notification,
            Some([255, 100, 0])
        );
        assert_eq!(
            lights(&settings, &capabilities, false, Some(false), false).notification,
            Some([0, 255, 0])
        );
        settings.charging_light = false;
        assert_eq!(
            lights(&settings, &capabilities, false, Some(true), true).notification,
            Some([0, 0, 0])
        );
        settings.lamps.insert("belt".into(), LampMode::On);
        assert_eq!(
            lights(&settings, &capabilities, false, None, false).lamps["belt"],
            255
        );
    }

    #[test]
    fn changes_respect_what_the_phone_has() {
        let mut snapshot = Snapshot::default();
        assert!(!snapshot.change(Change::Lamp("belt".into(), LampMode::On)));
        assert!(snapshot.change(Change::Key(Gesture::LongPress, KeyAction::Lock)));
        assert_eq!(
            snapshot.settings.key.action(Gesture::LongPress),
            KeyAction::Lock
        );
        snapshot.change(Change::Flashlight(true));
        assert!(!snapshot.flashlight_on);
        let saved = serde_json::to_string(&snapshot.settings).unwrap();
        assert_eq!(
            serde_json::from_str::<Settings>(&saved).unwrap(),
            snapshot.settings
        );
    }
}
