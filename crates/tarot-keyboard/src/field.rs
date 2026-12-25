//! What the text of the field should be, as far as the app and the keyboard itself have said.
//! Apps report late: Firefox answers each letter with the text from before it.
use crate::Surrounding;
use std::collections::VecDeque;

/// More unanswered letters than this are not worth remembering.
const KEEP: usize = 16;

#[derive(Default)]
pub struct Field {
    reported: Option<String>,
    /// The text and cursor after each edit that the app has not reported yet.
    edited: VecDeque<(String, usize)>,
}

impl Field {
    pub fn reported(&mut self, text: &str) {
        if let Some(index) = self.edited.iter().position(|(edited, _)| edited == text) {
            self.edited.drain(..=index);
        } else if self.reported.as_deref() != Some(text) {
            self.edited.clear();
        }
        self.reported = Some(text.into());
    }

    pub fn typed(&mut self, surrounding: &Surrounding, text: &str) {
        let start = surrounding.cursor.min(surrounding.anchor);
        let end = surrounding.cursor.max(surrounding.anchor);
        self.edit(surrounding, start, end, |cursor| (cursor, cursor), text);
    }

    pub fn erased(&mut self, surrounding: &Surrounding, before: usize, after: usize) {
        let place = |cursor: usize| (cursor.saturating_sub(before), cursor + after);
        let (start, end) = place(surrounding.cursor);
        self.edit(surrounding, start, end, place, "");
    }

    /// Replaces a part: `start..end` of what the app reported, or `later` around the cursor
    /// that an earlier edit left.
    fn edit(
        &mut self,
        surrounding: &Surrounding,
        start: usize,
        end: usize,
        later: impl Fn(usize) -> (usize, usize),
        with: &str,
    ) {
        let (mut text, (start, end)) = match self.edited.back() {
            Some((text, cursor)) => (text.clone(), later(*cursor)),
            None => (surrounding.text.clone(), (start, end)),
        };
        if text.get(start..end).is_none() {
            self.edited.clear();
            return;
        }
        text.replace_range(start..end, with);
        if self.edited.len() == KEEP {
            self.edited.pop_front();
        }
        self.edited.push_back((text, start + with.len()));
    }

    /// Whether this is the text here, now or as soon as the app has caught up.
    pub fn holds(&self, text: &str) -> bool {
        self.reported.as_deref() == Some(text)
            || self.edited.iter().any(|(edited, _)| edited == text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn late_reports_do_not_hide_what_was_typed_and_another_text_is_another_field() {
        let mut field = Field::default();
        let at = |text: &str, anchor| Surrounding {
            text: text.into(),
            cursor: text.len(),
            anchor,
        };
        assert!(!field.holds(""), "nothing is known yet");
        field.reported("");
        field.typed(&at("", 0), "a");
        field.typed(&at("", 0), "\u{e9}");
        // The app still speaks of the time before, then of the first letter.
        field.reported("");
        assert!(field.holds("a\u{e9}"));
        field.reported("a");
        assert!(field.holds("a\u{e9}") && field.holds("a"));
        assert!(!field.holds("other") && !field.holds("\u{e9}"));
        field.erased(&at("a", 1), 2, 0);
        assert!(field.holds("a"));
        field.reported("a\u{e9}");
        assert!(field.holds("a") && field.holds("a\u{e9}"));
        // A selection is replaced.
        field.reported("say hello");
        assert!(!field.holds("a"));
        field.typed(&at("say hello", 4), "x");
        assert!(field.holds("say x"));
    }
}
