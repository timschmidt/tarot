use super::*;
use std::sync::mpsc::{Receiver, Sender, channel};

/// Takes the samples as fast as a real sound card does, only quicker.
struct Ear {
    samples: Arc<Mutex<Vec<u8>>>,
}

impl Sink for Ear {
    fn write(&mut self, samples: &[u8]) -> anyhow::Result<()> {
        self.samples.lock().unwrap().extend_from_slice(samples);
        std::thread::sleep(Duration::from_millis(1));
        Ok(())
    }
    fn delay(&self) -> Duration {
        Duration::ZERO
    }
    fn drain(&mut self) {}
    fn discard(&mut self) {}
}

struct Room {
    folder: tempfile::TempDir,
    player: Player,
    heard: Arc<Mutex<Vec<u8>>>,
    progress: Receiver<(String, f64, bool)>,
}

impl Room {
    fn new() -> Option<Self> {
        if !std::process::Command::new("ffmpeg")
            .arg("-version")
            .output()
            .is_ok_and(|out| out.status.success())
        {
            eprintln!("skipped: there is no ffmpeg");
            return None;
        }
        let heard = Arc::new(Mutex::new(Vec::new()));
        let samples = heard.clone();
        let open: OpenSink = Box::new(move || {
            Ok(Box::new(Ear {
                samples: samples.clone(),
            }))
        });
        let (sender, progress): (Sender<_>, _) = channel();
        let sender = Mutex::new(sender);
        let player = Player::with_sink(open, move |progress| {
            let seen = (
                progress.track.key.clone(),
                progress.seconds,
                progress.finished,
            );
            let _ = sender.lock().unwrap().send(seen);
        });
        Some(Self {
            folder: tempfile::tempdir().unwrap(),
            player,
            heard,
            progress,
        })
    }

    /// A file that plays `level` for this long.
    fn track(&self, name: &str, seconds: f64, level: i16) -> Arc<Track> {
        let path = self.folder.path().join(format!("{name}.wav"));
        let frames = (seconds * 8000.0) as u32;
        let mut file = b"RIFF".to_vec();
        file.extend((36 + frames * 2).to_le_bytes());
        file.extend(b"WAVEfmt ");
        file.extend([16, 0, 0, 0, 1, 0, 1, 0]);
        file.extend(8000_u32.to_le_bytes());
        file.extend(16000_u32.to_le_bytes());
        file.extend([2, 0, 16, 0]);
        file.extend(b"data");
        file.extend((frames * 2).to_le_bytes());
        for _ in 0..frames {
            file.extend(level.to_le_bytes());
        }
        std::fs::write(&path, file).unwrap();
        Arc::new(Track {
            key: name.into(),
            location: Location::File(path),
            title: name.into(),
            artist: String::new(),
            album: String::new(),
            picture: None,
            seconds: Some(seconds),
        })
    }

    fn until(&self, what: &str, condition: impl Fn(&Snapshot) -> bool) -> Snapshot {
        let start = Instant::now();
        loop {
            let now = self.player.now();
            if condition(&now) {
                return now;
            }
            assert!(start.elapsed() < Duration::from_secs(20), "{what}: {now:?}");
            std::thread::sleep(Duration::from_millis(2));
        }
    }
}

#[test]
fn a_queue_plays_through_and_reports_each_end() {
    let Some(room) = Room::new() else { return };
    let queue = vec![room.track("one", 1.0, 1000), room.track("two", 0.5, -1000)];
    room.player.play(queue, 0, 0.0);
    let last = room.until("the end", |now| now.index == 1 && !now.playing);
    assert_eq!(last.error, None);
    let ends: Vec<_> = room.progress.try_iter().filter(|seen| seen.2).collect();
    assert_eq!(ends.len(), 2);
    assert!(
        (ends[0].1 - 1.0).abs() < 0.05 && (ends[1].1 - 0.5).abs() < 0.05,
        "{ends:?}"
    );
    let heard = room.heard.lock().unwrap();
    let seconds = heard.len() as f64 / f64::from(RATE) / FRAME as f64;
    assert!((seconds - 1.5).abs() < 0.05, "{seconds}");
    room.player.end();
}

#[test]
fn pausing_keeps_the_place_and_seeking_moves_it() {
    let Some(room) = Room::new() else { return };
    room.player
        .play(vec![room.track("long", 600.0, 500)], 0, 100.0);
    room.until("playing", |now| now.position > 101.0);
    room.player.pause();
    std::thread::sleep(Duration::from_millis(80));
    let paused = room.player.now();
    assert!(!paused.playing && paused.position > 101.0);
    std::thread::sleep(Duration::from_millis(80));
    assert_eq!(room.player.now().position, paused.position);
    let reported = room.progress.try_iter().last().unwrap();
    assert_eq!((reported.0.as_str(), reported.2), ("long", false));
    assert!((reported.1 - paused.position).abs() < 0.001);
    // Moving a paused track does not start it.
    room.player.seek(300.0);
    assert_eq!(room.player.now().position, 300.0);
    room.player.resume();
    let now = room.until("playing again", |now| now.position > 300.5);
    assert!(now.position < 400.0);
    room.player.skip(-1000.0);
    room.until("the start", |now| now.position < 100.0);
    room.player.set_speed(2.0);
    room.until("still playing", |now| now.speed == 2.0 && now.playing);
    room.player.end();
}

#[test]
fn next_previous_and_repeat_stay_in_the_queue() {
    let Some(room) = Room::new() else { return };
    let queue: Vec<_> = ["a", "b", "c"]
        .map(|name| room.track(name, 300.0, 100))
        .into();
    room.player.play(queue.clone(), 1, 0.0);
    room.player.next();
    assert_eq!(room.player.now().index, 2);
    room.player.previous();
    assert_eq!(room.player.now().index, 1);
    room.player.seek(50.0);
    room.player.previous();
    let now = room.player.now();
    assert!(now.index == 1 && now.position < 5.0);
    room.player.set_repeat(Repeat::All);
    room.player.next();
    room.player.next();
    assert!(room.player.now().index == 0 && room.player.now().playing);
    room.player.set_repeat(Repeat::Off);
    for _ in 0..3 {
        room.player.next();
    }
    assert!(!room.player.now().playing);
    // A new order must hold the same track where the player is.
    let index = room.player.now().index;
    room.player.set_queue(queue[..1].to_vec(), 0);
    assert_eq!(
        room.player.now().queue.len(),
        if index == 0 { 1 } else { 3 }
    );
    room.player.end();
}

#[test]
fn what_cannot_be_played_says_so_and_the_player_goes_on() {
    let Some(room) = Room::new() else { return };
    let good = room.track("good", 0.2, 100);
    let mut bad = (*good).clone();
    bad.location = Location::File(room.folder.path().join("missing.mp3"));
    room.player.play(vec![Arc::new(bad.clone())], 0, 0.0);
    let failed = room.until("a reason", |now| now.error.is_some());
    assert!(!failed.playing && failed.error.unwrap().contains("No such file"));
    let junk = room.folder.path().join("junk.mp3");
    std::fs::write(&junk, [7; 300]).unwrap();
    bad.location = Location::File(junk);
    room.player.play(vec![Arc::new(bad)], 0, 0.0);
    room.until("another reason", |now| now.error.is_some());
    room.player.play(vec![good], 0, 0.0);
    let after = room.until("the end", |now| !now.playing);
    assert_eq!(after.error, None);
    room.player.end();
}

#[test]
fn only_files_and_web_addresses_are_opened() {
    let open = |address: &str| decode::input(&Location::Web(address.into())).is_ok();
    assert!(open("https://example.org/a.mp3") && open("http://example.org/a.mp3"));
    assert!(!open("file:///etc/passwd") && !open("concat:/etc/passwd") && !open("-version"));
    assert!(decode::input(&Location::File("a.mp3".into())).is_err());
    let file = decode::input(&Location::File("/a/-i b.mp3".into())).unwrap();
    assert_eq!(file.last().unwrap(), "file:/a/-i b.mp3");
}
