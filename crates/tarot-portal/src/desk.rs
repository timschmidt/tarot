//! Who may call, and the requests that are open.
use crate::shell::Shell;
use async_channel::Sender;
use futures_lite::future::or;
use std::{
    collections::HashMap,
    future::Future,
    os::unix::fs::MetadataExt,
    path::Path,
    sync::{Arc, Mutex},
};
use zbus::{
    Connection, ObjectServer, fdo, interface,
    message::Header,
    names::UniqueName,
    zvariant::{ObjectPath, OwnedObjectPath},
};

pub const FRONTEND: &str = "org.freedesktop.portal.Desktop";

pub struct Desk {
    pub shell: Arc<Shell>,
    frontend: Mutex<Option<UniqueName<'static>>>,
    /// Sending on one, or dropping it, ends that request.
    open: Mutex<HashMap<OwnedObjectPath, Sender<()>>>,
}

/// The object that xdg-desktop-portal closes when the app gives up or is gone.
struct Request {
    desk: Arc<Desk>,
    handle: OwnedObjectPath,
}

#[interface(name = "org.freedesktop.impl.portal.Request")]
impl Request {
    async fn close(
        &self,
        #[zbus(connection)] connection: &Connection,
        #[zbus(header)] header: Header<'_>,
    ) -> fdo::Result<()> {
        self.desk.check(connection, &header).await?;
        self.desk.open.lock().unwrap().remove(&self.handle);
        Ok(())
    }
}

/// xdg-desktop-portal itself, as the system installed it. A program that only took its
/// name could otherwise ask in the name of any app. `running` is the link in /proc: in a
/// mount namespace of its own a program may have any path, so it must be the very file that
/// is at that path here.
fn genuine(running: &Path) -> bool {
    let Ok(program) = running.read_link() else {
        return false;
    };
    let (Ok(running), Ok(installed)) = (running.metadata(), program.metadata()) else {
        return false;
    };
    program.file_name() == Some("xdg-desktop-portal".as_ref())
        && (running.dev(), running.ino()) == (installed.dev(), installed.ino())
        && trusted(running.uid(), running.mode())
}

fn trusted(owner: u32, mode: u32) -> bool {
    owner == 0 && mode & 0o022 == 0
}

impl Desk {
    pub fn new(shell: Shell) -> Self {
        Self::with(Arc::new(shell))
    }

    pub fn with(shell: Arc<Shell>) -> Self {
        Self {
            shell,
            frontend: Mutex::default(),
            open: Mutex::default(),
        }
    }

    /// Only xdg-desktop-portal is served: it knows which app it speaks for.
    pub async fn check(&self, connection: &Connection, header: &Header<'_>) -> fdo::Result<()> {
        let denied = || fdo::Error::AccessDenied("Only xdg-desktop-portal may ask this".into());
        let sender = header.sender().ok_or_else(denied)?;
        if self.frontend.lock().unwrap().as_ref() == Some(sender) {
            return Ok(());
        }
        let bus = fdo::DBusProxy::new(connection).await?;
        let name = zbus::names::BusName::try_from(FRONTEND).map_err(|_| denied())?;
        let owner = bus.get_name_owner(name).await.map_err(|_| denied())?;
        if owner.as_str() != sender.as_str() {
            return Err(denied());
        }
        let process = bus.get_connection_unix_process_id(sender.clone().into());
        if !genuine(Path::new(&format!("/proc/{}/exe", process.await?))) {
            return Err(denied());
        }
        *self.frontend.lock().unwrap() = Some(sender.to_owned());
        Ok(())
    }

    pub fn has_frontend(&self) -> bool {
        self.frontend.lock().unwrap().is_some()
    }

    pub fn open_requests(&self) -> usize {
        self.open.lock().unwrap().len()
    }

    /// Nobody is left to hear an answer or to end an inhibitor.
    pub fn frontend_gone(&self) {
        *self.frontend.lock().unwrap() = None;
        self.open.lock().unwrap().clear();
    }

    /// Do the work unless the request is closed first. Dropping the work undoes it.
    pub async fn request<T>(
        self: &Arc<Self>,
        server: &ObjectServer,
        handle: &ObjectPath<'_>,
        closed: T,
        work: impl Future<Output = T>,
    ) -> fdo::Result<T> {
        let handle = OwnedObjectPath::from(handle.to_owned());
        let (sender, receiver) = async_channel::bounded(1);
        self.open.lock().unwrap().insert(handle.clone(), sender);
        let request = Request {
            desk: self.clone(),
            handle: handle.clone(),
        };
        if !server.at(&handle, request).await? {
            return Err(fdo::Error::InvalidArgs("The handle is in use".into()));
        }
        let end = async {
            let _ = receiver.recv().await;
            closed
        };
        let result = or(work, end).await;
        self.open.lock().unwrap().remove(&handle);
        let _ = server.remove::<Request, _>(&handle).await;
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_installed_portal_is_genuine() {
        assert!(trusted(0, 0o100755));
        assert!(!trusted(1000, 0o100755));
        assert!(!trusted(0, 0o100775));
        let home = tempfile::tempdir().unwrap();
        let own = home.path().join("xdg-desktop-portal");
        std::fs::write(&own, "").unwrap();
        let running = home.path().join("exe");
        std::os::unix::fs::symlink(&own, &running).unwrap();
        assert!(!genuine(&running));
        assert!(!genuine(Path::new("/proc/self/exe")));
    }
}
