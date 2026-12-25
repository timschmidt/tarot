//! The address book: one vCard file per person in the user's contacts folder, which
//! other programs can read and write as well.
use anyhow::{Context, Result, bail};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Contact {
    /// The file's name, without its folder. In a file of several cards, the card's
    /// place comes first: `1/family.vcf`.
    pub file: String,
    pub name: String,
    /// Each number with what kind it is, such as "Mobile".
    pub numbers: Vec<(String, String)>,
    pub emails: Vec<String>,
    pub note: String,
    /// The card's other lines, such as a photo or a birthday, kept as they are.
    pub other: Vec<String>,
    /// The name as the card had it, whole and in its parts, for as long as it is
    /// not changed.
    pub parts: Option<(String, String)>,
}

/// What an import did.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Imported {
    pub added: usize,
    /// In the book before, and had something new on the card.
    pub completed: usize,
    /// In the book before, with nothing new.
    pub known: usize,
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
            // Quoted-printable text of version 2.1 goes on after a final "=".
            _ if lines
                .last()
                .is_some_and(|last| quoted(last) && last.ends_with('=')) =>
            {
                let last = lines.last_mut().unwrap();
                last.pop();
                last.push_str(line);
            }
            _ => lines.push(line.to_owned()),
        }
    }
    lines
}

/// Whether a line's value is in quoted-printable, as phones wrote names in 2.1.
fn quoted(line: &str) -> bool {
    line.split_once(':')
        .is_some_and(|(key, _)| key.to_uppercase().contains("QUOTED-PRINTABLE"))
}

fn unquote(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut plain = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        let coded = (bytes[at] == b'=')
            .then(|| bytes.get(at + 1..at + 3))
            .flatten()
            .and_then(|pair| std::str::from_utf8(pair).ok())
            .and_then(|pair| u8::from_str_radix(pair, 16).ok());
        plain.push(coded.unwrap_or(bytes[at]));
        at += if coded.is_some() { 3 } else { 1 };
    }
    String::from_utf8_lossy(&plain).into_owned()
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
    let mut parts = String::new();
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
                parts.clear();
            }
            "END" if value.eq_ignore_ascii_case("VCARD") => {
                if let Some(mut done) = person.take() {
                    if done.name.is_empty() {
                        done.name = structured.clone();
                    }
                    if !parts.is_empty() {
                        done.parts = Some((done.name.clone(), std::mem::take(&mut parts)));
                    }
                    if !done.name.is_empty() || !done.numbers.is_empty() {
                        people.push(done);
                    }
                }
            }
            _ => {
                let Some(person) = &mut person else { continue };
                let decoded = quoted(&line).then(|| unquote(value));
                let value = decoded.as_deref().unwrap_or(value).trim();
                match name.as_str() {
                    "FN" => person.name = unescape(value),
                    "N" => {
                        value.clone_into(&mut parts);
                        let pieces: Vec<String> = value.split(';').map(unescape).collect();
                        let given = [pieces.get(1), pieces.first()];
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
                    "VERSION" | "PRODID" | "REV" => {}
                    _ => person.other.push(line.clone()),
                }
            }
        }
    }
    people
}

/// Write a line as vCard wants long ones: in pieces, each after the first with a space.
fn fold(text: &mut String, line: &str) {
    let mut room = 75;
    for character in line.chars() {
        if character.len_utf8() > room {
            text.push_str("\r\n ");
            room = 74;
        }
        room -= character.len_utf8();
        text.push(character);
    }
    text.push_str("\r\n");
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
    let parts = match &person.parts {
        Some((name, parts)) if *name == person.name => parts.replace('\n', "\\n"),
        _ => format!(";{};;;", escape(&person.name)),
    };
    fold(&mut text, &format!("FN:{}", escape(&person.name)));
    fold(&mut text, &format!("N:{parts}"));
    for (number, kind) in &person.numbers {
        let kind = match kind.as_str() {
            "Mobile" => "CELL",
            "Home" => "HOME",
            "Work" => "WORK",
            "Fax" => "FAX",
            _ => "VOICE",
        };
        text += &format!("TEL;TYPE={kind}:{}\r\n", escape(number));
    }
    for email in &person.emails {
        fold(&mut text, &format!("EMAIL:{}", escape(email)));
    }
    if !person.note.is_empty() {
        fold(&mut text, &format!("NOTE:{}", escape(&person.note)));
    }
    for line in &person.other {
        fold(&mut text, line);
    }
    text + "END:VCARD\r\n"
}

/// The place and the file of someone in a file of several cards.
fn shared(file: &str) -> Option<(usize, &str)> {
    let (place, file) = file.split_once('/')?;
    Some((place.parse().ok()?, file))
}

/// The people of one file, each with a name of their own to be found by.
fn people_of(folder: &Path, file: &str) -> Vec<Contact> {
    let text = fs::read(folder.join(file)).unwrap_or_default();
    let mut people = parse(&String::from_utf8_lossy(&text), file);
    if people.len() > 1 {
        for (place, person) in people.iter_mut().enumerate() {
            person.file = format!("{place}/{file}");
        }
    }
    people
}

/// Where Tarot's apps keep what they have, such as `tarot-contacts`.
pub fn data_folder() -> PathBuf {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_default();
    std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .unwrap_or_else(|| home.join(".local/share"))
}

/// The files of an address book, each with what tells whether it changed.
pub fn files(folder: &Path) -> impl Iterator<Item = (String, fs::Metadata)> {
    let folder = folder.to_owned();
    let entries = fs::read_dir(&folder).into_iter().flatten().flatten();
    entries.take(20_000).filter_map(move |entry| {
        let name = entry.file_name().to_string_lossy().into_owned();
        let about = fs::metadata(folder.join(&name)).ok()?;
        let good = about.is_file() && about.len() < 2 << 20;
        (good && name.to_lowercase().ends_with(".vcf")).then_some((name, about))
    })
}

/// Everyone in an address book, one file at a time.
pub fn everyone(folder: &Path) -> impl Iterator<Item = Contact> {
    files(folder).flat_map(move |(file, _)| people_of(folder, &file))
}

impl Book {
    /// The user's address book, as Tarot's Contacts app keeps it.
    pub fn load() -> Self {
        Self::at(data_folder().join("tarot-contacts/cards"))
    }

    pub fn at(folder: PathBuf) -> Self {
        // Half-written by a program that was stopped in `write_whole`.
        for entry in fs::read_dir(&folder).into_iter().flatten().flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let writer = name.rsplit_once(".part").map(|(_, pid)| pid.parse::<u32>());
            if let Some(Ok(pid)) = writer
                && !Path::new(&format!("/proc/{pid}")).exists()
            {
                let _ = fs::remove_file(entry.path());
            }
        }
        let mut people: Vec<Contact> = everyone(&folder).collect();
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
    /// The others in a file of several cards stay as they are.
    pub fn save(&mut self, mut person: Contact) -> Result<String> {
        if let Some((place, _)) = shared(&person.file) {
            let file = person.file.clone();
            self.change_shared(&file, |people| people[place] = person)?;
            return Ok(file);
        }
        if person.file.is_empty() {
            let stamp = jiff::Timestamp::now().as_nanosecond();
            // Many people saved at once, as in an import, may share a clock tick.
            person.file = (0_u32..)
                .map(|more| format!("{:x}.vcf", stamp + i128::from(more)))
                .find(|file| !self.folder.join(file).exists())
                .expect("a free name");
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
        if let Some((place, _)) = shared(file) {
            return self.change_shared(file, |people| drop(people.remove(place)));
        }
        fs::remove_file(self.folder.join(file))?;
        self.people.retain(|person| person.file != file);
        Ok(())
    }

    /// Change one person in a file of several cards, as the file is now.
    fn change_shared(&mut self, id: &str, change: impl FnOnce(&mut Vec<Contact>)) -> Result<()> {
        let (place, file) = shared(id).context("Not a file of several cards")?;
        let mut people = people_of(&self.folder, file);
        let known = self.people.iter().find(|person| person.file == id);
        // Another program may have written the file since it was read.
        if people.get(place).is_none() || people.get(place) != known {
            bail!("The address book was changed by another program. Open it again.");
        }
        change(&mut people);
        let cards: String = people.iter().map(card).collect();
        write_whole(&self.folder.join(file), cards.as_bytes())?;
        self.people
            .retain(|person| shared(&person.file).is_none_or(|(_, own)| own != file));
        self.people.extend(people_of(&self.folder, file));
        self.people.sort_by_key(|person| person.name.to_lowercase());
        Ok(())
    }

    /// Someone in the book who is the person on a card: the same name, and a number
    /// or address in common, or neither of them any.
    fn twin(&self, card: &Contact) -> Option<&Contact> {
        self.people.iter().find(|own| {
            let bare = |person: &Contact| person.numbers.is_empty() && person.emails.is_empty();
            let number = |(number, _): &(String, String)| {
                own.numbers
                    .iter()
                    .any(|(other, _)| crate::same_number(number, other))
            };
            let email = |email: &String| {
                own.emails
                    .iter()
                    .any(|other| other.eq_ignore_ascii_case(email))
            };
            own.name.trim().to_lowercase() == card.name.trim().to_lowercase()
                && (card.numbers.iter().any(number)
                    || card.emails.iter().any(email)
                    || (bare(own) && bare(card)))
        })
    }

    /// Take in a file of cards from elsewhere, such as an old phone's export. People
    /// who are in the book already get what is new on their card.
    pub fn import(&mut self, text: &str) -> Result<Imported> {
        let mut done = Imported::default();
        for card in parse(text, "") {
            let Some(own) = self.twin(&card) else {
                self.save(card)?;
                done.added += 1;
                continue;
            };
            let mut merged = own.clone();
            for (number, kind) in card.numbers {
                if !merged
                    .numbers
                    .iter()
                    .any(|(other, _)| crate::same_number(&number, other))
                {
                    merged.numbers.push((number, kind));
                }
            }
            for email in card.emails {
                if !merged
                    .emails
                    .iter()
                    .any(|other| other.eq_ignore_ascii_case(&email))
                {
                    merged.emails.push(email);
                }
            }
            if merged.note.is_empty() {
                merged.note = card.note;
            }
            for line in card.other {
                let key = |line: &str| line.split([':', ';']).next().map(str::to_uppercase);
                if !merged.other.iter().any(|own| key(own) == key(&line)) {
                    merged.other.push(line);
                }
            }
            if merged == *own {
                done.known += 1;
            } else {
                self.save(merged)?;
                done.completed += 1;
            }
        }
        Ok(done)
    }

    /// Everyone, as one file of cards for another phone or program.
    pub fn export(&self) -> String {
        self.people.iter().map(card).collect()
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
            Imported {
                added: 2,
                ..Imported::default()
            }
        );
        let file = book.people[0].file.clone();
        book.remove(&file).unwrap();
        assert_eq!(Book::at(room.path().join("cards")).people.len(), 2);
    }

    #[test]
    fn taking_a_file_in_twice_changes_nothing_and_new_numbers_are_added() {
        let room = tempfile::tempdir().unwrap();
        let mut book = Book::at(room.path().to_owned());
        let file =
            "BEGIN:VCARD\nFN:Mara\nTEL:5550109999\nEND:VCARD\nBEGIN:VCARD\nFN:Ann\nEND:VCARD\n";
        assert_eq!(book.import(file).unwrap().added, 2);
        assert_eq!(book.import(file).unwrap().known, 2);
        let newer = "BEGIN:VCARD\nFN:mara\nTEL:+1 555 010 9999\nTEL;CELL:5550100001\nEMAIL:m@example.org\nEND:VCARD\n";
        assert_eq!(book.import(newer).unwrap().completed, 1);
        // The same name with another number may be someone else.
        let other = "BEGIN:VCARD\nFN:Mara\nTEL:5550107777\nEND:VCARD\n";
        assert_eq!(book.import(other).unwrap().added, 1);
        let book = Book::at(room.path().to_owned());
        assert_eq!(book.people.len(), 3);
        assert_eq!(book.named("5550100001").unwrap().numbers.len(), 2);
        assert_eq!(parse(&book.export(), "").len(), 3);
    }

    #[test]
    fn one_person_in_a_file_of_several_is_changed_and_removed_alone() {
        let room = tempfile::tempdir().unwrap();
        let photo = "A".repeat(300);
        let file = format!(
            "BEGIN:VCARD\nN:Ellis;Mara;;Dr;\nFN:Mara Ellis\nTEL:1\nPHOTO;ENCODING=b:{photo}\nEND:VCARD\nBEGIN:VCARD\nFN:Jun\nTEL:2\nEND:VCARD\n"
        );
        fs::write(room.path().join("family.vcf"), file).unwrap();
        let mut book = Book::at(room.path().to_owned());
        let mut jun = book.named("2").unwrap().clone();
        jun.note = "new".into();
        book.save(jun).unwrap();
        let book_again = Book::at(room.path().to_owned());
        assert_eq!(book_again.people, book.people);
        assert_eq!(book.named("2").unwrap().note, "new");
        let mara = book.named("1").unwrap().clone();
        assert_eq!(mara.other, [format!("PHOTO;ENCODING=b:{photo}")]);
        assert!(card(&mara).contains("N:Ellis;Mara;;Dr;\r\n"));
        // Someone else's change is not written over.
        let path = room.path().join("family.vcf");
        let kept = fs::read_to_string(&path).unwrap();
        fs::write(&path, kept.replace("FN:Mara Ellis", "FN:Mara E")).unwrap();
        assert!(book.remove(&mara.file).is_err());
        let mut book = Book::at(room.path().to_owned());
        let file = book.named("1").unwrap().file.clone();
        book.remove(&file).unwrap();
        assert_eq!(book.people.len(), 1);
        // Alone in it now, and found by the file's own name.
        assert_eq!(book.people[0].file, "family.vcf");
        book.remove("family.vcf").unwrap();
        assert!(Book::at(room.path().to_owned()).people.is_empty());
    }

    #[test]
    fn names_in_quoted_printable_are_read() {
        let text = "BEGIN:VCARD\nN;CHARSET=UTF-8;ENCODING=QUOTED-PRINTABLE:=C3=89mile;Zo=\n=C3=AB;;;\nTEL:1\nEND:VCARD\n";
        assert_eq!(parse(text, "")[0].name, "Zoë Émile");
        assert_eq!(unquote("a=ZZ=4"), "a=ZZ=4");
    }
}
