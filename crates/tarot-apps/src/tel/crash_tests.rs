//! The apps' files when the writing program is killed at any moment: what was reported
//! as kept is there, whole.
use super::{
    contacts::Book,
    journal::{CallEntry, Journal, Message},
};
use crate::kit::Store;
use std::{
    io::{BufRead, BufReader, Write},
    path::Path,
    process::{Command, Stdio},
    time::Duration,
};

fn call(number: usize) -> CallEntry {
    CallEntry {
        number: number.to_string(),
        incoming: true,
        missed: false,
        at: jiff::Timestamp::UNIX_EPOCH,
        seconds: 0,
    }
}

fn message(number: usize) -> Message {
    Message {
        peer: "+1".into(),
        service: "sms".into(),
        account: String::new(),
        text: format!("{number} {}", "ü".repeat(200)),
        at: jiff::Timestamp::UNIX_EPOCH,
        outgoing: false,
        failed: false,
        id: String::new(),
        sending: false,
    }
}

fn numbered(text: &str) -> usize {
    text.split(' ').next().unwrap().parse().unwrap()
}

/// Write to all of them, and say so after each round.
fn write(room: &Path) {
    let calls = Journal::at(room.join("calls.jsonl"));
    let messages = Journal::at(room.join("messages.jsonl"));
    let alarms = Store::at(room.join("alarms"));
    let mut people = Book::at(room.join("contacts"));
    let from = calls
        .read::<CallEntry>()
        .last()
        .map_or(0, |call| numbered(&call.number) + 1);
    let card = "BEGIN:VCARD\r\nVERSION:3.0\r\nFN:Ann\r\nTEL:+15550100\r\nEND:VCARD\r\n";
    if people.people.is_empty() {
        people.import(card).unwrap();
    }
    for round in from..usize::MAX {
        calls.add(&call(round)).unwrap();
        messages.add(&message(round)).unwrap();
        // As when a conversation is deleted: the older half goes.
        if round % 16 == 0 {
            messages
                .rewrite::<Message>(|message| numbered(&message.text) + 8 > round)
                .unwrap();
        }
        alarms.save("alarms.json", &vec![round; 500]).unwrap();
        let mut ann = people.people[0].clone();
        ann.note = round.to_string();
        people.save(ann).unwrap();
        println!("\nkept {round}");
        std::io::stdout().flush().unwrap();
    }
}

#[test]
fn killed_at_any_moment_nothing_kept_is_lost() {
    const CHILD: &str = "TAROT_TEST_STORE_WRITER";
    if let Some(room) = std::env::var_os(CHILD) {
        write(Path::new(&room));
    }
    let room = tempfile::tempdir().unwrap();
    let room = room.path();
    for turn in 0..25_u64 {
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "tel::crash_tests::killed_at_any_moment_nothing_kept_is_lost",
                "--nocapture",
            ])
            .env(CHILD, room)
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .unwrap();
        let mut kept = BufReader::new(child.stdout.take().unwrap())
            .lines()
            .map_while(Result::ok)
            .filter_map(|line| line.strip_prefix("kept ")?.parse::<usize>().ok());
        let mut last = kept.by_ref().nth(turn as usize % 5).unwrap();
        std::thread::sleep(Duration::from_micros(turn * 613));
        child.kill().unwrap();
        child.wait().unwrap();
        last = kept.last().unwrap_or(last);

        let calls = Journal::at(room.join("calls.jsonl")).read::<CallEntry>();
        assert!(calls.len() == last + 1 || calls.len() == last + 2);
        assert!((0..).zip(&calls).all(|(at, entry)| *entry == call(at)));
        let messages = Journal::at(room.join("messages.jsonl")).read::<Message>();
        // One may be missing where a turn ended between the call and its message.
        let numbers: Vec<usize> = messages.iter().map(|one| numbered(&one.text)).collect();
        assert!(numbers.is_sorted_by(|one, next| one < next));
        assert!(numbers.contains(&last) && numbers.iter().all(|one| *one <= last + 1));
        assert!(
            (0..)
                .zip(&messages)
                .all(|(at, one)| *one == message(numbers[at]))
        );
        let alarms: Vec<usize> = Store::at(room.join("alarms")).load("alarms.json");
        assert!(alarms.len() == 500 && (alarms[0] == last || alarms[0] == last + 1));
        let people = Book::at(room.join("contacts")).people;
        assert_eq!(people.len(), 1);
        let note = numbered(&people[0].note);
        assert!(note == last || note == last + 1);
        assert_eq!(people[0].numbers[0].0, "+15550100");
    }
    // Half-written files do not pile up.
    Book::at(room.join("contacts"));
    let files = |folder: &str| std::fs::read_dir(room.join(folder)).unwrap().count();
    assert!(files("alarms") <= 2, "{}", files("alarms"));
    assert!(files("contacts") == 1, "{}", files("contacts"));
}
