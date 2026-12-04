//! Search text becomes a URI for another program, so it must stay data.
#![no_main]
use libfuzzer_sys::fuzz_target;
use tarot_core::search::{valid_query, web_search, website, words};

fn check(uri: &str) {
    assert!(uri.starts_with("https://") || uri.starts_with("http://"), "{uri:?}");
    assert!(uri.chars().all(|c| c.is_ascii_graphic()), "{uri:?}");
}

fuzz_target!(|query: &str| {
    assert!(words(query).iter().all(|word| !word.is_empty()));
    for uri in [website(query), web_search(query)].into_iter().flatten() {
        assert!(valid_query(query));
        check(&uri);
    }
    if let Some(uri) = web_search(query) {
        // The query never escapes its one parameter.
        assert!(uri.starts_with("https://duckduckgo.com/?q="));
        assert!(!uri["https://duckduckgo.com/?q=".len()..].contains(['&', '#', '?']));
    }
});
