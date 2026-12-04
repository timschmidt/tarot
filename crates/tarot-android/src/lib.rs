//! Android apps for Tarot, each in its own rootless Lepton container.
pub mod apk;
mod chunk;
pub mod container;
#[cfg(test)]
mod fixture;
pub mod notice;
pub mod run;
pub mod store;
mod table;
mod xml;
