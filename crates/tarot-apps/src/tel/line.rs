//! A thread that talks to the modem for a window, so that slow answers never
//! hold up drawing. It looks at the calls twice a second while a window is open.
use super::{
    audio::CallAudio,
    modem::{Call, Modem, Status},
};
use crate::kit::{Tasks, work::Reporter};
use eframe::egui;
use std::{
    sync::mpsc::{Receiver, Sender, channel},
    time::Duration,
};

pub enum Wish {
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
        std::thread::spawn(move || run(&reporter, &wished));
        Self { tasks, wishes }
    }

    pub fn ask(&self, wish: Wish) {
        let _ = self.wishes.send(wish);
    }
}

fn run(reporter: &Reporter<Heard>, wishes: &Receiver<Wish>) {
    let mut modem = None;
    let mut audio = None;
    loop {
        let wish = match wishes.recv_timeout(Duration::from_millis(500)) {
            Ok(wish) => Some(wish),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => None,
            Err(_) => return,
        };
        let modem = match &modem {
            Some(modem) => modem,
            None => match Modem::connect() {
                Ok(connected) => modem.insert(connected),
                Err(error) => {
                    let status = Status {
                        trouble: Some(format!("{error:#}")),
                        ..Status::default()
                    };
                    reporter.send(Heard::Now(Line {
                        status,
                        ..Line::default()
                    }));
                    std::thread::sleep(Duration::from_secs(2));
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
        if let Some(wish) = wish {
            let failed = |error: anyhow::Error| format!("{error:#}");
            let done = match wish {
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
