//! What an app may hold off, and only for as long as it asks.
//!
//! - Idle: the screen stays on while the person looks at that app. Tarot decides.
//! - Suspend: a sleep inhibitor at logind, in the app's name.
//! - Logging out and switching users: Tarot has neither, so nothing is held off.
use crate::{PATH, apps, ask::text, desk::Desk};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};
use tarot_core::portal::IDLE_APPS;
use zbus::{
    Connection, ObjectServer, fdo, interface,
    message::Header,
    object_server::SignalEmitter,
    zvariant::{ObjectPath, OwnedFd, OwnedObjectPath, OwnedValue, Value},
};

const SUSPEND: u32 = 4;
const IDLE: u32 = 8;
/// Open inhibitors and monitors.
const MANY: usize = 64;

pub struct Inhibit {
    desk: Arc<Desk>,
    /// The app of every request for a lit screen.
    awake: Arc<Mutex<Vec<String>>>,
    monitors: Arc<Mutex<Vec<OwnedObjectPath>>>,
}

/// An app's wish for a lit screen, gone when this is.
struct Awake {
    desk: Arc<Desk>,
    all: Arc<Mutex<Vec<String>>>,
    app: String,
}

fn publish(desk: &Desk, all: &[String]) {
    let mut apps = all.to_vec();
    apps.sort();
    apps.dedup();
    apps.truncate(IDLE_APPS);
    desk.shell.keep_awake(apps);
}

impl Awake {
    fn new(desk: Arc<Desk>, all: Arc<Mutex<Vec<String>>>, app: String) -> Self {
        {
            let mut all = all.lock().unwrap();
            all.push(app.clone());
            publish(&desk, &all);
        }
        Self { desk, all, app }
    }
}

impl Drop for Awake {
    fn drop(&mut self) {
        let mut all = self.all.lock().unwrap();
        if let Some(at) = all.iter().position(|app| *app == self.app) {
            all.remove(at);
        }
        publish(&self.desk, &all);
    }
}

/// Lives at logind until the file is closed.
async fn no_sleep(app: &str, reason: &str) -> zbus::Result<OwnedFd> {
    let system = Connection::system().await?;
    let short = |text: &str| text.chars().take(200).collect::<String>();
    let who = if app.is_empty() { "An app" } else { app };
    let why = if reason.is_empty() { "Busy" } else { reason };
    let reply = system
        .call_method(
            Some("org.freedesktop.login1"),
            "/org/freedesktop/login1",
            Some("org.freedesktop.login1.Manager"),
            "Inhibit",
            &("sleep", short(who), short(why), "block"),
        )
        .await?;
    reply.body().deserialize()
}

struct Session {
    desk: Arc<Desk>,
    path: OwnedObjectPath,
    monitors: Arc<Mutex<Vec<OwnedObjectPath>>>,
}

#[interface(name = "org.freedesktop.impl.portal.Session")]
impl Session {
    async fn close(
        &self,
        #[zbus(connection)] connection: &Connection,
        #[zbus(object_server)] server: &ObjectServer,
        #[zbus(header)] header: Header<'_>,
    ) -> fdo::Result<()> {
        self.desk.check(connection, &header).await?;
        self.monitors
            .lock()
            .unwrap()
            .retain(|path| *path != self.path);
        // Removing waits for calls in progress, and this is one.
        let (server, path) = (server.clone(), self.path.clone());
        let remove = async move {
            let _ = server.remove::<Session, _>(path).await;
        };
        connection
            .executor()
            .spawn(remove, "monitor closed")
            .detach();
        Ok(())
    }

    #[zbus(signal)]
    async fn closed(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;

    #[zbus(property, name = "version")]
    fn version(&self) -> u32 {
        1
    }
}

fn state(locked: bool) -> HashMap<&'static str, Value<'static>> {
    HashMap::from([
        ("screensaver-active", Value::Bool(locked)),
        // 1 means running; Tarot never asks apps before it ends.
        ("session-state", Value::U32(1)),
    ])
}

impl Inhibit {
    pub fn new(desk: Arc<Desk>) -> Self {
        Self {
            desk,
            awake: Arc::default(),
            monitors: Arc::default(),
        }
    }
}

#[interface(name = "org.freedesktop.impl.portal.Inhibit")]
impl Inhibit {
    #[allow(clippy::too_many_arguments)] // Standard D-Bus signature.
    async fn inhibit(
        &self,
        handle: ObjectPath<'_>,
        app_id: &str,
        _window: &str,
        flags: u32,
        options: HashMap<String, OwnedValue>,
        #[zbus(connection)] connection: &Connection,
        #[zbus(object_server)] server: &ObjectServer,
        #[zbus(header)] header: Header<'_>,
    ) -> fdo::Result<()> {
        self.desk.check(connection, &header).await?;
        if self.desk.open_requests() >= MANY {
            return Err(fdo::Error::LimitsExceeded("Too much is held off".into()));
        }
        let sleep = if flags & SUSPEND != 0 {
            let (app, reason) = (apps::name(app_id), text(&options, "reason"));
            let held = no_sleep(&app, &reason).await;
            Some(held.map_err(|error| fdo::Error::Failed(error.to_string()))?)
        } else {
            None
        };
        // Tarot knows an app by its id; without one there is no card to look at.
        let lit = flags & IDLE != 0 && (1..=255).contains(&app_id.len());
        let awake =
            lit.then(|| Awake::new(self.desk.clone(), self.awake.clone(), app_id.to_owned()));
        // The answer is due now, but the request lasts until it is closed.
        let (desk, server) = (self.desk.clone(), server.clone());
        let handle = OwnedObjectPath::from(handle.to_owned());
        let (ready, started) = async_channel::bounded::<()>(1);
        let hold = async move {
            let until_closed = async {
                drop(ready);
                futures_lite::future::pending::<()>().await;
            };
            let _ = desk.request(&server, &handle, (), until_closed).await;
            drop((sleep, awake));
        };
        connection.executor().spawn(hold, "inhibitor").detach();
        // Closing it must find it.
        let _ = started.recv().await;
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    async fn create_monitor(
        &self,
        _handle: ObjectPath<'_>,
        session_handle: ObjectPath<'_>,
        _app_id: &str,
        _window: &str,
        #[zbus(connection)] connection: &Connection,
        #[zbus(object_server)] server: &ObjectServer,
        #[zbus(header)] header: Header<'_>,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
    ) -> fdo::Result<u32> {
        self.desk.check(connection, &header).await?;
        let path = OwnedObjectPath::from(session_handle.to_owned());
        let session = Session {
            desk: self.desk.clone(),
            path: path.clone(),
            monitors: self.monitors.clone(),
        };
        if self.monitors.lock().unwrap().len() >= MANY || !server.at(&path, session).await? {
            return Ok(crate::FAILED);
        }
        self.monitors.lock().unwrap().push(path);
        Self::state_changed(&emitter, &session_handle, state(self.desk.shell.locked())).await?;
        Ok(crate::DONE)
    }

    /// Tarot's session never ends on a question, so there is nothing to answer.
    fn query_end_response(&self, _session_handle: ObjectPath<'_>) {}

    #[zbus(signal)]
    async fn state_changed(
        emitter: &SignalEmitter<'_>,
        session_handle: &ObjectPath<'_>,
        state: HashMap<&str, Value<'_>>,
    ) -> zbus::Result<()>;

    #[zbus(property, name = "version")]
    fn version(&self) -> u32 {
        3
    }
}

/// Tell every monitor about the lock, and drop those whose xdg-desktop-portal is gone.
pub async fn follow_lock(connection: Connection, desk: Arc<Desk>) {
    let mut told = desk.shell.locked();
    loop {
        desk.shell.lock_changed().await;
        let server = connection.object_server();
        let Ok(inhibit) = server.interface::<_, Inhibit>(PATH).await else {
            continue;
        };
        let monitors = inhibit.get().await.monitors.clone();
        if !desk.has_frontend() {
            let old = std::mem::take(&mut *monitors.lock().unwrap());
            for path in old {
                let _ = server.remove::<Session, _>(path).await;
            }
        }
        let locked = desk.shell.locked();
        if std::mem::replace(&mut told, locked) == locked {
            continue;
        }
        let all = monitors.lock().unwrap().clone();
        for path in all {
            let emitter = inhibit.signal_emitter();
            let _ = Inhibit::state_changed(emitter, &path, state(locked)).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tarot_core::portal::ToShell;

    #[test]
    fn an_app_keeps_the_screen_lit_until_its_last_wish_ends() {
        let (shell, tarot) = crate::shell::tests::pair();
        let desk = Arc::new(Desk::with(shell));
        let all = Arc::default();
        let wish = |app: &str| Awake::new(desk.clone(), Arc::clone(&all), app.into());
        let heard = || match crate::shell::tests::heard(&tarot) {
            ToShell::Idle { apps } => apps.join(" "),
            other => panic!("{other:?}"),
        };
        let first = wish("b");
        assert_eq!(heard(), "b");
        let second = wish("b");
        assert_eq!(heard(), "b");
        let third = wish("a");
        assert_eq!(heard(), "a b");
        drop(first);
        assert_eq!(heard(), "a b");
        drop(second);
        assert_eq!(heard(), "a");
        drop(third);
        assert_eq!(heard(), "");
    }
}
