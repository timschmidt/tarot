//! Whether the password was last typed on the number pad. Tarot cannot know if the account's
//! password is made of digits, so it starts with the keyboard and keeps what the person chose.
use std::path::PathBuf;

fn file() -> Option<PathBuf> {
    let state = std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(".local/state")))?;
    Some(state.join("tarot-lock/number-pad"))
}

pub fn kept() -> bool {
    file().is_some_and(|file| file.is_file())
}

/// Only after the password was accepted. Without the file there is just the keyboard first.
pub fn keep(pad: bool) {
    let Some(file) = file().filter(|_| pad != kept()) else {
        return;
    };
    if !pad {
        let _ = std::fs::remove_file(file);
    } else if let Some(folder) = file.parent()
        && std::fs::create_dir_all(folder).is_ok()
    {
        let _ = std::fs::write(file, "");
    }
}
