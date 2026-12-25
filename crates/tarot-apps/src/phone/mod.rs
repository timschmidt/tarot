//! Calls: dial, answer, and look back at who called.
mod call;
mod unlock;

use crate::{
    kit::{self, App, Glyph, Header, Identity, Row, Tone},
    tel::{
        contacts::Book,
        journal::{CallEntry, Journal},
        line::{Connection, Heard, Line, Wish},
        readable,
    },
};
use eframe::egui::{self, vec2};

pub static IDENTITY: Identity = Identity {
    id: "org.tarot.Phone",
    name: "Phone",
    icon: include_str!("../../../../docs/Tarot_Design_Packet/icons/phone.svg"),
};

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Keypad,
    Recent,
    People,
}

pub struct Phone {
    line: Connection,
    now: Line,
    book: Book,
    log: Journal,
    calls: Vec<CallEntry>,
    tab: Tab,
    number: String,
    /// The person whose numbers are shown.
    person: Option<String>,
    call: call::Screen,
    unlock: unlock::Form,
    /// Held so that the phone service knows the window is open.
    _name: Option<zbus::blocking::Connection>,
}

/// Letters under the digits, as on every phone.
const KEYS: [(&str, &str); 12] = [
    ("1", ""),
    ("2", "ABC"),
    ("3", "DEF"),
    ("4", "GHI"),
    ("5", "JKL"),
    ("6", "MNO"),
    ("7", "PQRS"),
    ("8", "TUV"),
    ("9", "WXYZ"),
    ("*", ""),
    ("0", "+"),
    ("#", ""),
];

impl Phone {
    pub fn new(ctx: &egui::Context, number: Option<String>) -> Self {
        let name = zbus::blocking::connection::Builder::session()
            .and_then(|builder| builder.name("org.tarot.Phone"))
            .and_then(|builder| builder.build())
            .ok();
        let mut log = Journal::calls();
        log.changed();
        Self {
            line: Connection::open(ctx),
            now: Line::default(),
            book: Book::load(),
            calls: log.read(),
            log,
            tab: Tab::Keypad,
            number: number.unwrap_or_default(),
            person: None,
            call: call::Screen::default(),
            unlock: unlock::Form::default(),
            _name: name,
        }
    }

    fn dial(&mut self, ctx: &egui::Context, number: &str) {
        if let Some(trouble) = &self.now.status.trouble {
            kit::notice(ctx, trouble.clone());
            return;
        }
        self.line.ask(Wish::Dial(number.to_owned()));
        self.number.clear();
    }

    fn keypad(&mut self, ctx: &egui::Context) {
        kit::page(ctx, |ui| {
            kit::inset(ui, |ui| {
                let shown = if self.number.is_empty() {
                    " ".to_owned()
                } else {
                    self.number.clone()
                };
                ui.vertical_centered(|ui| {
                    ui.label(egui::RichText::new(shown).size(30.0));
                    let name = self
                        .book
                        .named(&self.number)
                        .map(|person| person.name.clone());
                    ui.label(
                        egui::RichText::new(name.unwrap_or_default())
                            .size(15.0)
                            .color(kit::roles().page_muted),
                    );
                });
                let gap = 8.0;
                let width = (ui.available_width() - 2.0 * gap) / 3.0;
                let height = ((ui.available_height() - 4.0 * gap - 52.0) / 4.0).clamp(36.0, 60.0);
                for row in KEYS.chunks(3) {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = gap;
                        for (digit, letters) in row {
                            let label = if letters.is_empty() {
                                digit.to_string()
                            } else {
                                format!("{digit}  {letters}")
                            };
                            let response = kit::button_sized(
                                ui,
                                vec2(width, height),
                                None,
                                &label,
                                Tone::Plain,
                            );
                            kit::named(&response, digit);
                            if response.clicked() && self.number.len() < 40 {
                                self.number.push_str(digit);
                            }
                            // Holding 0 gives the + of international numbers.
                            if *digit == "0" && response.long_touched() {
                                self.number.pop();
                                self.number.push('+');
                            }
                        }
                    });
                }
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    let wide = vec2(width * 2.0 + gap, 52.0);
                    let ready = crate::tel::dialable(&self.number).is_some();
                    let call = ui.add_enabled_ui(ready, |ui| {
                        kit::button_sized(ui, wide, Some(Glyph::Phone), "Call", Tone::Go)
                    });
                    kit::named(&call.inner, "Call");
                    if call.inner.clicked() {
                        let number = self.number.clone();
                        self.dial(ui.ctx(), &number);
                    }
                    let back = kit::button_sized(
                        ui,
                        vec2(width, 52.0),
                        Some(Glyph::Backspace),
                        "",
                        Tone::Dark,
                    );
                    kit::named(&back, "Delete");
                    if back.clicked() {
                        self.number.pop();
                    }
                    if back.long_touched() {
                        self.number.clear();
                    }
                });
            });
        });
    }

    fn recent(&mut self, ctx: &egui::Context) {
        if self.calls.is_empty() {
            kit::page(ctx, |ui| {
                kit::empty(
                    ui,
                    Glyph::Clock,
                    "No calls yet",
                    "Calls you make and get are listed here.",
                )
            });
            return;
        }
        let now = jiff::Zoned::now();
        let calls: Vec<CallEntry> = self.calls.iter().rev().take(200).cloned().collect();
        kit::scroll(ctx, "recent", |ui| {
            for (at, entry) in calls.iter().enumerate() {
                let (glyph, kind) = match (entry.incoming, entry.missed) {
                    (_, true) => (Glyph::Missed, "Missed"),
                    (true, false) => (Glyph::Incoming, "Incoming"),
                    (false, false) => (Glyph::Outgoing, "Outgoing"),
                };
                let mut under = kind.to_owned();
                if entry.seconds > 0 {
                    under += &format!(" · {}", kit::clock(entry.seconds as f64));
                }
                let name = self.book.say(&entry.number);
                let when = kit::when(entry.at, &now);
                let row = Row::new(&name)
                    .subtitle(&under)
                    .detail(&when)
                    .glyph(glyph)
                    .warning(entry.missed)
                    .command(Glyph::Phone, "Call back");
                let touch = row.show(ui, at);
                if touch.command || touch.opened {
                    self.dial(ui.ctx(), &entry.number);
                }
            }
        });
    }

    fn people(&mut self, ctx: &egui::Context) {
        if let Some(file) = self.person.clone() {
            let Some(person) = self
                .book
                .people
                .iter()
                .find(|person| person.file == file)
                .cloned()
            else {
                self.person = None;
                return;
            };
            kit::scroll(ctx, &file, |ui| {
                kit::section(ui, &person.name);
                for (at, (number, kind)) in person.numbers.iter().enumerate() {
                    let shown = readable(number);
                    let row = Row::new(&shown).subtitle(kind).glyph(Glyph::Phone);
                    if row.show(ui, at).opened {
                        self.dial(ui.ctx(), number);
                    }
                }
            });
            return;
        }
        let people: Vec<_> = self
            .book
            .people
            .iter()
            .filter(|person| !person.numbers.is_empty())
            .cloned()
            .collect();
        if people.is_empty() {
            kit::page(ctx, |ui| {
                kit::empty(ui, Glyph::Person, "No contacts", "Add people in Contacts.")
            });
            return;
        }
        kit::scroll(ctx, "people", |ui| {
            for person in people {
                let first = person
                    .numbers
                    .first()
                    .map(|number| readable(&number.0))
                    .unwrap_or_default();
                let more = person.numbers.len() > 1;
                let row = Row::new(&person.name).subtitle(&first).glyph(Glyph::Person);
                if row.show(ui, &person.file).opened {
                    if more {
                        self.person = Some(person.file.clone());
                    } else if let Some((number, _)) = person.numbers.first() {
                        self.dial(ui.ctx(), number);
                    }
                }
            }
        });
    }
}

impl App for Phone {
    fn update(&mut self, ctx: &egui::Context, icon: egui::TextureId) {
        while let Some(heard) = self.line.tasks.poll() {
            match heard {
                Heard::Now(line) => self.now = line,
                Heard::Done(Err(error)) | Heard::Sent(Err(error)) => kit::notice(ctx, error),
                Heard::Unlocked(result) => self.unlock.answered(ctx, result),
                _ => {}
            }
        }
        if self.log.changed() {
            self.calls = self.log.read();
        }
        if self.now.calls.iter().any(|call| call.state.live()) {
            self.call.show(ctx, &self.now, &self.book, &self.line);
            ctx.request_repaint_after(std::time::Duration::from_millis(500));
            return;
        }
        let header = Header {
            title: IDENTITY.name,
            back: self.person.is_some(),
            ..Header::default()
        };
        if kit::header(ctx, icon, &header).back {
            self.person = None;
        }
        let tabs = [
            (Tab::Keypad, "Keypad"),
            (Tab::Recent, "Recent"),
            (Tab::People, "Contacts"),
        ];
        kit::tabs(ctx, &tabs, &mut self.tab);
        let status = &self.now.status;
        let line = match &status.trouble {
            Some(trouble) => trouble.clone(),
            None if status.operator.is_empty() => format!("Signal {}%", status.signal),
            None => format!("{} · signal {}%", status.operator, status.signal),
        };
        egui::TopBottomPanel::bottom("status")
            .exact_height(tarot_ui::theme::grow(26.0))
            .frame(egui::Frame::NONE.fill(kit::roles().page))
            .show(ctx, |ui| {
                ui.centered_and_justified(|ui| {
                    let line = egui::RichText::new(line)
                        .size(13.0)
                        .color(kit::roles().page_muted);
                    ui.add(egui::Label::new(line).truncate())
                });
            });
        match self.tab {
            Tab::Keypad => match self.now.status.lock {
                Some((lock, tries)) => self.unlock.show(ctx, lock, tries, &self.line),
                None => self.keypad(ctx),
            },
            Tab::Recent => self.recent(ctx),
            Tab::People => self.people(ctx),
        }
        ctx.request_repaint_after(std::time::Duration::from_secs(1));
    }
}
