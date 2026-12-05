//! Calls while the phone is locked. Answering, declining and ending a call need no
//! unlock, as on any phone; nothing else of the phone becomes reachable.
use std::{
    sync::mpsc::{Receiver, Sender, channel},
    time::{Duration, Instant},
};
use tarot_tel::{
    contacts::Book,
    modem::{CallState, Modem},
};

#[derive(Clone, Debug, PartialEq)]
pub struct Shown {
    pub path: String,
    /// The caller's name, or their number.
    pub who: String,
    pub ringing: bool,
    /// When it began to talk.
    pub since: Option<Instant>,
}

pub enum Wish {
    Answer(String),
    HangUp(String),
}

/// Watch from another thread; `tell` gets each change of the call to show.
pub fn watch(tell: impl Fn(Option<Shown>) + Send + 'static) -> Sender<Wish> {
    let (wishes, wished): (Sender<Wish>, Receiver<Wish>) = channel();
    std::thread::spawn(move || {
        let mut modem = None;
        let mut shown: Option<Shown> = None;
        let mut book: Option<Book> = None;
        loop {
            let wish = match wished.recv_timeout(Duration::from_secs(1)) {
                Ok(wish) => Some(wish),
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => None,
                Err(_) => return,
            };
            let modem = match &modem {
                Some(modem) => modem,
                None => match Modem::connect() {
                    Ok(connected) => modem.insert(connected),
                    Err(_) => continue,
                },
            };
            match wish {
                Some(Wish::Answer(call)) => drop(modem.answer(&call)),
                Some(Wish::HangUp(call)) => drop(modem.hang_up(&call)),
                None => {}
            }
            let calls = modem.calls().unwrap_or_default();
            let mut live: Vec<_> = calls.into_iter().filter(|call| call.state.live()).collect();
            live.sort_by_key(|call| !call.state.ringing());
            let now = live.first().map(|call| {
                let book = book.get_or_insert_with(Book::load);
                let who = if call.number.is_empty() {
                    "Unknown number".into()
                } else {
                    book.say(&call.number)
                };
                let talking = call.state == CallState::Active;
                let since = shown
                    .as_ref()
                    .filter(|old| old.path == call.path)
                    .and_then(|old| old.since)
                    .or(talking.then(Instant::now));
                Shown {
                    path: call.path.clone(),
                    who,
                    ringing: call.state.ringing(),
                    since,
                }
            });
            if now.is_none() {
                book = None;
            }
            if now != shown {
                shown = now.clone();
                tell(now);
            }
        }
    });
    wishes
}
