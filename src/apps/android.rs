//! Keep Android ready: start Waydroid's session in the background when the
//! user asks for it. Commands are fixed argv, never a shell; they run as the
//! session user with the session's Wayland environment and are reaped by
//! [`super::monitor_child`].
use std::{ffi::OsStr, os::unix::fs::PermissionsExt, path::Path, process::Command};
use tarot_core::android::Session;

const TAROT_ANDROID: &str = "/usr/bin/tarot-android";
const WAYDROID: &str = "/usr/bin/waydroid";
/// Written by `waydroid init`; Waydroid cannot start a session without it.
const CONFIG: &str = "/var/lib/waydroid/waydroid.cfg";

/// Waydroid is installed and initialised.
fn installed_at(program: &Path, config: &Path) -> bool {
    let executable = std::fs::metadata(program)
        .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0);
    executable && std::fs::metadata(config).is_ok_and(|m| m.is_file())
}

/// Observe Waydroid and the saved choice; with both, start Android now.
/// Called once after the application channel exists. Nothing is shown: the
/// session starts Android without a window until an app is launched.
pub fn init(state: &mut crate::Compositor) {
    state.shell.android.available = installed_at(Path::new(WAYDROID), Path::new(CONFIG));
    if state.shell.android.available
        && state.shell.android.keep_ready
        && let Some(sender) = &state.app_events
    {
        let _ = sender.send(super::AppEvent::AndroidSession(Session::Start));
    }
}

pub(super) fn command(session: Session, wayland_display: &OsStr) -> Command {
    let mut command = super::session_command(OsStr::new(WAYDROID), wayland_display);
    command.args(["session", session.argument()]);
    command
}

pub(super) fn removal(package: &str, wayland_display: &OsStr) -> Command {
    let mut command = super::session_command(OsStr::new(TAROT_ANDROID), wayland_display);
    command.args(["remove", package]);
    command
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waydroid_counts_only_when_installed_and_initialised() {
        let directory = tempfile::tempdir().unwrap();
        let program = directory.path().join("waydroid");
        let config = directory.path().join("waydroid.cfg");
        assert!(!installed_at(&program, &config));
        std::fs::write(&program, "#!/bin/sh\n").unwrap();
        std::fs::write(&config, "[waydroid]\n").unwrap();
        assert!(!installed_at(&program, &config), "not executable");
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert!(installed_at(&program, &config));
        std::fs::remove_file(&config).unwrap();
        assert!(!installed_at(&program, &config), "not initialised");
        std::fs::create_dir(&config).unwrap();
        assert!(!installed_at(&program, &config));
    }

    #[test]
    fn removal_names_only_the_package() {
        let command = removal("org.example.notes", OsStr::new("wayland-7"));
        assert_eq!(command.get_program(), TAROT_ANDROID);
        let arguments: Vec<_> = command.get_args().collect();
        assert_eq!(arguments, ["remove", "org.example.notes"]);
    }

    #[test]
    fn session_commands_are_fixed_argv_with_the_session_display() {
        for (session, verb) in [(Session::Start, "start"), (Session::Stop, "stop")] {
            let command = command(session, OsStr::new("wayland-7"));
            assert_eq!(command.get_program(), WAYDROID);
            assert_eq!(command.get_args().collect::<Vec<_>>(), ["session", verb]);
            assert!(
                command
                    .get_envs()
                    .any(|(key, value)| key == "WAYLAND_DISPLAY"
                        && value == Some(OsStr::new("wayland-7")))
            );
        }
    }
}
