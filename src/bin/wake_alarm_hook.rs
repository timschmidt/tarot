//! elogind system-sleep hook that wakes the phone for alarms.
//!
//! Before sleep it reads each logged-in user's next due time, which Tarot's phone
//! service keeps in `$XDG_RUNTIME_DIR/tarot-alarms/next`, and sets the real-time
//! clock to wake the phone shortly before the earliest. After sleep it clears the
//! clock's alarm. A file counts only when it and its runtime folder belong to the
//! same user. Errors are logged, never fatal to sleep.
use anyhow::{Context, Result};
use std::{
    fs,
    io::Read,
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

/// Awake this long before the alarm, so that it rings on time.
const LEAD: i64 = 15;

struct Roots {
    users: PathBuf,
    wakealarm: PathBuf,
}

impl Roots {
    fn system() -> Self {
        Self {
            users: "/run/user".into(),
            wakealarm: "/sys/class/rtc/rtc0/wakealarm".into(),
        }
    }
}

/// One user's next due time, if its file is theirs and sensible.
fn due_time(folder: &Path) -> Option<i64> {
    let owner = fs::symlink_metadata(folder).ok()?;
    let path = folder.join("tarot-alarms/next");
    let meta = fs::symlink_metadata(&path).ok()?;
    if !owner.is_dir() || !meta.is_file() || meta.uid() != owner.uid() || meta.len() > 32 {
        return None;
    }
    let mut text = String::new();
    fs::OpenOptions::new()
        .read(true)
        .custom_flags(rustix::fs::OFlags::NOFOLLOW.bits() as i32)
        .open(&path)
        .ok()?
        .take(32)
        .read_to_string(&mut text)
        .ok()?;
    text.trim().parse().ok()
}

/// When to wake: the earliest alarm still ahead, a little early.
fn wake_time(roots: &Roots, now: i64) -> Option<i64> {
    let due = fs::read_dir(&roots.users)
        .ok()?
        .flatten()
        .filter(|entry| {
            entry
                .file_name()
                .to_str()
                .is_some_and(|name| name.parse::<u32>().is_ok())
        })
        .filter_map(|entry| due_time(&entry.path()))
        .filter(|due| *due > now + 2)
        .min()?;
    Some((due - LEAD).max(now + 2))
}

fn set_alarm(roots: &Roots, at: Option<i64>) -> Result<()> {
    // The clock takes a new alarm only once the old one is cleared.
    fs::write(&roots.wakealarm, "0").context("clearing the wake alarm")?;
    if let Some(at) = at {
        fs::write(&roots.wakealarm, at.to_string()).context("setting the wake alarm")?;
    }
    Ok(())
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if !rustix::process::geteuid().is_root() {
        eprintln!("tarot-wake-alarm: root only; nothing changed");
        return;
    }
    let roots = Roots::system();
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs() as i64);
    let result = match args.first().map(String::as_str) {
        Some("pre") => match wake_time(&roots, now) {
            Some(at) => set_alarm(&roots, Some(at))
                .map(|()| format!("waking in {} s for an alarm", at - now)),
            None => Ok("no alarm ahead".into()),
        },
        Some("post") => set_alarm(&roots, None).map(|()| "wake alarm cleared".into()),
        _ => Ok("ignored".into()),
    };
    match result {
        Ok(message) => eprintln!("tarot-wake-alarm {}: {message}", args.join(" ")),
        Err(error) => eprintln!("tarot-wake-alarm {}: {error:#}", args.join(" ")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_earliest_alarm_ahead_wakes_the_phone() {
        let root = tempfile::tempdir().unwrap();
        let roots = Roots {
            users: root.path().to_owned(),
            wakealarm: root.path().join("wakealarm"),
        };
        for (user, due) in [
            ("1000", "1000300\n"),
            ("1001", "1000100"),
            ("1002", "999990"),
            ("tmp", "1000050"),
        ] {
            fs::create_dir_all(root.path().join(user).join("tarot-alarms")).unwrap();
            fs::write(root.path().join(user).join("tarot-alarms/next"), due).unwrap();
        }
        // A link is not a user's own file.
        fs::create_dir_all(root.path().join("1003/tarot-alarms")).unwrap();
        std::os::unix::fs::symlink(
            root.path().join("1001/tarot-alarms/next"),
            root.path().join("1003/tarot-alarms/next"),
        )
        .unwrap();
        assert_eq!(wake_time(&roots, 1_000_000), Some(1_000_100 - LEAD));
        // Just before it, the phone wakes at once rather than late.
        assert_eq!(wake_time(&roots, 1_000_095), Some(1_000_097));
        assert_eq!(wake_time(&roots, 2_000_000), None);
        set_alarm(&roots, Some(5)).unwrap();
        assert_eq!(fs::read_to_string(&roots.wakealarm).unwrap(), "5");
    }
}
