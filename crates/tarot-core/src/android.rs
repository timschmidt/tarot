//! Android apps. Waydroid's: the saved choice to keep Android ready and the order
//! of the session commands that carry it out. Lepton's: removing installed apps.
use serde::{Deserialize, Serialize};

/// Android apps' windows are named by package: `android.<package>` in Tarot's
/// Lepton image, `waydroid.<package>` in Waydroid.
pub fn is_android_card(app_id: &str) -> bool {
    app_id.starts_with("android.") || app_id.starts_with("waydroid.")
}

/// The package of an app that `tarot-android` installed, from its launcher entry.
pub fn package(entry: &str) -> Option<&str> {
    entry.strip_prefix("android.")?.strip_suffix(".desktop")
}

/// Removing an app deletes its data, so it is asked for and then confirmed. Apps
/// are named by launcher entry.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum AppAction {
    AskRemove(String),
    Keep,
    ConfirmRemove(String),
}

/// The `[android]` section of the settings file.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    /// Start Android in the background when the session starts, and keep it.
    pub keep_ready: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Snapshot {
    /// Waydroid is installed and initialised, and this session manages it.
    pub available: bool,
    pub keep_ready: bool,
    pub settings_available: bool,
    pub settings_saved: bool,
    pub settings_error: Option<String>,
    /// The launcher entry of the app the user is asked about removing. Only the
    /// screen needs it.
    #[serde(skip)]
    pub removing: Option<String>,
}

/// One `waydroid session` command.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum Session {
    /// `waydroid session start`: Android boots with no window until an app
    /// launches, and the command stays running for the session's lifetime.
    Start,
    /// `waydroid session stop`.
    Stop,
}

impl Session {
    pub fn argument(self) -> &'static str {
        match self {
            Self::Start => "start",
            Self::Stop => "stop",
        }
    }
}

/// Orders session commands. A start stays running while Android does, so a
/// stop runs right away; a request made while a stop is still running waits
/// for it, so switching off and on again cannot race the stop.
#[derive(Debug, Default)]
pub struct Runner {
    stopping: bool,
    queued: Option<Session>,
}

impl Runner {
    /// The command to run now, if any.
    pub fn request(&mut self, session: Session) -> Option<Session> {
        if self.stopping {
            self.queued = Some(session);
            return None;
        }
        self.stopping = session == Session::Stop;
        Some(session)
    }

    /// A command ended (or failed to start); returns a queued command to run.
    pub fn finished(&mut self, session: Session) -> Option<Session> {
        if session != Session::Stop || !self.stopping {
            return None;
        }
        self.stopping = false;
        let queued = self.queued.take()?;
        self.request(queued)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests_during_a_stop_wait_for_it_and_only_the_latest_runs() {
        let mut runner = Runner::default();
        assert_eq!(runner.request(Session::Start), Some(Session::Start));
        // A running start never holds back a stop.
        assert_eq!(runner.request(Session::Stop), Some(Session::Stop));
        assert_eq!(runner.request(Session::Start), None);
        assert_eq!(runner.request(Session::Stop), None);
        assert_eq!(runner.request(Session::Start), None);
        // The start that ended earlier releases nothing.
        assert_eq!(runner.finished(Session::Start), None);
        assert_eq!(runner.finished(Session::Stop), Some(Session::Start));
        assert_eq!(runner.finished(Session::Stop), None);
        assert_eq!(runner.request(Session::Stop), Some(Session::Stop));
        assert_eq!(runner.finished(Session::Stop), None);
        assert_eq!(runner.request(Session::Start), Some(Session::Start));
    }

    #[test]
    fn only_android_task_windows_are_android_cards() {
        assert!(is_android_card("waydroid.org.fdroid.fdroid"));
        assert!(is_android_card("android.org.fdroid.fdroid"));
        for app_id in [
            "Waydroid",
            "waydroid",
            "android",
            "InputMethod",
            "org.example.waydroid.",
        ] {
            assert!(!is_android_card(app_id), "{app_id}");
        }
    }
}
