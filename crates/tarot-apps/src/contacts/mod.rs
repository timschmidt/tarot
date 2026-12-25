//! The address book: people, their numbers and addresses.
use crate::{
    kit::{self, App, Command, Glyph, Header, Identity, Row, Tone},
    tel::{
        contacts::{Book, Contact, Imported},
        dialable, readable,
    },
};
use eframe::egui;

pub static IDENTITY: Identity = Identity {
    id: "org.tarot.Contacts",
    name: "Contacts",
    icon: include_str!("../../../../docs/Tarot_Design_Packet/icons/contacts.svg"),
};

const KINDS: [&str; 4] = ["Mobile", "Home", "Work", "Phone"];

enum Page {
    List,
    Person(String),
    Edit(Contact),
}

pub struct Contacts {
    book: Book,
    page: Page,
    search: String,
    removing: Option<String>,
    /// What to say in the first frame, about a file that was opened.
    news: Option<String>,
}

/// What taking in a file did, in words.
fn told(done: Imported) -> String {
    let people = |count: usize| {
        if count == 1 {
            "1 person".to_owned()
        } else {
            format!("{count} people")
        }
    };
    match (done.added, done.completed, done.known) {
        (0, 0, 0) => "There is nobody in this file".into(),
        (0, 0, known) => format!("{} already here, nothing new", people(known)),
        (added, 0, _) => format!("Added {}", people(added)),
        (0, completed, _) => format!("Completed {}", people(completed)),
        (added, completed, _) => format!("Added {}, completed {completed}", people(added)),
    }
}

/// A new card, with what is known of it: a number, or else a name.
fn begun(text: &str) -> Contact {
    let number = dialable(text).unwrap_or_default();
    Contact {
        name: if number.is_empty() {
            text.trim().to_owned()
        } else {
            String::new()
        },
        numbers: vec![(number, "Mobile".into())],
        ..Contact::default()
    }
}

impl Contacts {
    /// `open` may name a file of cards to take in; `start` is a name or a number to
    /// begin a new card with.
    pub fn new(open: Option<String>, start: Option<String>) -> Self {
        let mut book = Book::load();
        let news = open.map(|path| {
            // Old phones write their own encodings; only names suffer then.
            let read = std::fs::read(&path)
                .map_err(anyhow::Error::from)
                .and_then(|text| book.import(&String::from_utf8_lossy(&text)));
            match read {
                Ok(done) => told(done),
                Err(error) => format!("Cannot read the file: {error:#}"),
            }
        });
        Self {
            book,
            page: start.map_or(Page::List, |text| Page::Edit(begun(&text))),
            search: String::new(),
            removing: None,
            news,
        }
    }

    fn start(&self, program: &str, argument: &str) {
        if let Err(error) = std::process::Command::new(program).arg(argument).spawn() {
            eprintln!("Cannot start {program}: {error}");
        }
    }

    /// Write everyone to one file among the person's documents. Says what happened.
    fn export(&self) -> String {
        let folder = kit::user_folder("XDG_DOCUMENTS_DIR", "Documents");
        let day = jiff::Zoned::now().strftime("%Y-%m-%d").to_string();
        let path = folder.join(format!("Contacts {day}.vcf"));
        let written = std::fs::create_dir_all(&folder)
            .map_err(anyhow::Error::from)
            .and_then(|()| kit::write_whole(&path, self.book.export().as_bytes()));
        match written {
            Ok(()) => format!("Saved as {}", path.display()),
            Err(error) => format!("Not saved: {error:#}"),
        }
    }

    fn list(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("search")
            .frame(egui::Frame::NONE.fill(kit::roles().page))
            .show(ctx, |ui| {
                kit::inset(ui, |ui| {
                    kit::field(ui, &mut self.search, "Search contacts", Some(Glyph::Search))
                });
            });
        let words = self.search.to_lowercase();
        let found: Vec<Contact> = self
            .book
            .people
            .iter()
            .filter(|person| {
                person.name.to_lowercase().contains(&words)
                    || person
                        .numbers
                        .iter()
                        .any(|(number, _)| !words.is_empty() && number.contains(&words))
            })
            .cloned()
            .collect();
        if self.book.people.is_empty() {
            kit::page(ctx, |ui| {
                kit::empty(
                    ui,
                    Glyph::Person,
                    "No contacts yet",
                    "Add someone with the plus below, or open a .vcf file from another phone.",
                )
            });
            return;
        }
        kit::scroll(ctx, "people", |ui| {
            let mut letter = None;
            for person in &found {
                let first = person
                    .name
                    .chars()
                    .next()
                    .map(|first| first.to_uppercase().to_string());
                if first != letter {
                    letter = first.clone();
                    kit::section(ui, &first.unwrap_or_default());
                }
                let number = person
                    .numbers
                    .first()
                    .map(|(number, _)| readable(number))
                    .unwrap_or_default();
                if Row::new(&person.name)
                    .subtitle(&number)
                    .glyph(Glyph::Person)
                    .show(ui, &person.file)
                    .opened
                {
                    self.page = Page::Person(person.file.clone());
                }
            }
        });
    }

    fn person(&mut self, ctx: &egui::Context, file: &str) -> Option<Page> {
        let person = self
            .book
            .people
            .iter()
            .find(|person| person.file == file)?
            .clone();
        let mut next = None;
        kit::scroll(ctx, file, |ui| {
            for (at, (number, kind)) in person.numbers.iter().enumerate() {
                let shown = readable(number);
                let touch = Row::new(&shown)
                    .subtitle(kind)
                    .glyph(Glyph::Phone)
                    .command(Glyph::Message, "Write")
                    .show(ui, ("number", at));
                if touch.opened {
                    self.start("tarot-phone", number);
                }
                if touch.command {
                    self.start("tarot-messages", number);
                }
            }
            for (at, email) in person.emails.iter().enumerate() {
                if Row::new(email)
                    .subtitle("Email")
                    .glyph(Glyph::Message)
                    .show(ui, ("email", at))
                    .opened
                {
                    self.start("xdg-open", &format!("mailto:{email}"));
                }
            }
            if !person.note.is_empty() {
                kit::inset(ui, |ui| {
                    ui.label(egui::RichText::new(&person.note).size(15.0))
                });
            }
        });
        let commands = [
            Command::new(Glyph::Pencil, "Change"),
            Command::new(Glyph::Trash, "Delete"),
        ];
        match kit::footer(ctx, &commands) {
            Some(0) => next = Some(Page::Edit(person.clone())),
            Some(1) => self.removing = Some(person.file.clone()),
            _ => {}
        }
        if self.removing.as_deref() == Some(file) {
            match kit::confirm(ctx, &format!("Delete {}?", person.name), "", "Delete") {
                Some(true) => {
                    if let Err(error) = self.book.remove(file) {
                        kit::notice(ctx, format!("{error:#}"));
                    }
                    self.removing = None;
                    next = Some(Page::List);
                }
                Some(false) => self.removing = None,
                None => {}
            }
        }
        Some(next.unwrap_or(Page::Person(file.to_owned())))
    }

    fn edit(&mut self, ctx: &egui::Context, mut person: Contact) -> Page {
        let mut done = None;
        kit::scroll(ctx, "edit", |ui| {
            kit::inset(ui, |ui| {
                kit::field(ui, &mut person.name, "Name", None);
                let mut gone = None;
                for (at, (number, kind)) in person.numbers.iter_mut().enumerate() {
                    ui.push_id(at, |ui| {
                        kit::field(ui, number, "Number", Some(Glyph::Phone));
                        let choices: Vec<(&str, &str)> =
                            KINDS.iter().map(|kind| (*kind, *kind)).collect();
                        let mut chosen = KINDS
                            .iter()
                            .copied()
                            .find(|choice| kind == choice)
                            .unwrap_or("Phone");
                        kit::tabs_inline(ui, &choices, &mut chosen);
                        *kind = chosen.into();
                        if kit::button(ui, "Remove this number", Tone::Plain).clicked() {
                            gone = Some(at);
                        }
                        ui.add_space(6.0);
                    });
                }
                if let Some(at) = gone {
                    person.numbers.remove(at);
                }
                if kit::button(ui, "Add a number", Tone::Plain).clicked() {
                    person.numbers.push((String::new(), "Mobile".into()));
                }
                // An empty one is there to write a first address in.
                if person.emails.is_empty() {
                    person.emails.push(String::new());
                }
                for (at, email) in person.emails.iter_mut().enumerate() {
                    ui.push_id(("email", at), |ui| kit::field(ui, email, "Email", None));
                }
                kit::field(ui, &mut person.note, "Note", None);
                let numbers_ok = person
                    .numbers
                    .iter()
                    .all(|(number, _)| number.trim().is_empty() || dialable(number).is_some());
                let ready = !person.name.trim().is_empty() && numbers_ok;
                if !numbers_ok {
                    ui.label(
                        egui::RichText::new("A number has letters in it.")
                            .color(kit::roles().destructive),
                    );
                }
                ui.add_enabled_ui(ready, |ui| {
                    if kit::button(ui, "Save", Tone::Go).clicked() {
                        person.name = person.name.trim().to_owned();
                        person.emails.retain(|email| !email.trim().is_empty());
                        person
                            .numbers
                            .retain(|(number, _)| !number.trim().is_empty());
                        done = Some(person.clone());
                    }
                });
            });
        });
        match done {
            Some(person) => match self.book.save(person) {
                Ok(file) => Page::Person(file),
                Err(error) => {
                    kit::notice(ctx, format!("{error:#}"));
                    Page::List
                }
            },
            None => Page::Edit(person),
        }
    }
}

impl App for Contacts {
    fn update(&mut self, ctx: &egui::Context, icon: egui::TextureId) {
        if let Some(news) = self.news.take() {
            kit::notice(ctx, news);
        }
        let title = match &self.page {
            Page::List => IDENTITY.name.to_owned(),
            Page::Person(file) => self
                .book
                .people
                .iter()
                .find(|person| &person.file == file)
                .map_or(String::new(), |person| person.name.clone()),
            Page::Edit(person) if person.file.is_empty() => "New contact".into(),
            Page::Edit(_) => "Change".into(),
        };
        let back = !matches!(self.page, Page::List);
        if kit::header(
            ctx,
            icon,
            &Header {
                title: &title,
                back,
                ..Header::default()
            },
        )
        .back
        {
            self.page = Page::List;
        }
        self.page = match std::mem::replace(&mut self.page, Page::List) {
            Page::List => {
                let commands = [
                    Command::new(Glyph::Plus, "Add a contact"),
                    Command::new(Glyph::Download, "Save all to a file")
                        .enabled(!self.book.people.is_empty()),
                ];
                match kit::footer(ctx, &commands) {
                    Some(0) => Page::Edit(begun("")),
                    Some(_) => {
                        kit::notice(ctx, self.export());
                        Page::List
                    }
                    None => {
                        self.list(ctx);
                        // The list may have opened a person.
                        std::mem::replace(&mut self.page, Page::List)
                    }
                }
            }
            Page::Person(file) => self.person(ctx, &file).unwrap_or(Page::List),
            Page::Edit(person) => self.edit(ctx, person),
        };
    }
}
