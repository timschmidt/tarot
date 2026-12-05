//! The phone service: runs from login to logout, without a window. It rings for
//! calls, keeps the call list and the messages, and tells the person about them.
use crate::tel::{
    journal::{CallEntry, Journal, Message},
    modem::{Call, CallState, Modem, SERVICE},
};
use anyhow::Result;
use std::{
    collections::HashMap,
    process::Command,
    sync::mpsc::{Receiver, channel},
    time::{Duration, Instant},
};
use zbus::blocking::{Connection, MessageIterator, Proxy};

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
    let actions = desk.actions()?;
    loop {
        match Modem::connect() {
            Ok(modem) => {
                if let Err(error) = watch(&modem, &desk, &actions) {
                    eprintln!("Phone service: {error:#}");
                }
            }
            Err(error) => eprintln!("Phone service: no bus: {error:#}"),
        }
        // The modem's service may come later, or start again.
        std::thread::sleep(Duration::from_secs(5));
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

/// Signals from the modem's service, on a thread of their own.
fn modem_signals(modem: &Modem) -> Result<Receiver<()>> {
    let rule = zbus::MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .sender(SERVICE)?
        .build();
    let messages = MessageIterator::for_match_rule(rule, modem.bus(), Some(64))?;
    let (sender, receiver) = channel();
    std::thread::spawn(move || {
        for message in messages {
            if message.is_err() || sender.send(()).is_err() {
                break;
            }
        }
    });
    Ok(receiver)
}

fn watch(modem: &Modem, desk: &Desk, actions: &Receiver<(u32, String)>) -> Result<()> {
    let signals = modem_signals(modem)?;
    let calls = Journal::calls();
    let messages = Journal::messages();
    let mut seen: HashMap<String, Seen> = HashMap::new();
    let mut last_check = Instant::now() - Duration::from_secs(60);
    loop {
        // Signals say that something changed. A slow look now and then also
        // finds what a lost signal would hide.
        let woken = signals.recv_timeout(Duration::from_millis(500));
        if woken.is_err() && last_check.elapsed() < Duration::from_secs(3) {
            if let Ok((id, action)) = actions.try_recv() {
                act(modem, desk, &seen, id, &action);
            }
            continue;
        }
        while signals.try_recv().is_ok() {}
        last_check = Instant::now();
        let status = modem.status();
        if !status.present {
            anyhow::bail!("{}", status.trouble.unwrap_or_default());
        }
        if status.voice {
            follow_calls(modem, desk, &calls, &mut seen)?;
        }
        if status.messaging {
            take_messages(modem, desk, &messages)?;
        }
        while let Ok((id, action)) = actions.try_recv() {
            act(modem, desk, &seen, id, &action);
        }
    }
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
        if let Some(ring) = entry.ringing {
            desk.stop_ringing(ring);
        }
        if let Some(notice) = entry.notice.filter(|notice| *notice > 0) {
            desk.withdraw(notice);
        }
        let missed = entry.call.incoming && entry.answered.is_none();
        journal.add(&CallEntry {
            number: entry.call.number.clone(),
            incoming: entry.call.incoming,
            missed,
            at: entry.started,
            seconds: entry.answered.map_or(0, |at| at.elapsed().as_secs()),
        })?;
        if missed {
            desk.missed(&entry.call.number);
        }
        if now.contains_key(&path) {
            let _ = modem.forget(&path);
        }
    }
    Ok(())
}

fn take_messages(modem: &Modem, desk: &Desk, journal: &Journal) -> Result<()> {
    for path in modem.messages()? {
        let Ok(sms) = modem.sms(&path) else { continue };
        // Only finished, received texts. Sent ones are written by who sent them.
        if !sms.received || sms.state != crate::tel::modem::SMS_RECEIVED {
            continue;
        }
        let at = sms
            .timestamp
            .parse()
            .unwrap_or_else(|_| jiff::Timestamp::now());
        journal.add(&Message {
            peer: sms.number.clone(),
            service: "sms".into(),
            account: String::new(),
            text: sms.text.clone(),
            at,
            outgoing: false,
            failed: false,
        })?;
        // It is kept now; the SIM's room is small.
        modem.delete_sms(&path)?;
        desk.message(&sms.number, &sms.text);
    }
    Ok(())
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
