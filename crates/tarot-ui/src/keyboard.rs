pub use tarot_core::KeyboardAction as Action;
mod finger;
mod swipe;
pub mod terminal;

use egui::Rect;
use finger::Finger;
use swipe::Swipe;
pub use swipe::Text;

/// Retain the order of taps that arrived while the native keyboard waited for
/// a frame callback. egui widgets expose one click per frame: giving them two
/// completed taps together silently loses input, including page/modifier keys.
/// Stop at the first release so later motion cannot move this click's target.
/// The caller must schedule another frame while events remain queued.
pub fn take_pointer_frame(events: &mut Vec<egui::Event>) -> Vec<egui::Event> {
    let end = events
        .iter()
        .position(|event| {
            matches!(
                event,
                egui::Event::PointerButton {
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    ..
                }
            )
        })
        .map_or(events.len(), |index| index + 1);
    events.drain(..end).collect()
}

/// What one frame of typing can change.
#[derive(Clone, Default)]
struct State {
    shift: bool,
    symbols: bool,
    symbols_more: bool,
    finger: Finger,
    swipe: Swipe,
}

/// Which words a layout takes, beside single keys.
#[derive(Clone, Copy, Eq, PartialEq)]
enum Words {
    /// Private and numeric entry: no path is followed and no word suggested.
    Never,
    Swiped,
    /// A chosen Ctrl or Alt makes the next key a shortcut, not text.
    Shortcut,
}

#[derive(Clone, Default)]
pub struct KeyboardUi {
    state: State,
    /// egui may run a frame's layout twice; the second run starts from here.
    frame_start: Option<(u64, State)>,
}

impl KeyboardUi {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// Call when the field reports its text before the cursor. Swiped words are
    /// spaced from it, and suggestions end when it changed for another reason.
    pub fn text_before(&mut self, before: &str) {
        self.state.swipe.follows(before);
    }

    /// What the field holds. Lasts until `reset`.
    pub fn set_text(&mut self, text: Text) {
        self.state.swipe.text = text;
    }

    pub fn show(&mut self, ctx: &egui::Context, numeric: bool, secure: bool) -> Vec<Action> {
        let mut actions = Vec::new();
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(PANEL).inner_margin(5.0))
            .show(ctx, |ui| {
                actions = self.show_in_ui(ui, numeric, secure);
            });
        actions
    }

    pub fn show_in_ui(&mut self, ui: &mut egui::Ui, numeric: bool, secure: bool) -> Vec<Action> {
        self.begin_frame(ui);
        let (label, words) = match (secure, numeric) {
            (true, _) => ("Private entry", Words::Never),
            (false, true) => ("English", Words::Never),
            (false, false) => ("English", Words::Swiped),
        };
        self.show_layout(ui, numeric, label, words)
    }

    pub fn show_terminal(
        &mut self,
        ctx: &egui::Context,
        controls: &mut terminal::Controls,
    ) -> (Vec<Action>, Vec<terminal::Key>) {
        let mut actions = Vec::new();
        let mut keys = Vec::new();
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(PANEL).inner_margin(5.0))
            .show(ctx, |ui| {
                self.begin_frame(ui);
                keys = controls.show(ui, &self.state.finger);
                if !keys.is_empty() {
                    // The cursor moved, or the program changed the line.
                    self.state.swipe.follows("");
                }
                let words = if controls.modifiers().any() {
                    Words::Shortcut
                } else {
                    Words::Swiped
                };
                actions = self.show_layout(ui, false, controls.label(), words);
            });
        (actions, keys)
    }

    fn begin_frame(&mut self, ui: &egui::Ui) {
        crate::theme::install(ui.ctx());
        let frame = ui.ctx().cumulative_frame_nr();
        match &self.frame_start {
            Some((previous, state)) if *previous == frame => self.state = state.clone(),
            _ => self.frame_start = Some((frame, self.state.clone())),
        }
        self.state.finger.follow(ui);
    }

    fn show_layout(
        &mut self,
        ui: &mut egui::Ui,
        numeric: bool,
        label: &str,
        words: Words,
    ) -> Vec<Action> {
        let mut actions = Vec::new();
        key_style(ui);
        let finger = self.state.finger;
        let key = |ui: &mut egui::Ui, label: &str, width: f32, height: f32| {
            finger.pressed(&key(ui, label, width, height))
        };
        if words != Words::Never {
            self.state.swipe.bar(ui, label, &finger, &mut actions);
        } else {
            ui.label(
                egui::RichText::new(label)
                    .size(12.0)
                    .color(crate::theme::APP_TEXT),
            );
        }
        // Swipes run over the letters page only.
        let mut letters = Vec::new();
        let shifted = self.state.shift;
        let mut typed = Vec::new();
        let row_height = ((ui.available_height() - 12.0) / 4.0).max(20.0);
        if numeric {
            for row in ["123", "456", "789"] {
                self.row(ui, row, row_height, &mut typed, &mut letters);
            }
            ui.horizontal(|ui| {
                let w = (ui.available_width() - 12.0) / 4.0;
                for (label, action) in [
                    ("Hide", Action::Hide),
                    ("0", Action::Text("0".into())),
                    ("Bksp", Action::Backspace),
                    ("Enter", Action::Enter),
                ] {
                    if key(ui, label, w, row_height) {
                        typed.push(action);
                    }
                }
            });
        } else {
            self.row(
                ui,
                if self.state.symbols && self.state.symbols_more {
                    "`~^|\\[]{}$"
                } else if self.state.symbols {
                    "1234567890"
                } else {
                    "qwertyuiop"
                },
                row_height,
                &mut typed,
                &mut letters,
            );
            self.row(
                ui,
                if self.state.symbols && self.state.symbols_more {
                    "+=<>:;'\","
                } else if self.state.symbols {
                    "@#€%&*()-"
                } else {
                    "asdfghjkl"
                },
                row_height,
                &mut typed,
                &mut letters,
            );
            ui.horizontal(|ui| {
                let width = ui.available_width();
                let side = width * 0.125;
                let letter = (width - side * 2.0 - 32.0) / 7.0;
                if key(
                    ui,
                    if self.state.symbols {
                        if self.state.symbols_more {
                            "123"
                        } else {
                            "#+="
                        }
                    } else if self.state.shift {
                        "SHIFT"
                    } else {
                        "Shift"
                    },
                    side,
                    row_height,
                ) {
                    if self.state.symbols {
                        self.state.symbols_more = !self.state.symbols_more;
                    } else {
                        self.state.shift = !self.state.shift;
                    }
                }
                for ch in (if self.state.symbols && self.state.symbols_more {
                    "É🙂?!/_."
                } else if self.state.symbols {
                    "é🙂?!/_."
                } else {
                    "zxcvbnm"
                })
                .chars()
                {
                    let text = self.character(ch);
                    let key = plain_key(ui, &text, letter, row_height);
                    letters.push((ch, key.rect));
                    if finger.pressed(&key) {
                        typed.push(Action::Text(text));
                        self.state.shift = false;
                    }
                }
                if key(ui, "Bksp", side, row_height) {
                    typed.push(Action::Backspace);
                }
            });
            ui.horizontal(|ui| {
                let w = ui.available_width();
                if key(
                    ui,
                    if self.state.symbols { "ABC" } else { "?123" },
                    w * 0.15,
                    row_height,
                ) {
                    self.state.symbols = !self.state.symbols;
                    self.state.symbols_more = false;
                    self.state.shift = false;
                }
                if key(ui, "space", w * 0.45 - 4.0, row_height) {
                    typed.push(Action::Text(" ".into()));
                }
                if key(ui, "Enter", w * 0.18 - 4.0, row_height) {
                    typed.push(Action::Enter);
                }
                if key(ui, "Hide", w * 0.22 - 4.0, row_height) {
                    typed.push(Action::Hide);
                }
            });
        }

        if words == Words::Never {
            return typed;
        }
        if words == Words::Shortcut {
            if !typed.is_empty() {
                self.state.swipe.follows("");
            }
            return typed;
        }
        if self.state.symbols {
            letters.clear();
        }
        let events = ui.input(|input| input.events.clone());
        if self
            .state
            .swipe
            .follow(&events, &letters, shifted, &mut actions)
        {
            // It may have ended back on the key it started from.
            typed.clear();
            self.state.shift = shifted && actions.is_empty();
        }
        for action in typed {
            match action {
                Action::Text(text) => {
                    let space = self.state.swipe.typed(&text);
                    actions.push(Action::Text(format!("{space}{text}")));
                }
                Action::Backspace => self.state.swipe.backspace(&mut actions),
                other => {
                    self.state.swipe.follows("");
                    actions.push(other);
                }
            }
        }
        self.state.swipe.trail(ui.painter());
        actions
    }

    fn character(&self, ch: char) -> String {
        if self.state.shift {
            ch.to_uppercase().collect()
        } else {
            ch.to_string()
        }
    }
    fn row(
        &mut self,
        ui: &mut egui::Ui,
        row: &str,
        height: f32,
        actions: &mut Vec<Action>,
        letters: &mut Vec<(char, Rect)>,
    ) {
        ui.horizontal(|ui| {
            let count = row.chars().count() as f32;
            let width = (ui.available_width() - 4.0 * (count - 1.0)) / count;
            for ch in row.chars() {
                let text = self.character(ch);
                let key = plain_key(ui, &text, width, height);
                letters.push((ch, key.rect));
                if self.state.finger.pressed(&key) {
                    actions.push(Action::Text(text));
                    self.state.shift = false;
                }
            }
        });
    }
}

// Packet 10's light keyboard: a grey-green panel, pale character keys and
// dark function keys.
/// The keyboard panel behind the keys.
pub const PANEL: egui::Color32 = egui::Color32::from_rgb(159, 168, 162);
/// A character key at rest (tests locate keys by this exact colour).
pub const KEY: egui::Color32 = egui::Color32::from_rgb(224, 228, 217);
const KEY_PRESSED: egui::Color32 = egui::Color32::from_rgb(186, 194, 180);
const FUNCTION_KEY: egui::Color32 = egui::Color32::from_rgb(47, 52, 53);
const FUNCTION_PRESSED: egui::Color32 = egui::Color32::from_rgb(78, 86, 86);
const EDGE: egui::Color32 = egui::Color32::from_rgb(132, 142, 134);

fn key_style(ui: &mut egui::Ui) {
    ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
    paint_keys(ui, KEY, KEY_PRESSED, crate::theme::APP_TEXT);
}

fn paint_keys(ui: &mut egui::Ui, rest: egui::Color32, pressed: egui::Color32, text: egui::Color32) {
    let widgets = &mut ui.visuals_mut().widgets;
    for (state, fill) in [
        (&mut widgets.inactive, rest),
        (&mut widgets.hovered, rest),
        (&mut widgets.active, pressed),
    ] {
        state.bg_fill = fill;
        state.weak_bg_fill = fill;
        state.fg_stroke.color = text;
        state.bg_stroke = egui::Stroke::new(1.0_f32, EDGE);
    }
}

/// Draws a key. `Finger` decides whether it was struck.
fn key(ui: &mut egui::Ui, label: &str, width: f32, height: f32) -> egui::Response {
    let label = if label == "🙂" { ":)" } else { label };
    if matches!(label, "Shift" | "SHIFT" | "Bksp" | "Enter") {
        return ui
            .scope(|ui| {
                paint_keys(ui, FUNCTION_KEY, FUNCTION_PRESSED, crate::theme::TEXT);
                match label {
                    "Shift" | "SHIFT" => glyph_key(ui, label, width, height),
                    "Bksp" => glyph_key(ui, label, width, height),
                    _ => plain_key(ui, label, width, height),
                }
            })
            .inner;
    }
    plain_key(ui, label, width, height)
}

/// Packet 10 draws Shift and Backspace as glyphs; Lato has neither, so they
/// are vector shapes. The accessible names stay "Shift" and "Backspace".
fn glyph_key(ui: &mut egui::Ui, label: &str, width: f32, height: f32) -> egui::Response {
    let response = ui.add_sized([width, height], egui::Button::new("").corner_radius(5.0));
    response.widget_info(|| {
        if label == "Bksp" {
            egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), "Backspace")
        } else {
            let on = label == "SHIFT";
            egui::WidgetInfo::selected(egui::WidgetType::Button, ui.is_enabled(), on, "Shift")
        }
    });
    let color = ui.style().interact(&response).fg_stroke.color;
    let stroke = egui::Stroke::new(1.6_f32, color);
    let c = response.rect.center();
    let at = |x: f32, y: f32| c + egui::vec2(x, y);
    let painter = ui.painter();
    match label {
        "Bksp" => {
            let outline = vec![
                at(-11.0, 0.0),
                at(-5.0, -7.0),
                at(10.0, -7.0),
                at(10.0, 7.0),
                at(-5.0, 7.0),
            ];
            painter.add(egui::Shape::closed_line(outline, stroke));
            painter.line_segment([at(-1.0, -3.0), at(5.0, 3.0)], stroke);
            painter.line_segment([at(5.0, -3.0), at(-1.0, 3.0)], stroke);
        }
        _ => {
            let arrow = vec![
                at(0.0, -9.0),
                at(9.0, 0.0),
                at(4.0, 0.0),
                at(4.0, 8.0),
                at(-4.0, 8.0),
                at(-4.0, 0.0),
                at(-9.0, 0.0),
            ];
            if label == "SHIFT" {
                // Filled while active: the head and stem are each convex.
                painter.add(egui::Shape::convex_polygon(
                    vec![at(0.0, -9.0), at(9.0, 0.0), at(-9.0, 0.0)],
                    color,
                    egui::Stroke::NONE,
                ));
                painter.rect_filled(
                    egui::Rect::from_min_max(at(-4.0, 0.0), at(4.0, 8.0)),
                    0.0,
                    color,
                );
            }
            painter.add(egui::Shape::closed_line(arrow, stroke));
        }
    }
    response
}

fn plain_key(ui: &mut egui::Ui, label: &str, width: f32, height: f32) -> egui::Response {
    let name = match label {
        "🙂" | ":)" => "Smile",
        "space" => "Space",
        "Hide" => "Hide keyboard",
        "?123" => "Numbers and symbols",
        "#+=" => "More symbols",
        "123" => "Numbers",
        "ABC" => "Letters",
        _ => label,
    };
    let label = if label == "🙂" { ":)" } else { label };
    let size: f32 = if label.chars().count() > 2 {
        14.0
    } else {
        21.0
    };
    // A button grows to fit its text, which would push the last row off a
    // landscape keyboard.
    let text = egui::RichText::new(label).size(size.min(height * 0.7));
    let response = ui.add_sized([width, height], egui::Button::new(text).corner_radius(5.0));
    response
        .widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), name));
    response
}

#[cfg(test)]
mod input_tests {
    use super::*;
    use egui::{Context, Event, Modifiers, PointerButton, Pos2, RawInput, Rect, pos2, vec2};

    fn tap(events: &mut Vec<Event>, x: f32, y: f32) {
        let pos = egui::pos2(x, y);
        events.push(Event::PointerMoved(pos));
        for pressed in [true, false] {
            events.push(Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            });
        }
        // Native wl_touch emits this after each completed contact.
        events.push(Event::PointerGone);
    }

    fn frame(ctx: &Context, keyboard: &mut KeyboardUi, events: Vec<Event>) -> Vec<Action> {
        let mut actions = Vec::new();
        let _ = ctx.run(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(360.0, 240.0))),
                time: Some(ctx.cumulative_frame_nr() as f64 / 60.0),
                events,
                focused: true,
                ..Default::default()
            },
            |ctx| actions = keyboard.show(ctx, false, false),
        );
        actions
    }

    fn queued(ctx: &Context, keyboard: &mut KeyboardUi, events: &mut Vec<Event>) -> Vec<Action> {
        let mut actions = Vec::new();
        while !events.is_empty() {
            actions.extend(frame(ctx, keyboard, take_pointer_frame(events)));
        }
        actions
    }

    #[test]
    fn completed_native_taps_survive_a_stalled_frame() {
        let ctx = Context::default();
        let mut keyboard = KeyboardUi::default();
        frame(&ctx, &mut keyboard, vec![]);
        frame(&ctx, &mut keyboard, vec![]);
        let mut events = Vec::new();
        for (x, y) in [(143.07143, 165.0), (22.66667, 113.0), (140.66667, 113.0)] {
            tap(&mut events, x, y);
        }
        assert_eq!(
            queued(&ctx, &mut keyboard, &mut events),
            vec![
                Action::Text("c".into()),
                Action::Text("a".into()),
                Action::Text("f".into())
            ]
        );
        assert!(frame(&ctx, &mut keyboard, vec![]).is_empty());
    }

    #[test]
    fn queued_shift_and_symbol_pages_apply_before_later_letters() {
        let ctx = Context::default();
        let mut keyboard = KeyboardUi::default();
        frame(&ctx, &mut keyboard, vec![]);
        frame(&ctx, &mut keyboard, vec![]);
        let mut events = Vec::new();
        for (x, y) in [
            (23.0, 165.0),
            (22.66667, 113.0),
            (140.66667, 113.0),
            (30.0, 217.0),
            (69.21429, 165.0),
            (30.0, 217.0),
            (22.66667, 113.0),
        ] {
            tap(&mut events, x, y);
        }
        assert_eq!(
            queued(&ctx, &mut keyboard, &mut events),
            vec![
                Action::Text("A".into()),
                Action::Text("f".into()),
                Action::Text("é".into()),
                Action::Text("a".into())
            ]
        );
    }

    #[test]
    fn canceled_held_contact_cannot_activate_a_key_before_queued_new_taps() {
        let ctx = Context::default();
        let mut keyboard = KeyboardUi::default();
        frame(&ctx, &mut keyboard, vec![]);
        let mut held = Vec::new();
        tap(&mut held, 140.66667, 113.0);
        held.truncate(2);
        assert!(frame(&ctx, &mut keyboard, held).is_empty());
        let mut events = Vec::new();
        crate::cancel_pointer_input(&mut events);
        tap(&mut events, 143.07143, 165.0);
        tap(&mut events, 22.66667, 113.0);
        assert_eq!(
            queued(&ctx, &mut keyboard, &mut events),
            vec![Action::Text("c".into()), Action::Text("a".into())]
        );
    }

    #[test]
    fn queued_terminal_modifier_is_consumed_by_only_the_next_key() {
        let ctx = Context::default();
        let mut keyboard = KeyboardUi::default();
        let mut controls = terminal::Controls::default();
        let mut events = Vec::new();
        for (x, y) in [(28.0, 27.0), (21.0, 108.0), (21.0, 108.0)] {
            tap(&mut events, x, y);
        }
        let mut typed = Vec::new();
        // Warm up real widgets before processing the entire delayed input batch.
        for _ in 0..2 {
            let _ = ctx.run(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(360.0, 288.0))),
                    ..Default::default()
                },
                |ctx| {
                    keyboard.show_terminal(ctx, &mut controls);
                },
            );
        }
        while !events.is_empty() {
            let mut result = (Vec::new(), Vec::new());
            let _ = ctx.run(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(360.0, 288.0))),
                    events: take_pointer_frame(&mut events),
                    ..Default::default()
                },
                |ctx| {
                    result = keyboard.show_terminal(ctx, &mut controls);
                },
            );
            assert!(result.1.is_empty());
            for action in result.0 {
                typed.push((action, controls.take_modifiers()));
            }
        }
        assert_eq!(
            typed,
            vec![
                (
                    Action::Text("q".into()),
                    terminal::Modifiers {
                        control: true,
                        alt: false
                    }
                ),
                (Action::Text("q".into()), terminal::Modifiers::default())
            ]
        );
    }

    const WIDTH: f32 = 360.0;

    /// Key centres of the letters page at 360x240.
    pub fn center(letter: char) -> Pos2 {
        let (row, first, pitch, letters) = [
            (62.0, 20.7, 35.4, "qwertyuiop"),
            (112.0, 22.67, 39.33, "asdfghjkl"),
            (162.0, 69.2, 36.93, "zxcvbnm"),
        ]
        .into_iter()
        .find(|row| row.3.contains(letter))
        .unwrap();
        egui::pos2(first + pitch * letters.find(letter).unwrap() as f32, row)
    }

    fn press(pos: Pos2, pressed: bool) -> Event {
        Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        }
    }

    /// The pointer events of a finger drawn straight through these keys.
    fn swipe(word: &str) -> Vec<Event> {
        swipe_at(word, center)
    }
    pub fn swipe_at(word: &str, center: impl Fn(char) -> Pos2) -> Vec<Event> {
        let route: Vec<Pos2> = word.chars().map(center).collect();
        let mut events = vec![Event::PointerMoved(route[0]), press(route[0], true)];
        for pair in route.windows(2) {
            events.extend((1..=12).map(|step| {
                Event::PointerMoved(pair[0] + (pair[1] - pair[0]) * (step as f32 / 12.0))
            }));
        }
        events.push(press(route[route.len() - 1], false));
        events.push(Event::PointerGone);
        events
    }

    struct Typist {
        ctx: Context,
        keyboard: KeyboardUi,
        text: String,
    }
    impl Typist {
        fn new() -> Self {
            let ctx = Context::default();
            let mut keyboard = KeyboardUi::default();
            for _ in 0..3 {
                assert!(frame(&ctx, &mut keyboard, vec![]).is_empty());
            }
            Self {
                ctx,
                keyboard,
                text: String::new(),
            }
        }
        /// Deliver events a few at a time, as frames do, and apply the edits.
        fn play(&mut self, events: Vec<Event>) {
            for events in events.chunks(7) {
                let mut events = events.to_vec();
                for action in queued(&self.ctx, &mut self.keyboard, &mut events) {
                    match action {
                        Action::Text(text) => self.text.push_str(&text),
                        Action::Backspace => {
                            self.text.pop();
                        }
                        other => panic!("{other:?}"),
                    }
                }
            }
        }
        fn tap(&mut self, pos: Pos2) {
            let mut events = Vec::new();
            tap(&mut events, pos.x, pos.y);
            self.play(events);
        }
    }

    #[test]
    fn swiped_words_are_spaced_and_mix_with_taps() {
        let mut typist = Typist::new();
        typist.play(swipe("hello"));
        assert_eq!(typist.text, "hello");
        typist.play(swipe("world"));
        assert_eq!(typist.text, "hello world");
        // A tapped letter starts a new word; the next ones join it.
        for letter in "ok".chars() {
            typist.tap(center(letter));
        }
        assert_eq!(typist.text, "hello world ok");
        // A typed space is not doubled by the next swipe.
        typist.tap(egui::pos2(140.0, 217.0));
        typist.play(swipe("phone"));
        assert_eq!(typist.text, "hello world ok phone");
        // Shift capitalizes one word.
        typist.tap(egui::pos2(23.0, 165.0));
        typist.play(swipe("hello"));
        typist.play(swipe("world"));
        assert_eq!(typist.text, "hello world ok phone Hello world");
    }

    #[test]
    fn a_swiped_word_is_set_apart_from_whatever_is_before_it() {
        let mut typist = Typist::new();
        for letter in "ok".chars() {
            typist.tap(center(letter));
        }
        typist.play(swipe("hello"));
        assert_eq!(typist.text, "ok hello");
        // Text that was there before, as the field reports it.
        for (before, expected) in [
            ("", "hello"),
            ("Dear", "Dear hello"),
            ("Dear ", "Dear hello"),
            ("Dear,", "Dear, hello"),
            ("Yes.", "Yes. hello"),
            ("(", "(hello"),
            ("line\n", "line\nhello"),
        ] {
            let mut typist = Typist::new();
            typist.text = before.into();
            typist.keyboard.text_before(before);
            typist.play(swipe("hello"));
            assert_eq!(typist.text, expected);
        }
        // An address has no spaces.
        let mut typist = Typist::new();
        typist.keyboard.set_text(Text::Address);
        for word in ["hello", "world"] {
            typist.play(swipe(word));
        }
        typist.tap(center('a'));
        assert_eq!(typist.text, "helloworlda");
    }

    #[test]
    fn backspace_takes_back_a_whole_swiped_word_once() {
        let mut typist = Typist::new();
        typist.play(swipe("hello"));
        typist.play(swipe("world"));
        let backspace = egui::pos2(333.0, 165.0);
        typist.tap(backspace);
        assert_eq!(typist.text, "hello ");
        assert!(typist.keyboard.state.swipe.offers.is_empty());
        typist.play(swipe("phone"));
        assert_eq!(typist.text, "hello phone");
        typist.tap(backspace);
        typist.tap(backspace);
        typist.tap(backspace);
        assert_eq!(typist.text, "hell");
    }

    #[test]
    fn a_suggestion_replaces_only_the_swiped_word() {
        let mut typist = Typist::new();
        typist.play(swipe("hello"));
        typist.play(swipe("pot"));
        let offers = typist.keyboard.state.swipe.offers.clone();
        assert!(offers.len() > 1, "{offers:?}");
        assert_eq!(typist.text, format!("hello {}", offers[0]));
        let cell = (WIDTH - 10.0) / offers.len() as f32;
        let offer = |index: usize| egui::pos2(5.0 + cell * (index as f32 + 0.5), 20.0);
        typist.tap(offer(1));
        assert_eq!(typist.text, format!("hello {}", offers[1]));
        typist.tap(offer(0));
        assert_eq!(typist.text, format!("hello {}", offers[0]));
        // After the caller reports another edit nothing is replaced any more.
        typist.keyboard.text_before(&typist.text.clone());
        assert!(!typist.keyboard.state.swipe.offers.is_empty());
        typist.keyboard.text_before("hello");
        typist.tap(offer(1));
        assert_eq!(typist.text, format!("hello {}", offers[0]));
    }

    #[test]
    fn cancelled_and_meaningless_swipes_type_nothing() {
        let mut typist = Typist::new();
        let mut cancelled = swipe("hello");
        cancelled.truncate(cancelled.len() - 2);
        cancelled.push(Event::PointerGone);
        typist.play(cancelled);
        assert_eq!(typist.text, "");
        // Press on a letter and leave the keyboard.
        let start = center('q');
        let away = egui::pos2(-80.0, -200.0);
        typist.play(vec![
            press(start, true),
            Event::PointerMoved(away),
            press(away, false),
            Event::PointerGone,
        ]);
        assert_eq!(typist.text, "");
        typist.tap(center('q'));
        assert_eq!(typist.text, "q");
    }

    #[test]
    fn every_key_takes_a_finger_that_drifts_or_rests_on_it() {
        let text = |text: &str| vec![Action::Text(text.into())];
        let letters = [
            (center('g'), text("g")),
            (center('m'), text("m")),
            (pos2(140.0, 217.0), text(" ")),
            (pos2(333.0, 165.0), vec![Action::Backspace]),
            (pos2(248.0, 217.0), vec![Action::Enter]),
            (pos2(329.0, 217.0), vec![Action::Hide]),
        ];
        let digits = [
            (pos2(60.0, 60.0), text("1")),
            (pos2(140.0, 217.0), text("0")),
            (pos2(310.0, 217.0), vec![Action::Enter]),
        ];
        for (numeric, secure, keys) in [
            (false, false, letters.as_slice()),
            (false, true, letters.as_slice()),
            (true, true, digits.as_slice()),
        ] {
            for (start, expected) in keys {
                let ctx = Context::default();
                let mut keyboard = KeyboardUi::default();
                let mut show = |time: f64, events: Vec<Event>| {
                    let mut actions = Vec::new();
                    let input = RawInput {
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(WIDTH, 240.0))),
                        time: Some(time),
                        events,
                        ..Default::default()
                    };
                    let _ = ctx.run(input, |ctx| actions = keyboard.show(ctx, numeric, secure));
                    actions
                };
                show(0.0, vec![]);
                show(0.1, vec![]);
                let end = *start + vec2(9.0, 13.0);
                let down = vec![Event::PointerMoved(*start), press(*start, true)];
                assert!(show(1.0, down).is_empty());
                assert!(show(2.5, vec![Event::PointerMoved(end)]).is_empty());
                let typed = show(2.6, vec![press(end, false), Event::PointerGone]);
                assert_eq!(&typed, expected, "{numeric} {secure} {start:?}");
                assert!(show(2.7, vec![]).is_empty());
            }
        }
    }

    #[test]
    fn a_swipe_that_returns_to_its_first_key_types_no_letter() {
        let mut typist = Typist::new();
        typist.play(swipe("that"));
        assert_eq!(typist.text, "that");
    }

    #[test]
    fn a_menu_over_the_keys_keeps_its_touches() {
        let ctx = Context::default();
        let mut keyboard = KeyboardUi::default();
        let mut show = |events: Vec<Event>| {
            let mut actions = Vec::new();
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(WIDTH, 240.0))),
                events,
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| {
                actions = keyboard.show(ctx, false, true);
                egui::Area::new("menu".into())
                    .order(egui::Order::Foreground)
                    .fixed_pos(center('g') - vec2(30.0, 30.0))
                    .show(ctx, |ui| ui.allocate_space(vec2(60.0, 60.0)));
            });
            actions
        };
        for _ in 0..3 {
            show(vec![]);
        }
        let mut events = Vec::new();
        tap(&mut events, center('g').x, center('g').y);
        assert!(show(events).is_empty());
        let mut events = Vec::new();
        tap(&mut events, center('q').x, center('q').y);
        assert_eq!(show(events), vec![Action::Text("q".into())]);
    }

    #[test]
    fn private_and_numeric_entry_never_recognize_swipes() {
        for (numeric, secure) in [(false, true), (true, false), (true, true)] {
            let ctx = Context::default();
            let mut keyboard = KeyboardUi::default();
            let mut show = |events: Vec<Event>| {
                let mut actions = Vec::new();
                let input = RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(WIDTH, 240.0))),
                    events,
                    ..Default::default()
                };
                let _ = ctx.run(input, |ctx| actions = keyboard.show(ctx, numeric, secure));
                assert!(keyboard.state.swipe.offers.is_empty());
                actions
            };
            for _ in 0..3 {
                show(vec![]);
            }
            for event in swipe("hello") {
                assert!(show(vec![event]).is_empty(), "{numeric} {secure}");
            }
        }
    }
}
