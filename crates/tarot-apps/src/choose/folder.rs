//! What is in a folder, and where a person's files are.
use super::kinds::Kinds;
use crate::kit::user_folder;
use jiff::Timestamp;
use std::{
    cmp::Ordering,
    ffi::{OsStr, OsString},
    io,
    os::unix::ffi::OsStrExt,
    path::{Path, PathBuf},
};
use tarot_core::portal::Filter;

/// Nobody scrolls through more.
const MOST: usize = 20_000;

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub name: OsString,
    pub folder: bool,
    pub size: u64,
    pub changed: Option<Timestamp>,
}

pub fn read(path: &Path) -> io::Result<Vec<Entry>> {
    let mut entries = Vec::new();
    for entry in std::fs::read_dir(path)?.flatten().take(MOST) {
        let name = entry.file_name();
        // Links count as what they lead to; a broken one leads nowhere.
        let Ok(about) = std::fs::metadata(entry.path()) else {
            continue;
        };
        if name.as_bytes().starts_with(b".") || !(about.is_dir() || about.is_file()) {
            continue;
        }
        entries.push(Entry {
            name,
            folder: about.is_dir(),
            size: about.len(),
            changed: about.modified().ok().and_then(|at| at.try_into().ok()),
        });
    }
    Ok(entries)
}

/// Folders first, then by name or with the newest first. Files of another kind are left out.
pub fn arrange(
    entries: &[Entry],
    kinds: &Kinds,
    filter: Option<&Filter>,
    files: bool,
    newest: bool,
) -> Vec<Entry> {
    let wanted = |entry: &&Entry| {
        entry.folder || files && filter.is_none_or(|filter| kinds.matches(&entry.name, filter))
    };
    let mut shown: Vec<Entry> = entries.iter().filter(wanted).cloned().collect();
    shown.sort_by(|a, b| {
        let time = if newest {
            b.changed.cmp(&a.changed)
        } else {
            Ordering::Equal
        };
        let folders = b.folder.cmp(&a.folder);
        folders.then(time).then_with(|| natural(&a.name, &b.name))
    });
    shown
}

/// `2.txt` before `10.txt`, whatever the case.
fn natural(a: &OsStr, b: &OsStr) -> Ordering {
    let (first, second) = (a.to_string_lossy(), b.to_string_lossy());
    let (first, second) = (first.to_lowercase(), second.to_lowercase());
    let (mut x, mut y) = (first.as_str(), second.as_str());
    while !x.is_empty() && !y.is_empty() {
        let digits = |text: &str| text.bytes().take_while(u8::is_ascii_digit).count();
        let (m, n) = (digits(x), digits(y));
        let order = if m > 0 && n > 0 {
            let (p, q) = (
                x[..m].trim_start_matches('0'),
                y[..n].trim_start_matches('0'),
            );
            (x, y) = (&x[m..], &y[n..]);
            p.len().cmp(&q.len()).then_with(|| p.cmp(q))
        } else {
            let (p, q) = (x.chars().next().unwrap(), y.chars().next().unwrap());
            (x, y) = (&x[p.len_utf8()..], &y[q.len_utf8()..]);
            p.cmp(&q)
        };
        if order != Ordering::Equal {
            return order;
        }
    }
    x.len().cmp(&y.len()).then_with(|| a.cmp(b))
}

pub struct Place {
    pub name: String,
    pub path: PathBuf,
}

/// The person's folders that exist, and what is plugged in.
pub fn places(home: &Path) -> Vec<Place> {
    let mut places = vec![Place {
        name: "Home".into(),
        path: home.to_owned(),
    }];
    for (key, name) in [
        ("XDG_DOWNLOAD_DIR", "Downloads"),
        ("XDG_PICTURES_DIR", "Pictures"),
        ("XDG_DOCUMENTS_DIR", "Documents"),
        ("XDG_MUSIC_DIR", "Music"),
        ("XDG_VIDEOS_DIR", "Videos"),
    ] {
        let path = user_folder(key, name);
        if path.is_dir() {
            let name = name.into();
            places.push(Place { name, path });
        }
    }
    let user = home.file_name().unwrap_or_default();
    for drives in [Path::new("/run/media").join(user), "/media".into()] {
        let found = std::fs::read_dir(drives).into_iter().flatten().flatten();
        for drive in found.take(20).filter(|drive| drive.path().is_dir()) {
            places.push(Place {
                name: drive.file_name().to_string_lossy().into_owned(),
                path: drive.path(),
            });
        }
    }
    places
}

pub fn size(bytes: u64) -> String {
    let mut value = bytes as f64;
    if bytes < 1000 {
        return format!("{bytes} B");
    }
    for unit in ["kB", "MB", "GB"] {
        value /= 1000.0;
        if value < 999.5 {
            return format!("{value:.*} {unit}", usize::from(value < 9.95));
        }
    }
    format!("{:.1} TB", value / 1000.0)
}

/// Why a name cannot be used for a new file or folder.
pub fn refuse(name: &str) -> Option<&'static str> {
    if name.is_empty() {
        Some("Type a name first.")
    } else if name.contains(['/', '\0']) || name == "." || name == ".." {
        Some("A name cannot contain a slash.")
    } else if name.len() > 255 {
        Some("The name is too long.")
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(name: &str, folder: bool, second: i64) -> Entry {
        Entry {
            name: name.into(),
            folder,
            size: 1,
            changed: Timestamp::from_second(second).ok(),
        }
    }

    fn names(entries: &[Entry]) -> Vec<&str> {
        entries.iter().map(|e| e.name.to_str().unwrap()).collect()
    }

    #[test]
    fn folders_come_first_and_numbers_count() {
        let all = [
            entry("b10.png", false, 1),
            entry("B2.png", false, 3),
            entry("a.txt", false, 2),
            entry("Zoo", true, 0),
        ];
        let kinds = Kinds::default();
        let shown = arrange(&all, &kinds, None, true, false);
        assert_eq!(names(&shown), ["Zoo", "a.txt", "B2.png", "b10.png"]);
        let shown = arrange(&all, &kinds, None, true, true);
        assert_eq!(names(&shown), ["Zoo", "B2.png", "a.txt", "b10.png"]);
        let pictures = Filter {
            patterns: vec!["*.png".into()],
            ..Default::default()
        };
        let shown = arrange(&all, &kinds, Some(&pictures), true, false);
        assert_eq!(names(&shown), ["Zoo", "B2.png", "b10.png"]);
        assert_eq!(names(&arrange(&all, &kinds, None, false, false)), ["Zoo"]);
    }

    #[test]
    fn hidden_and_strange_files_are_not_shown() {
        let folder = tempfile::tempdir().unwrap();
        for name in ["seen", ".hidden"] {
            std::fs::write(folder.path().join(name), "12").unwrap();
        }
        std::os::unix::fs::symlink("nowhere", folder.path().join("broken")).unwrap();
        std::os::unix::net::UnixListener::bind(folder.path().join("socket")).unwrap();
        let found = read(folder.path()).unwrap();
        assert_eq!(names(&found), ["seen"]);
        assert_eq!((found[0].size, found[0].folder), (2, false));
        assert!(read(&folder.path().join("seen")).is_err());
    }

    #[test]
    fn sizes_are_short() {
        assert_eq!(size(999), "999 B");
        assert_eq!(size(1500), "1.5 kB");
        assert_eq!(size(12_345_678), "12 MB");
        assert_eq!(size(3_000_000_000_000), "3.0 TB");
    }

    #[test]
    fn names_stay_in_their_folder() {
        assert!(refuse("a.txt").is_none() && refuse("...").is_none());
        for name in ["", "..", "a/b", "/etc", &"x".repeat(256)] {
            assert!(refuse(name).is_some(), "{name}");
        }
    }
}
