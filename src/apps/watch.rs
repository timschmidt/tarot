//! Waits for changes to the folders with desktop entries. They need not exist yet: a
//! new account has no folder of its own until its first app is installed.
use rustix::{
    event::{PollFd, PollFlags, Timespec, poll},
    fs::inotify::{self, CreateFlags, WatchFlags},
    io::{Errno, Result},
};
use std::{collections::HashSet, mem::MaybeUninit, os::fd::OwnedFd, path::PathBuf};

/// Installing a package touches many files; they are looked at once.
const SETTLE: Timespec = Timespec {
    tv_sec: 0,
    tv_nsec: 500_000_000,
};

pub struct Folders {
    fd: OwnedFd,
    paths: Vec<PathBuf>,
    /// Watches on the folders themselves, rather than on a parent of a missing one.
    found: HashSet<i32>,
}

impl Folders {
    pub fn new(paths: impl IntoIterator<Item = PathBuf>) -> Result<Self> {
        let mut folders = Self {
            fd: inotify::init(CreateFlags::CLOEXEC | CreateFlags::NONBLOCK)?,
            paths: paths.into_iter().collect(),
            found: HashSet::new(),
        };
        folders.find();
        Ok(folders)
    }

    /// Watch each folder, or the nearest parent in which it can appear. True if
    /// there is a folder that was not there before.
    fn find(&mut self) -> bool {
        let entries = WatchFlags::CREATE
            | WatchFlags::DELETE
            | WatchFlags::MOVED_FROM
            | WatchFlags::MOVED_TO
            | WatchFlags::CLOSE_WRITE
            | WatchFlags::ATTRIB;
        let appearing = WatchFlags::CREATE | WatchFlags::MOVED_TO | WatchFlags::MASK_ADD;
        let mut new = false;
        for path in &self.paths {
            // Again if a folder appears between looking for it and watching for it.
            loop {
                match inotify::add_watch(&self.fd, path, entries) {
                    Ok(watch) => {
                        new |= self.found.insert(watch);
                        break;
                    }
                    Err(Errno::NOENT) => {}
                    // It is there, but not for us.
                    Err(_) => break,
                }
                let mut missing = path.as_path();
                let Some(parent) = path.ancestors().skip(1).find(|parent| {
                    let there = parent.is_dir();
                    if !there {
                        missing = parent;
                    }
                    there
                }) else {
                    break;
                };
                if inotify::add_watch(&self.fd, parent, appearing).is_err() || !missing.is_dir() {
                    break;
                }
            }
        }
        new
    }

    /// Block until desktop entries may have changed. Nothing wakes up before that,
    /// except for what happens beside a folder that is still missing.
    pub fn changed(&mut self) -> Result<()> {
        loop {
            poll(&mut [PollFd::new(&self.fd, PollFlags::IN)], None)?;
            let mut changed = false;
            loop {
                changed |= self.read();
                if poll(&mut [PollFd::new(&self.fd, PollFlags::IN)], Some(&SETTLE))? == 0 {
                    break;
                }
            }
            if self.find() || changed {
                return Ok(());
            }
        }
    }

    fn read(&self) -> bool {
        let mut buffer = [MaybeUninit::<u8>::uninit(); 4096];
        let mut reader = inotify::Reader::new(&self.fd, &mut buffer);
        let mut changed = false;
        while let Ok(event) = reader.next() {
            changed |= self.found.contains(&event.wd());
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, sync::mpsc, time::Duration};

    /// Watch the folders from a thread, which reports each change.
    fn watch(paths: Vec<PathBuf>) -> mpsc::Receiver<()> {
        let mut folders = Folders::new(paths).unwrap();
        let (sender, changes) = mpsc::channel();
        std::thread::spawn(
            move || {
                while folders.changed().is_ok() && sender.send(()).is_ok() {}
            },
        );
        changes
    }
    fn expect(changes: &mpsc::Receiver<()>) {
        changes.recv_timeout(Duration::from_secs(10)).unwrap();
    }
    fn expect_none(changes: &mpsc::Receiver<()>) {
        assert!(changes.recv_timeout(Duration::from_millis(1200)).is_err());
    }

    #[test]
    fn a_folder_that_appears_later_is_watched_too() {
        let home = tempfile::tempdir().unwrap();
        let folder = home.path().join(".local/share/applications");
        let changes = watch(vec![folder.clone()]);
        fs::write(home.path().join("letter"), "").unwrap();
        expect_none(&changes);
        // One level at a time, as another program would make them.
        fs::create_dir(home.path().join(".local")).unwrap();
        std::thread::sleep(Duration::from_millis(700));
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("notes.desktop"), "").unwrap();
        expect(&changes);
        fs::write(folder.join("maps.desktop"), "").unwrap();
        expect(&changes);
        // It can go and come back.
        fs::remove_dir_all(&folder).unwrap();
        expect(&changes);
        fs::create_dir(&folder).unwrap();
        fs::write(folder.join("notes.desktop"), "").unwrap();
        expect(&changes);
    }

    #[test]
    fn folders_that_cannot_be_watched_do_not_stop_the_others() {
        let home = tempfile::tempdir().unwrap();
        let file = home.path().join("file");
        fs::write(&file, "").unwrap();
        let good = home.path().join("good");
        fs::create_dir(&good).unwrap();
        let locked = home.path().join("locked");
        fs::create_dir(&locked).unwrap();
        let mut none = fs::metadata(&locked).unwrap().permissions();
        std::os::unix::fs::PermissionsExt::set_mode(&mut none, 0);
        fs::set_permissions(&locked, none).unwrap();
        let changes = watch(vec![
            locked,
            file.join("below"),
            PathBuf::new(),
            good.clone(),
        ]);
        fs::write(good.join("notes.desktop"), "").unwrap();
        expect(&changes);
    }

    #[test]
    fn a_burst_of_changes_is_one() {
        let home = tempfile::tempdir().unwrap();
        let changes = watch(vec![home.path().to_owned()]);
        for number in 0..500 {
            fs::write(home.path().join(format!("{number}.desktop")), "").unwrap();
        }
        expect(&changes);
        expect_none(&changes);
    }
}
