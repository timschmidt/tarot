//! Conversations by text message, and by chat accounts through the phone service.
use crate::{
    kit::{self, App, Command, Glyph, Header, Identity, Row, Store},
    tel::{
        contacts::Book,
        dialable,
        journal::{Journal, Message},
        line::{Connection, Heard, Wish},
        same_number,
    },
};
use eframe::egui::{self, Align, Color32, Layout, Stroke, vec2};
use std::collections::BTreeMap;

pub static IDENTITY: Identity = Identity {
    id: "org.tarot.Messages",
    name: "Messages",
    icon: include_str!("../../../../docs/Tarot_Design_Packet/icons/messages.svg"),
};

const READ: &str = "read.json";

/// One conversation: with one person on one service.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct Thread {
    pub service: String,
    pub account: String,
    pub peer: String,
}

impl Thread {
    fn of(message: &Message) -> Self {
        Self {
            service: message.service.clone(),
            account: message.account.clone(),
            peer: message.peer.clone(),
        }
    }

    fn key(&self) -> String {
        format!("{}\t{}\t{}", self.service, self.account, self.peer)
    }

    fn holds(&self, message: &Message) -> bool {
        message.service == self.service
            && message.account == self.account
            && if self.service == "sms" {
                same_number(&message.peer, &self.peer)
            } else {
                message.peer == self.peer
            }
    }
}

enum Page {
    List,
    Thread(Thread),
    New(String),
}

pub struct Messages {
    journal: Journal,
    all: Vec<Message>,
    book: Book,
    read: BTreeMap<String, jiff::Timestamp>,
    store: Store,
    page: Page,
    draft: String,
    line: Connection,
    /// What is on its way, until the modem says it went.
    sending: Option<Message>,
}

impl Messages {
    pub fn new(ctx: &egui::Context, number: Option<String>) -> Self {
        let store = Store::data("messages");
        let mut journal = Journal::messages();
        journal.changed();
        Self {
            all: journal.read(),
            journal,
            book: Book::load(),
            read: store.load(READ),
            store,
            page: number.map_or(Page::List, |peer| {
                Page::Thread(Thread {
                    service: "sms".into(),
                    account: String::new(),
                    peer,
                })
            }),
            draft: String::new(),
            line: Connection::open(ctx),
            sending: None,
        }
    }

    fn name(&self, thread: &Thread) -> String {
        if thread.service == "sms" {
            self.book.say(&thread.peer)
        } else {
            thread.peer.clone()
        }
    }

    /// Conversations with their last message, the newest first.
    fn threads(&self) -> Vec<(Thread, Message)> {
        let mut last: Vec<(Thread, Message)> = Vec::new();
        for message in &self.all {
            match last.iter_mut().find(|(thread, _)| thread.holds(message)) {
                Some(entry) => entry.1 = message.clone(),
                None => last.push((Thread::of(message), message.clone())),
            }
        }
        last.sort_by_key(|(_, message)| std::cmp::Reverse(message.at));
        last
    }

    fn unread(&self, thread: &Thread, last: &Message) -> bool {
        !last.outgoing
            && self
                .read
                .get(&thread.key())
                .is_none_or(|seen| *seen < last.at)
    }

    fn mark_read(&mut self, thread: &Thread) {
        let newest = self
            .all
            .iter()
            .filter(|message| thread.holds(message))
            .map(|message| message.at)
            .max();
        if let Some(newest) = newest
            && self.read.get(&thread.key()) != Some(&newest)
        {
            self.read.insert(thread.key(), newest);
            let _ = self.store.save(READ, &self.read);
        }
    }

    fn send(&mut self, thread: &Thread) {
        let text = self.draft.trim().to_owned();
        if text.is_empty() || self.sending.is_some() {
            return;
        }
        let message = Message {
            peer: thread.peer.clone(),
            service: thread.service.clone(),
            account: thread.account.clone(),
            text: text.clone(),
            at: jiff::Timestamp::now(),
            outgoing: true,
            failed: false,
        };
        if thread.service == "sms" {
            self.line.ask(Wish::Text(thread.peer.clone(), text));
        } else {
            let sent = crate::chat::send(&thread.service, &thread.account, &thread.peer, &text);
            self.line
                .tasks
                .reporter()
                .send(Heard::Sent(sent.map_err(|error| format!("{error:#}"))));
        }
        self.sending = Some(message);
        self.draft.clear();
    }

    fn list(&mut self, ctx: &egui::Context) {
        let threads = self.threads();
        if threads.is_empty() {
            kit::page(ctx, |ui| {
                kit::empty(
                    ui,
                    Glyph::Message,
                    "No messages",
                    "Start a conversation with the pencil below.",
                )
            });
            return;
        }
        let now = jiff::Zoned::now();
        kit::scroll(ctx, "threads", |ui| {
            for (at, (thread, last)) in threads.iter().enumerate() {
                let name = self.name(thread);
                let mut text = last.text.lines().next().unwrap_or_default().to_owned();
                if last.outgoing {
                    text = format!("You: {text}");
                }
                if thread.service != "sms" {
                    text = format!("{} · {text}", thread.service);
                }
                let when = kit::when(last.at, &now);
                let row = Row::new(&name)
                    .subtitle(&text)
                    .detail(&when)
                    .marked(self.unread(thread, last));
                if row.show(ui, at).opened {
                    self.page = Page::Thread(thread.clone());
                }
            }
        });
    }

    fn thread(&mut self, ctx: &egui::Context, thread: &Thread) {
        self.mark_read(thread);
        let messages: Vec<Message> = self
            .all
            .iter()
            .filter(|message| thread.holds(message))
            .cloned()
            .collect();
        egui::TopBottomPanel::bottom("write")
            .frame(
                egui::Frame::NONE
                    .fill(kit::PAGE)
                    .inner_margin(egui::Margin::symmetric(8, 6)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    let send = egui::vec2(44.0, 40.0);
                    let room = ui.available_width() - send.x - 8.0;
                    ui.allocate_ui(vec2(room, 40.0), |ui| {
                        kit::field(ui, &mut self.draft, "Write a message…", None)
                    });
                    let ready = !self.draft.trim().is_empty() && self.sending.is_none();
                    let response = ui
                        .add_enabled_ui(ready, |ui| {
                            kit::button_sized(ui, send, Some(Glyph::Send), "", kit::Tone::Go)
                        })
                        .inner;
                    kit::named(&response, "Send");
                    if response.clicked() {
                        self.send(thread);
                    }
                });
            });
        let now = jiff::Zoned::now();
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(kit::PAGE).inner_margin(10))
            .show(ctx, |ui| {
                egui::ScrollArea::vertical()
                    .stick_to_bottom(true)
                    .auto_shrink(false)
                    .show(ui, |ui| {
                        let mut day = None;
                        let pending = self.sending.iter().filter(|message| thread.holds(message));
                        for message in messages.iter().chain(pending) {
                            let date = message.at.to_zoned(now.time_zone().clone()).date();
                            if day != Some(date) {
                                day = Some(date);
                                ui.vertical_centered(|ui| {
                                    ui.label(
                                        egui::RichText::new(kit::day(message.at, &now))
                                            .size(13.0)
                                            .color(kit::MUTED),
                                    )
                                });
                            }
                            bubble(ui, message, &now);
                        }
                    });
            });
    }

    fn new_message(&mut self, ctx: &egui::Context, mut to: String) {
        let mut chosen = None;
        egui::TopBottomPanel::top("to")
            .frame(egui::Frame::NONE.fill(kit::PAGE))
            .show(ctx, |ui| {
                kit::inset(ui, |ui| {
                    kit::field(ui, &mut to, "Name or number", Some(Glyph::Person));
                    if let Some(number) = dialable(&to)
                        && kit::button(
                            ui,
                            &format!("Write to {}", crate::tel::readable(&number)),
                            kit::Tone::Go,
                        )
                        .clicked()
                    {
                        chosen = Some(number);
                    }
                });
            });
        let words = to.to_lowercase();
        kit::scroll(ctx, "to", |ui| {
            for person in self
                .book
                .people
                .iter()
                .filter(|person| person.name.to_lowercase().contains(&words))
            {
                for (at, (number, kind)) in person.numbers.iter().enumerate() {
                    let under = format!("{kind} · {}", crate::tel::readable(number));
                    if Row::new(&person.name)
                        .subtitle(&under)
                        .glyph(Glyph::Person)
                        .show(ui, (&person.file, at))
                        .opened
                    {
                        chosen = Some(number.clone());
                    }
                }
            }
        });
        self.page = match chosen {
            Some(peer) => Page::Thread(Thread {
                service: "sms".into(),
                account: String::new(),
                peer,
            }),
            None => Page::New(to),
        };
    }
}

fn bubble(ui: &mut egui::Ui, message: &Message, now: &jiff::Zoned) {
    let outgoing = message.outgoing;
    let (fill, edge) = if outgoing {
        (
            Color32::from_rgb(208, 223, 186),
            Color32::from_rgb(176, 196, 150),
        )
    } else {
        (
            Color32::from_rgb(250, 250, 245),
            Color32::from_rgb(214, 219, 207),
        )
    };
    let layout = if outgoing {
        Layout::right_to_left(Align::Min)
    } else {
        Layout::left_to_right(Align::Min)
    };
    ui.with_layout(layout, |ui| {
        let width = ui.available_width() * 0.78;
        egui::Frame::NONE
            .fill(fill)
            .stroke(Stroke::new(1.0_f32, edge))
            .corner_radius(10)
            .inner_margin(egui::Margin::symmetric(12, 8))
            .show(ui, |ui| {
                ui.set_max_width(width);
                ui.label(egui::RichText::new(&message.text).size(16.0));
                let mut under = message
                    .at
                    .to_zoned(now.time_zone().clone())
                    .strftime("%-H:%M")
                    .to_string();
                if message.failed {
                    under += " · not sent";
                }
                let color = if message.failed {
                    tarot_ui::theme::DESTRUCTIVE
                } else {
                    kit::MUTED
                };
                ui.label(egui::RichText::new(under).size(12.0).color(color));
            });
    });
    ui.add_space(6.0);
}

impl App for Messages {
    fn update(&mut self, ctx: &egui::Context, icon: egui::TextureId) {
        while let Some(heard) = self.line.tasks.poll() {
            if let Heard::Sent(result) = heard
                && let Some(mut message) = self.sending.take()
            {
                message.failed = result.is_err();
                if let Err(error) = &result {
                    kit::notice(ctx, error.clone());
                }
                // Chats are written down by the service that sends them.
                if message.service == "sms" && self.journal.add(&message).is_err() {
                    kit::notice(ctx, "The message is not kept");
                }
            }
        }
        if self.journal.changed() {
            self.all = self.journal.read();
            self.book = Book::load();
        }
        let title = match &self.page {
            Page::List => IDENTITY.name.to_owned(),
            Page::Thread(thread) => self.name(thread),
            Page::New(_) => "New message".into(),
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
        match std::mem::replace(&mut self.page, Page::List) {
            Page::List => {
                if kit::footer(ctx, &[Command::new(Glyph::Pencil, "New message")]) == Some(0) {
                    self.page = Page::New(String::new());
                } else {
                    self.list(ctx);
                }
            }
            Page::Thread(thread) => {
                self.thread(ctx, &thread);
                if matches!(self.page, Page::List) {
                    self.page = Page::Thread(thread);
                }
            }
            Page::New(to) => self.new_message(ctx, to),
        }
        // The service writes what arrives; look for it now and then.
        ctx.request_repaint_after(std::time::Duration::from_secs(2));
    }
}
