//! Calls and messages, written by the phone service as they happen and read by the
//! apps. Each is one line of JSON appended to a file, so writers never race.
use crate::kit::Store;
use anyhow::Result;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{
    fs::{self, OpenOptions},
    io::{BufRead, BufReader, Write},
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

    pub fn add<T: Serialize>(&self, entry: &T) -> Result<()> {
        if let Some(folder) = self.path.parent() {
            fs::create_dir_all(folder)?;
        }
        let mut line = serde_json::to_vec(entry)?;
        line.push(b'\n');
        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .mode(0o600)
            .open(&self.path)?;
        // One write call: other writers' lines cannot come between its parts.
        file.write_all(&line)?;
        Ok(())
    }

    /// Everything, oldest first. Lines it cannot read are skipped.
    pub fn read<T: DeserializeOwned>(&self) -> Vec<T> {
        let Ok(file) = fs::File::open(&self.path) else {
            return Vec::new();
        };
        BufReader::new(file)
            .lines()
            .map_while(Result::ok)
            .filter_map(|line| serde_json::from_str(&line).ok())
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

    /// Keep only what `keep` wants, as one replacement of the file.
    pub fn rewrite<T: DeserializeOwned + Serialize>(
        &self,
        keep: impl Fn(&T) -> bool,
    ) -> Result<()> {
        let kept: Vec<T> = self
            .read::<T>()
            .into_iter()
            .filter(|entry| keep(entry))
            .collect();
        let mut text = Vec::new();
        for entry in &kept {
            text.extend(serde_json::to_vec(entry)?);
            text.push(b'\n');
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
