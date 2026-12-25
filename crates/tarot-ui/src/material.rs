//! Rounded surfaces with a vertical gradient, as the design packet draws them.
use egui::{Mesh, Painter, Pos2, Rect, Shape, Stroke, StrokeKind};

use crate::theme::{Shade, roles};

/// The edge line also smooths the outline, so it is not optional.
pub fn surface(painter: &Painter, rect: Rect, radius: f32, shade: Shade, edge: Stroke) {
    let radius = radius.min(rect.height() / 2.0).min(rect.width() / 2.0);
    let mut heights = Vec::new();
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
        let color = shade[0].lerp_to_gamma(shade[1], height / rect.height());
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
    let [top, bottom] = roles().plain;
    let shade = if response.is_pointer_button_down_on() {
        [bottom, top]
    } else {
        [top, bottom]
    };
    let edge = if response.has_focus() {
        Stroke::new(2.0_f32, roles().focus)
    } else {
        Stroke::new(1.0_f32, roles().plain_edge)
    };
    surface(ui.painter(), rect, 8.0, shade, edge);
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        label,
        crate::theme::bold(ui.ctx(), 17.0),
        roles().plain_text,
    );
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label));
    response
}
