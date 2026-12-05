//! The infrared transmitter, through the kernel's LIRC interface.
use super::signal::{Flashes, Signal};
use anyhow::{Context, Result, bail};
use std::{
    fs::{self, File, OpenOptions},
    io::Write,
    os::fd::AsRawFd,
    path::PathBuf,
    sync::mpsc::{Receiver, SyncSender, TrySendError, sync_channel},
    time::Duration,
};

const GET_FEATURES: libc::c_ulong = 0x8004_6900;
const SET_SEND_MODE: libc::c_ulong = 0x4004_6911;
const SET_SEND_CARRIER: libc::c_ulong = 0x4004_6913;
const CAN_SEND_PULSE: u32 = 2;
const MODE_PULSE: u32 = 2;

fn control(file: &File, request: libc::c_ulong, value: &mut u32) -> std::io::Result<()> {
    // SAFETY: these requests read or write exactly one u32.
    match unsafe { libc::ioctl(file.as_raw_fd(), request as _, value) } {
        0.. => Ok(()),
        _ => Err(std::io::Error::last_os_error()),
    }
}

fn open() -> Result<File> {
    let mut paths: Vec<PathBuf> = fs::read_dir("/dev")?
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .is_some_and(|name| name.as_encoded_bytes().starts_with(b"lirc"))
        })
        .collect();
    paths.sort();
    let mut refused = None;
    for path in paths {
        match OpenOptions::new().read(true).write(true).open(&path) {
            Ok(file) => {
                let mut features = 0;
                if control(&file, GET_FEATURES, &mut features).is_ok()
                    && features & CAN_SEND_PULSE != 0
                {
                    control(&file, SET_SEND_MODE, &mut { MODE_PULSE })?;
                    return Ok(file);
                }
            }
            Err(error) => {
                refused = Some(
                    anyhow::Error::new(error).context(format!("Cannot use {}", path.display())),
                )
            }
        }
    }
    match refused {
        Some(error) => Err(error),
        None => bail!("This phone has no infrared transmitter"),
    }
}

fn send(file: &mut File, flashes: &Flashes) -> Result<()> {
    control(file, SET_SEND_CARRIER, &mut { flashes.carrier })
        .context("The carrier is not supported")?;
    for frame in &flashes.frames {
        let bytes: Vec<u8> = frame
            .times
            .iter()
            .flat_map(|time| time.to_ne_bytes())
            .collect();
        let written = file
            .write(&bytes)
            .context("The transmitter refused the signal")?;
        anyhow::ensure!(
            written == bytes.len(),
            "The transmitter took only a part of the signal"
        );
        std::thread::sleep(Duration::from_micros(frame.pause.into()));
    }
    Ok(())
}

/// Sends from its own thread, one signal after the other.
pub struct Transmitter {
    signals: SyncSender<(Signal, u32)>,
}

impl Transmitter {
    /// `tell` gets the result of every signal.
    pub fn new(tell: impl Fn(Result<()>) + Send + 'static) -> Self {
        // One may wait. More would go on after the finger has lifted.
        let (signals, queue): (_, Receiver<(Signal, u32)>) = sync_channel(1);
        std::thread::spawn(move || {
            let mut device = None;
            for (signal, press) in queue {
                let sent = (|| {
                    let file = match &mut device {
                        Some(file) => file,
                        none => none.insert(open()?),
                    };
                    send(file, &signal.flashes(press))
                })();
                if sent.is_err() {
                    device = None;
                }
                tell(sent);
            }
        });
        Self { signals }
    }

    /// False if the one before is not finished.
    pub fn send(&self, signal: &Signal, press: u32) -> bool {
        !matches!(
            self.signals.try_send((signal.clone(), press)),
            Err(TrySendError::Full(_))
        )
    }
}
