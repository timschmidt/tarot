//! The portals that are one question to the person. Tarot asks it.
use crate::{CANCELLED, DONE, FAILED, Results, desk::Desk};
use std::{collections::HashMap, sync::Arc};
use tarot_core::portal::{Answer, Wish};
use zbus::{
    Connection, ObjectServer, fdo, interface,
    message::Header,
    zvariant::{ObjectPath, OwnedValue, Value},
};

pub fn text(options: &HashMap<String, OwnedValue>, key: &str) -> String {
    let value = options
        .get(key)
        .and_then(|value| <&str>::try_from(value).ok());
    value.unwrap_or_default().to_owned()
}

/// A button's label without the underscore that marks its keyboard shortcut.
pub fn label(text: &str) -> String {
    let mut plain = String::new();
    let mut letters = text.chars().peekable();
    while let Some(letter) = letters.next() {
        if letter != '_' || letters.next_if_eq(&'_').is_some() {
            plain.push(letter);
        }
    }
    plain
}

pub fn owned(value: impl Into<Value<'static>>) -> OwnedValue {
    let value = value.into().try_into();
    value.expect("only values with open files can fail")
}

fn results<const N: usize>(pairs: [(&str, Value<'static>); N]) -> Results {
    let pairs = pairs.into_iter();
    pairs
        .map(|(key, value)| (key.to_owned(), owned(value)))
        .collect()
}

pub struct Screenshot(pub Arc<Desk>);

#[interface(name = "org.freedesktop.impl.portal.Screenshot")]
impl Screenshot {
    #[allow(clippy::too_many_arguments)] // Standard D-Bus signature.
    async fn screenshot(
        &self,
        handle: ObjectPath<'_>,
        app_id: &str,
        _parent: &str,
        _options: HashMap<String, OwnedValue>,
        #[zbus(connection)] connection: &Connection,
        #[zbus(object_server)] server: &ObjectServer,
        #[zbus(header)] header: Header<'_>,
    ) -> fdo::Result<(u32, Results)> {
        self.0.check(connection, &header).await?;
        let answer = self.0.shell.ask(app_id, Wish::Screenshot);
        let answer = self.0.request(server, &handle, Answer::Denied, answer);
        Ok(match answer.await? {
            Answer::Picture(link) => (DONE, results([("uri", link.into())])),
            Answer::Denied => (CANCELLED, Results::new()),
            _ => (FAILED, Results::new()),
        })
    }

    /// Version 2 lets xdg-desktop-portal ask the person once and remember it. Tarot asks
    /// every time, so it stays at 1.
    #[zbus(property, name = "version")]
    fn version(&self) -> u32 {
        1
    }
}

pub struct Access(pub Arc<Desk>);

/// Further choices in a permission question: id, label, options, the first choice.
type Choice = (String, String, Vec<(String, String)>, String);

#[interface(name = "org.freedesktop.impl.portal.Access")]
impl Access {
    #[allow(clippy::too_many_arguments)] // Standard D-Bus signature.
    async fn access_dialog(
        &self,
        handle: ObjectPath<'_>,
        app_id: &str,
        _parent: &str,
        title: &str,
        subtitle: &str,
        body: &str,
        options: HashMap<String, OwnedValue>,
        #[zbus(connection)] connection: &Connection,
        #[zbus(object_server)] server: &ObjectServer,
        #[zbus(header)] header: Header<'_>,
    ) -> fdo::Result<(u32, Results)> {
        self.0.check(connection, &header).await?;
        let wish = Wish::Access {
            title: title.into(),
            subtitle: subtitle.into(),
            body: body.into(),
            allow: label(&text(&options, "grant_label")),
            deny: label(&text(&options, "deny_label")),
        };
        let answer = self.0.shell.ask(app_id, wish);
        let answer = self.0.request(server, &handle, Answer::Denied, answer);
        Ok(match answer.await? {
            Answer::Allowed => {
                // Tarot shows no further choices; they stay as the app set them.
                let choices = options
                    .get("choices")
                    .and_then(|choices| Vec::<Choice>::try_from(choices.try_clone().ok()?).ok());
                let chosen: Vec<_> = choices
                    .unwrap_or_default()
                    .into_iter()
                    .map(|(id, _, _, chosen)| (id, chosen))
                    .collect();
                (DONE, results([("choices", chosen.into())]))
            }
            Answer::Denied => (CANCELLED, Results::new()),
            _ => (FAILED, Results::new()),
        })
    }
}

pub struct AppChooser(pub Arc<Desk>);

/// What will be opened: a file's name, or else a link.
fn subject(options: &HashMap<String, OwnedValue>) -> String {
    let link = text(options, "uri");
    [text(options, "filename"), link]
        .into_iter()
        .find(|text| !text.is_empty())
        .unwrap_or_default()
}

#[interface(name = "org.freedesktop.impl.portal.AppChooser")]
impl AppChooser {
    #[allow(clippy::too_many_arguments)] // Standard D-Bus signature.
    async fn choose_application(
        &self,
        handle: ObjectPath<'_>,
        app_id: &str,
        _parent: &str,
        choices: Vec<String>,
        options: HashMap<String, OwnedValue>,
        #[zbus(connection)] connection: &Connection,
        #[zbus(object_server)] server: &ObjectServer,
        #[zbus(header)] header: Header<'_>,
    ) -> fdo::Result<(u32, Results)> {
        self.0.check(connection, &header).await?;
        let wish = Wish::OpenWith {
            what: subject(&options),
            apps: choices,
            last: Some(text(&options, "last_choice")),
        };
        let answer = self.0.shell.ask(app_id, wish);
        let answer = self.0.request(server, &handle, Answer::Denied, answer);
        Ok(match answer.await? {
            Answer::App(app) => (DONE, results([("choice", app.into())])),
            Answer::Denied => (CANCELLED, Results::new()),
            _ => (FAILED, Results::new()),
        })
    }

    /// Apps that were installed while the question is open are offered the next time.
    fn update_choices(&self, _handle: ObjectPath<'_>, _choices: Vec<String>) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_lose_their_shortcut_marks_only() {
        assert_eq!(label("_Open"), "Open");
        assert_eq!(label("Save _as"), "Save as");
        assert_eq!(label("a__b"), "a_b");
    }

    #[test]
    fn a_file_name_says_more_than_its_link() {
        let mut options = HashMap::new();
        options.insert("uri".to_owned(), owned("file:///run/doc/1/a.txt"));
        assert_eq!(subject(&options), "file:///run/doc/1/a.txt");
        options.insert("filename".to_owned(), owned("a.txt"));
        assert_eq!(subject(&options), "a.txt");
    }
}
