//! Starts the login's sound server. Every daemon belongs to the PAM session, so
//! ending the session also ends it. PipeWire is kept running: its programs depend on
//! each other, so when one of them ends, all start again.
use crate::trusted_program;
use anyhow::{Context, Result, bail, ensure};
use rustix::{
    event::{PollFd, PollFlags, poll},
    process::{Pid, PidfdFlags, pidfd_open},
};
use serde_json::json;
use std::{
    fs::File,
    io::Write,
    os::unix::fs::FileTypeExt,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};
use tarot::device::AudioService;
use tarot_core::session::RecoveryBudget;

const PULSEAUDIO: &str = "/usr/bin/pulseaudio";
const PIPEWIRE: &str = "/usr/bin/pipewire";
/// Started once PipeWire accepts connections: session policy, then the
/// PulseAudio-compatible server used by Tarot and most applications.
const PIPEWIRE_CLIENTS: [&str; 2] = ["/usr/bin/wireplumber", "/usr/bin/pipewire-pulse"];
const STARTUP: Duration = Duration::from_secs(5);
const POLL: Duration = Duration::from_millis(20);
/// After several quick failures in a row.
const SELDOM: Duration = Duration::from_secs(600);

/// Start it beside the session; nothing waits for sound.
pub fn start(provider: AudioService, runtime: PathBuf, log: File) -> std::io::Result<()> {
    std::thread::Builder::new()
        .name("tarot-audio".into())
        .spawn(move || run(provider, &runtime, log))?;
    Ok(())
}

fn run(provider: AudioService, runtime: &Path, mut log: File) {
    let mut budget = RecoveryBudget::default();
    loop {
        let started = Instant::now();
        let ended = match provider {
            AudioService::External => record(&mut log, provider, json!({"managed": false})),
            // It forks away from here, and the apps' library starts it again.
            AudioService::PulseAudio => pulse_audio(&mut log),
            AudioService::PipeWire => pipewire(runtime, &mut log),
        };
        if let Err(error) = &ended {
            let event = json!({"event": "audio-service-error", "error": error.to_string()});
            let _ = writeln!(log, "{event}");
        }
        if provider != AudioService::PipeWire {
            return;
        }
        let wait = budget.failed(started.elapsed()).unwrap_or(SELDOM);
        std::thread::sleep(wait);
    }
}

fn record(log: &mut File, provider: AudioService, detail: serde_json::Value) -> Result<()> {
    let mut event = json!({"event": "audio-service", "provider": provider});
    if let (Some(event), serde_json::Value::Object(detail)) = (event.as_object_mut(), detail) {
        event.extend(detail);
    }
    Ok(writeln!(log, "{event}")?)
}

fn daemon(program: &str, arguments: &[&str], log: &File) -> Result<Child> {
    trusted_program(Path::new(program))?;
    Command::new(program)
        .args(arguments)
        .env_remove("DISPLAY")
        .env_remove("PULSE_SERVER")
        .stdin(Stdio::null())
        .stdout(log.try_clone()?)
        .stderr(log.try_clone()?)
        .spawn()
        .with_context(|| format!("starting {program}"))
}

/// Forks into the background and exits once the server is ready.
fn pulse_audio(log: &mut File) -> Result<()> {
    let mut child = daemon(PULSEAUDIO, &["--start", "--log-target=stderr"], log)?;
    let deadline = Instant::now() + STARTUP;
    loop {
        if let Some(status) = child.try_wait()? {
            record(
                log,
                AudioService::PulseAudio,
                json!({"code": status.code(), "success": status.success()}),
            )?;
            ensure!(status.success(), "User audio daemon startup failed");
            return Ok(());
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            bail!("User audio daemon startup exceeded five seconds");
        }
        std::thread::sleep(POLL);
    }
}

/// The running programs; none outlives the others.
struct Together(Vec<Child>);

impl Drop for Together {
    fn drop(&mut self) {
        for child in &mut self.0 {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

impl Together {
    /// Block until one of them has ended.
    fn wait(&mut self) -> Result<u32> {
        let mut handles = Vec::new();
        for child in &self.0 {
            let pid = Pid::from_raw(child.id() as i32).context("invalid audio PID")?;
            handles.push(pidfd_open(pid, PidfdFlags::empty())?);
        }
        let mut ready: Vec<_> = handles
            .iter()
            .map(|handle| PollFd::new(handle, PollFlags::IN))
            .collect();
        loop {
            match poll(&mut ready, None) {
                Ok(_) => break,
                Err(rustix::io::Errno::INTR) => {}
                Err(error) => return Err(error.into()),
            }
        }
        let first = ready.iter().position(|one| !one.revents().is_empty());
        Ok(self.0[first.unwrap_or(0)].id())
    }
}

/// Returns, always with an error, when it no longer runs.
fn pipewire(runtime: &Path, log: &mut File) -> Result<()> {
    let mut server = daemon(PIPEWIRE, &[], log)?;
    wait_for_socket(&mut server, &runtime.join("pipewire-0"), STARTUP)?;
    let mut running = Together(vec![server]);
    for program in PIPEWIRE_CLIENTS {
        running.0.push(daemon(program, &[], log)?);
    }
    let pids: Vec<u32> = running.0.iter().map(Child::id).collect();
    record(
        log,
        AudioService::PipeWire,
        json!({"pids": pids, "success": true}),
    )?;
    let ended = running.wait()?;
    drop(running);
    // A crash leaves it, and it would pass for that of the next one.
    let _ = std::fs::remove_file(runtime.join("pipewire-0"));
    bail!("The audio program with PID {ended} ended")
}

fn wait_for_socket(server: &mut Child, socket: &Path, limit: Duration) -> Result<()> {
    let deadline = Instant::now() + limit;
    loop {
        if let Some(status) = server.try_wait()? {
            bail!("PipeWire exited during startup: {status}");
        }
        if std::fs::symlink_metadata(socket).is_ok_and(|entry| entry.file_type().is_socket()) {
            return Ok(());
        }
        if Instant::now() >= deadline {
            let _ = server.kill();
            let _ = server.wait();
            bail!("PipeWire did not open its socket in time");
        }
        std::thread::sleep(POLL);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sleeping() -> Child {
        Command::new("sleep").arg("30").spawn().unwrap()
    }

    #[test]
    fn when_one_audio_program_ends_all_do() {
        let mut together = Together(vec![sleeping(), sleeping()]);
        together.0.push(Command::new("true").spawn().unwrap());
        let (first, last) = (together.0[0].id(), together.0[2].id());
        assert_eq!(together.wait().unwrap(), last);
        drop(together);
        assert!(!Path::new(&format!("/proc/{first}")).exists());
    }

    #[test]
    fn pipewire_counts_as_started_only_with_a_live_server_and_a_real_socket() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("pipewire-0");
        let short = Duration::from_millis(60);
        let mut server = sleeping();
        std::fs::write(&path, "not a socket").unwrap();
        assert!(wait_for_socket(&mut server, &path, short).is_err());
        assert!(
            server.try_wait().unwrap().is_some(),
            "a hung server is ended"
        );
        std::fs::remove_file(&path).unwrap();
        let _listener = std::os::unix::net::UnixListener::bind(&path).unwrap();
        let mut server = sleeping();
        wait_for_socket(&mut server, &path, short).unwrap();
        server.kill().unwrap();
        server.wait().unwrap();
        assert!(
            wait_for_socket(&mut server, &path, short).is_err(),
            "a stale socket does not hide an exited server"
        );
    }
}
