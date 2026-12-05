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
    }
}
