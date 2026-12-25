//! The Buttons & lights page: what the programmable key does, when the lights show,
//! and the flashlight.
use crate::controls::Switch as _;
use crate::menu::glyph::{Glyph, button};
use egui::Vec2;
use tarot_core::{
    Command, ShellModel,
    buttons_lights::{Change, Gesture, KeyAction, LampMode},
};

/// A choice from a short list, stepped with arrows: easier with a thumb than a list.
fn chooser<T: Copy + PartialEq>(
    ui: &mut egui::Ui,
    name: &str,
    all: &[T],
    current: T,
    label: fn(T) -> &'static str,
) -> Option<T> {
    let at = all.iter().position(|value| *value == current).unwrap_or(0);
    let mut chosen = None;
    let spacing = ui.spacing().item_spacing.x;
    let (arrow, value) = (40.0, 92.0);
    let name_width = (ui.available_width() - 2.0 * arrow - value - 3.0 * spacing).max(40.0);
    ui.horizontal(|ui| {
        ui.allocate_ui_with_layout(
            Vec2::new(name_width, 44.0),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.set_min_width(name_width);
                ui.add(egui::Label::new(egui::RichText::new(name).size(16.0)).wrap())
            },
        );
        let before = button(
            ui,
            Glyph::Back,
            &format!("{name}: before"),
            None,
            Vec2::splat(arrow),
        );
        crate::access::detail(&before, label(current));
        if before.clicked() {
            chosen = Some(all[(at + all.len() - 1) % all.len()]);
        }
        ui.add_sized(
            [value, 44.0],
            egui::Label::new(egui::RichText::new(label(current)).size(15.0).strong()).wrap(),
        );
        let next = button(
            ui,
            Glyph::Chevron,
            &format!("{name}: next"),
            None,
            Vec2::splat(arrow),
        );
        crate::access::detail(&next, label(current));
        if next.clicked() {
            chosen = Some(all[(at + 1) % all.len()]);
        }
    });
    chosen
}

pub fn show(ui: &mut egui::Ui, model: &ShellModel, commands: &mut Vec<Command>) {
    let snapshot = &model.buttons_lights;
    let has = &snapshot.capabilities;
    let settings = &snapshot.settings;
    egui::ScrollArea::vertical()
        .id_salt("buttons_lights")
        .max_height(ui.available_height().max(1.0))
        .show(ui, |ui| {
            ui.spacing_mut().interact_size.y = 44.0;
            if has.flashlight {
                let mut on = snapshot.flashlight_on;
                if ui.switch(&mut on, "Flashlight").changed() {
                    commands.push(Command::ButtonsLights(Change::Flashlight(on)));
                }
                ui.separator();
            }
            if has.programmable_key {
                ui.label(
                    egui::RichText::new("Programmable key")
                        .size(15.0)
                        .color(crate::theme::roles().secondary),
                );
                for gesture in Gesture::ALL {
                    let current = settings.key.action(gesture);
                    if let Some(action) = chooser(
                        ui,
                        gesture.label(),
                        &KeyAction::ALL,
                        current,
                        KeyAction::label,
                    ) {
                        commands.push(Command::ButtonsLights(Change::Key(gesture, action)));
                    }
                }
                ui.label(
                    egui::RichText::new(
                        "While locked the key can only work the flashlight, the music and silence.",
                    )
                    .size(13.0)
                    .color(crate::theme::roles().secondary),
                );
                ui.separator();
            }
            if has.notification_light {
                let mut waiting = settings.notification_light;
                if ui.switch(&mut waiting, "Light for notifications").changed() {
                    commands.push(Command::ButtonsLights(Change::NotificationLight(waiting)));
                }
                let mut charging = settings.charging_light;
                if ui.switch(&mut charging, "Light while charging").changed() {
                    commands.push(Command::ButtonsLights(Change::ChargingLight(charging)));
                }
            }
            for (name, shown) in &has.lamps {
                let current = settings.lamps.get(name).copied().unwrap_or_default();
                if let Some(mode) = chooser(ui, shown, &LampMode::ALL, current, LampMode::label) {
                    commands.push(Command::ButtonsLights(Change::Lamp(name.clone(), mode)));
                }
            }
            for part in &has.missing {
                ui.label(
                    egui::RichText::new(format!("{part}: not found on this phone"))
                        .size(15.0)
                        .color(crate::theme::roles().secondary),
                );
            }
        });
}
