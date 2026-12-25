//! Whether a file is of the kind an app asks for: by its name, as the shared MIME database
//! of the system knows names. Nothing is read from the files themselves.
use std::{
    collections::{HashMap, HashSet},
    ffi::OsStr,
    path::Path,
};
use tarot_core::portal::Filter;

#[derive(Default)]
pub struct Kinds {
    /// What follows the star in `*.png`, or a whole name, and its types.
    names: HashMap<String, Vec<String>>,
    /// A type and the more general ones it belongs to.
    parents: HashMap<String, Vec<String>>,
    /// Other names of types.
    aliases: HashMap<String, String>,
}

impl Kinds {
    pub fn read(folder: &Path) -> Self {
        let text = |name: &str| std::fs::read_to_string(folder.join(name)).unwrap_or_default();
        Self::parse(&text("globs2"), &text("subclasses"), &text("aliases"))
    }

    fn parse(globs: &str, subclasses: &str, aliases: &str) -> Self {
        let mut kinds = Self::default();
        for line in globs.lines().filter(|line| !line.starts_with('#')) {
            let mut parts = line.split(':').skip(1);
            if let (Some(kind), Some(glob)) = (parts.next(), parts.next()) {
                let name = glob.strip_prefix('*').unwrap_or(glob);
                if !name.contains(['*', '?', '[']) {
                    let types = kinds.names.entry(name.to_lowercase()).or_default();
                    types.push(kind.to_owned());
                }
            }
        }
        for (kind, parent) in subclasses.lines().filter_map(|line| line.split_once(' ')) {
            let parents = kinds.parents.entry(kind.to_owned()).or_default();
            parents.push(parent.to_owned());
        }
        let pairs = aliases.lines().filter_map(|line| line.split_once(' '));
        kinds.aliases = pairs.map(|(a, b)| (a.to_owned(), b.to_owned())).collect();
        kinds
    }

    /// All types of a file with this name. None if the name says nothing.
    fn types(&self, name: &str) -> HashSet<&str> {
        let name = name.to_lowercase();
        // The longest ending wins: `.tar.gz` before `.gz`.
        let endings = name.match_indices('.').map(|(at, _)| &name[at..]);
        let known = std::iter::once(name.as_str())
            .chain(endings)
            .find_map(|ending| self.names.get(ending));
        let mut open: Vec<&str> = known.into_iter().flatten().map(String::as_str).collect();
        let mut types = HashSet::new();
        while let Some(kind) = open.pop() {
            if types.insert(kind) {
                open.extend(
                    self.parents
                        .get(kind)
                        .into_iter()
                        .flatten()
                        .map(String::as_str),
                );
            }
        }
        types
    }

    pub fn matches(&self, name: &OsStr, filter: &Filter) -> bool {
        let name = name.to_string_lossy();
        if filter.patterns.iter().any(|pattern| glob(pattern, &name)) {
            return true;
        }
        if filter.types.is_empty() {
            return filter.patterns.is_empty();
        }
        let types = self.types(&name);
        // Better one file too many than one that cannot be found.
        if types.is_empty() {
            return filter.patterns.is_empty();
        }
        filter.types.iter().any(|wanted| {
            let wanted = self.aliases.get(wanted).unwrap_or(wanted);
            match wanted.strip_suffix('*') {
                Some(start) => types.iter().any(|kind| kind.starts_with(start)),
                None => types.contains(wanted.as_str()) || wanted == "application/octet-stream",
            }
        })
    }
}

/// Shell patterns with `*`, `?` and `[Pp]`, whatever the case.
fn glob(pattern: &str, name: &str) -> bool {
    let lower = |text: &str| text.to_lowercase().chars().collect::<Vec<_>>();
    let (pattern, name) = (lower(pattern), lower(name));
    let (mut p, mut n) = (0, 0);
    // Where to go on when the last star has to take one letter more.
    let mut star = None;
    while n < name.len() {
        if pattern.get(p) == Some(&'*') {
            star = Some((p + 1, n));
            p += 1;
        } else if let Some(next) = one(&pattern, p, name[n]) {
            p = next;
            n += 1;
        } else if let Some((after, taken)) = star {
            star = Some((after, taken + 1));
            (p, n) = (after, taken + 1);
        } else {
            return false;
        }
    }
    pattern[p..].iter().all(|letter| *letter == '*')
}

/// Match one letter; where the pattern goes on.
fn one(pattern: &[char], at: usize, letter: char) -> Option<usize> {
    let first = *pattern.get(at)?;
    let length = pattern[at + 1..].iter().position(|c| *c == ']');
    if let ('[', Some(length)) = (first, length) {
        let end = at + 1 + length;
        let set = &pattern[at + 1..end];
        let (not, set) = match set.first() {
            Some('!' | '^') => (true, &set[1..]),
            _ => (false, set),
        };
        let ranges = set.windows(3).filter(|part| part[1] == '-');
        let mut ranges = ranges.map(|part| part[0]..=part[2]);
        let found = set.contains(&letter) || ranges.any(|range| range.contains(&letter));
        return (found != not).then_some(end + 1);
    }
    (first == '?' || first == letter).then_some(at + 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds() -> Kinds {
        Kinds::parse(
            "# comment\n50:image/png:*.png\n50:text/x-python:*.py\n50:application/gzip:*.gz\n\
             50:application/x-compressed-tar:*.tar.gz\n50:text/x-makefile:makefile\n",
            "text/x-python text/plain\napplication/x-compressed-tar application/gzip\n",
            "image/x-png image/png\n",
        )
    }

    fn fits(name: &str, patterns: &[&str], types: &[&str]) -> bool {
        let own = |list: &[&str]| list.iter().map(|text| text.to_string()).collect();
        let filter = Filter {
            name: String::new(),
            patterns: own(patterns),
            types: own(types),
        };
        kinds().matches(name.as_ref(), &filter)
    }

    #[test]
    fn types_come_from_names() {
        assert!(fits("A.PNG", &[], &["image/*"]));
        assert!(fits("a.png", &[], &["image/x-png"]));
        assert!(!fits("a.png", &[], &["text/plain"]));
        assert!(fits("a.py", &[], &["text/plain"]));
        assert!(fits("Makefile", &[], &["text/x-makefile"]));
        assert!(fits("a.tar.gz", &[], &["application/gzip"]));
        assert!(fits("unknown.xyz", &[], &["image/*"]));
        assert!(fits("anything.png", &[], &[]));
    }

    #[test]
    fn patterns_are_read_as_toolkits_write_them() {
        assert!(fits("Photo.JPG", &["*.[jJ][pP][gG]"], &[]));
        assert!(fits("a.b.txt", &["*.txt"], &[]));
        assert!(!fits("a.txt.bak", &["*.txt"], &[]));
        assert!(!fits("unknown.xyz", &["*.png"], &["image/png"]));
        assert!(fits("part7", &["part[0-9]"], &[]) && !fits("partx", &["part[!a-z]"], &[]));
        assert!(fits("a", &["?"], &[]) && !fits("ab", &["?"], &[]) && fits("", &["*"], &[]));
    }
}
