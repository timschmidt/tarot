//! The songs in the user's music folder, with their tags and covers.
use crate::kit::{Store, store};
use anyhow::Result;
use lofty::{
    file::{AudioFile, TaggedFileExt},
    picture::PictureType,
    prelude::Accessor,
    tag::{ItemKey, Tag},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashMap, hash_map::DefaultHasher},
    fs,
    hash::{Hash, Hasher},
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
};

const KINDS: &[&str] = &[
    "mp3", "m4a", "m4b", "aac", "ogg", "oga", "opus", "flac", "wav", "aiff", "aif", "wma", "ape",
    "wv", "mpc",
];
const INDEX: &str = "library.json";
const DEEPEST: usize = 12;
const MOST: usize = 100_000;

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
pub struct Song {
    pub path: PathBuf,
    /// Change time and size: when either differs, the tags are read again.
    stamp: (i64, u64),
    pub title: String,
    pub artist: String,
    pub album: String,
    /// Whose album it is, when several artists are on it.
    pub album_artist: String,
    pub number: (u32, u32),
    pub year: u32,
    pub seconds: f64,
    pub cover: Option<PathBuf>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Album {
    pub title: String,
    pub artist: String,
    pub year: u32,
    pub cover: Option<PathBuf>,
    /// Indexes into `Library::songs`, in playing order.
    pub songs: Vec<usize>,
}

#[derive(Debug, Default)]
pub struct Library {
    /// By title.
    pub songs: Vec<Song>,
    pub albums: Vec<Album>,
    /// Each artist with the indexes of their albums.
    pub artists: Vec<(String, Vec<usize>)>,
}

/// "The Beatles" belongs under B, and case does not matter.
fn order(text: &str) -> String {
    let text = text.to_lowercase();
    text.strip_prefix("the ").unwrap_or(&text).to_owned()
}

impl Library {
    pub fn new(mut songs: Vec<Song>) -> Self {
        songs.sort_by_cached_key(|song| (order(&song.title), song.path.clone()));
        let mut albums: BTreeMap<(String, String, PathBuf), Vec<usize>> = BTreeMap::new();
        for (index, song) in songs.iter().enumerate() {
            let artist = song.owner();
            // Untitled albums are folders; titled ones may span several.
            let folder = match song.album.is_empty() {
                true => song
                    .path
                    .parent()
                    .map(Path::to_path_buf)
                    .unwrap_or_default(),
                false => PathBuf::new(),
            };
            albums
                .entry((order(&song.album), order(artist), folder))
                .or_default()
                .push(index);
        }
        let albums: Vec<Album> = albums
            .into_iter()
            .map(|((_, _, folder), mut indexes)| {
                indexes.sort_by_key(|index| (songs[*index].number, songs[*index].path.clone()));
                let first = &songs[indexes[0]];
                let title = match first.album.is_empty() {
                    true => folder.file_name().map_or("Unknown album".into(), |name| {
                        name.to_string_lossy().into_owned()
                    }),
                    false => first.album.clone(),
                };
                Album {
                    title,
                    artist: first.owner().to_owned(),
                    year: indexes
                        .iter()
                        .map(|index| songs[*index].year)
                        .max()
                        .unwrap_or(0),
                    cover: indexes.iter().find_map(|index| songs[*index].cover.clone()),
                    songs: indexes,
                }
            })
            .collect();
        let mut artists: BTreeMap<String, (String, Vec<usize>)> = BTreeMap::new();
        for (index, album) in albums.iter().enumerate() {
            let (_, list) = artists
                .entry(order(&album.artist))
                .or_insert_with(|| (album.artist.clone(), Vec::new()));
            list.push(index);
        }
        let mut artists: Vec<_> = artists.into_values().collect();
        for (_, list) in &mut artists {
            list.sort_by_key(|index| albums[*index].year);
        }
        Self {
            songs,
            albums,
            artists,
        }
    }

    /// What the last scan found.
    pub fn load(cache: &Store) -> Self {
        Self::new(cache.load(INDEX))
    }

    /// Look through the folder. Files that have not changed are not opened.
    pub fn scan(folder: &Path, cache: &Store) -> Result<Self> {
        let known: Vec<Song> = cache.load(INDEX);
        let known: HashMap<PathBuf, Song> = known
            .into_iter()
            .map(|song| (song.path.clone(), song))
            .collect();
        let covers = cache.path("covers");
        cache.folder()?;
        fs::create_dir_all(&covers)?;
        let mut songs = Vec::new();
        for (path, stamp) in files(folder) {
            let song = match known.get(&path) {
                Some(song) if song.stamp == stamp => song.clone(),
                _ => read(&path, stamp, &covers),
            };
            songs.push(song);
        }
        cache.save(INDEX, &songs)?;
        Ok(Self::new(songs))
    }

    /// Songs whose title, artist or album has every word of the search.
    pub fn find(&self, search: &str) -> Vec<usize> {
        let words: Vec<String> = search.split_whitespace().map(str::to_lowercase).collect();
        let matches = |song: &Song| {
            let text = format!("{}\n{}\n{}", song.title, song.artist, song.album).to_lowercase();
            words.iter().all(|word| text.contains(word))
        };
        (0..self.songs.len())
            .filter(|index| matches(&self.songs[*index]))
            .collect()
    }
}

impl Song {
    fn owner(&self) -> &str {
        [&self.album_artist, &self.artist]
            .into_iter()
            .find(|name| !name.is_empty())
            .map_or("Unknown artist", String::as_str)
    }
}

/// Every music file under a folder. Links to folders are not followed.
fn files(folder: &Path) -> Vec<(PathBuf, (i64, u64))> {
    let mut found = Vec::new();
    let mut folders = vec![(folder.to_path_buf(), 0)];
    while let Some((folder, depth)) = folders.pop() {
        for entry in fs::read_dir(&folder).into_iter().flatten().flatten() {
            let path = entry.path();
            let hidden = entry.file_name().as_encoded_bytes().starts_with(b".");
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if hidden {
                continue;
            }
            if kind.is_dir() {
                if depth < DEEPEST {
                    folders.push((path, depth + 1));
                }
                continue;
            }
            let music = path
                .extension()
                .and_then(|kind| kind.to_str())
                .is_some_and(|kind| KINDS.contains(&kind.to_ascii_lowercase().as_str()));
            if let Some(about) = fs::metadata(&path)
                .ok()
                .filter(|about| music && about.is_file())
            {
                found.push((path, (about.mtime(), about.size())));
            }
            if found.len() >= MOST {
                return found;
            }
        }
    }
    found
}

fn read(path: &Path, stamp: (i64, u64), covers: &Path) -> Song {
    let mut song = Song {
        path: path.to_owned(),
        stamp,
        ..Song::default()
    };
    // A file without readable tags is still a song. Its name is all there is.
    if let Ok(file) = lofty::read_from_path(path) {
        song.seconds = file.properties().duration().as_secs_f64();
        if let Some(tag) = file.primary_tag().or(file.first_tag()) {
            take_tags(&mut song, tag);
            song.cover = embedded_cover(tag, covers);
        }
    }
    if song.title.is_empty() {
        let name = path.file_stem().unwrap_or_default();
        song.title = name.to_string_lossy().into_owned();
    }
    if song.cover.is_none() {
        song.cover = path.parent().and_then(folder_cover);
    }
    song
}

fn take_tags(song: &mut Song, tag: &Tag) {
    let text = |value: Option<std::borrow::Cow<str>>| value.unwrap_or_default().trim().to_owned();
    song.title = text(tag.title());
    song.artist = text(tag.artist());
    song.album = text(tag.album());
    song.album_artist = text(tag.get_string(&ItemKey::AlbumArtist).map(Into::into));
    song.number = (tag.disk().unwrap_or(1), tag.track().unwrap_or(0));
    song.year = tag.year().unwrap_or(0);
}

/// Pictures inside files are written out once, named by their contents.
fn embedded_cover(tag: &Tag, covers: &Path) -> Option<PathBuf> {
    let pictures = tag.pictures();
    let front = |picture: &&lofty::picture::Picture| picture.pic_type() == PictureType::CoverFront;
    let picture = pictures.iter().find(front).or(pictures.first())?;
    let mut name = DefaultHasher::new();
    picture.data().hash(&mut name);
    let path = covers.join(format!("{:016x}", name.finish()));
    if !path.exists() {
        store::write_whole(&path, picture.data()).ok()?;
    }
    Some(path)
}

fn folder_cover(folder: &Path) -> Option<PathBuf> {
    let names = ["cover", "folder", "front", "album"];
    fs::read_dir(folder)
        .ok()?
        .flatten()
        .map(|entry| entry.path())
        .find(|path| {
            let part = |part: Option<&std::ffi::OsStr>| {
                part.and_then(|part| part.to_str())
                    .unwrap_or_default()
                    .to_ascii_lowercase()
            };
            names.contains(&part(path.file_stem()).as_str())
                && ["jpg", "jpeg", "png", "webp"].contains(&part(path.extension()).as_str())
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(title: &str, artist: &str, album: &str, number: u32, year: u32) -> Song {
        Song {
            path: format!("/m/{album}/{number} {title}.mp3").into(),
            title: title.into(),
            artist: artist.into(),
            album: album.into(),
            number: (1, number),
            year,
            ..Song::default()
        }
    }

    #[test]
    fn songs_are_grouped_into_albums_and_artists() {
        let mut guest = song("Duet", "Ann & Guest", "Blue", 2, 1990);
        guest.album_artist = "Ann".into();
        let library = Library::new(vec![
            song("Zebra", "Ann", "Blue", 1, 1990),
            guest,
            song("Early", "Ann", "Amber", 1, 1980),
            song("The End", "The Band", "Last", 1, 2000),
        ]);
        let titles: Vec<_> = library
            .albums
            .iter()
            .map(|album| album.title.as_str())
            .collect();
        assert_eq!(titles, ["Amber", "Blue", "Last"]);
        let blue = &library.albums[1];
        let order: Vec<_> = blue
            .songs
            .iter()
            .map(|at| library.songs[*at].title.as_str())
            .collect();
        assert_eq!(order, ["Zebra", "Duet"]);
        assert_eq!(library.artists[0], ("Ann".into(), vec![0, 1]));
        assert_eq!(library.artists[1].0, "The Band");
        let found = library.find("ann BLUE");
        assert_eq!(found.len(), 2);
        assert_eq!(library.find("").len(), 4);
    }

    #[test]
    fn a_folder_is_scanned_once_and_again_when_files_change() {
        let room = tempfile::tempdir().unwrap();
        let (music, cache) = (
            room.path().join("Music"),
            Store::at(room.path().join("cache")),
        );
        fs::create_dir_all(music.join("Trip/.hidden")).unwrap();
        fs::write(music.join("Trip/first song.mp3"), "no tags").unwrap();
        fs::write(music.join("Trip/.hidden/x.mp3"), "").unwrap();
        fs::write(music.join("Trip/notes.txt"), "").unwrap();
        fs::write(music.join("Trip/Cover.JPG"), "picture").unwrap();
        std::os::unix::fs::symlink(&music, music.join("loop")).unwrap();
        let library = Library::scan(&music, &cache).unwrap();
        assert_eq!(library.songs.len(), 1);
        assert_eq!(library.songs[0].title, "first song");
        assert_eq!(library.albums[0].title, "Trip");
        assert_eq!(library.albums[0].cover, Some(music.join("Trip/Cover.JPG")));
        assert_eq!(Library::load(&cache).songs, library.songs);
        fs::remove_file(music.join("Trip/first song.mp3")).unwrap();
        assert!(Library::scan(&music, &cache).unwrap().albums.is_empty());
    }
}
