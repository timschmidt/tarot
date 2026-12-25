//! The portal program: started and watched by Tarot, and heard only over a private socket.
//!
//! No bus name and no control socket leads here. Whoever talks on this socket was given it
//! at birth, so an ordinary program can neither ask in another's name nor answer for the
//! person. Even the portal program can only ask: the shell shows the question, and the
//! compositor takes the picture itself.
use crate::{
    CalloopData, Compositor, apps,
    screenshots::{For, LOCKED},
};
use anyhow::{Context, Result};
use rustix::net::{AddressFamily, RecvFlags, SendFlags, SocketFlags, SocketType};
use smithay::reexports::calloop::{
    Interest, LoopHandle, Mode, PostAction, RegistrationToken,
    generic::Generic,
    timer::{TimeoutAction, Timer},
};
use std::{
    collections::VecDeque,
    os::{
        fd::{AsRawFd, OwnedFd},
        unix::process::CommandExt,
    },
    path::{Path, PathBuf},
    process::ExitStatus,
    time::{Duration, Instant},
};
use tarot_core::{
    View,
    portal::{Answer, IDLE_APPS, Look, PACKET, Question, SOCKET, ToPortal, ToShell, Wish},
};

/// Questions that wait for their turn.
const WAITING: usize = 4;
/// Between tries of a program that failed again and again.
const SELDOM: Duration = Duration::from_secs(600);
/// An app that was just refused a picture cannot nag.
const REFUSED: Duration = Duration::from_secs(5);

pub struct Portal {
    program: PathBuf,
    /// The system bus of a test, or none at all: never this computer's own.
    system_bus: Option<String>,
    handle: LoopHandle<'static, CalloopData>,
    generation: u64,
    pid: Option<u32>,
    pidfd: Option<OwnedFd>,
    socket: Option<(OwnedFd, RegistrationToken)>,
    started: Instant,
    budget: tarot_core::session::RecoveryBudget,
    restart_pending: bool,
    error: Option<String>,
    /// What the program was last told.
    locked: Option<bool>,
    look: Option<Look>,
    waiting: VecDeque<Question>,
    /// On the screen, or allowed and being taken.
    asked: Option<Question>,
    refused: Option<(String, Instant)>,
    idle_apps: Vec<String>,
}

impl Drop for Portal {
    fn drop(&mut self) {
        // The closed socket ends it as well; its children and inhibitors go with it.
        if let Some(pidfd) = &self.pidfd {
            let _ = rustix::process::pidfd_send_signal(pidfd, rustix::process::Signal::TERM);
        }
    }
}

pub fn start(
    state: &mut Compositor,
    handle: LoopHandle<'static, CalloopData>,
    program: PathBuf,
    system_bus: Option<String>,
) {
    state.portal = Some(Portal {
        program,
        system_bus,
        handle,
        generation: 0,
        pid: None,
        pidfd: None,
        socket: None,
        started: Instant::now(),
        budget: Default::default(),
        restart_pending: false,
        error: None,
        locked: None,
        look: None,
        waiting: VecDeque::new(),
        asked: None,
        refused: None,
        idle_apps: Vec::new(),
    });
    attempt(state);
}

fn attempt(state: &mut Compositor) {
    let display = state.socket_name.clone();
    let events = state.app_events.clone();
    let Some(portal) = &mut state.portal else {
        return;
    };
    portal.generation += 1;
    portal.restart_pending = false;
    portal.started = Instant::now();
    match portal.spawn(&display, events) {
        Ok(()) => portal.error = None,
        Err(error) => failed(state, format!("{error:#}"), Duration::ZERO),
    }
}

impl Portal {
    fn spawn(
        &mut self,
        display: &std::ffi::OsStr,
        events: Option<smithay::reexports::calloop::channel::Sender<apps::AppEvent>>,
    ) -> Result<()> {
        let events = events.context("applications are not started yet")?;
        let (ours, theirs) = rustix::net::socketpair(
            AddressFamily::UNIX,
            SocketType::SEQPACKET,
            SocketFlags::CLOEXEC,
            None,
        )?;
        rustix::io::ioctl_fionbio(&ours, true)?;
        let mut command = apps::session_command(self.program.as_os_str(), display);
        command.env(SOCKET, theirs.as_raw_fd().to_string());
        if let Some(bus) = &self.system_bus {
            command.env("DBUS_SYSTEM_BUS_ADDRESS", bus);
        }
        // SAFETY: the child performs only the async-signal-safe fcntl syscall before
        // exec. The captured socket is owned and stays open through spawn.
        unsafe {
            command.pre_exec(move || {
                rustix::io::fcntl_setfd(&theirs, rustix::io::FdFlags::empty())?;
                Ok(())
            });
        }
        let child = command
            .spawn()
            .with_context(|| format!("launching {}", self.program.display()))?;
        crate::limits::service(child.id());
        self.pid = Some(child.id());
        self.pidfd = rustix::process::Pid::from_raw(child.id() as i32).and_then(|pid| {
            rustix::process::pidfd_open(pid, rustix::process::PidfdFlags::empty()).ok()
        });
        let tag = apps::ChildTag::Portal(self.generation);
        apps::monitor_child(self.handle.clone(), child, tag, events);
        let generation = self.generation;
        let source = Generic::new(ours.try_clone()?, Interest::READ, Mode::Level);
        let token = self
            .handle
            .insert_source(source, move |_, socket, data| {
                Ok(data.state.portal_readable(generation, socket))
            })
            .map_err(|error| anyhow::anyhow!(error.to_string()))?;
        self.socket = Some((ours, token));
        Ok(())
    }

    /// A program that does not read its few messages is stopped, and started anew.
    fn send(&mut self, message: &ToPortal) {
        let Some((socket, _)) = &self.socket else {
            return;
        };
        let sent = serde_json::to_vec(message)
            .map_err(anyhow::Error::from)
            .and_then(|packet| {
                let flags = SendFlags::NOSIGNAL | SendFlags::DONTWAIT;
                Ok(rustix::net::send(socket, &packet, flags)?)
            });
        if let Err(error) = sent {
            tracing::warn!(%error, "the portal program does not listen");
            self.hang_up();
        }
    }

    fn answer(&mut self, id: u64, answer: Answer) {
        self.send(&ToPortal::Answer { id, answer });
    }

    fn hang_up(&mut self) {
        if let Some((_, token)) = self.socket.take() {
            self.handle.remove(token);
        }
        if let Some(pidfd) = &self.pidfd {
            let _ = rustix::process::pidfd_send_signal(pidfd, rustix::process::Signal::TERM);
        }
    }

    pub fn status(&self) -> serde_json::Value {
        serde_json::json!({
            "pid": self.pid,
            "generation": self.generation,
            "error": self.error,
            "asked": self.asked.as_ref().map(|asked| &asked.app_id),
            "waiting": self.waiting.len(),
            "idle_apps": self.idle_apps,
        })
    }
}

fn failed(state: &mut Compositor, error: String, alive_for: Duration) {
    state.drop_question();
    let Some(portal) = &mut state.portal else {
        return;
    };
    portal.hang_up();
    portal.pid = None;
    portal.pidfd = None;
    portal.locked = None;
    portal.look = None;
    portal.waiting.clear();
    portal.idle_apps.clear();
    portal.error = Some(error.clone());
    // After five failures in a row only now and then, as programs started at login.
    let delay = portal.budget.failed(alive_for).unwrap_or(SELDOM);
    tracing::warn!(%error, delay_ms = delay.as_millis(), "portal program ended; it starts again");
    let generation = portal.generation;
    let timer = Timer::from_duration(delay);
    let again = portal.handle.insert_source(timer, move |_, _, data| {
        let portal = data.state.portal.as_ref();
        if portal.is_some_and(|p| p.generation == generation && p.restart_pending) {
            attempt(&mut data.state);
        }
        TimeoutAction::Drop
    });
    portal.restart_pending = again.is_ok();
}

pub fn exited(state: &mut Compositor, generation: u64, result: Result<ExitStatus, String>) {
    let Some(portal) = &state.portal else {
        return;
    };
    if portal.generation == generation {
        let alive_for = portal.started.elapsed();
        let error = match result {
            Ok(status) => format!("Portal program exited: {status}"),
            Err(error) => error,
        };
        failed(state, error, alive_for);
    }
}

impl Compositor {
    fn portal_readable(&mut self, generation: u64, socket: &OwnedFd) -> PostAction {
        // One byte more than allowed shows that a packet was too long.
        let mut packet = vec![0; PACKET + 1];
        for _ in 0..16 {
            let length = match rustix::net::recv(socket, &mut packet, RecvFlags::DONTWAIT) {
                Ok((length, _)) => length,
                Err(rustix::io::Errno::AGAIN) => return PostAction::Continue,
                Err(rustix::io::Errno::INTR) => continue,
                Err(_) => 0,
            };
            let current = self
                .portal
                .as_ref()
                .is_some_and(|portal| portal.generation == generation);
            if !current {
                return PostAction::Remove;
            }
            let message = (1..=PACKET)
                .contains(&length)
                .then(|| serde_json::from_slice::<ToShell>(&packet[..length]).ok())
                .flatten();
            let Some(message) = message else {
                if length > 0 {
                    tracing::warn!(length, "the portal program sent something unknown");
                }
                // This removes the source as well; the exit is reported on its own.
                if let Some(portal) = &mut self.portal {
                    portal.hang_up();
                }
                return PostAction::Continue;
            };
            self.portal_message(message);
        }
        PostAction::Continue
    }

    fn portal_message(&mut self, message: ToShell) {
        let locked = self.protected();
        let private = self.private_on_screen();
        let Some(portal) = &mut self.portal else {
            return;
        };
        match message {
            ToShell::Idle { mut apps } => {
                apps.truncate(IDLE_APPS);
                portal.idle_apps = apps;
            }
            ToShell::Withdraw { id } => {
                portal.waiting.retain(|question| question.id != id);
                if portal.asked.as_ref().is_some_and(|asked| asked.id == id) {
                    self.drop_question();
                }
            }
            ToShell::Ask(question) => {
                let question = question.cleaned();
                let picture = question.wish == Wish::Screenshot;
                let same = |other: &Question| other.app_id == question.app_id;
                let refusal = if locked {
                    Some(LOCKED)
                } else if picture && private {
                    Some("A password is being asked for")
                } else if portal.waiting.len() >= WAITING
                    || portal.asked.iter().chain(&portal.waiting).any(same)
                {
                    Some("Another question is still open")
                } else if picture
                    && portal.refused.as_ref().is_some_and(|(app, when)| {
                        *app == question.app_id && when.elapsed() < REFUSED
                    })
                {
                    Some("The person has just said no")
                } else {
                    None
                };
                match refusal {
                    Some(reason) => portal.answer(question.id, Answer::Refused(reason.into())),
                    None => portal.waiting.push_back(question),
                }
            }
        }
    }

    /// Tell the program about the lock, and show the next question when nothing else
    /// needs the person.
    pub fn portal_tick(&mut self, handle: &LoopHandle<'static, CalloopData>) {
        self.schedule_picture(handle);
        let locked = self.protected();
        let busy = locked
            || self.picture_wanted()
            || self.private_on_screen() && self.shell_asks()
            || self.shell.system_menu_open && self.shell.menu_visual().closing;
        let accent = tarot_ui::theme::roles().accent;
        let look = Look {
            accent: [accent.r(), accent.g(), accent.b()],
            text_percent: (self.shell.appearance.text.factor() * 100.0).round() as u16,
        };
        let Some(portal) = &mut self.portal else {
            return;
        };
        if portal.socket.is_some() && portal.locked != Some(locked) {
            portal.locked = Some(locked);
            portal.send(&ToPortal::Locked(locked));
        }
        if portal.socket.is_some() && portal.look != Some(look) {
            portal.look = Some(look);
            portal.send(&ToPortal::Look(look));
        }
        if busy || portal.asked.is_some() {
            return;
        }
        if let Some(question) = portal.waiting.pop_front() {
            portal.asked = Some(question.clone());
            let effects = self.shell.show_question(question);
            self.apply_effects(effects);
            self.cancel_input_sequences();
            self.refresh_keyboard();
            self.ui_dirty = true;
            self.redraw = true;
        }
    }

    /// Whether the shell itself waits for a password, which goes before any app.
    fn shell_asks(&self) -> bool {
        let shell = &self.shell;
        shell.network_input.is_some()
            || shell.network.secret_prompt.is_some()
            || shell.bluetooth.prompt.is_some()
            || shell.authorization.snapshot.request.is_some()
    }

    /// The person has answered in the shell.
    pub fn portal_answer(&mut self, id: u64, answer: Answer) {
        let locked = self.protected();
        let Some(portal) = &mut self.portal else {
            return;
        };
        let Some(asked) = portal.asked.take_if(|asked| asked.id == id) else {
            return;
        };
        if locked {
            portal.answer(id, Answer::Refused(LOCKED.into()));
        } else if asked.wish == Wish::Screenshot && answer == Answer::Allowed {
            portal.asked = Some(asked);
            self.want_picture(For::App(id));
        } else {
            if asked.wish == Wish::Screenshot {
                portal.refused = Some((asked.app_id, Instant::now()));
            }
            portal.answer(id, answer);
        }
    }

    pub fn portal_picture(&mut self, id: u64, result: std::result::Result<PathBuf, String>) {
        let locked = self.protected();
        let Some(portal) = &mut self.portal else {
            return;
        };
        if portal.asked.take_if(|asked| asked.id == id).is_none() {
            return;
        }
        portal.answer(
            id,
            match result {
                // It was taken before the lock, but nothing is handed out behind it.
                _ if locked => Answer::Refused(LOCKED.into()),
                Ok(path) => match file_link(&path) {
                    Some(link) => Answer::Picture(link),
                    None => Answer::Refused("The picture has no usable name".into()),
                },
                Err(error) => Answer::Refused(error),
            },
        );
    }

    /// The session is being locked: every app gets its answer now, and nobody a picture.
    pub fn portal_protected(&mut self) {
        self.forget_picture();
        let Some(portal) = &mut self.portal else {
            return;
        };
        let asked = portal.asked.take();
        for question in asked.into_iter().chain(std::mem::take(&mut portal.waiting)) {
            portal.answer(question.id, Answer::Refused(LOCKED.into()));
        }
    }

    /// The app no longer waits, or the portal program is gone.
    fn drop_question(&mut self) {
        let Some(asked) = self.portal.as_mut().and_then(|portal| portal.asked.take()) else {
            return;
        };
        self.forget_app_picture();
        let effects = self.shell.withdraw_question(asked.id);
        self.apply_effects(effects);
        self.ui_dirty = true;
        self.redraw = true;
    }

    /// An app that the person looks at and that asked for the screen to stay on.
    pub fn portal_keeps_awake(&self) -> bool {
        let (Some(portal), View::App(id)) = (&self.portal, self.shell.view) else {
            return false;
        };
        !portal.idle_apps.is_empty()
            && !self.protected()
            && !self.idle.seat_inactive
            && self
                .shell
                .cards
                .iter()
                .any(|card| card.id == id && portal.idle_apps.contains(&card.app_id))
    }
}

fn file_link(path: &Path) -> Option<String> {
    url::Url::from_file_path(path).ok().map(String::from)
}
