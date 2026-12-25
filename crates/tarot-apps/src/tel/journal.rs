//! Calls and messages, written by the phone service as they happen and read by the
//! apps. Each is one line of JSON appended to a file. A writer holds a lock on the
//! folder, so an app that takes lines out never loses one that comes in meanwhile.
use crate::kit::Store;
use anyhow::Result;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{
    fs::{self, OpenOptions},
    io::{Read, Seek, SeekFrom, Write},
    os::unix::fs::OpenOptionsExt,
    path::PathBuf,
    time::SystemTime,
};

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct CallEntry {
    pub number: String,
    pub incoming: bool,
    /// Ringing and never answered.
    pub missed: bool,
    pub at: jiff::Timestamp,
    pub seconds: u64,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Message {
    /// The phone number, or the chat account's name for the other person.
    pub peer: String,
    /// "sms", or the chat network's name.
    #[serde(default = "sms")]
    pub service: String,
    /// The chat account it came through; none for SMS.
    #[serde(default)]
    pub account: String,
    pub text: String,
    pub at: jiff::Timestamp,
    pub outgoing: bool,
    #[serde(default)]
    pub failed: bool,
    /// Given to messages that go out. A later line with the same one replaces the
    /// earlier: first the message is on its way, then it went or it did not.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub id: String,
    /// On its way when this was written.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub sending: bool,
}

/// How a message stands.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Fate {
    Done,
    Sending,
    NotSent,
    /// Whoever sent it ended before the answer came.
    Unknown,
}

impl Message {
    /// A name for a message that goes out, unlike any other.
    pub fn new_id() -> String {
        format!(
            "{:x}-{:x}",
            jiff::Timestamp::now().as_nanosecond(),
            std::process::id()
        )
    }

    pub fn fate(&self, now: jiff::Timestamp) -> Fate {
        // The modem gives up on a text long before this.
        const PATIENCE: i64 = 180;
        match (self.failed, self.sending) {
            (true, _) => Fate::NotSent,
            (false, false) => Fate::Done,
            (false, true) if (0..PATIENCE).contains(&(now.as_second() - self.at.as_second())) => {
                Fate::Sending
            }
            (false, true) => Fate::Unknown,
        }
    }
}

/// One entry for each message: the last line written for it.
pub fn settled(lines: Vec<Message>) -> Vec<Message> {
    let mut last = std::collections::HashMap::new();
    for (at, message) in lines.iter().enumerate() {
        if !message.id.is_empty() {
            last.insert(message.id.clone(), at);
        }
    }
    lines
        .into_iter()
        .enumerate()
        .filter(|(at, message)| message.id.is_empty() || last[&message.id] == *at)
        .map(|(_, message)| message)
        .collect()
}

fn sms() -> String {
    "sms".into()
}

pub struct Journal {
    path: PathBuf,
    seen: Option<(SystemTime, u64)>,
}

impl Journal {
    pub fn calls() -> Self {
        Self::at(Store::data("phone").path("calls.jsonl"))
    }

    pub fn messages() -> Self {
        Self::at(Store::data("messages").path("messages.jsonl"))
    }

    pub fn at(path: PathBuf) -> Self {
        Self { path, seen: None }
    }

    /// Held until the returned folder is dropped. The end of a program frees it too.
    fn lock(&self) -> Result<fs::File> {
        let folder = self.path.parent().unwrap_or(std::path::Path::new("."));
        fs::create_dir_all(folder)?;
        let folder = fs::File::open(folder)?;
        rustix::fs::flock(&folder, rustix::fs::FlockOperation::LockExclusive)?;
        Ok(folder)
    }

    /// When this returns, the entry outlasts a crash and an empty battery: a text is
    /// deleted from the SIM only after this.
    pub fn add<T: Serialize>(&self, entry: &T) -> Result<()> {
        let folder = self.lock()?;
        let new = !self.path.exists();
        let mut line = serde_json::to_vec(entry)?;
        line.push(b'\n');
        let mut file = OpenOptions::new()
            .create(true)
            .read(true)
            .append(true)
            .mode(0o600)
            .open(&self.path)?;
        // A line that was cut off must not take this one with it.
        if file.metadata()?.len() > 0 {
            let mut last = [0];
            file.seek(SeekFrom::End(-1))?;
            file.read_exact(&mut last)?;
            if last != *b"\n" {
                line.insert(0, b'\n');
            }
        }
        file.write_all(&line)?;
        file.sync_data()?;
        if new {
            folder.sync_all()?;
        }
        Ok(())
    }

    /// Everything, oldest first. Lines it cannot read are skipped.
    pub fn read<T: DeserializeOwned>(&self) -> Vec<T> {
        fs::read(&self.path)
            .unwrap_or_default()
            .split(|byte| *byte == b'\n')
            .filter_map(|line| serde_json::from_slice(line).ok())
            .collect()
    }

    /// Whether the file changed since the last call.
    pub fn changed(&mut self) -> bool {
        let now = fs::metadata(&self.path)
            .ok()
            .and_then(|about| Some((about.modified().ok()?, about.len())));
        let changed = now != self.seen;
        self.seen = now;
        changed
    }

    /// Keep only what `keep` wants, as one replacement of the file. Entries of a newer
    /// version, which this one cannot read, stay.
    pub fn rewrite<T: DeserializeOwned>(&self, keep: impl Fn(&T) -> bool) -> Result<()> {
        let _folder = self.lock()?;
        let mut text = Vec::new();
        for line in fs::read(&self.path)?.split(|byte| *byte == b'\n') {
            let wanted = match serde_json::from_slice::<T>(line) {
                Ok(entry) => keep(&entry),
                Err(_) => serde_json::from_slice::<serde_json::Value>(line).is_ok(),
            };
            if wanted {
                text.extend(line);
                text.push(b'\n');
            }
        }
        crate::kit::write_whole(&self.path, &text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_are_appended_read_and_rewritten() {
        let room = tempfile::tempdir().unwrap();
        let mut journal = Journal::at(room.path().join("a/calls.jsonl"));
        assert!(journal.read::<CallEntry>().is_empty());
        let call = |number: &str| CallEntry {
            number: number.into(),
            incoming: true,
            missed: false,
            at: jiff::Timestamp::UNIX_EPOCH,
            seconds: 3,
        };
        journal.add(&call("1")).unwrap();
        assert!(journal.changed() && !journal.changed());
        fs::OpenOptions::new()
            .append(true)
            .open(room.path().join("a/calls.jsonl"))
            .unwrap()
            .write_all(b"{broken\n")
            .unwrap();
        journal.add(&call("2")).unwrap();
        assert!(journal.changed());
        let calls: Vec<CallEntry> = journal.read();
        assert_eq!(calls, [call("1"), call("2")]);
        journal
            .rewrite::<CallEntry>(|entry| entry.number == "2")
            .unwrap();
        assert_eq!(journal.read::<CallEntry>(), [call("2")]);
        let old = r#"{"peer":"+1","text":"hi","at":"2026-01-01T00:00:00Z","outgoing":false}"#;
        let message: Message = serde_json::from_str(old).unwrap();
        assert_eq!(message.service, "sms");
        assert_eq!(message.fate(jiff::Timestamp::UNIX_EPOCH), Fate::Done);
    }

    #[test]
    fn a_line_cut_off_costs_only_itself() {
        let room = tempfile::tempdir().unwrap();
        let journal = Journal::at(room.path().join("messages.jsonl"));
        let text = |text: &str| {
            let old = r#"{"peer":"+1","text":"","at":"2026-01-01T00:00:00Z","outgoing":false}"#;
            let message: Message = serde_json::from_str(old).unwrap();
            Message {
                text: text.into(),
                ..message
            }
        };
        journal.add(&text("one")).unwrap();
        // Power was lost in the middle of a letter of two bytes.
        let mut cut = fs::read(&journal.path).unwrap();
        cut.extend("{\"peer\":\"+1\",\"text\":\"gr\u{fc}".as_bytes());
        cut.pop();
        fs::write(&journal.path, cut).unwrap();
        journal.add(&text("two")).unwrap();
        assert_eq!(journal.read::<Message>(), [text("one"), text("two")]);
        // A newer version's line stays when others go.
        let newer = b"{\"kind\":\"picture\"}\n";
        let mut file = OpenOptions::new().append(true).open(&journal.path).unwrap();
        file.write_all(newer).unwrap();
        journal
            .rewrite::<Message>(|message| message.text == "two")
            .unwrap();
        assert_eq!(journal.read::<Message>(), [text("two")]);
        assert!(fs::read(&journal.path).unwrap().ends_with(newer));
    }

    #[test]
    fn a_message_out_has_one_entry_and_a_lost_answer_shows() {
        let at = jiff::Timestamp::UNIX_EPOCH;
        let out = |id: &str, sending, failed| Message {
            peer: "1".into(),
            service: sms(),
            account: String::new(),
            text: "hi".into(),
            at,
            outgoing: true,
            failed,
            id: id.into(),
            sending,
        };
        let lines = vec![
            out("a", true, false),
            out("", false, false),
            out("b", true, false),
            out("", false, false),
            out("a", false, true),
        ];
        let shown = settled(lines);
        assert_eq!(shown.len(), 4);
        assert_eq!(shown[3].fate(at), Fate::NotSent);
        assert_eq!(shown[1].fate(at), Fate::Sending);
        let later = jiff::Timestamp::from_second(600).unwrap();
        assert_eq!(shown[1].fate(later), Fate::Unknown);
        assert_ne!(Message::new_id(), Message::new_id());
    }
}
