//! One app's container, described as files to write and Podman arguments.
//!
//! The contract with the Android image (mount points, properties and the init
//! script) is that of Lepton's `compat_tool`, Copyright (c) 2026 Valve
//! Corporation, MIT license, without its Steam, VR, debugging and systemd parts.
use crate::{
    apk::Info,
    store::{App, Base},
};
use anyhow::{Context, Result};
use std::{
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
};

/// The installed Android image.
#[derive(Clone, Debug)]
pub struct Image(pub PathBuf);

impl Image {
    pub fn root(&self) -> PathBuf {
        self.0.join("rootfs")
    }
    /// Changes with every build, so that data made by another one is not reused.
    pub fn version(&self) -> Result<String> {
        let path = self.0.join("version");
        fs::read_to_string(&path)
            .with_context(|| format!("no Android image at {}", self.0.display()))
    }
    fn seccomp(&self) -> PathBuf {
        self.0.join("seccomp.json")
    }
}

/// Kernel drivers of the GPUs that the image's Mesa supports.
pub const GPU_DRIVERS: [&str; 2] = ["panfrost", "panthor"];

/// What the session offers the container.
#[derive(Clone, Debug)]
pub struct Host {
    pub wayland: PathBuf,
    pub pulse: Option<PathBuf>,
    pub render_node: PathBuf,
    /// The screen's dots per inch, as Android should see it.
    pub density: u32,
    pub time_zone: Option<String>,
    /// A file for what Android writes to the kernel's log, for diagnosis.
    pub kernel_log: Option<PathBuf>,
}

/// The container's own network, behind the phone's. Every app has a separate
/// one, so they can all use the same addresses.
const ADDRESS: &str = "10.0.4.15";
const GATEWAY: &str = "10.0.4.2";

/// Capabilities inside the container's user namespace. Outside it they give the
/// phone's user nothing.
const CAPABILITIES: [&str; 25] = [
    "audit_control",
    "block_suspend",
    "chown",
    "dac_override",
    "dac_read_search",
    "fowner",
    "fsetid",
    "ipc_lock",
    "kill",
    "mknod",
    "net_admin",
    "net_bind_service",
    "net_raw",
    "setgid",
    "setpcap",
    "setuid",
    "sys_admin",
    "sys_chroot",
    "sys_nice",
    "sys_ptrace",
    "sys_resource",
    "sys_time",
    "syslog",
    "wake_alarm",
    "setfcap",
];

/// What a container is for.
#[derive(Clone, Copy, Debug)]
pub enum Guest<'a> {
    /// Android's first start, without an app, to fill the base.
    Base(&'a Base),
    /// Installing an app, without a window and without the user's files: Android
    /// empties the data folder of an app it does not know.
    Install { app: &'a App, base: &'a Base },
    /// Running an app that is installed.
    App { app: &'a App, base: &'a Base },
}

impl Guest<'_> {
    pub fn name(&self) -> String {
        match self {
            Self::Base(_) => "tarot-android".into(),
            Self::Install { app, .. } | Self::App { app, .. } => name(&app.info.package),
        }
    }
}

#[derive(Debug)]
pub struct Container<'a> {
    pub image: &'a Image,
    pub guest: Guest<'a>,
    pub host: &'a Host,
    /// This run's private directory for generated files.
    pub runtime: &'a Path,
}

pub fn name(package: &str) -> String {
    format!("tarot-android-{package}")
}

impl Container<'_> {
    /// Files the container reads, relative to the runtime directory.
    pub fn files(&self) -> Vec<(&'static str, Vec<u8>)> {
        let (mut script, app_script) = match self.guest {
            Guest::Base(_) | Guest::Install { .. } => (String::new(), String::new()),
            Guest::App { app, .. } => (INIT_SCRIPT.to_owned(), app_script(&app.info)),
        };
        if self.host.kernel_log.is_some() {
            script.push_str(LOG_SCRIPT);
        }
        vec![
            ("tarot.prop", self.properties().into_bytes()),
            ("tarot.rc", script.into_bytes()),
            ("tarot.sh", app_script.into_bytes()),
            ("ipconfig.txt", network_configuration()),
        ]
    }

    fn properties(&self) -> String {
        let density = self.host.density.to_string();
        let mut properties = vec![
            // Android reads it once, before its composer knows the window.
            ("ro.sf.lcd_density", density.as_str()),
            // The image's single-user mode: no eBPF loader and no ueventd.
            ("bpf.progs_loaded", "1"),
            ("ro.cold_boot_done", "true"),
            ("sys.use_memfd", "true"),
            ("ro.vndk.lite", "true"),
            ("dalvik.vm.dex2oat64.enabled", "true"),
            ("dalvik.vm.usejit", "true"),
            ("ro.opengles.version", "196609"),
            ("ro.hardware.egl", "mesa"),
            ("ro.hardware.vulkan", "panfrost"),
            ("ro.hardware.gralloc", "minigbm_gbm_mesa"),
            ("service.sf.present_timestamp", "0"),
            ("debug.sf.nobootanimation", "1"),
            ("config.disable_cameraservice", "true"),
            ("config.disable_networktime", "true"),
            ("config.disable_otadexopt", "true"),
            ("waydroid.host.user", "tarot"),
            ("waydroid.host.uid", "1000"),
            ("waydroid.host.gid", "1000"),
            ("waydroid.xdg_runtime_dir", "/waydroid/xdg"),
            ("waydroid.pulse_runtime_path", "/waydroid/xdg/pulse"),
            ("waydroid.stub_sensors_hal", "1"),
            // Lepton imitates BPF, which the kernel's FUSE cannot use: an app's own
            // folders in the shared storage would be unreadable.
            ("ro.fuse.bpf.enabled", "false"),
            // Media buffers come from graphics memory; there are no heaps.
            ("debug.stagefright.ccodec", "4"),
            ("debug.stagefright.c2-poolmask", "0xfc0000"),
        ];
        match self.guest {
            Guest::Base(_) | Guest::Install { .. } => {
                properties.push(("lepton.headless", "true"));
            }
            Guest::App { app, .. } => {
                let package = app.info.package.as_str();
                properties.extend([
                    ("lepton.headless", "false"),
                    ("waydroid.wayland_display", "wayland-0"),
                    ("waydroid.background_start", "false"),
                    ("lepton.app_id", package),
                    ("lepton.active_app_id", package),
                    // Longer values are allowed only in read-only properties.
                    ("ro.tarot.app_name", app.info.label.as_str()),
                    // Seconds until an app that shows no sign of life is given up.
                    ("lepton.active_app_launch_timeout", "120"),
                    ("ro.lepton.app_baked", "1"),
                ]);
            }
        }
        if let Some(zone) = &self.host.time_zone {
            properties.push(("persist.sys.timezone", zone));
        }
        properties
            .into_iter()
            .map(|(key, value)| format!("{key}={value}\n"))
            .collect()
    }

    pub fn arguments(&self) -> Vec<OsString> {
        let mut args: Vec<OsString> = Vec::new();
        let mut add = |values: &[&str]| args.extend(values.iter().map(OsString::from));
        add(&["run", "--rm", "--replace", "--read-only"]);
        add(&["--env-host=false", "--init=false"]);
        add(&["--name", &self.guest.name()]);
        add(&["--label", "tarot-android=true"]);
        // Root inside is the phone's user outside, and no one else exists.
        add(&["--userns=keep-id:uid=0,gid=0", "--user", "0:0"]);
        add(&["--group-add", "keep-groups"]);
        add(&["--pid=private", "--ipc=private", "--uts=private"]);
        add(&["--cgroups=disabled"]);
        add(&["--hostname", "android", "--cap-drop", "ALL"]);
        // Android has its own, and Podman could not add them to the image.
        add(&["--no-hosts", "--no-hostname", "--dns", "none"]);
        for capability in CAPABILITIES {
            add(&["--cap-add", capability]);
        }
        add(&[&format!(
            "--network=pasta:-I,eth0,--ipv4-only,--no-ndp,--no-dhcp,--no-dhcpv6,\
             -a,{ADDRESS},-n,24,-g,{GATEWAY},--dns-forward,{GATEWAY},-t,none,-u,none,-T,none,-U,none"
        )]);
        for path in ["/dev", "/dev/socket"] {
            add(&["--tmpfs", &format!("{path}:rw,nosuid,noexec,U")]);
        }
        for path in ["/tmp", "/var", "/run"] {
            add(&["--tmpfs", &format!("{path}:rw,nosuid,nodev,noexec,U")]);
        }
        add(&[
            "--tmpfs",
            "/waydroid/xdg",
            "--tmpfs",
            "/sys/fs/bpf:rw,mode=700",
        ]);
        add(&[
            "--mount",
            "type=devpts,destination=/dev/pts,mode=644,ptmxmode=666",
        ]);
        for device in ["zero", "null", "full", "random", "urandom", "tty", "fuse"] {
            let path = format!("/dev/{device}");
            args.extend(bind(Path::new(&path), &path, "rw"));
        }
        // Android may write to its kernel log, not to the phone's.
        let log = self.host.kernel_log.as_deref();
        for target in ["/dev/kmsg", "/dev/container_kmsg"] {
            args.extend(bind(log.unwrap_or(Path::new("/dev/null")), target, "rw"));
        }
        let node = self.host.render_node.to_string_lossy();
        args.extend(bind(&self.host.render_node, &node, "rw"));
        args.extend(bind(&self.host.wayland, "/waydroid/xdg/wayland-0", "rw"));
        if let Some(pulse) = &self.host.pulse {
            args.extend(bind(pulse, "/waydroid/xdg/pulse/native", "rw"));
        }
        for (file, target) in [
            ("tarot.prop", "/vendor/waydroid.prop"),
            ("tarot.rc", "/vendor/etc/init/lepton_app_launch.rc"),
            ("tarot.sh", "/waydroid/xdg/tarot.sh"),
        ] {
            args.extend(bind(&self.runtime.join(file), target, "ro"));
        }
        let mut seccomp = OsString::from("seccomp=");
        seccomp.push(self.image.seccomp());
        args.extend(["--security-opt".into(), seccomp]);

        match self.guest {
            Guest::Base(base) => args.extend(bind(&base.data(), "/data", "rw")),
            Guest::Install { app, base } => args.extend(android_data(app, base)),
            Guest::App { app, base } => {
                args.extend(android_data(app, base));
                // Mounts, not links: Android empties a data folder that is a link.
                for (files, target) in [("user", "/data/data"), ("user_de", "/data/user_de/0")] {
                    let target = format!("{target}/{}", app.info.package);
                    args.extend(bind(&app.private().join(files), &target, "rw"));
                }
                args.extend(bind(&app.storage(), "/data/media/0", "rw"));
            }
        }
        args.extend(bind(
            &self.runtime.join("ipconfig.txt"),
            "/data/misc/ethernet/ipconfig.txt",
            "rw",
        ));

        // Used as it is, without a layer of its own: it belongs to root, whom the
        // container cannot name. So it has to contain every mount point.
        args.extend(["--rootfs".into(), self.image.root().into(), "/init".into()]);
        args
    }
}

/// The app's own copy of Android's data, and the package to install from.
fn android_data(app: &App, base: &Base) -> Vec<OsString> {
    let mut data = OsString::from(base.data());
    data.push(":/data:O,upperdir=");
    data.push(app.data());
    data.push(",workdir=");
    data.push(app.work());
    let mut args = vec!["--volume".into(), data];
    args.extend(bind(&app.package(), "/data/steam_app", "ro"));
    args
}

fn bind(source: &Path, target: &str, mode: &str) -> [OsString; 2] {
    let mut mount = OsString::from("type=bind,source=");
    mount.push(source);
    mount.push(format!(",destination={target},{mode}"));
    ["--mount".into(), mount]
}

/// For diagnosis: Android's own log, in `tarot-log` in its data.
const LOG_SCRIPT: &str = "\
service tarot-log /system/bin/logcat -b all -v threadtime -f /data/tarot-log
    user root
    group root log
    oneshot
    disabled

on post-fs-data
    start tarot-log
";

/// Open the app once Android has booted and has it installed, and end it when its
/// window is closed, which the composer reports as `waydroid.active_apps=none`.
/// Android's init has its own rules for `$` and quotes, so it only runs a script.
const INIT_SCRIPT: &str = "\
on property:sys.boot_completed=1 && property:ro.lepton.app_baked=1
    exec -- /system/bin/sh /waydroid/xdg/tarot.sh open

on property:waydroid.active_apps=none
    exec_background -- /system/bin/sh /waydroid/xdg/tarot.sh close

";

/// Going home lets the app save. The image then ends the app, because only the
/// home screen is left; the file covers an app that has not got that far.
fn app_script(info: &Info) -> String {
    format!(
        "case $1 in
open) am start -S {} ;;
close)
    if [ \"$(getprop sys.boot_completed)\" = 1 ]; then
        input keyevent HOME
        sleep 4
    fi
    : > /data/lepton-on-app-exit ;;
esac
",
        info.quoted_component()
    )
}

/// Android's saved settings for `eth0`: a static address, in the format of
/// `IpConfigStore` version 3.
fn network_configuration() -> Vec<u8> {
    let mut data = 3u32.to_be_bytes().to_vec();
    let text = |data: &mut Vec<u8>, value: &str| {
        data.extend((value.len() as u16).to_be_bytes());
        data.extend(value.as_bytes());
    };
    for value in ["ipAssignment", "STATIC", "linkAddress", ADDRESS] {
        text(&mut data, value);
    }
    data.extend(24u32.to_be_bytes());
    text(&mut data, "gateway");
    data.extend(0u32.to_be_bytes()); // the default route
    data.extend(1u32.to_be_bytes()); // has a gateway
    for value in [
        GATEWAY,
        "dns",
        GATEWAY,
        "proxySettings",
        "NONE",
        "id",
        "eth0",
        "eos",
    ] {
        text(&mut data, value);
    }
    data
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app() -> App {
        App {
            info: Info {
                package: "org.example.notes".into(),
                activity: "org.example.notes.Main$Inner".into(),
                label: "Notes".into(),
                version_code: 1,
                min_sdk: 26,
                abis: Vec::new(),
            },
            directory: "/home/a/android/org.example.notes".into(),
        }
    }

    fn host() -> Host {
        Host {
            wayland: "/run/user/1000/wayland-1".into(),
            pulse: None,
            render_node: "/dev/dri/renderD128".into(),
            density: 240,
            time_zone: Some("Europe/Berlin".into()),
            kernel_log: None,
        }
    }

    fn describe() -> (Vec<String>, String, String) {
        let (app, base) = (app(), base());
        describe_guest(Guest::App {
            app: &app,
            base: &base,
        })
    }

    fn base() -> Base {
        crate::store::Store::new(Path::new("/home/a"), Path::new("/usr/bin/x")).base("1")
    }

    fn describe_guest(guest: Guest) -> (Vec<String>, String, String) {
        let (image, host) = (Image("/usr/share/lepton".into()), host());
        let container = Container {
            image: &image,
            guest,
            host: &host,
            runtime: Path::new("/run/user/1000/tarot-android/x"),
        };
        let arguments = container
            .arguments()
            .into_iter()
            .map(|argument| argument.into_string().unwrap())
            .collect();
        let mut files = container
            .files()
            .into_iter()
            .map(|(_, data)| String::from_utf8_lossy(&data).into_owned());
        let properties = files.next().unwrap();
        let init = files.next().unwrap();
        assert!(!init.contains('$'), "init would expand it: {init}");
        (arguments, properties, init + &files.next().unwrap())
    }

    #[test]
    fn the_container_is_unprivileged_and_sees_only_its_own_app() {
        let (arguments, ..) = describe();
        let all = arguments.join("\n");
        for required in [
            "--read-only",
            "--userns=keep-id:uid=0,gid=0",
            "ALL",
            "--pid=private",
        ] {
            assert!(
                arguments.iter().any(|argument| argument == required),
                "{required}"
            );
        }
        for forbidden in [
            "--privileged",
            "--network=host",
            "unconfined",
            "/dev/input",
            "/dev/dri/card",
        ] {
            assert!(!all.contains(forbidden), "{forbidden}");
        }
        // Nothing of the home directory except this app's own.
        for argument in arguments
            .iter()
            .filter(|argument| argument.contains("/home/"))
        {
            let rest = argument
                .replace("/home/a/android/org.example.notes/", "")
                .replace("/home/a/tarot/android/.base/data:/data:O", "");
            assert!(!rest.contains("/home/"), "{argument}");
        }
        assert!(all.contains(
            "source=/home/a/android/org.example.notes/package,destination=/data/steam_app,ro"
        ));
        assert_eq!(
            arguments[arguments.len() - 2..],
            ["/usr/share/lepton/rootfs", "/init"]
        );
        for mount in [
            "/private/user,destination=/data/data/org.example.notes,rw",
            "/private/user_de,destination=/data/user_de/0/org.example.notes,rw",
        ] {
            assert!(all.contains(mount), "{mount}");
        }
        let name = arguments
            .iter()
            .position(|argument| argument == "--name")
            .unwrap();
        assert_eq!(arguments[name + 1], "tarot-android-org.example.notes");
    }

    #[test]
    fn the_first_start_fills_the_base_and_opens_nothing() {
        let base = base();
        let (arguments, properties, script) = describe_guest(Guest::Base(&base));
        let all = arguments.join("\n");
        assert!(all.contains("source=/home/a/tarot/android/.base/data,destination=/data,rw"));
        assert!(!all.contains("steam_app") && !all.contains("/private/"));
        assert!(!properties.contains("app_id") && !properties.contains("app_baked"));
        assert!(properties.contains("lepton.headless=true"));
        assert!(!properties.contains("wayland_display"));
        assert!(script.is_empty());
    }

    #[test]
    fn android_gets_this_phones_graphics_and_time_zone() {
        let (_, properties, script) = describe();
        for line in [
            "ro.sf.lcd_density=240",
            "ro.hardware.vulkan=panfrost",
            "ro.hardware.gralloc=minigbm_gbm_mesa",
            "persist.sys.timezone=Europe/Berlin",
            "lepton.app_id=org.example.notes",
            "ro.lepton.app_baked=1",
            "lepton.headless=false",
            "ro.tarot.app_name=Notes",
            "waydroid.wayland_display=wayland-0",
        ] {
            assert!(properties.lines().any(|found| found == line), "{line}");
        }
        assert!(script.contains("active_apps=none") && script.contains("keyevent HOME"));
        assert!(script.contains("am start -S org.example.notes/org.example.notes.Main\\$Inner ;;"));
    }

    #[test]
    fn installing_shows_nothing_and_does_not_touch_the_users_files() {
        let (app, base) = (app(), base());
        let (arguments, properties, script) = describe_guest(Guest::Install {
            app: &app,
            base: &base,
        });
        let all = arguments.join("\n");
        assert!(all.contains("destination=/data/steam_app,ro"));
        assert!(
            !all.contains("/private/") && !all.contains("/data/media/0"),
            "{all}"
        );
        assert!(properties.contains("lepton.headless=true"));
        assert!(!properties.contains("app_baked") && script.is_empty());
    }

    #[test]
    fn the_saved_network_settings_match_androids_format() {
        let data = network_configuration();
        assert_eq!(data[..4], [0, 0, 0, 3]);
        assert!(data.starts_with(
            b"\0\0\0\x03\0\x0cipAssignment\0\x06STATIC\0\x0blinkAddress\0\x0910.0.4.15\0\0\0\x18"
        ));
        assert!(data.ends_with(b"\0\x02id\0\x04eth0\0\x03eos"));
    }
}
