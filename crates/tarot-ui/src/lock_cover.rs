//! The cover of the locked phone, after the packet's screen 11: the clock, how many
//! notifications wait, and the puck that is dragged up. It knows a number, never a text.
use crate::{identity, material};
use egui::{Align2, Color32, FontId, Painter, Pos2, Rect, Stroke, Vec2};

pub struct Cover<'a> {
    pub clock: &'a str,
    pub date: &'a str,
    pub notifications: u32,
    /// How far the puck is dragged up, and the travel that opens it.
    pub up: f32,
    pub travel: f32,
}

#[derive(Debug, PartialEq)]
struct Places {
    /// Baselines, and the size of the clock.
    clock: Pos2,
    clock_size: f32,
    date: Pos2,
    row: Rect,
    puck: Pos2,
    ring: bool,
}

const RADIUS: f32 = 32.0;
const RING: f32 = 61.0;

fn places(rect: Rect) -> Places {
    let (width, height) = (rect.width(), rect.height());
    let at = |x: f32, y: f32| rect.min + Vec2::new(x, y);
    let row = |center: f32, width: f32, top: f32| {
        Rect::from_min_size(
            at(center - width * 0.5, top),
            Vec2::new(width, if height >= 540.0 { 56.0 } else { 46.0 }),
        )
    };
    if width > height * 1.2 {
        // Wide: the clock on the left, the puck on the right.
        let left = width * 0.3;
        let clock = height * 0.5 - 22.0;
        return Places {
            clock: at(left, clock),
            clock_size: 52.0,
            date: at(left, clock + 28.0),
            row: row(left, (width * 0.5).min(328.0), clock + 48.0),
            puck: at(width * 0.77, height * 0.5 - 8.0),
            ring: height >= 300.0,
        };
    }
    let middle = width * 0.5;
    if height >= 540.0 {
        return Places {
            clock: at(middle, 191.0),
            clock_size: 70.0,
            date: at(middle, 225.0),
            row: row(middle, width - 32.0, 280.0),
            puck: at(middle, height - 126.0),
            ring: true,
        };
    }
    Places {
        clock: at(middle, height * 0.25),
        clock_size: 54.0,
        date: at(middle, height * 0.25 + 28.0),
        row: row(middle, width - 32.0, height * 0.25 + 44.0),
        puck: at(middle, height - 88.0),
        ring: false,
    }
}

/// Where a tap or a drag takes hold of the puck.
pub fn puck(rect: Rect) -> Rect {
    Rect::from_center_size(places(rect).puck, Vec2::splat(78.0))
}

/// Text centered on a point of its baseline, as SVG places it.
fn text(painter: &Painter, at: Pos2, text: &str, font: FontId, color: Color32) {
    let middle = at - Vec2::new(0.0, font.size * 0.387);
    painter.text(middle, Align2::CENTER_CENTER, text, font, color);
}

pub fn paint(ctx: &egui::Context, painter: &Painter, rect: Rect, cover: &Cover<'_>) {
    let places = places(rect);
    let clock = FontId::proportional(places.clock_size);
    let shadow = Color32::from_black_alpha(110);
    text(
        painter,
        places.clock + Vec2::new(0.0, 1.5),
        cover.clock,
        clock.clone(),
        shadow,
    );
    let ivory = Color32::from_rgb(0xF5, 0xF4, 0xE8);
    text(painter, places.clock, cover.clock, clock, ivory);
    let date = FontId::proportional(18.0);
    let sage = Color32::from_rgb(0xD4, 0xDE, 0xD0);
    text(painter, places.date, cover.date, date, sage);
    if cover.notifications > 0 {
        let row = places.row;
        painter.rect(
            row,
            12.0,
            Color32::from_rgba_unmultiplied(0x12, 0x26, 0x29, 189),
            Stroke::new(0.6_f32, Color32::from_rgb(0x53, 0x6C, 0x66)),
            egui::StrokeKind::Middle,
        );
        crate::menu::glyph::paint(
            painter,
            row.left_center() + Vec2::new(32.0, 0.0),
            crate::menu::glyph::Glyph::Notifications,
            ivory,
        );
        painter.text(
            row.left_center() + Vec2::new(60.0, 0.0),
            Align2::LEFT_CENTER,
            waiting(cover.notifications),
            crate::theme::bold(ctx, 16.0),
            Color32::from_rgb(0xEC, 0xF1, 0xE5),
        );
    }
    let open = cover.up >= cover.travel;
    if places.ring {
        let edge = if open { 150 } else { 41 };
        painter.circle(
            places.puck - Vec2::new(0.0, 16.0),
            RING,
            Color32::from_rgba_unmultiplied(0x10, 0x1E, 0x23, 87),
            Stroke::new(
                1.0_f32,
                Color32::from_rgba_unmultiplied(0xCF, 0xD8, 0xC5, edge),
            ),
        );
    }
    let puck = places.puck - Vec2::new(0.0, cover.up.clamp(0.0, cover.travel));
    let edge = if open {
        Stroke::new(2.0_f32, ivory)
    } else {
        Stroke::new(1.2_f32, Color32::from_rgb(0xC3, 0xCF, 0xC2))
    };
    material::surface(
        painter,
        Rect::from_center_size(puck, Vec2::splat(RADIUS * 2.0)),
        RADIUS,
        &material::DARK,
        edge,
    );
    let mark = Color32::from_rgb(0xE4, 0xEA, 0xDB);
    identity::padlock(painter, puck, 13.0 / 12.0, mark);
    text(
        painter,
        places.puck + Vec2::new(0.0, 57.0),
        "Drag up to unlock",
        FontId::proportional(16.0),
        Color32::from_rgb(0xC5, 0xD2, 0xC1),
    );
}

fn waiting(count: u32) -> String {
    match count {
        1 => "1 notification".into(),
        2..=99 => format!("{count} notifications"),
        _ => "More than 99 notifications".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn nothing_overlaps_at_any_size_with_or_without_a_call() {
        for (width, height) in [
            (360.0, 720.0),
            (320.0, 569.0),
            (320.0, 359.0),
            (360.0, 510.0),
            (720.0, 360.0),
            (569.0, 320.0),
            (720.0, 180.0),
            (569.0, 160.0),
        ] {
            let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(width, height));
            let places = places(rect);
            let name = format!("{width}x{height} {places:?}");
            let clock = Rect::from_min_max(
                places.clock - Vec2::new(places.clock_size * 1.4, places.clock_size * 0.75),
                places.date + Vec2::new(places.clock_size * 1.4, 6.0),
            );
            let travel = if places.ring { RING - 16.0 } else { 0.0 };
            let puck = Rect::from_min_max(
                places.puck - Vec2::new(RING, RADIUS + travel),
                places.puck + Vec2::new(RING, 63.0),
            );
            assert!(rect.contains_rect(clock), "{name}");
            assert!(rect.contains_rect(puck), "{name}");
            assert!(rect.contains_rect(places.row), "{name}");
            assert!(!clock.intersects(places.row), "{name}");
            assert!(!puck.intersects(places.row), "{name}");
            assert!(!puck.intersects(clock), "{name}");
        }
    }
    #[test]
    fn the_row_says_only_how_many() {
        assert_eq!(waiting(1), "1 notification");
        assert_eq!(waiting(12), "12 notifications");
        assert_eq!(waiting(1000), "More than 99 notifications");
    }
}
