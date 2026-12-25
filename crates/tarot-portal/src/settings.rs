//! Tarot's look, for apps that can follow it. It does not change while Tarot runs.
use std::collections::HashMap;
use tarot_core::design::NOCTURNE_ACCENT_COLOR as ACCENT;
use zbus::{
    fdo, interface,
    zvariant::{OwnedValue, Value},
};

const APPEARANCE: &str = "org.freedesktop.appearance";

pub struct Settings;

fn appearance() -> [(&'static str, Value<'static>); 3] {
    let [red, green, blue] = ACCENT.map(|part| f64::from(part) / 255.0);
    [
        // 1 means that a dark look is preferred.
        ("color-scheme", Value::U32(1)),
        // 0 means no preference for more contrast.
        ("contrast", Value::U32(0)),
        ("accent-color", Value::from((red, green, blue))),
    ]
}

/// An empty list or name means everything; a trailing `.*` stands for all names below.
fn wanted(namespaces: &[String]) -> bool {
    namespaces.is_empty()
        || namespaces.iter().any(|name| match name.strip_suffix('*') {
            Some(start) => APPEARANCE.starts_with(start),
            None => name.is_empty() || name == APPEARANCE,
        })
}

#[interface(name = "org.freedesktop.impl.portal.Settings")]
impl Settings {
    fn read_all(
        &self,
        namespaces: Vec<String>,
    ) -> fdo::Result<HashMap<&str, HashMap<&str, OwnedValue>>> {
        let mut all = HashMap::new();
        if wanted(&namespaces) {
            let mut look = HashMap::new();
            for (key, value) in appearance() {
                look.insert(key, value.try_into().map_err(zbus::Error::from)?);
            }
            all.insert(APPEARANCE, look);
        }
        Ok(all)
    }

    fn read(&self, namespace: &str, key: &str) -> fdo::Result<OwnedValue> {
        let found = appearance()
            .into_iter()
            .find(|(name, _)| namespace == APPEARANCE && *name == key);
        let (_, value) = found.ok_or_else(|| fdo::Error::Failed("No such setting".into()))?;
        Ok(value.try_into().map_err(zbus::Error::from)?)
    }

    #[zbus(property, name = "version")]
    fn version(&self) -> u32 {
        1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn namespaces_are_matched_as_the_portal_says() {
        let asked =
            |names: &[&str]| wanted(&names.iter().map(|n| n.to_string()).collect::<Vec<_>>());
        assert!(asked(&[]) && asked(&[""]) && asked(&["org.freedesktop.*"]));
        assert!(asked(&[
            "org.gnome.desktop.interface",
            "org.freedesktop.appearance"
        ]));
        assert!(!asked(&["org.gnome.*"]) && !asked(&["org.freedesktop"]));
    }

    #[test]
    fn colours_are_between_nothing_and_one() {
        let Settings = Settings;
        let colour = Settings.read(APPEARANCE, "accent-color").unwrap();
        let (red, green, blue) = <(f64, f64, f64)>::try_from(colour).unwrap();
        assert!(
            [red, green, blue]
                .iter()
                .all(|part| (0.0..=1.0).contains(part))
        );
        assert!(Settings.read(APPEARANCE, "other").is_err());
    }
}
