//! Reads and writes NFC tags.
mod neard;

use crate::kit::{self, App, Command, Glyph, Header, Identity, Row, Store, Tasks, Tone};
use eframe::egui::{self, Sense, Vec2};
use neard::{Heard, Record, Tag, Wish};
use std::sync::mpsc::{Sender, channel};

pub static IDENTITY: Identity = Identity {
    id: "org.tarot.Tags",
    name: "Tags",
    icon: include_str!("../../assets/icons/tags.svg"),
};

const HISTORY: &str = "history.json";
const KEPT: usize = 50;

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Text,
    Link,
}

enum State {
    Starting,
    Unavailable(String),
    Waiting,
    Showing(Tag),
    Writing(Record),
}

pub struct Tags {
    store: Store,
    history: Vec<Tag>,
    state: State,
    heard: Tasks<Heard>,
    wishes: Sender<Wish>,
    reader: Option<std::thread::JoinHandle<()>>,
    composing: Option<(Kind, String)>,
}

impl Tags {
    pub fn new(ctx: &egui::Context) -> Self {
        let heard = Tasks::new(ctx);
        let (wishes, wished) = channel();
        let reporter = heard.reporter();
        let reader = std::thread::spawn(move || neard::run(&reporter, &wished));
        let store = Store::data("tags");
        Self {
            history: store.load(HISTORY),
            store,
            state: State::Starting,
            heard,
            wishes,
            reader: Some(reader),
            composing: None,
        }
    }

    fn listen(&mut self, ctx: &egui::Context) {
        while let Some(heard) = self.heard.poll() {
            match heard {
                Heard::Ready => self.state = State::Waiting,
                Heard::Unavailable(reason) => self.state = State::Unavailable(reason),
                Heard::Found(tag) => {
                    if !tag.records.is_empty() {
                        self.history.retain(|old| old.records != tag.records);
                        self.history.insert(0, tag.clone());
                        self.history.truncate(KEPT);
                        if let Err(error) = self.store.save(HISTORY, &self.history) {
                            kit::notice(ctx, format!("{error:#}"));
                        }
                    }
                    self.state = State::Showing(tag);
                }
                Heard::Gone => {
                    if matches!(self.state, State::Showing(_)) {
                        // What was read stays until the next tag.
                    }
                }
                Heard::Written(result) => {
                    kit::notice(
                        ctx,
                        match result {
                            Ok(()) => "The tag is written".to_owned(),
                            Err(error) => format!("{error:#}"),
                        },
                    );
                    self.state = State::Waiting;
                }
            }
        }
    }

    fn records(&mut self, ui: &mut egui::Ui, records: &[Record], id: usize) {
        for (at, record) in records.iter().enumerate() {
            let link = matches!(record.kind.as_str(), "URI" | "SmartPoster");
            let title = if record.label.is_empty() || !link {
                &record.value
            } else {
                &record.label
            };
            let under = match record.kind.as_str() {
                "Text" => "Text",
                "URI" | "SmartPoster" => &record.value,
                "MIME" => "Data",
                "AAR" => "Android app",
                other => other,
            };
            let glyph = if link { Glyph::Link } else { Glyph::Message };
            let row = Row::new(title).subtitle(under).glyph(glyph);
            if row.show(ui, (id, at)).opened {
                if link {
                    open(ui.ctx(), &record.value);
                } else {
                    ui.ctx().copy_text(record.value.clone());
                    kit::notice(ui.ctx(), "Copied");
                }
            }
        }
    }

    fn radar(ui: &mut egui::Ui, text: &str) {
        kit::report::said(ui.ctx(), text);
        ui.vertical_centered(|ui| {
            ui.add_space(24.0);
            let (rect, _) = ui.allocate_exact_size(Vec2::splat(150.0), Sense::hover());
            let time = ui.input(|input| input.time) as f32;
            for ring in 0..3 {
                let phase = (time * 0.6 + ring as f32 / 3.0).fract();
                let color = kit::roles().link.gamma_multiply(1.0 - phase);
                ui.painter()
                    .circle_stroke(rect.center(), 20.0 + 55.0 * phase, (2.0, color));
            }
            Glyph::Wave.paint(ui.painter(), rect.center(), 40.0, kit::roles().link);
            ui.ctx().request_repaint();
            ui.label(egui::RichText::new(text).size(17.0));
            ui.add_space(12.0);
        });
    }
}

/// Hand a link to the program that opens such links.
fn open(ctx: &egui::Context, address: &str) {
    let allowed = ["https://", "http://", "mailto:", "tel:", "sms:", "geo:"];
    if !allowed
        .iter()
        .any(|start| address.to_ascii_lowercase().starts_with(start))
    {
        ctx.copy_text(address.to_owned());
        kit::notice(ctx, "Copied");
        return;
    }
    if let Err(error) = std::process::Command::new("xdg-open").arg(address).spawn() {
        kit::notice(ctx, format!("Cannot open it: {error}"));
    }
}

impl App for Tags {
    /// The reader goes off with the app; it would keep searching otherwise.
    fn closing(&mut self) {
        self.wishes = channel().0;
        if let Some(reader) = self.reader.take() {
            let _ = reader.join();
        }
    }

    fn update(&mut self, ctx: &egui::Context, icon: egui::TextureId) {
        self.listen(ctx);
        let composing = self.composing.is_some();
        let header = Header {
            title: if composing {
                "Write a tag"
            } else {
                IDENTITY.name
            },
            back: composing || matches!(self.state, State::Writing(_)),
            ..Header::default()
        };
        if kit::header(ctx, icon, &header).back {
            self.composing = None;
            if matches!(self.state, State::Writing(_)) {
                let _ = self.wishes.send(Wish::Read);
                self.state = State::Waiting;
            }
        }
        let ready = matches!(self.state, State::Waiting | State::Showing(_));
        let commands = [
            Command::new(Glyph::Pencil, "Write a tag").enabled(ready),
            Command::new(Glyph::Trash, "Forget the list").enabled(!self.history.is_empty()),
        ];
        match kit::footer(ctx, &commands) {
            Some(0) => self.composing = Some((Kind::Text, String::new())),
            Some(1) => {
                self.history.clear();
                let _ = self.store.save(HISTORY, &self.history);
            }
            _ => {}
        }
        if let Some((kind, text)) = &mut self.composing {
            let mut start = None;
            kit::page(ctx, |ui| {
                kit::tabs_inline(ui, &[(Kind::Text, "Text"), (Kind::Link, "Link")], kind);
                kit::inset(ui, |ui| {
                    let hint = if *kind == Kind::Text {
                        "Text"
                    } else {
                        "https://…"
                    };
                    kit::field(ui, text, hint, None);
                    let address = *kind == Kind::Text || text.contains(':');
                    let good = !text.trim().is_empty() && address;
                    ui.add_enabled_ui(good, |ui| {
                        if kit::button(ui, "Write", Tone::Go).clicked() {
                            let kind = if *kind == Kind::Text { "Text" } else { "URI" };
                            start = Some(Record {
                                kind: kind.into(),
                                value: text.trim().into(),
                                label: String::new(),
                            });
                        }
                    });
                });
            });
            if let Some(record) = start {
                let _ = self.wishes.send(Wish::Write(record.clone()));
                self.state = State::Writing(record);
                self.composing = None;
            }
            return;
        }
        let history = self.history.clone();
        kit::scroll(ctx, "tags", |ui| {
            match &self.state {
                State::Starting => Self::radar(ui, "Starting NFC…"),
                State::Unavailable(reason) => {
                    kit::empty(ui, Glyph::Warning, "NFC is unavailable", reason)
                }
                State::Waiting => Self::radar(ui, "Hold a tag to the back of the phone"),
                State::Writing(record) => {
                    Self::radar(ui, &format!("Hold a tag to write “{}”", record.value))
                }
                State::Showing(tag) => {
                    let tag = tag.clone();
                    kit::section(ui, &format!("{} · {}", tag.kind, tag.protocol));
                    if tag.records.is_empty() {
                        kit::inset(ui, |ui| ui.label("The tag is empty."));
                    }
                    self.records(ui, &tag.records, 0);
                    if tag.read_only {
                        kit::inset(ui, |ui| {
                            ui.colored_label(kit::roles().page_muted, "It cannot be written.")
                        });
                    }
                }
            }
            if !history.is_empty() {
                kit::section(ui, "Read before");
                for (at, tag) in history.iter().enumerate() {
                    self.records(ui, &tag.records, at + 1);
                }
            }
        });
    }
}
