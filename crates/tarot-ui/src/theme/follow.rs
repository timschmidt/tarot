//! How Tarot's other programs learn the theme and text size: they read the shell's
//! settings file, and the kernel tells them when it is replaced. Nothing is polled.
use rustix::fs::inotify;
use std::{
    ffi::OsString,
    io::Read,
    os::{
        fd::{AsFd, BorrowedFd, OwnedFd},
        unix::ffi::OsStrExt,
    },
    path::{Path, PathBuf},
};
use tarot_core::appearance::Settings;

/// Set by the shell for the programs it starts, as its settings may be elsewhere.
pub const VARIABLE: &str = "TAROT_SETTINGS";
const MOST: u64 = 64 * 1024;

pub fn path() -> Option<PathBuf> {
    find(|name| std::env::var_os(name))
}

fn find(variable: impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    let absolute = |name| {
        variable(name)
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
    };
    absolute(VARIABLE).or_else(|| {
        absolute("XDG_CONFIG_HOME")
            .or_else(|| absolute("HOME").map(|home| home.join(".config")))
            .map(|base| base.join("tarot/settings.toml"))
    })
}

/// What the file says. Without the file, or with one that cannot be read, the look is
/// the ordinary one: no program may fail for its colours.
pub fn read(path: &Path) -> Settings {
    let mut text = String::new();
    // Asked first: opening a pipe would wait for its other end.
    let plain = std::fs::metadata(path).is_ok_and(|about| about.is_file());
    let read = plain
        && std::fs::File::open(path)
            .and_then(|file| file.take(MOST).read_to_string(&mut text))
            .is_ok();
    if read {
        parse(&text)
    } else {
        Settings::default()
    }
}

fn parse(text: &str) -> Settings {
    toml::from_str::<toml::Table>(text)
        .ok()
        .and_then(|mut table| table.remove("appearance")?.try_into().ok())
        .unwrap_or_default()
}

/// Readable when something happened in the settings' folder.
pub struct Watch {
    events: OwnedFd,
    path: PathBuf,
}

impl Watch {
    pub fn new(path: PathBuf) -> rustix::io::Result<Self> {
        let events = inotify::init(inotify::CreateFlags::CLOEXEC | inotify::CreateFlags::NONBLOCK)?;
        // The file is replaced as a whole, so the folder is what tells.
        inotify::add_watch(
            &events,
            path.parent().unwrap_or(Path::new("/")),
            inotify::WatchFlags::MOVED_TO | inotify::WatchFlags::CLOSE_WRITE,
        )?;
        Ok(Self { events, path })
    }

    /// Take what happened. The new settings, if the file was written since.
    pub fn changed(&self) -> Option<Settings> {
        let mut buffer = [std::mem::MaybeUninit::uninit(); 2048];
        let mut reader = inotify::Reader::new(&self.events, &mut buffer);
        let mut ours = false;
        while let Ok(event) = reader.next() {
            ours |= event.events().contains(inotify::ReadFlags::QUEUE_OVERFLOW)
                || event
                    .file_name()
                    .zip(self.path.file_name())
                    .is_some_and(|(name, ours)| name.to_bytes() == ours.as_bytes());
        }
        ours.then(|| read(&self.path))
    }

    /// Sleep until the settings are written, on a thread of its own.
    pub fn wait(&self) -> Option<Settings> {
        loop {
            let events = rustix::event::PollFlags::IN;
            let mut ready = [rustix::event::PollFd::new(&self.events, events)];
            match rustix::event::poll(&mut ready, None) {
                Ok(_) => {}
                Err(rustix::io::Errno::INTR) => continue,
                Err(_) => return None,
            }
            if let Some(settings) = self.changed() {
                return Some(settings);
            }
        }
    }
}

impl AsFd for Watch {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.events.as_fd()
    }
}

/// Use what is saved now, and return what tells of changes.
pub fn start() -> Option<Watch> {
    let path = path()?;
    // Watching first: a change in between is then seen twice rather than never.
    let watch = Watch::new(path.clone()).ok();
    super::set(read(&path));
    watch
}

#[cfg(test)]
mod tests {
    use super::*;
    use tarot_core::appearance::{TextSize, Theme};

    #[test]
    fn the_shells_own_path_comes_first_and_relative_ones_are_ignored() {
        let with = |set: &'static [(&str, &str)]| {
            find(|name| {
                let (_, value) = set.iter().find(|(known, _)| *known == name)?;
                Some(value.into())
            })
            .map(|path| path.to_str().unwrap().to_owned())
        };
        for (set, path) in [
            (
                [(VARIABLE, "/x/s.toml"), ("HOME", "/home/a")].as_slice(),
                Some("/x/s.toml"),
            ),
            (
                &[(VARIABLE, "s.toml"), ("XDG_CONFIG_HOME", "/c")],
                Some("/c/tarot/settings.toml"),
            ),
            (
                &[("XDG_CONFIG_HOME", "c"), ("HOME", "/home/a")],
                Some("/home/a/.config/tarot/settings.toml"),
            ),
            (&[], None),
        ] {
            assert_eq!(with(set).as_deref(), path);
        }
    }

    #[test]
    fn only_the_appearance_is_taken_and_a_broken_file_is_the_ordinary_look() {
        // Sections of a newer version are none of this program's business.
        let newer = "version = 99\n[appearance]\ntheme = 'gold'\ntext_scale = 1.3\n[new]\na = 1\n";
        assert_eq!(
            parse(newer),
            Settings {
                theme: Theme::Gold,
                text: TextSize::Larger,
            }
        );
        for text in ["", "version = 8\n", "appearance = 3\n", "[appearance\n"] {
            assert_eq!(parse(text), Settings::default(), "{text}");
        }
        for path in ["/nonexistent", "/", "/dev/zero"] {
            assert_eq!(read(Path::new(path)), Settings::default());
        }
    }

    #[test]
    fn a_replaced_file_is_noticed_and_other_files_are_not() {
        let folder = std::env::temp_dir().join(format!("tarot-follow-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("settings.toml");
        let watch = Watch::new(path.clone()).unwrap();
        assert_eq!(watch.changed(), None);
        let new = folder.join("new");
        std::fs::write(&new, "[appearance]\ntheme = 'vellum'\n").unwrap();
        assert_eq!(watch.changed(), None);
        std::fs::rename(&new, &path).unwrap();
        assert_eq!(watch.wait().unwrap().theme, Theme::Vellum);
        assert_eq!(watch.changed(), None);
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
