//! Finds people and conversations for Just Type. One worker reads the address book and the
//! kept messages, only when somebody searches and only again when a file has changed. When
//! the session locks it forgets everything, and so does the shell.
use serde::Deserialize;
use smithay::reexports::calloop::{LoopHandle, channel};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    fs::File,
    hash::{DefaultHasher, Hash, Hasher},
    io::{BufRead, BufReader, Read, Seek, SeekFrom},
    os::unix::fs::MetadataExt,
    path::PathBuf,
    sync::mpsc,
};
use tarot_core::{
    people::{Conversation, Found, MAX_CONVERSATIONS, MAX_NUMBERS, Person, Thread},
    search,
};
use tarot_tel::{contacts, readable, same_number};

/// Only the end of a very long history is searched.
const MAX_HISTORY: u64 = 8 << 20;
const MAX_MESSAGES: usize = 20_000;
/// Longer texts are found by their beginning.
const MAX_TEXT: usize = 2_000;
const MAX_NAME: usize = 200;
/// How much of a message comes back to be shown.
const SHOWN: usize = 120;

enum Request {
    Find {
        turn: u64,
        query: String,
        hide: bool,
    },
    Forget,
}

pub struct Server {
    requests: mpsc::Sender<Request>,
    turn: u64,
    /// The words asked for last, and whether message texts were left out.
    asked: Option<(String, bool)>,
    locked: bool,
}

pub fn start(
    handle: LoopHandle<'static, crate::CalloopData>,
    state: &mut crate::Compositor,
) -> anyhow::Result<()> {
    let (requests, received) = mpsc::channel::<Request>();
    let (results, events) = channel::channel::<(u64, Found)>();
    handle
        .insert_source(events, |event, _, data| {
            let channel::Event::Msg((turn, found)) = event else {
                return;
            };
            let state = &mut data.state;
            if state.protected() || state.people.as_ref().is_none_or(|p| p.turn != turn) {
                return;
            }
            state.shell.search_found(found);
            state.ui_dirty = true;
            state.redraw = true;
        })
        .map_err(|error| anyhow::anyhow!(error.to_string()))?;
    std::thread::Builder::new()
        .name("tarot-people".into())
        .spawn(move || {
            let mut index = Index::at(contacts::data_folder());
            while let Ok(mut request) = received.recv() {
                // Only the newest words matter. To forget comes before all.
                let mut forget = false;
                loop {
                    forget |= matches!(request, Request::Forget);
                    match received.try_recv() {
                        Ok(next) => request = next,
                        Err(_) => break,
                    }
                }
                if forget {
                    index.forget();
                }
                if let Request::Find { turn, query, hide } = request
                    && results.send((turn, index.find(&query, hide))).is_err()
                {
                    return;
                }
            }
        })?;
    state.people = Some(Server {
        requests,
        turn: 0,
        asked: None,
        locked: state.protected(),
    });
    Ok(())
}

impl crate::Compositor {
    /// Ask for what the search now needs. Called after every event; mostly there is
    /// nothing to do.
    pub fn sync_people(&mut self) {
        let locked = self.protected();
        let Some(server) = &mut self.people else {
            return;
        };
        if locked {
            if !std::mem::replace(&mut server.locked, true) {
                server.asked = None;
                server.turn += 1;
                self.shell.search.found = Found::default();
                let _ = server.requests.send(Request::Forget);
            }
            return;
        }
        server.locked = false;
        if !self.shell.just_type_active() {
            server.asked = None;
            return;
        }
        let query = &self.shell.launcher_query;
        let hide = self.shell.notifications.hide_previews;
        if server
            .asked
            .as_ref()
            .is_some_and(|(asked, hidden)| asked == query && *hidden == hide)
        {
            return;
        }
        server.turn += 1;
        server.asked = Some((query.clone(), hide));
        let _ = server.requests.send(Request::Find {
            turn: server.turn,
            query: query.clone(),
            hide,
        });
    }
}

struct Known {
    card: String,
    name: String,
    emails: String,
    /// As dialed, and as read with its kind.
    numbers: Vec<(String, String)>,
}

/// A line of Messages' journal, as `tarot-apps` writes it.
#[derive(Deserialize)]
struct Message {
    peer: String,
    #[serde(default = "sms")]
    service: String,
    #[serde(default)]
    account: String,
    text: String,
    #[serde(default)]
    outgoing: bool,
    #[serde(default)]
    id: String,
}

fn sms() -> String {
    "sms".into()
}

struct Index {
    cards: PathBuf,
    history: PathBuf,
    people: Vec<Known>,
    /// Newest first.
    messages: Vec<Message>,
    /// What the files were like when they were read.
    seen: (Option<u64>, Option<u64>),
}

fn mark(hasher: &mut DefaultHasher, about: &std::fs::Metadata) {
    (about.ino(), about.len(), about.mtime(), about.mtime_nsec()).hash(hasher);
}

fn short(text: &str, characters: usize) -> String {
    text.chars().take(characters).collect()
}

impl Index {
    fn at(data: PathBuf) -> Self {
        Self {
            cards: data.join("tarot-contacts/cards"),
            history: data.join("tarot-messages/messages.jsonl"),
            people: Vec::new(),
            messages: Vec::new(),
            seen: (None, None),
        }
    }

    fn forget(&mut self) {
        self.people = Vec::new();
        self.messages = Vec::new();
        self.seen = (None, None);
    }

    fn refresh(&mut self) {
        let mut hasher = DefaultHasher::new();
        for (name, about) in contacts::files(&self.cards) {
            name.hash(&mut hasher);
            mark(&mut hasher, &about);
        }
        let cards = Some(hasher.finish());
        if self.seen.0 != cards {
            self.seen.0 = cards;
            self.people = contacts::everyone(&self.cards).map(known).collect();
            self.people.sort_by_key(|person| person.name.to_lowercase());
        }
        let mut hasher = DefaultHasher::new();
        if let Ok(about) = std::fs::metadata(&self.history) {
            mark(&mut hasher, &about);
        }
        let history = Some(hasher.finish());
        if self.seen.1 != history {
            self.seen.1 = history;
            self.messages = self.read_history().unwrap_or_default();
        }
    }

    fn read_history(&self) -> std::io::Result<Vec<Message>> {
        if !std::fs::metadata(&self.history)?.is_file() {
            return Ok(Vec::new());
        }
        let mut file = File::open(&self.history)?;
        let start = file.metadata()?.len().saturating_sub(MAX_HISTORY);
        file.seek(SeekFrom::Start(start))?;
        let mut reader = BufReader::new(file.take(MAX_HISTORY));
        if start > 0 {
            // The rest of a line that began earlier.
            reader.read_until(b'\n', &mut Vec::new())?;
        }
        let mut messages = VecDeque::new();
        for line in reader.split(b'\n') {
            let Ok(mut message) = serde_json::from_slice::<Message>(&line?) else {
                continue;
            };
            if message.text.len() > MAX_TEXT {
                message.text = short(&message.text, MAX_TEXT);
            }
            if messages.len() == MAX_MESSAGES {
                messages.pop_front();
            }
            messages.push_back(message);
        }
        // A message that goes out has a line for each step; the last one stands.
        let mut ids = HashSet::new();
        let mut newest = Vec::with_capacity(messages.len());
        for message in messages.into_iter().rev() {
            if message.id.is_empty() || ids.insert(message.id.clone()) {
                newest.push(message);
            }
        }
        Ok(newest)
    }

    /// `hide` leaves out what the messages say, as it does for notifications.
    fn find(&mut self, query: &str, hide: bool) -> Found {
        self.refresh();
        let words = search::words(query);
        if words.is_empty() {
            return Found::default();
        }
        Found {
            people: self.find_people(&words),
            conversations: self.find_conversations(&words, hide),
        }
    }

    fn find_people(&self, words: &[String]) -> Vec<Person> {
        // Names in which a part begins with the first word come first.
        let begins = |person: &Known| {
            let name = person.name.to_lowercase();
            name.split_whitespace()
                .any(|part| part.starts_with(words[0].as_str()))
        };
        let (mut first, mut rest) = (Vec::new(), Vec::new());
        for person in &self.people {
            let list = if begins(person) {
                &mut first
            } else {
                &mut rest
            };
            for (number, detail) in &person.numbers {
                if list.len() < MAX_NUMBERS
                    && search::matches(words, [&person.name, &person.emails, number, detail])
                {
                    list.push(Person {
                        card: person.card.clone(),
                        name: person.name.clone(),
                        number: number.clone(),
                        detail: detail.clone(),
                    });
                }
            }
        }
        first.append(&mut rest);
        first.truncate(MAX_NUMBERS);
        first
    }

    fn name(&self, message: &Message) -> String {
        if message.service != "sms" {
            return short(&message.peer, MAX_NAME);
        }
        self.people
            .iter()
            .find(|person| {
                let mut numbers = person.numbers.iter();
                numbers.any(|(own, _)| same_number(own, &message.peer))
            })
            .map_or_else(|| readable(&message.peer), |person| person.name.clone())
    }

    fn find_conversations(&self, words: &[String], hide: bool) -> Vec<Conversation> {
        let mut found: Vec<Conversation> = Vec::new();
        let mut names = HashMap::new();
        for message in &self.messages {
            if found.len() == MAX_CONVERSATIONS {
                break;
            }
            if found.iter().any(|c| same_thread(&c.thread, message)) {
                continue;
            }
            let name = names
                .entry((&message.service, &message.peer))
                .or_insert_with(|| self.name(message));
            let text = if hide { "" } else { message.text.as_str() };
            if !search::matches(words, [name.as_str(), text]) {
                continue;
            }
            found.push(Conversation {
                thread: Thread {
                    service: message.service.clone(),
                    account: message.account.clone(),
                    peer: message.peer.clone(),
                },
                name: name.clone(),
                text: match (hide, message.outgoing) {
                    (true, _) => "Private preview hidden".into(),
                    (false, true) => format!("You: {}", near(&message.text, words)),
                    (false, false) => near(&message.text, words),
                },
            });
        }
        found
    }
}

fn known(person: contacts::Contact) -> Known {
    Known {
        card: person.file,
        name: if person.name.is_empty() {
            "No name".into()
        } else {
            short(&person.name, MAX_NAME)
        },
        emails: short(&person.emails.join(" "), MAX_NAME),
        numbers: person
            .numbers
            .iter()
            .take(10)
            .filter_map(|(number, kind)| {
                let number = tarot_tel::dialable(number)?;
                let detail = format!("{kind} · {}", readable(&number));
                Some((number, detail))
            })
            .collect(),
    }
}

/// Whether a message is in this conversation, as Messages sorts them.
fn same_thread(thread: &Thread, message: &Message) -> bool {
    thread.service == message.service
        && thread.account == message.account
        && (thread.peer == message.peer
            || message.service == "sms" && same_number(&thread.peer, &message.peer))
}

/// The line of a text that has one of the words, from shortly before the word.
fn near(text: &str, words: &[String]) -> String {
    let place = |line: &str| {
        let low = line.to_lowercase();
        let at = words
            .iter()
            .filter_map(|word| low.find(word.as_str()))
            .min();
        at.map(|at| low[..at].chars().count())
    };
    let (line, at) = text
        .lines()
        .find_map(|line| Some((line, place(line)?)))
        .unwrap_or_else(|| (text.lines().next().unwrap_or_default(), 0));
    if at < 24 {
        return short(line, SHOWN);
    }
    let rest: String = line.chars().skip(at - 12).take(SHOWN).collect();
    // From a whole word on.
    let rest = rest.split_once(' ').map_or(rest.as_str(), |(cut, whole)| {
        if cut.chars().count() < 12 {
            whole
        } else {
            &rest
        }
    });
    format!("…{rest}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, io::Write};

    fn index() -> (tempfile::TempDir, Index) {
        let room = tempfile::tempdir().unwrap();
        fs::create_dir_all(room.path().join("tarot-contacts/cards")).unwrap();
        fs::create_dir_all(room.path().join("tarot-messages")).unwrap();
        let index = Index::at(room.path().into());
        (room, index)
    }

    fn card(index: &Index, name: &str, numbers: &[&str]) {
        let numbers: String = numbers
            .iter()
            .map(|number| format!("TEL;TYPE=CELL:{number}\n"))
            .collect();
        let text = format!("BEGIN:VCARD\nFN:{name}\n{numbers}END:VCARD\n");
        fs::write(index.cards.join(format!("{name}.vcf")), text).unwrap();
    }

    fn message(index: &Index, line: &str) {
        let mut file = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&index.history)
            .unwrap();
        writeln!(file, "{line}").unwrap();
    }

    #[test]
    fn people_are_found_by_name_and_number_and_names_that_begin_so_come_first() {
        let (_room, mut index) = index();
        assert_eq!(index.find("mara", false), Found::default());
        card(&index, "Emma Marage", &["555 010 1111"]);
        card(&index, "Tamara Low", &["555 010 2222"]);
        card(&index, "Zoe Mara", &["+1 555 010 3333", "555 010 4444"]);
        let names = |found: &Found| -> Vec<String> {
            found.people.iter().map(|p| p.name.clone()).collect()
        };
        let found = index.find("mara", false);
        assert_eq!(
            names(&found),
            ["Emma Marage", "Zoe Mara", "Zoe Mara", "Tamara Low"]
        );
        assert_eq!(found.people[1].number, "+15550103333");
        let by_number = index.find("4444", false);
        assert_eq!(by_number.people.len(), 1);
        assert_eq!(by_number.people[0].number, "5550104444");
        fs::remove_file(index.cards.join("Zoe Mara.vcf")).unwrap();
        assert_eq!(names(&index.find("zoe", false)).len(), 0);
        for at in 0..40 {
            card(&index, &format!("Many {at}"), &["555 010 5555"]);
        }
        assert_eq!(index.find("many", false).people.len(), MAX_NUMBERS);
        index.forget();
        assert!(index.people.is_empty() && index.messages.is_empty());
    }

    #[test]
    fn conversations_are_found_once_by_their_newest_match() {
        let (_room, mut index) = index();
        card(&index, "Mara Ellis", &["+1 555 010 9999"]);
        message(
            &index,
            r#"{"peer":"+15550109999","text":"Tea at four?","at":"x"}"#,
        );
        message(&index, "{broken");
        message(
            &index,
            r#"{"peer":"5550109999","text":"Tea at five?","outgoing":true,"id":"a","sending":true}"#,
        );
        message(
            &index,
            r#"{"peer":"5550109999","text":"Tea at five?","outgoing":true,"id":"a"}"#,
        );
        message(
            &index,
            r#"{"peer":"ann@example.org","service":"prpl-jabber","account":"me","text":"A long story that comes to the point about tea late"}"#,
        );
        let found = index.find("tea", false).conversations;
        assert_eq!(found.len(), 2, "{found:?}");
        assert_eq!(found[0].name, "ann@example.org");
        assert_eq!(found[0].text, "…about tea late");
        assert_eq!(
            (found[1].name.as_str(), found[1].text.as_str()),
            ("Mara Ellis", "You: Tea at five?")
        );
        // With private previews only names are searched and shown.
        assert!(index.find("tea", true).conversations.is_empty());
        let hidden = index.find("mara", true).conversations;
        assert_eq!(hidden.len(), 1);
        assert!(!hidden[0].text.contains("Tea"));
        message(&index, r#"{"peer":"+15550109999","text":"No tea today"}"#);
        assert_eq!(
            index.find("tea", false).conversations[0].text,
            "No tea today"
        );
    }

    #[test]
    fn only_the_end_of_a_long_history_is_read_and_places_are_right_in_any_script() {
        let (_room, mut index) = index();
        message(&index, r#"{"peer":"1","text":"oldest"}"#);
        let long = "x".repeat(1 << 20);
        for _ in 0..9 {
            message(&index, &format!(r#"{{"peer":"2","text":"{long}"}}"#));
        }
        message(&index, r#"{"peer":"3","text":"newest"}"#);
        assert!(index.find("oldest", false).conversations.is_empty());
        assert_eq!(index.find("newest", false).conversations.len(), 1);
        assert!(index.messages.iter().all(|m| m.text.len() <= MAX_TEXT));
        let text = "İİİİİİİİİİİİİİİİİİİİİİİİİİİİİİ ÇAY";
        assert!(!near(text, &["çay".into()]).is_empty());
        assert_eq!(near("", &["a".into()]), "");
    }

    #[test]
    fn a_locked_session_holds_nothing_and_takes_no_late_answer() {
        // Compositor::new binds a listening socket, so it runs in a process with a
        // runtime folder of its own.
        const CHILD: &str = "TAROT_TEST_PEOPLE_LOCKED";
        if std::env::var_os(CHILD).is_none() {
            let runtime = tempfile::tempdir().unwrap();
            let output = std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "people::tests::a_locked_session_holds_nothing_and_takes_no_late_answer",
                ])
                .env(CHILD, "1")
                .env("XDG_RUNTIME_DIR", runtime.path())
                .env("XDG_DATA_HOME", runtime.path())
                .output()
                .unwrap();
            let said = String::from_utf8_lossy(&output.stdout).into_owned();
            assert!(
                output.status.success() && said.contains("1 passed"),
                "{said}"
            );
            return;
        }
        use smithay::reexports::{calloop::EventLoop, wayland_server::Display};
        use tarot_core::{Command, search::Action};
        let index = Index::at(contacts::data_folder());
        fs::create_dir_all(&index.cards).unwrap();
        card(&index, "Mara Ellis", &["555 010 9999"]);
        let mut event_loop = EventLoop::try_new().unwrap();
        let display = Display::<crate::Compositor>::new().unwrap();
        let display_handle = display.handle();
        let state = crate::Compositor::new(&mut event_loop, display);
        let mut data = crate::CalloopData {
            state,
            display_handle,
        };
        start(event_loop.handle(), &mut data.state).unwrap();
        fn search(event_loop: &mut EventLoop<crate::CalloopData>, data: &mut crate::CalloopData) {
            data.state.apply_command(Command::JustType(Action::Open));
            data.state
                .apply_command(Command::SearchApplications("mara".into()));
            data.state.sync_people();
            for _ in 0..200 {
                if !data.state.shell.search.found.people.is_empty() {
                    return;
                }
                let wait = std::time::Duration::from_millis(50);
                event_loop.dispatch(Some(wait), data).unwrap();
            }
            panic!("nobody found");
        }
        search(&mut event_loop, &mut data);
        // The next words are asked for, and then the session locks.
        data.state
            .apply_command(Command::SearchApplications("mar".into()));
        data.state.sync_people();
        data.state.protection.gate.reserve().unwrap();
        data.state.sync_people();
        assert_eq!(data.state.shell.search.found, Found::default());
        for _ in 0..10 {
            let wait = std::time::Duration::from_millis(30);
            event_loop.dispatch(Some(wait), &mut data).unwrap();
            data.state.sync_people();
        }
        assert_eq!(data.state.shell.search.found, Found::default());
        data.state.protection.gate = Default::default();
        data.state.apply_command(Command::JustType(Action::Close));
        search(&mut event_loop, &mut data);
    }
}
