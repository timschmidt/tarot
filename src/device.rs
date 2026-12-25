//! Per-handset defaults, kept as data. postmarketOS names the running device in
//! `deviceinfo`; that codename selects one installed profile. A handset without
//! a profile still starts, with defaults derived from its panel.
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use tarot_core::scale::Scale;

pub mod hardware;

const MAX_FILE: u64 = 64 * 1024;

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum AudioService {
    #[default]
    PulseAudio,
    #[serde(rename = "pipewire")]
    PipeWire,
    /// The platform starts its own sound server.
    External,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Profile {
    pub name: String,
    /// What somebody has seen working on this model; see docs/DEVICES.md. The rest of
    /// the profile tells Tarot how to use the phone, and proves nothing.
    pub verified: std::collections::BTreeSet<hardware::Part>,
    pub build: Build,
    pub display: Display,
    pub audio: Audio,
    pub power: Power,
    pub buttons: Buttons,
    pub flashlight: Flashlight,
    pub lights: Lights,
}

/// For the scripts that build Tarot for this phone; nothing here is used on it.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Build {
    /// As Alpine names it.
    pub architecture: String,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Buttons {
    /// The phone has a key of its own (KEY_PROG1) that the person may give actions.
    pub programmable: bool,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Flashlight {
    /// A program that switches the flashlight, called with "on" or "off".
    pub command: Option<std::path::PathBuf>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Lights {
    /// The notification light's red, green and blue LEDs, by their names in /sys/class/leds.
    pub notification: Vec<String>,
    /// Other lights the person may switch.
    pub other: Vec<Light>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Light {
    pub name: String,
    pub label: String,
}

/// LED names as the kernel gives them: no paths, nothing odd.
pub fn plain_led_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-:.".contains(&b))
        && name != "."
        && name != ".."
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Display {
    /// The panel's pixels, for tests. The running phone's own panel is always asked.
    pub panel: Option<(u32, u32)>,
    /// Replaces the scale derived from the panel's width.
    pub scale: Option<Scale>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Audio {
    pub service: AudioService,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Power {
    /// The display driver keeps the system awake while the panel is on.
    pub panel_off_before_sleep: bool,
}

impl Profile {
    pub fn parse(text: &str) -> Result<Self> {
        Ok(toml::from_str(text)?)
    }

    /// The display scale for a panel of this native mode.
    pub fn scale(&self, (width, height): (u32, u32)) -> Scale {
        self.display
            .scale
            .unwrap_or_else(|| default_scale(width.min(height)))
    }
}

/// The largest quarter step that keeps at least 360 units across the panel.
fn default_scale(short_side: u32) -> Scale {
    let quarters = (short_side / 90).clamp(4, 16);
    Scale::from_120ths(quarters * Scale::DENOMINATOR / 4).unwrap_or_default()
}

/// Where the running system describes itself and Tarot's profiles are installed.
pub struct Paths {
    /// Later files override earlier ones, as in postmarketOS.
    pub deviceinfo: Vec<PathBuf>,
    /// The first directory containing the codename's profile wins.
    pub profiles: Vec<PathBuf>,
}

impl Default for Paths {
    fn default() -> Self {
        Self {
            deviceinfo: vec![
                "/usr/share/deviceinfo/deviceinfo".into(),
                "/etc/deviceinfo".into(),
            ],
            profiles: vec![
                "/etc/tarot/devices".into(),
                "/usr/share/tarot/devices".into(),
            ],
        }
    }
}

/// The last `deviceinfo_codename` assignment. The file is shell, but Tarot reads
/// only a plain or quoted literal and never evaluates it.
pub fn codename(deviceinfo: &str) -> Option<&str> {
    let value = deviceinfo
        .lines()
        .filter_map(|line| line.trim_start().strip_prefix("deviceinfo_codename="))
        .next_back()?
        .trim_end();
    let value = ['"', '\'']
        .into_iter()
        .find_map(|quote| value.strip_prefix(quote)?.strip_suffix(quote))
        .unwrap_or(value);
    // It becomes a file name, so only postmarketOS's own alphabet is accepted.
    let valid = (1..=64).contains(&value.len())
        && value
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-');
    valid.then_some(value)
}

fn read_optional(path: &Path) -> Result<Option<String>> {
    use std::io::Read;
    let file = match std::fs::File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error).with_context(|| format!("opening {}", path.display())),
    };
    let mut text = String::new();
    file.take(MAX_FILE + 1)
        .read_to_string(&mut text)
        .with_context(|| format!("reading {}", path.display()))?;
    ensure!(
        text.len() as u64 <= MAX_FILE,
        "{} is too large",
        path.display()
    );
    Ok(Some(text))
}

#[derive(Debug, Default, Serialize)]
pub struct Device {
    pub codename: Option<String>,
    pub profile: Profile,
    /// Where the profile came from; none means panel-derived defaults.
    pub source: Option<PathBuf>,
}

impl Device {
    pub fn detect(paths: &Paths) -> Result<Self> {
        let mut device = Self::default();
        for path in &paths.deviceinfo {
            if let Some(name) = read_optional(path)?.as_deref().and_then(codename) {
                device.codename = Some(name.to_owned());
            }
        }
        let Some(codename) = &device.codename else {
            return Ok(device);
        };
        for directory in &paths.profiles {
            let path = directory.join(format!("{codename}.toml"));
            if let Some(text) = read_optional(&path)? {
                device.profile = Profile::parse(&text)
                    .with_context(|| format!("invalid device profile {}", path.display()))?;
                device.source = Some(path);
                break;
            }
        }
        Ok(device)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scale(factor: f64) -> Scale {
        Scale::from_factor(factor).unwrap()
    }

    #[test]
    fn only_a_literal_safe_codename_is_read() {
        for (text, expected) in [
            (
                "deviceinfo_codename=\"unihertz-jellystar\"\n",
                Some("unihertz-jellystar"),
            ),
            ("deviceinfo_codename='lg-madai'", Some("lg-madai")),
            ("  deviceinfo_codename=qemu  \n", Some("qemu")),
            (
                "deviceinfo_codename=\"a\"\ndeviceinfo_codename=\"b\"",
                Some("b"),
            ),
            ("# deviceinfo_codename=\"commented\"", None),
            ("deviceinfo_codename=\"../../etc/passwd\"", None),
            ("deviceinfo_codename=\"$(id)\"", None),
            ("deviceinfo_codename=\"unclosed", None),
            ("deviceinfo_codename=\"", None),
            ("deviceinfo_codename=", None),
            ("deviceinfo_name=\"Other\"", None),
        ] {
            assert_eq!(codename(text), expected, "{text:?}");
        }
        assert_eq!(
            codename(&format!("deviceinfo_codename={}", "a".repeat(65))),
            None
        );
    }

    #[test]
    fn panels_without_a_profile_keep_a_phone_sized_canvas() {
        for (width, factor) in [
            (240, 1.0),
            (480, 1.25),
            (720, 2.0),
            (1080, 3.0),
            (4096, 4.0),
        ] {
            let panel = (width, 1440.max(width));
            assert_eq!(Profile::default().scale(panel), scale(factor), "{width}");
        }
    }

    #[test]
    fn every_packaged_profile_parses_and_names_its_device() {
        let directory = Path::new(env!("CARGO_MANIFEST_DIR")).join("packaging/devices");
        let mut names = Vec::new();
        for entry in std::fs::read_dir(directory).unwrap() {
            let path = entry.unwrap().path();
            let stem = path.file_stem().unwrap().to_str().unwrap().to_owned();
            assert_eq!(
                codename(&format!("deviceinfo_codename={stem}")),
                Some(stem.as_str())
            );
            let profile = Profile::parse(&std::fs::read_to_string(&path).unwrap()).unwrap();
            assert!(!profile.name.is_empty());
            names.push((stem, profile));
        }
        let get = |name| &names.iter().find(|(stem, _)| stem == name).unwrap().1;
        let jelly = get("unihertz-jellystar");
        assert_eq!(jelly.scale((480, 854)), scale(1.5));
        assert_eq!(jelly.audio.service, AudioService::PipeWire);
        assert!(jelly.power.panel_off_before_sleep);
        let pinephone = get("pine64-pinephonepro");
        assert_eq!(pinephone.scale((720, 1440)), scale(2.0));
        assert_eq!(pinephone.audio.service, AudioService::PulseAudio);
        assert!(!pinephone.power.panel_off_before_sleep);
    }

    #[test]
    fn administrator_files_override_packaged_ones_and_errors_are_reported() {
        let root = tempfile::tempdir().unwrap();
        let path = |name: &str| root.path().join(name);
        for directory in ["etc", "usr"] {
            std::fs::create_dir(path(directory)).unwrap();
        }
        let paths = Paths {
            deviceinfo: vec![path("vendor-info"), path("local-info")],
            profiles: vec![path("etc"), path("usr")],
        };
        let empty = Device::detect(&paths).unwrap();
        assert!(empty.codename.is_none() && empty.source.is_none());
        std::fs::write(path("vendor-info"), "deviceinfo_codename=\"one\"\n").unwrap();
        std::fs::write(path("usr/one.toml"), "[display]\nscale = 1.5\n").unwrap();
        let packaged = Device::detect(&paths).unwrap();
        assert_eq!(packaged.source, Some(path("usr/one.toml")));
        assert_eq!(packaged.profile.display.scale, Some(scale(1.5)));
        std::fs::write(path("etc/one.toml"), "[display]\nscale = 2\n").unwrap();
        assert_eq!(
            Device::detect(&paths).unwrap().profile.display.scale,
            Some(scale(2.0))
        );
        std::fs::write(path("local-info"), "deviceinfo_codename=two\n").unwrap();
        let other = Device::detect(&paths).unwrap();
        assert_eq!(other.codename.as_deref(), Some("two"));
        assert_eq!(other.profile, Profile::default());
        for invalid in ["[display]\nscale = 9", "[display]\nsize = 1", "nonsense"] {
            std::fs::write(path("usr/two.toml"), invalid).unwrap();
            assert!(Device::detect(&paths).is_err(), "{invalid}");
        }
        std::fs::write(path("usr/two.toml"), vec![b'#'; MAX_FILE as usize + 1]).unwrap();
        assert!(Device::detect(&paths).is_err());
    }
}
