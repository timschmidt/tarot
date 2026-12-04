//! Running an app: one container from its first window to its last process.
//!
//! Android and the host talk through files in the app's data. Android creates
//! `lepton-onboot` when it has started and `lepton-on-app-exit` when the app has
//! ended. Waiting for them costs no wake-ups.
use crate::{
    container::{Container, Host, Image, name},
    store::App,
};
use anyhow::{Context, Result, bail, ensure};
use rustix::{
    event::{PollFd, PollFlags, Timespec, poll},
    fs::{FlockOperation, flock, inotify},
    process::{Pid, PidfdFlags, pidfd_open},
};
use std::{
    fs::{self, File},
    io,
    mem::MaybeUninit,
    os::{
        fd::{AsFd, OwnedFd},
        unix::fs::DirBuilderExt,
    },
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};

const STARTED: &str = "lepton-onboot";
const ENDED: &str = "lepton-on-app-exit";
/// The first start of an app also sets up its data.
const START_TIMEOUT: Duration = Duration::from_secs(180);

pub struct Runner<'a> {
    pub podman: &'a Path,
    pub image: &'a Image,
    /// The session's private directory, `XDG_RUNTIME_DIR`.
    pub runtime: &'a Path,
}

impl Runner<'_> {
    /// Run the app until it ends, or bring it forward if it is running.
    pub fn launch(&self, app: &App, host: &Host) -> Result<()> {
        let package = &app.info.package;
        let directory = self.runtime.join("tarot-android").join(package);
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&directory)?;
        let lock = File::create(directory.join("lock"))?;
        match flock(&lock, FlockOperation::NonBlockingLockExclusive) {
            Ok(()) => {}
            Err(rustix::io::Errno::WOULDBLOCK) => return self.bring_forward(app),
            Err(error) => return Err(error.into()),
        }
        for file in [STARTED, ENDED] {
            match fs::remove_file(app.data().join(file)) {
                Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error.into()),
                _ => {}
            }
        }
        // Watch before starting, so no file can be missed.
        let files = Files::watch(app.data())?;
        let container = Container {
            image: self.image,
            app,
            host,
            runtime: &directory,
            installed: app.is_installed(),
        };
        for (file, contents) in container.files() {
            fs::write(directory.join(file), contents)?;
        }
        let mut child = Command::new(self.podman)
            .args(container.arguments())
            .stdin(Stdio::null())
            .spawn()
            .context("starting Podman")?;
        let result = self.supervise(app, &files, &mut child);
        // Android has no more work to save once the app's process has ended.
        let _ = self.podman(&["kill", &name(package)]);
        let status = child.wait()?;
        result.with_context(|| format!("{} ended with {status}", app.info.label))
    }

    fn supervise(&self, app: &App, files: &Files, child: &mut Child) -> Result<()> {
        let process = pidfd_open(Pid::from_child(child), PidfdFlags::empty())?;
        if !app.is_installed() {
            ensure!(
                files.wait(STARTED, &process, Some(START_TIMEOUT))?,
                "Android did not start"
            );
            self.install(app)?;
        }
        ensure!(files.wait(ENDED, &process, None)?, "Android stopped");
        Ok(())
    }

    /// Install the stored package inside Android, then let it open the app.
    fn install(&self, app: &App) -> Result<()> {
        let output = self.android(app, "/system/bin/pm install -r /data/steam_app/base.apk")?;
        ensure!(
            output.lines().any(|line| line.trim() == "Success"),
            "Android refused to install {}: {}",
            app.info.label,
            output.trim()
        );
        app.mark_installed()?;
        self.android(app, "/system/bin/setprop ro.lepton.app_baked 1")?;
        Ok(())
    }

    fn bring_forward(&self, app: &App) -> Result<()> {
        let command = format!("/system/bin/am start {}", app.info.quoted_component());
        self.android(app, &command).map(drop)
    }

    fn android(&self, app: &App, command: &str) -> Result<String> {
        let name = name(&app.info.package);
        self.podman(&["exec", &name, "/system/bin/sh", "-c", command])
    }

    fn podman(&self, args: &[&str]) -> Result<String> {
        let output = Command::new(self.podman)
            .args(args)
            .stdin(Stdio::null())
            .output()
            .context("starting Podman")?;
        let text = String::from_utf8_lossy(&output.stdout).into_owned();
        if !output.status.success() {
            let error = String::from_utf8_lossy(&output.stderr);
            bail!("{} {}", text.trim(), error.trim());
        }
        Ok(text)
    }
}

/// Files Android creates in the app's data.
struct Files {
    directory: PathBuf,
    events: OwnedFd,
}

impl Files {
    fn watch(directory: PathBuf) -> Result<Self> {
        let events = inotify::init(inotify::CreateFlags::CLOEXEC | inotify::CreateFlags::NONBLOCK)?;
        let flags = inotify::WatchFlags::CREATE | inotify::WatchFlags::MOVED_TO;
        inotify::add_watch(&events, &directory, flags)?;
        Ok(Self { directory, events })
    }

    /// Wait until a file exists. False if the container ended or time ran out.
    fn wait(&self, file: &str, process: &OwnedFd, limit: Option<Duration>) -> Result<bool> {
        let deadline = limit.map(|limit| Instant::now() + limit);
        loop {
            if self.directory.join(file).exists() {
                return Ok(true);
            }
            let left = match deadline {
                Some(deadline) => {
                    let left = deadline.saturating_duration_since(Instant::now());
                    if left.is_zero() {
                        return Ok(false);
                    }
                    Some(Timespec::try_from(left)?)
                }
                None => None,
            };
            let mut sources = [
                PollFd::from_borrowed_fd(self.events.as_fd(), PollFlags::IN),
                PollFd::from_borrowed_fd(process.as_fd(), PollFlags::IN),
            ];
            match poll(&mut sources, left.as_ref()) {
                Ok(_) | Err(rustix::io::Errno::INTR) => {}
                Err(error) => return Err(error.into()),
            }
            if !sources[1].revents().is_empty() {
                return Ok(self.directory.join(file).exists());
            }
            let mut buffer = [MaybeUninit::uninit(); 4096];
            let mut events = inotify::Reader::new(&self.events, &mut buffer);
            while events.next().is_ok() {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{apk::Info, container::Graphics};
    use std::{os::unix::fs::PermissionsExt, thread};

    /// A stand-in for Podman. It records its arguments, and its container plays
    /// Android: it starts, waits to be allowed to open the app, then ends.
    const PODMAN: &str = r#"#!/bin/sh
cd "$(dirname "$0")"
echo "$1 $2 $5" >> calls
case "$1" in
run)
    [ ! -e broken ] || exit 125
    touch app/data/lepton-onboot
    while [ ! -e app/installed ] && [ ! -e killed ]; do sleep .02; done
    [ ! -e busy ] || while [ -e busy ]; do sleep .02; done
    touch app/data/lepton-on-app-exit
    while [ ! -e killed ]; do sleep .02; done ;;
exec) case "$5" in *pm\ install*) cat answer ;; esac ;;
kill) touch killed ;;
esac
"#;

    struct Phone {
        directory: tempfile::TempDir,
        app: App,
        image: Image,
    }

    fn phone() -> Phone {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let app = App {
            info: Info {
                package: "org.example.notes".into(),
                activity: "org.example.notes.Main$Inner".into(),
                label: "Notes".into(),
                version_code: 1,
                min_sdk: 26,
                abis: Vec::new(),
            },
            directory: root.join("app"),
        };
        fs::create_dir_all(app.data()).unwrap();
        fs::write(root.join("podman"), PODMAN).unwrap();
        fs::set_permissions(root.join("podman"), fs::Permissions::from_mode(0o755)).unwrap();
        fs::write(
            root.join("answer"),
            "Performing Streamed Install\nSuccess\n",
        )
        .unwrap();
        Phone {
            app,
            image: Image(root.join("image")),
            directory,
        }
    }

    impl Phone {
        fn path(&self, name: &str) -> PathBuf {
            self.directory.path().join(name)
        }
        fn launch(&self) -> Result<()> {
            let host = Host {
                wayland: "/run/user/1000/wayland-1".into(),
                pulse: None,
                render_node: "/dev/dri/renderD128".into(),
                graphics: Graphics::Panfrost,
                time_zone: None,
            };
            let runner = Runner {
                podman: &self.path("podman"),
                image: &self.image,
                runtime: &self.path("run"),
            };
            runner.launch(&self.app, &host)
        }
        fn calls(&self) -> String {
            fs::read_to_string(self.path("calls")).unwrap_or_default()
        }
    }

    #[test]
    fn the_first_start_installs_the_app_and_later_ones_do_not() {
        let phone = phone();
        phone.launch().unwrap();
        assert!(phone.app.is_installed());
        let calls = phone.calls();
        let steps: Vec<_> = calls.lines().collect();
        assert!(steps[0].starts_with("run "), "{calls}");
        assert!(steps[1].contains("pm install -r /data/steam_app/base.apk"));
        assert!(steps[2].contains("setprop ro.lepton.app_baked 1"));
        assert!(steps[3].starts_with("kill tarot-android-org.example.notes"));
        let properties = phone.path("run/tarot-android/org.example.notes/tarot.prop");
        assert!(
            !fs::read_to_string(&properties)
                .unwrap()
                .contains("app_baked")
        );

        fs::remove_file(phone.path("calls")).unwrap();
        fs::remove_file(phone.path("killed")).unwrap();
        phone.launch().unwrap();
        assert!(!phone.calls().contains("pm install"), "{}", phone.calls());
        assert!(
            fs::read_to_string(&properties)
                .unwrap()
                .contains("app_baked")
        );
    }

    #[test]
    fn a_running_app_is_brought_forward_instead_of_started_twice() {
        let phone = phone();
        phone.app.mark_installed().unwrap();
        fs::write(phone.path("busy"), "").unwrap();
        thread::scope(|scope| {
            let first = scope.spawn(|| phone.launch());
            while !phone.calls().contains("run ") {
                thread::sleep(Duration::from_millis(5));
            }
            phone.launch().unwrap();
            let calls = phone.calls();
            assert_eq!(calls.matches("run ").count(), 1, "{calls}");
            assert!(calls.contains("am start org.example.notes/org.example.notes.Main\\$Inner"));
            fs::remove_file(phone.path("busy")).unwrap();
            first.join().unwrap().unwrap();
        });
    }

    #[test]
    fn a_refused_package_is_reported_and_tried_again_next_time() {
        let phone = phone();
        fs::write(
            phone.path("answer"),
            "Failure [INSTALL_FAILED_NO_MATCHING_ABIS]\n",
        )
        .unwrap();
        let error = format!("{:#}", phone.launch().unwrap_err());
        assert!(error.contains("NO_MATCHING_ABIS"), "{error}");
        assert!(!phone.app.is_installed());
        assert!(
            phone.calls().contains("kill "),
            "the container must not stay"
        );
    }

    #[test]
    fn a_container_that_cannot_start_is_an_error_not_a_wait() {
        let phone = phone();
        fs::write(phone.path("broken"), "").unwrap();
        let before = Instant::now();
        let error = format!("{:#}", phone.launch().unwrap_err());
        assert!(error.contains("did not start"), "{error}");
        phone.app.mark_installed().unwrap();
        assert!(phone.launch().is_err());
        assert!(before.elapsed() < Duration::from_secs(20));
    }
}
