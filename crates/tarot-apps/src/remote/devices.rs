//! The devices the app knows, and the buttons of their remotes.
use super::signal::Signal;
use anyhow::{Result, ensure};
use flate2::read::GzDecoder;
use serde::{Deserialize, Serialize};
use std::io::Read;

static LIST: &[u8] = include_bytes!("../../assets/remotes.txt.gz");

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Button {
    pub name: String,
    pub signal: Signal,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
pub struct Device {
    pub kind: String,
    pub brand: String,
    pub model: String,
    pub buttons: Vec<Button>,
}

/// What a button does, for buttons that remotes agree on.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum Role {
    Power,
    Input,
    Mute,
    VolumeUp,
    VolumeDown,
    ChannelUp,
    ChannelDown,
    Up,
    Down,
    Left,
    Right,
    Ok,
    Back,
    Home,
    Menu,
    Info,
    Play,
    Pause,
    Stop,
    Next,
    Previous,
    Rewind,
    Forward,
    Digit(u8),
}

impl Role {
    pub fn of(name: &str) -> Option<Self> {
        let name = name.to_lowercase();
        // "Vol +", "VOL_UP" and "volume+" are one; "ch-" must keep its sign.
        let name: String = name
            .chars()
            .filter(|part| !" _-.".contains(*part) || (*part == '-' && name.ends_with('-')))
            .collect();
        Some(match name.as_str() {
            "power" | "pwr" | "onoff" | "on/off" | "powertoggle" | "standby" | "poweronoff"
            | "power/standby" => Self::Power,
            "input" | "source" | "inputs" | "inputsource" | "tv/video" | "tv/av" | "av"
            | "sourceinput" => Self::Input,
            "mute" | "muting" | "volmute" => Self::Mute,
            "volup" | "vol+" | "volumeup" | "volume+" | "v+" => Self::VolumeUp,
            "voldn" | "voldown" | "vol-" | "volumedown" | "volume-" | "volumedn" | "v-" => {
                Self::VolumeDown
            }
            "chnext" | "ch+" | "chup" | "channelup" | "channel+" | "programup" | "prog+" | "p+"
            | "pr+" | "pageup" => Self::ChannelUp,
            "chprev" | "ch-" | "chdown" | "chdn" | "channeldown" | "channel-" | "programdown"
            | "prog-" | "p-" | "pr-" | "pagedown" => Self::ChannelDown,
            "up" | "uparrow" | "arrowup" | "cursorup" | "dpadup" | "navup" | "navigateup" => {
                Self::Up
            }
            "down" | "dn" | "downarrow" | "dnarrow" | "arrowdown" | "cursordown" | "dpaddown"
            | "navdown" => Self::Down,
            "left" | "leftarrow" | "arrowleft" | "cursorleft" | "dpadleft" | "navleft" => {
                Self::Left
            }
            "right" | "rightarrow" | "arrowright" | "cursorright" | "dpadright" | "navright" => {
                Self::Right
            }
            "ok" | "enter" | "select" | "center" | "okenter" | "ok/enter" | "menuselect"
            | "cursorenter" => Self::Ok,
            "back" | "return" | "backreturn" | "exit" => Self::Back,
            "home" | "smart" | "smarthub" => Self::Home,
            "menu" | "settings" | "setup" | "options" | "tools" => Self::Menu,
            "info" | "display" | "guide" => Self::Info,
            "play" | "playpause" | "play/pause" => Self::Play,
            "pause" => Self::Pause,
            "stop" => Self::Stop,
            "next" | "skipforward" | "skip+" | "ftrk" | "nexttrack" => Self::Next,
            "prev" | "previous" | "skipback" | "skip-" | "rtrk" | "prevtrack" => Self::Previous,
            "rew" | "rewind" | "fastback" | "rev" => Self::Rewind,
            "ffwd" | "fwd" | "forward" | "fastforward" | "fastfo" | "ff" => Self::Forward,
            digit => {
                let digit = digit.strip_prefix("num").unwrap_or(digit);
                match digit.as_bytes() {
                    [digit @ b'0'..=b'9'] => Self::Digit(digit - b'0'),
                    _ => return None,
                }
            }
        })
    }
}

impl Device {
    pub fn find(&self, role: Role) -> Option<&Button> {
        self.buttons
            .iter()
            .find(|button| Role::of(&button.name) == Some(role))
    }

    /// The button to try first: it shows at once whether the device listens.
    pub fn probe(&self) -> Option<&Button> {
        let starts = |words: &[&str]| {
            self.buttons.iter().find(|button| {
                let name = button.name.to_lowercase();
                words.iter().any(|word| name.starts_with(word))
            })
        };
        self.find(Role::Power)
            .or_else(|| starts(&["power", "off", "on", "shutter", "start"]))
            .or(self.buttons.first())
    }
}

/// Every device there is. Reading the list takes a moment, so not while drawing.
pub fn all() -> Vec<Device> {
    let mut text = String::new();
    GzDecoder::new(LIST)
        .read_to_string(&mut text)
        .expect("the bundled list");
    let mut devices: Vec<Device> = Vec::new();
    for line in text.lines() {
        if let Some(title) = line.strip_prefix('@') {
            let mut parts = title.split('\t').map(str::to_owned);
            let mut next = || parts.next().unwrap_or_default();
            devices.push(Device {
                kind: next(),
                brand: next(),
                model: next(),
                buttons: Vec::new(),
            });
        } else if let (Some(device), Some(button)) = (devices.last_mut(), button(line)) {
            device.buttons.push(button);
        }
    }
    devices
}

fn button(line: &str) -> Option<Button> {
    let parts: Vec<&str> = line.split('\t').collect();
    let signal = match parts[..] {
        [_, "raw", carrier, levels, order] => {
            let levels: Vec<u32> = levels
                .split(' ')
                .map(|level| level.parse().ok())
                .collect::<Option<_>>()?;
            let time = |digit: char| levels.get(digit.to_digit(36)? as usize).copied();
            Signal::recorded(
                carrier.parse().ok()?,
                order.chars().map(time).collect::<Option<_>>()?,
            )
        }
        [_, protocol, address, command] => Signal::coded(protocol, address, command),
        _ => None,
    };
    Some(Button {
        name: parts[0].replace('_', " ").trim().to_owned(),
        signal: signal?,
    })
}

/// Read a remote from a file in the Flipper's format, as people share them.
pub fn import(text: &str) -> Result<Vec<Button>> {
    ensure!(
        text.trim_start_matches('\u{feff}')
            .starts_with("Filetype: IR"),
        "This is not a file of infrared signals"
    );
    let mut buttons = Vec::new();
    let mut fields: Vec<(&str, &str)> = Vec::new();
    for line in text.lines().chain(["name: "]) {
        let Some((key, value)) = line.split_once(':').filter(|_| !line.starts_with('#')) else {
            continue;
        };
        if key == "name" {
            buttons.extend(shared(&fields));
            fields.clear();
        }
        fields.push((key.trim(), value.trim()));
    }
    ensure!(
        !buttons.is_empty(),
        "The file has no signals that can be sent"
    );
    Ok(buttons)
}

fn shared(fields: &[(&str, &str)]) -> Option<Button> {
    let field = |key: &str| {
        fields
            .iter()
            .find(|field| field.0 == key)
            .map(|field| field.1)
    };
    let signal = match field("type")? {
        "parsed" => {
            // Bytes, the lowest first.
            let number = |key: &str| Some(field(key)?.split_whitespace().rev().collect::<String>());
            Signal::coded(field("protocol")?, &number("address")?, &number("command")?)
        }
        "raw" => {
            let times = field("data")?
                .split_whitespace()
                .map(|time| time.parse().ok());
            Signal::recorded(
                field("frequency")?.parse().ok()?,
                times.collect::<Option<_>>()?,
            )
        }
        _ => None,
    };
    let name = field("name").filter(|name| !name.is_empty())?;
    Some(Button {
        name: name.replace('_', " "),
        signal: signal?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_whole_list_is_read_and_every_signal_can_be_sent() {
        let devices = all();
        assert!(devices.len() > 1500, "{}", devices.len());
        let mut buttons = 0;
        for device in &devices {
            assert!(
                !device.kind.is_empty() && !device.brand.is_empty() && !device.model.is_empty()
            );
            assert!(device.probe().is_some(), "{device:?}");
            for button in &device.buttons {
                buttons += 1;
                for frame in button.signal.flashes(1).frames {
                    let total: u32 = frame.times.iter().sum();
                    assert!(
                        frame.times.len() % 2 == 1 && frame.times.len() < 1024 && total < 500_000,
                        "{button:?}"
                    );
                    assert!(frame.times.iter().all(|time| *time > 0));
                }
            }
        }
        let mut text = String::new();
        GzDecoder::new(LIST).read_to_string(&mut text).unwrap();
        let lines = text
            .lines()
            .skip(1)
            .filter(|line| !line.starts_with('@'))
            .count();
        assert_eq!(buttons, lines, "some buttons were not understood");
        let tvs = devices.iter().filter(|device| device.kind == "TV");
        let ready = tvs
            .clone()
            .filter(|device| device.find(Role::Power).is_some());
        assert!(ready.count() * 10 > tvs.count() * 8);
    }

    #[test]
    fn devices_missing_from_the_irdb_are_listed() {
        let capsule = all()
            .into_iter()
            .find(|device| device.brand == "Anker" && device.model == "Nebula Capsule II")
            .expect("Tarot's own addition");
        assert_eq!(capsule.kind, "Projector");
        assert_eq!(
            capsule.find(Role::Home).map(|button| &button.signal),
            Signal::coded("NEC", "8", "c").as_ref()
        );
        assert!(capsule.find(Role::VolumeUp).is_some() && capsule.find(Role::Ok).is_some());
        // Not on the stock remote tables; the light engine reads it itself.
        let bluetooth = capsule
            .buttons
            .iter()
            .find(|button| button.name == "Bluetooth");
        assert_eq!(
            bluetooth.map(|button| &button.signal),
            Signal::coded("NEC", "8", "8b").as_ref()
        );
    }

    #[test]
    fn names_mean_the_same_however_they_are_written() {
        for name in ["Vol_up", "VOL +", "Volume Up", "vol+"] {
            assert_eq!(Role::of(name), Some(Role::VolumeUp), "{name}");
        }
        assert_eq!(Role::of("CH -"), Some(Role::ChannelDown));
        assert_eq!(Role::of("Up arrow"), Some(Role::Up));
        assert_eq!(Role::of("7"), Some(Role::Digit(7)));
        assert_eq!(Role::of("HDMI 1"), None);
        assert_eq!(Role::of("10"), None);
    }

    #[test]
    fn shared_files_are_imported() {
        let text = "Filetype: IR signals file\nVersion: 1\n# note\nname: Power\ntype: parsed\nprotocol: NECext\naddress: 01 72 00 00\ncommand: 1E E1 00 00\n#\nname: Odd\ntype: raw\nfrequency: 38000\nduty_cycle: 0.33\ndata: 500 600 500 700\nname: Broken\ntype: parsed\nprotocol: New\naddress: 1\ncommand: 1\n";
        let buttons = import(text).unwrap();
        assert_eq!(buttons.len(), 2);
        assert_eq!(
            Signal::coded("NECext", "7201", "e11e").unwrap(),
            buttons[0].signal
        );
        assert!(import("Filetype: Flipper NFC device").is_err());
        assert!(import("Filetype: IR signals file\n").is_err());
    }
}
