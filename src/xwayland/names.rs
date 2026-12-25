//! Which application an X11 window belongs to. Windows say their class, such as
//! `XTerm`; Tarot's cards, favourites and search use desktop entry names.
use std::collections::HashMap;

/// What a desktop entry says about its windows, besides its own name.
pub struct Entry<'a> {
    /// The entry's file name, such as `org.gnome.gedit.desktop`.
    pub id: &'a str,
    pub window_class: Option<&'a str>,
    pub program: Option<&'a str>,
}

/// Lower-case window class to the entry's name without `.desktop`.
#[derive(Clone, Debug, Default)]
pub struct WindowNames(HashMap<String, String>);

impl WindowNames {
    /// The best evidence wins: the class the entry names, the entry's own name,
    /// the last part of a reversed domain name, then the program it runs. The
    /// last two count only when they fit one application.
    pub fn new<'a>(entries: impl IntoIterator<Item = Entry<'a>>) -> Self {
        let mut ranks: [HashMap<String, Option<String>>; 4] = Default::default();
        for entry in entries {
            let id = entry.id.strip_suffix(".desktop").unwrap_or(entry.id);
            let class = entry.window_class.filter(|class| !class.is_empty());
            let last = id.rsplit_once('.').map(|(_, last)| last);
            let program = entry
                .program
                .and_then(|program| program.rsplit('/').next())
                .filter(|program| !program.is_empty());
            for (rank, name) in [class, Some(id), last, program].into_iter().enumerate() {
                let Some(name) = name else { continue };
                ranks[rank]
                    .entry(name.to_lowercase())
                    .and_modify(|known| {
                        if rank >= 2 && known.as_deref() != Some(id) {
                            *known = None;
                        }
                    })
                    .or_insert_with(|| Some(id.to_owned()));
            }
        }
        let mut names = HashMap::new();
        for rank in ranks {
            for (name, id) in rank {
                if let Some(id) = id {
                    names.entry(name).or_insert(id);
                }
            }
        }
        Self(names)
    }

    pub fn application(&self, class: &str) -> Option<&str> {
        self.0.get(&class.to_lowercase()).map(String::as_str)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry<'a>(id: &'a str, class: Option<&'a str>, program: &'a str) -> Entry<'a> {
        Entry {
            id,
            window_class: class,
            program: Some(program),
        }
    }

    #[test]
    fn classes_lead_to_the_entry_that_names_them_best() {
        let names = WindowNames::new([
            entry("xterm.desktop", None, "/usr/bin/xterm"),
            entry("org.gnome.gedit.desktop", None, "/usr/bin/gedit"),
            entry(
                "writer.desktop",
                Some("libreoffice-writer"),
                "/usr/bin/soffice",
            ),
            entry("calc.desktop", Some("libreoffice-calc"), "/usr/bin/soffice"),
            entry("impostor.desktop", None, "/opt/xterm"),
        ]);
        assert_eq!(names.application("XTerm"), Some("xterm"));
        assert_eq!(names.application("Gedit"), Some("org.gnome.gedit"));
        assert_eq!(names.application("libreoffice-calc"), Some("calc"));
        assert_eq!(names.application("soffice"), None, "fits two applications");
        assert_eq!(names.application("Unknown"), None);
    }
}
