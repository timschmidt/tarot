//! Turns any file or stream into samples. ffmpeg does it in its own process, so a
//! broken file can end only that process.
use super::{Location, RATE};
use anyhow::{Context, Result, ensure};
use std::{
    ffi::OsString,
    io::Read,
    process::{Child, ChildStdout, Command, Stdio},
    sync::{Arc, Mutex},
    thread::JoinHandle,
};

pub struct Decoder {
    child: Arc<Mutex<Child>>,
    samples: ChildStdout,
    errors: Option<JoinHandle<String>>,
}

/// Ends a decoder that another thread reads from.
pub struct Stop(Arc<Mutex<Child>>);

impl Stop {
    pub fn stop(&mut self) {
        let _ = self.0.lock().unwrap().kill();
    }
}

/// What ffmpeg may open: a file must not lead it to the network or to other files.
pub fn input(location: &Location) -> Result<Vec<OsString>> {
    Ok(match location {
        Location::File(path) => {
            ensure!(path.is_absolute(), "{} is not a full path", path.display());
            let mut name = OsString::from("file:");
            name.push(path);
            vec![
                "-protocol_whitelist".into(),
                "file".into(),
                "-i".into(),
                name,
            ]
        }
        Location::Web(address) => {
            let secure = address.starts_with("https://");
            ensure!(
                secure || address.starts_with("http://"),
                "{address} is not a web address"
            );
            let mut arguments: Vec<OsString> = [
                "-protocol_whitelist",
                "http,https,tcp,tls,crypto",
                "-user_agent",
                crate::web::AGENT,
                "-reconnect",
                "1",
                "-reconnect_streamed",
                "1",
                "-reconnect_delay_max",
                "5",
                "-i",
            ]
            .map(Into::into)
            .into();
            arguments.push(address.into());
            arguments
        }
    })
}

impl Decoder {
    pub fn start(location: &Location, position: f64, speed: f32) -> Result<Self> {
        let mut command = Command::new("ffmpeg");
        command.args(["-nostdin", "-v", "error"]);
        if position > 0.0 {
            command.arg("-ss").arg(format!("{position:.3}"));
        }
        command.args(input(location)?);
        command.args(["-map", "0:a:0", "-vn"]);
        if (speed - 1.0).abs() > 0.01 {
            command.arg("-af").arg(format!("atempo={speed:.2}"));
        }
        let rate = RATE.to_string();
        command.args(["-f", "s16le", "-ac", "2", "-ar", &rate, "pipe:1"]);
        let mut child = command
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .context("ffmpeg, which plays every format, is not installed")?;
        let samples = child.stdout.take().expect("a pipe");
        let mut errors = child.stderr.take().expect("a pipe");
        let errors = std::thread::spawn(move || {
            // It may say more than anyone reads, and must not wait for that.
            let mut text = Vec::new();
            let _ = errors.by_ref().take(4096).read_to_end(&mut text);
            let _ = std::io::copy(&mut errors, &mut std::io::sink());
            String::from_utf8_lossy(&text).into_owned()
        });
        Ok(Self {
            child: Arc::new(Mutex::new(child)),
            samples,
            errors: Some(errors),
        })
    }

    pub fn stopper(&self) -> Stop {
        Stop(self.child.clone())
    }

    /// Fill the buffer with whole samples. Zero is the end.
    pub fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        let mut length = 0;
        while length < buffer.len() {
            match self.samples.read(&mut buffer[length..]) {
                Ok(0) => break,
                Ok(more) => length += more,
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
                Err(error) => return Err(error),
            }
        }
        Ok(length - length % super::FRAME)
    }

    /// After the end: whether it was the track's, or why not.
    pub fn finish(&mut self) -> Result<(), String> {
        let status = self.child.lock().unwrap().wait();
        let errors = self.errors.take().and_then(|thread| thread.join().ok());
        match status {
            Ok(status) if status.success() => Ok(()),
            _ => {
                let errors = errors.unwrap_or_default();
                let last = errors.lines().rev().find(|line| !line.trim().is_empty());
                // "[mp3 @ 0x55...] Invalid data" without the part nobody understands.
                let reason = last.map_or("It cannot be played", |line| {
                    line.rsplit("] ").next().unwrap_or(line).trim()
                });
                Err(reason.to_owned())
            }
        }
    }
}

impl Drop for Decoder {
    fn drop(&mut self) {
        let mut child = self.child.lock().unwrap();
        let _ = child.kill();
        let _ = child.wait();
    }
}
