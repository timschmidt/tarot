//! What the person chose for the look: the theme and the size of text. Kept in
//! settings.toml's `[appearance]`, which Tarot's other programs read too.
use serde::{Deserialize, Deserializer, Serialize, Serializer};

#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Theme {
    #[default]
    Nocturne,
    Gold,
    Heritage,
    Vellum,
}

impl Theme {
    pub const ALL: [Self; 4] = [Self::Nocturne, Self::Gold, Self::Heritage, Self::Vellum];

    /// As the design packets name them.
    pub fn label(self) -> &'static str {
        match self {
            Self::Nocturne => "Nocturne",
            Self::Gold => "Gold",
            Self::Heritage => "Heritage",
            Self::Vellum => "Vellum",
        }
    }

    fn named(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|theme| theme.label().eq_ignore_ascii_case(name))
    }
}

/// Text sizes to choose from. Saved as the factor itself, so that others can use the
/// number as it is.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub enum TextSize {
    #[default]
    Normal,
    Large,
    Larger,
}

impl TextSize {
    pub const ALL: [Self; 3] = [Self::Normal, Self::Large, Self::Larger];

    pub const fn factor(self) -> f32 {
        match self {
            Self::Normal => 1.0,
            Self::Large => 1.15,
            Self::Larger => 1.3,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Normal => "Normal",
            Self::Large => "Large",
            Self::Larger => "Larger",
        }
    }

    /// The step nearest to a factor; None for one that no text should have.
    fn nearest(factor: f64) -> Option<Self> {
        let distance = |size: &Self| (f64::from(size.factor()) - factor).abs();
        Self::ALL
            .into_iter()
            .min_by(|a, b| distance(a).total_cmp(&distance(b)))
            .filter(|_| (0.5..=4.0).contains(&factor))
    }
}

impl Serialize for TextSize {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        // Through hundredths: 1.15 as f32 would be written as 1.149999976158142.
        serializer.serialize_f64(f64::from((self.factor() * 100.0).round()) / 100.0)
    }
}

/// A theme or size that this version does not know must not cost the person all their
/// other settings, so it reads as the default.
#[derive(Deserialize)]
#[serde(untagged)]
enum Loose {
    Name(String),
    Number(f64),
    Other(serde::de::IgnoredAny),
}

impl<'de> Deserialize<'de> for Theme {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(match Loose::deserialize(deserializer)? {
            Loose::Name(name) => Self::named(&name).unwrap_or_default(),
            Loose::Number(_) | Loose::Other(_) => Self::default(),
        })
    }
}

impl<'de> Deserialize<'de> for TextSize {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(match Loose::deserialize(deserializer)? {
            Loose::Number(factor) => Self::nearest(factor).unwrap_or_default(),
            Loose::Name(_) | Loose::Other(_) => Self::default(),
        })
    }
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, Hash, PartialEq, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    pub theme: Theme,
    #[serde(rename = "text_scale")]
    pub text: TextSize,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Change {
    Theme(Theme),
    Text(TextSize),
}

impl Settings {
    /// Apply a change; true when something changed.
    pub fn change(&mut self, change: Change) -> bool {
        let before = *self;
        match change {
            Change::Theme(theme) => self.theme = theme,
            Change::Text(text) => self.text = text,
        }
        *self != before
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn choices_are_written_plainly_and_read_back() {
        for theme in Theme::ALL {
            for text in TextSize::ALL {
                let settings = Settings { theme, text };
                let written = serde_json::to_string(&settings).unwrap();
                let read: Settings = serde_json::from_str(&written).unwrap();
                assert_eq!(read, settings, "{written}");
            }
        }
        let large = Settings {
            theme: Theme::Gold,
            text: TextSize::Large,
        };
        assert_eq!(
            serde_json::to_string(&large).unwrap(),
            r#"{"theme":"gold","text_scale":1.15}"#
        );
    }

    #[test]
    fn an_unknown_or_broken_choice_is_the_default_and_costs_nothing_else() {
        use TextSize::{Large, Larger, Normal};
        use Theme::{Gold, Nocturne, Vellum};
        for (written, theme, text) in [
            (
                r#"{"theme":"aubergine","text_scale":1.3}"#,
                Nocturne,
                Larger,
            ),
            (r#"{"theme":7,"text_scale":1.15}"#, Nocturne, Large),
            (r#"{"theme":["gold"]}"#, Nocturne, Normal),
            (r#"{"theme":"gold","text_scale":"big"}"#, Gold, Normal),
            (r#"{"theme":"Gold","text_scale":40}"#, Gold, Normal),
            (r#"{"theme":"vellum","text_scale":1}"#, Vellum, Normal),
            // From another version with other steps: the nearest one.
            (r#"{"text_scale":1.25}"#, Nocturne, Larger),
            ("{}", Nocturne, Normal),
        ] {
            let read: Settings = serde_json::from_str(written).unwrap();
            assert_eq!(read, Settings { theme, text }, "{written}");
        }
        assert!(serde_json::from_str::<Settings>(r#"{"colour":"red"}"#).is_err());
    }
}
