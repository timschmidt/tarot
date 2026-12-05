//! The address book: people, their numbers and addresses.
use crate::{
    kit::{self, App, Command, Glyph, Header, Identity, Row, Tone},
    tel::{
        contacts::{Book, Contact},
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
}

impl Contacts {
    /// `open` may name a file of cards to take in.
    pub fn new(open: Option<String>) -> Self {
        let mut book = Book::load();
        let mut page = Page::List;
        if let Some(path) = open {
            match std::fs::read_to_string(&path)
                .map_err(anyhow::Error::from)
                .and_then(|text| book.import(&text))
            {
                Ok(count) => eprintln!("Took in {count} contacts from {path}"),
                Err(error) => eprintln!("Cannot read {path}: {error:#}"),
            }
            page = Page::List;
        }
        Self {
            book,
            page,
            search: String::new(),
            removing: None,
        }
    }

    fn start(&self, program: &str, argument: &str) {
        if let Err(error) = std::process::Command::new(program).arg(argument).spawn() {
            eprintln!("Cannot start {program}: {error}");
        }
    }

    fn list(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("search")
            .frame(egui::Frame::NONE.fill(kit::PAGE))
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
                let mut email = person.emails.first().cloned().unwrap_or_default();
                kit::field(ui, &mut email, "Email", None);
                person.emails = if email.trim().is_empty() {
                    Vec::new()
                } else {
                    vec![email]
                };
                kit::field(ui, &mut person.note, "Note", None);
                let numbers_ok = person
                    .numbers
                    .iter()
                    .all(|(number, _)| dialable(number).is_some());
                let ready = !person.name.trim().is_empty() && numbers_ok;
                if !numbers_ok {
                    ui.label(
                        egui::RichText::new("A number has letters in it.")
                            .color(tarot_ui::theme::DESTRUCTIVE),
                    );
                }
                ui.add_enabled_ui(ready, |ui| {
                    if kit::button(ui, "Save", Tone::Go).clicked() {
                        person.name = person.name.trim().to_owned();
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
                if kit::footer(ctx, &[Command::new(Glyph::Plus, "Add a contact")]) == Some(0) {
                    Page::Edit(Contact {
                        numbers: vec![(String::new(), "Mobile".into())],
                        ..Contact::default()
                    })
                } else {
                    self.list(ctx);
                    // The list may have opened a person.
                    std::mem::replace(&mut self.page, Page::List)
                }
            }
            Page::Person(file) => self.person(ctx, &file).unwrap_or(Page::List),
            Page::Edit(person) => self.edit(ctx, person),
        };
    }
}
