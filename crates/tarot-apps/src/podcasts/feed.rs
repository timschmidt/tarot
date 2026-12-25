//! Reads podcast feeds: RSS with the tags podcasts add to it. Feeds come from anyone,
//! and many are not quite right, so anything readable is taken.
use anyhow::{Result, ensure};
use quick_xml::{
    Reader, XmlVersion,
    escape::resolve_html5_entity,
    events::{BytesStart, Event},
};
use serde::{Deserialize, Serialize};

const MOST_EPISODES: usize = 1000;
const LONGEST_TEXT: usize = 20_000;

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
pub struct Feed {
    pub title: String,
    pub author: String,
    pub about: String,
    pub picture: Option<String>,
    /// Newest first.
    pub episodes: Vec<Item>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
pub struct Item {
    /// What the feed knows it by.
    pub id: String,
    pub title: String,
    pub about: String,
    pub address: String,
    pub published: Option<jiff::Timestamp>,
    pub seconds: Option<f64>,
    pub size: Option<u64>,
}

pub fn parse(document: &[u8]) -> Result<Feed> {
    let mut reader = Reader::from_reader(document);
    let config = reader.config_mut();
    config.check_end_names = false;
    config.allow_unmatched_ends = true;
    config.allow_dangling_amp = true;
    let mut feed = Feed::default();
    let mut item: Option<Item> = None;
    let mut path: Vec<String> = Vec::new();
    let mut text = String::new();
    let mut known = false;
    // Where reading fails, whatever came before it still counts.
    while let Ok(event) = reader.read_event() {
        match event {
            Event::Eof => break,
            Event::Start(start) => {
                let name = name(&start);
                known |= matches!(name.as_str(), "rss" | "channel");
                opened(&name, &start, &path, &mut feed, item.as_mut());
                if name == "item" {
                    item = Some(Item::default());
                }
                // A flood of tags that are never closed must not grow this for ever.
                if path.len() < 64 {
                    path.push(name);
                }
                text.clear();
            }
            Event::Empty(start) => opened(&name(&start), &start, &path, &mut feed, item.as_mut()),
            Event::Text(part) => add(&mut text, &String::from_utf8_lossy(&part)),
            Event::CData(part) => add(&mut text, &String::from_utf8_lossy(&part)),
            Event::GeneralRef(part) => {
                let name = String::from_utf8_lossy(&part).into_owned();
                let number = part.resolve_char_ref().ok().flatten().map(String::from);
                match number.or_else(|| resolve_html5_entity(&name).map(Into::into)) {
                    Some(character) => add(&mut text, &character),
                    None => add(&mut text, &format!("&{name};")),
                }
            }
            Event::End(end) => {
                let name = String::from_utf8_lossy(end.name().as_ref()).to_lowercase();
                // Close everything that the feed forgot to.
                if let Some(at) = path.iter().rposition(|open| *open == name) {
                    path.truncate(at);
                }
                closed(&name, text.trim(), &path, &mut feed, &mut item);
                text.clear();
            }
            _ => {}
        }
        if feed.episodes.len() >= MOST_EPISODES {
            break;
        }
    }
    ensure!(known, "This address is not a podcast feed");
    let dated = |item: &Item| item.published.map_or(i64::MIN, |at| at.as_second());
    // Feeds without dates keep their order.
    feed.episodes
        .sort_by_key(|item| std::cmp::Reverse(dated(item)));
    if feed.title.is_empty() {
        feed.title = "Untitled podcast".into();
    }
    Ok(feed)
}

fn add(text: &mut String, part: &str) {
    if text.len() < LONGEST_TEXT {
        text.push_str(part);
    }
}

fn name(start: &BytesStart) -> String {
    String::from_utf8_lossy(start.name().as_ref()).to_lowercase()
}

fn attribute(start: &BytesStart, wanted: &str) -> Option<String> {
    let attribute = start.html_attributes().flatten().find(|attribute| {
        attribute
            .key
            .as_ref()
            .eq_ignore_ascii_case(wanted.as_bytes())
    })?;
    let value = attribute.normalized_value_with(XmlVersion::Implicit1_0, 1, resolve_html5_entity);
    let value = value.map_or_else(
        |_| String::from_utf8_lossy(&attribute.value).into_owned(),
        |value| value.into_owned(),
    );
    Some(value.trim().to_owned())
}

pub fn web_address(address: &str) -> Option<String> {
    let address = address.trim();
    let lower = address.get(..8).unwrap_or(address).to_ascii_lowercase();
    (address.len() < 4000
        && (lower.starts_with("https://") || lower.starts_with("http://"))
        && !address.contains(char::is_whitespace))
    .then(|| address.to_owned())
}

fn opened(
    name: &str,
    start: &BytesStart,
    path: &[String],
    feed: &mut Feed,
    item: Option<&mut Item>,
) {
    match (name, item) {
        ("enclosure", Some(item)) if item.address.is_empty() => {
            let kind = attribute(start, "type").unwrap_or_default();
            let sound = kind.is_empty()
                || kind.starts_with("audio/")
                || kind.starts_with("video/")
                || kind == "application/octet-stream"
                || kind == "application/ogg";
            let address = attribute(start, "url").and_then(|address| web_address(&address));
            if let Some(address) = address.filter(|_| sound) {
                item.address = address;
                item.size = attribute(start, "length")
                    .and_then(|size| size.parse().ok())
                    .filter(|size| *size > 1000);
            }
        }
        ("itunes:image", None) if path.last().is_some_and(|last| last == "channel") => {
            if let Some(picture) =
                attribute(start, "href").and_then(|address| web_address(&address))
            {
                feed.picture = Some(picture);
            }
        }
        _ => {}
    }
}

fn closed(name: &str, text: &str, path: &[String], feed: &mut Feed, item: &mut Option<Item>) {
    let parent = path.last().map_or("", String::as_str);
    if name == "item" {
        if let Some(mut done) = item.take()
            && !done.address.is_empty()
        {
            if done.id.is_empty() {
                done.id.clone_from(&done.address);
            }
            if done.title.is_empty() {
                done.title = "Untitled".into();
            }
            if !feed
                .episodes
                .iter()
                .rev()
                .take(50)
                .any(|other| other.id == done.id)
            {
                feed.episodes.push(done);
            }
        }
        return;
    }
    if text.is_empty() {
        return;
    }
    if let Some(item) = item {
        match name {
            "title" if parent == "item" => item.title = plain(text),
            "guid" => item.id = text.to_owned(),
            "pubdate" => item.published = date(text),
            "itunes:duration" => item.seconds = duration(text),
            // The longest of the several descriptions says the most.
            "description" | "content:encoded" | "itunes:summary" => {
                let about = plain(text);
                if about.len() > item.about.len() {
                    item.about = about;
                }
            }
            _ => {}
        }
    } else if parent == "channel" {
        match name {
            "title" => feed.title = plain(text),
            "itunes:author" => feed.author = plain(text),
            "description" => feed.about = plain(text),
            _ => {}
        }
    } else if (parent, name) == ("image", "url") && feed.picture.is_none() {
        feed.picture = web_address(text);
    }
}

/// `Tue, 01 Dec 2026 09:00:00 GMT`, with the liberties feeds take.
fn date(text: &str) -> Option<jiff::Timestamp> {
    static PARSER: jiff::fmt::rfc2822::DateTimeParser =
        jiff::fmt::rfc2822::DateTimeParser::new().relaxed_weekday(true);
    PARSER
        .parse_timestamp(text)
        .ok()
        .or_else(|| text.parse().ok())
}

/// `3725`, `62:05` or `1:02:05`.
fn duration(text: &str) -> Option<f64> {
    let mut seconds = 0.0;
    for (index, part) in text.split(':').enumerate() {
        let part: f64 = part.trim().parse().ok()?;
        if index > 2 || !(0.0..1e7).contains(&part) {
            return None;
        }
        seconds = seconds * 60.0 + part;
    }
    (seconds > 0.0).then_some(seconds)
}

/// Text without its HTML, with a line for every paragraph.
pub fn plain(html: &str) -> String {
    let mut text = String::with_capacity(html.len());
    let mut rest = html;
    while let Some(at) = rest.find(['<', '&']) {
        text.push_str(&rest[..at]);
        rest = &rest[at..];
        if rest.starts_with('&') {
            let end = rest
                .char_indices()
                .take(12)
                .find(|(_, character)| *character == ';');
            let character = end.and_then(|(end, _)| {
                let name = &rest[1..end];
                let number = name.strip_prefix('#').and_then(|number| {
                    match number.strip_prefix(['x', 'X']) {
                        Some(hex) => u32::from_str_radix(hex, 16).ok(),
                        None => number.parse().ok(),
                    }
                });
                let character = number.and_then(char::from_u32).map(String::from);
                character
                    .or_else(|| resolve_html5_entity(name).map(Into::into))
                    .map(|text| (end, text))
            });
            match character {
                Some((end, character)) => {
                    text.push_str(&character);
                    rest = &rest[end + 1..];
                }
                None => {
                    text.push('&');
                    rest = &rest[1..];
                }
            }
            continue;
        }
        let tag = rest[1..].trim_start_matches('/');
        let named = tag.starts_with(|first: char| first.is_ascii_alphabetic() || first == '!');
        match rest.find('>').filter(|_| named) {
            Some(end) => {
                let tag: String = tag
                    .chars()
                    .take_while(char::is_ascii_alphanumeric)
                    .collect();
                if ["p", "br", "div", "li", "h1", "h2", "h3", "h4", "ul", "ol"]
                    .contains(&tag.to_ascii_lowercase().as_str())
                {
                    text.push('\n');
                }
                rest = &rest[end + 1..];
            }
            None => {
                text.push('<');
                rest = &rest[1..];
            }
        }
    }
    text.push_str(rest);
    let mut lines: Vec<String> = Vec::new();
    for line in text.lines() {
        let line = line.split_whitespace().collect::<Vec<_>>().join(" ");
        if !line.is_empty() || lines.last().is_some_and(|last| !last.is_empty()) {
            lines.push(line);
        }
    }
    lines.join("\n").trim().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    const FEED: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<rss version="2.0" xmlns:itunes="http://www.itunes.com/dtds/podcast-1.0.dtd"><channel>
<title>Tea &amp; Maps</title><itunes:author>Ann</itunes:author>
<description><![CDATA[<p>Two friends,<br/>one map.</p>]]></description>
<image><url>https://example.org/small.png</url><title>Not the title</title></image>
<itunes:image href="https://example.org/cover.jpg?a=1&amp;b=2"/>
<item><title>First &#8211; a start</title><guid isPermaLink="false">one</guid>
<pubDate>Tue, 01 Dec 2026 09:00:00 GMT</pubDate><itunes:duration>1:02:05</itunes:duration>
<enclosure url="https://example.org/1.mp3" length="5000000" type="audio/mpeg"/></item>
<item><title>No sound</title><guid>text</guid></item>
<item><title>Second</title><pubDate>Fri, 04 Dec 2026 09:00:00 +0100</pubDate>
<description>Short</description><content:encoded><![CDATA[<h2>Longer</h2>&lt;text&gt; &amp; more]]></content:encoded>
<enclosure url="http://example.org/2.mp3" type="audio/mpeg"/><itunes:duration>90</itunes:duration></item>
</channel></rss>"#;

    #[test]
    fn a_feed_gives_its_episodes_newest_first() {
        let feed = parse(FEED.as_bytes()).unwrap();
        assert_eq!(
            (feed.title.as_str(), feed.author.as_str()),
            ("Tea & Maps", "Ann")
        );
        assert_eq!(feed.about, "Two friends,\none map.");
        assert_eq!(
            feed.picture.unwrap(),
            "https://example.org/cover.jpg?a=1&b=2"
        );
        let [second, first] = &feed.episodes[..] else {
            panic!("{:?}", feed.episodes)
        };
        assert_eq!(first.title, "First – a start");
        assert_eq!(
            (first.id.as_str(), first.seconds, first.size),
            ("one", Some(3725.0), Some(5_000_000))
        );
        assert_eq!(second.id, "http://example.org/2.mp3");
        assert_eq!(
            (second.seconds, second.about.as_str()),
            (Some(90.0), "Longer\n<text> & more")
        );
        assert_eq!(
            second.published.unwrap().to_string(),
            "2026-12-04T08:00:00Z"
        );
    }

    #[test]
    fn broken_feeds_give_what_they_have() {
        let cut = &FEED[..FEED.find("<item><title>No sound").unwrap() + 20];
        assert_eq!(parse(cut.as_bytes()).unwrap().episodes.len(), 1);
        let unclosed = "<rss><channel><title>A & B</title><item><title>x<enclosure url='https://e.org/a'></item></channel>";
        let feed = parse(unclosed.as_bytes()).unwrap();
        assert_eq!((feed.title.as_str(), feed.episodes.len()), ("A & B", 1));
        assert!(parse(b"<html><body>Not found</body></html>").is_err());
        assert!(parse(b"").is_err());
        let local =
            "<rss><channel><item><enclosure url='file:///etc/passwd'/></item></channel></rss>";
        assert!(parse(local.as_bytes()).unwrap().episodes.is_empty());
    }

    #[test]
    fn html_becomes_text() {
        assert_eq!(plain("a < b &amp; c &nope; &#x41;"), "a < b & c &nope; A");
        assert_eq!(plain("<p>One</p><p>Two <b>bold</b></p>"), "One\n\nTwo bold");
        assert_eq!(plain("unfinished <a href="), "unfinished <a href=");
        assert_eq!(plain("é&é;"), "é&é;");
    }

    #[test]
    fn lengths_are_read_in_every_form() {
        assert_eq!(duration("62:05"), Some(3725.0));
        for bad in ["", "soon", "1:2:3:4", "-5", "0"] {
            assert_eq!(duration(bad), None, "{bad}");
        }
    }
}
