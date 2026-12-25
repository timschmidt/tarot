//! Calls, texts and the people they are with.
#[cfg(test)]
mod crash_tests;
pub mod journal;
pub mod line;

pub use tarot_tel::{audio, contacts, dialable, modem, readable, same_number, text_parts};
