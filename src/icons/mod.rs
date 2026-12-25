//! Application artwork is resolved and rasterized on one bounded worker.
mod decode;
mod theme;
mod xpm;

use crate::apps::watch::Folders;
use anyhow::{Context, Result};
use smithay::reexports::calloop::{LoopHandle, channel};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread::JoinHandle,
};
use tarot_core::icons::{MAX_PENDING, Raster};

pub struct Server {
    requests: Option<mpsc::SyncSender<(String, String)>>,
    stop: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
}
impl Server {
    pub fn request(&self, id: String, icon: String) -> bool {
        self.requests
            .as_ref()
            .is_some_and(|s| s.try_send((id, icon)).is_ok())
    }
}
impl Drop for Server {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        self.requests.take();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

pub fn start(
    handle: LoopHandle<'static, crate::CalloopData>,
    state: &mut crate::Compositor,
) -> Result<()> {
    let (requests, receiver) = mpsc::sync_channel::<(String, String)>(MAX_PENDING);
    let (results, events) = channel::channel::<(String, Option<Raster>)>();
    handle
        .insert_source(events, |event, _, data| {
            if let channel::Event::Msg((id, image)) = event {
                data.state.shell.icons.complete(id, image);
                data.state.ui_dirty = true;
                if !data.state.protected() {
                    data.state.redraw = true;
                }
            }
        })
        .map_err(|e| anyhow::anyhow!(e.to_string()))?;
    let renew = Arc::new(AtomicBool::new(false));
    watch(handle, renew.clone());
    let pixels = (tarot_core::design::LAUNCHER_ICON * state.scale.factor() as f32).ceil() as u32;
    let stop = Arc::new(AtomicBool::new(false));
    let stopping = stop.clone();
    let worker = std::thread::Builder::new()
        .name("tarot-icons".into())
        .spawn(move || {
            let mut themes = theme::Resolver::from_environment();
            let decoder = decode::Decoder::new();
            while let Ok((id, icon)) = receiver.recv() {
                if stopping.load(Ordering::Acquire) {
                    break;
                }
                if renew.swap(false, Ordering::AcqRel) {
                    themes = theme::Resolver::from_environment();
                }
                let image = themes
                    .lookup(&icon, state_size(pixels))
                    .and_then(|path| decoder.load(&path, pixels));
                if results.send((id, image)).is_err() {
                    break;
                }
            }
        })
        .context("starting application icon worker")?;
    state.icons = Some(Server {
        requests: Some(requests),
        stop,
        worker: Some(worker),
    });
    Ok(())
}

/// Icons are looked up again after something was installed or removed.
fn watch(handle: LoopHandle<'static, crate::CalloopData>, renew: Arc<AtomicBool>) {
    let (changes, events) = channel::channel::<()>();
    let inserted = handle.insert_source(events, move |event, _, data| {
        if let channel::Event::Msg(()) = event {
            renew.store(true, Ordering::Release);
            data.state.shell.icons.expire();
            data.state.ui_dirty = true;
            if !data.state.protected() {
                data.state.redraw = true;
            }
        }
    });
    if let Err(error) = inserted {
        tracing::warn!(%error, "could not follow icon folders");
        return;
    }
    let spawned = std::thread::Builder::new()
        .name("tarot-icon-dirs".into())
        .spawn(move || {
            let look = || Folders::new(theme::Resolver::from_environment().folders());
            let mut folders = look()?;
            loop {
                folders.changed()?;
                // A theme's index can name other folders now. They are watched before
                // anything is read again, so that no change falls in between.
                folders = look()?;
                if changes.send(()).is_err() {
                    return rustix::io::Result::Ok(());
                }
            }
        });
    if let Err(error) = spawned {
        tracing::warn!(%error, "could not watch icon folders");
    }
}

fn state_size(pixels: u32) -> (u32, u32) {
    // The artwork's logical target is fixed; retain the output scale in lookup.
    let size = tarot_core::design::LAUNCHER_ICON as u32;
    (size, (pixels / size).clamp(1, 4))
}

/// Follow theme symlinks, but reject FIFOs/devices before any read and cap growth.
fn read(path: &std::path::Path, limit: usize) -> Option<Vec<u8>> {
    use std::{fs::OpenOptions, io::Read, os::unix::fs::OpenOptionsExt};
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK)
        .open(path)
        .ok()?;
    let metadata = file.metadata().ok()?;
    if !metadata.is_file() || metadata.len() > limit as u64 {
        return None;
    }
    let mut data = Vec::new();
    file.take(limit as u64 + 1).read_to_end(&mut data).ok()?;
    (data.len() <= limit).then_some(data)
}

#[cfg(test)]
mod tests {
    #[test]
    fn file_guard_accepts_theme_symlinks_and_rejects_fifo_and_oversize() {
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("icon.svg");
        std::fs::write(&file, b"fixture").unwrap();
        let link = temp.path().join("link.svg");
        std::os::unix::fs::symlink(&file, &link).unwrap();
        assert_eq!(super::read(&link, 7), Some(b"fixture".to_vec()));
        assert!(super::read(&link, 6).is_none());
        assert!(super::read(temp.path(), 7).is_none());
        let fifo = temp.path().join("pipe.svg");
        rustix::fs::mkfifoat(rustix::fs::CWD, &fifo, rustix::fs::Mode::RUSR).unwrap();
        assert!(super::read(&fifo, 7).is_none());
    }
}
