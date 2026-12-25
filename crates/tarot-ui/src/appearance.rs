//! The settings page for the theme and the size of text.
use crate::theme::{self, Roles};
use egui::{Align2, CornerRadius, FontId, Rect, Sense, Stroke, StrokeKind, Ui, Vec2, vec2};
use tarot_core::{
    Command, ShellModel,
    appearance::{Change, TextSize, Theme},
};

pub fn show(ui: &mut Ui, model: &ShellModel, commands: &mut Vec<Command>) {
    egui::ScrollArea::vertical()
        .id_salt("appearance")
        .max_height(ui.available_height().max(1.0))
        .show(ui, |ui| {
            ui.label("Theme");
            let gap = ui.spacing().item_spacing.x;
            let size = vec2((ui.available_width() - gap) / 2.0, 72.0 + theme::grow(26.0));
            for pair in Theme::ALL.chunks(2) {
                ui.horizontal(|ui| {
                    for choice in pair {
                        let chosen = model.appearance.theme == *choice;
                        if tile(ui, size, *choice, chosen).clicked() && !chosen {
                            commands.push(Command::Appearance(Change::Theme(*choice)));
                        }
                    }
                });
            }
            ui.separator();
            ui.label("Text size");
            let count = TextSize::ALL.len() as f32;
            let size = vec2(
                (ui.available_width() - gap * (count - 1.0)) / count,
                44.0 + theme::grow(20.0),
            );
            ui.horizontal(|ui| {
                for choice in TextSize::ALL {
                    let chosen = model.appearance.text == choice;
                    if sample(ui, size, choice, chosen).clicked() && !chosen {
                        commands.push(Command::Appearance(Change::Text(choice)));
                    }
                }
            });
            ui.label(
                egui::RichText::new("Used by Tarot and its apps.")
                    .size(14.0)
                    .color(theme::roles().menu_secondary),
            );
            if model.display.settings_available {
                if model.display.settings_error.is_some() {
                    ui.colored_label(
                        theme::roles().error,
                        "Settings could not be saved. Changes apply until logout.",
                    );
                } else if !model.display.settings_saved {
                    ui.label("Saving settings…");
                }
            }
        });
}

/// A choice's frame, and its name for assistive programs.
fn choice(ui: &mut Ui, size: Vec2, name: &str, chosen: bool) -> (Rect, egui::Response) {
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let enabled = ui.is_enabled();
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::RadioButton, enabled, chosen, name)
    });
    let roles = theme::roles();
    let edge = if chosen {
        Stroke::new(2.5_f32, roles.focus)
    } else if response.has_focus() {
        Stroke::new(1.5_f32, roles.text)
    } else {
        Stroke::new(1.0_f32, roles.control_edge)
    };
    let fill = if response.is_pointer_button_down_on() {
        roles.control_pressed
    } else {
        roles.control
    };
    ui.painter()
        .rect(rect, CornerRadius::same(10), fill, edge, StrokeKind::Inside);
    (rect, response)
}

fn tile(ui: &mut Ui, size: Vec2, theme: Theme, chosen: bool) -> egui::Response {
    let (rect, response) = choice(ui, size, theme.label(), chosen);
    let label = theme::grow(26.0);
    let picture = Rect::from_min_max(
        rect.min + Vec2::splat(6.0),
        rect.max - vec2(6.0, label + 2.0),
    );
    preview(ui.painter(), picture, theme::of(theme));
    ui.painter().text(
        egui::pos2(rect.center().x, rect.bottom() - label / 2.0 - 2.0),
        Align2::CENTER_CENTER,
        theme.label(),
        FontId::proportional(16.0),
        theme::roles().text,
    );
    response
}

/// The theme in small: its wallpaper, a page with a header, and a key colour.
fn preview(painter: &egui::Painter, area: Rect, roles: &Roles) {
    let [top, middle, bottom] = roles.wallpaper;
    let mut mesh = egui::Mesh::default();
    for (y, color) in [
        (area.top(), top),
        (area.center().y, middle),
        (area.bottom(), bottom),
    ] {
        mesh.colored_vertex(egui::pos2(area.left(), y), color);
        mesh.colored_vertex(egui::pos2(area.right(), y), color);
    }
    for row in [0, 2] {
        mesh.add_triangle(row, row + 1, row + 2);
        mesh.add_triangle(row + 1, row + 3, row + 2);
    }
    painter.add(mesh);
    let bar = |top: f32, height: f32| {
        Rect::from_x_y_ranges(area.x_range(), area.top() + top..=area.top() + top + height)
    };
    painter.rect_filled(bar(0.0, 7.0), 0.0, roles.status);
    let page = Rect::from_center_size(
        egui::pos2(
            area.center().x,
            area.top() + 7.0 + (area.height() - 7.0) / 2.0,
        ),
        vec2(area.width() * 0.5, area.height() - 21.0),
    );
    painter.rect_filled(page, 3.0, roles.page);
    let line = |y: f32, width: f32, color| {
        painter.rect_filled(
            Rect::from_min_size(page.min + vec2(5.0, y), vec2(page.width() * width, 3.0)),
            1.0,
            color,
        );
    };
    painter.rect_filled(
        Rect::from_min_size(page.min, vec2(page.width(), 8.0)),
        CornerRadius {
            nw: 3,
            ne: 3,
            sw: 0,
            se: 0,
        },
        roles.header[1],
    );
    line(13.0, 0.7, roles.page_text);
    line(20.0, 0.5, roles.page_muted);
    line(27.0, 0.3, roles.accent);
}

fn sample(ui: &mut Ui, size: Vec2, text: TextSize, chosen: bool) -> egui::Response {
    let (rect, response) = choice(ui, size, text.label(), chosen);
    let color = theme::roles().text;
    // Each sample shows its own size, whatever is chosen now.
    let own = 22.0 * text.factor() / theme::current().text.factor();
    ui.painter().text(
        egui::pos2(rect.center().x, rect.top() + 24.0),
        Align2::CENTER_CENTER,
        "Aa",
        FontId::proportional(own),
        color,
    );
    ui.painter().text(
        egui::pos2(rect.center().x, rect.bottom() - theme::grow(12.0) - 3.0),
        Align2::CENTER_CENTER,
        text.label(),
        FontId::proportional(14.0),
        color,
    );
    response
}
