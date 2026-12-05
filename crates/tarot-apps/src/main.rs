//! Tarot's own apps. One program holds them all; its name or first argument chooses.
mod kit;
mod music;
mod phone;
mod player;
mod podcasts;
mod remote;
mod service;
mod tags;
mod tel;
mod web;

use std::{path::Path, process::ExitCode};

fn open(app: &str) -> Option<anyhow::Result<()>> {
    Some(match app {
        "music" => kit::run(&music::IDENTITY, |ctx| Box::new(music::Music::new(ctx))),
        "podcasts" => kit::run(&podcasts::IDENTITY, |ctx| {
            Box::new(podcasts::Podcasts::new(ctx))
        }),
        "remote" => kit::run(&remote::IDENTITY, |ctx| Box::new(remote::Remote::new(ctx))),
        "tags" => kit::run(&tags::IDENTITY, |ctx| Box::new(tags::Tags::new(ctx))),
        "phone" => kit::run(&phone::IDENTITY, |ctx| Box::new(phone::Phone::new(ctx))),
        "service" => service::run(),
        _ => return None,
    })
}

fn main() -> ExitCode {
    let mut arguments = std::env::args();
    let name = arguments.next().unwrap_or_default();
    let name = Path::new(&name)
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let app = match name.strip_prefix("tarot-").filter(|app| *app != "apps") {
        Some(app) => app.to_owned(),
        None => arguments.next().unwrap_or_default(),
    };
    match open(&app) {
        Some(Ok(())) => ExitCode::SUCCESS,
        Some(Err(error)) => {
            eprintln!("{app}: {error:#}");
            ExitCode::FAILURE
        }
        None => {
            eprintln!("Usage: tarot-apps music|podcasts|phone|remote|tags|service");
            ExitCode::from(2)
        }
    }
}
