//! The theme and text size: used by the shell at once, saved, and read from the settings
//! file by the locker, the keyboard and Tarot's apps.
use crate::Compositor;
use std::{
    path::{Path, PathBuf},
    process::Command,
    sync::OnceLock,
};

static SETTINGS: OnceLock<PathBuf> = OnceLock::new();

/// Where the settings are, for the programs started from now on. Their folder has to be
/// there before they can wait for a change in it.
pub fn init(path: &Path) {
    use std::os::unix::fs::DirBuilderExt;
    if let Some(folder) = path.parent() {
        // Without it, a change is still saved and read at the next start.
        let _ = std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(folder);
    }
    let _ = SETTINGS.set(path.to_owned());
}

/// Tell a program that is about to start where the settings are.
pub fn tell(command: &mut Command) {
    if let Some(path) = SETTINGS.get() {
        command.env(tarot_ui::theme::follow::VARIABLE, path);
    }
}

impl Compositor {
    pub fn set_appearance(&mut self, settings: tarot_core::appearance::Settings) {
        tarot_ui::theme::set(settings);
        if let Some(server) = &self.preferences {
            server.handle.appearance(settings);
            self.refresh_preferences_status();
        }
        self.ui_dirty = true;
        self.redraw = true;
    }
}
