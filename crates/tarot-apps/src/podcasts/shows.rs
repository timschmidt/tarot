//! The shows someone follows, and how far they have listened.
use super::feed::{self, Feed, Item};
use crate::{
    kit::{Store, store, write_whole},
    web,
};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, hash_map::DefaultHasher},
    fs::{self, OpenOptions},
    hash::{Hash, Hasher},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering::Relaxed},
    },
};

const LIST: &str = "shows.json";
const LARGEST_FEED: u64 = 40 << 20;
const LARGEST_PICTURE: u64 = 20 << 20;

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
pub struct Heard {
    #[serde(default)]
    pub position: f64,
    #[serde(default)]
    pub played: bool,
    #[serde(default)]
    pub file: Option<PathBuf>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
pub struct Show {
    pub address: String,
    pub title: String,
    /// By the episode's id in the feed. Episodes nobody touched are not here.
    #[serde(default)]
    pub heard: BTreeMap<String, Heard>,
    /// Can be fetched again, so it is kept elsewhere.
    #[serde(skip)]
    pub feed: Feed,
}

fn named(address: &str) -> String {
    let mut name = DefaultHasher::new();
    address.hash(&mut name);
    format!("{:016x}", name.finish())
}

pub struct Shows {
    pub list: Vec<Show>,
    data: Store,
    cache: Store,
}

impl Shows {
    pub fn load(data: Store, cache: Store) -> Self {
        let mut list: Vec<Show> = data.load(LIST);
        for show in &mut list {
            show.feed = cache.load(&format!("{}.json", named(&show.address)));
            for heard in show.heard.values_mut() {
                // The user may have deleted it with another program.
                heard.file = heard.file.take().filter(|file| file.exists());
            }
        }
        Self { list, data, cache }
    }

    pub fn save(&self) -> Result<()> {
        self.data.save(LIST, &self.list)
    }

    pub fn show(&self, address: &str) -> Option<&Show> {
        self.list.iter().find(|show| show.address == address)
    }

    /// Take in a fetched feed, for a new show or a known one.
    pub fn update(&mut self, address: &str, feed: Feed) -> Result<()> {
        self.cache
            .save(&format!("{}.json", named(address)), &feed)?;
        let at = self.list.iter().position(|show| show.address == address);
        let show = match at {
            Some(at) => &mut self.list[at],
            None => {
                self.list.push(Show {
                    address: address.to_owned(),
                    ..Show::default()
                });
                self.list.last_mut().expect("just added")
            }
        };
        show.title.clone_from(&feed.title);
        show.feed = feed;
        self.list.sort_by_key(|show| show.title.to_lowercase());
        self.save()
    }

    /// Stop following a show. Its downloads go with it.
    pub fn remove(&mut self, address: &str) -> Result<()> {
        if let Some(show) = self.show(address) {
            for file in show.heard.values().filter_map(|heard| heard.file.as_ref()) {
                let _ = fs::remove_file(file);
            }
        }
        let _ = fs::remove_file(self.cache.path(&format!("{}.json", named(address))));
        let _ = fs::remove_file(self.picture(address));
        self.list.retain(|show| show.address != address);
        self.save()
    }

    pub fn picture(&self, address: &str) -> PathBuf {
        self.cache.path(&format!("{}.picture", named(address)))
    }

    pub fn heard(&self, key: &Key) -> Heard {
        let heard = self
            .show(&key.show)
            .and_then(|show| show.heard.get(&key.episode));
        heard.cloned().unwrap_or_default()
    }

    /// Change what is known about an episode, and keep it.
    pub fn set(&mut self, key: &Key, change: impl FnOnce(&mut Heard)) -> Result<()> {
        if let Some(show) = self.list.iter_mut().find(|show| show.address == key.show) {
            change(show.heard.entry(key.episode.clone()).or_default());
            show.heard.retain(|_, heard| *heard != Heard::default());
        }
        self.save()
    }

    pub fn delete_file(&mut self, key: &Key) -> Result<()> {
        if let Some(file) = self.heard(key).file
            && file.exists()
        {
            fs::remove_file(&file).with_context(|| format!("Cannot delete {}", file.display()))?;
        }
        self.set(key, |heard| heard.file = None)
    }

    /// Episodes of every show that have not been played, newest first.
    pub fn fresh(&self, most: usize) -> Vec<(Key, &Show, &Item)> {
        let mut all: Vec<_> = self
            .list
            .iter()
            .flat_map(|show| {
                let waiting =
                    |item: &&Item| !show.heard.get(&item.id).is_some_and(|heard| heard.played);
                show.feed
                    .episodes
                    .iter()
                    .filter(waiting)
                    .take(most)
                    .map(move |item| (Key::new(show, item), show, item))
            })
            .collect();
        all.sort_by_key(|(_, _, item)| std::cmp::Reverse(item.published));
        all.truncate(most);
        all
    }

    pub fn downloads(&self) -> Vec<(Key, &Show, &Item)> {
        let here = |show: &Show, item: &Item| {
            show.heard
                .get(&item.id)
                .is_some_and(|heard| heard.file.is_some())
        };
        self.list
            .iter()
            .flat_map(|show| {
                show.feed
                    .episodes
                    .iter()
                    .filter(move |item| here(show, item))
                    .map(move |item| (Key::new(show, item), show, item))
            })
            .collect()
    }

    pub fn find(&self, key: &Key) -> Option<(&Show, &Item)> {
        let show = self.show(&key.show)?;
        let item = show
            .feed
            .episodes
            .iter()
            .find(|item| item.id == key.episode)?;
        Some((show, item))
    }
}

/// One episode among all shows.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct Key {
    pub show: String,
    pub episode: String,
}

impl Key {
    pub fn new(show: &Show, item: &Item) -> Self {
        Self {
            show: show.address.clone(),
            episode: item.id.clone(),
        }
    }
    /// For the player, which knows tracks by one text. No address holds a tab.
    pub fn joined(&self) -> String {
        format!("{}\t{}", self.show, self.episode)
    }
    pub fn split(text: &str) -> Option<Self> {
        let (show, episode) = text.split_once('\t')?;
        Some(Self {
            show: show.into(),
            episode: episode.into(),
        })
    }
}

/// Fetch a feed, and its picture if that is not here yet.
pub fn fetch(address: &str, picture: &Path) -> Result<Feed> {
    let feed = feed::parse(&web::fetch(address, LARGEST_FEED)?)?;
    if let Some(from) = feed.picture.as_ref().filter(|_| !picture.exists()) {
        // A show without its picture is still a show.
        let saved = web::fetch(from, LARGEST_PICTURE).and_then(|file| {
            if let Some(folder) = picture.parent() {
                fs::create_dir_all(folder)?;
            }
            write_whole(picture, &file)
        });
        if let Err(error) = saved {
            eprintln!("No picture for {address}: {error:#}");
        }
    }
    Ok(feed)
}

#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub address: String,
    pub title: String,
    pub author: String,
}

/// Look in Apple's public directory, which lists most shows there are.
pub fn search(words: &str) -> Result<Vec<Found>> {
    let words = crate::player::escaped(words);
    let address = format!("https://itunes.apple.com/search?media=podcast&limit=50&term={words}");
    found(&web::fetch(&address, 4 << 20)?)
}

fn found(answer: &[u8]) -> Result<Vec<Found>> {
    let answer: serde_json::Value = serde_json::from_slice(answer)?;
    let results = answer["results"]
        .as_array()
        .context("The directory did not answer")?;
    let text =
        |result: &serde_json::Value, key: &str| result[key].as_str().unwrap_or_default().to_owned();
    let found = results.iter().filter_map(|result| {
        Some(Found {
            address: feed::web_address(&text(result, "feedUrl"))?,
            title: text(result, "collectionName"),
            author: text(result, "artistName"),
        })
    });
    Ok(found.collect())
}

/// Where an episode is saved.
pub fn target(folder: &Path, show: &str, item: &Item) -> PathBuf {
    let path = item.address.split(['?', '#']).next().unwrap_or_default();
    let kind = path
        .rsplit_once('.')
        .map(|(_, kind)| kind.to_ascii_lowercase());
    let kinds = ["mp3", "m4a", "aac", "ogg", "opus", "wav", "flac", "mp4"];
    let kind = kind
        .filter(|kind| kinds.contains(&kind.as_str()))
        .unwrap_or("mp3".into());
    let date = item
        .published
        .map(|at| at.strftime("%Y-%m-%d ").to_string())
        .unwrap_or_default();
    let name = store::file_name(&format!("{date}{}", item.title));
    folder
        .join(store::file_name(show))
        .join(format!("{name}.{kind}"))
}

/// Download to `target`, continuing an earlier try. False if it was cancelled.
pub fn download(
    address: &str,
    target: &Path,
    cancel: &Arc<AtomicBool>,
    mut progress: impl FnMut(f32),
) -> Result<bool> {
    ensure!(!target.exists(), "{} is here already", target.display());
    fs::create_dir_all(target.parent().context("no folder")?)?;
    let mut part = target.as_os_str().to_owned();
    part.push(".part");
    let part = PathBuf::from(part);
    let mut file = OpenOptions::new().create(true).append(true).open(&part)?;
    let have = file.metadata()?.len();
    let mut shown = -1.0;
    let done = web::download(address, &mut file, have, |done, size| {
        let at = size.map_or(0.0, |size| done as f32 / size.max(1) as f32);
        if at - shown > 0.01 {
            shown = at;
            progress(at);
        }
        !cancel.load(Relaxed)
    })?;
    if done {
        fs::rename(&part, target)?;
    } else {
        fs::remove_file(&part)?;
    }
    Ok(done)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{BufRead, BufReader, Write},
        net::TcpListener,
    };

    fn item(id: &str, day: i64) -> Item {
        Item {
            id: id.into(),
            title: id.into(),
            address: format!("https://example.org/{id}.mp3?x=.exe"),
            published: jiff::Timestamp::from_second(day * 86400).ok(),
            ..Item::default()
        }
    }

    fn feed(title: &str, episodes: Vec<Item>) -> Feed {
        Feed {
            title: title.into(),
            episodes,
            ..Feed::default()
        }
    }

    #[test]
    fn what_was_heard_survives_new_feeds_and_restarts() {
        let room = tempfile::tempdir().unwrap();
        let stores = || {
            (
                Store::at(room.path().join("data")),
                Store::at(room.path().join("cache")),
            )
        };
        let mut shows = Shows::load(stores().0, stores().1);
        shows
            .update("a", feed("Alpha", vec![item("two", 2), item("one", 1)]))
            .unwrap();
        shows
            .update("b", feed("Beta", vec![item("other", 3)]))
            .unwrap();
        let key = Key::split(&Key::new(&shows.list[0], &shows.list[0].feed.episodes[0]).joined())
            .unwrap();
        assert_eq!(key.episode, "two");
        shows.set(&key, |heard| heard.played = true).unwrap();
        shows
            .update(
                "a",
                feed(
                    "Alpha",
                    vec![item("three", 4), item("two", 2), item("one", 1)],
                ),
            )
            .unwrap();
        let shows = Shows::load(stores().0, stores().1);
        assert!(shows.heard(&key).played);
        let fresh: Vec<_> = shows
            .fresh(10)
            .iter()
            .map(|found| found.2.id.clone())
            .collect();
        assert_eq!(fresh, ["three", "other", "one"]);
    }

    #[test]
    fn leaving_a_show_deletes_its_downloads_only() {
        let room = tempfile::tempdir().unwrap();
        let mut shows = Shows::load(
            Store::at(room.path().join("data")),
            Store::at(room.path().join("cache")),
        );
        for show in ["a", "b"] {
            shows
                .update(show, feed(show, vec![item("one", 1)]))
                .unwrap();
            let file = room.path().join(show);
            fs::write(&file, "sound").unwrap();
            let key = Key {
                show: show.into(),
                episode: "one".into(),
            };
            shows.set(&key, |heard| heard.file = Some(file)).unwrap();
        }
        assert_eq!(shows.downloads().len(), 2);
        shows.remove("a").unwrap();
        assert!(!room.path().join("a").exists() && room.path().join("b").exists());
        assert_eq!(shows.downloads().len(), 1);
    }

    #[test]
    fn downloads_are_named_for_people() {
        let mut item = item("One/two: three", 1);
        item.title = "One/two: three".into();
        let path = target(Path::new("/p"), "../Show", &item);
        assert_eq!(path, Path::new("/p/Show/1970-01-02 One two three.mp3"));
    }

    #[test]
    fn the_directory_answer_is_read() {
        let answer = br#"{"resultCount":2,"results":[{"collectionName":"Tea","artistName":"Ann","feedUrl":"https://e.org/f"},{"collectionName":"No feed"}]}"#;
        let found = found(answer).unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].address, "https://e.org/f");
        assert!(super::found(b"{}").is_err());
    }

    /// Answers each request with the next of these.
    fn server(answers: Vec<Vec<u8>>) -> (String, std::thread::JoinHandle<Vec<String>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}/a.mp3", listener.local_addr().unwrap());
        let thread = std::thread::spawn(move || {
            answers
                .into_iter()
                .map(|answer| {
                    let (mut stream, _) = listener.accept().unwrap();
                    let mut request = String::new();
                    let mut lines = BufReader::new(stream.try_clone().unwrap());
                    while lines.read_line(&mut request).unwrap() > 2 {}
                    stream.write_all(&answer).unwrap();
                    request
                })
                .collect()
        });
        (address, thread)
    }

    #[test]
    fn a_broken_download_continues_where_it_stopped() {
        let room = tempfile::tempdir().unwrap();
        let target = room.path().join("show/a.mp3");
        let cancel = Arc::new(AtomicBool::new(false));
        let (address, server) = server(vec![
            b"HTTP/1.1 200 OK\r\nContent-Length: 10\r\n\r\n01234".to_vec(),
            b"HTTP/1.1 206 Partial\r\nContent-Length: 5\r\n\r\n56789".to_vec(),
        ]);
        assert!(download(&address, &target, &cancel, |_| {}).is_err());
        assert!(!target.exists());
        assert!(download(&address, &target, &cancel, |_| {}).unwrap());
        assert_eq!(fs::read(&target).unwrap(), b"0123456789");
        let requests = server.join().unwrap();
        assert!(
            requests[1].to_lowercase().contains("range: bytes=5-"),
            "{requests:?}"
        );
        assert!(download(&address, &target, &cancel, |_| {}).is_err());
    }
}
