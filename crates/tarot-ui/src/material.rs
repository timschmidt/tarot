//! Rounded surfaces with a vertical gradient, as the design packet draws them.
use egui::{Color32, Mesh, Painter, Pos2, Rect, Shape, Stroke, StrokeKind};

const fn rgb(value: u32) -> Color32 {
    Color32::from_rgb((value >> 16) as u8, (value >> 8) as u8, value as u8)
}
/// Colors with their place from top (0) to bottom (1).
pub type Stops = [(f32, Color32)];
/// The packet's "dark" surface.
pub const DARK: [(f32, Color32); 3] = [
    (0.0, rgb(0x484C4D)),
    (0.45, rgb(0x303536)),
    (1.0, rgb(0x202527)),
];
/// The packet's light button.
pub const BUTTON: [(f32, Color32); 4] = [
    (0.0, rgb(0xFAFBF8)),
    (0.48, rgb(0xDEE1DA)),
    (0.5, rgb(0xD2D6CE)),
    (1.0, rgb(0xC0C6BC)),
];
pub const BUTTON_PRESSED: [(f32, Color32); 2] = [(0.0, rgb(0xB4BBB0)), (1.0, rgb(0xC6CCC2))];
pub const BUTTON_TEXT: Color32 = rgb(0x45583D);

fn color(stops: &Stops, at: f32) -> Color32 {
    let mut before = stops[0];
    for &after in stops {
        if at <= after.0 {
            let span = after.0 - before.0;
            let share = if span > 0.0 {
                (at - before.0) / span
            } else {
                1.0
            };
            return before.1.lerp_to_gamma(after.1, share);
        }
        before = after;
    }
    before.1
}

/// The edge line also smooths the outline, so it is not optional.
pub fn surface(painter: &Painter, rect: Rect, radius: f32, stops: &Stops, edge: Stroke) {
    let radius = radius.min(rect.height() / 2.0).min(rect.width() / 2.0);
    let mut heights: Vec<f32> = stops.iter().map(|(at, _)| rect.height() * at).collect();
    for step in 0..=8 {
        let angle = step as f32 * std::f32::consts::FRAC_PI_2 / 8.0;
        let corner = radius * (1.0 - angle.cos());
        heights.extend([corner, rect.height() - corner]);
    }
    heights.sort_by(f32::total_cmp);
    let mut mesh = Mesh::default();
    for (row, height) in heights.iter().enumerate() {
        let from_end = height.min(rect.height() - height);
        let inset = if from_end < radius {
            let up = radius - from_end;
            radius - (radius * radius - up * up).max(0.0).sqrt()
        } else {
            0.0
        };
        let y = rect.top() + height;
        let color = color(stops, height / rect.height());
        mesh.colored_vertex(Pos2::new(rect.left() + inset, y), color);
        mesh.colored_vertex(Pos2::new(rect.right() - inset, y), color);
        if row > 0 {
            let at = row as u32 * 2;
            mesh.add_triangle(at - 2, at - 1, at);
            mesh.add_triangle(at - 1, at, at + 1);
        }
    }
    painter.add(Shape::mesh(mesh));
    painter.rect_stroke(rect, radius, edge, StrokeKind::Middle);
}

/// A light button with a bold label, as in the packet's cards.
pub fn button(ui: &mut egui::Ui, rect: Rect, label: &str) -> egui::Response {
    let response = ui.interact(rect, ui.id().with(label), egui::Sense::click());
    let stops: &Stops = if response.is_pointer_button_down_on() {
        &BUTTON_PRESSED
    } else {
        &BUTTON
    };
    let edge = if response.has_focus() {
        Stroke::new(2.0_f32, crate::theme::FOCUS)
    } else {
        Stroke::new(1.0_f32, rgb(0x8A9C83))
    };
    surface(ui.painter(), rect, 8.0, stops, edge);
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        label,
        crate::theme::bold(ui.ctx(), 17.0),
        BUTTON_TEXT,
    );
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label));
    response
}
