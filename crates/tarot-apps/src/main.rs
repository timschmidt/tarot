//! Tarot's own apps. One program holds them all; its name or first argument chooses.
mod alarms;
mod calculator;
mod camera;
mod chat;
mod choose;
mod contacts;
mod fingerprints;
mod kit;
mod messages;
mod music;
mod phone;
mod player;
mod podcasts;
mod radio;
mod remote;
#[cfg(test)]
mod screens;
mod service;
mod tags;
mod tel;
mod web;

use std::{path::Path, process::ExitCode};

fn open(app: &str) -> Option<anyhow::Result<()>> {
    Some(match app {
        "alarms" => kit::run(&alarms::IDENTITY, |_| Box::new(alarms::Alarms::new())),
        "calculator" => kit::run(&calculator::IDENTITY, |_| {
            Box::<calculator::Calculator>::default()
        }),
        "camera" => kit::run(&camera::IDENTITY, |ctx| Box::new(camera::Camera::new(ctx))),
        "choose-file" => choose::run(),
        "contacts" => {
            let start = after("--new", 1).map(|mut texts| texts.remove(0));
            let open = std::env::args()
                .skip(1)
                .find(|argument| start.is_none() && argument.ends_with(".vcf"));
            kit::run(&contacts::IDENTITY, move |_| {
                Box::new(contacts::Contacts::new(open, start))
            })
        }
        "fingerprints" => kit::run(&fingerprints::IDENTITY, |ctx| {
            Box::new(fingerprints::Fingerprints::new(ctx))
        }),
        "messages" => kit::run(&messages::IDENTITY, |ctx| {
            Box::new(messages::Messages::new(ctx, conversation(), body()))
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
    std::env::args()
        .skip(1)
        .find_map(|argument| link(&argument).0)
}

/// The arguments that follow this one, when there are as many.
fn after(name: &str, count: usize) -> Option<Vec<String>> {
    let mut arguments = std::env::args().skip_while(|argument| argument != name);
    arguments.next()?;
    let texts: Vec<String> = arguments.take(count).collect();
    (texts.len() == count).then_some(texts)
}

/// The conversation to open, by its service, account and person, or by a number.
fn conversation() -> Option<messages::Thread> {
    match after("--conversation", 3) {
        Some(mut names) => {
            let peer = names.pop()?;
            let account = names.pop()?;
            Some(messages::Thread {
                service: names.pop()?,
                account,
                peer,
            })
        }
        None => number().map(messages::Thread::sms),
    }
}

/// The message an sms: link brings with it.
fn body() -> Option<String> {
    std::env::args()
        .skip(1)
        .find_map(|argument| link(&argument).1)
}

/// A number, or a tel: or sms: link, which may carry a message: sms:+15550100?body=Hi%20there
fn link(argument: &str) -> (Option<String>, Option<String>) {
    let argument = argument
        .strip_prefix("tel:")
        .or(argument.strip_prefix("sms:"))
        .unwrap_or(argument);
    let (number, query) = argument.split_once('?').unwrap_or((argument, ""));
    let body = query
        .split('&')
        .find_map(|pair| pair.strip_prefix("body="))
        .map(|body| unescape(body, true))
        .filter(|body| !body.is_empty());
    (tel::dialable(&unescape(number, false)), body)
}

/// Undo a link's %-escapes, and + for spaces in its query.
fn unescape(text: &str, query: bool) -> String {
    let bytes = text.as_bytes();
    let hex = |index: usize| {
        bytes
            .get(index)
            .and_then(|byte| (*byte as char).to_digit(16))
    };
    let mut plain = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        let escaped = (bytes[at] == b'%')
            .then(|| hex(at + 1).zip(hex(at + 2)))
            .flatten();
        if let Some((high, low)) = escaped {
            plain.push((high * 16 + low) as u8);
            at += 3;
        } else {
            plain.push(if query && bytes[at] == b'+' {
                b' '
            } else {
                bytes[at]
            });
            at += 1;
        }
    }
    String::from_utf8_lossy(&plain).into_owned()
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

#[cfg(test)]
mod tests {
    #[test]
    fn links_give_a_number_and_a_message() {
        assert_eq!(
            super::link("tel:+1%20555%20010%209999"),
            (Some("+15550109999".into()), None)
        );
        let (number, body) = super::link("sms:5550109999?body=Tea%20at%205%3F%20%E2%98%95");
        assert_eq!(
            (number.as_deref(), body.as_deref()),
            (Some("5550109999"), Some("Tea at 5? ☕"))
        );
        assert_eq!(
            super::link("sms:+15550109999?body=On+my+way").1.as_deref(),
            Some("On my way")
        );
        assert_eq!(super::link("sms:5550109999?subject=x&body=").1, None);
        assert_eq!(super::link("Contacts.vcf").0, None);
    }
}
