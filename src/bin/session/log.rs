//! The session's log: what the compositor, the audio service and the apps print. It is
//! bounded, so that neither many logins nor one noisy app fill the phone's storage.
use anyhow::{Context, Result};
use rustix::{
    event::{PollFd, PollFlags, poll},
    fs::inotify::{self, CreateFlags, WatchFlags},
};
use std::{
    fs::{self, File, OpenOptions},
    io::Write,
    mem::MaybeUninit,
    os::{fd::OwnedFd, unix::fs::OpenOptionsExt},
    path::{Path, PathBuf},
    time::Duration,
};

/// Logs of this many logins stay, this one included.
const LOGINS: usize = 10;
/// Of one login; the part before that is kept once.
const MOST: u64 = 4 << 20;
/// A program that prints without end is looked at this often, not at each line.
const PAUSE: Duration = Duration::from_secs(1);

/// A new log in the private folder `folder`. Writers all append.
pub fn create(folder: &Path, stamp: u64) -> Result<File> {
    remove_old(folder);
    let path = folder.join(format!("session-{stamp}-{}.log", std::process::id()));
    let file = OpenOptions::new()
        .append(true)
        .create_new(true)
        .mode(0o600)
        .open(&path)?;
    bound(path).context("watching the session log")?;
    Ok(file)
}

fn remove_old(folder: &Path) {
    let mut logs: Vec<_> = fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
        .filter(|entry| {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            name.starts_with("session-") && name.contains(".log")
        })
        .filter_map(|entry| Some((entry.metadata().ok()?.modified().ok()?, entry.path())))
        .collect();
    logs.sort();
    let extra = (logs.len() + 1).saturating_sub(LOGINS);
    for (_, path) in &logs[..extra] {
        let _ = fs::remove_file(path);
    }
}

/// Waits for writes; a quiet session does not wake it.
fn bound(path: PathBuf) -> Result<()> {
    let changes = inotify::init(CreateFlags::CLOEXEC | CreateFlags::NONBLOCK)?;
    inotify::add_watch(&changes, &path, WatchFlags::MODIFY)?;
    std::thread::Builder::new()
        .name("tarot-log".into())
        .spawn(move || {
            while wait(&changes).is_ok() {
                let long = fs::metadata(&path).is_ok_and(|about| about.len() > MOST);
                if long && let Err(error) = turn_over(&path) {
                    eprintln!("Tarot session: cannot shorten the log: {error:#}");
                    return;
                }
                std::thread::sleep(PAUSE);
            }
        })?;
    Ok(())
}

fn wait(changes: &OwnedFd) -> rustix::io::Result<()> {
    loop {
        match poll(&mut [PollFd::new(changes, PollFlags::IN)], None) {
            Ok(_) => break,
            Err(rustix::io::Errno::INTR) => {}
            Err(error) => return Err(error),
        }
    }
    let mut buffer = [MaybeUninit::<u8>::uninit(); 4096];
    let mut reader = inotify::Reader::new(changes, &mut buffer);
    while reader.next().is_ok() {}
    Ok(())
}

/// Programs hold the file open, so it is emptied, not replaced.
fn turn_over(path: &Path) -> Result<()> {
    let mut old = path.as_os_str().to_owned();
    old.push(".old");
    let mut from = File::open(path)?;
    let mut to = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(old)?;
    // Not more than it held just now, however fast it grows.
    let length = from.metadata()?.len().min(2 * MOST);
    std::io::copy(&mut std::io::Read::take(&mut from, length), &mut to)?;
    let mut log = OpenOptions::new().append(true).open(path)?;
    log.set_len(0)?;
    writeln!(log, "{}", serde_json::json!({"event":"log-shortened"}))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn old_logs_go_and_a_long_one_is_cut() {
        let room = tempfile::tempdir().unwrap();
        for login in 0..15 {
            let path = room.path().join(format!("session-{login}-1.log"));
            let file = File::create(path).unwrap();
            let age = Duration::from_secs(1000 - login);
            file.set_modified(std::time::SystemTime::now() - age)
                .unwrap();
        }
        fs::write(room.path().join("notes"), "stay").unwrap();
        let mut log = create(room.path(), 99).unwrap();
        let count = || fs::read_dir(room.path()).unwrap().count();
        assert_eq!(count(), LOGINS + 1);
        assert!(!room.path().join("session-5-1.log").exists());
        assert!(room.path().join("session-6-1.log").exists());
        let mut app = log.try_clone().unwrap();
        writeln!(log, "first").unwrap();
        app.write_all(&vec![b'x'; MOST as usize]).unwrap();
        let path = room
            .path()
            .join(format!("session-99-{}.log", std::process::id()));
        let old = room
            .path()
            .join(format!("session-99-{}.log.old", std::process::id()));
        for _ in 0..500 {
            if fs::read_to_string(&path).unwrap().contains("log-shortened") {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        writeln!(app, "later").unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("log-shortened") && text.ends_with("later\n"));
        assert!(fs::read(&old).unwrap().starts_with(b"first\n"));
        assert_eq!(fs::metadata(old).unwrap().permissions().mode() & 0o077, 0);
    }
}
