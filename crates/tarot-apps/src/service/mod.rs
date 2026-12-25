//! The phone service: runs from login to logout, without a window. It rings for
//! calls, keeps the call list and the messages, and tells the person about them.
use crate::tel::{
    journal::{CallEntry, Journal, Message},
    modem::{Call, CallState, Modem, News},
};
use anyhow::Result;
use std::{
    collections::{HashMap, HashSet},
    process::Command,
    sync::mpsc::{Receiver, channel},
    time::{Duration, Instant},
};
use zbus::blocking::{Connection, Proxy};

mod alarms;
mod chat;
mod desk;
pub use chat::network;
use desk::Desk;

/// What happened to a call while it lasted.
struct Seen {
    call: Call,
    started: jiff::Timestamp,
    answered: Option<Instant>,
    ringing: Option<u32>,
    notice: Option<u32>,
}

pub fn run() -> Result<()> {
    let session = Connection::session()?;
    // One service per login.
    if session.request_name("org.tarot.PhoneService").is_err() {
        eprintln!("The phone service is running already");
        return Ok(());
    }
    session
        .object_server()
        .at(chat::PATH, chat::Server(chat::Chat::start(&session)))?;
    outlive_not(&session);
    alarms::start(&session);
    let desk = Desk::new(&session);
    let (tell, events) = channel();
    let touched = tell.clone();
    desk.actions(move |id, action| touched.send(Event::Action(id, action)).is_ok())?;
    let mut taken = Taken::default();
    loop {
        // One connection serves for as long as the bus does, with a modem or without.
        let heard = tell.clone();
        let connected = Modem::connect().and_then(|modem| {
            modem.listen(move |news| heard.send(Event::Modem(news)).is_ok())?;
            Ok(modem)
        });
        match connected {
            Ok(modem) => watch(&modem, &desk, &events, &mut taken),
            Err(error) => eprintln!("Phone service: no bus: {error:#}"),
        }
        std::thread::sleep(Duration::from_secs(5));
        // The old connection may have said twice that it is gone.
        while events.try_recv().is_ok() {}
    }
}

/// End with the session. elogind may leave a session's programs, even its bus, running
/// after logout; then this service would ring for nobody. Its login session tells.
fn outlive_not(session: &Connection) {
    let session = session.clone();
    let id = std::env::var("XDG_SESSION_ID").ok();
    std::thread::spawn(move || {
        let system = Connection::system().ok();
        loop {
            std::thread::sleep(Duration::from_secs(15));
            let bus_gone = Proxy::new(
                &session,
                "org.freedesktop.DBus",
                "/org/freedesktop/DBus",
                "org.freedesktop.DBus.Peer",
            )
            .and_then(|bus| bus.call::<_, _, ()>("Ping", &()))
            .is_err();
            let login_gone = match (&system, &id) {
                (Some(system), Some(id)) => Proxy::new(
                    system,
                    "org.freedesktop.login1",
                    "/org/freedesktop/login1",
                    "org.freedesktop.login1.Manager",
                )
                .and_then(|manager| {
                    manager.call::<_, _, zbus::zvariant::OwnedObjectPath>(
                        "GetSession",
                        &(id.as_str(),),
                    )
                })
                .is_err_and(|error| matches!(error, zbus::Error::MethodError(..))),
                _ => false,
            };
            if bus_gone || login_gone {
                eprintln!("Phone service: the session has ended");
                std::process::exit(0);
            }
        }
    });
}

/// What the service waits for.
enum Event {
    Modem(News),
    /// A touched button of a notification.
    Action(u32, String),
}

/// How long to wait for a signal before looking anyway. Signals say that something
/// changed; the slow look finds what a lost one would hide. During a call its end must
/// not be missed.
fn patience(calls: usize) -> Duration {
    Duration::from_secs(if calls > 0 { 2 } else { 120 })
}

/// Follow the modem until the bus is gone.
fn watch(modem: &Modem, desk: &Desk, events: &Receiver<Event>, taken: &mut Taken) {
    let calls = Journal::calls();
    let messages = Journal::messages();
    let mut seen: HashMap<String, Seen> = HashMap::new();
    let mut trouble = String::new();
    loop {
        let looked = look(modem, desk, &calls, &messages, taken, &mut seen);
        let now = looked
            .err()
            .map_or(String::new(), |error| format!("{error:#}"));
        if !now.is_empty() {
            // The modem is away, and its calls with it. Nothing else would end the
            // ringing.
            end_all(&mut seen, desk, &calls);
        }
        if now != trouble {
            eprintln!(
                "Phone service: {}",
                if now.is_empty() {
                    "the modem is back"
                } else {
                    &now
                }
            );
            trouble = now;
        }
        let mut next = events.recv_timeout(patience(seen.len())).ok();
        while let Some(event) = next {
            match event {
                Event::Action(id, action) => act(modem, desk, &seen, id, &action),
                Event::Modem(News::Changed) => {}
                Event::Modem(News::Closed) => {
                    end_all(&mut seen, desk, &calls);
                    return;
                }
            }
            // What came together is looked at together.
            next = events.try_recv().ok();
        }
    }
}

fn end_all(seen: &mut HashMap<String, Seen>, desk: &Desk, journal: &Journal) {
    for (_, entry) in seen.drain() {
        if let Err(error) = close(entry, desk, journal) {
            eprintln!("Phone service: a call is not in the list: {error:#}");
        }
    }
}

fn look(
    modem: &Modem,
    desk: &Desk,
    calls: &Journal,
    messages: &Journal,
    taken: &mut Taken,
    seen: &mut HashMap<String, Seen>,
) -> Result<()> {
    let status = modem.status();
    if !status.present {
        anyhow::bail!("{}", status.trouble.unwrap_or_default());
    }
    if status.voice {
        follow_calls(modem, desk, calls, seen)?;
    }
    if status.messaging {
        taken.take(modem, desk, messages)?;
    }
    Ok(())
}

fn follow_calls(
    modem: &Modem,
    desk: &Desk,
    journal: &Journal,
    seen: &mut HashMap<String, Seen>,
) -> Result<()> {
    let now: HashMap<String, Call> = modem
        .calls()?
        .into_iter()
        .map(|call| (call.path.clone(), call))
        .collect();
    for call in now.values() {
        let entry = seen.entry(call.path.clone()).or_insert_with(|| Seen {
            call: call.clone(),
            started: jiff::Timestamp::now(),
            answered: None,
            ringing: None,
            notice: None,
        });
        entry.call.state = call.state;
        if call.state == CallState::Active && entry.answered.is_none() {
            entry.answered = Some(Instant::now());
        }
        let should_ring = call.incoming && call.state.ringing();
        if should_ring && entry.ringing.is_none() {
            desk.pause_players();
            entry.ringing = desk.ring();
            entry.notice = desk.incoming(&call.number);
            open_phone();
        }
        if !should_ring {
            if let Some(ring) = entry.ringing.take() {
                desk.stop_ringing(ring);
            }
            if let Some(notice) = entry.notice.take() {
                desk.withdraw(notice);
            }
        }
        if !call.incoming && call.state == CallState::Dialing && entry.notice.is_none() {
            desk.pause_players();
            entry.notice = Some(0);
        }
    }
    // Calls that are over, or gone.
    let over: Vec<String> = seen
        .iter()
        .filter(|(path, entry)| !now.contains_key(*path) || !entry.call.state.live())
        .map(|(path, _)| path.clone())
        .collect();
    for path in over {
        let entry = seen.remove(&path).expect("listed");
        if now.contains_key(&path) {
            let _ = modem.forget(&path);
        }
        close(entry, desk, journal)?;
    }
    Ok(())
}

/// A call is over: fall silent, and write it down.
fn close(entry: Seen, desk: &Desk, journal: &Journal) -> Result<()> {
    if let Some(ring) = entry.ringing {
        desk.stop_ringing(ring);
    }
    if let Some(notice) = entry.notice.filter(|notice| *notice > 0) {
        desk.withdraw(notice);
    }
    let missed = entry.call.incoming && entry.answered.is_none();
    if missed {
        desk.missed(&entry.call.number);
    }
    journal.add(&CallEntry {
        number: entry.call.number,
        incoming: entry.call.incoming,
        missed,
        at: entry.started,
        seconds: entry.answered.map_or(0, |at| at.elapsed().as_secs()),
    })
}

/// Texts that are kept already but still on the SIM, because it would not let go of
/// them. They must not come in again at each look.
#[derive(Default)]
struct Taken(HashSet<(String, String, String)>);

impl Taken {
    fn take(&mut self, modem: &Modem, desk: &Desk, journal: &Journal) -> Result<()> {
        let mut still = HashSet::new();
        for path in modem.messages()? {
            let Ok(sms) = modem.sms(&path) else { continue };
            if sms.state != crate::tel::modem::SMS_RECEIVED {
                // A long text whose parts are still coming, or one of ours.
                continue;
            }
            if sms.report {
                let _ = modem.delete_sms(&path);
                continue;
            }
            if !sms.received {
                continue;
            }
            // The number, time and text name it; its path changes with the service.
            let name = (sms.number, sms.timestamp, sms.text);
            let new = !self.0.contains(&name) && !kept(journal, &name);
            if new {
                journal.add(&Message {
                    peer: name.0.clone(),
                    service: "sms".into(),
                    account: String::new(),
                    text: name.2.clone(),
                    at: name.1.parse().unwrap_or_else(|_| jiff::Timestamp::now()),
                    outgoing: false,
                    failed: false,
                    id: String::new(),
                    sending: false,
                })?;
            }
            // It is kept now; the SIM's room is small.
            if let Err(error) = modem.delete_sms(&path) {
                if new {
                    eprintln!("Phone service: a text stays on the SIM: {error:#}");
                }
                still.insert(name.clone());
            }
            if new {
                desk.message(&name.0, &name.2);
            }
        }
        self.0 = still;
        Ok(())
    }
}

/// Whether the text was written down before the service last ended. Without the
/// network's time there is no telling it from the same words sent again.
fn kept(journal: &Journal, (number, time, text): &(String, String, String)) -> bool {
    let Ok(at) = time.parse::<jiff::Timestamp>() else {
        return false;
    };
    journal.read::<Message>().iter().any(|message| {
        message.service == "sms"
            && !message.outgoing
            && message.at == at
            && message.peer == *number
            && message.text == *text
    })
}

fn act(modem: &Modem, desk: &Desk, seen: &HashMap<String, Seen>, id: u32, action: &str) {
    let Some(entry) = seen.values().find(|entry| entry.notice == Some(id)) else {
        if action == "default" {
            open_phone();
        }
        return;
    };
    let result = match action {
        "answer" => modem.answer(&entry.call.path).map(|()| open_phone()),
        "decline" => modem.hang_up(&entry.call.path),
        _ => {
            open_phone();
            Ok(())
        }
    };
    if let Err(error) = result {
        desk.say("The call could not be taken", &format!("{error:#}"));
    }
}

/// Show the Phone app. Its window finds the live call by itself.
fn open_phone() {
    let running = Connection::session()
        .ok()
        .and_then(|bus| {
            let dbus = Proxy::new(
                &bus,
                "org.freedesktop.DBus",
                "/org/freedesktop/DBus",
                "org.freedesktop.DBus",
            )
            .ok()?;
            dbus.call::<_, _, bool>("NameHasOwner", &("org.tarot.Phone",))
                .ok()
        })
        .unwrap_or(false);
    if !running {
        let _ = Command::new("tarot-phone").spawn().map(|mut child| {
            std::thread::spawn(move || child.wait());
        });
    }
}
