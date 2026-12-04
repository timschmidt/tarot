//! Words grouped by first and last letter, which is how a swipe is looked up.
use std::sync::OnceLock;

const LETTERS: usize = 26;

#[derive(Clone, Copy, Debug)]
pub(crate) struct Entry<'a> {
    pub word: &'a str,
    /// Logarithmic: each step is a factor of 1.15 in how often it is used.
    pub frequency: u8,
}

#[derive(Debug)]
pub struct Lexicon<'a> {
    groups: Vec<Vec<Entry<'a>>>,
    words: usize,
}

/// The letter's index, ignoring case; nothing for an apostrophe.
pub(crate) fn letter(byte: u8) -> Option<usize> {
    byte.is_ascii_alphabetic()
        .then(|| usize::from(byte.to_ascii_lowercase() - b'a'))
}

impl<'a> Lexicon<'a> {
    /// One `frequency word` pair per line. Other lines are skipped.
    pub fn parse(text: &'a str) -> Self {
        let mut groups = vec![Vec::new(); LETTERS * LETTERS];
        let mut words = 0;
        for line in text.lines() {
            let Some((frequency, word)) = line.split_once(' ') else {
                continue;
            };
            let Ok(frequency) = frequency.parse() else {
                continue;
            };
            let typeable = word
                .bytes()
                .all(|byte| byte.is_ascii_alphabetic() || byte == b'\'');
            let mut letters = word.bytes().filter_map(letter);
            let (Some(first), Some(last)) = (letters.next(), letters.next_back()) else {
                continue;
            };
            if typeable && word.len() <= 32 {
                groups[first * LETTERS + last].push(Entry { word, frequency });
                words += 1;
            }
        }
        Self { groups, words }
    }

    pub fn len(&self) -> usize {
        self.words
    }

    pub fn is_empty(&self) -> bool {
        self.words == 0
    }

    pub(crate) fn group(&self, first: usize, last: usize) -> &[Entry<'a>] {
        &self.groups[first * LETTERS + last]
    }
}

/// The built-in English words, indexed on first use.
pub fn english() -> &'static Lexicon<'static> {
    static ENGLISH: OnceLock<Lexicon<'static>> = OnceLock::new();
    ENGLISH.get_or_init(|| Lexicon::parse(include_str!("../assets/en_US.txt")))
}
