//! Any number of fingers on every keyboard layout. No contact may type more than
//! one thing, and private entry must never turn a path into words.
#![no_main]
use arbitrary::Arbitrary;
use egui::{Event, PointerButton, Pos2, RawInput, Rect, pos2, vec2};
use libfuzzer_sys::fuzz_target;
use tarot_ui::{
    contacts::{Contacts, Second},
    keyboard::{Action, KeyboardUi, Text, take_pointer_frame, terminal::Controls},
};

#[derive(Arbitrary, Clone, Copy, Debug, PartialEq)]
enum Layout {
    Words,
    Private,
    Numeric,
    Terminal,
}

#[derive(Arbitrary, Debug)]
enum Step {
    Down(u8, u16, u16),
    Move(u8, u16, u16),
    Up(u8),
    Suspend,
    Cancel,
    Before(String),
    Draw,
}

#[derive(Arbitrary, Debug)]
struct Input {
    layout: Layout,
    tall: bool,
    cancels: bool,
    steps: Vec<Step>,
}

fuzz_target!(|input: Input| {
    let layout = input.layout;
    let size = match (layout, input.tall) {
        (_, false) => vec2(570.0, 160.0),
        (Layout::Terminal, true) => vec2(320.0, 288.0),
        (_, true) => vec2(320.0, 240.0),
    };
    let at = |x: u16, y: u16| -> Pos2 {
        // A little beyond every edge as well.
        let along = |part: u16, length: f32| f32::from(part) / 65535.0 * (length + 40.0) - 20.0;
        pos2(along(x, size.x), along(y, size.y))
    };
    let second = if input.cancels {
        Second::Cancels
    } else {
        Second::Finishes
    };
    let ctx = egui::Context::default();
    let (mut keyboard, mut controls) = (KeyboardUi::default(), Controls::default());
    if layout == Layout::Terminal {
        keyboard.set_text(Text::Command);
    }
    let (mut contacts, mut events) = (Contacts::default(), Vec::new());
    let mut draw = |events: Vec<Event>, keyboard: &mut KeyboardUi| {
        let lifted = events.iter().any(|event| {
            matches!(
                event,
                Event::PointerButton {
                    button: PointerButton::Primary,
                    pressed: false,
                    ..
                }
            )
        });
        let (mut actions, mut keys) = (Vec::new(), Vec::new());
        let raw = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
            time: Some(ctx.cumulative_frame_nr() as f64 / 60.0),
            events,
            ..Default::default()
        };
        let _ = ctx.run(raw, |ctx| match layout {
            Layout::Terminal => (actions, keys) = keyboard.show_terminal(ctx, &mut controls),
            _ => actions = keyboard.show(ctx, layout == Layout::Numeric, layout == Layout::Private),
        });
        let texts = actions
            .iter()
            .filter(|action| matches!(action, Action::Text(_)))
            .count();
        assert!(lifted || actions.is_empty() && keys.is_empty());
        assert!(texts + keys.len() <= 1);
        if matches!(layout, Layout::Private | Layout::Numeric) {
            assert!(actions.len() <= 1);
            for action in &actions {
                assert!(!matches!(action, Action::Text(text) if text.chars().count() != 1));
            }
        }
    };
    for step in input.steps.into_iter().take(200) {
        match step {
            Step::Down(id, x, y) => contacts.down((id % 4).into(), at(x, y), second, &mut events),
            Step::Move(id, x, y) => contacts.motion((id % 4).into(), at(x, y), &mut events),
            Step::Up(id) => contacts.up((id % 4).into(), &mut events),
            Step::Suspend => contacts.suspend(&mut events),
            Step::Cancel => contacts.cancel(&mut events),
            Step::Before(text) => keyboard.text_before(&text),
            Step::Draw => draw(take_pointer_frame(&mut events), &mut keyboard),
        }
    }
    while !events.is_empty() {
        draw(take_pointer_frame(&mut events), &mut keyboard);
    }
});
