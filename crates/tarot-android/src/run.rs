//! Running an app: one container from its first window to its last process.
//!
//! Android and the host talk through files in Android's data. Android creates
//! `lepton-onboot` when it has started and `lepton-on-app-exit` when the app has
//! ended. While apps hold a wake lock, `tarot-awake` exists and the phone must not
//! sleep. Waiting for all of them costs no wake-ups.
use crate::{
    apk::Apk,
    container::{Container, Guest, Host, Image, name},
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
    time::{Duration, Instant, SystemTime},
};

const STARTED: &str = "lepton-onboot";
const ENDED: &str = "lepton-on-app-exit";
const AWAKE: &str = "tarot-awake";
/// Android's first start, or an app's, also sets up data.
const START_TIMEOUT: Duration = Duration::from_secs(300);
/// Android saves its package list some seconds after it has started.
const SAVE_TIMEOUT: Duration = Duration::from_secs(60);
/// An app has four seconds to save when its window is closed.
const CLOSE_TIMEOUT: Duration = Duration::from_secs(if cfg!(test) { 1 } else { 8 });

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
        let base = self.make_ready(app, host, &directory)?;
        let guest = Guest::App { app, base: &base };
        self.run(guest, host, &directory, &app.data(), |android| {
            ensure!(android.wait(ENDED, None)?, "Android stopped");
            Ok(())
        })
        .with_context(|| format!("running {}", app.info.label))
    }

    /// Install or update an app from its package, in Android as well.
    pub fn install(&self, source: File, host: &Host) -> Result<App> {
        let info = Apk::read(&source)?.info;
        let directory = self.directory(&info.package)?;
        let _lock = Lock::of_closed_app(&directory, &info.label)?;
        let update = self.store.get(&info.package).is_ok();
        let app = self.store.install(source)?;
        if let Err(error) = self.make_ready(&app, host, &directory) {
            // An app that Android refuses has no data yet, unless it is an update.
            if !update {
                self.store.remove(&info.package)?;
            }
            return Err(error);
        }
        Ok(app)
    }

    /// Whether Android or the app has to be set up before the app can open.
    pub fn is_ready(&self, app: &App) -> Result<bool> {
        let image = self.image.version()?;
        Ok(self.store.base(&image).is_ready() && app.belongs_to(&image) && app.is_installed())
    }

    /// Have Android know the app, so that it can be opened with the user's files.
    fn make_ready(&self, app: &App, host: &Host, directory: &Path) -> Result<Base> {
        let image = self.image.version()?;
        let base = self.prepare(&image, host)?;
        if !app.belongs_to(&image) {
            app.reset(&image)?;
        }
        if !app.is_installed() {
            let guest = Guest::Install { app, base: &base };
            self.run(guest, host, directory, &app.data(), |android| {
                android.wait_for(STARTED, START_TIMEOUT)?;
                self.install_package(app)
            })
            .with_context(|| format!("installing {}", app.info.label))?;
            app.mark_installed()?;
        }
        Ok(base)
    }

    /// Remove an app and its data, unless it is running.
    pub fn remove(&self, package: &str) -> Result<()> {
        let app = self.store.get(package)?;
        let directory = self.directory(&app.info.package)?;
        let _lock = Lock::of_closed_app(&directory, &app.info.label)?;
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
                wait_until_saved(|| packages.exists())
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
                        _ => bail!("no app is open"),
                    },
                })
            });
        // Android has no more work to save once the app's process has ended.
        let _ = self.podman(&["kill", &guest.name()]);
        let status = child.wait()?;
        result.with_context(|| format!("the container ended with {status}"))
    }

    /// Install the stored package and wait until Android has saved that.
    fn install_package(&self, app: &App) -> Result<()> {
        let before = SystemTime::now();
        let output = self.android(app, "/system/bin/pm install -r /data/steam_app/base.apk")?;
        ensure!(
            output.lines().any(|line| line.trim() == "Success"),
            "Android refused it: {}",
            output.trim()
        );
        let system = app.data().join("system");
        let line = format!("{} ", app.info.package);
        wait_until_saved(|| {
            let saved = fs::metadata(system.join("packages.xml")).and_then(|file| file.modified());
            let list = fs::read_to_string(system.join("packages.list")).unwrap_or_default();
            saved.is_ok_and(|saved| saved >= before) && list.lines().any(|l| l.starts_with(&line))
        })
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

impl Lock {
    /// For work on an app that must not be running. One that has just been closed
    /// needs a moment to end.
    fn of_closed_app(directory: &Path, label: &str) -> Result<Self> {
        let deadline = Instant::now() + CLOSE_TIMEOUT;
        loop {
            match Self::take(directory, FlockOperation::NonBlockingLockExclusive)? {
                Some(lock) => return Ok(lock),
                None if Instant::now() < deadline => thread::sleep(Duration::from_millis(100)),
                None => bail!("{label} is open; close it first"),
            }
        }
    }
}

impl Drop for Lock {
    fn drop(&mut self) {
        let _ = flock(&self.0, FlockOperation::Unlock);
    }
}

fn wait_until_saved(saved: impl Fn() -> bool) -> Result<()> {
    let deadline = Instant::now() + SAVE_TIMEOUT;
    while !saved() {
        ensure!(Instant::now() < deadline, "Android did not save its state");
        thread::sleep(Duration::from_millis(250));
    }
    Ok(())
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
    use crate::{apk::Info, fixture};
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
    data=app/data
    case "$*" in
    */data/data/org.example.notes*) ;;
    *org.example.notes*)
        touch $data/lepton-onboot
        while [ ! -e killed ]; do sleep .02; done; rm killed; exit ;;
    *)
        data=home/tarot/android/.base/data
        mkdir $data/system; touch $data/system/packages.xml $data/lepton-onboot
        while [ ! -e killed ]; do sleep .02; done; rm killed; exit ;;
    esac
    if [ -e wake ]; then
        touch $data/tarot-awake
        while [ ! -e held ]; do sleep .02; done
        rm $data/tarot-awake
        while [ ! -e released ]; do sleep .02; done
    fi
    [ ! -e busy ] || while [ -e busy ]; do sleep .02; done
    touch app/data/lepton-on-app-exit
    while [ ! -e killed ]; do sleep .02; done ;;
exec)
    case "$5" in *pm\ install*)
        cat answer
        mkdir -p app/data/system
        echo "org.example.notes 10087 0" > app/data/system/packages.list
        touch app/data/system/packages.xml ;;
    esac ;;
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
            directory: root.join("home/tarot/android/org.example.notes"),
        };
        // Podman's stand-in knows the app by this shorter name.
        std::os::unix::fs::symlink(&app.directory, root.join("app")).unwrap();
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
            self.with_runner(|runner, host| runner.launch(&self.app, host))
        }
        /// Install a package of the app, as a browser would hand it over.
        fn install(&self) -> Result<App> {
            let manifest = fixture::manifest("org.example.notes", ".Main");
            let package = fixture::package(&[("AndroidManifest.xml", &manifest)]);
            fs::write(self.path("notes.apk"), package).unwrap();
            let source = File::open(self.path("notes.apk")).unwrap();
            self.with_runner(|runner, host| runner.install(source, host))
        }
        fn with_runner<T>(&self, work: impl FnOnce(&Runner, &Host) -> Result<T>) -> Result<T> {
            let host = Host {
                wayland: "/run/user/1000/wayland-1".into(),
                pulse: None,
                render_node: "/dev/dri/renderD128".into(),
                density: 240,
                time_zone: None,
                kernel_log: None,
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
            work(&runner, &host)
        }
        fn forget_calls(&self) {
            let _ = fs::remove_file(self.path("killed"));
            fs::remove_file(self.path("calls")).unwrap();
        }
        fn again(&self) {
            self.forget_calls();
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
            "kill tarot-android-org.example.notes",
            "destination=/data/data/org.example.notes,rw",
            "kill tarot-android-org.example.notes",
        ]) {
            assert!(step.contains(expected), "{expected}: {calls}");
        }
        assert_eq!(steps.len(), 7, "{calls}");
        // Android empties the folder of an app it does not know.
        assert!(!steps[2].contains("/data/data/"), "{calls}");
        assert!(
            !phone
                .path("home/tarot/android/.base/data/lepton-onboot")
                .exists()
        );

        phone.again();
        assert_eq!(phone.calls().lines().count(), 2, "{}", phone.calls());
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
            while !phone.calls().contains("/data/data/") && !first.is_finished() {
                thread::sleep(Duration::from_millis(5));
            }
            phone.launch().unwrap();
            let calls = phone.calls();
            assert_eq!(calls.matches("/data/data/").count(), 1, "{calls}");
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
    fn an_app_is_ready_to_open_once_it_is_installed() {
        let phone = phone();
        let app = phone.install().unwrap();
        assert!(phone.calls().contains("pm install"), "{}", phone.calls());
        assert!(
            phone
                .with_runner(|runner, _| runner.is_ready(&app))
                .unwrap()
        );
        phone.again();
        assert!(!phone.calls().contains("pm install"), "{}", phone.calls());
        // An update is installed over it and keeps the user's files.
        fs::write(app.private().join("user/photo"), "").unwrap();
        phone.forget_calls();
        phone.install().unwrap();
        assert!(phone.calls().contains("pm install"), "{}", phone.calls());
        assert!(app.private().join("user/photo").exists());
    }

    #[test]
    fn an_app_that_android_refuses_leaves_nothing_but_an_update_keeps_the_app() {
        let phone = phone();
        let success = fs::read(phone.path("answer")).unwrap();
        fs::write(phone.path("answer"), "Failure [INSTALL_FAILED_OLDER_SDK]\n").unwrap();
        let error = format!("{:#}", phone.install().unwrap_err());
        assert!(error.contains("OLDER_SDK"), "{error}");
        assert!(!phone.app.directory.exists());

        fs::write(phone.path("answer"), success).unwrap();
        let app = phone.install().unwrap();
        fs::write(app.private().join("user/photo"), "").unwrap();
        fs::write(phone.path("answer"), "Failure [INSTALL_FAILED_OLDER_SDK]\n").unwrap();
        assert!(phone.install().is_err());
        assert!(app.private().join("user/photo").exists());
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
