//! The programmable key's gestures, the flashlight and the phone's lights. The key's
//! presses come from the hardware-key path; the lights follow notifications, charging
//! and the panel, and are set through logind, which lets the session's user do it.
use crate::Compositor;
use std::{path::PathBuf, sync::mpsc, time::Duration};
use tarot_core::{
    Command,
    buttons_lights::{self, Capabilities, Change, Clicks, KeyAction, Lights},
    idle::Phase,
    power::ChargeState,
    session::LockPhase,
};

#[derive(Default)]
pub struct State {
    pub programmable_key: bool,
    clicks: Clicks,
    flashlight: Option<PathBuf>,
    notification: Option<[String; 3]>,
    leds: Option<mpsc::Sender<(String, u8)>>,
    shown: Option<Lights>,
}

/// LEDs are set from their own thread: logind is a round trip away.
fn led_worker() -> Option<mpsc::Sender<(String, u8)>> {
    let (sender, receiver) = mpsc::channel::<(String, u8)>();
    std::thread::Builder::new()
        .name("tarot-leds".into())
        .spawn(move || {
            let Ok(bus) = zbus::blocking::Connection::system() else {
                return;
            };
            let Ok(session) = zbus::blocking::Proxy::new(
                &bus,
                "org.freedesktop.login1",
                "/org/freedesktop/login1/session/self",
                "org.freedesktop.login1.Session",
            ) else {
                return;
            };
            for (name, value) in receiver {
                // Some LEDs have one step, some 255: scale to the LED's own range.
                let maximum: u32 =
                    std::fs::read_to_string(format!("/sys/class/leds/{name}/max_brightness"))
                        .ok()
                        .and_then(|text| text.trim().parse().ok())
                        .unwrap_or(255);
                let level = (u32::from(value) * maximum).div_ceil(255);
                if let Err(error) =
                    session.call::<_, _, ()>("SetBrightness", &("leds", name.as_str(), level))
                {
                    eprintln!("tarot: light {name}: {error}");
                }
            }
        })
        .ok()?;
    Some(sender)
}

impl State {
    /// From the device profile's options; the lights' names are already checked.
    pub fn new(
        programmable_key: bool,
        flashlight: Option<PathBuf>,
        notification: Option<&str>,
        lamps: &[String],
    ) -> (Self, Capabilities) {
        let notification = notification
            .map(|names| names.split(',').map(str::to_owned).collect::<Vec<_>>())
            .and_then(|names| <[String; 3]>::try_from(names).ok());
        let lamps: Vec<(String, String)> = lamps
            .iter()
            .filter_map(|light| light.split_once('='))
            .map(|(name, label)| (name.to_owned(), label.to_owned()))
            .collect();
        let capabilities = Capabilities {
            programmable_key,
            flashlight: flashlight.is_some(),
            notification_light: notification.is_some(),
            lamps,
            missing: Vec::new(),
        };
        let leds = (capabilities.notification_light || !capabilities.lamps.is_empty())
            .then(led_worker)
            .flatten();
        (
            Self {
                programmable_key,
                clicks: Clicks::default(),
                flashlight,
                notification,
                leds,
                shown: None,
            },
            capabilities,
        )
    }

    pub fn deadline(&self) -> Option<Duration> {
        self.clicks.deadline()
    }
}

impl Compositor {
    fn locked(&self) -> bool {
        self.protection.gate.phase != LockPhase::Unlocked
    }

    /// A press or release of the programmable key.
    pub fn programmable_key(&mut self, pressed: bool) {
        let now = self.start_time.elapsed();
        let double = self.shell.buttons_lights.settings.key.double_press != KeyAction::Nothing;
        if let Some(gesture) = self.buttons_lights.clicks.event(pressed, now, double) {
            self.key_gesture(gesture);
        }
    }

    /// The few commands the key may give while locked. They go to the shell model
    /// directly: the general path refuses everything while the session is protected.
    fn apply_while_locked(&mut self, command: Command) {
        let effects = self.shell.apply(command);
        self.apply_effects(effects);
    }

    /// A flashlight gesture the phone recognised itself (a double chop on the
    /// Jelly Star's sensor hub): toggle the flashlight, locked or not.
    pub fn flashlight_gesture(&mut self) {
        if !self.shell.buttons_lights.capabilities.flashlight {
            return;
        }
        let on = !self.shell.buttons_lights.flashlight_on;
        self.apply_while_locked(Command::ButtonsLights(Change::Flashlight(on)));
    }

    fn key_gesture(&mut self, gesture: buttons_lights::Gesture) {
        let action = self.shell.buttons_lights.settings.key.action(gesture);
        if self.locked() && !action.while_locked() {
            return;
        }
        match action {
            KeyAction::Nothing => {}
            KeyAction::Flashlight => {
                let on = !self.shell.buttons_lights.flashlight_on;
                self.apply_while_locked(Command::ButtonsLights(Change::Flashlight(on)));
            }
            KeyAction::Camera => {
                self.idle_activity();
                self.apply_command(Command::Launch("org.tarot.Camera.desktop".into()));
            }
            KeyAction::PlayPause => {
                if let Some(control) = self.shell.media.key(tarot_core::media::Action::PlayPause) {
                    self.media_control(control);
                }
            }
            KeyAction::Silent => {
                use tarot_core::feedback::{Profile, UiAction};
                let feedback = &self.shell.feedback;
                let profile = if feedback.profile == Some(Profile::Silent) {
                    Profile::Full
                } else {
                    Profile::Silent
                };
                let epoch = feedback.epoch;
                self.apply_while_locked(Command::Feedback(UiAction::Profile { epoch, profile }));
            }
            KeyAction::Lock => self.apply_command(Command::Lock),
        }
        self.ui_dirty = true;
        self.redraw = true;
    }

    /// Time passing for the key, and the lights brought up to date.
    pub fn buttons_lights_tick(&mut self) {
        let now = self.start_time.elapsed();
        if let Some(gesture) = self.buttons_lights.clicks.tick(now) {
            self.key_gesture(gesture);
        }
        self.refresh_lights();
    }

    /// Bring the lights up to date; cheap when nothing changed.
    pub fn refresh_lights(&mut self) {
        let Some(leds) = &self.buttons_lights.leds else {
            return;
        };
        let snapshot = &self.shell.buttons_lights;
        let charging = match self.shell.power.battery.state {
            ChargeState::Charging => Some(true),
            ChargeState::Full => Some(false),
            _ => None,
        };
        let panel_off = self
            .idle
            .policy
            .as_ref()
            .is_some_and(|policy| policy.phase == Phase::Off);
        let waiting = !self.shell.notifications.items.is_empty();
        let lights = buttons_lights::lights(
            &snapshot.settings,
            &snapshot.capabilities,
            waiting,
            charging,
            panel_off,
        );
        let before = self.buttons_lights.shown.take().unwrap_or_default();
        if let (Some(names), Some(color)) = (&self.buttons_lights.notification, lights.notification)
        {
            for (at, name) in names.iter().enumerate() {
                if before.notification.map(|old| old[at]) != Some(color[at]) {
                    let _ = leds.send((name.clone(), color[at]));
                }
            }
        }
        for (name, value) in &lights.lamps {
            if before.lamps.get(name) != Some(value) {
                let _ = leds.send((name.clone(), *value));
            }
        }
        self.buttons_lights.shown = Some(lights);
    }

    /// Switch the flashlight with the device's program; it reports nothing back.
    pub fn switch_flashlight(&mut self, on: bool) {
        let Some(program) = &self.buttons_lights.flashlight else {
            return;
        };
        match std::process::Command::new(program)
            .arg(if on { "on" } else { "off" })
            .spawn()
        {
            Ok(mut child) => {
                std::thread::spawn(move || child.wait());
            }
            Err(error) => {
                eprintln!("tarot: flashlight: {error}");
                self.shell.buttons_lights.flashlight_on = false;
            }
        }
    }
}
