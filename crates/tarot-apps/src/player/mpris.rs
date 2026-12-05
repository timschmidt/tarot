//! Shows the player to the desktop (MPRIS): Tarot's media controls, the lock
//! screen, headset buttons, and whatever wants silence for a call.
use super::{Player, Repeat, Snapshot, Track};
use anyhow::Result;
use std::collections::HashMap;
use zbus::{
    blocking::{Connection, connection},
    interface,
    zvariant::{ObjectPath, OwnedObjectPath, OwnedValue, Value},
};

const PATH: &str = "/org/mpris/MediaPlayer2";
const INTERFACE: &str = "org.mpris.MediaPlayer2.Player";

struct Root {
    name: &'static str,
    entry: &'static str,
}

#[interface(name = "org.mpris.MediaPlayer2")]
impl Root {
    fn raise(&self) {}
    fn quit(&self) {}
    #[zbus(property)]
    fn can_quit(&self) -> bool {
        false
    }
    #[zbus(property)]
    fn can_raise(&self) -> bool {
        false
    }
    #[zbus(property)]
    fn has_track_list(&self) -> bool {
        false
    }
    #[zbus(property)]
    fn identity(&self) -> &str {
        self.name
    }
    #[zbus(property)]
    fn desktop_entry(&self) -> &str {
        self.entry
    }
    #[zbus(property)]
    fn supported_uri_schemes(&self) -> Vec<String> {
        Vec::new()
    }
    #[zbus(property)]
    fn supported_mime_types(&self) -> Vec<String> {
        Vec::new()
    }
}

struct Controls {
    player: Player,
}

#[interface(name = "org.mpris.MediaPlayer2.Player")]
impl Controls {
    fn play(&self) {
        self.player.resume();
    }
    fn pause(&self) {
        self.player.pause();
    }
    fn play_pause(&self) {
        self.player.toggle();
    }
    fn stop(&self) {
        self.player.pause();
    }
    fn next(&self) {
        self.player.next();
    }
    fn previous(&self) {
        self.player.previous();
    }
    fn seek(&self, microseconds: i64) {
        self.player.skip(microseconds as f64 / 1e6);
    }
    fn set_position(&self, track: ObjectPath<'_>, microseconds: i64) {
        if track.as_str() == object(self.player.now().index).as_str() {
            self.player.seek(microseconds as f64 / 1e6);
        }
    }
    fn open_uri(&self, _address: &str) -> zbus::fdo::Result<()> {
        Err(zbus::fdo::Error::NotSupported("Open it in the app".into()))
    }

    #[zbus(property)]
    fn playback_status(&self) -> &'static str {
        status(&self.player.now())
    }
    #[zbus(property)]
    fn loop_status(&self) -> &'static str {
        looping(self.player.now().repeat)
    }
    #[zbus(property)]
    fn set_loop_status(&self, value: &str) {
        self.player.set_repeat(match value {
            "Track" => Repeat::One,
            "Playlist" => Repeat::All,
            _ => Repeat::Off,
        });
    }
    #[zbus(property)]
    fn rate(&self) -> f64 {
        self.player.now().speed.into()
    }
    #[zbus(property)]
    fn set_rate(&self, value: f64) {
        // The specification: a rate of zero means to pause.
        if value == 0.0 {
            self.player.pause();
        } else {
            self.player.set_speed(value as f32);
        }
    }
    #[zbus(property)]
    fn minimum_rate(&self) -> f64 {
        0.5
    }
    #[zbus(property)]
    fn maximum_rate(&self) -> f64 {
        3.0
    }
    #[zbus(property)]
    fn metadata(&self) -> HashMap<String, OwnedValue> {
        metadata(&self.player.now())
    }
    #[zbus(property)]
    fn volume(&self) -> f64 {
        1.0
    }
    #[zbus(property(emits_changed_signal = "false"))]
    fn position(&self) -> i64 {
        (self.player.now().position * 1e6) as i64
    }
    #[zbus(property)]
    fn can_go_next(&self) -> bool {
        self.player.now().track().is_some()
    }
    #[zbus(property)]
    fn can_go_previous(&self) -> bool {
        self.player.now().track().is_some()
    }
    #[zbus(property)]
    fn can_play(&self) -> bool {
        self.player.now().track().is_some()
    }
    #[zbus(property)]
    fn can_pause(&self) -> bool {
        self.player.now().track().is_some()
    }
    #[zbus(property)]
    fn can_seek(&self) -> bool {
        self.player.now().track().is_some()
    }
    #[zbus(property(emits_changed_signal = "const"))]
    fn can_control(&self) -> bool {
        true
    }
}

fn status(now: &Snapshot) -> &'static str {
    match (now.track(), now.playing) {
        (None, _) => "Stopped",
        (_, true) => "Playing",
        (_, false) => "Paused",
    }
}

fn looping(repeat: Repeat) -> &'static str {
    match repeat {
        Repeat::Off => "None",
        Repeat::One => "Track",
        Repeat::All => "Playlist",
    }
}

fn object(index: usize) -> OwnedObjectPath {
    OwnedObjectPath::try_from(format!("/org/tarot/track/{index}")).expect("a valid path")
}

fn metadata(now: &Snapshot) -> HashMap<String, OwnedValue> {
    let mut map = HashMap::new();
    let Some(track) = now.track() else {
        return map;
    };
    let mut add = |key: &str, value: Value| {
        map.insert(
            key.to_owned(),
            value.try_to_owned().expect("no descriptors"),
        );
    };
    let Track {
        title,
        artist,
        album,
        picture,
        seconds,
        ..
    } = &**track;
    add("mpris:trackid", object(now.index).as_ref().into());
    add("xesam:title", title.as_str().into());
    if !artist.is_empty() {
        add("xesam:artist", vec![artist.as_str()].into());
    }
    if !album.is_empty() {
        add("xesam:album", album.as_str().into());
    }
    if let Some(picture) = picture {
        add(
            "mpris:artUrl",
            format!("file://{}", escaped(&picture.to_string_lossy())).into(),
        );
    }
    if let Some(seconds) = seconds {
        add("mpris:length", ((seconds * 1e6) as i64).into());
    }
    map
}

/// A path as an address writes it.
pub fn escaped(path: &str) -> String {
    path.bytes()
        .map(|byte| match byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'/' | b'-' | b'.' | b'_' | b'~' => {
                char::from(byte).to_string()
            }
            _ => format!("%{byte:02X}"),
        })
        .collect()
}

/// Offer the player on the session bus for as long as the program runs. Without a
/// bus, or beside a second window of the app, it plays all the same.
pub fn announce(player: &Player, name: &'static str, entry: &'static str) {
    let player = player.clone();
    std::thread::spawn(move || {
        if let Err(error) = serve(&player, name, entry) {
            eprintln!("Media controls are unavailable: {error}");
        }
    });
}

fn serve(player: &Player, name: &'static str, entry: &'static str) -> Result<()> {
    let controls = Controls {
        player: player.clone(),
    };
    let bus = connection::Builder::session()?
        .serve_at(PATH, Root { name, entry })?
        .serve_at(PATH, controls)?
        .name(format!(
            "org.mpris.MediaPlayer2.{}",
            entry.rsplit('.').next().unwrap_or(entry)
        ))?
        .build()?;
    let mut seen = player.now();
    while let Some(now) = player.wait_for_change(&seen) {
        publish(&bus, &seen, &now)?;
        seen = now;
    }
    Ok(())
}

fn publish(bus: &Connection, seen: &Snapshot, now: &Snapshot) -> Result<()> {
    let mut changed: HashMap<&str, Value> = HashMap::from([
        ("PlaybackStatus", status(now).into()),
        ("LoopStatus", looping(now.repeat).into()),
        ("Rate", f64::from(now.speed).into()),
    ]);
    if now.track() != seen.track() {
        changed.insert("Metadata", metadata(now).into());
        for name in [
            "CanGoNext",
            "CanGoPrevious",
            "CanPlay",
            "CanPause",
            "CanSeek",
        ] {
            changed.insert(name, now.track().is_some().into());
        }
    }
    let nothing: [&str; 0] = [];
    let properties = "org.freedesktop.DBus.Properties";
    let body = (INTERFACE, changed, nothing.as_slice());
    bus.emit_signal(None::<&str>, PATH, properties, "PropertiesChanged", &body)?;
    if now.track() == seen.track() {
        let position = (now.position * 1e6) as i64;
        bus.emit_signal(None::<&str>, PATH, INTERFACE, "Seeked", &position)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn paths_become_addresses() {
        assert_eq!(
            super::escaped("/Musik/Für Elise?.mp3"),
            "/Musik/F%C3%BCr%20Elise%3F.mp3"
        );
    }
}
