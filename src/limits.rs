//! What an app may take from the shell. When memory runs out the kernel ends an app
//! before the shell, the lock screen or the keyboard, and apps with many open files
//! cannot use up those of the compositor.
use rustix::process::{Pid, Resource, Rlimit, getrlimit, prlimit, setrlimit};
use std::{fs, sync::OnceLock};

/// Each window and picture buffer that an app shares is an open file here too.
const OPEN_FILES: u64 = 16 * 1024;
/// Of 1000. Enough that a big shell still outlives a small app.
const APP_BADNESS: i32 = 300;
/// The phone service holds little and must ring, but the session can do without it.
const SERVICE_BADNESS: i32 = 100;

/// The limit this session began with, which programs expect.
static INHERITED: OnceLock<Rlimit> = OnceLock::new();

/// Once, before anything is started.
pub fn raise_own() {
    let inherited = getrlimit(Resource::Nofile);
    let wanted = inherited
        .maximum
        .map_or(OPEN_FILES, |most| most.min(OPEN_FILES));
    let _ = INHERITED.set(inherited);
    if inherited.current.is_some_and(|now| now < wanted) {
        let raised = Rlimit {
            current: Some(wanted),
            maximum: inherited.maximum,
        };
        if let Err(error) = setrlimit(Resource::Nofile, raised) {
            tracing::warn!(%error, "the limit for open files stays low");
        }
    }
}

pub fn application(pid: u32) {
    started(pid, APP_BADNESS);
}

pub fn service(pid: u32) {
    started(pid, SERVICE_BADNESS);
}

/// From outside, as soon as the program runs. What it starts itself gets the same.
fn started(pid: u32, badness: i32) {
    // Fails only for a program that is gone already.
    let _ = fs::write(format!("/proc/{pid}/oom_score_adj"), badness.to_string());
    if let (Some(inherited), Some(pid)) = (INHERITED.get(), Pid::from_raw(pid as i32)) {
        let _ = prlimit(Some(pid), Resource::Nofile, *inherited);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn apps_give_way_and_get_the_usual_number_of_files() {
        raise_own();
        let own = getrlimit(Resource::Nofile);
        let inherited = INHERITED.get().unwrap();
        assert!(own.current >= inherited.current);
        for (start, badness) in [(application as fn(u32), 300), (service, 100)] {
            let mut child = std::process::Command::new("sleep")
                .arg("30")
                .spawn()
                .unwrap();
            start(child.id());
            let read = |file| fs::read_to_string(format!("/proc/{}/{file}", child.id())).unwrap();
            let (score, limits) = (read("oom_score_adj"), read("limits"));
            child.kill().unwrap();
            child.wait().unwrap();
            // A session that itself runs with more keeps that.
            assert!(score.trim().parse::<i32>().unwrap() >= badness);
            let files = limits
                .lines()
                .find(|line| line.starts_with("Max open files"))
                .unwrap();
            let soft = files.split_whitespace().nth(3).unwrap().parse().ok();
            assert_eq!(soft, inherited.current, "{files}");
        }
    }
}
