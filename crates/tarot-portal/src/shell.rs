//! The private socket to Tarot.
use async_channel::{Receiver, Sender};
use rustix::net::{RecvFlags, SendFlags, SocketType};
use std::{
    collections::HashMap,
    os::fd::{FromRawFd, OwnedFd},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
};
use tarot_core::portal::{Answer, Look, PACKET, Question, SOCKET, ToPortal, ToShell, Wish};

/// The socket that Tarot left open for this program.
pub fn inherited() -> Option<OwnedFd> {
    let number: i32 = std::env::var(SOCKET).ok()?.parse().ok()?;
    if number <= 2 {
        return None;
    }
    // SAFETY: called once, first thing in main. The number is ours to use only if it is
    // an open socket, which the calls below check before anything is read from it.
    let socket = unsafe { OwnedFd::from_raw_fd(number) };
    let right = rustix::net::sockopt::socket_type(&socket) == Ok(SocketType::SEQPACKET);
    if !right {
        // Not ours to close either.
        std::mem::forget(socket);
        return None;
    }
    // Dialogs and other children do not get it.
    rustix::io::fcntl_setfd(&socket, rustix::io::FdFlags::CLOEXEC).ok()?;
    Some(socket)
}

pub struct Shell {
    socket: OwnedFd,
    next: AtomicU64,
    answers: Mutex<HashMap<u64, Sender<Answer>>>,
    locked: AtomicBool,
    /// Rings when the lock changes. One ring is enough for several changes.
    ring: (Sender<()>, Receiver<()>),
    look: Mutex<Look>,
    look_ring: (Sender<()>, Receiver<()>),
}

/// Takes the question back if nobody waits for its answer any more.
struct Asked<'a> {
    shell: &'a Shell,
    id: u64,
}

impl Drop for Asked<'_> {
    fn drop(&mut self) {
        if self
            .shell
            .answers
            .lock()
            .unwrap()
            .remove(&self.id)
            .is_some()
        {
            self.shell.tell(&ToShell::Withdraw { id: self.id });
        }
    }
}

impl Shell {
    pub fn new(socket: OwnedFd) -> Self {
        Self {
            socket,
            next: AtomicU64::new(1),
            answers: Mutex::default(),
            // Until Tarot says otherwise.
            locked: AtomicBool::new(true),
            ring: async_channel::bounded(1),
            look: Mutex::default(),
            look_ring: async_channel::bounded(1),
        }
    }

    pub fn locked(&self) -> bool {
        self.locked.load(Ordering::Acquire)
    }

    pub async fn lock_changed(&self) {
        let _ = self.ring.1.recv().await;
    }

    pub fn look(&self) -> Look {
        *self.look.lock().unwrap()
    }

    pub async fn look_changed(&self) {
        let _ = self.look_ring.1.recv().await;
    }

    fn tell(&self, message: &ToShell) -> bool {
        let Ok(packet) = serde_json::to_vec(message) else {
            return false;
        };
        packet.len() <= PACKET
            && rustix::net::send(&self.socket, &packet, SendFlags::NOSIGNAL).is_ok()
    }

    pub fn keep_awake(&self, apps: Vec<String>) {
        self.tell(&ToShell::Idle { apps });
    }

    /// The person's answer. Dropping this takes the question off the screen.
    pub async fn ask(&self, app_id: &str, wish: Wish) -> Answer {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let (sender, receiver) = async_channel::bounded(1);
        self.answers.lock().unwrap().insert(id, sender);
        let _asked = Asked { shell: self, id };
        let question = Question {
            id,
            app_id: app_id.to_owned(),
            wish,
        };
        if !self.tell(&ToShell::Ask(question.cleaned())) {
            return Answer::Refused("Tarot does not answer".into());
        }
        receiver
            .recv()
            .await
            .unwrap_or_else(|_| Answer::Refused("Tarot does not answer".into()))
    }

    /// Hear Tarot until it closes the socket.
    pub fn listen(self: &Arc<Self>) -> anyhow::Result<()> {
        let mut packet = vec![0; PACKET];
        loop {
            let length = match rustix::net::recv(&self.socket, &mut packet, RecvFlags::empty()) {
                Ok((0, _)) => return Ok(()),
                Ok((length, _)) => length,
                Err(rustix::io::Errno::INTR) => continue,
                Err(error) => return Err(error.into()),
            };
            match serde_json::from_slice(&packet[..length])? {
                ToPortal::Locked(locked) => {
                    self.locked.store(locked, Ordering::Release);
                    let _ = self.ring.0.try_send(());
                }
                ToPortal::Look(look) => {
                    *self.look.lock().unwrap() = look;
                    let _ = self.look_ring.0.try_send(());
                }
                ToPortal::Answer { id, answer } => {
                    if let Some(waiting) = self.answers.lock().unwrap().remove(&id) {
                        let _ = waiting.try_send(answer);
                    }
                }
            }
        }
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use futures_lite::future::{block_on, or, poll_once};
    use rustix::net::{AddressFamily, SocketFlags, socketpair};

    /// This end for the program, and Tarot's end.
    pub fn pair() -> (Arc<Shell>, OwnedFd) {
        let kind = SocketType::SEQPACKET;
        let (ours, theirs) =
            socketpair(AddressFamily::UNIX, kind, SocketFlags::CLOEXEC, None).unwrap();
        (Arc::new(Shell::new(ours)), theirs)
    }

    pub fn heard(tarot: &OwnedFd) -> ToShell {
        let mut packet = vec![0; PACKET];
        let (length, _) = rustix::net::recv(tarot, &mut packet, RecvFlags::DONTWAIT).unwrap();
        serde_json::from_slice(&packet[..length]).unwrap()
    }

    pub fn say(tarot: &OwnedFd, message: &ToPortal) {
        let packet = serde_json::to_vec(message).unwrap();
        rustix::net::send(tarot, &packet, SendFlags::empty()).unwrap();
    }

    #[test]
    fn an_answer_finds_its_question() {
        let (shell, tarot) = pair();
        let listener = shell.clone();
        let thread = std::thread::spawn(move || listener.listen());
        let answer = block_on(async {
            let mut first = Box::pin(shell.ask("org.example.One", Wish::Screenshot));
            let mut second = Box::pin(shell.ask("org.example.Two", Wish::Screenshot));
            assert!(poll_once(&mut first).await.is_none());
            assert!(poll_once(&mut second).await.is_none());
            for name in ["org.example.One", "org.example.Two"] {
                let ToShell::Ask(question) = heard(&tarot) else {
                    panic!("no question")
                };
                assert_eq!(question.app_id, name);
                if name.ends_with("Two") {
                    let answer = Answer::Picture("file:///a.png".into());
                    say(
                        &tarot,
                        &ToPortal::Answer {
                            id: question.id,
                            answer,
                        },
                    );
                }
            }
            or(async { (1, first.await) }, async { (2, second.await) }).await
        });
        assert_eq!(answer, (2, Answer::Picture("file:///a.png".into())));
        // The first question was given up, so it leaves the screen.
        assert!(matches!(heard(&tarot), ToShell::Withdraw { id: 1 }));
        drop(tarot);
        thread.join().unwrap().unwrap();
    }

    #[test]
    fn it_is_locked_until_tarot_says_otherwise() {
        let (shell, tarot) = pair();
        assert!(shell.locked());
        say(&tarot, &ToPortal::Locked(false));
        drop(tarot);
        shell.listen().unwrap();
        assert!(!shell.locked());
    }
}
