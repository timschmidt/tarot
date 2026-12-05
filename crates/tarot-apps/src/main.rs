//! Tarot's own apps. One program holds them all; its name or first argument chooses.
mod camera;
mod chat;
mod contacts;
mod kit;
mod messages;
mod music;
mod phone;
mod player;
mod podcasts;
mod radio;
mod remote;
mod service;
mod tags;
mod tel;
mod web;

use std::{path::Path, process::ExitCode};

fn open(app: &str) -> Option<anyhow::Result<()>> {
    Some(match app {
        "camera" => kit::run(&camera::IDENTITY, |ctx| Box::new(camera::Camera::new(ctx))),
        "contacts" => {
            let open = std::env::args()
                .skip(1)
                .find(|argument| argument.ends_with(".vcf"));
            kit::run(&contacts::IDENTITY, move |_| {
                Box::new(contacts::Contacts::new(open))
            })
        }
        "messages" => kit::run(&messages::IDENTITY, |ctx| {
            Box::new(messages::Messages::new(ctx, number()))
        }),
        "music" => kit::run(&music::IDENTITY, |ctx| Box::new(music::Music::new(ctx))),
        "podcasts" => kit::run(&podcasts::IDENTITY, |ctx| {
            Box::new(podcasts::Podcasts::new(ctx))
        }),
        "radio" => kit::run(&radio::IDENTITY, |_| Box::new(radio::Radio::new())),
        "remote" => kit::run(&remote::IDENTITY, |ctx| Box::new(remote::Remote::new(ctx))),
        "tags" => kit::run(&tags::IDENTITY, |ctx| Box::new(tags::Tags::new(ctx))),
        "phone" => kit::run(&phone::IDENTITY, |ctx| {
            Box::new(phone::Phone::new(ctx, number()))
        }),
        "service" => service::run(),
        _ => return None,
    })
}

/// A phone number given to the program, also as a `tel:` or `sms:` link.
fn number() -> Option<String> {
    std::env::args().skip(1).find_map(|argument| {
        let argument = argument
            .strip_prefix("tel:")
            .or(argument.strip_prefix("sms:"))
            .unwrap_or(&argument);
        tel::dialable(argument)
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
            eprintln!(
                "Usage: tarot-apps camera|contacts|messages|music|podcasts|phone|radio|remote|tags|service"
            );
            ExitCode::from(2)
        }
    }
}
