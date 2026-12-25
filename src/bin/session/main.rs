//! Installed, unprivileged session entry. PAM/seat ownership belongs to the
//! display manager and elogind; this launcher never creates a login session.
mod audio;

use anyhow::{Context, Result, ensure};
use clap::Parser;
use serde::Serialize;
use std::{
    ffi::OsString,
    fs::OpenOptions,
    io::Write,
    os::unix::{
        fs::{FileTypeExt, MetadataExt, OpenOptionsExt},
        process::CommandExt,
    },
    path::{Path, PathBuf},
    process::{Command, ExitCode, Stdio},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tarot::device::{
    AudioService, Device, Paths, Profile,
    hardware::{Hardware, Part, System},
};
use zbus::{
    blocking::{Connection, Proxy, connection::Builder},
    zvariant::OwnedObjectPath,
};

const PORTAL: &str = "/usr/libexec/tarot-portal";

#[derive(Parser)]
#[command(
    version,
    about = "Start Tarot in an authenticated local Wayland session"
)]
struct Options {
    /// Override the device profile's sound server: pulse-audio, pipewire, or
    /// external, which leaves startup to the platform.
    #[arg(long, value_parser = parse_audio_service)]
    audio_service: Option<AudioService>,
    /// Enable the private development control socket; never enables unlock.
    #[arg(long)]
    diagnostics: bool,
    /// Diagnostic override: report idle on observed external power regardless
    /// of the user's saved Automatic sleep setting.
    #[arg(long, requires = "diagnostics")]
    session_idle_on_external_power: bool,
    /// Inspect local session/device prerequisites without starting graphics.
    #[arg(long)]
    check_session: bool,
    /// Say what this phone has and what its profile claims, also without a login.
    #[arg(long, conflicts_with = "check_session")]
    describe_device: bool,
    #[arg(long, hide = true, conflicts_with = "check_session")]
    inside_session_bus: bool,
}

fn parse_audio_service(value: &str) -> Result<AudioService, String> {
    serde_json::from_value(value.into()).map_err(|error| error.to_string())
}

#[derive(Debug, Serialize)]
struct Session {
    id: String,
    uid: u32,
    seat: String,
    vt: u32,
    active: bool,
    remote: bool,
    class: String,
    kind: String,
    #[serde(skip)]
    path: OwnedObjectPath,
    #[serde(skip)]
    owner: String,
}
impl Session {
    fn validate(&self, uid: u32) -> Result<()> {
        ensure!(
            uid != 0 && self.uid == uid,
            "An ordinary current-user PAM session is required"
        );
        ensure!(
            self.active && !self.remote && self.class == "user",
            "An active local user session is required"
        );
        ensure!(
            self.kind == "wayland" && self.seat == "seat0" && self.vt > 0,
            "A local seat0 Wayland VT session is required"
        );
        Ok(())
    }
}

fn current_session(connection: &Connection) -> Result<Session> {
    let bus = Proxy::new(
        connection,
        "org.freedesktop.DBus",
        "/org/freedesktop/DBus",
        "org.freedesktop.DBus",
    )?;
    let owner: String = bus.call("GetNameOwner", &("org.freedesktop.login1",))?;
    let manager_uid: u32 = bus.call("GetConnectionUnixUser", &(owner.as_str(),))?;
    ensure!(manager_uid == 0, "Expected the system login manager");
    let manager = Proxy::new(
        connection,
        owner.as_str(),
        "/org/freedesktop/login1",
        "org.freedesktop.login1.Manager",
    )?;
    let path: OwnedObjectPath = manager
        .call("GetSessionByPID", &(std::process::id(),))
        .context("No PAM login session for this process; launch Tarot from the login screen")?;
    let proxy = Proxy::new(
        connection,
        owner.as_str(),
        path.as_str(),
        "org.freedesktop.login1.Session",
    )?;
    let (uid, _): (u32, OwnedObjectPath) = proxy.get_property("User")?;
    let (seat, _): (String, OwnedObjectPath) = proxy.get_property("Seat")?;
    let session = Session {
        id: proxy.get_property("Id")?,
        uid,
        seat,
        vt: proxy.get_property("VTNr")?,
        active: proxy.get_property("Active")?,
        remote: proxy.get_property("Remote")?,
        class: proxy.get_property("Class")?,
        kind: proxy.get_property("Type")?,
        path: path.clone(),
        owner: owner.clone(),
    };
    session.validate(rustix::process::getuid().as_raw())?;
    Ok(session)
}

#[derive(Debug, PartialEq, Serialize)]
struct Panel {
    card: PathBuf,
    /// Native mode in pixels.
    mode: (u32, u32),
}

/// The first mode the kernel lists, such as `480x854`, is the preferred one.
fn native_mode(modes: &str) -> Option<(u32, u32)> {
    let (width, height) = modes.lines().next()?.split_once('x')?;
    let mode = (width.parse().ok()?, height.parse().ok()?);
    (mode.0 > 0 && mode.1 > 0).then_some(mode)
}

fn connected_panel(root: &Path) -> Result<Panel> {
    let mut cards = Vec::new();
    for entry in std::fs::read_dir(root)? {
        let entry = entry?;
        let name = entry.file_name();
        let Some((card, connector)) = name.to_str().and_then(|name| name.split_once("-DSI-"))
        else {
            continue;
        };
        if card
            .strip_prefix("card")
            .is_none_or(|number| number.is_empty() || !number.bytes().all(|b| b.is_ascii_digit()))
            || connector.is_empty()
            || !connector.bytes().all(|b| b.is_ascii_digit())
        {
            continue;
        }
        if std::fs::read_to_string(entry.path().join("status"))
            .is_ok_and(|s| s.trim() == "connected")
        {
            cards.push((Path::new("/dev/dri").join(card), entry.path()));
        }
    }
    ensure!(
        cards.len() == 1,
        "Expected exactly one connected DSI panel, found {}",
        cards.len()
    );
    let (card, connector) = cards.remove(0);
    let mode = native_mode(&std::fs::read_to_string(connector.join("modes"))?)
        .context("The panel reports no usable mode")?;
    Ok(Panel { card, mode })
}

fn private_directory(path: &Path, uid: u32) -> Result<()> {
    ensure!(path.is_absolute(), "Session directory must be absolute");
    std::fs::create_dir_all(path)?;
    let metadata = std::fs::symlink_metadata(path)?;
    ensure!(
        metadata.is_dir() && metadata.uid() == uid && metadata.mode() & 0o077 == 0,
        "Session directory must be a private, current-user directory: {}",
        path.display()
    );
    Ok(())
}

fn trusted_program(path: &Path) -> Result<()> {
    let metadata = std::fs::metadata(path)
        .with_context(|| format!("Missing installed program {}", path.display()))?;
    ensure!(
        metadata.is_file()
            && metadata.uid() == 0
            && metadata.mode() & 0o6022 == 0
            && metadata.mode() & 0o111 != 0,
        "Session programs must be root-owned executables without set-ID or writable group/other permissions"
    );
    Ok(())
}

/// The folders of installed apps, with the two where Flatpak puts its own. A login shell
/// adds them from /etc/profile.d, a display manager may not.
fn data_folders(known: Option<OsString>, own: &Path) -> Option<OsString> {
    let known = known
        .filter(|known| !known.is_empty())
        .unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    let mut folders: Vec<PathBuf> = std::env::split_paths(&known).collect();
    for more in [
        own.join("flatpak/exports/share"),
        "/var/lib/flatpak/exports/share".into(),
    ] {
        if !folders
            .iter()
            .any(|folder| folder.components().eq(more.components()))
        {
            folders.push(more);
        }
    }
    std::env::join_paths(folders).ok()
}

// The caller holds this user's exclusive session lock. Remove only the socket
// entry in that private directory, never a substituted file or symlink target.
fn remove_diagnostic_socket(path: &Path, uid: u32) -> Result<()> {
    match std::fs::symlink_metadata(path) {
        Ok(metadata) => {
            ensure!(
                metadata.file_type().is_socket() && metadata.uid() == uid,
                "Unexpected diagnostic socket entry"
            );
            std::fs::remove_file(path)?;
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }
    Ok(())
}

fn compositor_arguments(
    panel: &Panel,
    profile: &Profile,
    hardware: &Hardware,
    control: Option<&Path>,
    on_external_power: bool,
) -> Vec<std::ffi::OsString> {
    let mut args = vec![
        "--drm-device".into(),
        panel.card.as_os_str().into(),
        "--scale".into(),
        profile.scale(panel.mode).to_string().into(),
        "--publish-session-environment".into(),
        "--autostart".into(),
        "--xwayland".into(),
        "--notifications".into(),
        "--system-services".into(),
        "--sleep-coordination".into(),
        "--lock-client".into(),
        "/usr/bin/tarot-lock".into(),
        "--input-method".into(),
        "/usr/bin/tarot-keyboard".into(),
        "--idle-preferences".into(),
        "--hardware-keys".into(),
        // Hints stay false until the user enables Automatic sleep; whether the
        // system then sleeps is the session manager's configured idle action.
        "--session-idle".into(),
    ];
    if profile.power.panel_off_before_sleep {
        args.push("--panel-off-before-sleep".into());
    }
    // Only what is there; the person is told what the profile promised and is not.
    for (part, label) in [
        (Part::ProgrammableKey, "Programmable key"),
        (Part::Flashlight, "Flashlight"),
        (Part::NotificationLight, "Notification light"),
    ] {
        if hardware.missing(part) {
            args.extend(["--missing-part".into(), label.into()]);
        }
    }
    if hardware.has(Part::ProgrammableKey) {
        args.push("--programmable-key".into());
    }
    if let Some(command) = &profile.flashlight.command
        && hardware.has(Part::Flashlight)
    {
        args.extend(["--flashlight-command".into(), command.as_os_str().into()]);
    }
    let names = |names: &[String]| names.iter().all(|name| tarot::device::plain_led_name(name));
    if hardware.has(Part::NotificationLight) && names(&profile.lights.notification) {
        args.extend([
            "--notification-light".into(),
            profile.lights.notification.join(",").into(),
        ]);
    }
    for light in &profile.lights.other {
        if !hardware.lamp(&light.name) {
            args.extend(["--missing-part".into(), light.label.clone().into()]);
        } else if tarot::device::plain_led_name(&light.name) && !light.label.contains('=') {
            args.extend([
                "--light".into(),
                format!("{}={}", light.name, light.label).into(),
            ]);
        }
    }
    if let Some(path) = control {
        args.extend(["--control-socket".into(), path.as_os_str().into()]);
        args.extend(["--input-method-arg".into(), "--metadata".into()]);
        if on_external_power {
            args.push("--session-idle-on-external-power".into());
        }
    }
    args
}

/// A broken profile must not lock its owner out of a graphical login.
fn device() -> Device {
    Device::detect(&Paths::default()).unwrap_or_else(|error| {
        eprintln!("Tarot session: {error:#}; using defaults for this panel");
        Device::default()
    })
}

fn run(options: Options) -> Result<()> {
    if options.describe_device {
        let device = device();
        let panel = connected_panel(Path::new("/sys/class/drm"));
        let report = serde_json::json!({
            "hardware": Hardware::look(&device.profile, &System::default()),
            "scale": panel.as_ref().ok().map(|panel| device.profile.scale(panel.mode)),
            "panel": panel.map_err(|error| error.to_string()),
            "device": device,
        });
        println!("{}", serde_json::to_string_pretty(&report)?);
        return Ok(());
    }
    let uid = rustix::process::getuid();
    ensure!(
        !uid.is_root()
            && uid == rustix::process::geteuid()
            && rustix::process::getgid() == rustix::process::getegid(),
        "Tarot sessions refuse root and set-ID execution"
    );
    let connection = Builder::system()?
        .method_timeout(Duration::from_secs(3))
        .build()?;
    let session = current_session(&connection)?;
    let runtime = PathBuf::from(
        std::env::var_os("XDG_RUNTIME_DIR").context("PAM must provide XDG_RUNTIME_DIR")?,
    );
    let expected_runtime = format!("/run/user/{}", uid.as_raw());
    ensure!(
        runtime == Path::new(&expected_runtime),
        "Unexpected PAM runtime directory"
    );
    let metadata = std::fs::symlink_metadata(&runtime)?;
    ensure!(
        metadata.is_dir() && metadata.uid() == uid.as_raw() && metadata.mode() & 0o077 == 0,
        "Invalid PAM runtime ownership/permissions"
    );
    let panel = connected_panel(Path::new("/sys/class/drm"))?;
    let device = device();
    let hardware = Hardware::look(&device.profile, &System::default());
    let scale = device.profile.scale(panel.mode);
    let audio_service = options
        .audio_service
        .unwrap_or(device.profile.audio.service);
    for program in [
        "/usr/bin/tarot",
        "/usr/bin/tarot-lock",
        "/usr/bin/tarot-keyboard",
        "/usr/bin/tarot-session",
        "/usr/bin/dbus-run-session",
        "/usr/libexec/tarot-dbus-daemon",
    ] {
        trusted_program(Path::new(program))?;
    }
    if options.check_session {
        println!(
            "{}",
            serde_json::json!({"session":session,"panel":panel,"device":device,"hardware":hardware,"scale":scale,"audio":audio_service,"runtime":runtime,"graphics_started":false})
        );
        return Ok(());
    }
    if !options.inside_session_bus {
        // A new bus belongs to this display session, never a previous greeter or
        // same-UID desktop. Its supervisor follows this session's lifetime.
        let mut command = Command::new("/usr/bin/dbus-run-session");
        command.arg("--dbus-daemon=/usr/libexec/tarot-dbus-daemon");
        command.args(["--", "/usr/bin/tarot-session", "--inside-session-bus"]);
        if let Some(service) = options.audio_service
            && let serde_json::Value::String(name) = serde_json::to_value(service)?
        {
            command.args(["--audio-service", &name]);
        }
        if options.diagnostics {
            command.arg("--diagnostics");
        }
        if options.session_idle_on_external_power {
            command.arg("--session-idle-on-external-power");
        }
        command
            .env_remove("DBUS_SESSION_BUS_ADDRESS")
            .env_remove("DBUS_SESSION_BUS_PID");
        let own = std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".local/share")
            });
        if let Some(folders) = data_folders(std::env::var_os("XDG_DATA_DIRS"), &own) {
            command.env("XDG_DATA_DIRS", folders);
        }
        return Err(command.exec()).context("starting the private session bus");
    }
    ensure!(
        std::env::var_os("DBUS_SESSION_BUS_ADDRESS").is_some(),
        "Private session bus unavailable"
    );
    rustix::process::umask(rustix::fs::Mode::from_raw_mode(0o077));
    let directory = runtime.join("tarot-session");
    private_directory(&directory, uid.as_raw())?;
    let lock = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .custom_flags(rustix::fs::OFlags::NOFOLLOW.bits() as i32)
        .open(directory.join("session.lock"))?;
    ensure!(
        lock.metadata()?.uid() == uid.as_raw(),
        "Unexpected session lock owner"
    );
    rustix::fs::flock(&lock, rustix::fs::FlockOperation::NonBlockingLockExclusive)
        .context("Another Tarot session is already running for this user")?;
    let control_path = directory.join("control.sock");
    remove_diagnostic_socket(&control_path, uid.as_raw())?;
    let control = options.diagnostics.then_some(control_path.clone());
    let state = std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".local/state")
        });
    let logs = state.join("tarot/sessions");
    private_directory(&logs, uid.as_raw())?;
    let stamp = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
    let mut log = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(logs.join(format!("session-{stamp}-{}.log", std::process::id())))?;
    writeln!(
        log,
        "{}",
        serde_json::json!({"event":"session-start","session":session,"panel":panel,"device":device,"hardware":hardware,"scale":scale,"diagnostics":options.diagnostics,"session_idle_on_external_power":options.session_idle_on_external_power})
    )?;
    let mut command = Command::new("/usr/bin/tarot");
    command
        .args(compositor_arguments(&panel, &device.profile, &hardware, control.as_deref(), options.session_idle_on_external_power))
        .env("LIBSEAT_BACKEND", "logind")
        .env("XDG_CURRENT_DESKTOP", "Tarot")
        .env("XDG_SESSION_DESKTOP", "tarot")
        .env("XDG_SESSION_TYPE", "wayland")
        .env("GDK_BACKEND", "wayland")
        .env("QT_QPA_PLATFORM", "wayland")
        .env("RUST_LOG", if options.diagnostics {
            "tarot=info,smithay=warn,tarot::input::metadata=debug,smithay::wayland::text_input::metadata=debug"
        } else {
            "tarot=info,smithay=warn"
        })
        .env_remove("DISPLAY")
        .env_remove("WAYLAND_DISPLAY")
        .env_remove("WAYLAND_SOCKET")
        .env_remove("SEATD_SOCK")
        .stdin(Stdio::null())
        .stdout(log.try_clone()?)
        .stderr(log.try_clone()?)
        .process_group(0);
    if audio_service != AudioService::External {
        command.env_remove("PULSE_SERVER");
    }
    // Comes in a package of its own.
    if trusted_program(Path::new(PORTAL)).is_ok() {
        command.args(["--portal", PORTAL]);
    }
    let parent = rustix::process::getpid();
    // SAFETY: only async-signal-safe prctl/getppid syscalls execute after fork.
    unsafe {
        command.pre_exec(move || {
            rustix::process::set_parent_process_death_signal(Some(rustix::process::Signal::TERM))?;
            if rustix::process::getppid() != Some(parent) {
                return Err(std::io::Error::from_raw_os_error(10));
            }
            Ok(())
        });
    }
    let mut child = command
        .spawn()
        .context("starting the installed compositor")?;
    let child_pid =
        rustix::process::Pid::from_raw(child.id() as i32).context("invalid compositor PID")?;
    writeln!(
        log,
        "{}",
        serde_json::json!({"event":"compositor-start","pid":child.id()})
    )?;
    // Start once per login, alongside protected graphics startup. Adapter
    // reconnects never spawn daemons. A failed provider remains visible as an
    // unavailable audio service; it must not prevent session protection.
    if let Err(error) = audio::start(audio_service, &runtime, &mut log) {
        writeln!(
            log,
            "{}",
            serde_json::json!({"event":"audio-service-error","error":error.to_string()})
        )?;
    }
    // Leave the dead leader unreaped until its process group has been cleaned:
    // the PID cannot be reused for an unrelated group during these signals.
    let ended = loop {
        match rustix::process::waitid(
            rustix::process::WaitId::Pid(child_pid),
            rustix::process::WaitIdOptions::EXITED | rustix::process::WaitIdOptions::NOWAIT,
        ) {
            Ok(Some(status)) => break status,
            Ok(None) => continue,
            Err(rustix::io::Errno::INTR) => continue,
            Err(error) => return Err(error.into()),
        }
    };
    let _ = writeln!(
        log,
        "{}",
        serde_json::json!({"event":"compositor-exit","code":ended.exit_status(),"signal":ended.terminating_signal()})
    );
    let _ = rustix::process::kill_process_group(child_pid, rustix::process::Signal::TERM);
    std::thread::sleep(Duration::from_millis(100));
    let _ = rustix::process::kill_process_group(child_pid, rustix::process::Signal::KILL);
    let status = child.wait()?;
    // SIGKILL/SIGTERM bypass the compositor's socket destructor. Clean its
    // diagnostic entry before Terminate can kill this supervisor as well.
    if let Err(error) = remove_diagnostic_socket(&control_path, uid.as_raw()) {
        let _ = writeln!(
            log,
            "{}",
            serde_json::json!({"event":"diagnostic-cleanup-error","error":error.to_string()})
        );
    }
    // Kill only this verified PAM session, including its private bus and apps.
    // Successful Terminate may kill this supervisor before the reply arrives;
    // greetd observes session exit and returns to its authenticated greeter.
    let _ = writeln!(
        log,
        "{}",
        serde_json::json!({"event":"session-stop-request","compositor_success":status.success()})
    );
    let _ = log.flush();
    let proxy = Proxy::new(
        &connection,
        session.owner.as_str(),
        session.path.as_str(),
        "org.freedesktop.login1.Session",
    )?;
    proxy
        .call::<_, _, ()>("Terminate", &())
        .context("terminating this login session after compositor exit")?;
    ensure!(
        status.success(),
        "Compositor exited unsuccessfully; returned to login screen"
    );
    Ok(())
}

fn main() -> ExitCode {
    match run(Options::parse()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("Tarot session: {error:#}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsStr;
    fn panel() -> Panel {
        Panel {
            card: "/dev/dri/card1".into(),
            mode: (720, 1440),
        }
    }
    /// A phone on which the kernel shows nothing.
    fn bare(profile: &Profile) -> Hardware {
        let nowhere = || PathBuf::from("/nonexistent");
        let system = System {
            sys: nowhere(),
            dev: nowhere(),
            proc: nowhere(),
        };
        Hardware::look(profile, &system)
    }
    #[test]
    fn diagnostic_cleanup_preserves_wrong_owner_files_and_symlinks() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("control.sock");
        let uid = rustix::process::getuid().as_raw();
        let listener = std::os::unix::net::UnixListener::bind(&path).unwrap();
        assert!(remove_diagnostic_socket(&path, uid.wrapping_add(1)).is_err());
        assert!(path.exists());
        remove_diagnostic_socket(&path, uid).unwrap();
        assert!(!path.exists());
        drop(listener);
        remove_diagnostic_socket(&path, uid).unwrap();
        std::fs::write(&path, "preserve").unwrap();
        assert!(remove_diagnostic_socket(&path, uid).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "preserve");
        let link = directory.path().join("link");
        std::os::unix::fs::symlink(&path, &link).unwrap();
        assert!(remove_diagnostic_socket(&link, uid).is_err());
        assert!(link.is_symlink() && path.exists());
    }
    fn session() -> Session {
        Session {
            id: "c1".into(),
            uid: 10000,
            seat: "seat0".into(),
            vt: 7,
            active: true,
            remote: false,
            class: "user".into(),
            kind: "wayland".into(),
            path: OwnedObjectPath::try_from("/session/c1").unwrap(),
            owner: ":1.2".into(),
        }
    }
    #[test]
    fn rejects_remote_inactive_greeter_wrong_user_and_non_wayland() {
        assert!(session().validate(10000).is_ok());
        for change in 0..7 {
            let mut s = session();
            match change {
                0 => s.remote = true,
                1 => s.active = false,
                2 => s.class = "greeter".into(),
                3 => s.uid = 0,
                4 => s.kind = "tty".into(),
                5 => s.seat.clear(),
                _ => s.vt = 0,
            }
            assert!(s.validate(10000).is_err());
        }
        assert!(session().validate(10001).is_err());
        assert!(session().validate(0).is_err());
    }
    #[test]
    fn selects_connected_panel_and_rejects_ambiguous_panels() {
        let root = tempfile::tempdir().unwrap();
        for (name, state) in [
            ("card0-HDMI-A-1", "connected"),
            ("card1-DSI-1", "connected"),
            ("card2-DSI-1", "disconnected"),
        ] {
            let p = root.path().join(name);
            std::fs::create_dir(&p).unwrap();
            std::fs::write(p.join("status"), state).unwrap();
            std::fs::write(p.join("modes"), "480x854\n480x800\n").unwrap();
        }
        assert_eq!(
            connected_panel(root.path()).unwrap(),
            Panel {
                card: "/dev/dri/card1".into(),
                mode: (480, 854)
            }
        );
        std::fs::write(root.path().join("card2-DSI-1/status"), "connected").unwrap();
        assert!(connected_panel(root.path()).is_err());
        std::fs::write(root.path().join("card1-DSI-1/status"), "disconnected").unwrap();
        std::fs::write(root.path().join("card2-DSI-1/status"), "disconnected").unwrap();
        assert!(connected_panel(root.path()).is_err());
    }
    #[test]
    fn only_a_plain_positive_mode_is_native() {
        assert_eq!(native_mode("720x1440\n"), Some((720, 1440)));
        for modes in ["", "\n", "480", "0x854", "480x", "480x854i", "-1x2"] {
            assert_eq!(native_mode(modes), None, "{modes:?}");
        }
    }
    #[test]
    fn the_device_profile_reaches_the_compositor_and_overrides_are_named() {
        let profile =
            Profile::parse("[display]\nscale = 1.5\n[power]\npanel_off_before_sleep = true\n")
                .unwrap();
        let args = compositor_arguments(&panel(), &profile, &bare(&profile), None, false);
        assert!(args.windows(2).any(|p| p == ["--scale", "1.5"]));
        assert!(args.contains(&OsStr::new("--panel-off-before-sleep").to_owned()));
        let args = compositor_arguments(
            &panel(),
            &Profile::default(),
            &bare(&Profile::default()),
            None,
            false,
        );
        assert!(args.windows(2).any(|p| p == ["--scale", "2"]));
        assert!(!args.contains(&OsStr::new("--panel-off-before-sleep").to_owned()));
        for (name, service) in [
            ("pulse-audio", AudioService::PulseAudio),
            ("pipewire", AudioService::PipeWire),
            ("external", AudioService::External),
        ] {
            let options =
                Options::try_parse_from(["tarot-session", "--audio-service", name]).unwrap();
            assert_eq!(options.audio_service, Some(service));
            assert_eq!(serde_json::to_value(service).unwrap(), name);
        }
        assert!(Options::try_parse_from(["tarot-session", "--audio-service", "oss"]).is_err());
    }
    #[test]
    fn hardware_that_is_not_there_is_named_and_not_offered() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"));
        let text = std::fs::read_to_string(path.join("tests/devices/odd.toml")).unwrap();
        let profile = Profile::parse(&text).unwrap();
        let has = |args: &[std::ffi::OsString], name: &str| args.iter().any(|arg| arg == name);
        let args = compositor_arguments(&panel(), &profile, &bare(&profile), None, false);
        for (option, label) in [
            ("--programmable-key", "Programmable key"),
            ("--flashlight-command", "Flashlight"),
            ("--notification-light", "Notification light"),
            ("--light", "Lamp"),
        ] {
            assert!(!has(&args, option), "{option}");
            assert!(
                args.windows(2)
                    .any(|pair| pair == ["--missing-part", label])
            );
        }
        let root = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(root.path().join("class/leds/tarot-lamp")).unwrap();
        let system = System {
            sys: root.path().into(),
            dev: root.path().into(),
            proc: root.path().into(),
        };
        let hardware = Hardware::look(&profile, &system);
        let args = compositor_arguments(&panel(), &profile, &hardware, None, false);
        assert!(has(&args, "tarot-lamp=Lamp") && !has(&args, "Lamp"));
    }
    #[test]
    fn installed_session_always_has_managed_lock_and_no_test_escape() {
        let args = compositor_arguments(
            &panel(),
            &Profile::default(),
            &bare(&Profile::default()),
            None,
            false,
        );
        assert!(args.contains(&OsStr::new("--sleep-coordination").to_owned()));
        assert!(args.contains(&OsStr::new("--hardware-keys").to_owned()));
        assert!(args.contains(&OsStr::new("--session-idle").to_owned()));
        assert!(
            args.windows(2)
                .any(|p| p == ["--lock-client", "/usr/bin/tarot-lock"])
        );
        for escape in [
            "--lock-probe-unlocked-start",
            "--exit-after-ms",
            "--control-socket",
            "--screenshot",
            "--platform-bus",
            "--input-method-arg",
            "--session-idle-on-external-power",
        ] {
            assert!(!args.contains(&OsStr::new(escape).to_owned()));
        }
        let diagnostics = compositor_arguments(
            &panel(),
            &Profile::default(),
            &bare(&Profile::default()),
            Some(Path::new("/tmp/control.sock")),
            false,
        );
        assert!(
            diagnostics
                .windows(2)
                .any(|p| p == ["--input-method-arg", "--metadata"])
        );
    }
    #[test]
    fn flatpak_apps_are_found_once() {
        let own = Path::new("/home/me/.local/share");
        let all =
            "/usr/share:/home/me/.local/share/flatpak/exports/share:/var/lib/flatpak/exports/share";
        let folders = |known: &str| data_folders(Some(known.into()), own).unwrap();
        assert_eq!(folders("/usr/share"), all);
        assert_eq!(folders(all), all);
        assert_eq!(
            folders("/var/lib/flatpak/exports/share/:/usr/share"),
            "/var/lib/flatpak/exports/share/:/usr/share:/home/me/.local/share/flatpak/exports/share"
        );
        assert!(
            data_folders(None, own)
                .unwrap()
                .to_str()
                .unwrap()
                .starts_with("/usr/local/share:/usr/share:")
        );
    }
    #[test]
    fn external_power_override_requires_diagnostics_and_never_reaches_normal_sessions() {
        assert!(
            Options::try_parse_from(["tarot-session", "--session-idle-on-external-power"]).is_err()
        );
        let options = Options::try_parse_from([
            "tarot-session",
            "--diagnostics",
            "--session-idle-on-external-power",
        ])
        .unwrap();
        assert!(options.diagnostics && options.session_idle_on_external_power);
        let diagnostic = compositor_arguments(
            &panel(),
            &Profile::default(),
            &bare(&Profile::default()),
            Some(Path::new("/tmp/control.sock")),
            true,
        );
        assert!(diagnostic.iter().any(|v| v == "--session-idle"));
        assert!(
            diagnostic
                .iter()
                .any(|v| v == "--session-idle-on-external-power")
        );
        let normal = compositor_arguments(
            &panel(),
            &Profile::default(),
            &bare(&Profile::default()),
            None,
            true,
        );
        assert!(normal.iter().any(|v| v == "--session-idle"));
        assert!(
            !normal
                .iter()
                .any(|v| v == "--session-idle-on-external-power")
        );
    }
}
