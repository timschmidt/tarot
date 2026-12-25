//! What a phone has. The profile says what was seen working on that model; the kernel
//! says what is there now. Only what both agree on is offered to the person: a part that
//! is named but not found is said to be missing, never shown as a dead switch.
use super::{Profile, plain_led_name};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Part {
    Touchscreen,
    /// A render node: Mesa has a driver for the GPU.
    Graphics,
    Brightness,
    Battery,
    Vibration,
    /// A clock that can wake the phone from sleep.
    WakeClock,
    ProgrammableKey,
    Flashlight,
    NotificationLight,
    /// All the other lights the profile names.
    Lamps,
}

impl Part {
    pub const ALL: [Self; 10] = [
        Self::Touchscreen,
        Self::Graphics,
        Self::Brightness,
        Self::Battery,
        Self::Vibration,
        Self::WakeClock,
        Self::ProgrammableKey,
        Self::Flashlight,
        Self::NotificationLight,
        Self::Lamps,
    ];
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum State {
    /// Seen working on this model, and there now.
    Verified,
    /// There, but nobody has written down that it works.
    Untried,
    /// The profile counts on it, and it is not there.
    Missing,
    Absent,
}

/// The kernel's view, under another root in tests.
pub struct System {
    pub sys: PathBuf,
    pub dev: PathBuf,
    pub proc: PathBuf,
}

impl Default for System {
    fn default() -> Self {
        Self {
            sys: "/sys".into(),
            dev: "/dev".into(),
            proc: "/proc".into(),
        }
    }
}

#[derive(Debug, PartialEq, Serialize)]
pub struct Hardware {
    pub parts: BTreeMap<Part, State>,
    /// The profile's other lights that are there, by name.
    pub lamps: Vec<String>,
}

impl Hardware {
    pub fn look(profile: &Profile, system: &System) -> Self {
        Self {
            lamps: profile
                .lights
                .other
                .iter()
                .filter(|lamp| system.light(&lamp.name))
                .map(|lamp| lamp.name.clone())
                .collect(),
            parts: Part::ALL
                .into_iter()
                .map(|part| {
                    let named = profile.verified.contains(&part) || names(profile, part);
                    let state = match (named, there(profile, system, part)) {
                        (_, true) if profile.verified.contains(&part) => State::Verified,
                        (_, true) => State::Untried,
                        (true, false) => State::Missing,
                        (false, false) => State::Absent,
                    };
                    (part, state)
                })
                .collect(),
        }
    }

    pub fn has(&self, part: Part) -> bool {
        matches!(
            self.parts.get(&part),
            Some(State::Verified | State::Untried)
        )
    }

    pub fn lamp(&self, name: &str) -> bool {
        self.lamps.iter().any(|lamp| lamp == name)
    }

    pub fn missing(&self, part: Part) -> bool {
        self.parts.get(&part) == Some(&State::Missing)
    }
}

impl System {
    fn light(&self, name: &str) -> bool {
        plain_led_name(name) && self.sys.join("class/leds").join(name).is_dir()
    }
}

/// The profile gives Tarot something to use for it.
fn names(profile: &Profile, part: Part) -> bool {
    match part {
        Part::ProgrammableKey => profile.buttons.programmable,
        Part::Flashlight => profile.flashlight.command.is_some(),
        Part::NotificationLight => !profile.lights.notification.is_empty(),
        Part::Lamps => !profile.lights.other.is_empty(),
        _ => false,
    }
}

fn there(profile: &Profile, system: &System, part: Part) -> bool {
    let class = |name: &str| entries(&system.sys.join("class").join(name));
    let light = |name: &str| system.light(name);
    match part {
        Part::Touchscreen => inputs(system).iter().any(|input| input.touches),
        Part::Graphics => entries(&system.dev.join("dri")).iter().any(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with("renderD"))
        }),
        Part::Brightness => !class("backlight").is_empty(),
        Part::Battery => class("power_supply").iter().any(|supply| {
            std::fs::read_to_string(supply.join("type")).is_ok_and(|kind| kind.trim() == "Battery")
        }),
        Part::Vibration => inputs(system).iter().any(|input| input.vibrates) || light("vibrator"),
        Part::WakeClock => class("rtc")
            .iter()
            .any(|clock| clock.join("wakealarm").exists()),
        Part::ProgrammableKey => {
            profile.buttons.programmable && inputs(system).iter().any(|input| input.key)
        }
        Part::Flashlight => profile.flashlight.command.as_ref().is_some_and(|command| {
            std::fs::metadata(command)
                .is_ok_and(|about| about.is_file() && about.permissions().mode() & 0o111 != 0)
        }),
        Part::NotificationLight => {
            let names = &profile.lights.notification;
            names.len() == 3 && names.iter().all(|name| light(name))
        }
        Part::Lamps => {
            let lamps = &profile.lights.other;
            !lamps.is_empty() && lamps.iter().all(|lamp| light(&lamp.name))
        }
    }
}

fn entries(directory: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(directory)
        .into_iter()
        .flatten()
        .filter_map(|entry| Some(entry.ok()?.path()))
        .collect()
}

struct Input {
    touches: bool,
    vibrates: bool,
    /// It can send KEY_PROG1.
    key: bool,
}

/// From /proc/bus/input/devices, which everybody may read; the devices themselves are
/// the seat's.
fn inputs(system: &System) -> Vec<Input> {
    const DIRECT: u32 = 1;
    const FORCE_FEEDBACK: u32 = 21;
    const PROGRAMMABLE: u32 = 148;
    let text = std::fs::read_to_string(system.proc.join("bus/input/devices")).unwrap_or_default();
    text.split("\n\n")
        .map(|device| {
            let bit = |field: &str, bit| {
                device
                    .lines()
                    .find_map(|line| {
                        line.strip_prefix("B: ")?
                            .strip_prefix(field)?
                            .strip_prefix('=')
                    })
                    .is_some_and(|words| set(words, bit))
            };
            Input {
                touches: bit("PROP", DIRECT),
                vibrates: bit("EV", FORCE_FEEDBACK),
                key: bit("KEY", PROGRAMMABLE),
            }
        })
        .collect()
}

/// The kernel prints a bitmap as words of its own size, the highest first.
fn set(words: &str, bit: u32) -> bool {
    let size = usize::BITS;
    words
        .split_whitespace()
        .rev()
        .nth((bit / size) as usize)
        .and_then(|word| u64::from_str_radix(word, 16).ok())
        .is_some_and(|word| word >> (bit % size) & 1 == 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn profile(folder: &str, name: &str) -> Profile {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("{folder}/{name}.toml"));
        Profile::parse(&std::fs::read_to_string(path).unwrap()).unwrap()
    }

    fn system(root: &Path) -> System {
        System {
            sys: root.join("sys"),
            dev: root.join("dev"),
            proc: root.join("proc"),
        }
    }

    fn file(root: &Path, path: &str, text: &str) {
        let path = root.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    #[test]
    fn a_bitmap_is_read_from_its_last_word() {
        for (words, bit, expected) in [
            ("2", 1, true),
            ("2", 0, false),
            ("2", 70, false),
            ("100000 0 0", 148, usize::BITS == 64),
            ("", 1, false),
            ("nonsense", 1, false),
        ] {
            assert_eq!(set(words, bit), expected, "{words:?} {bit}");
        }
    }

    #[test]
    fn what_the_profile_names_and_the_phone_lacks_is_missing_and_never_offered() {
        let root = tempfile::tempdir().unwrap();
        let mut jelly = profile("packaging/devices", "unihertz-jellystar");
        jelly.verified = Part::ALL.into();
        jelly.flashlight.command = Some(root.path().join("torch"));
        let bare = Hardware::look(&jelly, &system(root.path()));
        for part in Part::ALL {
            assert!(bare.missing(part) && !bare.has(part), "{part:?}");
        }
        let root = root.path();
        for light in ["red", "green", "lampbelt"] {
            file(root, &format!("sys/class/leds/{light}/brightness"), "0");
        }
        file(root, "sys/class/backlight/panel/brightness", "9");
        file(root, "sys/class/power_supply/usb/type", "USB\n");
        file(root, "dev/dri/card0", "");
        file(
            root,
            "proc/bus/input/devices",
            "N: Name=\"touch\"\nB: PROP=2\nB: EV=b\n\nN: Name=\"keys\"\nB: PROP=0\nB: EV=200003\nB: KEY=100000 0 1\n",
        );
        file(root, "torch", "");
        let some = Hardware::look(&jelly, &system(root));
        for (part, found) in [
            (Part::Touchscreen, true),
            (Part::Vibration, true),
            (Part::ProgrammableKey, true),
            (Part::Brightness, true),
            (Part::Lamps, true),
            // Two colours of three, a file that is no program, a charger, no render node.
            (Part::NotificationLight, false),
            (Part::Flashlight, false),
            (Part::Battery, false),
            (Part::Graphics, false),
        ] {
            assert_eq!(some.has(part), found, "{part:?}");
            assert_eq!(some.missing(part), !found, "{part:?}");
        }
    }

    #[test]
    fn a_phone_nobody_described_shows_what_it_has_as_untried() {
        let root = tempfile::tempdir().unwrap();
        file(root.path(), "sys/class/rtc/rtc0/wakealarm", "");
        file(root.path(), "sys/class/leds/red/brightness", "0");
        let found = Hardware::look(&Profile::default(), &system(root.path()));
        assert_eq!(found.parts[&Part::WakeClock], State::Untried);
        // Tarot was not told what this light is for.
        assert_eq!(found.parts[&Part::NotificationLight], State::Absent);
        assert_eq!(found.parts[&Part::Battery], State::Absent);
    }

    #[test]
    fn a_phone_can_be_described_without_code() {
        for (name, scale) in [
            ("lg-madai", "2"),
            ("hp-pre3", "1.3333333333333333"),
            ("odd", "1.625"),
        ] {
            let profile = profile("tests/devices", name);
            let panel = profile.display.panel.unwrap();
            let shown: f64 = profile.scale(panel).to_string().parse().unwrap();
            let expected: f64 = scale.parse().unwrap();
            assert!((shown - expected).abs() < 0.01, "{name}: {shown}");
            // Only drawings of these phones exist here, so nothing can be verified.
            assert!(profile.verified.is_empty(), "{name}");
        }
    }

    #[test]
    fn every_described_panel_is_laid_out_by_the_screens_tests() {
        for folder in ["packaging/devices", "tests/devices"] {
            for path in entries(&Path::new(env!("CARGO_MANIFEST_DIR")).join(folder)) {
                let name = path.file_stem().unwrap().to_str().unwrap().to_owned();
                let profile = profile(folder, &name);
                let panel = profile.display.panel.expect("the panel's pixels");
                let scale = profile.scale(panel).to_string().parse::<f32>().unwrap();
                assert!(
                    tarot_ui::check::PANELS
                        .iter()
                        .any(|(_, size, at)| (size[0], size[1]) == panel
                            && (at - scale).abs() < 0.01),
                    "add {name} to tarot_ui::check::PANELS"
                );
            }
        }
    }
}
