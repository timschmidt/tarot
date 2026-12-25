//! The last logins' logs. Apps print into them as well, and nobody knows what: only
//! lines that Tarot's own programs wrote are taken, and those are cleaned.
use crate::private::Words;
use std::{
    fs,
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
};

const LOGINS: usize = 3;
const LINES: usize = 400;
/// The end of each log; the beginning is read apart.
const TAIL: u64 = 512 * 1024;
const LONGEST: usize = 600;

/// How Tarot's programs begin what they print, apart from the compositor's own log.
/// Of a panic only the place, never what it says.
const OURS: [&str; 4] = ["Tarot session: ", "Phone service: ", "NFC: ", "thread '"];

pub fn newest(folder: &Path) -> Vec<PathBuf> {
    let mut logs: Vec<_> = fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| entry.path().extension().is_some_and(|end| end == "log"))
        .filter_map(|entry| Some((entry.metadata().ok()?.modified().ok()?, entry.path())))
        .collect();
    logs.sort();
    logs.into_iter()
        .rev()
        .take(LOGINS)
        .map(|(_, path)| path)
        .collect()
}

pub fn section(path: &Path, words: &Words) -> String {
    let text = tail(path).unwrap_or_default();
    let (ours, others) = select(&text, words);
    let left_out = ours.len().saturating_sub(LINES);
    let mut out = String::new();
    if left_out > 0 {
        out += &format!("({left_out} earlier lines)\n");
    }
    for line in &ours[left_out..] {
        out += line;
        out.push('\n');
    }
    out + &format!("({others} lines of other programs are not shown)\n")
}

fn tail(path: &Path) -> std::io::Result<String> {
    let mut file = fs::File::open(path)?;
    let length = file.metadata()?.len();
    file.seek(SeekFrom::Start(length.saturating_sub(TAIL)))?;
    let mut bytes = Vec::new();
    file.take(TAIL).read_to_end(&mut bytes)?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

fn select(text: &str, words: &Words) -> (Vec<String>, usize) {
    let (mut ours, mut others) = (Vec::new(), 0);
    for line in text.lines().filter(|line| !line.trim().is_empty()) {
        match clean(&plain(line), words) {
            Some(line) => ours.push(line),
            None => others += 1,
        }
    }
    (ours, others)
}

/// Without the colours for a terminal.
fn plain(line: &str) -> String {
    let mut out = String::new();
    let mut rest = line;
    while let Some(at) = rest.find('\u{1b}') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let end = rest.find(|c: char| c.is_ascii_alphabetic());
        rest = end.map_or("", |end| &rest[end + 1..]);
    }
    (out + rest).chars().filter(|c| !c.is_control()).collect()
}

fn clean(line: &str, words: &Words) -> Option<String> {
    let line: String = line.chars().take(LONGEST).collect();
    if line.starts_with('{') {
        return event(&line, words);
    }
    if OURS.iter().any(|start| line.starts_with(start)) {
        return Some(words.clean(&line));
    }
    // "2026-12-24T21:30:00.000000Z  INFO tarot::drm: message field=value"
    let (time, rest) = line.split_once(' ')?;
    let (level, message) = rest.trim_start().split_once(' ')?;
    let timed = time.len() >= 20
        && time.ends_with('Z')
        && time.starts_with("20")
        && time
            .bytes()
            .all(|b| b.is_ascii_digit() || b"-:.TZ".contains(&b));
    let known = ["ERROR", "WARN", "INFO", "DEBUG", "TRACE"].contains(&level)
        && ["tarot", "smithay"]
            .iter()
            .any(|target| message.starts_with(target));
    (timed && known).then(|| format!("{time} {level} {}", words.clean(message)))
}

/// What the session starter writes down. Apps may print such lines too.
const EVENTS: [&str; 8] = [
    "session-start",
    "compositor-start",
    "compositor-exit",
    "session-stop-request",
    "audio-service",
    "audio-service-error",
    "diagnostic-cleanup-error",
    "log-shortened",
];

fn event(line: &str, words: &Words) -> Option<String> {
    let event: serde_json::Value = serde_json::from_str(line).ok()?;
    let name = event["event"].as_str()?;
    let mut out = format!("event {}", EVENTS.iter().find(|known| **known == name)?);
    // Of the login only what is told apart from the person.
    for (key, value) in event.as_object()? {
        if value.is_number() || value.is_boolean() {
            out += &format!(" {key}={value}");
        } else if let ("error", Some(error)) = (key.as_str(), value.as_str()) {
            out += &format!(" error={}", words.clean(error));
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_tarots_own_lines_are_shown_and_cleaned() {
        let mut words = Words::default();
        words.add("HomeNet");
        let text = "{\"event\":\"session-start\",\"scale\":1.5,\"session\":{\"uid\":1000,\"id\":\"c1\"}}\n\
             \u{1b}[2m2026-12-24T21:30:00.123456Z\u{1b}[0m \u{1b}[33m WARN\u{1b}[0m \u{1b}[2mtarot::network\u{1b}[0m\u{1b}[2m:\u{1b}[0m lost HomeNet \u{1b}[3merror\u{1b}[0m\u{1b}[2m=\u{1b}[0mno \"Other\"\n\
             Meet Ann at noon\n\
             2026-12-24T21:30:01.000000Z  INFO browser: visiting secret pages\n\
             Phone service: no answer from +15550100123\n\
             {\"code\":null,\"event\":\"compositor-exit\",\"signal\":9}\n\
             {\"event\":\"meeting-ann\",\"signal\":9}\n";
        let (ours, others) = select(text, &words);
        assert_eq!(
            ours,
            [
                "event session-start scale=1.5",
                "2026-12-24T21:30:00.123456Z WARN tarot::network: lost (private) error=no \"…\"",
                "Phone service: no answer from (number)",
                "event compositor-exit signal=9",
            ]
        );
        assert_eq!(others, 3);
    }
}
