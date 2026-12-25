//! Plays the music in the user's music folder.
mod library;

use crate::{
    kit::{self, App, Command, Glyph, Header, Identity, Pictures, Row, Store, Tasks},
    player::{self, Location, Player, Track, view},
};
use anyhow::Result;
use eframe::egui;
use library::{Library, Song};
use std::{path::PathBuf, sync::Arc};

pub static IDENTITY: Identity = Identity {
    id: "org.tarot.Music",
    name: "Music",
    icon: include_str!("../../../../docs/Tarot_Design_Packet/icons/music.svg"),
};

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Albums,
    Artists,
    Songs,
}

/// The pages on top of the tabs, each with its place in the library.
#[derive(Clone, PartialEq)]
enum Page {
    Artist(String),
    Album(String, String),
    Playing,
    Queue,
}

pub struct Music {
    folder: PathBuf,
    cache: Store,
    player: Player,
    pictures: Pictures,
    scans: Tasks<Result<Library>>,
    library: Library,
    tab: Tab,
    pages: Vec<Page>,
    search: Option<String>,
}

fn track(song: &Song) -> Arc<Track> {
    Arc::new(Track {
        key: song.path.to_string_lossy().into_owned(),
        location: Location::File(song.path.clone()),
        title: song.title.clone(),
        artist: song.artist.clone(),
        album: song.album.clone(),
        picture: song.cover.clone(),
        seconds: (song.seconds > 0.0).then_some(song.seconds),
    })
}

/// A different order each time; nobody needs it to be secret.
fn shuffle<T>(list: &mut [T], mut seed: u64) {
    for end in (1..list.len()).rev() {
        seed = seed
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        list.swap(end, (seed >> 33) as usize % (end + 1));
    }
}

fn seed() -> u64 {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    now.map_or(1, |now| now.as_nanos() as u64)
}

fn songs(count: usize) -> String {
    format!("{count} {}", if count == 1 { "song" } else { "songs" })
}

impl Music {
    pub fn new(ctx: &egui::Context) -> Self {
        let player = Player::new(IDENTITY.name, |_| {});
        player::announce(&player, IDENTITY.name, IDENTITY.id);
        let folder = kit::store::user_folder("XDG_MUSIC_DIR", "Music");
        Self::with(ctx, player, folder, Store::cache("music"))
    }

    fn with(ctx: &egui::Context, player: Player, folder: PathBuf, cache: Store) -> Self {
        let mut music = Self {
            library: Library::load(&cache),
            folder,
            cache,
            player,
            pictures: Pictures::new(ctx, 512),
            scans: Tasks::new(ctx),
            tab: Tab::Albums,
            pages: Vec::new(),
            search: None,
        };
        music.scan();
        music
    }

    fn scan(&mut self) {
        if !self.scans.busy() {
            let (folder, cache) = (self.folder.clone(), self.cache.clone());
            self.scans.spawn(move || Library::scan(&folder, &cache));
        }
    }

    fn play(&self, songs: &[usize], first: usize) {
        let queue = songs
            .iter()
            .map(|index| track(&self.library.songs[*index]))
            .collect();
        self.player.play(queue, first, 0.0);
    }

    fn play_shuffled(&self, songs: &[usize]) {
        let mut songs = songs.to_vec();
        shuffle(&mut songs, seed());
        self.play(&songs, 0);
    }

    /// Songs as rows. Touching one plays the list from there.
    fn song_rows(&mut self, ui: &mut egui::Ui, songs: &[usize], numbered: bool) {
        let playing = self.player.now().track().map(|track| track.key.clone());
        let height = if numbered { 46.0 } else { 56.0 };
        rows(ui, songs.len(), height, |ui, at| {
            let song = &self.library.songs[songs[at]];
            let length = if song.seconds > 0.0 {
                kit::clock(song.seconds)
            } else {
                String::new()
            };
            let current = playing.as_deref() == Some(&*song.path.to_string_lossy());
            let title = match numbered && song.number.1 > 0 {
                true => format!("{}  {}", song.number.1, song.title),
                false => song.title.clone(),
            };
            let mut row = Row::new(&title).detail(&length).marked(current);
            if !numbered {
                let by = if song.artist.is_empty() {
                    &song.album
                } else {
                    &song.artist
                };
                row = row.subtitle(if by.is_empty() { "Unknown artist" } else { by });
            }
            if row.show(ui, ("song", at)).opened {
                self.play(songs, at);
            }
        });
    }

    fn album_rows(&mut self, ui: &mut egui::Ui, albums: &[usize], of_artist: bool) {
        rows(ui, albums.len(), 56.0, |ui, at| {
            let album = &self.library.albums[albums[at]];
            let year = if album.year > 0 {
                album.year.to_string()
            } else {
                String::new()
            };
            let count = songs(album.songs.len());
            let art = view::cover(&mut self.pictures, ui.ctx(), album.cover.as_ref());
            let row = Row::new(&album.title)
                .subtitle(if of_artist { &count } else { &album.artist })
                .detail(&year)
                .picture(art, Glyph::Note);
            if row.show(ui, ("album", at)).opened {
                let page = Page::Album(album.artist.clone(), album.title.clone());
                self.pages.push(page);
            }
        });
    }

    fn front(&mut self, ctx: &egui::Context) {
        if let Some(search) = &mut self.search {
            egui::TopBottomPanel::top("search")
                .frame(egui::Frame::NONE.fill(kit::roles().page))
                .show(ctx, |ui| {
                    kit::inset(ui, |ui| {
                        let field = kit::field(ui, search, "Search music", Some(Glyph::Search));
                        if search.is_empty() && !ctx.memory(|memory| memory.focused().is_some()) {
                            field.request_focus();
                        }
                    });
                });
            let found = self.library.find(search);
            kit::scroll(ctx, "found", |ui| self.song_rows(ui, &found, false));
            return;
        }
        let tabs = [
            (Tab::Albums, "Albums"),
            (Tab::Artists, "Artists"),
            (Tab::Songs, "Songs"),
        ];
        kit::tabs(ctx, &tabs, &mut self.tab);
        if self.library.songs.is_empty() {
            let folder = self
                .folder
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            kit::page(ctx, |ui| match self.scans.busy() {
                true => kit::empty(ui, Glyph::Note, "Looking for music…", ""),
                false => kit::empty(
                    ui,
                    Glyph::Note,
                    "No music yet",
                    &format!("Copy songs into the folder “{folder}”, for example over USB."),
                ),
            });
            return;
        }
        kit::scroll(ctx, self.tab as u8, |ui| match self.tab {
            Tab::Albums => {
                let albums: Vec<usize> = (0..self.library.albums.len()).collect();
                self.album_rows(ui, &albums, false);
            }
            Tab::Songs => {
                let songs: Vec<usize> = (0..self.library.songs.len()).collect();
                self.song_rows(ui, &songs, false);
            }
            Tab::Artists => rows(ui, self.library.artists.len(), 46.0, |ui, at| {
                let (name, albums) = &self.library.artists[at];
                let count = albums
                    .iter()
                    .map(|album| self.library.albums[*album].songs.len())
                    .sum();
                if Row::new(name)
                    .detail(&songs(count))
                    .show(ui, ("artist", at))
                    .opened
                {
                    self.pages.push(Page::Artist(name.clone()));
                }
            }),
        });
    }

    /// The songs that the page shows, for playing all of them.
    fn listed(&self) -> Vec<usize> {
        match self.pages.last() {
            None => match &self.search {
                Some(search) => self.library.find(search),
                None => (0..self.library.songs.len()).collect(),
            },
            Some(Page::Album(artist, title)) => self
                .album(artist, title)
                .map(|album| album.songs.clone())
                .unwrap_or_default(),
            Some(Page::Artist(name)) => {
                let albums = self.artist(name).into_iter().flatten();
                albums
                    .flat_map(|album| self.library.albums[*album].songs.clone())
                    .collect()
            }
            _ => Vec::new(),
        }
    }

    fn album(&self, artist: &str, title: &str) -> Option<&library::Album> {
        let same = |album: &&library::Album| album.artist == artist && album.title == title;
        self.library.albums.iter().find(same)
    }

    fn artist(&self, name: &str) -> Option<&Vec<usize>> {
        let mut artists = self.library.artists.iter();
        artists
            .find(|artist| artist.0 == name)
            .map(|artist| &artist.1)
    }

    fn list_footer(&mut self, ctx: &egui::Context) {
        let some = !self.library.songs.is_empty();
        let commands = [
            Command::new(Glyph::Shuffle, "Shuffle").enabled(some),
            Command::new(Glyph::Search, "Search")
                .enabled(some)
                .lit(self.search.is_some()),
            Command::new(Glyph::Refresh, "Look for new music").enabled(!self.scans.busy()),
        ];
        match kit::footer(ctx, &commands) {
            Some(0) => self.play_shuffled(&self.listed()),
            Some(1) => {
                self.pages.clear();
                self.search = match self.search {
                    Some(_) => None,
                    None => Some(String::new()),
                };
            }
            Some(_) => self.scan(),
            None => {}
        }
    }
}

/// Rows of one height; only those in view are made.
fn rows(ui: &mut egui::Ui, count: usize, height: f32, mut add: impl FnMut(&mut egui::Ui, usize)) {
    let top = ui.next_widget_position().y;
    let view = ui.clip_rect();
    let first = (((view.top() - top) / height).floor().max(0.0) as usize).min(count);
    let last = (((view.bottom() - top) / height).ceil().max(0.0) as usize).min(count);
    ui.add_space(first as f32 * height);
    for at in first..last {
        add(ui, at);
    }
    ui.add_space((count - last) as f32 * height);
}

impl App for Music {
    fn update(&mut self, ctx: &egui::Context, icon: egui::TextureId) {
        self.pictures.poll(ctx);
        while let Some(found) = self.scans.poll() {
            match found {
                Ok(library) => self.library = library,
                Err(error) => kit::notice(ctx, error.to_string()),
            }
        }
        let now = self.player.now();
        if now.track().is_none() {
            self.pages
                .retain(|page| !matches!(page, Page::Playing | Page::Queue));
        }
        let page = self.pages.last().cloned();
        let title = match &page {
            None => IDENTITY.name,
            Some(Page::Artist(name)) => name,
            Some(Page::Album(_, title)) => title,
            Some(Page::Playing) => "Now playing",
            Some(Page::Queue) => "Up next",
        };
        let header = Header {
            title,
            back: page.is_some() || self.search.is_some(),
            action: (page == Some(Page::Playing)).then_some("Queue"),
        };
        let touched = kit::header(ctx, icon, &header);
        if touched.back && self.pages.pop().is_none() {
            self.search = None;
        }
        if touched.action {
            self.pages.push(Page::Queue);
        }
        if !matches!(page, Some(Page::Playing)) {
            self.list_footer(ctx);
            if view::bar(ctx, &self.player, &now, &mut self.pictures) {
                self.pages.push(Page::Playing);
            }
        }
        match page {
            None => self.front(ctx),
            Some(Page::Artist(name)) => {
                let albums = self.artist(&name).cloned().unwrap_or_default();
                kit::scroll(ctx, &name, |ui| self.album_rows(ui, &albums, true));
            }
            Some(Page::Album(artist, title)) => {
                let songs = self.listed();
                kit::scroll(ctx, (&artist, &title), |ui| {
                    kit::section(ui, &artist);
                    self.song_rows(ui, &songs, true);
                });
            }
            Some(Page::Playing) => {
                let player = &self.player;
                view::page(
                    ctx,
                    player,
                    &now,
                    &mut self.pictures,
                    view::Kind::Music,
                    |_| {},
                );
            }
            Some(Page::Queue) => {
                kit::scroll(ctx, "queue", |ui| {
                    rows(ui, now.queue.len(), 56.0, |ui, at| {
                        let track = &now.queue[at];
                        let row = Row::new(&track.title)
                            .subtitle(&track.artist)
                            .marked(at == now.index);
                        if row.show(ui, at).opened {
                            self.player.play(now.queue.clone(), at, 0.0);
                        }
                    });
                });
            }
        }
    }

    fn closing(&mut self) {
        self.player.end();
    }
}
