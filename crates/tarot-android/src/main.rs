use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use std::{
    fs::File,
    os::fd::OwnedFd,
    path::{Path, PathBuf},
};
use tarot_android::{
    apk::Apk,
    container::{Container, GPU_DRIVERS, Guest, Host, Image},
    notice::Notice,
    run::Runner,
    store::{App, Store},
};

#[derive(Parser)]
#[command(version, about = "Run Android apps in Lepton containers")]
struct Options {
    /// The installed Android image.
    #[arg(long, default_value = "/usr/share/lepton", global = true)]
    image: PathBuf,
    /// For diagnosis: keep Android's early log in this file, and its own log
    /// as `tarot-log` in its data.
    #[arg(long, global = true)]
    kernel_log: Option<PathBuf>,
    #[command(subcommand)]
    command: Command,
}

#[derive(Clone, Subcommand)]
enum Command {
    /// Describe an app package without installing it.
    Info { apk: PathBuf },
    /// Install or update an app and add it to the launcher.
    Install { apk: PathBuf },
    /// List installed apps.
    List,
    /// Run an app until it ends, or bring it forward if it is running.
    Launch { package: String },
    /// Remove an app with its data.
    Remove { package: String },
    /// Write an app's container files to a directory and print the Podman
    /// arguments, one per line.
    Describe { package: String, directory: PathBuf },
}

fn variable(name: &str) -> Option<PathBuf> {
    std::env::var_os(name)
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
}

fn store() -> Result<Store> {
    let data = variable("XDG_DATA_HOME")
        .or_else(|| Some(variable("HOME")?.join(".local/share")))
        .context("HOME is not set")?;
    Ok(Store::new(&data, &std::env::current_exe()?))
}

fn host(kernel_log: Option<PathBuf>) -> Result<Host> {
    let runtime = runtime()?;
    let display = std::env::var_os("WAYLAND_DISPLAY").context("no Wayland session")?;
    let render_node = std::fs::read_dir("/sys/class/drm")?
        .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
        .filter(|name| name.starts_with("renderD"))
        .find_map(|name| {
            let driver = Path::new("/sys/class/drm")
                .join(&name)
                .join("device/driver");
            let driver = std::fs::read_link(driver).ok()?;
            let driver = driver.file_name()?.to_str()?;
            GPU_DRIVERS
                .contains(&driver)
                .then(|| Path::new("/dev/dri").join(name))
        })
        .context("no GPU that Android's drivers support")?;
    let pulse = runtime.join("pulse/native");
    let zone = std::fs::read_link("/etc/localtime").ok();
    Ok(Host {
        wayland: runtime.join(display),
        pulse: pulse.exists().then_some(pulse),
        render_node,
        density: tarot_android::output::density().context("reading the phone's scale")?,
        kernel_log,
        time_zone: zone.and_then(|path| {
            let path = path.to_str()?;
            Some(path.split_once("zoneinfo/")?.1.to_owned())
        }),
    })
}

fn runtime() -> Result<PathBuf> {
    variable("XDG_RUNTIME_DIR").context("no session runtime directory")
}

fn runner<'a>(image: &'a Image, store: &'a Store, runtime: &'a Path) -> Runner<'a> {
    Runner {
        podman: Path::new("podman"),
        image,
        store,
        runtime,
        stay_awake: &stay_awake,
    }
}

/// An elogind lock, held until the result is closed.
fn stay_awake(app: &str) -> Result<OwnedFd> {
    let reply = zbus::blocking::Connection::system()?.call_method(
        Some("org.freedesktop.login1"),
        "/org/freedesktop/login1",
        Some("org.freedesktop.login1.Manager"),
        "Inhibit",
        &("sleep:idle", app, "An Android app is working", "block"),
    )?;
    Ok(reply
        .body()
        .deserialize::<zbus::zvariant::OwnedFd>()?
        .into())
}

const PREPARING: &str = "Setting it up for Android. This takes a moment.";

fn launch(app: &App, options: Options, notice: &mut Notice) -> Result<()> {
    let image = Image(options.image);
    let (store, runtime) = (store()?, runtime()?);
    let runner = runner(&image, &store, &runtime);
    if !runner.is_ready(app)? {
        notice.show(&app.info.label, PREPARING);
    }
    runner.launch(app, &host(options.kernel_log)?)
}

fn install(apk: &Path, options: Options, notice: &mut Notice) -> Result<App> {
    let image = Image(options.image);
    let (store, runtime) = (store()?, runtime()?);
    let apk = File::open(apk)?;
    notice.show(&Apk::read(&apk)?.info.label, PREPARING);
    runner(&image, &store, &runtime).install(apk, &host(options.kernel_log)?)
}

fn main() -> Result<()> {
    let options = Options::parse();
    match options.command.clone() {
        Command::Info { apk } => {
            let info = Apk::read(File::open(apk)?)?.info;
            println!("{}", serde_json::to_string_pretty(&info)?);
        }
        Command::Install { apk } => {
            let mut notice = Notice::new();
            match install(&apk, options, &mut notice) {
                Ok(app) => notice.show(&app.info.label, "Installed. It is in the launcher now."),
                Err(error) => {
                    notice.fail("Android app not installed", &format!("{error:#}"));
                    return Err(error);
                }
            }
        }
        Command::List => {
            for app in store()?.list()? {
                println!("{}\t{}", app.info.package, app.info.label);
            }
        }
        Command::Launch { package } => {
            let app = store()?.get(&package)?;
            let label = &app.info.label;
            let mut notice = Notice::new();
            if let Err(error) = launch(&app, options, &mut notice) {
                notice.fail(&format!("{label} stopped"), &format!("{error:#}"));
                return Err(error);
            }
        }
        Command::Remove { package } => {
            let (store, runtime) = (store()?, runtime()?);
            let image = Image(options.image);
            if let Err(error) = runner(&image, &store, &runtime).remove(&package) {
                Notice::new().fail("Android app not removed", &format!("{error:#}"));
                return Err(error);
            }
        }
        Command::Describe { package, directory } => {
            let (store, host, image) = (store()?, host(options.kernel_log)?, Image(options.image));
            let (app, base) = (store.get(&package)?, store.base(&image.version()?));
            let container = Container {
                image: &image,
                guest: Guest::App {
                    app: &app,
                    base: &base,
                },
                host: &host,
                runtime: &directory,
            };
            for (name, contents) in container.files() {
                std::fs::write(directory.join(name), contents)?;
            }
            for argument in container.arguments() {
                println!("{}", argument.display());
            }
        }
    }
    Ok(())
}
