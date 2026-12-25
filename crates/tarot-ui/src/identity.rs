//! Tarot's mark and name, shown while the lock screen starts (packet screen 20). The
//! compositor draws it itself. It gets no shell model and nothing of a client.
use egui::{Align2, Color32, Painter, Pos2, Shape, Stroke, Vec2, epaint::QuadraticBezierShape};

const GOLD: Color32 = Color32::from_rgb(0xCD, 0xB9, 0x8B);
const NAME: Color32 = Color32::from_rgb(0xF0, 0xE9, 0xD4);
const CARD: Color32 = Color32::from_rgb(0x0B, 0x23, 0x2A);

/// The wallpaper, darkened by the given amount as the packet does for each screen.
pub fn backdrop(ctx: &egui::Context, painter: &Painter, size: Vec2, shade: Color32) {
    painter.add(crate::theme::backdrop(ctx, size));
    painter.rect_filled(egui::Rect::from_min_size(Pos2::ZERO, size), 0.0, shade);
}

/// `brand/tarot-mark.svg`, on its grid of 64 units.
pub fn mark(painter: &Painter, origin: Pos2, scale: f32) {
    let stroke = Stroke::new(1.6 * scale, GOLD);
    let at = |x: f32, y: f32| origin + Vec2::new(x, y) * scale;
    for (left, top, degrees) in [(12.0, 7.0, -17.0_f32), (21.0, 6.0, 12.0), (18.0, 5.0, 0.0)] {
        // The two cards behind turn about a point near the bottom of each.
        let pivot = Vec2::new(left + 14.0, 49.0);
        let turn = egui::emath::Rot2::from_angle(degrees.to_radians());
        let mut outline = Vec::new();
        for (x, y, from) in [
            (left + 25.0, top + 41.0, 0.0),
            (left + 4.0, top + 41.0, 90.0),
            (left + 4.0, top + 4.0, 180.0),
            (left + 25.0, top + 4.0, 270.0_f32),
        ] {
            for step in 0..=6 {
                let angle = (from + step as f32 * 15.0).to_radians();
                let point = Vec2::new(x, y) + Vec2::angled(angle) * 4.0;
                let point = pivot + turn * (point - pivot);
                outline.push(at(point.x, point.y));
            }
        }
        let fill = if degrees == 0.0 {
            CARD
        } else {
            Color32::TRANSPARENT
        };
        painter.add(Shape::convex_polygon(outline, fill, stroke));
    }
    let star = [
        (32.5, 16.0),
        (36.0, 24.0),
        (44.0, 27.5),
        (36.0, 31.0),
        (32.5, 39.0),
        (29.0, 31.0),
        (21.0, 27.5),
        (29.0, 24.0),
    ];
    let star = star.iter().map(|&(x, y)| at(x, y)).collect();
    painter.add(Shape::closed_line(star, stroke));
    painter.line_segment([at(23.0, 11.0), at(27.0, 11.0)], stroke);
    painter.line_segment([at(38.0, 44.0), at(42.0, 44.0)], stroke);
}

/// `message` says why it takes long; without one there is only the name.
pub fn show(ctx: &egui::Context, size: Vec2, message: Option<&str>) {
    crate::theme::install(ctx);
    let painter = ctx.layer_painter(egui::LayerId::background());
    let shade = Color32::from_rgba_unmultiplied(0x06, 0x12, 0x1A, 128);
    backdrop(ctx, &painter, size, shade);
    let middle = Pos2::new(size.x * 0.5, size.y * 0.45);
    mark(&painter, middle + Vec2::new(-36.0, -94.0), 1.125);
    let mut job = egui::text::LayoutJob::default();
    job.append(
        "TAROT",
        0.0,
        egui::TextFormat {
            font_id: egui::FontId::new(43.0, egui::FontFamily::Name("tarot-brand".into())),
            color: NAME,
            extra_letter_spacing: 6.0,
            ..Default::default()
        },
    );
    let name = painter.layout_job(job);
    let left = middle.x - name.size().x * 0.5;
    painter.galley(Pos2::new(left, middle.y + 28.0), name, NAME);
    if let Some(message) = message {
        painter.text(
            middle + Vec2::new(0.0, 118.0),
            Align2::CENTER_CENTER,
            message,
            egui::FontId::proportional(16.0),
            crate::theme::SECONDARY,
        );
    }
}

/// The open padlock of the packet's lock screen, on its grid of 24 units.
pub fn padlock(painter: &Painter, center: Pos2, scale: f32, color: Color32) {
    let at = |x: f32, y: f32| center + Vec2::new(x - 12.0, y - 13.0) * scale;
    let stroke = Stroke::new(1.8 * scale, color);
    painter.rect_stroke(
        egui::Rect::from_min_max(at(5.0, 10.0), at(19.0, 22.0)),
        2.0 * scale,
        stroke,
        egui::StrokeKind::Middle,
    );
    painter.line_segment([at(8.0, 10.0), at(8.0, 6.0)], stroke);
    painter.add(QuadraticBezierShape::from_points_stroke(
        [at(8.0, 6.0), at(8.0, -2.0), at(16.0, 6.0)],
        false,
        Color32::TRANSPARENT,
        stroke,
    ));
    painter.line_segment([at(16.0, 6.0), at(16.0, 10.0)], stroke);
    painter.line_segment([at(12.0, 15.0), at(12.0, 18.0)], stroke);
}
