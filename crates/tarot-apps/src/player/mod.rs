//! Plays a queue of files or streams. It runs on its own threads: a window is not
//! drawn while its card is hidden or the screen is off, and the next track must
//! start all the same.
mod decode;
mod mpris;
pub mod output;
pub mod view;

pub use mpris::{announce, escaped};

use decode::Decoder;
use output::{OpenSink, Sink};
use std::{
    path::PathBuf,
    sync::{
        Arc, Condvar, Mutex, MutexGuard,
        atomic::{AtomicU64, Ordering::SeqCst},
    },
    time::{Duration, Instant},
};

/// What every decoder is asked for and every sink takes.
pub const RATE: u32 = 48_000;
const FRAME: usize = 4;
/// 20 ms, the most that a command waits for.
const CHUNK: usize = RATE as usize / 50 * FRAME;
const REPORT: Duration = Duration::from_secs(10);

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Location {
    File(PathBuf),
    Web(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Track {
    /// What the app knows it by.
    pub key: String,
    pub location: Location,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub picture: Option<PathBuf>,
    pub seconds: Option<f64>,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Repeat {
    #[default]
    Off,
    All,
    One,
}

/// How far a track has come, for an app that remembers.
pub struct Progress<'a> {
    pub track: &'a Track,
    pub seconds: f64,
    pub finished: bool,
}

type OnProgress = Box<dyn Fn(Progress) + Send + Sync>;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Snapshot {
    pub queue: Vec<Arc<Track>>,
    pub index: usize,
    pub playing: bool,
    pub position: f64,
    pub speed: f32,
    pub repeat: Repeat,
    pub error: Option<String>,
}

impl Snapshot {
    pub fn track(&self) -> Option<&Arc<Track>> {
        self.queue.get(self.index)
    }
}

struct State {
    now: Snapshot,
    /// Counts commands that interrupt what is playing.
    epoch: u64,
    /// The last of them that chose the position itself.
    placed: u64,
    ended: bool,
}

struct Shared {
    state: Mutex<State>,
    changed: Condvar,
    epoch: AtomicU64,
    /// Told to stop when a command comes while it waits for the network.
    decoder: Mutex<Option<decode::Stop>>,
    on_progress: OnProgress,
    open: OpenSink,
}

#[derive(Clone)]
pub struct Player {
    shared: Arc<Shared>,
}

enum Outcome {
    Interrupted,
    Finished,
    Failed(String),
}

impl Player {
    pub fn new(app: &'static str, on_progress: impl Fn(Progress) + Send + Sync + 'static) -> Self {
        Self::with_sink(Box::new(move || output::Pulse::open(app)), on_progress)
    }

    fn with_sink(open: OpenSink, on_progress: impl Fn(Progress) + Send + Sync + 'static) -> Self {
        let shared = Arc::new(Shared {
            state: Mutex::new(State {
                now: Snapshot {
                    speed: 1.0,
                    ..Snapshot::default()
                },
                epoch: 0,
                placed: 0,
                ended: false,
            }),
            changed: Condvar::new(),
            epoch: AtomicU64::new(0),
            decoder: Mutex::new(None),
            on_progress: Box::new(on_progress),
            open,
        });
        let player = Self {
            shared: shared.clone(),
        };
        std::thread::Builder::new()
            .name("player".into())
            .spawn(move || shared.run())
            .expect("a thread");
        player
    }

    pub fn now(&self) -> Snapshot {
        self.shared.lock().now.clone()
    }

    /// Wait until something other than the position changed, and say what is now.
    fn wait_for_change(&self, seen: &Snapshot) -> Option<Snapshot> {
        let mut state = self.shared.lock();
        loop {
            if state.ended {
                return None;
            }
            let now = &state.now;
            let moved = (now.position - seen.position).abs() > 3.0 && now.playing == seen.playing;
            if now.playing != seen.playing
                || now.index != seen.index
                || now.queue != seen.queue
                || now.speed != seen.speed
                || now.repeat != seen.repeat
                || moved
            {
                return Some(now.clone());
            }
            state = self.shared.changed.wait(state).unwrap();
        }
    }

    /// Replace the queue and play from this track, at this second.
    pub fn play(&self, queue: Vec<Arc<Track>>, index: usize, position: f64) {
        self.command(|state| {
            state.now.playing = index < queue.len();
            state.now.queue = queue;
            state.now.index = index;
            state.place(position);
        });
    }

    pub fn resume(&self) {
        self.command(|state| state.now.playing = state.now.track().is_some());
    }

    pub fn pause(&self) {
        self.command(|state| state.now.playing = false);
    }

    pub fn toggle(&self) {
        if self.now().playing {
            self.pause();
        } else {
            self.resume();
        }
    }

    pub fn next(&self) {
        self.command(|state| state.step(1));
    }

    /// Back to the start of the track, or to the track before it.
    pub fn previous(&self) {
        self.command(|state| {
            if state.now.position > 4.0 || state.now.index == 0 {
                state.place(0.0);
            } else {
                state.step(-1);
            }
        });
    }

    pub fn seek(&self, seconds: f64) {
        self.command(|state| {
            let end = state.now.track().and_then(|track| track.seconds);
            let last = end.map_or(f64::INFINITY, |end| (end - 1.0).max(0.0));
            state.place(seconds.clamp(0.0, last));
        });
    }

    pub fn skip(&self, seconds: f64) {
        self.seek(self.now().position + seconds);
    }

    pub fn set_speed(&self, speed: f32) {
        self.command(|state| state.now.speed = speed.clamp(0.5, 3.0));
    }

    pub fn set_repeat(&self, repeat: Repeat) {
        self.shared.lock().now.repeat = repeat;
        self.shared.changed.notify_all();
    }

    /// Change what comes after the current track, without interrupting it.
    pub fn set_queue(&self, queue: Vec<Arc<Track>>, index: usize) {
        let mut state = self.shared.lock();
        if queue.get(index).map(|track| &track.key) == state.now.track().map(|track| &track.key) {
            state.now.queue = queue;
            state.now.index = index;
            self.shared.changed.notify_all();
        }
    }

    pub fn stop(&self) {
        self.command(|state| {
            state.now.playing = false;
            state.now.queue.clear();
            state.now.index = 0;
            state.place(0.0);
        });
    }

    /// End the threads, with the position reported. Only when the app closes.
    pub fn end(&self) {
        self.command(|state| {
            state.now.playing = false;
            state.ended = true;
        });
        // The report comes from the player's thread; let it finish.
        std::thread::sleep(Duration::from_millis(60));
    }

    fn command(&self, change: impl FnOnce(&mut State)) {
        let mut state = self.shared.lock();
        state.epoch += 1;
        state.now.error = None;
        change(&mut state);
        self.shared.epoch.store(state.epoch, SeqCst);
        drop(state);
        if let Some(decoder) = self.shared.decoder.lock().unwrap().as_mut() {
            decoder.stop();
        }
        self.shared.changed.notify_all();
    }
}

impl State {
    fn place(&mut self, position: f64) {
        self.now.position = position.max(0.0);
        self.placed = self.epoch;
    }

    fn step(&mut self, by: isize) {
        let count = self.now.queue.len() as isize;
        let next = self.now.index as isize + by;
        if (0..count).contains(&next) {
            self.now.index = next as usize;
        } else if self.now.repeat == Repeat::All && count > 0 {
            self.now.index = next.rem_euclid(count) as usize;
        } else {
            self.now.playing = false;
        }
        self.place(0.0);
    }
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap()
    }

    fn run(&self) {
        loop {
            let mut state = self.lock();
            let (track, epoch) = loop {
                if state.ended {
                    return;
                }
                match state.now.track() {
                    Some(track) if state.now.playing => break (track.clone(), state.epoch),
                    _ => state = self.changed.wait(state).unwrap(),
                }
            };
            let (start, speed) = (state.now.position, state.now.speed);
            drop(state);
            let outcome = self.play_one(&track, start, speed, epoch);
            let mut state = self.lock();
            if state.epoch != epoch {
                continue;
            }
            match outcome {
                Outcome::Interrupted => {}
                Outcome::Finished => {
                    let position = state.now.position;
                    if state.now.repeat == Repeat::One {
                        state.place(0.0);
                    } else {
                        state.step(1);
                    }
                    self.changed.notify_all();
                    drop(state);
                    self.report(&track, position, true);
                }
                Outcome::Failed(error) => {
                    state.now.playing = false;
                    state.now.error = Some(error);
                    self.changed.notify_all();
                }
            }
        }
    }

    fn report(&self, track: &Track, seconds: f64, finished: bool) {
        (self.on_progress)(Progress {
            track,
            seconds,
            finished,
        });
    }

    fn play_one(&self, track: &Track, start: f64, speed: f32, epoch: u64) -> Outcome {
        let mut decoder = match Decoder::start(&track.location, start, speed) {
            Ok(decoder) => decoder,
            Err(error) => return Outcome::Failed(error.to_string()),
        };
        *self.decoder.lock().unwrap() = Some(decoder.stopper());
        let current = || self.epoch.load(SeqCst) == epoch;
        if !current() {
            // The command came before there was a decoder to stop.
            return Outcome::Interrupted;
        }
        let mut sink: Option<Box<dyn Sink>> = None;
        let mut chunk = vec![0; CHUNK];
        let mut written = 0_u64;
        let mut reported = Instant::now();
        let outcome = loop {
            let length = match decoder.read(&mut chunk) {
                Ok(0) => {
                    break decoder
                        .finish()
                        .map_or_else(Outcome::Failed, |()| Outcome::Finished);
                }
                Ok(length) => length,
                Err(error) => break Outcome::Failed(error.to_string()),
            };
            if !current() {
                break Outcome::Interrupted;
            }
            let sink = match &mut sink {
                Some(sink) => sink,
                // Only now is there something to hear.
                none => match (self.open)() {
                    Ok(opened) => none.insert(opened),
                    Err(error) => break Outcome::Failed(error.to_string()),
                },
            };
            if let Err(error) = sink.write(&chunk[..length]) {
                break Outcome::Failed(error.to_string());
            }
            written += (length / FRAME) as u64;
            let heard = heard(start, written, sink.delay(), speed);
            let mut state = self.lock();
            if state.epoch == epoch {
                state.now.position = heard;
            }
            drop(state);
            if reported.elapsed() > REPORT {
                reported = Instant::now();
                self.report(track, heard, false);
            }
        };
        // A command may have stopped the decoder, which looks like its end.
        let outcome = if current() {
            outcome
        } else {
            Outcome::Interrupted
        };
        if let Some(mut sink) = sink {
            let delay = sink.delay();
            if let Outcome::Interrupted = outcome {
                let stopped = heard(start, written, delay, speed);
                sink.discard();
                let mut state = self.lock();
                if state.placed <= epoch {
                    state.now.position = stopped;
                }
                drop(state);
                self.report(track, stopped, false);
            } else {
                sink.drain();
            }
        }
        *self.decoder.lock().unwrap() = None;
        outcome
    }
}

/// The position in the track that is audible now.
fn heard(start: f64, frames: u64, delay: Duration, speed: f32) -> f64 {
    let played = frames as f64 / f64::from(RATE) - delay.as_secs_f64();
    start + played.max(0.0) * f64::from(speed)
}

#[cfg(test)]
mod tests;
