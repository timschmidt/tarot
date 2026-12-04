//! Messages for someone who tapped an icon and sees no terminal.
use std::collections::HashMap;
use zbus::{blocking::Connection, zvariant::Value};

/// Notifications replace each other, so progress and its result are one entry.
pub struct Notice {
    connection: Option<Connection>,
    id: u32,
}

impl Notice {
    /// Without a session bus, messages go to standard error only.
    pub fn new() -> Self {
        Self {
            connection: Connection::session().ok(),
            id: 0,
        }
    }

    /// Progress and success. It goes away by itself.
    pub fn show(&mut self, summary: &str, body: &str) {
        self.notify(summary, body, true);
    }

    /// Why something did not work. It stays until the user has seen it.
    pub fn fail(&mut self, summary: &str, body: &str) {
        self.notify(summary, body, false);
    }

    fn notify(&mut self, summary: &str, body: &str, transient: bool) {
        eprintln!("{summary}: {body}");
        let Some(connection) = &self.connection else {
            return;
        };
        let reply = connection.call_method(
            Some("org.freedesktop.Notifications"),
            "/org/freedesktop/Notifications",
            Some("org.freedesktop.Notifications"),
            "Notify",
            &(
                "Android apps",
                self.id,
                "",
                summary,
                escape(body),
                [""; 0].as_slice(),
                HashMap::from([("transient", Value::from(transient))]),
                -1i32,
            ),
        );
        if let Ok(id) = reply.and_then(|reply| reply.body().deserialize()) {
            self.id = id;
        }
    }
}

impl Default for Notice {
    fn default() -> Self {
        Self::new()
    }
}

/// Notification bodies may hold markup; package text must not become any.
fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

#[cfg(test)]
mod tests {
    #[test]
    fn text_from_packages_is_never_markup() {
        assert_eq!(
            super::escape("<b>A & B</b>"),
            "&lt;b&gt;A &amp; B&lt;/b&gt;"
        );
    }
}
