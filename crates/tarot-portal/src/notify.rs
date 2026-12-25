//! Notifications of sandboxed apps, passed on to the notification service of Tarot, which
//! keeps its own rules for the lock, silence and previews.
use crate::{PATH, apps, ask::text, desk::Desk};
use futures_lite::StreamExt;
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};
use zbus::{
    Connection, fdo, interface,
    message::Header,
    object_server::SignalEmitter,
    zvariant::{OwnedValue, Value},
};

const SERVICE: &str = "org.freedesktop.Notifications";
const SERVICE_PATH: &str = "/org/freedesktop/Notifications";
/// Remembered notifications; the oldest are forgotten first.
const MANY: usize = 256;

type Fields = HashMap<String, OwnedValue>;

#[derive(Debug)]
struct Action {
    name: String,
    target: Option<OwnedValue>,
}

#[derive(Debug)]
struct Shown {
    /// The number the notification service gave.
    number: u32,
    app_id: String,
    id: String,
    /// `default` and the buttons' numbers.
    actions: HashMap<String, Action>,
}

pub struct Notification {
    desk: Arc<Desk>,
    shown: Mutex<Vec<Shown>>,
}

fn action(fields: &Fields, name: &str, target: &str) -> Option<Action> {
    let name = text(fields, name);
    (!name.is_empty()).then(|| Action {
        name,
        target: fields.get(target).and_then(|value| value.try_clone().ok()),
    })
}

/// The actions as the notification service takes them, and what they stand for.
fn actions(fields: &Fields) -> (Vec<String>, HashMap<String, Action>) {
    let mut offered = Vec::new();
    let mut known = HashMap::new();
    // Without a default action, a tap still opens the app.
    offered.extend(["default".to_owned(), "Open".to_owned()]);
    if let Some(action) = action(fields, "default-action", "default-action-target") {
        known.insert("default".to_owned(), action);
    }
    let buttons = fields
        .get("buttons")
        .and_then(|buttons| Vec::<Fields>::try_from(buttons.try_clone().ok()?).ok());
    for (number, button) in buttons.unwrap_or_default().iter().take(7).enumerate() {
        let label = text(button, "label");
        if let Some(action) = action(button, "action", "target")
            && !label.is_empty()
        {
            offered.extend([number.to_string(), label]);
            known.insert(number.to_string(), action);
        }
    }
    (offered, known)
}

fn hints(fields: &Fields) -> HashMap<&'static str, Value<'static>> {
    let urgency: u8 = match text(fields, "priority").as_str() {
        "low" => 0,
        "urgent" => 2,
        _ => 1,
    };
    let mut hints = HashMap::from([("urgency", Value::U8(urgency))]);
    if text(fields, "sound") == "silent" {
        hints.insert("suppress-sound", Value::Bool(true));
    }
    let shown = fields
        .get("display-hint")
        .and_then(|hint| Vec::<String>::try_from(hint.try_clone().ok()?).ok());
    if shown.is_some_and(|hints| hints.iter().any(|hint| hint == "transient")) {
        hints.insert("transient", Value::Bool(true));
    }
    hints
}

fn short(text: String, limit: usize) -> String {
    // The service counts bytes.
    let mut end = text.len().min(limit);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    text[..end].to_owned()
}

impl Notification {
    pub fn new(desk: Arc<Desk>) -> Self {
        Self {
            desk,
            shown: Mutex::default(),
        }
    }

    fn number(&self, app_id: &str, id: &str) -> Option<u32> {
        let shown = self.shown.lock().unwrap();
        let found = shown.iter().find(|n| n.app_id == app_id && n.id == id);
        found.map(|shown| shown.number)
    }

    fn remember(&self, new: Shown) {
        let mut shown = self.shown.lock().unwrap();
        shown.retain(|old| {
            old.number != new.number && (&old.app_id, &old.id) != (&new.app_id, &new.id)
        });
        if shown.len() >= MANY {
            shown.remove(0);
        }
        shown.push(new);
    }
}

#[interface(name = "org.freedesktop.impl.portal.Notification")]
impl Notification {
    async fn add_notification(
        &self,
        app_id: &str,
        id: &str,
        notification: HashMap<String, OwnedValue>,
        #[zbus(connection)] connection: &Connection,
        #[zbus(header)] header: Header<'_>,
    ) -> fdo::Result<()> {
        self.desk.check(connection, &header).await?;
        let (offered, actions) = actions(&notification);
        let replaces = self.number(app_id, id).unwrap_or(0);
        let show = async |replaces: u32| {
            let reply = connection
                .call_method(
                    Some(SERVICE),
                    SERVICE_PATH,
                    Some(SERVICE),
                    "Notify",
                    &(
                        short(apps::name(app_id), 256),
                        replaces,
                        "",
                        short(text(&notification, "title"), 512),
                        short(text(&notification, "body"), 4096),
                        &offered,
                        hints(&notification),
                        -1,
                    ),
                )
                .await?;
            reply.body().deserialize::<u32>()
        };
        let mut number = show(replaces).await;
        if number.is_err() && replaces != 0 {
            // It is gone already.
            number = show(0).await;
        }
        let number = number.map_err(|error| fdo::Error::Failed(error.to_string()))?;
        self.remember(Shown {
            number,
            app_id: app_id.to_owned(),
            id: id.to_owned(),
            actions,
        });
        Ok(())
    }

    async fn remove_notification(
        &self,
        app_id: &str,
        id: &str,
        #[zbus(connection)] connection: &Connection,
        #[zbus(header)] header: Header<'_>,
    ) -> fdo::Result<()> {
        self.desk.check(connection, &header).await?;
        if let Some(number) = self.number(app_id, id) {
            // It may be gone already, which is what is wanted.
            let _ = connection
                .call_method(
                    Some(SERVICE),
                    SERVICE_PATH,
                    Some(SERVICE),
                    "CloseNotification",
                    &number,
                )
                .await;
        }
        Ok(())
    }

    #[zbus(signal)]
    async fn action_invoked(
        emitter: &SignalEmitter<'_>,
        app_id: &str,
        id: &str,
        action: &str,
        parameter: Vec<Value<'_>>,
    ) -> zbus::Result<()>;

    #[zbus(property, name = "SupportedOptions")]
    fn supported_options(&self) -> HashMap<String, OwnedValue> {
        HashMap::new()
    }

    #[zbus(property, name = "version")]
    fn version(&self) -> u32 {
        2
    }
}

/// Hear what the person does with the notifications.
pub async fn follow(connection: &Connection) -> zbus::Result<()> {
    let service = zbus::Proxy::new(connection, SERVICE, SERVICE_PATH, SERVICE).await?;
    let mut signals = service.receive_all_signals().await?;
    let bus = connection.clone();
    let hear = async move {
        while let Some(signal) = signals.next().await {
            let member = signal.header().member().map(|member| member.to_string());
            let _ = match member.as_deref() {
                Some("ActionInvoked") => match signal.body().deserialize::<(u32, String)>() {
                    Ok((number, key)) => invoked(&bus, number, &key).await,
                    Err(error) => Err(error),
                },
                Some("NotificationClosed") => match signal.body().deserialize::<(u32, u32)>() {
                    Ok((number, _)) => forget(&bus, number).await,
                    Err(error) => Err(error),
                },
                _ => Ok(()),
            };
        }
    };
    connection
        .executor()
        .spawn(hear, "notification signals")
        .detach();
    Ok(())
}

async fn forget(connection: &Connection, number: u32) -> zbus::Result<()> {
    let server = connection.object_server();
    let api = server.interface::<_, Notification>(PATH).await?;
    let api = api.get().await;
    api.shown
        .lock()
        .unwrap()
        .retain(|shown| shown.number != number);
    Ok(())
}

/// Give the action to the app: its own (`app.`) actions directly, others as a signal.
async fn invoked(connection: &Connection, number: u32, key: &str) -> zbus::Result<()> {
    let server = connection.object_server();
    let api = server.interface::<_, Notification>(PATH).await?;
    let emitter = api.signal_emitter().clone();
    let (app_id, id, action) = {
        let api = api.get().await;
        let mut shown = api.shown.lock().unwrap();
        let Some(found) = shown.iter_mut().find(|shown| shown.number == number) else {
            return Ok(());
        };
        let action = found.actions.remove(key);
        (found.app_id.clone(), found.id.clone(), action)
    };
    // Apps that can be started over the bus are; for the others this changes nothing.
    let path = format!("/{}", app_id.replace('.', "/").replace('-', "_"));
    let application = Some("org.freedesktop.Application");
    let platform = HashMap::<&str, Value<'_>>::new();
    let own = action.as_ref().and_then(|action| {
        let name = action.name.strip_prefix("app.")?;
        Some((name, action.target.iter().collect::<Vec<_>>()))
    });
    if let Some((name, target)) = own {
        let call = &(name, target, platform);
        connection
            .call_method(Some(app_id), path, application, "ActivateAction", call)
            .await?;
        return Ok(());
    }
    let started = connection
        .call_method(
            Some(app_id.as_str()),
            path,
            application,
            "Activate",
            &platform,
        )
        .await;
    if let Some(action) = action {
        let target = action.target.map(Value::from).into_iter().collect();
        return Notification::action_invoked(&emitter, &app_id, &id, &action.name, target).await;
    }
    started.map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ask::owned;

    #[test]
    fn buttons_keep_their_meaning_to_themselves() {
        let button = |label: &str, action: &str| {
            HashMap::from([
                ("label".to_owned(), Value::from(label.to_owned())),
                ("action".to_owned(), Value::from(action.to_owned())),
            ])
        };
        let buttons = vec![button("Reply", "app.reply"), button("", "app.none")];
        let fields = HashMap::from([
            ("default-action".to_owned(), owned("app.open")),
            ("default-action-target".to_owned(), owned(7u32)),
            ("buttons".to_owned(), owned(buttons)),
        ]);
        let (offered, known) = actions(&fields);
        assert_eq!(offered, ["default", "Open", "0", "Reply"]);
        assert_eq!(known["0"].name, "app.reply");
        assert_eq!(known["default"].name, "app.open");
        assert_eq!(known["default"].target, Some(owned(7u32)));
    }

    #[test]
    fn long_text_is_cut_between_letters() {
        assert_eq!(short("äöü".into(), 3), "ä");
        assert_eq!(short("abc".into(), 9), "abc");
    }

    #[test]
    fn urgency_and_silence_are_passed_on() {
        let fields = HashMap::from([
            ("priority".to_owned(), owned("urgent")),
            ("sound".to_owned(), owned("silent")),
        ]);
        let hints = hints(&fields);
        assert_eq!(hints["urgency"], Value::U8(2));
        assert_eq!(hints["suppress-sound"], Value::Bool(true));
    }
}
