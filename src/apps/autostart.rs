//! Programs that run from login to logout, such as the phone's call service. They
//! start while the session is still locked: a call may come before the unlock.
//!
//! Only entries that name Tarot in `OnlyShowIn` are started. Other desktops'
//! helpers are installed beside Tarot and are not meant for it.
use super::{launch_spec, session_command};
use freedesktop_desktop_entry as desktop;
use std::{
    collections::HashSet,
    ffi::OsStr,
    fs,
    ops::ControlFlow,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
use tarot_core::session::RecoveryBudget;

/// A program that keeps failing is tried this seldom: the phone still gets its calls
/// back once whatever broke it is gone.
const SELDOM: Duration = Duration::from_secs(600);

/// User entries first: one there hides the system's entry of the same name.
pub fn folders() -> Vec<PathBuf> {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_default();
    let user = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .unwrap_or_else(|| home.join(".config"));
    let system = std::env::var("XDG_CONFIG_DIRS")
        .ok()
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "/etc/xdg".into());
    let mut folders = vec![user.join("autostart")];
    folders.extend(
        system
            .split(':')
            .map(Path::new)
            .filter(|path| path.is_absolute())
            .map(|path| path.join("autostart")),
    );
    folders
}

/// The command of every entry to start, by file name.
pub fn entries(folders: &[PathBuf], executable_paths: &[PathBuf]) -> Vec<(String, Vec<String>)> {
    let mut seen = HashSet::new();
    let mut found = Vec::new();
    for folder in folders {
        let Ok(files) = fs::read_dir(folder) else {
            continue;
        };
        let mut files: Vec<PathBuf> = files.flatten().map(|entry| entry.path()).collect();
        files.sort();
        for path in files {
            let Some(name) = path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
            else {
                continue;
            };
            if !name.ends_with(".desktop") || !seen.insert(name.clone()) {
                continue;
            }
            let Ok(entry) = desktop::DesktopEntry::from_path(&path, None::<&[&str]>) else {
                continue;
            };
            let ours = entry
                .only_show_in()
                .is_some_and(|desktops| desktops.contains(&"Tarot"));
            let enabled = entry.desktop_entry("X-GNOME-Autostart-enabled") != Some("false");
            if entry.type_() != Some("Application") || entry.hidden() || !ours || !enabled {
                continue;
            }
            match launch_spec(&entry, &name, executable_paths) {
                Ok(spec) => found.push((name, spec.argv)),
                Err(error) => tracing::warn!(%name, %error, "autostart entry cannot start"),
            }
        }
    }
    found
}

/// Start them all, and keep each running until it ends by itself without an error.
pub fn start(wayland_display: &OsStr) {
    let search = std::env::var_os("PATH")
        .map(|value| std::env::split_paths(&value).collect::<Vec<_>>())
        .unwrap_or_default();
    for (name, argv) in entries(&folders(), &search) {
        let display = wayland_display.to_owned();
        let thread = std::thread::Builder::new().name("tarot-autostart".into());
        if let Err(error) = thread.spawn(move || keep_running(&name, &argv, &display, SELDOM)) {
            tracing::warn!(%error, "autostart failed");
        }
    }
}

/// Failures are followed by a new start: soon at first, then ever later, as for the
/// lock screen and the keyboard.
fn keep_running(name: &str, argv: &[String], display: &OsStr, seldom: Duration) {
    let mut budget = RecoveryBudget::default();
    loop {
        let started = Instant::now();
        let ControlFlow::Continue(()) = run_once(name, argv, display) else {
            return;
        };
        let wait = budget.failed(started.elapsed()).unwrap_or(seldom);
        tracing::warn!(%name, wait_ms = wait.as_millis(), "autostart program starts again");
        std::thread::sleep(wait);
    }
}

fn run_once(name: &str, argv: &[String], display: &OsStr) -> ControlFlow<()> {
    let Some((program, arguments)) = argv.split_first() else {
        return ControlFlow::Break(());
    };
    let started = session_command(OsStr::new(program), display)
        .args(arguments)
        .spawn();
    let ended = started.and_then(|mut child| {
        crate::limits::service(child.id());
        tracing::info!(%name, pid = child.id(), "autostart");
        child.wait()
    });
    match ended {
        Ok(status) if status.success() => {
            tracing::info!(%name, "autostart program ended");
            ControlFlow::Break(())
        }
        Ok(status) => {
            tracing::warn!(%name, %status, "autostart program failed");
            ControlFlow::Continue(())
        }
        // Its package was removed during the session.
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            tracing::warn!(%name, %error, "autostart program is gone");
            ControlFlow::Break(())
        }
        Err(error) => {
            tracing::warn!(%name, %error, "autostart failed");
            ControlFlow::Continue(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn a_failing_program_starts_again_until_it_ends_well() {
        let room = tempfile::tempdir().unwrap();
        let program = room.path().join("service");
        let runs = room.path().join("runs");
        // Killed, then an error, then more errors than are answered quickly, then done.
        let script = format!(
            "#!/bin/sh\necho >> {0}\ncase $(wc -l < {0}) in\n1) kill -9 $$ ;;\n[2-7]) exit 3 ;;\nesac\n",
            runs.display()
        );
        fs::write(&program, script).unwrap();
        fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
        let argv = [program.to_string_lossy().into_owned()];
        let started = Instant::now();
        keep_running("test", &argv, OsStr::new("none"), Duration::from_millis(1));
        assert_eq!(fs::read_to_string(&runs).unwrap().lines().count(), 8);
        // 250 + 500 + 1000 + 2000 + 4000 ms, then `seldom`.
        assert!(started.elapsed() >= Duration::from_millis(7750));
        let gone = [room.path().join("gone").to_string_lossy().into_owned()];
        keep_running("test", &gone, OsStr::new("none"), SELDOM);
    }

    #[test]
    fn only_tarot_entries_start_and_users_override_them() {
        let room = tempfile::tempdir().unwrap();
        let (user, system, bin) = (
            room.path().join("user"),
            room.path().join("system"),
            room.path().join("bin"),
        );
        for folder in [&user, &system, &bin] {
            fs::create_dir_all(folder).unwrap();
        }
        let program = bin.join("tool");
        fs::write(&program, "#!/bin/sh\n").unwrap();
        fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
        let entry = |folder: &Path, name: &str, extra: &str| {
            let text = format!(
                "[Desktop Entry]\nType=Application\nName={name}\nExec=tool --{name}\n{extra}\n"
            );
            fs::write(folder.join(format!("{name}.desktop")), text).unwrap();
        };
        entry(&system, "phone", "OnlyShowIn=Tarot;");
        entry(&system, "gnome", "OnlyShowIn=GNOME;Phosh;");
        entry(&system, "everywhere", "");
        entry(&system, "disabled", "OnlyShowIn=Tarot;");
        entry(&user, "disabled", "OnlyShowIn=Tarot;\nHidden=true");
        entry(&system, "missing", "OnlyShowIn=Tarot;\nTryExec=nothing");
        let found = entries(&[user, system], &[bin]);
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].0, "phone.desktop");
        assert_eq!(
            found[0].1,
            [program.to_string_lossy().into_owned(), "--phone".into()]
        );
    }
}
