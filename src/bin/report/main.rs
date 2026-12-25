//! `tarot-report` writes one text file that helps to find a fault: versions, settings,
//! what the phone has and how it is doing, and the log. It is made to be sent to
//! someone, so numbers, texts, names, networks and addresses are left out.
mod device;
mod logs;
mod private;

use anyhow::{Context, Result};
use clap::Parser;
use private::Words;
use std::{fs, io::Write, os::unix::fs::OpenOptionsExt, path::PathBuf, time::Duration};
use tarot::{boot_destination, sleep_policy};
use zbus::{
    blocking::{Connection, Proxy, connection::Builder},
    zvariant::{OwnedObjectPath, OwnedValue},
};

/// Write a report about this phone and Tarot, without private content.
#[derive(Parser)]
#[command(version)]
struct Options {
    /// Where to write it. Default: tarot-report-DATE.txt in the home folder.
    file: Option<PathBuf>,
}

/// Services Tarot works with, where they are looked for.
const SYSTEM: [&str; 9] = [
    "net.hadess.SensorProxy",
    "net.reactivated.Fprint",
    "org.bluez",
    "org.freedesktop.ModemManager1",
    "org.freedesktop.NetworkManager",
    "org.freedesktop.PolicyKit1",
    "org.freedesktop.UPower",
    "org.freedesktop.login1",
    "org.neard",
];
const SESSION: [&str; 6] = [
    "org.freedesktop.Notifications",
    "org.freedesktop.portal.Desktop",
    "org.freedesktop.secrets",
    "org.mobian_project.CallAudio",
    "org.sigxcpu.Feedback",
    "org.tarot.PhoneService",
];

fn main() -> Result<()> {
    let options = Options::parse();
    let home = folder("HOME", None).context("HOME is not set")?;
    let folder = |variable, fallback| folder(variable, Some(home.join(fallback))).expect("given");
    let system = Builder::system()
        .and_then(|builder| builder.method_timeout(Duration::from_secs(3)).build())
        .ok();
    let mut words = Words::from_home(&home, &folder("XDG_DATA_HOME", ".local/share"));
    if let Some(bus) = &system {
        // Without an answer the other net has to do.
        let _ = networks(bus, &mut words);
        let _ = bluetooth(bus, &mut words);
    }

    let mut report = String::from(
        "Tarot report. Numbers, texts, names, networks and addresses are left out;\n\
         look through it before you send it all the same.\n",
    );
    let mut add =
        |title: &str, text: String| report += &format!("\n== {title}\n{}", words.hide(&text));
    add("Versions", device::versions());
    let settings = folder("XDG_CONFIG_HOME", ".config").join("tarot/settings.toml");
    add("Settings", self::settings(&device::read(settings)));
    add("Start and sleep", policies());
    add("Phone", device::capabilities());
    add("Health", device::health());
    add("Programs", device::processes());
    let session = Builder::session()
        .and_then(|builder| builder.method_timeout(Duration::from_secs(3)).build())
        .ok();
    add(
        "Services",
        services(system.as_ref(), "system", &SYSTEM)
            + &services(session.as_ref(), "session", &SESSION),
    );
    let sessions = folder("XDG_STATE_HOME", ".local/state").join("tarot/sessions");
    for (age, path) in logs::newest(&sessions).iter().enumerate() {
        let title = match age {
            0 => "Log of the last login".to_owned(),
            _ => format!("Log of login {} before it", age),
        };
        add(&title, logs::section(path, &words));
    }

    let path = options
        .file
        .unwrap_or_else(|| home.join(format!("tarot-report-{}.txt", today())));
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&path)
        .with_context(|| format!("Cannot write {}", path.display()))?;
    file.write_all(report.as_bytes())?;
    println!("{}", path.display());
    Ok(())
}

fn folder(variable: &str, fallback: Option<PathBuf>) -> Option<PathBuf> {
    std::env::var_os(variable)
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or(fallback)
}

/// The day and time as in 20261224-2130.
fn today() -> String {
    let now = jiff::Zoned::now();
    now.strftime("%Y%m%d-%H%M%S").to_string()
}

/// The settings, but no names: of the texts, only those that are one of Tarot's words.
fn settings(text: &str) -> String {
    if text.is_empty() {
        return "none saved\n".into();
    }
    let Ok(table) = text.parse::<toml::Table>() else {
        return "not readable\n".into();
    };
    let mut out = String::new();
    choices("", &toml::Value::Table(table), &mut out);
    out
}

fn choices(name: &str, value: &toml::Value, out: &mut String) {
    /// Their texts are choices from a list.
    const CHOICES: [&str; 5] = [
        "display.locked_orientation",
        "buttons_lights.key.press",
        "buttons_lights.key.double_press",
        "buttons_lights.key.long_press",
        "appearance.theme",
    ];
    let shown = match value {
        toml::Value::Table(table) => {
            for (key, value) in table {
                let dot = if name.is_empty() { "" } else { "." };
                choices(&format!("{name}{dot}{key}"), value, out);
            }
            return;
        }
        toml::Value::Boolean(_) | toml::Value::Integer(_) | toml::Value::Float(_) => {
            value.to_string()
        }
        toml::Value::String(text) if CHOICES.contains(&name) => text.clone(),
        toml::Value::Array(list) => format!("a list of {}", list.len()),
        _ => "set".into(),
    };
    *out += &format!("{name} = {shown}\n");
}

fn policies() -> String {
    let boot = boot_destination::status(&boot_destination::Paths::default()).map_or_else(
        |_| "unknown".into(),
        |status| format!("{:?}", status.destination),
    );
    let sleep = sleep_policy::status(&sleep_policy::Paths::default()).map_or_else(
        |_| "unknown".into(),
        |status| {
            format!(
                "{}, from the package: {}, needs a restart: {}",
                status.enabled, status.package, status.restart_required
            )
        },
    );
    format!("starts with: {boot}\nsleeps when idle: {sleep}\n")
}

fn services(bus: Option<&Connection>, kind: &str, names: &[&str]) -> String {
    let Some(bus) = bus else {
        return format!("no {kind} bus\n");
    };
    let Ok(driver) = zbus::blocking::fdo::DBusProxy::new(bus) else {
        return format!("no answer from the {kind} bus\n");
    };
    names
        .iter()
        .map(|name| {
            let running = zbus::names::BusName::try_from(*name)
                .is_ok_and(|name| driver.name_has_owner(name).unwrap_or(false));
            format!("{name} {}\n", if running { "runs" } else { "is not there" })
        })
        .collect()
}

/// The names of saved and visible networks.
fn networks(bus: &Connection, words: &mut Words) -> zbus::Result<()> {
    const NAME: &str = "org.freedesktop.NetworkManager";
    let root = "/org/freedesktop/NetworkManager";
    let settings = Proxy::new(
        bus,
        NAME,
        format!("{root}/Settings"),
        format!("{NAME}.Settings"),
    )?;
    let saved: Vec<OwnedObjectPath> = settings.call("ListConnections", &())?;
    type Sections =
        std::collections::HashMap<String, std::collections::HashMap<String, OwnedValue>>;
    for path in saved {
        let one = Proxy::new(bus, NAME, path, format!("{NAME}.Settings.Connection"))?;
        let Ok(sections) = one.call::<_, _, Sections>("GetSettings", &()) else {
            continue;
        };
        if let Some(name) = sections.get("connection").and_then(|c| c.get("id")) {
            name.downcast_ref::<&str>()
                .iter()
                .for_each(|name| words.add(name));
        }
    }
    let manager = Proxy::new(bus, NAME, root, NAME)?;
    let devices: Vec<OwnedObjectPath> = manager.call("GetDevices", &())?;
    for path in devices {
        let device = Proxy::new(bus, NAME, path, format!("{NAME}.Device.Wireless"))?;
        let Ok(points) = device.call::<_, _, Vec<OwnedObjectPath>>("GetAllAccessPoints", &())
        else {
            continue;
        };
        for path in points {
            let point = Proxy::new(bus, NAME, path, format!("{NAME}.AccessPoint"))?;
            if let Ok(name) = point.get_property::<Vec<u8>>("Ssid") {
                words.add(&String::from_utf8_lossy(&name));
            }
        }
    }
    Ok(())
}

/// The names of known Bluetooth devices.
fn bluetooth(bus: &Connection, words: &mut Words) -> zbus::Result<()> {
    let manager = zbus::blocking::fdo::ObjectManagerProxy::builder(bus)
        .destination("org.bluez")?
        .path("/")?
        .build()?;
    for interfaces in manager.get_managed_objects()?.values() {
        for properties in interfaces.values() {
            for key in ["Name", "Alias"] {
                if let Some(Ok(name)) = properties.get(key).map(|v| v.downcast_ref::<&str>()) {
                    words.add(name);
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_keep_choices_and_lose_names() {
        let text = settings(include_str!("../../../tests/settings/v8.toml"));
        for line in [
            "notifications.dnd = true",
            "display.locked_orientation = left-up",
            "display.idle.lock_after_seconds = 60",
            "quick_launch.applications = a list of 2",
            "quick_launch.fifth = set",
            "launcher.pages = a list of 2",
            "buttons_lights.key.press = camera",
            "appearance.theme = vellum",
        ] {
            assert!(text.lines().any(|found| found == line), "{line}\n{text}");
        }
        for name in ["example", "Work", "Applications"] {
            assert!(!text.contains(name), "{name}\n{text}");
        }
        assert_eq!(settings("broken ="), "not readable\n");
    }
}
