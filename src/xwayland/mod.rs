//! X11 programs as ordinary cards. `xwayland-satellite` runs Xwayland and shows
//! each X11 window as a normal xdg-shell window, so nothing else in Tarot has
//! to know about X11. See docs/X11_APPS.md.
//!
//! Tarot holds the X11 sockets itself and starts the two programs when the first
//! X11 program connects. They stop again when nothing uses them.

mod display;
pub mod names;

use crate::{CalloopData, Compositor, apps, state::ClientState};
use display::Display;
use smithay::{
    delegate_xdg_decoration,
    reexports::{
        calloop::{
            Interest, LoopHandle, Mode, PostAction, RegistrationToken,
            generic::Generic,
            timer::{TimeoutAction, Timer},
        },
        wayland_protocols::xdg::decoration::zv1::server::zxdg_toplevel_decoration_v1::Mode as Decoration,
        wayland_server::{
            DisplayHandle, Resource,
            protocol::{wl_output::WlOutput, wl_surface::WlSurface},
        },
    },
    utils::{Logical, Rectangle, Size},
    wayland::shell::xdg::{
        ToplevelSurface,
        decoration::{XdgDecorationHandler, XdgDecorationState},
    },
};
use std::{
    collections::HashMap,
    os::{
        fd::{AsRawFd, OwnedFd, RawFd},
        unix::{fs::PermissionsExt, net::UnixStream, process::CommandExt},
    },
    path::{Path, PathBuf},
    process::{Command, ExitStatus, Stdio},
    sync::OnceLock,
    time::{Duration, Instant},
};
use tarot_core::{Rect, WindowId, motion::WindowVisual};

const SATELLITE: &str = "xwayland-satellite";
/// How long the X server stays after its last window, for the next program.
const LINGER: Duration = Duration::from_secs(30);
/// A run this long was not a failed start.
const HEALTHY: Duration = Duration::from_secs(30);
/// From here on, waiting programs are refused rather than kept waiting.
const REFUSE_AFTER: u32 = 3;

/// `:N`, once the sockets exist. They stay until the session ends.
static DISPLAY: OnceLock<String> = OnceLock::new();

/// What programs of this session need to find the X server. Those that can use
/// Wayland must keep doing so, though many prefer X11 when they see `DISPLAY`.
fn environment(display: &str) -> [(&'static str, &str); 7] {
    [
        ("DISPLAY", display),
        ("GDK_BACKEND", "wayland,x11"),
        ("QT_QPA_PLATFORM", "wayland;xcb"),
        ("SDL_VIDEODRIVER", "wayland,x11"),
        ("MOZ_ENABLE_WAYLAND", "1"),
        ("ELECTRON_OZONE_PLATFORM_HINT", "auto"),
        // Java draws nothing under a window manager it does not know.
        ("_JAVA_AWT_WM_NONREPARENTING", "1"),
    ]
}

/// Let a program started by Tarot use X11, or keep a foreign display from it.
pub fn set_environment(command: &mut Command) {
    match DISPLAY.get() {
        Some(display) => command.envs(environment(display)),
        None => command.env_remove("DISPLAY"),
    };
}

/// The same for programs that D-Bus starts.
pub fn add_environment(variables: &mut HashMap<&'static str, &str>) {
    if let Some(display) = DISPLAY.get() {
        variables.extend(environment(display));
    }
}

#[derive(Default)]
pub struct State {
    /// Set when the session wants X11 programs at all.
    handle: Option<LoopHandle<'static, CalloopData>>,
    server: Option<Server>,
    pub names: names::WindowNames,
}

struct Server {
    program: PathBuf,
    display: Display,
    /// Sources that wait for the first X11 program.
    waiting: Vec<RegistrationToken>,
    running: Option<Running>,
    /// Stops an unused server a while after its last window closed.
    linger: Option<RegistrationToken>,
    generation: u64,
    failures: u32,
    starts: u32,
    error: Option<String>,
}

struct Running {
    pid: i32,
    pidfd: Option<OwnedFd>,
    started: Instant,
    /// Asked to stop because nothing used it; not a failure.
    stopping: bool,
}

impl Running {
    fn stop(&mut self) {
        self.stopping = true;
        if let Some(pidfd) = &self.pidfd {
            let _ = rustix::process::pidfd_send_signal(pidfd, rustix::process::Signal::TERM);
        }
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        self.stop();
    }
}

impl State {
    pub fn status(&self) -> serde_json::Value {
        let server = self.server.as_ref();
        serde_json::json!({
            "display": server.map(|s| s.display.name()),
            "pid": server.and_then(|s| s.running.as_ref()).map(|r| r.pid),
            "starts": server.map_or(0, |s| s.starts),
            "failures": server.map_or(0, |s| s.failures),
            "error": server.and_then(|s| s.error.as_ref()),
        })
    }

    /// This connection comes from the satellite Tarot started. The process is
    /// not reaped while it is recorded, so its number cannot be another's.
    pub fn is_satellite(&self, stream: &UnixStream) -> bool {
        self.server
            .as_ref()
            .and_then(|server| server.running.as_ref())
            .is_some_and(|running| {
                rustix::net::sockopt::socket_peercred(stream)
                    .is_ok_and(|peer| peer.pid.as_raw_nonzero().get() == running.pid)
            })
    }
}

/// Offer X11 to this session's programs, if the two programs are installed.
pub fn enable(state: &mut Compositor, handle: LoopHandle<'static, CalloopData>) {
    state.xwayland.handle = Some(handle);
    offer(state);
}

/// Also run before each launch, so installing the packages needs no new login.
pub fn offer(state: &mut Compositor) {
    if state.xwayland.handle.is_none() || state.xwayland.server.is_some() {
        return;
    }
    let search = std::env::var_os("PATH").unwrap_or_default();
    let find = |name: &str| std::env::split_paths(&search).find_map(|dir| program(&dir.join(name)));
    let (Some(satellite), Some(_)) = (find(SATELLITE), find("Xwayland")) else {
        tracing::debug!("X11 programs are off: xwayland-satellite or Xwayland is not installed");
        return;
    };
    let display = match Display::claim(Path::new("/tmp")) {
        Ok(display) => display,
        Err(error) => {
            tracing::warn!(%error, "X11 programs are off");
            return;
        }
    };
    let number = display.name().to_owned();
    tracing::info!(%number, "X11 programs may connect");
    let _ = DISPLAY.set(number);
    state.xwayland.server = Some(Server {
        program: satellite,
        display,
        waiting: Vec::new(),
        running: None,
        linger: None,
        generation: 0,
        failures: 0,
        starts: 0,
        error: None,
    });
    wait(state);
}

fn program(path: &Path) -> Option<PathBuf> {
    std::fs::metadata(path)
        .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
        .then(|| path.to_owned())
}

/// Sleep until an X11 program connects. The connection stays in the socket's
/// queue, and Xwayland accepts it.
fn wait(state: &mut Compositor) {
    let (Some(handle), Some(server)) = (&state.xwayland.handle, &mut state.xwayland.server) else {
        return;
    };
    for token in server.waiting.drain(..) {
        handle.remove(token);
    }
    for (index, listener) in server.display.listeners().iter().enumerate() {
        let source = rustix::io::fcntl_dupfd_cloexec(listener, 0)
            .map_err(anyhow::Error::from)
            .and_then(|listener| {
                handle
                    .insert_source(
                        Generic::new(listener, Interest::READ, Mode::Level),
                        move |_, _, data| {
                            connected(&mut data.state, index);
                            Ok(PostAction::Remove)
                        },
                    )
                    .map_err(|error| anyhow::anyhow!(error.to_string()))
            });
        match source {
            Ok(token) => server.waiting.push(token),
            Err(error) => {
                server.error = Some(error.to_string());
                tracing::warn!(%error, "cannot wait for X11 programs");
            }
        }
    }
}

/// `source` is the socket that woke us; its own callback removes it.
fn connected(state: &mut Compositor, source: usize) {
    let (Some(handle), Some(server)) = (&state.xwayland.handle, &mut state.xwayland.server) else {
        return;
    };
    for (index, token) in server.waiting.drain(..).enumerate() {
        if index != source {
            handle.remove(token);
        }
    }
    if server.running.is_some() {
        return;
    }
    server.generation += 1;
    let generation = server.generation;
    let child = match spawn(server, &state.socket_name) {
        Ok(child) => child,
        Err(error) => return failed(state, format!("cannot start: {error}")),
    };
    let pid = child.id() as i32;
    tracing::info!(pid, "X server started");
    server.starts += 1;
    server.running = Some(Running {
        pid,
        pidfd: rustix::process::Pid::from_raw(pid).and_then(|pid| {
            rustix::process::pidfd_open(pid, rustix::process::PidfdFlags::empty()).ok()
        }),
        started: Instant::now(),
        stopping: false,
    });
    if let Some(sender) = &state.app_events {
        apps::monitor_child(
            handle.clone(),
            child,
            apps::ChildTag::Xwayland(generation),
            sender.clone(),
        );
    }
    // The program may have come and gone without a window.
    stop_when_unused(state);
}

fn spawn(
    server: &Server,
    wayland_display: &std::ffi::OsStr,
) -> std::io::Result<std::process::Child> {
    let sockets: Vec<RawFd> = server
        .display
        .listeners()
        .iter()
        .map(AsRawFd::as_raw_fd)
        .collect();
    let mut command = Command::new(&server.program);
    command.arg(server.display.name());
    for socket in &sockets {
        command.args(["-listenfd", &socket.to_string()]);
    }
    command
        .env("WAYLAND_DISPLAY", wayland_display)
        .env("RUST_LOG", "warn,xwayland_process=info")
        .env_remove("WAYLAND_SOCKET")
        .env_remove("DISPLAY")
        .stdin(Stdio::null())
        .stdout(Stdio::null());
    let parent = rustix::process::getpid();
    // SAFETY: only async-signal-safe system calls between fork and exec. The
    // sockets stay open in this process while the command runs.
    unsafe {
        command.pre_exec(move || {
            rustix::process::set_parent_process_death_signal(Some(rustix::process::Signal::TERM))?;
            if rustix::process::getppid() != Some(parent) {
                return Err(std::io::Error::from_raw_os_error(libc::ESRCH));
            }
            for socket in &sockets {
                if libc::fcntl(*socket, libc::F_SETFD, 0) < 0 {
                    return Err(std::io::Error::last_os_error());
                }
            }
            Ok(())
        });
    }
    command.spawn()
}

pub fn exited(state: &mut Compositor, generation: u64, result: Result<ExitStatus, String>) {
    let Some(server) = &mut state.xwayland.server else {
        return;
    };
    if server.generation != generation {
        return;
    }
    let Some(running) = server.running.take() else {
        return;
    };
    if running.stopping {
        tracing::info!("X server stopped: no X11 program is left");
        server.failures = 0;
        server.error = None;
        return wait(state);
    }
    if running.started.elapsed() >= HEALTHY {
        server.failures = 0;
    }
    failed(
        state,
        match result {
            // The satellite also ends this way when Xwayland crashes.
            Ok(status) => format!("ended by itself: {status}"),
            Err(error) => error,
        },
    );
}

/// Accept programs again after a pause, so a server that cannot start does not
/// keep the phone busy.
fn failed(state: &mut Compositor, error: String) {
    let (Some(handle), Some(server)) = (&state.xwayland.handle, &mut state.xwayland.server) else {
        return;
    };
    server.failures += 1;
    let pause = pause(server.failures);
    tracing::warn!(%error, pause_ms = pause.as_millis(), "X server");
    server.error = Some(error);
    if server.failures >= REFUSE_AFTER {
        server.display.refuse_waiting();
    }
    let generation = server.generation;
    let scheduled = handle.insert_source(Timer::from_duration(pause), move |_, _, data| {
        if data
            .state
            .xwayland
            .server
            .as_ref()
            .is_some_and(|s| s.generation == generation && s.running.is_none())
        {
            wait(&mut data.state);
        }
        TimeoutAction::Drop
    });
    if let Err(error) = scheduled {
        tracing::warn!(%error, "X11 programs are off");
    }
}

fn pause(failures: u32) -> Duration {
    Duration::from_millis(250 << failures.saturating_sub(1).min(8)).min(Duration::from_secs(60))
}

/// Look once, a while after the last window closed. Programs may be connected
/// without a window; the server then stays until another window closes.
pub fn stop_when_unused(state: &mut Compositor) {
    if state.has_x11_window() {
        return;
    }
    let (Some(handle), Some(server)) = (&state.xwayland.handle, &mut state.xwayland.server) else {
        return;
    };
    if let Some(token) = server.linger.take() {
        handle.remove(token);
    }
    if server.running.is_none() {
        return;
    }
    let generation = server.generation;
    let scheduled = handle.insert_source(Timer::from_duration(LINGER), move |_, _, data| {
        let unused = !data.state.has_x11_window();
        if let Some(server) = &mut data.state.xwayland.server {
            server.linger = None;
        }
        if unused
            && let Some(server) = &mut data.state.xwayland.server
            && server.generation == generation
            && !server.display.in_use()
            && let Some(running) = &mut server.running
        {
            running.stop();
        }
        TimeoutAction::Drop
    });
    match scheduled {
        Ok(token) => server.linger = Some(token),
        Err(error) => tracing::warn!(%error, "cannot stop an unused X server"),
    }
}

impl Compositor {
    /// The surface belongs to an X11 program.
    pub fn is_x11(&self, surface: &WlSurface) -> bool {
        self.display_handle
            .get_client(surface.id())
            .is_ok_and(|client| {
                client
                    .get_data::<ClientState>()
                    .is_some_and(|data| data.x11)
            })
    }

    /// Until the first window the satellite knows only the output's whole scale,
    /// 2 for 1.5, and tells GTK programs to draw at that. It corrects them to the
    /// scale rounded down, and a window that changes its scale halves its size.
    pub fn x11_output_bound(&self, output: &WlOutput) {
        let x11 = output.client().is_some_and(|client| {
            client
                .get_data::<ClientState>()
                .is_some_and(|data| data.x11)
        });
        if x11 && output.version() >= 2 {
            output.scale(self.scale.factor().floor() as i32);
            output.done();
        }
    }

    fn has_x11_window(&self) -> bool {
        self.space
            .elements()
            .filter_map(|window| window.toplevel())
            .any(|top| self.is_x11(top.wl_surface()))
    }

    /// The window's title and the application it belongs to. X11 windows carry
    /// a class instead of a desktop entry's name.
    pub fn window_metadata(&self, surface: &ToplevelSurface) -> (String, String) {
        let (title, app_id) = crate::handlers::xdg_shell::metadata(surface);
        if self.is_x11(surface.wl_surface())
            && let Some(id) = self.xwayland.names.application(&app_id)
        {
            return (title, id.to_owned());
        }
        (title, app_id)
    }
}

/// The satellite rounds a menu's size down to whole units and back to pixels, so
/// a menu 71 pixels high would get 69 at scale 1.5, and GTK would make it scroll.
/// One unit more is at least the size the program asked for.
pub fn popup_size(size: Size<i32, Logical>, scale: f64) -> Size<i32, Logical> {
    if scale > 1.0 {
        (size.w + 1, size.h + 1).into()
    } else {
        size
    }
}

/// The shape whose shadow marks a dialog, smaller with its card in the overview.
pub fn dialog_edge(
    id: WindowId,
    rect: Rect,
    card: WindowVisual,
    window: Rectangle<i32, Logical>,
) -> WindowVisual {
    let shrunk = rect.width / window.size.w.max(1) as f32;
    WindowVisual {
        id,
        rect,
        corner_radius: tarot_core::design::CARD_RADIUS * 0.5 * shrunk,
        ..card
    }
}

/// Without this the satellite draws a title bar of its own. Only it is asked:
/// what Wayland programs draw around their windows stays their choice.
pub fn decorations(display: &DisplayHandle) -> XdgDecorationState {
    XdgDecorationState::new_with_filter::<Compositor, _>(display, |client| {
        client
            .get_data::<ClientState>()
            .is_some_and(|data| data.x11)
    })
}

impl XdgDecorationHandler for Compositor {
    fn new_decoration(&mut self, toplevel: ToplevelSurface) {
        // A card is all the decoration a window gets.
        toplevel.with_pending_state(|state| {
            state.decoration_mode = Some(Decoration::ServerSide);
        });
    }
    fn request_mode(&mut self, _: ToplevelSurface, _: Decoration) {}
    fn unset_mode(&mut self, _: ToplevelSurface) {}
}
delegate_xdg_decoration!(Compositor);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failed_starts_wait_longer_up_to_a_minute() {
        let pauses: Vec<_> = (1..=12).map(|n| pause(n).as_millis()).collect();
        assert_eq!(pauses[..4], [250, 500, 1000, 2000]);
        assert!(pauses.windows(2).all(|p| p[0] <= p[1]));
        assert_eq!(pauses[11], 60_000);
    }

    #[test]
    fn menus_never_get_less_than_they_asked_for() {
        for scale in [1.0, 160.0 / 120.0, 1.5, 2.0] {
            for pixels in 1..400 {
                let rounded = ((f64::from(pixels) / scale) as i32).max(1);
                let given = popup_size((rounded, rounded).into(), scale);
                let result = (f64::from(given.w) * scale) as i32;
                assert!(
                    result >= pixels && result <= pixels + 3,
                    "{pixels} at {scale}: {result}"
                );
            }
        }
    }

    #[test]
    fn programs_that_know_wayland_still_choose_it_first() {
        let variables: HashMap<_, _> = environment(":4").into();
        assert_eq!(variables["DISPLAY"], ":4");
        for name in ["GDK_BACKEND", "QT_QPA_PLATFORM", "SDL_VIDEODRIVER"] {
            assert!(variables[name].starts_with("wayland"), "{name}");
        }
    }
}
