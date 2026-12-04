//! Android apps for Tarot, each in its own rootless Lepton container.
pub mod apk;
mod chunk;
pub mod container;
mod drawable;
#[cfg(test)]
mod fixture;
pub mod notice;
pub mod output;
pub mod run;
pub mod store;
mod table;
mod xml;
