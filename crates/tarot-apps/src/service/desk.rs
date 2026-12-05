//! What the phone service says and plays: notifications, the ring and vibration.
use crate::tel::{contacts::Book, readable};
use anyhow::Result;
use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Mutex, mpsc::Receiver},
};
use zbus::{
    blocking::{Connection, MessageIterator, Proxy},
    zvariant::Value,
};

const APP: &str = "org.tarot.Phone";

pub struct Desk {
    bus: Connection,
    /// Notifications this desk posted: only their buttons are its business.
    own: Arc<Mutex<HashSet<u32>>>,
}

impl Desk {
    pub fn new(bus: &Connection) -> Self {
        Self {
            bus: bus.clone(),
            own: Arc::default(),
        }
    }

    fn notifications(&self) -> Option<Proxy<'static>> {
        let path = "/org/freedesktop/Notifications";
        Proxy::new(
            &self.bus,
            "org.freedesktop.Notifications",
            path,
            "org.freedesktop.Notifications",
        )
        .ok()
    }

    fn feedback(&self) -> Option<Proxy<'static>> {
        Proxy::new(
            &self.bus,
            "org.sigxcpu.Feedback",
            "/org/sigxcpu/Feedback",
            "org.sigxcpu.Feedback",
        )
        .ok()
    }

    /// Who is calling, as the address book knows them.
    fn who(number: &str) -> String {
        if number.is_empty() {
            return "Unknown number".into();
        }
        Book::load()
            .named(number)
            .map_or_else(|| readable(number), |person| person.name.clone())
    }

    fn notify(
        &self,
        entry: &str,
        summary: &str,
        body: &str,
        actions: &[&str],
        hints: HashMap<&str, Value>,
    ) -> Option<u32> {
        let mut hints = hints;
        hints.insert("desktop-entry", Value::from(entry));
        let message = (entry, 0_u32, "", summary, body, actions, hints, -1_i32);
        let notifications = self.notifications()?;
        let id = notifications.call::<_, _, u32>("Notify", &message).ok()?;
        self.own.lock().unwrap().insert(id);
        Some(id)
    }

    /// An alarm: rings and vibrates until stopped, over the lock screen.
    pub fn alarm(&self, title: &str, body: &str) -> (Option<u32>, Option<u32>) {
        let hints = HashMap::from([
            ("urgency", Value::from(2_u8)),
            ("resident", Value::from(true)),
            ("category", Value::from("x-tarot.alarm")),
        ]);
        let actions = ["snooze", "Snooze", "stop", "Stop"];
        let notice = self.notify("org.tarot.Alarms", title, body, &actions, hints);
        let ring = self.feedback().and_then(|feedback| {
            let hints = HashMap::<&str, Value>::new();
            feedback
                .call(
                    "TriggerFeedback",
                    &("org.tarot.Alarms", "alarm-clock-elapsed", hints, 0_i32),
                )
                .ok()
        });
        (notice, ring)
    }

    /// A timer's end: one chime and a notice.
    pub fn timer_done(&self, title: &str, body: &str) {
        self.notify(
            "org.tarot.Alarms",
            title,
            body,
            &["default", "Show"],
            HashMap::new(),
        );
        if let Some(feedback) = self.feedback() {
            let hints = HashMap::<&str, Value>::new();
            let _: Result<u32, _> = feedback.call(
                "TriggerFeedback",
                &("org.tarot.Alarms", "timeout-completed", hints, -1_i32),
            );
        }
    }

    pub fn incoming(&self, number: &str) -> Option<u32> {
        let hints = HashMap::from([
            ("urgency", Value::from(2_u8)),
            ("resident", Value::from(true)),
            ("category", Value::from("call.incoming")),
        ]);
        let actions = ["decline", "Decline", "answer", "Answer", "default", "Show"];
        self.notify(APP, &Self::who(number), "Incoming call", &actions, hints)
    }

    pub fn missed(&self, number: &str) {
        let hints = HashMap::from([("category", Value::from("call.unanswered"))]);
        self.notify(
            APP,
            &Self::who(number),
            "Missed call",
            &["default", "Show"],
            hints,
        );
    }

    pub fn message(&self, number: &str, text: &str) {
        let hints = HashMap::from([("category", Value::from("im.received"))]);
        self.notify(
            "org.tarot.Messages",
            &Self::who(number),
            text,
            &["default", "Show"],
            hints,
        );
        if let Some(feedback) = self.feedback() {
            let _: Result<u32, _> = feedback.call(
                "TriggerFeedback",
                &(
                    APP,
                    "message-new-sms",
                    HashMap::<&str, Value>::new(),
                    -1_i32,
                ),
            );
        }
    }

    /// A chat message: the sender is named as the chat network names them.
    pub fn chat(&self, from: &str, network: &str, text: &str) {
        let hints = HashMap::from([("category", Value::from("im.received"))]);
        let title = format!("{from} · {network}");
        self.notify(
            "org.tarot.Messages",
            &title,
            text,
            &["default", "Show"],
            hints,
        );
    }

    pub fn say(&self, summary: &str, body: &str) {
        self.notify(APP, summary, body, &[], HashMap::new());
    }

    pub fn withdraw(&self, id: u32) {
        if let Some(notifications) = self.notifications() {
            let _: Result<(), _> = notifications.call("CloseNotification", &(id,));
        }
    }

    /// The ring tone and vibration, until stopped.
    pub fn ring(&self) -> Option<u32> {
        let feedback = self.feedback()?;
        let hints = HashMap::<&str, Value>::new();
        feedback
            .call(
                "TriggerFeedback",
                &(APP, "phone-incoming-call", hints, 0_i32),
            )
            .ok()
    }

    pub fn stop_ringing(&self, id: u32) {
        if let Some(feedback) = self.feedback() {
            let _: Result<(), _> = feedback.call("EndFeedback", &(id,));
        }
    }

    /// Players fall silent for a call. Starting again is left to the person.
    pub fn pause_players(&self) {
        let Ok(dbus) = Proxy::new(
            &self.bus,
            "org.freedesktop.DBus",
            "/org/freedesktop/DBus",
            "org.freedesktop.DBus",
        ) else {
            return;
        };
        let names: Vec<String> = dbus.call("ListNames", &()).unwrap_or_default();
        for name in names
            .iter()
            .filter(|name| name.starts_with("org.mpris.MediaPlayer2."))
        {
            if let Ok(player) = Proxy::new(
                &self.bus,
                name.as_str(),
                "/org/mpris/MediaPlayer2",
                "org.mpris.MediaPlayer2.Player",
            ) {
                let _: Result<(), _> = player.call("Pause", &());
            }
        }
    }

    /// Touched notification buttons: the notification and the button's key.
    pub fn actions(&self) -> Result<Receiver<(u32, String)>> {
        let rule = zbus::MatchRule::builder()
            .msg_type(zbus::message::Type::Signal)
            .interface("org.freedesktop.Notifications")?
            .member("ActionInvoked")?
            .build();
        let messages = MessageIterator::for_match_rule(rule, &self.bus, Some(16))?;
        let (sender, receiver) = std::sync::mpsc::channel();
        let own = self.own.clone();
        std::thread::spawn(move || {
            for message in messages.flatten() {
                if let Ok((id, key)) = message.body().deserialize::<(u32, String)>()
                    && own.lock().unwrap().contains(&id)
                    && sender.send((id, key)).is_err()
                {
                    break;
                }
            }
        });
        Ok(receiver)
    }
}
