//! Starts the login's sound server. Every daemon belongs to the PAM session, so
//! ending the session also ends it.
use crate::trusted_program;
use anyhow::{Context, Result, bail, ensure};
use serde_json::json;
use std::{
    fs::File,
    io::Write,
    os::unix::fs::FileTypeExt,
    path::Path,
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};
use tarot::device::AudioService;

const PULSEAUDIO: &str = "/usr/bin/pulseaudio";
const PIPEWIRE: &str = "/usr/bin/pipewire";
/// Started once PipeWire accepts connections: session policy, then the
/// PulseAudio-compatible server used by Tarot and most applications.
const PIPEWIRE_CLIENTS: [&str; 2] = ["/usr/bin/wireplumber", "/usr/bin/pipewire-pulse"];
const STARTUP: Duration = Duration::from_secs(5);
const POLL: Duration = Duration::from_millis(20);

pub fn start(provider: AudioService, runtime: &Path, log: &mut File) -> Result<()> {
    match provider {
        AudioService::External => record(log, provider, json!({"managed": false})),
        AudioService::PulseAudio => pulse_audio(log),
        AudioService::PipeWire => pipewire(runtime, log),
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

fn pipewire(runtime: &Path, log: &mut File) -> Result<()> {
    let mut server = daemon(PIPEWIRE, &[], log)?;
    wait_for_socket(&mut server, &runtime.join("pipewire-0"), STARTUP)?;
    let mut pids = vec![server.id()];
    for program in PIPEWIRE_CLIENTS {
        pids.push(daemon(program, &[], log)?.id());
    }
    record(
        log,
        AudioService::PipeWire,
        json!({"pids": pids, "success": true}),
    )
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
