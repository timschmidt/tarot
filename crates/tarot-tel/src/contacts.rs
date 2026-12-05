//! The address book: one vCard file per person in the user's contacts folder, which
//! other programs can read and write as well.
use anyhow::{Context, Result};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Contact {
    /// The file's name, without its folder.
    pub file: String,
    pub name: String,
    /// Each number with what kind it is, such as "Mobile".
    pub numbers: Vec<(String, String)>,
    pub emails: Vec<String>,
    pub note: String,
}

pub struct Book {
    folder: PathBuf,
    pub people: Vec<Contact>,
}

/// vCard folds long lines; a line that starts with a space continues the last.
fn unfold(text: &str) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for line in text.lines() {
        match line.strip_prefix([' ', '\t']) {
            Some(rest) if !lines.is_empty() => lines.last_mut().unwrap().push_str(rest),
            _ => lines.push(line.trim_end_matches('\r').to_owned()),
        }
    }
    lines
}

fn unescape(value: &str) -> String {
    let mut text = String::new();
    let mut characters = value.chars();
    while let Some(character) = characters.next() {
        if character == '\\' {
            match characters.next() {
                Some('n' | 'N') => text.push('\n'),
                Some(other) => text.push(other),
                None => {}
            }
        } else {
            text.push(character);
        }
    }
    text
}

fn escape(value: &str) -> String {
    value
        .replace('\\', "\\\\")
        .replace('\n', "\\n")
        .replace(',', "\\,")
        .replace(';', "\\;")
}

fn kind_of(parameters: &str) -> String {
    let upper = parameters.to_uppercase();
    let kinds = [
        ("CELL", "Mobile"),
        ("HOME", "Home"),
        ("WORK", "Work"),
        ("FAX", "Fax"),
    ];
    kinds
        .iter()
        .find(|(key, _)| upper.contains(key))
        .map_or("Phone", |(_, kind)| kind)
        .to_owned()
}

/// Every card in a file. Only the fields that a phone needs are kept.
pub fn parse(text: &str, file: &str) -> Vec<Contact> {
    let mut people = Vec::new();
    let mut person: Option<Contact> = None;
    let mut structured = String::new();
    for line in unfold(text) {
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        let (name, parameters) = key.split_once(';').unwrap_or((key, ""));
        // Fields may carry a group prefix such as "item1.TEL".
        let name = name.rsplit('.').next().unwrap_or(name).to_uppercase();
        match name.as_str() {
            "BEGIN" if value.eq_ignore_ascii_case("VCARD") => {
                person = Some(Contact {
                    file: file.into(),
                    ..Contact::default()
                });
                structured.clear();
            }
            "END" if value.eq_ignore_ascii_case("VCARD") => {
                if let Some(mut done) = person.take() {
                    if done.name.is_empty() {
                        done.name = structured.clone();
                    }
                    if !done.name.is_empty() || !done.numbers.is_empty() {
                        people.push(done);
                    }
                }
            }
            _ => {
                let Some(person) = &mut person else { continue };
                let value = value.trim();
                match name.as_str() {
                    "FN" => person.name = unescape(value),
                    "N" => {
                        let parts: Vec<String> = value.split(';').map(unescape).collect();
                        let given = [parts.get(1), parts.first()];
                        structured = given
                            .into_iter()
                            .flatten()
                            .filter(|part| !part.is_empty())
                            .cloned()
                            .collect::<Vec<_>>()
                            .join(" ");
                    }
                    "TEL" => {
                        let number = unescape(value.trim_start_matches("tel:"));
                        if crate::dialable(&number).is_some() {
                            person.numbers.push((number, kind_of(parameters)));
                        }
                    }
                    "EMAIL" => person.emails.push(unescape(value)),
                    "NOTE" => person.note = unescape(value),
                    _ => {}
                }
            }
        }
    }
    people
}

/// Replace a file at once: after a crash it is the old one or the new one.
fn write_whole(path: &Path, contents: &[u8]) -> Result<()> {
    let part = path.with_extension(format!("part{}", std::process::id()));
    let written = (|| {
        let mut file = fs::File::create(&part)?;
        file.write_all(contents)?;
        file.sync_all()?;
        fs::rename(&part, path)
    })();
    if written.is_err() {
        let _ = fs::remove_file(&part);
    }
    written.with_context(|| format!("Cannot write {}", path.display()))
}

pub fn card(person: &Contact) -> String {
    let mut text = String::from("BEGIN:VCARD\r\nVERSION:3.0\r\n");
    text += &format!(
        "FN:{}\r\nN:;{};;;\r\n",
        escape(&person.name),
        escape(&person.name)
    );
    for (number, kind) in &person.numbers {
        let kind = match kind.as_str() {
            "Mobile" => "CELL",
            "Home" => "HOME",
            "Work" => "WORK",
            _ => "VOICE",
        };
        text += &format!("TEL;TYPE={kind}:{}\r\n", escape(number));
    }
    for email in &person.emails {
        text += &format!("EMAIL:{}\r\n", escape(email));
    }
    if !person.note.is_empty() {
        text += &format!("NOTE:{}\r\n", escape(&person.note));
    }
    text + "END:VCARD\r\n"
}

impl Book {
    /// The user's address book, as Tarot's Contacts app keeps it.
    pub fn load() -> Self {
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_default();
        let data = std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
            .unwrap_or_else(|| home.join(".local/share"));
        Self::at(data.join("tarot-contacts/cards"))
    }

    pub fn at(folder: PathBuf) -> Self {
        let mut people = Vec::new();
        let files = fs::read_dir(&folder).into_iter().flatten().flatten();
        for entry in files.take(20_000) {
            let name = entry.file_name().to_string_lossy().into_owned();
            let small = entry.metadata().is_ok_and(|about| about.len() < 2 << 20);
            if name.to_lowercase().ends_with(".vcf") && small {
                let text = fs::read(entry.path()).unwrap_or_default();
                people.extend(parse(&String::from_utf8_lossy(&text), &name));
            }
        }
        people.sort_by_key(|person: &Contact| person.name.to_lowercase());
        Self { folder, people }
    }

    /// Who has this number.
    pub fn named(&self, number: &str) -> Option<&Contact> {
        self.people.iter().find(|person| {
            person
                .numbers
                .iter()
                .any(|(own, _)| crate::same_number(own, number))
        })
    }

    /// The person's name, or the number in groups.
    pub fn say(&self, number: &str) -> String {
        self.named(number)
            .map_or_else(|| crate::readable(number), |person| person.name.clone())
    }

    /// Write a person's card. Returns its file's name, which a new person gets here.
    pub fn save(&mut self, mut person: Contact) -> Result<String> {
        if person.file.is_empty() {
            let stamp = jiff::Timestamp::now().as_nanosecond();
            person.file = format!("{stamp:x}.vcf");
        }
        fs::create_dir_all(&self.folder)?;
        write_whole(&self.folder.join(&person.file), card(&person).as_bytes())?;
        self.people.retain(|other| other.file != person.file);
        let file = person.file.clone();
        self.people.push(person);
        self.people.sort_by_key(|person| person.name.to_lowercase());
        Ok(file)
    }

    pub fn remove(&mut self, file: &str) -> Result<()> {
        // Every card of a shared file would go; only one-card files are removed.
        if self
            .people
            .iter()
            .filter(|person| person.file == file)
            .count()
            == 1
        {
            fs::remove_file(self.folder.join(file))?;
            self.people.retain(|person| person.file != file);
        }
        Ok(())
    }

    /// Take in a file of cards from elsewhere, such as an old phone's export.
    pub fn import(&mut self, text: &str) -> Result<usize> {
        let people = parse(text, "");
        for person in &people {
            self.save(Contact {
                file: String::new(),
                ..person.clone()
            })?;
        }
        Ok(people.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cards_from_other_phones_are_read() {
        let text = "BEGIN:VCARD\r\nVERSION:2.1\r\nN:Ellis;Mara;;;\r\nTEL;CELL;PREF:+1 555 010 9999\r\nitem1.TEL;type=WORK:020\r\n  7946 0958\r\nEMAIL;INTERNET:mara@example.org\r\nNOTE:Tea\\, maps\\nand walks\r\nPHOTO;ENCODING=b:AAAA\r\nEND:VCARD\r\nBEGIN:VCARD\r\nFN:Jun Park\r\nTEL:not a number\r\nEND:VCARD\r\nBEGIN:VCARD\r\nEND:VCARD\r\n";
        let people = parse(text, "a.vcf");
        assert_eq!(people.len(), 2);
        let mara = &people[0];
        assert_eq!(mara.name, "Mara Ellis");
        assert_eq!(
            mara.numbers,
            [
                ("+1 555 010 9999".into(), "Mobile".into()),
                ("020 7946 0958".into(), "Work".into())
            ]
        );
        assert_eq!(
            (mara.emails[0].as_str(), mara.note.as_str()),
            ("mara@example.org", "Tea, maps\nand walks")
        );
        assert!(people[1].numbers.is_empty());
        assert_eq!(parse(&card(mara), "b.vcf")[0].numbers, mara.numbers);
    }

    #[test]
    fn the_book_finds_people_by_any_way_of_writing_their_number() {
        let room = tempfile::tempdir().unwrap();
        let mut book = Book::at(room.path().join("cards"));
        let person = Contact {
            name: "Mara".into(),
            numbers: vec![("(555) 010-9999".into(), "Mobile".into())],
            ..Contact::default()
        };
        book.save(person).unwrap();
        let mut book = Book::at(room.path().join("cards"));
        assert_eq!(book.say("+15550109999"), "Mara");
        assert_eq!(book.say("+15550100000"), "+1 555 010 0000");
        assert_eq!(
            book.import("BEGIN:VCARD\nFN:Jun\nTEL:1\nEND:VCARD\nBEGIN:VCARD\nFN:Ann\nEND:VCARD")
                .unwrap(),
            2
        );
        let file = book.people[0].file.clone();
        book.remove(&file).unwrap();
        assert_eq!(Book::at(room.path().join("cards")).people.len(), 2);
    }
}
