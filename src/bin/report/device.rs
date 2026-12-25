//! What the phone is and how it is doing, from files that anyone may read. Serial
//! numbers and addresses are not read at all.
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};
use tarot::device::{Device, Paths};

/// Packages whose versions decide how Tarot behaves.
const PACKAGES: [&str; 30] = [
    "alsa-ucm-conf",
    "bluez",
    "callaudiod",
    "crun",
    "dbus",
    "elogind",
    "feedbackd",
    "ffmpeg",
    "greetd",
    "greetd-phrog",
    "iio-sensor-proxy",
    "linux-pam",
    "mesa",
    "modemmanager",
    "musl",
    "networkmanager",
    "passt",
    "pipewire",
    "podman",
    "polkit-elogind",
    "postmarketos-base",
    "pulseaudio",
    "purple",
    "upower",
    "waydroid",
    "wireplumber",
    "wpa_supplicant",
    "xwayland",
    "xwayland-satellite",
    "xkeyboard-config",
];

pub fn read(path: impl AsRef<Path>) -> String {
    let bytes = fs::read(path).unwrap_or_default();
    String::from_utf8_lossy(&bytes).trim().to_owned()
}

/// The entries of a folder in `/sys`, in order.
fn each(folder: &str) -> Vec<(String, PathBuf)> {
    let mut found: Vec<_> = fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| {
            (
                entry.file_name().to_string_lossy().into_owned(),
                entry.path(),
            )
        })
        .collect();
    found.sort();
    found
}

/// `name=value` for each file that is there.
fn values(folder: &Path, files: &[&str]) -> String {
    files
        .iter()
        .filter_map(|file| {
            let value = read(folder.join(file));
            (!value.is_empty()).then(|| format!(" {file}={}", value.replace('\n', " ")))
        })
        .collect()
}

pub fn versions() -> String {
    let release = read("/etc/os-release");
    let system = release
        .lines()
        .find_map(|line| line.strip_prefix("PRETTY_NAME="))
        .unwrap_or("unknown");
    let device = Device::detect(&Paths::default()).map_or_else(
        |error| format!("{error:#}"),
        |device| serde_json::to_string(&device).unwrap_or_default(),
    );
    let mut out = format!(
        "tarot {}\nsystem {}\nkernel {} {}\nmodel {}\ndevice {device}\n",
        env!("CARGO_PKG_VERSION"),
        system.trim_matches('"'),
        read("/proc/sys/kernel/osrelease"),
        std::env::consts::ARCH,
        read("/proc/device-tree/model").trim_end_matches('\0'),
    );
    let database = ["/usr/lib/apk/db/installed", "/lib/apk/db/installed"]
        .into_iter()
        .map(read)
        .find(|text| !text.is_empty())
        .unwrap_or_default();
    for (name, version) in installed(&database) {
        out += &format!("package {name} {version}\n");
    }
    out
}

fn installed(database: &str) -> BTreeMap<&str, &str> {
    let mut found = BTreeMap::new();
    for package in database.split("\n\n") {
        let field = |key: &str| package.lines().find_map(|line| line.strip_prefix(key));
        if let (Some(name), Some(version)) = (field("P:"), field("V:")) {
            let kernel = name.starts_with("linux-") && !name.ends_with("-headers");
            if name.starts_with("tarot") || kernel || PACKAGES.contains(&name) {
                found.insert(name, version);
            }
        }
    }
    found
}

pub fn capabilities() -> String {
    let mut out = String::new();
    let mut add = |line: String| {
        out += &line;
        out.push('\n');
    };
    for (name, path) in each("/sys/class/drm") {
        if path.join("status").exists() {
            let modes = read(path.join("modes"));
            let mode = modes.lines().next().unwrap_or("none");
            add(format!(
                "screen {name} {} {mode}{}",
                read(path.join("status")),
                values(&path, &["dpms"])
            ));
        }
    }
    for (name, path) in each("/sys/class/backlight") {
        add(format!(
            "backlight {name}{}",
            values(&path, &["brightness", "max_brightness", "bl_power"])
        ));
    }
    let inputs = read("/proc/bus/input/devices");
    for device in inputs.split("\n\n") {
        let field = |key: &str| device.lines().find_map(|line| line.strip_prefix(key));
        // People name their Bluetooth keyboards and headphones.
        let wireless = field("I: ").is_some_and(|about| about.starts_with("Bus=0005"));
        let name = if wireless {
            "(a Bluetooth device)"
        } else {
            field("N: Name=").unwrap_or("unknown")
        };
        add(format!(
            "input {name} events={}",
            field("B: EV=").unwrap_or("none")
        ));
    }
    for (name, path) in each("/sys/bus/iio/devices") {
        add(format!("sensor {name}{}", values(&path, &["name"])));
    }
    for (name, _) in each("/sys/class/leds") {
        // Not those of keyboards.
        if name.starts_with("input") {
            continue;
        }
        add(format!("light {name}"));
    }
    for (name, path) in each("/sys/class/video4linux") {
        add(format!("video {name}{}", values(&path, &["name"])));
    }
    for (name, path) in each("/sys/class/sound") {
        if name.starts_with("card") {
            add(format!("sound {name}{}", values(&path, &["id"])));
        }
    }
    for (name, path) in each("/sys/class/rfkill") {
        add(format!(
            "radio {name}{}",
            values(&path, &["type", "soft", "hard"])
        ));
    }
    for (name, path) in each("/sys/class/net") {
        // Tunnels and bridges carry names that people gave them.
        if path.join("device").exists() {
            let kind = if path.join("wireless").exists() {
                "wifi"
            } else {
                "network"
            };
            add(format!("{kind} {name}{}", values(&path, &["operstate"])));
        }
    }
    add(format!(
        "sleep states {} mem_sleep {}",
        read("/sys/power/state"),
        read("/sys/power/mem_sleep")
    ));
    out
}

pub fn health() -> String {
    let mut out = String::new();
    let mut add = |line: String| {
        out += &line;
        out.push('\n');
    };
    let uptime = read("/proc/uptime");
    let seconds = uptime.split('.').next().unwrap_or_default();
    add(format!("up {seconds} s, load {}", read("/proc/loadavg")));
    let memory = read("/proc/meminfo");
    for key in ["MemTotal", "MemAvailable", "SwapTotal", "SwapFree", "Shmem"] {
        if let Some(line) = memory.lines().find(|line| line.starts_with(key)) {
            add(line.split_whitespace().collect::<Vec<_>>().join(" "));
        }
    }
    for kind in ["cpu", "memory", "io"] {
        for line in read(format!("/proc/pressure/{kind}")).lines() {
            add(format!("pressure {kind} {line}"));
        }
    }
    let home = std::env::var("HOME").unwrap_or_else(|_| "/".into());
    for (name, path) in [
        ("system", "/"),
        ("home", home.as_str()),
        ("runtime", "/run"),
    ] {
        if let Ok(about) = rustix::fs::statvfs(path) {
            let mib = |blocks: u64| blocks * about.f_frsize / (1 << 20);
            add(format!(
                "storage {name} {} MiB free of {} MiB",
                mib(about.f_bavail),
                mib(about.f_blocks)
            ));
        }
    }
    for (name, path) in each("/sys/class/power_supply") {
        let files = [
            "type",
            "status",
            "health",
            "present",
            "online",
            "capacity",
            "cycle_count",
            "charge_full",
            "charge_full_design",
            "voltage_now",
            "current_now",
            "temp",
        ];
        add(format!("power {name}{}", values(&path, &files)));
    }
    for (name, path) in each("/sys/class/thermal") {
        if name.starts_with("thermal_zone") {
            add(format!("temperature{}", values(&path, &["type", "temp"])));
        }
    }
    let sleep = [
        "success",
        "fail",
        "last_failed_dev",
        "last_failed_errno",
        "last_failed_step",
    ];
    add(format!(
        "sleeps{}",
        values(Path::new("/sys/power/suspend_stats"), &sleep)
    ));
    out
}

/// Tarot's running programs, and what they use.
pub fn processes() -> String {
    let own = rustix::process::getpid().as_raw_nonzero().get().to_string();
    let mut out = String::new();
    for (pid, path) in each("/proc") {
        let name = read(path.join("comm"));
        if pid.parse::<u32>().is_err() || pid == own || !name.starts_with("tarot") {
            continue;
        }
        let kib = |text: &str, key: &str| {
            text.lines().find_map(|line| {
                line.strip_prefix(key)?
                    .trim()
                    .strip_suffix(" kB")?
                    .parse::<u64>()
                    .ok()
            })
        };
        let memory = kib(&read(path.join("smaps_rollup")), "Pss:")
            .map_or("unknown".into(), |kib| format!("{} KiB", kib));
        let count = |folder: &str| fs::read_dir(path.join(folder)).map_or(0, Iterator::count);
        let ticks: u64 = read(path.join("stat"))
            .rsplit_once(')')
            .map(|(_, rest)| {
                rest.split_whitespace()
                    .skip(11)
                    .take(2)
                    .filter_map(|n| n.parse::<u64>().ok())
                    .sum()
            })
            .unwrap_or(0);
        out += &format!(
            "{name} pid={pid} pss={memory} files={} threads={} cpu={} s oom_score_adj={}\n",
            count("fd"),
            count("task"),
            ticks / rustix::param::clock_ticks_per_second(),
            read(path.join("oom_score_adj"))
        );
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn package_versions_come_from_apks_database() {
        let database = "C:Q1\nP:tarot\nV:0.1.0-r107\nT:shell\n\nP:linux-headers\nV:1\n\nP:some-diary\nV:3\n\nP:linux-postmarketos-x\nV:7.1\n";
        let found: Vec<_> = installed(database).into_iter().collect();
        assert_eq!(
            found,
            [("linux-postmarketos-x", "7.1"), ("tarot", "0.1.0-r107")]
        );
    }
}
