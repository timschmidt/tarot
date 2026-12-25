//! Finds, downloads and plays podcasts.
mod feed;
mod shows;

use crate::{
    kit::{self, App, Command, Glyph, Header, Identity, Pictures, Row, Store, Tasks, Tone},
    player::{self, Location, Player, Track, view},
};
use anyhow::Result;
use eframe::egui;
use feed::{Feed, Item};
use shows::{Found, Key, Show, Shows};
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicBool, Ordering::Relaxed},
    },
};

pub static IDENTITY: Identity = Identity {
    id: "org.tarot.Podcasts",
    name: "Podcasts",
    icon: include_str!("../../assets/icons/podcasts.svg"),
};

/// More at once would only make each of them slower.
const DOWNLOADS: usize = 2;
const LISTED: usize = 200;

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    New,
    Shows,
    Downloads,
}

#[derive(Clone, PartialEq)]
enum Page {
    Show(String),
    Episode(Key),
    Playing,
    Add,
}

enum Message {
    Feed(String, Result<Feed>),
    Found(Result<Vec<Found>>),
    Downloading(Key, f32),
    Downloaded(Key, PathBuf, Result<bool>),
}

struct Download {
    at: f32,
    running: bool,
    cancel: Arc<AtomicBool>,
}

pub struct Podcasts {
    /// The player's thread writes positions to it.
    shows: Arc<Mutex<Shows>>,
    folder: PathBuf,
    player: Player,
    pictures: Pictures,
    tasks: Tasks<Message>,
    downloads: HashMap<Key, Download>,
    order: Vec<Key>,
    checking: usize,
    tab: Tab,
    pages: Vec<Page>,
    search: String,
    found: Option<Vec<Found>>,
    searching: bool,
    leaving: Option<String>,
}

fn complain(ctx: &egui::Context, result: Result<()>) {
    if let Err(error) = result {
        kit::notice(ctx, format!("{error:#}"));
    }
}

impl Podcasts {
    pub fn new(ctx: &egui::Context) -> Self {
        let shows = Shows::load(Store::data("podcasts"), Store::cache("podcasts"));
        let shows = Arc::new(Mutex::new(shows));
        let heard = shows.clone();
        let player = Player::new(IDENTITY.name, move |progress| {
            let Some(key) = Key::split(&progress.track.key) else {
                return;
            };
            // The last half minute is names and thanks.
            let end = progress
                .track
                .seconds
                .is_some_and(|end| progress.seconds > end - 30.0);
            let saved = heard.lock().unwrap().set(&key, |heard| {
                heard.played |= progress.finished || end;
                heard.position = if progress.finished || end {
                    0.0
                } else {
                    progress.seconds
                };
            });
            if let Err(error) = saved {
                eprintln!("The position is not kept: {error:#}");
            }
        });
        player::announce(&player, IDENTITY.name, IDENTITY.id);
        let mut podcasts = Self {
            shows,
            folder: kit::store::user_folder("XDG_PODCASTS_DIR", "Podcasts"),
            player,
            pictures: Pictures::new(ctx, 512),
            tasks: Tasks::new(ctx),
            downloads: HashMap::new(),
            order: Vec::new(),
            checking: 0,
            tab: Tab::New,
            pages: Vec::new(),
            search: String::new(),
            found: None,
            searching: false,
            leaving: None,
        };
        podcasts.check_all();
        podcasts
    }

    fn lock(&self) -> MutexGuard<'_, Shows> {
        self.shows.lock().unwrap()
    }

    fn check_all(&mut self) {
        if self.checking == 0 {
            let all: Vec<String> = self
                .lock()
                .list
                .iter()
                .map(|show| show.address.clone())
                .collect();
            for address in all {
                self.check(address);
            }
        }
    }

    fn check(&mut self, address: String) {
        let picture = self.lock().picture(&address);
        self.checking += 1;
        self.tasks.spawn(move || {
            let feed = shows::fetch(&address, &picture);
            Message::Feed(address, feed)
        });
    }

    fn download(&mut self, key: &Key) {
        if !self.downloads.contains_key(key) {
            let download = Download {
                at: 0.0,
                running: false,
                cancel: Arc::default(),
            };
            self.downloads.insert(key.clone(), download);
            self.order.push(key.clone());
            self.start_downloads();
        }
    }

    fn start_downloads(&mut self) {
        self.order.retain(|key| self.downloads.contains_key(key));
        let mut free = DOWNLOADS.saturating_sub(
            self.downloads
                .values()
                .filter(|download| download.running)
                .count(),
        );
        for key in self.order.clone() {
            let Some(download) = self
                .downloads
                .get_mut(&key)
                .filter(|download| !download.running)
            else {
                continue;
            };
            if free == 0 {
                break;
            }
            let shows = self.shows.lock().unwrap();
            let Some((show, item)) = shows.find(&key) else {
                drop(shows);
                self.downloads.remove(&key);
                continue;
            };
            let target = shows::target(&self.folder, &show.title, item);
            let address = item.address.clone();
            free -= 1;
            download.running = true;
            let (cancel, reporter) = (download.cancel.clone(), self.tasks.reporter());
            self.tasks.spawn(move || {
                let result = shows::download(&address, &target, &cancel, |at| {
                    reporter.send(Message::Downloading(key.clone(), at));
                });
                Message::Downloaded(key, target, result)
            });
        }
    }

    fn cancel(&mut self, key: &Key) {
        if let Some(download) = self.downloads.get(key) {
            download.cancel.store(true, Relaxed);
            if !download.running {
                self.downloads.remove(key);
            }
        }
    }

    fn take_messages(&mut self, ctx: &egui::Context) {
        while let Some(message) = self.tasks.poll() {
            match message {
                Message::Feed(address, feed) => {
                    self.checking -= 1;
                    let known = self.lock().show(&address).is_some();
                    let picture = self.lock().picture(&address);
                    self.pictures.forget(&picture.to_string_lossy());
                    let result = feed.and_then(|feed| self.lock().update(&address, feed));
                    let new = !known && result.is_ok();
                    // A show that is followed already can be checked again later.
                    if !known || self.checking == 0 {
                        complain(ctx, result);
                    }
                    if new {
                        self.pages = vec![Page::Show(address)];
                        self.tab = Tab::Shows;
                    }
                }
                Message::Found(found) => {
                    self.searching = false;
                    match found {
                        Ok(found) => self.found = Some(found),
                        Err(error) => kit::notice(ctx, format!("{error:#}")),
                    }
                }
                Message::Downloading(key, at) => {
                    if let Some(download) = self.downloads.get_mut(&key) {
                        download.at = at;
                    }
                }
                Message::Downloaded(key, file, result) => {
                    self.downloads.remove(&key);
                    match result {
                        Ok(true) => {
                            let kept = self.lock().set(&key, |heard| heard.file = Some(file));
                            complain(ctx, kept);
                        }
                        Ok(false) => {}
                        Err(error) => kit::notice(ctx, format!("Not downloaded: {error:#}")),
                    }
                    self.start_downloads();
                }
            }
        }
    }

    /// Play an episode from where it was left, and then the ones after it.
    fn play(&self, key: &Key, list: &[Key]) {
        let shows = self.lock();
        let track = |key: &Key| {
            let (show, item) = shows.find(key)?;
            let file = shows.heard(key).file.filter(|file| file.exists());
            Some(Arc::new(Track {
                key: key.joined(),
                location: file.map_or_else(|| Location::Web(item.address.clone()), Location::File),
                title: item.title.clone(),
                artist: show.title.clone(),
                album: String::new(),
                picture: Some(shows.picture(&show.address)),
                seconds: item.seconds,
            }))
        };
        let at = list.iter().position(|other| other == key).unwrap_or(0);
        let queue: Vec<_> = list[at..].iter().filter_map(track).take(50).collect();
        let position = shows.heard(key).position;
        drop(shows);
        self.player.play(queue, 0, position);
    }

    fn episode_rows(&mut self, ui: &mut egui::Ui, list: &[(Key, String, Item)], with_show: bool) {
        let now = jiff::Zoned::now();
        let playing = self.player.now().track().map(|track| track.key.clone());
        let keys: Vec<Key> = list.iter().map(|entry| entry.0.clone()).collect();
        for (at, (key, show, item)) in list.iter().enumerate() {
            let heard = self.lock().heard(key);
            let date = item
                .published
                .map(|at| kit::day(at, &now))
                .unwrap_or_default();
            let mut parts = Vec::new();
            if with_show {
                parts.push(show.clone());
            } else {
                parts.push(date.clone());
            }
            if let Some(download) = self.downloads.get(key) {
                parts.push(format!("Downloading {:.0}%", download.at * 100.0));
            } else if heard.played {
                parts.push("Played".into());
            } else if let Some(left) = item.seconds.filter(|_| heard.position > 0.0) {
                parts.push(format!(
                    "{} left",
                    kit::clock((left - heard.position).max(0.0))
                ));
            } else if let Some(seconds) = item.seconds {
                parts.push(kit::clock(seconds));
            }
            let under = parts.join(" · ");
            let current = playing.as_deref() == Some(&key.joined());
            let picture = self.lock().picture(&key.show);
            let art = view::cover(&mut self.pictures, ui.ctx(), Some(&picture));
            let mut row = Row::new(&item.title)
                .subtitle(&under)
                .marked(current)
                .command(Glyph::Play, "Play episode");
            if with_show {
                row = row.picture(art, Glyph::Microphone);
            } else if heard.file.is_some() {
                row = row.glyph(Glyph::Download);
            }
            let touch = row.show(ui, ("episode", at));
            if touch.opened {
                self.pages.push(Page::Episode(key.clone()));
            }
            if touch.command {
                self.play(key, &keys);
            }
        }
    }

    fn show_rows(&mut self, ui: &mut egui::Ui) {
        let list: Vec<(String, String, String, PathBuf)> = {
            let shows = self.lock();
            let entry = |show: &Show| {
                let count = show.feed.episodes.len();
                let left = show
                    .feed
                    .episodes
                    .iter()
                    .filter(|item| !show.heard.get(&item.id).is_some_and(|heard| heard.played))
                    .count();
                let about = format!("{count} episodes, {left} not played");
                (
                    show.address.clone(),
                    show.title.clone(),
                    about,
                    shows.picture(&show.address),
                )
            };
            shows.list.iter().map(entry).collect()
        };
        for (address, title, about, picture) in list {
            let art = view::cover(&mut self.pictures, ui.ctx(), Some(&picture));
            let row = Row::new(&title)
                .subtitle(&about)
                .picture(art, Glyph::Microphone);
            if row.show(ui, &address).opened {
                self.pages.push(Page::Show(address));
            }
        }
    }

    fn front(&mut self, ctx: &egui::Context) {
        let tabs = [
            (Tab::New, "New"),
            (Tab::Shows, "Shows"),
            (Tab::Downloads, "Downloads"),
        ];
        kit::tabs(ctx, &tabs, &mut self.tab);
        if self.lock().list.is_empty() {
            kit::page(ctx, |ui| {
                kit::empty(
                    ui,
                    Glyph::Microphone,
                    "No shows yet",
                    "Find something to listen to.",
                );
                ui.add_space(12.0);
                kit::inset(ui, |ui| {
                    if kit::button(ui, "Add a show", Tone::Go).clicked() {
                        self.pages.push(Page::Add);
                    }
                });
            });
            return;
        }
        let owned = |list: Vec<(Key, &Show, &Item)>| -> Vec<_> {
            let owned =
                |(key, show, item): (Key, &Show, &Item)| (key, show.title.clone(), item.clone());
            list.into_iter().map(owned).collect()
        };
        let list = match self.tab {
            Tab::New => owned(self.lock().fresh(60)),
            Tab::Downloads => owned(self.lock().downloads()),
            Tab::Shows => Vec::new(),
        };
        let nothing = list.is_empty() && self.tab != Tab::Shows;
        if nothing {
            let text = match self.tab {
                Tab::New => ("All played", "New episodes appear here."),
                _ => (
                    "No downloads",
                    "Open an episode to download it. It then plays without a connection.",
                ),
            };
            kit::page(ctx, |ui| kit::empty(ui, Glyph::Microphone, text.0, text.1));
            return;
        }
        kit::scroll(ctx, self.tab as u8, |ui| match self.tab {
            Tab::Shows => self.show_rows(ui),
            _ => self.episode_rows(ui, &list, true),
        });
    }

    fn show_page(&mut self, ctx: &egui::Context, address: &str) {
        let Some(show) = self.lock().show(address).cloned() else {
            self.pages.pop();
            return;
        };
        let list: Vec<_> = show
            .feed
            .episodes
            .iter()
            .take(LISTED)
            .map(|item| (Key::new(&show, item), show.title.clone(), item.clone()))
            .collect();
        kit::scroll(ctx, address, |ui| {
            if !show.feed.about.is_empty() {
                kit::inset(ui, |ui| {
                    let about: String = show.feed.about.chars().take(400).collect();
                    ui.label(
                        egui::RichText::new(about)
                            .size(14.5)
                            .color(kit::roles().page_muted),
                    );
                });
            }
            kit::section(ui, "Episodes");
            self.episode_rows(ui, &list, false);
        });
        if self.leaving.as_deref() == Some(address) {
            let question = format!("Stop following {}?", show.title);
            match kit::confirm(
                ctx,
                &question,
                "Its downloads are deleted.",
                "Stop following",
            ) {
                Some(true) => {
                    let removed = self.lock().remove(address);
                    complain(ctx, removed);
                    self.pages.pop();
                    self.leaving = None;
                }
                Some(false) => self.leaving = None,
                None => {}
            }
        }
    }

    fn episode_page(&mut self, ctx: &egui::Context, key: &Key) {
        let found = self
            .lock()
            .find(key)
            .map(|(show, item)| (show.clone(), item.clone()));
        let Some((show, item)) = found else {
            self.pages.pop();
            return;
        };
        let heard = self.lock().heard(key);
        kit::scroll(ctx, key, |ui| {
            kit::inset(ui, |ui| {
                ui.label(egui::RichText::new(&item.title).size(19.0));
                let mut about = vec![show.title.clone()];
                about.extend(item.published.map(|at| kit::day(at, &jiff::Zoned::now())));
                about.extend(item.seconds.map(kit::clock));
                about.extend(
                    item.size
                        .map(|size| format!("{} MB", size.div_ceil(1 << 20))),
                );
                ui.label(
                    egui::RichText::new(about.join(" · "))
                        .size(14.0)
                        .color(kit::roles().page_muted),
                );
                let play = match heard.position > 0.0 {
                    true => format!("Continue at {}", kit::clock(heard.position)),
                    false => "Play".into(),
                };
                if kit::button(ui, &play, Tone::Go).clicked() {
                    self.play(key, std::slice::from_ref(key));
                    self.pages.push(Page::Playing);
                }
                match self.downloads.get(key).map(|download| download.at) {
                    Some(at) => {
                        let label = format!("Cancel download ({:.0}%)", at * 100.0);
                        if kit::button(ui, &label, Tone::Plain).clicked() {
                            self.cancel(key);
                        }
                    }
                    None if heard.file.is_some() => {
                        if kit::button(ui, "Delete download", Tone::Plain).clicked() {
                            let deleted = self.lock().delete_file(key);
                            complain(ctx, deleted);
                        }
                    }
                    None => {
                        if kit::button(ui, "Download", Tone::Plain).clicked() {
                            self.download(key);
                        }
                    }
                }
                let mark = if heard.played {
                    "Mark as not played"
                } else {
                    "Mark as played"
                };
                if kit::button(ui, mark, Tone::Plain).clicked() {
                    let kept = self.lock().set(key, |heard| {
                        heard.played = !heard.played;
                        heard.position = 0.0;
                    });
                    complain(ctx, kept);
                }
                ui.add_space(4.0);
                ui.label(egui::RichText::new(&item.about).size(15.0));
            });
        });
    }

    fn add_page(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("find")
            .frame(egui::Frame::NONE.fill(kit::roles().page))
            .show(ctx, |ui| {
                kit::inset(ui, |ui| {
                    let field = kit::field(
                        ui,
                        &mut self.search,
                        "Name or feed address",
                        Some(Glyph::Search),
                    );
                    let entered =
                        field.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
                    let ready =
                        !self.search.trim().is_empty() && !self.searching && self.checking == 0;
                    let label = if self.searching {
                        "Searching…"
                    } else {
                        "Find"
                    };
                    let pressed =
                        ui.add_enabled_ui(ready, |ui| kit::button(ui, label, Tone::Go).clicked());
                    if ready && (entered || pressed.inner) {
                        let words = self.search.trim().to_owned();
                        match feed::web_address(&words) {
                            Some(address) => self.check(address),
                            None => {
                                self.searching = true;
                                self.tasks
                                    .spawn(move || Message::Found(shows::search(&words)));
                            }
                        }
                    }
                });
            });
        let found = self.found.clone().unwrap_or_default();
        if found.is_empty() {
            kit::page(ctx, |ui| match self.found {
                Some(_) => kit::empty(
                    ui,
                    Glyph::Search,
                    "Nothing found",
                    "Try other words, or the address of the feed.",
                ),
                None => {
                    kit::inset(ui, |ui| {
                        let text = "Searching asks Apple’s public podcast directory.";
                        ui.label(
                            egui::RichText::new(text)
                                .size(14.0)
                                .color(kit::roles().page_muted),
                        );
                    });
                }
            });
            return;
        }
        kit::scroll(ctx, "found", |ui| {
            for show in &found {
                let followed = self.lock().show(&show.address).is_some();
                let glyph = if followed { Glyph::Check } else { Glyph::Plus };
                let row = Row::new(&show.title).subtitle(&show.author).glyph(glyph);
                if row.show(ui, &show.address).opened {
                    if followed {
                        self.pages = vec![Page::Show(show.address.clone())];
                    } else if self.checking == 0 {
                        kit::notice(ctx, format!("Adding {}…", show.title));
                        self.check(show.address.clone());
                    }
                }
            }
        });
    }
}

impl App for Podcasts {
    fn update(&mut self, ctx: &egui::Context, icon: egui::TextureId) {
        self.pictures.poll(ctx);
        self.take_messages(ctx);
        let now = self.player.now();
        if now.track().is_none() {
            self.pages.retain(|page| *page != Page::Playing);
        }
        let page = self.pages.last().cloned();
        let title = match &page {
            None => IDENTITY.name.to_owned(),
            Some(Page::Show(address)) => self
                .lock()
                .show(address)
                .map(|show| show.title.clone())
                .unwrap_or_default(),
            Some(Page::Episode(_)) => "Episode".into(),
            Some(Page::Playing) => "Now playing".into(),
            Some(Page::Add) => "Add a show".into(),
        };
        let showing = matches!(page, Some(Page::Show(_)));
        let header = Header {
            title: &title,
            back: page.is_some(),
            action: showing.then_some("Leave"),
        };
        let touched = kit::header(ctx, icon, &header);
        if touched.back {
            self.pages.pop();
        }
        if let (true, Some(Page::Show(address))) = (touched.action, &page) {
            self.leaving = Some(address.clone());
        }
        if page != Some(Page::Playing) {
            let commands = [
                Command::new(Glyph::Plus, "Add a show"),
                Command::new(Glyph::Refresh, "Look for new episodes").enabled(self.checking == 0),
            ];
            match kit::footer(ctx, &commands) {
                Some(0) if page != Some(Page::Add) => self.pages.push(Page::Add),
                Some(1) => self.check_all(),
                _ => {}
            }
            if view::bar(ctx, &self.player, &now, &mut self.pictures) {
                self.pages.push(Page::Playing);
            }
        }
        match page {
            None => self.front(ctx),
            Some(Page::Show(address)) => self.show_page(ctx, &address),
            Some(Page::Episode(key)) => self.episode_page(ctx, &key),
            Some(Page::Add) => self.add_page(ctx),
            Some(Page::Playing) => {
                view::page(
                    ctx,
                    &self.player,
                    &now,
                    &mut self.pictures,
                    view::Kind::Speech,
                    |_| {},
                );
            }
        }
    }

    fn closing(&mut self) {
        self.player.end();
    }
}
