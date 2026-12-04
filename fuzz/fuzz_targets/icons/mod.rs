//! The compositor's icon decoder, reading from memory instead of a file.
use std::{cell::RefCell, path::Path};

thread_local!(pub static FILE: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) });

/// Stands in for the compositor's bounded file read.
fn read(_: &Path, limit: usize) -> Option<Vec<u8>> {
    FILE.with_borrow(|bytes| (bytes.len() <= limit).then(|| bytes.clone()))
}

#[path = "../../../src/icons/decode.rs"]
pub mod decode;
