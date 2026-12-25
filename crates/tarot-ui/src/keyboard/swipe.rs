//! Gesture typing on the letter keys: follow one finger, turn a swipe into a
//! word, and offer the other likely words. Private and numeric layouts never
//! record a path.
use super::{
    Action,
    finger::{Finger, SLIP},
};
use egui::{Event, PointerButton, Pos2, Rect, Stroke, pos2, vec2};
use tarot_swipe::{Keys, english, recognize};

/// The suggestion row above the keys. It is always there, so the keys never
/// move when suggestions appear.
pub const BAR: f32 = 30.0;
/// The word itself and its alternatives.
const OFFERED: usize = 4;
const MAX_POINTS: usize = 2048;

/// What kind of text the words go into. It decides when they are set apart.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Text {
    #[default]
    Prose,
    /// A web or e-mail address has no spaces.
    Address,
    /// In a command, punctuation mostly joins: `notes.txt`, `--all`, `~/music`.
    Command,
}

#[derive(Clone, Debug, Default)]
pub struct Swipe {
    /// Set from the press until the release of a contact on a letter key.
    path: Vec<Pos2>,
    start: Option<(char, Rect)>,
    swiping: bool,
    /// The swiped word before the cursor, while nothing else has been typed.
    word: Option<String>,
    /// The text before the cursor ends in a way that a new word needs a space.
    joins: bool,
    pub(super) text: Text,
    pub(super) offers: Vec<String>,
}

impl Text {
    /// Whether a word that follows `before` needs a space first.
    fn joins(self, before: &str) -> bool {
        before.chars().next_back().is_some_and(|last| match self {
            Self::Prose => last.is_alphanumeric() || ",;:.!?)".contains(last),
            Self::Address => false,
            Self::Command => last.is_alphanumeric(),
        })
    }
}

impl Swipe {
    /// Forget the last word. Its text stays; it can no longer be replaced.
    pub fn forget(&mut self) {
        self.word = None;
        self.offers.clear();
    }

    /// The field reports the text before the cursor. If that no longer ends in the
    /// last swiped word, the cursor moved or the app edited it.
    pub fn follows(&mut self, before: &str) {
        if self
            .word
            .as_ref()
            .is_some_and(|word| !before.ends_with(word))
        {
            self.forget();
        }
        self.joins = self.text.joins(before);
    }

    fn space(&self) -> &'static str {
        if self.joins { " " } else { "" }
    }

    /// Follow this frame's pointer events over the drawn letter keys. Returns
    /// whether a swipe ended, so that the contact types no letter.
    pub fn follow(
        &mut self,
        events: &[Event],
        keys: &[(char, Rect)],
        shift: bool,
        actions: &mut Vec<Action>,
    ) -> bool {
        let mut swiped = false;
        for event in events {
            match event {
                Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed: true,
                    ..
                } => {
                    self.end();
                    self.start = keys.iter().find(|(_, rect)| rect.contains(*pos)).copied();
                    if self.start.is_some() {
                        self.path.push(*pos);
                        // Index the words now, not when the finger lifts.
                        english();
                    }
                }
                Event::PointerMoved(pos) => self.extend(*pos),
                Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed: false,
                    ..
                } => {
                    self.extend(*pos);
                    if self.swiping {
                        swiped = true;
                        self.recognize(keys, shift, actions);
                    }
                    self.end();
                }
                // A cancelled touch ends without a release.
                Event::PointerGone => self.end(),
                _ => {}
            }
        }
        swiped
    }

    fn extend(&mut self, pos: Pos2) {
        if self.start.is_none() {
            return;
        }
        if self.path.len() < MAX_POINTS && self.path.last().is_none_or(|last| *last != pos) {
            self.path.push(pos);
        }
        self.swiping |= self
            .start
            .is_some_and(|(_, rect)| !rect.expand(SLIP).contains(pos));
    }

    fn end(&mut self) {
        self.path.clear();
        self.start = None;
        self.swiping = false;
    }

    fn recognize(&mut self, keys: &[(char, Rect)], shift: bool, actions: &mut Vec<Action>) {
        let Some(first) = keys.first() else {
            return;
        };
        let below = keys
            .iter()
            .map(|(_, rect)| rect.center().y - first.1.center().y)
            .filter(|down| *down > 1.0)
            .fold(f32::INFINITY, f32::min);
        let pitch = (first.1.width() + 4.0, below.min(200.0));
        let centers = keys.iter().map(|(letter, rect)| {
            let center = rect.center();
            (*letter, (center.x, center.y))
        });
        let path: Vec<_> = self.path.iter().map(|pos| (pos.x, pos.y)).collect();
        let found = recognize(english(), &Keys::new(pitch, centers), &path, OFFERED);
        let mut offers = found.into_iter().map(|word| match word {
            word if shift => capitalized(word),
            word => word.to_owned(),
        });
        let Some(word) = offers.next() else {
            return;
        };
        let space = self.space();
        actions.push(Action::Text(format!("{space}{word}")));
        self.offers = std::iter::once(word.clone()).chain(offers).collect();
        self.joins = self.text.joins(&word);
        self.word = Some(word);
    }

    /// The space a swiped word still needs before this typed character.
    pub fn typed(&mut self, text: &str) -> &'static str {
        let joins = text.chars().next().is_some_and(char::is_alphanumeric);
        let space = if self.word.is_some() && joins {
            self.space()
        } else {
            ""
        };
        self.forget();
        self.joins = self.text.joins(text);
        space
    }

    /// Backspace right after a swipe takes back the whole word. The space before
    /// it stays, ready for another try.
    pub fn backspace(&mut self, actions: &mut Vec<Action>) {
        let count = self.word.as_ref().map_or(1, |word| word.chars().count());
        actions.extend(std::iter::repeat_n(Action::Backspace, count));
        self.joins &= self.word.is_none();
        self.forget();
    }

    fn replace(&mut self, offer: usize, actions: &mut Vec<Action>) {
        let (Some(word), Some(chosen)) = (&self.word, self.offers.get(offer).cloned()) else {
            return;
        };
        if *word != chosen {
            actions.extend(std::iter::repeat_n(Action::Backspace, word.chars().count()));
            actions.push(Action::Text(chosen.clone()));
            self.word = Some(chosen);
        }
    }

    /// The suggestion row, or the layout's name while there is no word.
    pub fn bar(
        &mut self,
        ui: &mut egui::Ui,
        label: &str,
        finger: &Finger,
        actions: &mut Vec<Action>,
    ) {
        let (rect, _) =
            ui.allocate_exact_size(vec2(ui.available_width(), BAR), egui::Sense::hover());
        if self.offers.is_empty() {
            ui.painter().text(
                pos2(rect.left() + 2.0, rect.center().y),
                egui::Align2::LEFT_CENTER,
                label,
                egui::FontId::proportional(12.0),
                crate::theme::roles().key_text,
            );
            return;
        }
        let width = rect.width() / self.offers.len() as f32;
        let mut chosen = None;
        for (index, offer) in self.offers.iter().enumerate() {
            let cell = Rect::from_min_size(
                pos2(rect.left() + width * index as f32, rect.top()),
                vec2(width, BAR),
            );
            let response = ui.interact(
                cell,
                ui.id().with(("swipe-offer", index)),
                egui::Sense::click(),
            );
            response.widget_info(|| {
                egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), offer)
            });
            if response.is_pointer_button_down_on() {
                ui.painter()
                    .rect_filled(cell.shrink(2.0), 5.0, crate::theme::roles().key_pressed);
            }
            let current = self.word.as_ref() == Some(offer);
            let font = egui::FontId::proportional(if current { 17.0 } else { 15.0 });
            let text =
                ui.painter()
                    .layout_no_wrap(offer.clone(), font, crate::theme::roles().key_text);
            let at = cell.center() - text.size() * 0.5;
            ui.painter().with_clip_rect(cell).galley(
                at,
                text.clone(),
                crate::theme::roles().key_text,
            );
            if current {
                ui.painter().hline(
                    (at.x)..=(at.x + text.size().x),
                    at.y + text.size().y + 1.0,
                    Stroke::new(1.5_f32, crate::theme::roles().key_text),
                );
            }
            if index > 0 {
                ui.painter().vline(
                    cell.left(),
                    (cell.top() + 7.0)..=(cell.bottom() - 7.0),
                    Stroke::new(1.0_f32, crate::theme::roles().key_edge),
                );
            }
            if finger.pressed(&response) {
                chosen = Some(index);
            }
        }
        if let Some(index) = chosen {
            self.replace(index, actions);
        }
    }

    /// The finger's recent path, fading towards its start.
    pub fn trail(&self, painter: &egui::Painter) {
        if !self.swiping {
            return;
        }
        let recent = &self.path[self.path.len().saturating_sub(48)..];
        for (index, pair) in recent.windows(2).enumerate() {
            let age = (index + 1) as f32 / recent.len() as f32;
            let color = crate::theme::roles()
                .key_trail
                .gamma_multiply(0.2 + 0.7 * age);
            painter.line_segment([pair[0], pair[1]], Stroke::new(2.0 + 3.0 * age, color));
        }
    }
}

fn capitalized(word: &str) -> String {
    let mut letters = word.chars();
    letters.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(letters).collect()
    })
}
