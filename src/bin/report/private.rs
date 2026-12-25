//! What must not be in a report: names, numbers, texts, networks and addresses.
//!
//! Two nets, one behind the other. What the person has on this phone is known, so it is
//! looked for and taken out, whatever it looks like. And whatever looks like a number,
//! an address or an identifier goes too, known or not.
use std::{collections::BTreeSet, fs, path::Path};
use tarot_tel::contacts::Book;

const HIDDEN: &str = "(private)";
/// Of the account and the computer; these say nothing about anyone.
const COMMON: [&str; 9] = [
    "user",
    "root",
    "tarot",
    "phone",
    "nura",
    "alpine",
    "localhost",
    "linux",
    "home",
];

#[derive(Default)]
pub struct Words(BTreeSet<String>);

impl Words {
    pub fn add(&mut self, word: &str) {
        let word = word.trim();
        // One or two letters would take half of the report with them, and tell nothing.
        if word.chars().count() > 2 && !COMMON.contains(&word.to_lowercase().as_str()) {
            self.0.insert(word.to_lowercase());
        }
    }

    /// A name, and each part of it.
    pub fn add_name(&mut self, name: &str) {
        self.add(name);
        name.split_whitespace().for_each(|part| self.add(part));
    }

    /// Accounts, people, conversations and calls, from this person's files.
    pub fn from_home(home: &Path, data: &Path) -> Self {
        let mut words = Self::default();
        words.add(&home.to_string_lossy());
        let uid = rustix::process::getuid().as_raw().to_string();
        for line in read(Path::new("/etc/passwd")).lines() {
            let fields: Vec<&str> = line.split(':').collect();
            if fields.get(2) == Some(&uid.as_str()) {
                words.add(fields[0]);
                fields
                    .get(4)
                    .iter()
                    .flat_map(|about| about.split(','))
                    .for_each(|part| words.add_name(part));
            }
        }
        // Many phones are called after their model or system, which a report must name.
        let host = read(Path::new("/proc/sys/kernel/hostname"));
        let public = ["/etc/os-release", "/usr/share/deviceinfo/deviceinfo"]
            .map(|file| read(Path::new(file)).to_lowercase())
            .concat();
        if !public.contains(&host.trim().to_lowercase()) {
            words.add(&host);
        }
        for person in Book::at(data.join("tarot-contacts/cards")).people {
            words.add_name(&person.name);
            person.emails.iter().for_each(|email| words.add(email));
            for (number, _) in &person.numbers {
                words.add(number);
            }
        }
        for journal in ["tarot-messages/messages.jsonl", "tarot-phone/calls.jsonl"] {
            for line in read(&data.join(journal)).lines() {
                let entry = serde_json::from_str(line).unwrap_or(serde_json::Value::Null);
                for key in ["peer", "account", "number", "text"] {
                    entry[key].as_str().iter().for_each(|text| words.add(text));
                }
            }
        }
        words
    }

    /// Without any of the words, in whatever case.
    pub fn hide(&self, line: &str) -> String {
        let mut line = line.to_owned();
        let lower = line.to_lowercase();
        // Longer ones first: a whole name before its parts.
        let mut words: Vec<&String> = self.0.iter().filter(|word| lower.contains(*word)).collect();
        words.sort_by_key(|word| std::cmp::Reverse(word.len()));
        for word in words {
            let mut from = 0;
            while let Some((start, end)) = find(&line, word, from) {
                line.replace_range(start..end, HIDDEN);
                from = start + HIDDEN.len();
            }
        }
        line
    }

    /// One line that may hold anything.
    pub fn clean(&self, line: &str) -> String {
        let line = self.hide(&unquoted(line));
        let line: String = pieces(&line, |c| {
            !c.is_whitespace() && !"=,;()[]{}<>\"'".contains(c)
        })
        .map(|(token, piece)| {
            if token {
                address(piece)
            } else {
                piece.to_owned()
            }
        })
        .collect();
        numbers(&line)
    }
}

fn read(path: &Path) -> String {
    String::from_utf8_lossy(&fs::read(path).unwrap_or_default()).into_owned()
}

/// Where a word stands by itself, not inside a longer one.
fn find(line: &str, word: &str, from: usize) -> Option<(usize, usize)> {
    line[from..].char_indices().find_map(|(at, _)| {
        let start = from + at;
        let mut rest = line[start..].char_indices();
        let mut length = 0;
        for wanted in word.chars() {
            let (at, found) = rest.next()?;
            if !found.to_lowercase().eq(wanted.to_lowercase()) {
                return None;
            }
            length = at + found.len_utf8();
        }
        let end = start + length;
        let joins = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
        (!joins(line[..start].chars().next_back()) && !joins(line[end..].chars().next()))
            .then_some((start, end))
    })
}

/// Alternating runs of characters that belong together, and those between them.
fn pieces(line: &str, belongs: impl Fn(char) -> bool) -> impl Iterator<Item = (bool, &str)> {
    let mut rest = line;
    std::iter::from_fn(move || {
        let token = belongs(rest.chars().next()?);
        let end = rest.find(|c| belongs(c) != token).unwrap_or(rest.len());
        let (piece, after) = rest.split_at(end);
        rest = after;
        Some((token, piece))
    })
}

/// Messages put in quotes what is not theirs: names of networks, files and people.
fn unquoted(line: &str) -> String {
    let mut out = String::new();
    let mut rest = line;
    while let Some(start) = rest.find(['"', '\'', '`', '“', '‘']) {
        let open = rest[start..].chars().next().expect("found");
        let close = match open {
            '“' => '”',
            '‘' => '’',
            other => other,
        };
        let inside = start + open.len_utf8();
        // An apostrophe is no quote.
        let apostrophe = open == '\''
            && rest[..start]
                .chars()
                .next_back()
                .is_some_and(char::is_alphanumeric);
        out.push_str(&rest[..inside]);
        rest = &rest[inside..];
        if apostrophe {
            continue;
        }
        match rest.find(close) {
            Some(0) => {}
            Some(end) => {
                out.push('…');
                rest = &rest[end..];
            }
            // Never closed: the rest may be anything.
            None => return out + "…",
        }
        out.push(close);
        rest = &rest[close.len_utf8()..];
    }
    out + rest
}

/// Web, mail and network addresses, and identifiers.
fn address(token: &str) -> String {
    if let Some((scheme, _)) = token.split_once("://") {
        return format!("{scheme}://(address)");
    }
    if token.contains('@') {
        return "(address)".into();
    }
    token
        .split('/')
        .map(|part| {
            let end = part.trim_end_matches([':', '.']);
            if identifies(end) {
                format!("(id){}", &part[end.len()..])
            } else {
                part.to_owned()
            }
        })
        .collect::<Vec<_>>()
        .join("/")
}

fn identifies(part: &str) -> bool {
    let hex = |text: &str| !text.is_empty() && text.bytes().all(|b| b.is_ascii_hexdigit());
    let digits = |text: &str| !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit());
    let compact: String = part.chars().filter(|c| *c != '-').collect();
    if compact.len() >= 16 && hex(&compact) {
        return true;
    }
    for separator in [':', '_', '-'] {
        let parts: Vec<&str> = part.split(separator).collect();
        // Six pairs, also after `dev_` or before `/service`.
        if parts
            .windows(6)
            .any(|six| six.iter().all(|pair| pair.len() == 2 && hex(pair)))
        {
            return true;
        }
    }
    let four: Vec<&str> = part.split(':').next().unwrap_or(part).split('.').collect();
    let version4 = four.len() == 4 && four.iter().all(|n| digits(n) && n.len() <= 3);
    let groups: Vec<&str> = part.split(':').collect();
    let version6 = groups.len() > 3
        && groups
            .iter()
            .all(|group| group.is_empty() || (group.len() <= 4 && hex(group)));
    version4 || version6
}

/// Seven digits or more, however they are grouped.
fn numbers(line: &str) -> String {
    pieces(line, |c| c.is_ascii_digit() || " +-().".contains(c))
        .map(|(token, piece)| {
            if token && piece.bytes().filter(u8::is_ascii_digit).count() >= 7 {
                let core = piece.trim();
                piece.replacen(core, "(number)", 1)
            } else {
                piece.to_owned()
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_looks_private_goes_and_the_rest_stays() {
        let words = Words::default();
        for (line, expected) in [
            ("connected to 'Home Net 5'", "connected to '…'"),
            ("the modem isn't there", "the modem isn't there"),
            ("name=\"Ann\\'s\" pid=1234", "name=\"…\" pid=1234"),
            ("unfinished \"Ann", "unfinished \"…"),
            ("call from +1 (555) 010-0123.", "call from (number)"),
            ("49 170 1234567 rang", "(number) rang"),
            (
                "frame 480x854 at 60.0 took 12.5 ms",
                "frame 480x854 at 60.0 took 12.5 ms",
            ),
            (
                "see https://example.org/a?b=c now",
                "see https://(address)=c now",
            ),
            ("mail ann@example.org", "mail (address)"),
            ("peer 192.168.1.20:443 gone", "peer (id) gone"),
            ("fe80::1c2a:ff:fe00:1 up", "(id) up"),
            (
                "/org/bluez/hci0/dev_AA_BB_CC_00_11_22/player0",
                "/org/bluez/hci0/(id)/player0",
            ),
            ("6ba7b810-9dad-11d1-80b4-00c04fd430c8: gone", "(id): gone"),
            ("card1-DSI-1 at 12:34:56", "card1-DSI-1 at 12:34:56"),
        ] {
            assert_eq!(words.clean(line), expected, "{line}");
        }
    }

    #[test]
    fn known_words_go_in_any_case_and_only_whole() {
        let mut words = Words::default();
        words.add_name("Jörg Ei Land");
        words.add("CaféNet");
        words.add("user");
        assert_eq!(
            words.clean("JÖRG land joined cafénet on Iceland, user ei"),
            "(private) (private) joined (private) on Iceland, user ei"
        );
        assert_eq!(words.clean("jörg ei land"), "(private)");
    }
}
