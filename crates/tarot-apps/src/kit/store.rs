//! Each app's own files: small JSON documents that are replaced as a whole.
use anyhow::{Context, Result};
use serde::{Serialize, de::DeserializeOwned};
use std::{
    fs::{self, File},
    io::{ErrorKind, Write},
    os::unix::fs::{DirBuilderExt, OpenOptionsExt},
    path::{Path, PathBuf},
};

#[derive(Clone, Debug)]
pub struct Store {
    folder: PathBuf,
}

fn home() -> PathBuf {
    std::env::var_os("HOME").map_or_else(|| "/".into(), PathBuf::from)
}

fn base(variable: &str, fallback: &str) -> PathBuf {
    std::env::var_os(variable)
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .unwrap_or_else(|| home().join(fallback))
}

/// The user's folder for a kind of file, as `user-dirs.dirs` names it.
pub fn user_folder(key: &str, fallback: &str) -> PathBuf {
    let names = fs::read_to_string(base("XDG_CONFIG_HOME", ".config").join("user-dirs.dirs"));
    names
        .ok()
        .and_then(|text| folder_in(&text, key, &home()))
        .unwrap_or_else(|| home().join(fallback))
}

fn folder_in(text: &str, key: &str, home: &Path) -> Option<PathBuf> {
    let value = text.lines().find_map(|line| {
        let (name, value) = line.trim().split_once('=')?;
        (name == key).then(|| value.trim().trim_matches('"').to_owned())
    })?;
    let path = match value.strip_prefix("$HOME") {
        Some(rest) => home.join(rest.trim_start_matches('/')),
        None => PathBuf::from(value),
    };
    // The home folder itself means that the user has no such folder.
    (path.is_absolute() && path != home).then_some(path)
}

impl Store {
    /// Kept across updates and backups.
    pub fn data(app: &str) -> Self {
        Self::at(base("XDG_DATA_HOME", ".local/share").join(format!("tarot-{app}")))
    }

    /// Can be made again.
    pub fn cache(app: &str) -> Self {
        Self::at(base("XDG_CACHE_HOME", ".cache").join(format!("tarot-{app}")))
    }

    pub fn at(folder: PathBuf) -> Self {
        Self { folder }
    }

    pub fn path(&self, name: &str) -> PathBuf {
        self.folder.join(name)
    }

    /// The folder, made if needed. Only the user can look into it.
    pub fn folder(&self) -> Result<&Path> {
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&self.folder)
            .with_context(|| format!("Cannot create {}", self.folder.display()))?;
        Ok(&self.folder)
    }

    /// A missing document is an empty one. A damaged one is kept beside it.
    pub fn load<T: DeserializeOwned + Default>(&self, name: &str) -> T {
        let path = self.path(name);
        let text = match fs::read(&path) {
            Ok(text) => text,
            Err(error) => {
                if error.kind() != ErrorKind::NotFound {
                    eprintln!("Cannot read {}: {error}", path.display());
                }
                return T::default();
            }
        };
        serde_json::from_slice(&text).unwrap_or_else(|error| {
            eprintln!("{} is damaged: {error}", path.display());
            let _ = fs::rename(&path, path.with_extension("damaged"));
            T::default()
        })
    }

    pub fn save<T: Serialize>(&self, name: &str, value: &T) -> Result<()> {
        self.folder()?;
        write_whole(&self.path(name), &serde_json::to_vec(value)?)
    }
}

/// Replace a file at once: after a crash it is the old one or the new one.
pub fn write_whole(path: &Path, contents: &[u8]) -> Result<()> {
    remove_leftovers(path);
    let mut part = path.as_os_str().to_owned();
    part.push(format!(".{}", std::process::id()));
    let part = PathBuf::from(part);
    let written = (|| {
        let mut file: File = fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(&part)?;
        file.write_all(contents)?;
        file.sync_all()?;
        fs::rename(&part, path)
    })();
    if written.is_err() {
        let _ = fs::remove_file(&part);
    }
    written.with_context(|| format!("Cannot write {}", path.display()))
}

/// Half-written files of programs that were stopped in `write_whole`.
fn remove_leftovers(path: &Path) {
    let (Some(folder), Some(name)) = (path.parent(), path.file_name().and_then(|n| n.to_str()))
    else {
        return;
    };
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        let file = entry.file_name();
        let writer = file.to_str().and_then(|file| {
            file.strip_prefix(name)?
                .strip_prefix('.')?
                .parse::<u32>()
                .ok()
        });
        if writer.is_some_and(|pid| !Path::new(&format!("/proc/{pid}")).exists()) {
            let _ = fs::remove_file(entry.path());
        }
    }
}

/// Any text as a file name that every system takes.
pub fn file_name(text: &str) -> String {
    let mut name = String::new();
    for character in text.chars() {
        let allowed = !character.is_control() && !"/\\:*?\"<>|".contains(character);
        let character = if allowed { character } else { ' ' };
        if name.len() + character.len_utf8() > 100 {
            break;
        }
        if !(character.is_whitespace() && name.ends_with(' ')) {
            name.push(if character.is_whitespace() {
                ' '
            } else {
                character
            });
        }
    }
    let name = name.trim().trim_matches('.').trim();
    if name.is_empty() {
        "Untitled".into()
    } else {
        name.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn documents_survive_and_damage_is_set_aside() {
        let folder = tempfile::tempdir().unwrap();
        let store = Store::at(folder.path().join("new/one"));
        assert!(store.load::<Vec<u8>>("list.json").is_empty());
        store.save("list.json", &vec![1, 2]).unwrap();
        assert_eq!(store.load::<Vec<u8>>("list.json"), [1, 2]);
        fs::write(store.path("list.json"), "[1,").unwrap();
        assert!(store.load::<Vec<u8>>("list.json").is_empty());
        assert_eq!(fs::read(store.path("list.damaged")).unwrap(), b"[1,");
        assert_eq!(fs::read_dir(store.folder().unwrap()).unwrap().count(), 1);
    }

    #[test]
    fn any_title_becomes_a_safe_name() {
        assert_eq!(file_name("AC/DC:  what?"), "AC DC what");
        for empty in ["", "..", " / ", "\n"] {
            assert_eq!(file_name(empty), "Untitled");
        }
        assert_eq!(file_name(".hidden"), "hidden");
        assert!(file_name(&"ü".repeat(300)).len() <= 100);
    }

    #[test]
    fn user_folders_come_from_the_desktop_setting() {
        let home = Path::new("/home/ann");
        let text = "# comment\nXDG_MUSIC_DIR=\"$HOME/Musik\"\nXDG_VIDEOS_DIR=\"$HOME/\"\nXDG_PICTURES_DIR=\"/data/p\"";
        let folder = |key| folder_in(text, key, home);
        assert_eq!(
            folder("XDG_MUSIC_DIR").unwrap(),
            Path::new("/home/ann/Musik")
        );
        assert_eq!(folder("XDG_PICTURES_DIR").unwrap(), Path::new("/data/p"));
        assert_eq!(folder("XDG_VIDEOS_DIR"), None);
        assert_eq!(folder("XDG_DOCUMENTS_DIR"), None);
    }
}
