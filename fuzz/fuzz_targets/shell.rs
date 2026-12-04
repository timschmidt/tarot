//! Windows appear and vanish while fingers, buttons and timers act on them.
#![no_main]
use arbitrary::Arbitrary;
use libfuzzer_sys::fuzz_target;
use std::collections::HashSet;
use tarot_core::{
    Command, Layout, ShellModel, View, WindowId,
    gesture::{GestureRecognizer, Start},
    motion::Presentation,
    scale::Scale,
};

#[derive(Arbitrary, Debug)]
enum Step {
    Add(u8),
    Remove(u8),
    Home,
    Overview,
    Launcher,
    Back,
    Activate(u8),
    Browse(i8),
    Close(u8),
    Stack(u8, u8),
    Unstack(u8),
    CardMenu(bool),
    Notifications(bool),
    SystemMenu(bool),
    Keyboard,
    Down(i8, u16, u16),
    Move(i8, u16, u16),
    Up(i8),
    CancelTouch,
    Wait(u16),
    Resize(bool, bool),
}

fn layout(small: bool, sideways: bool) -> Layout {
    let (panel, scale) = if small { ((480, 854), 180) } else { ((720, 1440), 240) };
    let scale = Scale::from_120ths(scale).unwrap();
    let (width, height) = (scale.cover(panel.0) as f32, scale.cover(panel.1) as f32);
    let (width, height) = if sideways { (height, width) } else { (width, height) };
    Layout { width, height, notification_height: 0.0, keyboard_height: 0.0 }
}

fn check(model: &ShellModel, layout: Layout) {
    let ids: Vec<WindowId> = model.cards.iter().map(|card| card.id).collect();
    let unique: HashSet<WindowId> = ids.iter().copied().collect();
    assert_eq!(ids.len(), unique.len(), "one card per window");
    if let View::App(id) = model.view {
        assert!(unique.contains(&id), "the shown app exists");
    }
    if let Some(id) = model.selected {
        assert!(unique.contains(&id), "the selected card exists");
    }
    let positions = model.card_positions(layout);
    assert!(positions.iter().all(|position| position.is_finite()));
    for id in ids {
        assert!(model.stack_members(id).contains(&id));
    }
}

fuzz_target!(|steps: Vec<Step>| {
    let mut model = ShellModel::default();
    let mut gestures = GestureRecognizer::default();
    let mut layout = layout(true, false);
    let mut time = 0;
    for step in steps.into_iter().take(400) {
        let window = |number: u8| WindowId(u64::from(number % 12) + 1);
        let command = match step {
            Step::Add(number) => {
                model.add_window(window(number), format!("Window {number}"), format!("app.{}", number % 3));
                None
            }
            Step::Remove(number) => {
                model.remove_window(window(number));
                None
            }
            Step::Home => Some(Command::Home),
            Step::Overview => Some(Command::Overview),
            Step::Launcher => Some(Command::Launcher),
            Step::Back => Some(Command::Back),
            Step::Activate(number) => Some(Command::Activate(window(number))),
            Step::Browse(by) => Some(Command::BrowseCards(by.into())),
            Step::Close(number) => Some(Command::Close(window(number))),
            Step::Stack(card, with) => Some(Command::Stack { card: window(card), with: window(with) }),
            Step::Unstack(number) => Some(Command::Unstack(window(number))),
            Step::CardMenu(open) => Some(Command::CardMenuOpen(open)),
            Step::Notifications(open) => Some(Command::NotificationsOpen(open)),
            Step::SystemMenu(open) => Some(Command::SystemMenuOpen(open)),
            Step::Keyboard => Some(Command::ToggleKeyboard),
            Step::Down(id, x, y) => {
                let position = (f32::from(x) / 64.0 - 100.0, f32::from(y) / 64.0 - 100.0);
                let presentation = Presentation::settled(&model, layout);
                gestures.begin(Start { id: id.into(), position, time_ms: time }, layout, &model, &presentation);
                None
            }
            Step::Move(id, x, y) => {
                gestures.update(id.into(), f32::from(x) / 64.0 - 100.0, f32::from(y) / 64.0 - 100.0, time);
                None
            }
            Step::Up(id) => gestures.finish(id.into(), time, &model).command,
            Step::CancelTouch => {
                gestures.cancel();
                Some(Command::CancelGesture)
            }
            Step::Wait(milliseconds) => {
                time += u64::from(milliseconds);
                None
            }
            Step::Resize(small, sideways) => {
                layout = self::layout(small, sideways);
                gestures.cancel();
                None
            }
        };
        if let Some(command) = command {
            model.apply(command);
        }
        let _ = gestures.preview();
        check(&model, layout);
    }
});
