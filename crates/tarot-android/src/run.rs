//! Running an app: one container from its first window to its last process.
//!
//! Android and the host talk through files in Android's data. Android creates
//! `lepton-onboot` when it has started and `lepton-on-app-exit` when the app has
//! ended. While apps hold a wake lock, `tarot-awake` exists and the phone must not
//! sleep. Waiting for all of them costs no wake-ups.
use crate::{
    container::{Container, Guest, Host, Image, PRIVATE, name},
    store::{App, Base, Store},
};
use anyhow::{Context, Result, bail, ensure};
use rustix::{
    event::{PollFd, PollFlags, Timespec, poll},
    fs::{FlockOperation, flock, inotify},
    process::{Pid, PidfdFlags, pidfd_open},
};
use std::{
    cell::RefCell,
    fs::{self, File},
    io,
    mem::MaybeUninit,
    os::{
        fd::{AsFd, OwnedFd},
        unix::fs::DirBuilderExt,
    },
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

const STARTED: &str = "lepton-onboot";
const ENDED: &str = "lepton-on-app-exit";
const AWAKE: &str = "tarot-awake";
/// Android's first start, or an app's, also sets up data.
const START_TIMEOUT: Duration = Duration::from_secs(300);
/// Android saves its package list some seconds after it has started.
const SAVE_TIMEOUT: Duration = Duration::from_secs(60);

pub struct Runner<'a> {
    pub podman: &'a Path,
    pub image: &'a Image,
    pub store: &'a Store,
    /// The session's private directory, `XDG_RUNTIME_DIR`.
    pub runtime: &'a Path,
    /// Keeps the phone awake for the named app until the result is dropped.
    pub stay_awake: &'a dyn Fn(&str) -> Result<OwnedFd>,
}

impl Runner<'_> {
    /// Run the app until it ends, or bring it forward if it is running.
    pub fn launch(&self, app: &App, host: &Host) -> Result<()> {
        let directory = self.directory(&app.info.package)?;
        let Some(_lock) = Lock::take(&directory, FlockOperation::NonBlockingLockExclusive)? else {
            return self.bring_forward(app);
        };
        let image = self.image.version()?;
        let base = self.prepare(&image, host)?;
        if !app.belongs_to(&image) {
            app.reset(&image)?;
        }
        let guest = Guest::App {
            app,
            base: &base,
            installed: app.is_installed(),
        };
        self.run(guest, host, &directory, &app.data(), |android| {
            if !app.is_installed() {
                android.wait_for(STARTED, START_TIMEOUT)?;
                self.install(app)?;
            }
            ensure!(android.wait(ENDED, None)?, "Android stopped");
            Ok(())
        })
        .with_context(|| format!("running {}", app.info.label))
    }

    /// Remove an app and its data, unless it is running.
    pub fn remove(&self, package: &str) -> Result<()> {
        let app = self.store.get(package)?;
        let directory = self.directory(&app.info.package)?;
        let lock = Lock::take(&directory, FlockOperation::NonBlockingLockExclusive)?;
        ensure!(lock.is_some(), "{} is open; close it first", app.info.label);
        self.store.remove(package)
    }

    /// Start Android once without an app, if this image has not yet.
    pub fn prepare(&self, image: &str, host: &Host) -> Result<Base> {
        let directory = self.directory("base")?;
        let _lock = Lock::take(&directory, FlockOperation::LockExclusive)?;
        let base = self.store.base(image);
        if base.is_ready() {
            return Ok(base);
        }
        base.reset()?;
        self.run(
            Guest::Base(&base),
            host,
            &directory,
            &base.data(),
            |android| {
                android.wait_for(STARTED, START_TIMEOUT)?;
                let packages = base.data().join("system/packages.xml");
                let deadline = Instant::now() + SAVE_TIMEOUT;
                while !packages.exists() {
                    ensure!(Instant::now() < deadline, "Android did not save its state");
                    thread::sleep(Duration::from_secs(1));
                }
                Ok(())
            },
        )
        .context("starting Android for the first time")?;
        remove_file(&base.data().join(STARTED))?;
        base.mark_ready()?;
        Ok(base)
    }

    fn directory(&self, name: &str) -> Result<PathBuf> {
        let directory = self.runtime.join("tarot-android").join(name);
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&directory)?;
        Ok(directory)
    }

    /// Start a container, follow it, and end it whatever happened.
    fn run(
        &self,
        guest: Guest,
        host: &Host,
        directory: &Path,
        data: &Path,
        follow: impl FnOnce(&Android) -> Result<()>,
    ) -> Result<()> {
        for file in [STARTED, ENDED, AWAKE] {
            remove_file(&data.join(file))?;
        }
        // Watch before starting, so no file can be missed.
        let events = inotify::init(inotify::CreateFlags::CLOEXEC | inotify::CreateFlags::NONBLOCK)?;
        let flags = inotify::WatchFlags::CREATE
            | inotify::WatchFlags::MOVED_TO
            | inotify::WatchFlags::DELETE;
        inotify::add_watch(&events, data, flags)?;
        let container = Container {
            image: self.image,
            guest,
            host,
            runtime: directory,
        };
        for (file, contents) in container.files() {
            fs::write(directory.join(file), contents)?;
        }
        let mut child = Command::new(self.podman)
            .args(container.arguments())
            .stdin(Stdio::null())
            .spawn()
            .context("starting Podman")?;
        let result = pidfd_open(Pid::from_child(&child), PidfdFlags::empty())
            .map_err(Into::into)
            .and_then(|process| {
                follow(&Android {
                    data,
                    events,
                    process,
                    awake: RefCell::new(None),
                    stay_awake: &|| match guest {
                        Guest::App { app, .. } => (self.stay_awake)(&app.info.label),
                        Guest::Base(_) => bail!("no app"),
                    },
                })
            });
        // Android has no more work to save once the app's process has ended.
        let _ = self.podman(&["kill", &guest.name()]);
        let status = child.wait()?;
        result.with_context(|| format!("the container ended with {status}"))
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
        // The app's own files are kept apart from Android's. Removing a link does
        // not touch what it leads to.
        let package = &app.info.package;
        self.android(
            app,
            &format!(
                "set -e; for at in data/data:user data/user_de/0:user_de; do \
                 rm -rf /${{at%:*}}/{package}; \
                 ln -s {PRIVATE}/${{at#*:}} /${{at%:*}}/{package}; done"
            ),
        )?;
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

/// Held while a container runs. A child being started shares the lock until it
/// has closed its copy of the file, so closing ours is not enough to release it.
struct Lock(File);

impl Lock {
    fn take(directory: &Path, operation: FlockOperation) -> Result<Option<Self>> {
        let file = File::create(directory.join("lock"))?;
        match flock(&file, operation) {
            Ok(()) => Ok(Some(Self(file))),
            Err(rustix::io::Errno::WOULDBLOCK) => Ok(None),
            Err(error) => Err(error.into()),
        }
    }
}

impl Drop for Lock {
    fn drop(&mut self) {
        let _ = flock(&self.0, FlockOperation::Unlock);
    }
}

fn remove_file(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// A running container and the files Android creates in its data.
struct Android<'a> {
    data: &'a Path,
    events: OwnedFd,
    process: OwnedFd,
    awake: RefCell<Option<OwnedFd>>,
    stay_awake: &'a dyn Fn() -> Result<OwnedFd>,
}

impl Android<'_> {
    fn wait_for(&self, file: &str, limit: Duration) -> Result<()> {
        ensure!(self.wait(file, Some(limit))?, "Android did not start");
        Ok(())
    }

    /// Hold or release the phone's sleep as Android asks.
    fn follow_wake_lock(&self) {
        let mut awake = self.awake.borrow_mut();
        if !self.data.join(AWAKE).exists() {
            *awake = None;
        } else if awake.is_none() {
            match (self.stay_awake)() {
                Ok(inhibitor) => *awake = Some(inhibitor),
                Err(error) => eprintln!("cannot keep the phone awake: {error:#}"),
            }
        }
    }

    /// Wait until a file exists. False if the container ended or time ran out.
    fn wait(&self, file: &str, limit: Option<Duration>) -> Result<bool> {
        let deadline = limit.map(|limit| Instant::now() + limit);
        loop {
            if self.data.join(file).exists() {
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
                PollFd::from_borrowed_fd(self.process.as_fd(), PollFlags::IN),
            ];
            match poll(&mut sources, left.as_ref()) {
                Ok(_) | Err(rustix::io::Errno::INTR) => {}
                Err(error) => return Err(error.into()),
            }
            if !sources[1].revents().is_empty() {
                return Ok(self.data.join(file).exists());
            }
            let mut buffer = [MaybeUninit::uninit(); 4096];
            let mut events = inotify::Reader::new(&self.events, &mut buffer);
            while events.next().is_ok() {}
            self.follow_wake_lock();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{apk::Info, container::Graphics};
    use std::{
        io::Read,
        os::unix::{fs::PermissionsExt, net::UnixStream},
        sync::Mutex,
    };

    /// A stand-in for Podman. It records its arguments, and its container plays
    /// Android: it starts, waits to be allowed to open the app, then ends.
    const PODMAN: &str = r#"#!/bin/sh
cd "$(dirname "$0")"
case "$1" in run) echo "run $*" ;; *) echo "$1 $2 $5" ;; esac >> calls
case "$1" in
run)
    [ ! -e broken ] || exit 125
    case "$*" in
    *org.example.notes*) data=app/data ;;
    *) data=home/tarot/android/.base/data; mkdir $data/system; touch $data/system/packages.xml ;;
    esac
    touch $data/lepton-onboot
    if [ $data != app/data ]; then
        while [ ! -e killed ]; do sleep .02; done; rm killed; exit
    fi
    while [ ! -e app/installed ] && [ ! -e killed ]; do sleep .02; done
    if [ -e wake ]; then
        touch $data/tarot-awake
        while [ ! -e held ]; do sleep .02; done
        rm $data/tarot-awake
        while [ ! -e released ]; do sleep .02; done
    fi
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
        inhibitor: Mutex<Option<UnixStream>>,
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
        fs::create_dir(root.join("image")).unwrap();
        fs::write(root.join("image/version"), "image 1").unwrap();
        Phone {
            app,
            image: Image(root.join("image")),
            inhibitor: Mutex::new(None),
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
                store: &Store::new(&self.path("home"), Path::new("/usr/bin/tarot-android")),
                runtime: &self.path("run"),
                stay_awake: &|label| {
                    assert_eq!(label, "Notes");
                    fs::write(self.path("held"), "")?;
                    let inhibitor = self.inhibitor.lock().unwrap().take();
                    Ok(inhibitor.context("held twice")?.into())
                },
            };
            runner.launch(&self.app, &host)
        }
        fn again(&self) {
            fs::remove_file(self.path("calls")).unwrap();
            fs::remove_file(self.path("killed")).unwrap();
            self.launch().unwrap();
        }
        fn calls(&self) -> String {
            fs::read_to_string(self.path("calls")).unwrap_or_default()
        }
    }

    #[test]
    fn the_first_start_prepares_android_and_installs_the_app_and_later_ones_do_not() {
        let phone = phone();
        phone.launch().unwrap();
        assert!(phone.app.is_installed());
        let calls = phone.calls();
        let steps: Vec<_> = calls.lines().collect();
        for (step, expected) in steps.iter().zip([
            "destination=/data,rw",
            "kill tarot-android ",
            "destination=/data/steam_app,ro",
            "pm install -r /data/steam_app/base.apk",
            "ln -s /data/tarot/",
            "setprop ro.lepton.app_baked 1",
            "kill tarot-android-org.example.notes",
        ]) {
            assert!(step.contains(expected), "{expected}: {calls}");
        }
        assert_eq!(steps.len(), 7, "{calls}");
        assert!(
            !phone
                .path("home/tarot/android/.base/data/lepton-onboot")
                .exists()
        );
        let properties = phone.path("run/tarot-android/org.example.notes/tarot.prop");
        assert!(
            !fs::read_to_string(&properties)
                .unwrap()
                .contains("app_baked")
        );

        phone.again();
        assert_eq!(phone.calls().lines().count(), 2, "{}", phone.calls());
        assert!(
            fs::read_to_string(&properties)
                .unwrap()
                .contains("app_baked")
        );
    }

    #[test]
    fn a_new_image_starts_over_but_keeps_the_users_files() {
        let phone = phone();
        phone.launch().unwrap();
        fs::create_dir_all(phone.app.private()).unwrap();
        fs::write(phone.app.private().join("photo"), "").unwrap();
        fs::write(phone.app.data().join("old"), "").unwrap();
        fs::write(phone.path("image/version"), "image 2").unwrap();
        phone.again();
        assert!(phone.calls().contains("pm install"), "{}", phone.calls());
        assert!(phone.calls().contains("destination=/data,rw"));
        assert!(!phone.app.data().join("old").exists());
        assert!(phone.app.private().join("photo").exists());
    }

    #[test]
    fn a_running_app_is_brought_forward_instead_of_started_twice() {
        let phone = phone();
        phone.app.reset("image 1").unwrap();
        phone.app.mark_installed().unwrap();
        fs::write(phone.path("busy"), "").unwrap();
        thread::scope(|scope| {
            let first = scope.spawn(|| phone.launch());
            while !phone.calls().contains("steam_app") && !first.is_finished() {
                thread::sleep(Duration::from_millis(5));
            }
            phone.launch().unwrap();
            let calls = phone.calls();
            assert_eq!(calls.matches("steam_app,ro").count(), 1, "{calls}");
            assert!(calls.contains("am start org.example.notes/org.example.notes.Main\\$Inner"));
            fs::remove_file(phone.path("busy")).unwrap();
            first.join().unwrap().unwrap();
        });
    }

    #[test]
    fn an_open_app_is_not_removed() {
        let phone = phone();
        let store = Store::new(&phone.path("home"), Path::new("/usr/bin/tarot-android"));
        let directory = phone.path("home/tarot/android/org.example.notes");
        fs::create_dir_all(&directory).unwrap();
        let info = serde_json::to_vec(&phone.app.info).unwrap();
        fs::write(directory.join("app.json"), info).unwrap();
        let runner = Runner {
            podman: &phone.path("podman"),
            image: &phone.image,
            store: &store,
            runtime: &phone.path("run"),
            stay_awake: &|_| bail!("not needed"),
        };
        let runtime = runner.directory("org.example.notes").unwrap();
        let open = Lock::take(&runtime, FlockOperation::LockExclusive).unwrap();
        let error = runner.remove("org.example.notes").unwrap_err().to_string();
        assert_eq!(error, "Notes is open; close it first");
        assert!(directory.exists());
        drop(open);
        runner.remove("org.example.notes").unwrap();
        assert!(!directory.exists());
    }

    #[test]
    fn the_phone_stays_awake_while_the_app_holds_a_wake_lock() {
        let phone = phone();
        let (ours, theirs) = UnixStream::pair().unwrap();
        ours.set_read_timeout(Some(Duration::from_secs(20)))
            .unwrap();
        *phone.inhibitor.lock().unwrap() = Some(theirs);
        fs::write(phone.path("wake"), "").unwrap();
        thread::scope(|scope| {
            let app = scope.spawn(|| phone.launch());
            // The inhibitor is closed when Android lets go, not when the app ends.
            let released = (&ours).read(&mut [0]);
            fs::write(phone.path("released"), "").unwrap();
            assert_eq!(released.unwrap(), 0);
            assert!(phone.path("held").exists());
            app.join().unwrap().unwrap();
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
        fs::remove_file(phone.path("broken")).unwrap();
        phone.launch().unwrap();
        fs::write(phone.path("broken"), "").unwrap();
        assert!(phone.launch().is_err());
        assert!(before.elapsed() < Duration::from_secs(20));
    }
}
