//! Chat accounts through tarot-purple, a program of its own because libpurple is GPL.
//! The service keeps it running, writes down what arrives, and lends it to Messages
//! on the bus as org.tarot.Chat.
use super::desk::Desk;
use crate::{
    kit::Store,
    tel::journal::{Journal, Message},
};
use anyhow::{Context, Result};
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Write},
    os::unix::fs::DirBuilderExt,
    path::PathBuf,
    process::{ChildStdin, Command, Stdio},
    sync::{
        Arc, Mutex,
        mpsc::{Sender, channel},
    },
    time::Duration,
};
use zbus::{blocking::Connection, fdo};

pub const PATH: &str = "/org/tarot/Chat";
const SELDOM: Duration = Duration::from_secs(600);

fn helper() -> PathBuf {
    std::env::var_os("TAROT_PURPLE")
        .map_or_else(|| "/usr/libexec/tarot-purple".into(), PathBuf::from)
}

/// Shown for chat networks, by libpurple's names for them.
pub fn network(protocol: &str) -> String {
    match protocol {
        "prpl-jabber" => "XMPP".into(),
        "prpl-irc" => "IRC".into(),
        "prpl-bonjour" => "Bonjour".into(),
        other => other.strip_prefix("prpl-").unwrap_or(other).to_owned(),
    }
}

#[derive(Default)]
struct Shared {
    input: Option<ChildStdin>,
    protocols: Vec<(String, String)>,
    /// Protocol, user name and state.
    accounts: Vec<(String, String, String)>,
    /// Who waits for the helper to take a message.
    waiting: Option<Sender<Result<(), String>>>,
    trouble: Option<String>,
}

#[derive(Clone)]
pub struct Chat {
    shared: Arc<Mutex<Shared>>,
    sending: Arc<Mutex<()>>,
}

impl Chat {
    /// Run the helper from now on, again whenever it stops.
    pub fn start(bus: &Connection) -> Self {
        let chat = Self {
            shared: Arc::default(),
            sending: Arc::default(),
        };
        let (shared, bus) = (chat.shared.clone(), bus.clone());
        std::thread::spawn(move || {
            let desk = Desk::new(&bus);
            let mut budget = tarot_core::session::RecoveryBudget::default();
            loop {
                let started = std::time::Instant::now();
                let stopped = run_helper(&shared, &desk);
                let mut shared = shared.lock().unwrap();
                shared.input = None;
                shared.accounts.clear();
                shared.trouble = Some(match stopped {
                    Err(error) => format!("{error:#}"),
                    Ok(()) => "Chat stopped; it starts again soon".into(),
                });
                drop(shared);
                // Soon at first; after five failures in a row, or without the helper's
                // package, only now and then.
                let wait = budget.failed(started.elapsed()).unwrap_or(SELDOM);
                std::thread::sleep(if helper().exists() { wait } else { SELDOM });
            }
        });
        chat
    }

    fn ask(&self, question: &Value) -> fdo::Result<()> {
        let mut shared = self.shared.lock().unwrap();
        let trouble = shared.trouble.clone();
        let input = shared.input.as_mut().ok_or_else(|| {
            fdo::Error::Failed(trouble.unwrap_or_else(|| "Chat is starting".into()))
        })?;
        writeln!(input, "{question}")
            .and_then(|()| input.flush())
            .map_err(|error| fdo::Error::Failed(format!("Chat stopped: {error}")))
    }
}

fn run_helper(shared: &Mutex<Shared>, desk: &Desk) -> Result<()> {
    // libpurple keeps the accounts, passwords too, as Pidgin does: only the user may look.
    let folder = Store::data("chat").path("purple");
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(&folder)?;
    let mut child = Command::new(helper())
        .arg(&folder)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .context("Chat accounts need the tarot-purple package")?;
    let output = child.stdout.take().context("no output")?;
    {
        let mut shared = shared.lock().unwrap();
        shared.input = child.stdin.take();
        shared.trouble = None;
        if let Some(input) = &mut shared.input {
            writeln!(input, "{}", json!({"ask": "protocols"}))?;
        }
    }
    let journal = Journal::messages();
    for line in BufReader::new(output).lines() {
        let Ok(event) = serde_json::from_str::<Value>(&line?) else {
            continue;
        };
        let text = |key: &str| event[key].as_str().unwrap_or_default().to_owned();
        let mut shared = shared.lock().unwrap();
        match event["event"].as_str().unwrap_or_default() {
            "protocols" => {
                shared.protocols = event["protocols"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|protocol| {
                        let field =
                            |key: &str| protocol[key].as_str().unwrap_or_default().to_owned();
                        (field("id"), field("name"))
                    })
                    .collect();
            }
            "accounts" => {
                shared.accounts = event["accounts"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|account| {
                        let field =
                            |key: &str| account[key].as_str().unwrap_or_default().to_owned();
                        (field("protocol"), field("user"), field("state"))
                    })
                    .collect();
            }
            "account" => {
                let (protocol, user, state) = (text("protocol"), text("user"), text("state"));
                if let Some(account) = shared
                    .accounts
                    .iter_mut()
                    .find(|account| account.0 == protocol && account.1 == user)
                {
                    account.2 = state.clone();
                }
                if state == "failed" {
                    desk.say(&format!("{user} cannot connect"), &text("detail"));
                }
            }
            "message" => {
                let (protocol, from, words) = (text("protocol"), text("from"), text("text"));
                journal.add(&Message {
                    peer: from.clone(),
                    service: protocol.clone(),
                    account: text("user"),
                    text: words.clone(),
                    at: jiff::Timestamp::now(),
                    outgoing: false,
                    failed: false,
                    id: String::new(),
                    sending: false,
                })?;
                desk.chat(&from, &network(&protocol), &words);
            }
            "sent" => {
                if let Some(waiting) = shared.waiting.take() {
                    let _ = waiting.send(Ok(()));
                }
            }
            "error" => match shared.waiting.take() {
                Some(waiting) => drop(waiting.send(Err(text("text")))),
                None => eprintln!("Chat: {}", text("text")),
            },
            // Such as whether to trust a server's certificate. The helper gave the
            // careful answer; the person should know why the account did not connect.
            "question" => desk.say(&text("text"), &text("detail")),
            _ => {}
        }
    }
    let _ = child.wait();
    Ok(())
}

/// What Messages sees of chat, at /org/tarot/Chat.
pub struct Server(pub Chat);

#[zbus::interface(name = "org.tarot.Chat")]
impl Server {
    /// Kinds of account: libpurple's protocol ids and names.
    fn protocols(&self) -> Vec<(String, String)> {
        self.0.shared.lock().unwrap().protocols.clone()
    }

    /// Protocol, user name, and "connected", "connecting", "disconnected" or "failed".
    fn accounts(&self) -> Vec<(String, String, String)> {
        self.0.shared.lock().unwrap().accounts.clone()
    }

    fn add(&self, protocol: String, user: String, password: String) -> fdo::Result<()> {
        self.0
            .ask(&json!({"ask": "add", "protocol": protocol, "user": user, "password": password}))
    }

    fn remove(&self, protocol: String, user: String) -> fdo::Result<()> {
        self.0
            .ask(&json!({"ask": "remove", "protocol": protocol, "user": user}))
    }

    /// Returns once the account has taken it. Messages writes it down.
    fn send(
        &self,
        service: String,
        account: String,
        peer: String,
        text: String,
    ) -> fdo::Result<()> {
        let _one_at_a_time = self.0.sending.lock().unwrap();
        let (told, heard) = channel();
        self.0.shared.lock().unwrap().waiting = Some(told);
        self.0.ask(
            &json!({"ask": "send", "protocol": service, "user": account, "to": peer, "text": text}),
        )?;
        // The helper answers at once; this waits only if it has hung.
        match heard.recv_timeout(Duration::from_secs(5)) {
            Ok(Ok(())) => Ok(()),
            Ok(Err(error)) => Err(fdo::Error::Failed(error)),
            Err(_) => Err(fdo::Error::Failed("Chat did not answer".into())),
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn networks_have_plain_names() {
        assert_eq!(super::network("prpl-jabber"), "XMPP");
        assert_eq!(super::network("prpl-matrix"), "matrix");
    }
}
