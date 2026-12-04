//! Any finger path over any key arrangement, with any word list.
#![no_main]
use libfuzzer_sys::fuzz_target;
use std::collections::HashSet;
use tarot_swipe::{Keys, Lexicon, recognize};

fuzz_target!(|input: ((f32, f32), Vec<(u8, (f32, f32))>, Vec<(f32, f32)>, &str, u8)| {
    let (pitch, centers, path, words, limit) = input;
    let lexicon = Lexicon::parse(words);
    let centers = centers.into_iter().map(|(letter, center)| ((b'a' + letter % 26) as char, center));
    let keys = Keys::new(pitch, centers);
    let found = recognize(&lexicon, &keys, &path, limit.into());
    assert!(found.len() <= usize::from(limit));
    assert_eq!(found.iter().collect::<HashSet<_>>().len(), found.len());
    assert!(found.iter().all(|word| {
        !word.is_empty() && word.bytes().all(|byte| byte.is_ascii_alphabetic() || byte == b'\'')
    }));
});
