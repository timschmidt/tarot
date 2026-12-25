//! Tarot's look, for apps that can follow it.
use crate::{PATH, desk::Desk};
use std::{collections::HashMap, sync::Arc};
use tarot_core::portal::Look;
use zbus::{
    Connection, fdo, interface,
    object_server::SignalEmitter,
    zvariant::{OwnedValue, Value},
};

const APPEARANCE: &str = "org.freedesktop.appearance";
/// GTK has no other name for the size of text.
const INTERFACE: &str = "org.gnome.desktop.interface";

pub struct Settings(pub Arc<Desk>);

fn settings(look: Look) -> [(&'static str, &'static str, Value<'static>); 4] {
    let [red, green, blue] = look.accent.map(|part| f64::from(part) / 255.0);
    [
        // 1 means that a dark look is preferred.
        (APPEARANCE, "color-scheme", Value::U32(1)),
        // 0 means no preference for more contrast.
        (APPEARANCE, "contrast", Value::U32(0)),
        (APPEARANCE, "accent-color", Value::from((red, green, blue))),
        (
            INTERFACE,
            "text-scaling-factor",
            Value::F64(f64::from(look.text_percent) / 100.0),
        ),
    ]
}

/// An empty list or name means everything; a trailing `.*` stands for all names below.
fn wanted(namespaces: &[String], namespace: &str) -> bool {
    namespaces.is_empty()
        || namespaces.iter().any(|name| match name.strip_suffix('*') {
            Some(start) => namespace.starts_with(start),
            None => name.is_empty() || name == namespace,
        })
}

#[interface(name = "org.freedesktop.impl.portal.Settings")]
impl Settings {
    fn read_all(
        &self,
        namespaces: Vec<String>,
    ) -> fdo::Result<HashMap<&str, HashMap<&str, OwnedValue>>> {
        let mut all: HashMap<_, HashMap<_, _>> = HashMap::new();
        for (namespace, key, value) in settings(self.0.shell.look()) {
            if wanted(&namespaces, namespace) {
                let value = value.try_into().map_err(zbus::Error::from)?;
                all.entry(namespace).or_default().insert(key, value);
            }
        }
        Ok(all)
    }

    fn read(&self, namespace: &str, key: &str) -> fdo::Result<OwnedValue> {
        let found = settings(self.0.shell.look())
            .into_iter()
            .find(|(space, name, _)| *space == namespace && *name == key);
        let (_, _, value) = found.ok_or_else(|| fdo::Error::Failed("No such setting".into()))?;
        Ok(value.try_into().map_err(zbus::Error::from)?)
    }

    #[zbus(property, name = "version")]
    fn version(&self) -> u32 {
        1
    }

    #[zbus(signal)]
    async fn setting_changed(
        emitter: &SignalEmitter<'_>,
        namespace: &str,
        key: &str,
        value: Value<'_>,
    ) -> zbus::Result<()>;
}

/// Tell the apps when the person chooses another theme or text size.
pub async fn follow_look(connection: Connection, desk: Arc<Desk>) {
    let mut told = settings(desk.shell.look());
    loop {
        desk.shell.look_changed().await;
        let now = settings(desk.shell.look());
        let Ok(emitter) = SignalEmitter::new(&connection, PATH) else {
            return;
        };
        for (before, (namespace, key, value)) in told.iter().zip(&now) {
            if before.2 != *value {
                let value = value.try_clone().expect("no files in it");
                let _ = Settings::setting_changed(&emitter, namespace, key, value).await;
            }
        }
        told = now;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn namespaces_are_matched_as_the_portal_says() {
        let asked = |names: &[&str]| {
            let names: Vec<_> = names.iter().map(|n| n.to_string()).collect();
            [APPEARANCE, INTERFACE].map(|namespace| wanted(&names, namespace))
        };
        assert_eq!(asked(&[]), [true, true]);
        assert_eq!(asked(&[""]), [true, true]);
        assert_eq!(asked(&["org.freedesktop.*"]), [true, false]);
        assert_eq!(asked(&["org.gnome.*"]), [false, true]);
        assert_eq!(asked(&[INTERFACE, APPEARANCE]), [true, true]);
        assert_eq!(asked(&["org.freedesktop"]), [false, false]);
    }

    #[test]
    fn apps_hear_of_the_chosen_accent_and_text_size() {
        let (shell, tarot) = crate::shell::tests::pair();
        let settings = Settings(Arc::new(Desk::with(shell.clone())));
        let accent = |settings: &Settings| {
            let color = settings.read(APPEARANCE, "accent-color").unwrap();
            <(f64, f64, f64)>::try_from(color).unwrap()
        };
        let before = accent(&settings);
        let look = tarot_core::portal::Look {
            accent: [255, 0, 51],
            text_percent: 115,
        };
        crate::shell::tests::say(&tarot, &tarot_core::portal::ToPortal::Look(look));
        drop(tarot);
        shell.listen().unwrap();
        assert_ne!(before, accent(&settings));
        assert_eq!(accent(&settings), (1.0, 0.0, 0.2));
        let text = settings.read(INTERFACE, "text-scaling-factor").unwrap();
        assert_eq!(f64::try_from(text).unwrap(), 1.15);
        assert!(settings.read(APPEARANCE, "other").is_err());
    }
}
