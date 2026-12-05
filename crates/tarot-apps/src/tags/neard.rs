//! NFC through neard, the Linux NFC service, on the system bus.
use crate::kit::work::Reporter;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    sync::mpsc::{Receiver, RecvTimeoutError},
    time::Duration,
};
use zbus::{
    blocking::{Connection, MessageIterator, Proxy, fdo::ObjectManagerProxy},
    zvariant::{OwnedObjectPath, OwnedValue, Value},
};

const SERVICE: &str = "org.neard";

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
pub struct Record {
    pub kind: String,
    /// Text, or the address of a link.
    pub value: String,
    /// What a link is called, or the language of a text.
    pub label: String,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
pub struct Tag {
    pub kind: String,
    pub protocol: String,
    pub read_only: bool,
    pub records: Vec<Record>,
}

/// What the phone hears from the NFC service.
pub enum Heard {
    Ready,
    Unavailable(String),
    Found(Tag),
    Gone,
    Written(Result<()>),
}

/// What the app asks for.
pub enum Wish {
    Write(Record),
    /// Stop waiting to write.
    Read,
}

fn text(properties: &HashMap<String, OwnedValue>, key: &str) -> String {
    properties
        .get(key)
        .and_then(|value| String::try_from(value.clone()).ok())
        .unwrap_or_default()
}

fn record(properties: &HashMap<String, OwnedValue>) -> Record {
    let kind = text(properties, "Type");
    let uri = text(properties, "URI");
    let shown = text(properties, "Representation");
    let (value, label) = match kind.as_str() {
        "Text" => (shown, text(properties, "Language")),
        "URI" | "SmartPoster" => (uri, shown),
        "MIME" => (text(properties, "MIMEType"), String::new()),
        "AAR" => (text(properties, "AARPackage"), String::new()),
        _ => (if uri.is_empty() { shown } else { uri }, String::new()),
    };
    Record { kind, value, label }
}

type Objects = HashMap<String, HashMap<String, HashMap<String, OwnedValue>>>;

fn objects(manager: &ObjectManagerProxy) -> Result<Objects> {
    let all = manager.get_managed_objects()?;
    let simple =
        |(path, interfaces): (OwnedObjectPath, HashMap<_, HashMap<String, OwnedValue>>)| {
            let interfaces = interfaces.into_iter().map(
                |(name, properties): (zbus::names::OwnedInterfaceName, _)| {
                    (name.to_string(), properties)
                },
            );
            (path.to_string(), interfaces.collect())
        };
    Ok(all.into_iter().map(simple).collect())
}

fn tag(objects: &Objects, path: &str) -> Tag {
    let Some(properties) = objects
        .get(path)
        .and_then(|object| object.get("org.neard.Tag"))
    else {
        return Tag::default();
    };
    let mut records: Vec<(&String, Record)> = objects
        .iter()
        .filter(|(child, _)| child.starts_with(&format!("{path}/")))
        .filter_map(|(child, interfaces)| {
            Some((child, record(interfaces.get("org.neard.Record")?)))
        })
        .collect();
    records.sort_by(|a, b| a.0.cmp(b.0));
    Tag {
        kind: text(properties, "Type"),
        protocol: text(properties, "Protocol"),
        read_only: properties
            .get("ReadOnly")
            .and_then(|value| bool::try_from(value.clone()).ok())
            .unwrap_or(false),
        records: records.into_iter().map(|(_, record)| record).collect(),
    }
}

fn wish_of(record: &Record) -> HashMap<&'static str, Value<'_>> {
    let mut wish = HashMap::from([("Type", Value::from(record.kind.as_str()))]);
    if record.kind == "Text" {
        wish.insert("Encoding", "UTF-8".into());
        wish.insert("Language", "en".into());
        wish.insert("Representation", record.value.as_str().into());
    } else {
        wish.insert("URI", record.value.as_str().into());
    }
    wish
}

/// Keep the reader on while the app is open; `wishes` ends when the app does.
pub fn run(reporter: &Reporter<Heard>, wishes: &Receiver<Wish>) {
    if let Err(error) = serve(reporter, wishes) {
        eprintln!("NFC: {error:#}");
        let reason = format!("{error:#}");
        let reason = if reason.contains("ServiceUnknown") {
            "This phone has no NFC service.".into()
        } else if reason.contains("AccessDenied") {
            format!("This account may not use NFC. ({reason})")
        } else {
            reason
        };
        reporter.send(Heard::Unavailable(reason));
    }
}

fn serve(reporter: &Reporter<Heard>, wishes: &Receiver<Wish>) -> Result<()> {
    let bus = Connection::system()?;
    let objects = ObjectManagerProxy::builder(&bus)
        .destination(SERVICE)?
        .path("/")?
        .build()?;
    let all = self::objects(&objects)?;
    let adapter = all
        .iter()
        .find(|(_, interfaces)| interfaces.contains_key("org.neard.Adapter"))
        .map(|(path, _)| path.clone())
        .context("This phone has no NFC")?;
    let adapter = Proxy::new(&bus, SERVICE, adapter, "org.neard.Adapter")?;
    let signals = MessageIterator::for_match_rule(
        zbus::MatchRule::builder()
            .msg_type(zbus::message::Type::Signal)
            .sender(SERVICE)?
            .build(),
        &bus,
        Some(64),
    )?;
    if !adapter.get_property::<bool>("Powered")? {
        adapter.set_property("Powered", true)?;
    }
    reporter.send(Heard::Ready);
    let mut writing: Option<Record> = None;
    let mut present: Option<String> = None;
    // Signals come on another thread; this one listens to the app.
    let (seen_sender, seen) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for message in signals.flatten() {
            if seen_sender.send(message).is_err() {
                break;
            }
        }
    });
    loop {
        if present.is_none() && !adapter.get_property::<bool>("Polling").unwrap_or(true) {
            let poll: Result<(), zbus::Error> = adapter.call("StartPollLoop", &("Initiator",));
            // It may still be ending the last loop.
            if let Err(error) = poll
                && !error.to_string().contains("Busy")
            {
                return Err(error.into());
            }
        }
        match wishes.recv_timeout(Duration::from_millis(300)) {
            Ok(Wish::Write(record)) => writing = Some(record),
            Ok(Wish::Read) => writing = None,
            Err(RecvTimeoutError::Disconnected) => break,
            Err(RecvTimeoutError::Timeout) => {}
        }
        let mut changed = false;
        while let Ok(message) = seen.try_recv() {
            let member = message.header().member().map(|member| member.to_string());
            changed |= matches!(
                member.as_deref(),
                Some("InterfacesAdded" | "InterfacesRemoved")
            );
        }
        if !changed && present.is_some() == writing.is_some() {
            continue;
        }
        let all = self::objects(&objects)?;
        let found = all
            .iter()
            .find(|(_, interfaces)| interfaces.contains_key("org.neard.Tag"))
            .map(|(path, _)| path.clone());
        match (&found, &present) {
            (Some(path), None) => {
                if let Some(record) = writing.take() {
                    let tag = Proxy::new(&bus, SERVICE, path.as_str(), "org.neard.Tag")?;
                    let written: Result<(), zbus::Error> = tag.call("Write", &(wish_of(&record),));
                    reporter.send(Heard::Written(written.context("The tag was not written")));
                } else {
                    reporter.send(Heard::Found(tag(&all, path)));
                }
            }
            (None, Some(_)) => {
                reporter.send(Heard::Gone);
            }
            _ => {}
        }
        present = found;
    }
    let _: Result<(), zbus::Error> = adapter.call("StopPollLoop", &());
    let _ = adapter.set_property("Powered", false);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn value(text: &str) -> OwnedValue {
        Value::from(text).try_to_owned().unwrap()
    }

    #[test]
    fn records_say_what_they_hold() {
        let link = HashMap::from([
            ("Type".to_owned(), value("SmartPoster")),
            ("URI".to_owned(), value("https://example.org")),
            ("Representation".to_owned(), value("Example")),
        ]);
        let found = record(&link);
        assert_eq!(
            (found.value.as_str(), found.label.as_str()),
            ("https://example.org", "Example")
        );
        let text = HashMap::from([
            ("Type".to_owned(), value("Text")),
            ("Representation".to_owned(), value("Hi")),
        ]);
        assert_eq!(record(&text).value, "Hi");
        let record = Record {
            kind: "URI".into(),
            value: "tel:+1".into(),
            label: String::new(),
        };
        let written = wish_of(&record);
        assert_eq!(written["URI"], Value::from("tel:+1"));
    }
}
