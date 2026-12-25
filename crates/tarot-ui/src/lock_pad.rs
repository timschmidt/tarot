//! The packet's number pad (screen 12), for a device password of digits. Its length is not
//! known, so there is one dot for each digit typed, no empty ones, and a button to finish.
use crate::{
    access, material,
    theme::{alpha, fitting, grow, roles},
};
use egui::{Align2, FontId, Pos2, Rect, Sense, Stroke, Vec2};
use tarot_core::KeyboardAction as Action;

/// Below this the keys get too small, and the keyboard is used.
pub fn fits(size: Vec2) -> bool {
    size.y >= 480.0 && size.x >= 280.0 && size.y > size.x * 1.1
}

struct Places {
    middle: f32,
    title: f32,
    first: f32,
    column: f32,
    step: f32,
}
impl Places {
    fn new(rect: Rect) -> Self {
        let title = (140.0 - (720.0 - rect.height()).max(0.0) * 0.46).max(44.0);
        let first = title + 85.0;
        Self {
            middle: rect.center().x,
            title: rect.top() + title,
            first: rect.top() + first,
            column: 104.0 * (rect.width() / 360.0).min(1.0),
            step: ((rect.height() - first - 125.0) / 4.0).min(76.0),
        }
    }
    fn key(&self, row: usize, column: usize) -> Rect {
        let center = Pos2::new(
            self.middle + (column as f32 - 1.0) * self.column,
            self.first + (row as f32 + 0.5) * self.step - 8.5,
        );
        Rect::from_center_size(center, Vec2::new(58.0, self.step - 17.0))
    }
    /// The space around a key belongs to it.
    fn touch(&self, key: Rect) -> Rect {
        Rect::from_center_size(key.center(), Vec2::new(self.column - 2.0, self.step - 2.0))
    }
    fn unlock(&self) -> Rect {
        let y = self.first + 4.0 * self.step + 28.0;
        Rect::from_center_size(Pos2::new(self.middle, y), Vec2::new(180.0, 44.0))
    }
    fn switch(&self) -> Rect {
        let below = self.unlock().center() + Vec2::new(0.0, 44.0);
        Rect::from_center_size(below, Vec2::new(200.0, 36.0))
    }
}

pub struct Pad<'a> {
    pub count: usize,
    pub message: &'a str,
    /// The same for a screen reader, without the seconds that count down.
    pub spoken: &'a str,
    pub ready: bool,
}

/// Returns whether the keyboard is wanted instead.
pub fn show(ui: &mut egui::Ui, rect: Rect, pad: &Pad<'_>, actions: &mut Vec<Action>) -> bool {
    let places = Places::new(rect);
    let painter = ui.painter().clone();
    let light = roles().lock_text;
    painter.text(
        Pos2::new(places.middle, places.title - 11.0),
        Align2::CENTER_CENTER,
        "Enter PIN",
        FontId::proportional(28.0),
        light,
    );
    let line = |y: f32, height: f32| {
        Rect::from_center_size(Pos2::new(places.middle, y), Vec2::new(200.0, height))
    };
    let title = line(places.title - 11.0, grow(28.0));
    access::text(ui, "title", title, "Enter PIN");
    let typed = ui.interact(
        line(places.title + 34.0, 12.0),
        ui.id().with("typed"),
        Sense::hover(),
    );
    access::secret(&typed, "PIN", pad.count);
    let message = line(places.title + 60.0, grow(18.0));
    access::news(ui, "message", message, pad.spoken);
    let dots = pad.count.min(12);
    for dot in 0..dots {
        let x = places.middle + (dot as f32 - (dots as f32 - 1.0) * 0.5) * 22.0;
        let dot = roles().lock_text;
        painter.circle_filled(Pos2::new(x, places.title + 34.0), 4.5, dot);
    }
    painter.text(
        Pos2::new(places.middle, places.title + 60.0),
        Align2::CENTER_CENTER,
        pad.message,
        fitting(
            &painter,
            pad.message,
            FontId::proportional(15.0),
            rect.width() - 24.0,
        ),
        light,
    );
    let keys = [
        ["1", "2", "3"],
        ["4", "5", "6"],
        ["7", "8", "9"],
        ["Cancel", "0", "Delete"],
    ];
    for (row, keys) in keys.iter().enumerate() {
        for (column, &label) in keys.iter().enumerate() {
            let key = places.key(row, column);
            let response = ui.interact(places.touch(key), ui.id().with(label), Sense::click());
            response.widget_info(|| {
                egui::WidgetInfo::labeled(egui::WidgetType::Button, pad.ready, label)
            });
            let digit = label.len() == 1;
            let held = response.is_pointer_button_down_on() && pad.ready;
            if digit {
                let [top, bottom] = roles().pad_key;
                let lift = if held { 70 } else { 0 };
                material::surface(
                    &painter,
                    key,
                    10.0,
                    [alpha(top, 82 + lift), alpha(bottom, 153 - lift)],
                    Stroke::new(1.0_f32, roles().pad_key_edge),
                );
            }
            let color = if held && !digit {
                roles().bright
            } else {
                light
            };
            let size = if digit { 29.0 } else { 17.0 };
            painter.text(
                key.center(),
                Align2::CENTER_CENTER,
                label,
                FontId::proportional(size),
                color,
            );
            if response.clicked() {
                actions.push(match label {
                    "Cancel" => Action::Hide,
                    "Delete" => Action::Backspace,
                    digit => Action::Text(digit.into()),
                });
            }
        }
    }
    let unlock = ui.add_enabled_ui(pad.ready && pad.count > 0, |ui| {
        ui.put(places.unlock(), egui::Button::new("Unlock"))
            .clicked()
    });
    if unlock.inner {
        actions.push(Action::Enter);
    }
    text_button(ui, places.switch(), "Use the keyboard")
}

/// A button without a frame.
pub fn text_button(ui: &mut egui::Ui, rect: Rect, label: &str) -> bool {
    let response = ui.interact(rect, ui.id().with(label), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label));
    let color = if response.is_pointer_button_down_on() {
        roles().bright
    } else {
        roles().lock_date
    };
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(16.0),
        color,
    );
    response.clicked()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_keys_fit_and_do_not_meet() {
        for (width, height) in [
            (360.0, 720.0),
            (320.0, 569.0),
            (360.0, 510.0),
            (280.0, 480.0),
        ] {
            assert!(fits(Vec2::new(width, height)));
            let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(width, height));
            let places = Places::new(rect);
            let mut all = vec![places.unlock(), places.switch()];
            for row in 0..4 {
                for column in 0..3 {
                    let key = places.key(row, column);
                    assert!(key.height() >= 38.0, "{width}x{height} {key}");
                    all.push(places.touch(key));
                }
            }
            for (i, a) in all.iter().enumerate() {
                assert!(rect.contains_rect(*a), "{width}x{height} {a}");
                assert!(a.top() > places.title + 60.0 + 9.0, "{width}x{height} {a}");
                for b in &all[..i] {
                    assert!(!a.intersects(*b), "{width}x{height} {a} {b}");
                }
            }
        }
        assert!(!fits(Vec2::new(720.0, 360.0)) && !fits(Vec2::new(320.0, 359.0)));
    }
}
