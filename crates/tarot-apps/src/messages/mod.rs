//! Conversations by text message, and by chat accounts through the phone service.
use crate::{
    chat,
    kit::{self, App, Command, Glyph, Header, Identity, Row, Store},
    tel::{
        contacts::Book,
        dialable,
        journal::{Fate, Journal, Message, settled},
        line::{Connection, Heard, Wish},
        same_number,
    },
};
use eframe::egui::{self, Align, Layout, Stroke, vec2};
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
    pub fn sms(peer: String) -> Self {
        Self {
            service: "sms".into(),
            account: String::new(),
            peer,
        }
    }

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
    Accounts,
    AddAccount(Form),
}

/// A chat account being added.
#[derive(Default)]
struct Form {
    protocol: String,
    user: String,
    password: String,
}

/// What the phone service holds of chat, looked at now and then.
#[derive(Default)]
struct Chats {
    accounts: Vec<chat::Account>,
    protocols: Vec<(String, String)>,
    trouble: Option<String>,
    looked: Option<std::time::Instant>,
}

impl Chats {
    fn look(&mut self) {
        if self.looked.is_some_and(|at| at.elapsed().as_secs() < 2) {
            return;
        }
        self.looked = Some(std::time::Instant::now());
        match chat::accounts() {
            Ok(accounts) => {
                self.accounts = accounts;
                self.trouble = None;
                if self.protocols.is_empty() {
                    self.protocols = chat::protocols().unwrap_or_default();
                }
            }
            Err(error) => {
                self.accounts.clear();
                self.trouble = Some(format!("{error:#}"));
            }
        }
    }
}

/// How a chat account is doing, in words.
fn state(account: &chat::Account) -> &'static str {
    match account.state.as_str() {
        "connected" => "Connected",
        "connecting" => "Connecting…",
        "failed" => "Cannot connect",
        _ => "Not connected",
    }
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
    chats: Chats,
    /// The chat account to remove, once the person says so.
    removing: Option<chat::Account>,
}

impl Messages {
    /// Open with one conversation, and a message ready to send in it. A message
    /// without a conversation asks whom it is for.
    pub fn new(ctx: &egui::Context, open: Option<Thread>, body: Option<String>) -> Self {
        let store = Store::data("messages");
        let mut journal = Journal::messages();
        journal.changed();
        Self {
            all: settled(journal.read()),
            journal,
            book: Book::load(),
            read: store.load(READ),
            store,
            page: match (open, &body) {
                (Some(thread), _) => Page::Thread(thread),
                (None, Some(_)) => Page::New(String::new()),
                (None, None) => Page::List,
            },
            draft: body.unwrap_or_default(),
            line: Connection::open(ctx),
            sending: None,
            chats: Chats::default(),
            removing: None,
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
        self.draft.clear();
        self.put(Message {
            peer: thread.peer.clone(),
            service: thread.service.clone(),
            account: thread.account.clone(),
            text,
            at: jiff::Timestamp::now(),
            outgoing: true,
            failed: false,
            id: Message::new_id(),
            sending: true,
        });
    }

    /// Send a message once more that did not go.
    fn again(&mut self, message: Message) {
        if self.sending.is_none() {
            self.put(Message {
                at: jiff::Timestamp::now(),
                failed: false,
                sending: true,
                ..message
            });
        }
    }

    /// Write it down as on its way, then let it go. If this window ends before the
    /// answer comes, the message is not lost.
    fn put(&mut self, message: Message) {
        if let Err(error) = self.journal.add(&message) {
            eprintln!("Cannot keep a message: {error:#}");
        }
        let text = message.text.clone();
        if message.service == "sms" {
            self.line.ask(Wish::Text(message.peer.clone(), text));
        } else {
            let sent = crate::chat::send(&message.service, &message.account, &message.peer, &text);
            self.line
                .tasks
                .reporter()
                .send(Heard::Sent(sent.map_err(|error| format!("{error:#}"))));
        }
        self.sending = Some(message);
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
                    text = format!("{} · {text}", chat::network(&thread.service));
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
                    .fill(kit::roles().page)
                    .inner_margin(egui::Margin::symmetric(8, 6)),
            )
            .show(ctx, |ui| {
                let parts = if thread.service == "sms" {
                    crate::tel::text_parts(self.draft.trim())
                } else {
                    1
                };
                if parts > 1 {
                    ui.label(
                        egui::RichText::new(format!("Goes out as {parts} texts"))
                            .size(12.0)
                            .color(kit::roles().page_muted),
                    );
                }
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
        let mut again = None;
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(kit::roles().page).inner_margin(10))
            .show(ctx, |ui| {
                egui::ScrollArea::vertical()
                    .stick_to_bottom(true)
                    .auto_shrink(false)
                    .show(ui, |ui| {
                        let mut day = None;
                        for message in &messages {
                            let date = message.at.to_zoned(now.time_zone().clone()).date();
                            if day != Some(date) {
                                day = Some(date);
                                ui.vertical_centered(|ui| {
                                    ui.label(
                                        egui::RichText::new(kit::day(message.at, &now))
                                            .size(13.0)
                                            .color(kit::roles().page_muted),
                                    )
                                });
                            }
                            if bubble(ui, message, &now) && self.sending.is_none() {
                                again = Some(message.clone());
                            }
                        }
                    });
            });
        if let Some(message) = again {
            self.again(message);
        }
    }

    fn new_message(&mut self, ctx: &egui::Context, mut to: String) {
        self.chats.look();
        let mut chosen = None;
        egui::TopBottomPanel::top("to")
            .frame(egui::Frame::NONE.fill(kit::roles().page))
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
                        chosen = Some(Thread::sms(number));
                    }
                    // Chat names have no spaces: ann@example.org, or an IRC nick.
                    let peer = to.trim();
                    if !peer.is_empty() && !peer.contains(' ') && dialable(peer).is_none() {
                        for account in self
                            .chats
                            .accounts
                            .iter()
                            .filter(|account| account.state == "connected")
                        {
                            let label = format!(
                                "Write to {peer} on {} ({})",
                                chat::network(&account.protocol),
                                account.user
                            );
                            if kit::button(ui, &label, kit::Tone::Plain).clicked() {
                                chosen = Some(Thread {
                                    service: account.protocol.clone(),
                                    account: account.user.clone(),
                                    peer: peer.to_owned(),
                                });
                            }
                        }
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
                        chosen = Some(Thread::sms(number.clone()));
                    }
                }
            }
        });
        self.page = match chosen {
            Some(thread) => Page::Thread(thread),
            None => Page::New(to),
        };
    }

    fn accounts(&mut self, ctx: &egui::Context) {
        self.chats.look();
        if kit::footer(ctx, &[Command::new(Glyph::Plus, "Add account")]) == Some(0) {
            self.page = Page::AddAccount(Form::default());
            return;
        }
        if let Some(account) = self.removing.clone() {
            let question = format!("Remove {}?", account.user);
            match kit::confirm(ctx, &question, "Its messages stay here.", "Remove") {
                Some(true) => {
                    if let Err(error) = chat::remove(&account.protocol, &account.user) {
                        kit::notice(ctx, format!("{error:#}"));
                    }
                    self.removing = None;
                    self.chats.looked = None;
                }
                Some(false) => self.removing = None,
                None => {}
            }
        }
        let accounts = self.chats.accounts.clone();
        let trouble = self.chats.trouble.clone();
        kit::scroll(ctx, "accounts", |ui| {
            kit::section(ui, "Chat accounts");
            let words = match (&trouble, accounts.is_empty()) {
                (Some(trouble), _) => Some(trouble.clone()),
                (None, true) => {
                    Some("Add an XMPP, IRC or other chat account with the plus below.".into())
                }
                (None, false) => None,
            };
            if let Some(words) = words {
                kit::inset(ui, |ui| {
                    ui.label(egui::RichText::new(words).color(kit::roles().page_muted))
                });
            }
            for account in accounts {
                let under = format!("{} · {}", chat::network(&account.protocol), state(&account));
                let touch = Row::new(&account.user)
                    .subtitle(&under)
                    .glyph(Glyph::Message)
                    .warning(account.state == "failed")
                    .command(Glyph::Trash, "Remove")
                    .show(ui, (&account.protocol, &account.user));
                if touch.command {
                    self.removing = Some(account);
                }
            }
        });
        ctx.request_repaint_after(std::time::Duration::from_secs(2));
    }

    fn add_account(&mut self, ctx: &egui::Context, mut form: Form) {
        self.chats.look();
        if form.protocol.is_empty()
            && let Some((first, _)) = self
                .chats
                .protocols
                .iter()
                .find(|(id, _)| id == "prpl-jabber")
                .or(self.chats.protocols.first())
        {
            form.protocol = first.clone();
        }
        let protocols = self.chats.protocols.clone();
        let mut added = false;
        kit::scroll(ctx, "add", |ui| {
            kit::section(ui, "Kind of account");
            if protocols.is_empty() {
                let words = self
                    .chats
                    .trouble
                    .clone()
                    .unwrap_or_else(|| "Chat is starting…".into());
                kit::inset(ui, |ui| {
                    ui.label(egui::RichText::new(words).color(kit::roles().page_muted))
                });
            }
            for (id, name) in &protocols {
                if Row::new(name)
                    .marked(form.protocol == *id)
                    .show(ui, id)
                    .opened
                {
                    form.protocol = id.clone();
                }
            }
            kit::section(ui, "Sign in");
            kit::inset(ui, |ui| {
                let hint = match form.protocol.as_str() {
                    "prpl-jabber" => "you@example.org",
                    "prpl-irc" => "nick@irc.libera.chat",
                    _ => "User name",
                };
                kit::field(ui, &mut form.user, hint, Some(Glyph::Person));
                ui.add_space(8.0);
                kit::secret_field(ui, &mut form.password, "Password");
                ui.add_space(12.0);
                let ready = !form.protocol.is_empty() && !form.user.trim().is_empty();
                let add = ui
                    .add_enabled_ui(ready, |ui| kit::button(ui, "Add account", kit::Tone::Go))
                    .inner;
                kit::named(&add, "Add account");
                if add.clicked() {
                    match chat::add(&form.protocol, form.user.trim(), &form.password) {
                        Ok(()) => added = true,
                        Err(error) => kit::notice(ui.ctx(), format!("{error:#}")),
                    }
                }
            });
        });
        if added {
            self.chats.looked = None;
            self.page = Page::Accounts;
        } else {
            self.page = Page::AddAccount(form);
        }
    }
}

fn fate_is_lost(fate: Fate) -> bool {
    matches!(fate, Fate::NotSent | Fate::Unknown)
}

/// Says whether the person wants it sent again.
fn bubble(ui: &mut egui::Ui, message: &Message, now: &jiff::Zoned) -> bool {
    let fate = message.fate(now.timestamp());
    let mut again = false;
    let outgoing = message.outgoing;
    let (fill, edge) = if outgoing {
        (kit::roles().sent, kit::roles().sent_edge)
    } else {
        (kit::roles().received, kit::roles().received_edge)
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
                let mut under = message
                    .at
                    .to_zoned(now.time_zone().clone())
                    .strftime("%-H:%M")
                    .to_string();
                match fate {
                    Fate::Done => {}
                    Fate::Sending => under += " · sending…",
                    Fate::NotSent => under += " · not sent",
                    Fate::Unknown => under += " · may not have been sent",
                }
                let color = if fate_is_lost(fate) {
                    kit::roles().destructive
                } else {
                    kit::roles().page_muted
                };
                let measure = |text: &str, size| {
                    let font = egui::FontId::proportional(size);
                    let galley = ui.painter().layout(text.to_owned(), font, color, width);
                    galley.size().ceil()
                };
                let (text, time) = (measure(&message.text, 16.0), measure(&under, 12.0));
                let size = vec2(text.x.max(time.x), text.y + 2.0 + time.y);
                ui.allocate_ui_with_layout(size, Layout::top_down(Align::Min), |ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ui.set_width(size.x);
                    let text = ui.label(egui::RichText::new(&message.text).size(16.0));
                    if outgoing {
                        // The colour and the side say this to the eye.
                        let said = format!("You: {}", message.text);
                        tarot_ui::access::describe(&text, |node| node.set_value(said));
                    }
                    ui.label(egui::RichText::new(under).size(12.0).color(color));
                });
            });
    });
    if fate_is_lost(fate) && outgoing {
        ui.with_layout(layout, |ui| {
            let button =
                kit::button_sized(ui, vec2(120.0, 36.0), None, "Send again", kit::Tone::Plain);
            kit::named(&button, "Send again");
            again = button.clicked();
        });
    }
    ui.add_space(6.0);
    again
}

impl App for Messages {
    fn update(&mut self, ctx: &egui::Context, icon: egui::TextureId) {
        while let Some(heard) = self.line.tasks.poll() {
            if let Heard::Sent(result) = heard
                && let Some(mut message) = self.sending.take()
            {
                message.failed = result.is_err();
                message.sending = false;
                if let Err(error) = &result {
                    kit::notice(ctx, error.clone());
                }
                // Whoever sends writes it down; the phone service writes what arrives.
                if self.journal.add(&message).is_err() {
                    kit::notice(ctx, "The message is not kept");
                }
            }
        }
        if self.journal.changed() {
            self.all = settled(self.journal.read());
            self.book = Book::load();
        }
        let title = match &self.page {
            Page::List => IDENTITY.name.to_owned(),
            Page::Thread(thread) => self.name(thread),
            Page::New(_) => "New message".into(),
            Page::Accounts => "Chat accounts".into(),
            Page::AddAccount(_) => "Add account".into(),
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
            self.page = match self.page {
                Page::AddAccount(_) => Page::Accounts,
                _ => Page::List,
            };
        }
        match std::mem::replace(&mut self.page, Page::List) {
            Page::List => {
                let commands = [
                    Command::new(Glyph::Pencil, "New message"),
                    Command::new(Glyph::Person, "Chat accounts"),
                ];
                match kit::footer(ctx, &commands) {
                    Some(0) => self.page = Page::New(String::new()),
                    Some(_) => self.page = Page::Accounts,
                    None => self.list(ctx),
                }
            }
            Page::Thread(thread) => {
                self.thread(ctx, &thread);
                if matches!(self.page, Page::List) {
                    self.page = Page::Thread(thread);
                }
            }
            Page::New(to) => self.new_message(ctx, to),
            Page::Accounts => {
                self.page = Page::Accounts;
                self.accounts(ctx);
            }
            Page::AddAccount(form) => self.add_account(ctx, form),
        }
        // The service writes what arrives; look for it now and then.
        ctx.request_repaint_after(std::time::Duration::from_secs(2));
    }
}
