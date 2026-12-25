//! Installed applications. XDG precedence is applied before visibility filters.

pub(crate) mod android;
pub mod autostart;
mod exec;
pub(crate) mod uri;
pub(crate) mod watch;

use anyhow::{Context, Result, anyhow};
use freedesktop_desktop_entry as desktop;
use std::{
    collections::{BTreeMap, HashSet},
    ffi::OsStr,
    fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::{Child, Command},
};
use tarot_core::{
    Application,
    launch::{PATIENCE, is_app},
};

use crate::xwayland::names::{Entry, WindowNames};

#[derive(Clone, Copy)]
pub enum ChildTag {
    Application(u64),
    Android(tarot_core::android::Session),
    AndroidRemoval,
    InputMethod(u64),
    Xwayland(u64),
    Locker(u64),
    Portal(u64),
}

pub enum AppEvent {
    /// A fresh catalog after installed desktop entries changed.
    Catalog(Box<Registry>),
    OpenUri {
        generation: u64,
        search_revision: u64,
        uri: String,
    },
    UriFinished {
        generation: u64,
        search_revision: u64,
        handler: Option<String>,
        success: bool,
    },
    Launch {
        id: String,
        /// What to open, after the arguments of its desktop entry.
        arguments: Vec<String>,
        generation: u64,
    },
    /// Run `waydroid session start|stop` for Keep Android ready.
    AndroidSession(tarot_core::android::Session),
    /// Run `tarot-android remove`, which reports failures itself.
    RemoveAndroidApp(String),
    Exited {
        tag: ChildTag,
        result: std::result::Result<std::process::ExitStatus, String>,
    },
}

/// Called only for a session whose private bus was explicitly selected by its launcher.
pub fn publish_activation_environment(socket: &OsStr) -> Result<()> {
    let connection = zbus::blocking::connection::Builder::session()?
        .method_timeout(std::time::Duration::from_secs(3))
        .build()?;
    let proxy = zbus::blocking::fdo::DBusProxy::new(&connection)?;
    proxy.update_activation_environment(activation_environment(socket)?)?;
    Ok(())
}

pub fn activation_environment(
    socket: &OsStr,
) -> Result<std::collections::HashMap<&'static str, &str>> {
    let socket = socket
        .to_str()
        .context("Wayland socket name is not UTF-8")?;
    let mut variables = std::collections::HashMap::from([
        ("WAYLAND_DISPLAY", socket),
        ("DISPLAY", ""),
        ("XDG_CURRENT_DESKTOP", "Tarot"),
        ("XDG_SESSION_DESKTOP", "tarot"),
        ("XDG_SESSION_TYPE", "wayland"),
        ("GDK_BACKEND", "wayland"),
        ("QT_QPA_PLATFORM", "wayland"),
    ]);
    crate::xwayland::add_environment(&mut variables);
    Ok(variables)
}

pub fn init(
    handle: smithay::reexports::calloop::LoopHandle<'static, crate::CalloopData>,
    state: &mut crate::Compositor,
) -> Result<()> {
    use smithay::reexports::calloop::{
        channel,
        timer::{TimeoutAction, Timer},
    };
    let registry = Registry::from_environment();
    state.shell.applications = registry.applications.clone();
    state.xwayland.names = registry.window_names.clone();
    let registry = std::rc::Rc::new(std::cell::RefCell::new(registry));
    state.shell.launcher.settings = state
        .preferences
        .as_ref()
        .and_then(|s| s.initial.launcher.clone())
        .unwrap_or_default();
    state.shell.favorites = state
        .preferences
        .as_ref()
        .and_then(|server| server.initial.quick_launch.clone())
        .unwrap_or_else(|| tarot_core::quick_launch::Favorites::initial(&state.shell.applications));
    let (sender, receiver) = channel::channel::<AppEvent>();
    state.app_events = Some(sender.clone());
    let uri_requests = uri::start(sender.clone());
    watch_catalog(sender.clone());
    let loop_handle = handle.clone();
    let mut android_runner = tarot_core::android::Runner::default();
    handle.insert_source(receiver, move |event, _, data| {
        let channel::Event::Msg(event) = event else { return; };
        match event {
            AppEvent::OpenUri { generation, search_revision, uri } => {
                if data.state.protected() {
                    launch_failed(&mut data.state, generation, false, "Browser request canceled while the session was protected.".into());
                    return;
                }
                if uri_requests.try_send(uri::Request { generation, search_revision, uri, display: data.state.socket_name.clone() }).is_err() {
                    launch_failed(&mut data.state, generation, false, "Another browser request is in progress. Try again.".into());
                }
            }
            AppEvent::UriFinished { generation, search_revision, handler, success } => {
                let current = data.state.shell.launch_feedback.as_ref().is_some_and(|f| f.generation == generation && f.pending);
                if !current { return; }
                launch_failed(&mut data.state, generation, false, if success { "Request handed to the default browser." } else { "Unable to open the default browser. Check its installation and default-app setting, then try again." }.into());
                if success && !data.state.protected() && data.state.shell.just_type_active() && data.state.shell.search.revision == search_revision
                    && !data.state.shell.system_menu_open && !data.state.shell.notifications_open
                    && let Some(handler) = handler {
                    let app_id = handler.strip_suffix(".desktop").unwrap_or(&handler);
                    if let Some(id) = data.state.shell.cards.iter().rev().find(|c| !c.closing && (c.app_id == app_id || c.app_id == handler)).map(|c| c.id) {
                        data.state.apply_command(tarot_core::Command::Activate(id));
                        data.state.shell.launch_feedback = None;
                    }
                }
            }
            AppEvent::Launch { id, arguments, generation } => {
                crate::xwayland::offer(&mut data.state);
                let activation = data.state.grant_activation();
                let launched = registry.borrow().launch(&id, &arguments, &data.state.socket_name, activation);
                match launched {
                    Ok(child) => {
                        if let Some(feedback) = &mut data.state.shell.launch_feedback { feedback.running = true; }
                        monitor_child(loop_handle.clone(), child, ChildTag::Application(generation), sender.clone());
                    }
                    Err(error) => {
                        launch_failed(&mut data.state, generation, false, format!("{error:#}."));
                        return;
                    }
                }
                if let Err(error) = loop_handle.insert_source(Timer::from_duration(PATIENCE), move |_, _, data| {
                    // Still pending, so nothing was heard from it.
                    if data.state.shell.launch_feedback.as_ref().is_some_and(|f| f.generation == generation && f.pending) {
                        let running = data.state.shell.launch_feedback.as_ref().is_some_and(|f| f.running);
                        launch_failed(&mut data.state, generation, running, if running {
                            "It may still be starting."
                        } else {
                            "It ended without opening a window."
                        }.into());
                    }
                    TimeoutAction::Drop
                }) { tracing::warn!(%error, "could not schedule application startup check"); }
            }
            AppEvent::Catalog(next) => {
                // Installed desktop entries changed (for example an Android
                // app added by Waydroid): new launches use the new entries.
                let applications = next.applications.clone();
                data.state.xwayland.names = next.window_names.clone();
                *registry.borrow_mut() = *next;
                data.state.shell.set_applications(applications);
                data.state.ui_dirty = true;
                data.state.redraw = true;
            }
            AppEvent::AndroidSession(session) => {
                let next = android_runner.request(session);
                run_android(&mut android_runner, next, &data.state.socket_name, &loop_handle, &sender);
            }
            AppEvent::RemoveAndroidApp(package) => {
                match android::removal(&package, &data.state.socket_name).spawn() {
                    Ok(child) => monitor_child(loop_handle.clone(), child, ChildTag::AndroidRemoval, sender.clone()),
                    Err(error) => tracing::warn!(%error, "could not run tarot-android"),
                }
            }
            AppEvent::Exited { tag: ChildTag::AndroidRemoval, result } => {
                tracing::info!(?result, "tarot-android remove ended");
            }
            AppEvent::Exited { tag: ChildTag::Android(session), result } => {
                use tarot_core::android::Session;
                match result {
                    Ok(status) if status.success() => tracing::info!(?session, "waydroid session command finished"),
                    // A start also ends this way when Android is already running.
                    Ok(status) if session == Session::Start => tracing::info!(%status, "waydroid session start ended"),
                    Ok(status) => tracing::warn!(%status, ?session, "waydroid session command failed"),
                    Err(error) => tracing::warn!(%error, ?session, "waydroid session command was not reaped cleanly"),
                }
                let next = android_runner.finished(session);
                run_android(&mut android_runner, next, &data.state.socket_name, &loop_handle, &sender);
            }
            AppEvent::Exited { tag: ChildTag::Locker(generation), .. } => {crate::lock::exited(&mut data.state,generation);}
            AppEvent::Exited { tag: ChildTag::Portal(generation), result } => {
                crate::portal::exited(&mut data.state, generation, result);
            }
            AppEvent::Exited { tag: ChildTag::InputMethod(generation), result } => {
                crate::input_method_process::exited(&mut data.state, generation, result);
            }
            AppEvent::Exited { tag: ChildTag::Xwayland(generation), result } => {
                crate::xwayland::exited(&mut data.state, generation, result);
            }
            AppEvent::Exited { tag: ChildTag::Application(generation), result } => {
                match result {
                    // It may have handed over to a copy that runs already, or to a service.
                    Ok(status) if status.success() => handed_over(&mut data.state, generation),
                    Ok(status) => launch_failed(&mut data.state, generation, false, ended(status)),
                    Err(error) => launch_failed(&mut data.state, generation, false, error),
                }
            }
        }
    }).map_err(|error| anyhow!(error.to_string()))?;
    Ok(())
}

/// Rescan desktop entries after their folders change, off the compositor loop.
fn watch_catalog(sender: smithay::reexports::calloop::channel::Sender<AppEvent>) {
    let spawned = std::thread::Builder::new()
        .name("tarot-app-catalog".into())
        .spawn(move || {
            let mut folders = watch::Folders::new(desktop::default_paths())?;
            loop {
                folders.changed()?;
                let next = Registry::from_environment();
                if sender.send(AppEvent::Catalog(Box::new(next))).is_err() {
                    return rustix::io::Result::Ok(());
                }
            }
        });
    if let Err(error) = spawned {
        tracing::warn!(%error, "could not watch application folders");
    }
}

/// Spawn Waydroid session commands; a command that cannot start counts as
/// finished, so a queued one still runs. Failures are logged, never fatal.
fn run_android(
    runner: &mut tarot_core::android::Runner,
    mut next: Option<tarot_core::android::Session>,
    wayland_display: &OsStr,
    handle: &smithay::reexports::calloop::LoopHandle<'static, crate::CalloopData>,
    sender: &smithay::reexports::calloop::channel::Sender<AppEvent>,
) {
    while let Some(session) = next {
        next = match android::command(session, wayland_display).spawn() {
            Ok(child) => {
                crate::limits::application(child.id());
                tracing::info!(?session, "running waydroid session command");
                monitor_child(
                    handle.clone(),
                    child,
                    ChildTag::Android(session),
                    sender.clone(),
                );
                None
            }
            Err(error) => {
                tracing::warn!(%error, ?session, "could not run waydroid");
                runner.finished(session)
            }
        };
    }
}

/// A child of this session: its displays and desktop identity, no stdin,
/// starting in the home directory.
pub(crate) fn session_command(program: &OsStr, wayland_display: &OsStr) -> Command {
    let mut command = Command::new(program);
    command
        .env("WAYLAND_DISPLAY", wayland_display)
        .env("GDK_BACKEND", "wayland")
        .env("QT_QPA_PLATFORM", "wayland")
        .env("XDG_SESSION_TYPE", "wayland")
        .env("XDG_CURRENT_DESKTOP", "Tarot")
        .env("XDG_SESSION_DESKTOP", "tarot")
        .stdin(std::process::Stdio::null());
    crate::appearance::tell(&mut command);
    crate::xwayland::set_environment(&mut command);
    if let Some(home) = std::env::var_os("HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
    {
        command.current_dir(home);
    }
    command
}

fn launch_failed(state: &mut crate::Compositor, generation: u64, running: bool, message: String) {
    if state.shell.launch_failed(generation, message, running) {
        state.ui_dirty = true;
        state.redraw = true;
    }
}

/// How a program ended, for a person.
fn ended(status: std::process::ExitStatus) -> String {
    use std::os::unix::process::ExitStatusExt;
    match (status.code(), status.signal()) {
        (Some(127), _) => "A program that it needs is missing.".into(),
        (Some(code), _) => format!("It stopped with error {code}."),
        (_, Some(signal)) => format!("It crashed (signal {signal})."),
        _ => "It stopped.".into(),
    }
}

/// The program ended well without a window. If the application has a card already, that is
/// what it handed over to; otherwise its window may still come from elsewhere.
fn handed_over(state: &mut crate::Compositor, generation: u64) {
    let Some(feedback) = &mut state.shell.launch_feedback else {
        return;
    };
    if feedback.generation != generation {
        return;
    }
    feedback.running = false;
    if !feedback.pending {
        feedback.message = "It ended without opening a window.".into();
        state.ui_dirty = true;
        state.redraw = true;
        return;
    }
    let id = feedback.application_id.clone();
    let left = feedback.left;
    let card = state
        .shell
        .cards
        .iter()
        .rev()
        .find(|card| !card.closing && is_app(&card.app_id, &id))
        .map(|card| card.id);
    if let Some(card) = card {
        state.shell.launch_feedback = None;
        if !left && !state.protected() {
            state.apply_command(tarot_core::Command::Activate(card));
        }
        state.ui_dirty = true;
        state.redraw = true;
    }
}

/// pidfd readiness reaps children without polling an idle compositor.
pub fn monitor_child(
    handle: smithay::reexports::calloop::LoopHandle<'static, crate::CalloopData>,
    child: Child,
    tag: ChildTag,
    sender: smithay::reexports::calloop::channel::Sender<AppEvent>,
) {
    use rustix::process::{Pid, PidfdFlags, pidfd_open};
    use smithay::reexports::calloop::{Interest, Mode, PostAction, generic::Generic};
    let pidfd =
        Pid::from_raw(child.id() as i32).and_then(|pid| pidfd_open(pid, PidfdFlags::empty()).ok());
    let child = std::sync::Arc::new(std::sync::Mutex::new(child));
    if let Some(pidfd) = pidfd {
        let monitored = child.clone();
        let events = sender.clone();
        let result = handle.insert_source(
            Generic::new(pidfd, Interest::READ, Mode::Level),
            move |_, _, _| {
                let result = monitored
                    .lock()
                    .map_err(|_| std::io::Error::other("child monitor poisoned"))?
                    .try_wait();
                match result {
                    Ok(None) => return Ok(PostAction::Continue),
                    Ok(Some(status)) => {
                        let _ = events.send(AppEvent::Exited {
                            tag,
                            result: Ok(status),
                        });
                    }
                    Err(error) => {
                        let _ = events.send(AppEvent::Exited {
                            tag,
                            result: Err(error.to_string()),
                        });
                    }
                }
                Ok(PostAction::Remove)
            },
        );
        if result.is_ok() {
            return;
        }
        tracing::warn!("pidfd registration failed; using a child wait worker");
    }
    std::thread::spawn(move || {
        let result = child
            .lock()
            .map_err(|_| "child monitor poisoned".to_string())
            .and_then(|mut child| child.wait().map_err(|error| error.to_string()));
        let _ = sender.send(AppEvent::Exited { tag, result });
    });
}

#[derive(Clone, Debug)]
pub struct LaunchSpec {
    pub argv: Vec<String>,
    pub directory: Option<PathBuf>,
}

#[derive(Default)]
pub struct Registry {
    pub applications: Vec<Application>,
    pub window_names: WindowNames,
    specs: BTreeMap<String, std::result::Result<LaunchSpec, String>>,
}

impl Registry {
    pub fn from_environment() -> Self {
        let locales = desktop::get_languages_from_env();
        let search = std::env::var_os("PATH")
            .map(|value| std::env::split_paths(&value).collect::<Vec<_>>())
            .unwrap_or_default();
        Self::scan(desktop::default_paths(), &locales, &search)
    }

    pub fn scan(
        paths: impl IntoIterator<Item = PathBuf>,
        locales: &[String],
        executable_paths: &[PathBuf],
    ) -> Self {
        let mut registry = Self::default();
        let mut seen = HashSet::new();
        let mut classes = BTreeMap::new();
        for root in paths {
            let mut files = Vec::new();
            walk(&root, 0, &mut files);
            files.sort();
            for path in files {
                let Ok(relative) = path.strip_prefix(&root) else {
                    continue;
                };
                let id = relative
                    .components()
                    .map(|part| part.as_os_str().to_string_lossy())
                    .collect::<Vec<_>>()
                    .join("-");
                if !seen.insert(id.clone()) {
                    continue;
                }
                // Hidden/invalid higher-priority files must not reveal a lower-priority entry.
                if fs::metadata(&path).is_ok_and(|metadata| metadata.len() > 1024 * 1024) {
                    continue;
                }
                let Ok(entry) = desktop::DesktopEntry::from_path(&path, Some(locales)) else {
                    continue;
                };
                if entry.type_() != Some("Application") || entry.hidden() || entry.no_display() {
                    continue;
                }
                if entry
                    .only_show_in()
                    .is_some_and(|desktops| !desktops.contains(&"Tarot"))
                    || entry
                        .not_show_in()
                        .is_some_and(|desktops| desktops.contains(&"Tarot"))
                {
                    continue;
                }
                let Some(name) = entry
                    .name(locales)
                    .filter(|name| !name.trim().is_empty())
                    .map(|name| name.into_owned())
                else {
                    continue;
                };
                let icon = entry.icon().map(str::to_owned);
                let result =
                    launch_spec(&entry, &name, executable_paths).map_err(|error| error.to_string());
                registry.applications.push(Application {
                    id: id.clone(),
                    name,
                    description: entry
                        .comment(locales)
                        .map(|text| text.into_owned())
                        .unwrap_or_default(),
                    icon,
                    keywords: entry
                        .keywords(locales)
                        .unwrap_or_default()
                        .into_iter()
                        .map(|value| value.into_owned())
                        .collect(),
                    unavailable: result.as_ref().err().cloned(),
                });
                if let Some(class) = entry.startup_wm_class() {
                    classes.insert(id.clone(), class.to_owned());
                }
                registry.specs.insert(id, result);
            }
        }
        registry
            .applications
            .sort_by_cached_key(|app| (app.name.to_lowercase(), app.id.clone()));
        registry.window_names = WindowNames::new(registry.specs.iter().map(|(id, spec)| {
            Entry {
                id,
                window_class: classes.get(id).map(String::as_str),
                program: spec
                    .as_ref()
                    .ok()
                    .and_then(|spec| spec.argv.first())
                    .map(String::as_str),
            }
        }));
        registry
    }

    /// `activation` lets an app that already runs bring its window forward.
    pub fn launch(
        &self,
        id: &str,
        arguments: &[String],
        wayland_display: &OsStr,
        activation: Option<String>,
    ) -> Result<Child> {
        let spec = self
            .specs
            .get(id)
            .ok_or_else(|| anyhow!("application is no longer installed"))?
            .as_ref()
            .map_err(|reason| anyhow!(reason.clone()))?;
        let (program, args) = spec.argv.split_first().context("empty launch command")?;
        let mut command = session_command(OsStr::new(program), wayland_display);
        command.args(args).args(arguments);
        if let Some(directory) = &spec.directory {
            command.current_dir(directory);
        }
        if let Some(token) = activation {
            // Older toolkits read only the second name.
            command.env("XDG_ACTIVATION_TOKEN", &token);
            command.env("DESKTOP_STARTUP_ID", token);
        }
        let child = command.spawn().context("starting application")?;
        crate::limits::application(child.id());
        Ok(child)
    }
}

fn walk(root: &Path, depth: u8, files: &mut Vec<PathBuf>) {
    if depth > 16 || files.len() >= 10_000 {
        return;
    }
    let Ok(entries) = fs::read_dir(root) else {
        return;
    };
    for entry in entries.flatten() {
        if files.len() >= 10_000 {
            break;
        }
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_dir() {
            walk(&entry.path(), depth + 1, files);
        } else if entry.path().extension() == Some(OsStr::new("desktop"))
            && (kind.is_file() || kind.is_symlink())
        {
            files.push(entry.path());
        }
    }
}

fn launch_spec(entry: &desktop::DesktopEntry, name: &str, paths: &[PathBuf]) -> Result<LaunchSpec> {
    if let Some(program) = entry.try_exec() {
        resolve_executable(program, paths).context("A program that it needs is missing")?;
    }
    let mut argv = exec::parse(
        entry
            .exec()
            .context("This application requires D-Bus activation without an Exec fallback.")?,
        name,
        entry.icon(),
        &entry.path.to_string_lossy(),
    )?;
    argv[0] = resolve_executable(&argv[0], paths)?
        .to_string_lossy()
        .into_owned();
    if entry.terminal() {
        let terminal = resolve_executable("foot", paths)
            .context("Terminal applications require foot to be installed.")?;
        argv.splice(0..0, [terminal.to_string_lossy().into_owned(), "--".into()]);
    }
    let directory = entry
        .path()
        .filter(|value| !value.is_empty())
        .map(PathBuf::from);
    anyhow::ensure!(
        directory.as_ref().is_none_or(|path| path.is_absolute()),
        "Application working directory must be absolute."
    );
    Ok(LaunchSpec { argv, directory })
}

fn resolve_executable(program: &str, paths: &[PathBuf]) -> Result<PathBuf> {
    let executable = |path: &Path| {
        fs::metadata(path)
            .is_ok_and(|metadata| metadata.is_file() && metadata.permissions().mode() & 0o111 != 0)
    };
    let path = Path::new(program);
    if path.is_absolute() && executable(path) {
        return Ok(path.into());
    }
    if !program.contains('/')
        && let Some(path) = paths
            .iter()
            .map(|directory| directory.join(program))
            .find(|path| executable(path))
    {
        return Ok(path);
    }
    Err(anyhow!("Its program is missing: {program}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hidden_user_entry_masks_system_app_and_nested_ids_remain_stable() {
        let dir = tempfile::tempdir().unwrap();
        let user = dir.path().join("user");
        let system = dir.path().join("system");
        fs::create_dir_all(&user).unwrap();
        fs::create_dir_all(system.join("tools")).unwrap();
        fs::write(
            system.join("masked.desktop"),
            "[Desktop Entry]\nType=Application\nName=System App\nExec=/bin/echo\n",
        )
        .unwrap();
        fs::write(
            user.join("masked.desktop"),
            "[Desktop Entry]\nHidden=true\n",
        )
        .unwrap();
        fs::write(
            system.join("tools/visible.desktop"),
            "[Desktop Entry]\nType=Application\nName=Visible\nExec=/bin/echo %c\n",
        )
        .unwrap();
        let registry = Registry::scan([user, system], &[], &[]);
        assert_eq!(registry.applications.len(), 1);
        assert_eq!(registry.applications[0].id, "tools-visible.desktop");
        assert_eq!(
            registry.specs["tools-visible.desktop"]
                .as_ref()
                .unwrap()
                .argv,
            ["/bin/echo", "Visible"]
        );
    }

    #[test]
    fn desktop_visibility_and_launch_failures_are_explicit() {
        let dir = tempfile::tempdir().unwrap();
        for (id, fields) in [
            ("hidden", "NoDisplay=true"),
            ("gnome", "OnlyShowIn=GNOME;"),
            ("excluded", "NotShowIn=Tarot;"),
            ("missing", "TryExec=/tarot-missing-executable"),
            ("badexec", "Exec=/bin/echo %z"),
        ] {
            fs::write(
                dir.path().join(format!("{id}.desktop")),
                format!("[Desktop Entry]\nType=Application\nName={id}\nExec=/bin/echo\n{fields}\n"),
            )
            .unwrap();
        }
        let registry = Registry::scan([dir.path().into()], &[], &[]);
        assert_eq!(registry.applications.len(), 2);
        assert!(
            registry
                .applications
                .iter()
                .all(|app| app.unavailable.is_some())
        );
    }

    #[test]
    fn terminal_entries_wrap_structured_arguments_without_shell_reparsing() {
        let dir = tempfile::tempdir().unwrap();
        let terminal = dir.path().join("foot");
        fs::write(&terminal, "#!/bin/sh\nexit 0\n").unwrap();
        fs::set_permissions(&terminal, fs::Permissions::from_mode(0o755)).unwrap();
        fs::write(dir.path().join("cli.desktop"), "[Desktop Entry]\nType=Application\nName=CLI\nExec=/bin/echo \"two words\"\nTerminal=true\n").unwrap();
        let registry = Registry::scan([dir.path().into()], &[], &[dir.path().into()]);
        assert_eq!(
            registry.specs["cli.desktop"].as_ref().unwrap().argv,
            [
                terminal.to_string_lossy().as_ref(),
                "--",
                "/bin/echo",
                "two words"
            ]
        );
    }
}
