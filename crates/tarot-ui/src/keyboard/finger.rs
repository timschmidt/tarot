//! The finger on the keys. A key counts as struck when the finger lifts near the
//! key it landed on. egui's own click is not enough: it ends when the finger
//! drifts by 6 units, which is 0.7 mm on a dense panel, or rests for 0.8 s.
use egui::{Event, PointerButton, Pos2, Rect, Ui};

/// How far outside its key a finger may lift. Beyond this it has left the key.
pub const SLIP: f32 = 6.0;

#[derive(Clone, Copy, Debug, Default)]
pub struct Finger {
    landed: Option<Pos2>,
    /// Where the contact that ended in this frame landed and lifted.
    ended: Option<(Pos2, Pos2)>,
}

impl Finger {
    /// Take in this frame's pointer events, before any key is drawn.
    pub fn follow(&mut self, ui: &Ui) {
        self.ended = None;
        if !ui.is_enabled() {
            self.landed = None;
            return;
        }
        for event in ui.input(|input| input.events.clone()) {
            match event {
                Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed: true,
                    ..
                } => self.landed = on_top(ui, pos).then_some(pos),
                Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed: false,
                    ..
                } => {
                    if let Some(landed) = self.landed.take() {
                        self.ended = Some((landed, pos));
                    }
                }
                // A cancelled touch ends without a release.
                Event::PointerGone => self.landed = None,
                _ => {}
            }
        }
    }

    /// A touch struck this key, or an assistive program pressed it.
    pub fn pressed(&self, key: &egui::Response) -> bool {
        self.struck(key.rect) || crate::access::pressed(key)
    }

    pub fn struck(&self, key: Rect) -> bool {
        self.ended.is_some_and(|(landed, lifted)| {
            key.contains(landed) && key.expand(SLIP).contains(lifted)
        })
    }
}

/// Nothing covers the keys here, such as a menu.
fn on_top(ui: &Ui, pos: Pos2) -> bool {
    ui.ctx()
        .layer_id_at(pos)
        .is_none_or(|top| top == ui.layer_id())
}
