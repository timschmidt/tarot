//! A thread that talks to the modem for a window, so that slow answers never
//! hold up drawing. It looks when the modem says that something changed, and twice a
//! second during a call.
use super::{
    audio::CallAudio,
    modem::{Call, Modem, News, Status, in_words},
};
use crate::kit::{Tasks, work::Reporter};
use eframe::egui;
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, Sender, channel},
    },
    time::Duration,
};

pub enum Wish {
    /// Nothing but a fresh look.
    Look,
    Pin(String),
    Puk(String, String),
    Dial(String),
    Answer(String),
    HangUp(String),
    Tones(String, String),
    Speaker(bool),
    Mute(bool),
    Text(String, String),
}

#[derive(Clone, Debug, Default)]
pub struct Line {
    pub status: Status,
    pub calls: Vec<Call>,
    /// Whether speaker and mute can be switched, and how they are.
    pub audio: Option<(bool, bool)>,
}

pub enum Heard {
    Now(Line),
    Done(Result<(), String>),
    Sent(Result<(), String>),
    /// Whether the SIM card took a code.
    Unlocked(Result<(), String>),
}

pub struct Connection {
    pub tasks: Tasks<Heard>,
    wishes: Sender<Wish>,
}

impl Connection {
    pub fn open(ctx: &egui::Context) -> Self {
        let tasks = Tasks::new(ctx);
        let (wishes, wished) = channel();
        let reporter = tasks.reporter();
        let tell = wishes.clone();
        std::thread::spawn(move || run(&reporter, &wished, &tell));
        Self { tasks, wishes }
    }

    pub fn ask(&self, wish: Wish) {
        let _ = self.wishes.send(wish);
    }
}

/// The modem, and a mark that is set when its bus is gone.
fn connect(tell: &Sender<Wish>) -> anyhow::Result<(Modem, Arc<AtomicBool>)> {
    let modem = Modem::connect()?;
    let gone = Arc::new(AtomicBool::new(false));
    let (tell, lost) = (tell.clone(), gone.clone());
    modem.listen(move |news| {
        if news == News::Closed {
            lost.store(true, Ordering::Relaxed);
        }
        tell.send(Wish::Look).is_ok()
    })?;
    Ok((modem, gone))
}

fn run(reporter: &Reporter<Heard>, wishes: &Receiver<Wish>, tell: &Sender<Wish>) {
    let mut modem: Option<(Modem, Arc<AtomicBool>)> = None;
    let mut audio = None;
    // Look at once, for the window's first picture.
    let mut wait = Duration::ZERO;
    loop {
        if matches!(&modem, Some((_, gone)) if gone.load(Ordering::Relaxed)) {
            modem = None;
            audio = None;
        }
        let wish = match wishes.recv_timeout(wait) {
            Ok(wish) => Some(wish),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => None,
            Err(_) => return,
        };
        let modem = match &modem {
            Some((modem, _)) => modem,
            None => match connect(tell) {
                Ok(connected) => &modem.insert(connected).0,
                Err(error) => {
                    let status = Status {
                        trouble: Some(format!("{error:#}")),
                        ..Status::default()
                    };
                    reporter.send(Heard::Now(Line {
                        status,
                        ..Line::default()
                    }));
                    wait = Duration::from_secs(2);
                    continue;
                }
            },
        };
        let status = modem.status();
        let calls = if status.voice {
            modem.calls().unwrap_or_default()
        } else {
            Vec::new()
        };
        let live = calls.iter().any(|call| call.state.live());
        if live && audio.is_none() {
            audio = CallAudio::find();
        }
        // Sound's state has no signal that every call service sends.
        wait = Duration::from_millis(if live { 500 } else { 30_000 });
        if let Some(wish) = wish.filter(|wish| !matches!(wish, Wish::Look)) {
            let failed = |error: anyhow::Error| in_words(&error);
            let done = match wish {
                Wish::Look => Ok(()),
                Wish::Pin(pin) => {
                    reporter.send(Heard::Unlocked(modem.send_pin(&pin).map_err(failed)));
                    wait = Duration::ZERO;
                    continue;
                }
                Wish::Puk(puk, pin) => {
                    reporter.send(Heard::Unlocked(modem.send_puk(&puk, &pin).map_err(failed)));
                    wait = Duration::ZERO;
                    continue;
                }
                Wish::Dial(number) => modem.dial(&number).map(drop).map_err(failed),
                Wish::Answer(call) => modem.answer(&call).map_err(failed),
                Wish::HangUp(call) => modem.hang_up(&call).map_err(failed),
                Wish::Tones(call, digits) => modem.tones(&call, &digits).map_err(failed),
                Wish::Speaker(on) => audio
                    .as_ref()
                    .map_or(Err("The speaker cannot be switched".into()), |audio| {
                        audio.set_speaker(on).map_err(failed)
                    }),
                Wish::Mute(on) => audio
                    .as_ref()
                    .map_or(Err("The microphone cannot be switched".into()), |audio| {
                        audio.set_muted(on).map_err(failed)
                    }),
                Wish::Text(number, text) => {
                    reporter.send(Heard::Sent(modem.send_sms(&number, &text).map_err(failed)));
                    continue;
                }
            };
            reporter.send(Heard::Done(done));
            wait = Duration::from_millis(500);
        }
        let audio_state = audio
            .as_ref()
            .filter(|_| live)
            .map(|audio| (audio.speaker(), audio.muted()));
        let line = Line {
            status,
            calls: modem.calls().unwrap_or(calls),
            audio: audio_state,
        };
        if !reporter.send(Heard::Now(line)) {
            return;
        }
    }
}
