//! What the music player and the podcast player show about the player.
use super::{Player, Repeat, Snapshot};
use crate::kit::{self, Glyph, Pictures, Tone};
use eframe::egui::{self, FontId, Rect, Sense, Vec2, pos2, vec2};
use std::{path::PathBuf, time::Duration};
use tarot_ui::access;

/// A cover from its file.
pub fn cover<'a>(
    pictures: &'a mut Pictures,
    ctx: &egui::Context,
    path: Option<&PathBuf>,
) -> Option<&'a egui::TextureHandle> {
    let path = path?.clone();
    pictures.get(ctx, &path.to_string_lossy().into_owned(), move || {
        std::fs::read(path).ok()
    })
}

/// The bar above the footer while something is loaded. True when it was opened.
pub fn bar(ctx: &egui::Context, player: &Player, now: &Snapshot, pictures: &mut Pictures) -> bool {
    let Some(track) = now.track().filter(|_| !kit::cramped(ctx)) else {
        return false;
    };
    let mut opened = false;
    egui::TopBottomPanel::bottom("player-bar")
        .exact_height(54.0)
        .frame(egui::Frame::NONE.fill(kit::roles().dark_page))
        .show_separator_line(false)
        .show(ctx, |ui| {
            let rect = ui.max_rect();
            let mut body = rect;
            body.max.x -= 56.0;
            let response = ui.interact(body, ui.id().with("open"), Sense::click());
            kit::named(&response, "Now playing");
            access::detail(&response, &format!("{}, {}", track.title, track.artist));
            opened = response.clicked();
            let picture = Rect::from_min_size(rect.min + vec2(8.0, 7.0), Vec2::splat(40.0));
            let art = cover(pictures, ctx, track.picture.as_ref());
            kit::picture_or_glyph(ui.painter(), picture, 5, art, Glyph::Note);
            let left = picture.right() + 10.0;
            let width = body.right() - left;
            let title = kit::line(
                ui,
                &track.title,
                FontId::proportional(16.0),
                kit::roles().text,
                width,
            );
            ui.painter()
                .galley(pos2(left, rect.top() + 8.0), title, kit::roles().text);
            let muted = kit::roles().secondary;
            let under = now.error.as_deref().unwrap_or(&track.artist);
            let under = kit::line(ui, under, FontId::proportional(13.0), muted, width);
            ui.painter()
                .galley(pos2(left, rect.top() + 29.0), under, muted);
            let area = Rect::from_min_max(pos2(body.right(), rect.top()), rect.max);
            let response = ui.interact(area, ui.id().with("toggle"), Sense::click());
            let (glyph, name) = toggle(now);
            kit::named(&response, name);
            glyph.paint(ui.painter(), area.center(), 30.0, kit::roles().text);
            if response.clicked() {
                player.toggle();
            }
        });
    follow(ctx, now);
    opened
}

fn toggle(now: &Snapshot) -> (Glyph, &'static str) {
    if now.playing {
        (Glyph::Pause, "Pause")
    } else {
        (Glyph::Play, "Play")
    }
}

/// Keep the shown time going. The player's own threads do not draw.
fn follow(ctx: &egui::Context, now: &Snapshot) {
    if now.playing {
        ctx.request_repaint_after(Duration::from_millis(500));
    }
}

/// The buttons that differ between music and speech.
#[derive(Clone, Copy, Eq, PartialEq)]
pub enum Kind {
    Music,
    Speech,
}

/// A whole page for the current track. `extra` adds to its end.
pub fn page(
    ctx: &egui::Context,
    player: &Player,
    now: &Snapshot,
    pictures: &mut Pictures,
    kind: Kind,
    extra: impl FnOnce(&mut egui::Ui),
) {
    let Some(track) = now.track().cloned() else {
        return;
    };
    follow(ctx, now);
    egui::CentralPanel::default()
        .frame(
            egui::Frame::NONE
                .fill(kit::roles().dark_page)
                .inner_margin(egui::Margin::symmetric(14, 10)),
        )
        .show(ctx, |ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            let room = ui.available_size();
            // Everything below the picture keeps its size.
            let side = (room.y - 224.0).min(room.x - 24.0).max(0.0);
            ui.vertical_centered(|ui| {
                if side > 60.0 {
                    let (area, _) = ui.allocate_exact_size(Vec2::splat(side), Sense::hover());
                    let art = cover(pictures, ctx, track.picture.as_ref());
                    kit::picture_or_glyph(ui.painter(), area, 10, art, Glyph::Note);
                    ui.add_space(4.0);
                }
                let mut say = |text: &str, size: f32, color| {
                    let shown = kit::line(ui, text, FontId::proportional(size), color, room.x);
                    let (area, _) = ui.allocate_exact_size(shown.size(), Sense::hover());
                    ui.painter().galley(area.min, shown, color);
                    access::text(ui, text, area, text);
                };
                say(&track.title, 20.0, kit::roles().text);
                let by = [track.artist.as_str(), track.album.as_str()];
                let by: Vec<&str> = by.into_iter().filter(|part| !part.is_empty()).collect();
                let muted = kit::roles().secondary;
                match &now.error {
                    Some(error) => say(error, 14.0, kit::roles().error),
                    None => say(&by.join(" · "), 14.0, muted),
                }
            });
            let length = track.seconds.filter(|seconds| *seconds > 0.0);
            let part = length.map_or(0.0, |length| (now.position / length) as f32);
            let (shown, moved) = kit::track(ui, "position", part, true);
            let shown = length.map_or(now.position, |length| f64::from(shown) * length);
            if let (Some(at), Some(length)) = (moved, length) {
                player.seek(f64::from(at) * length);
            }
            ui.horizontal(|ui| {
                let font = FontId::proportional(13.0);
                let color = kit::roles().secondary;
                let time = |text: String| egui::RichText::new(text).font(font.clone()).color(color);
                ui.add_space(8.0);
                ui.label(time(kit::clock(shown)));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.add_space(8.0);
                    ui.label(time(length.map_or(String::new(), kit::clock)));
                });
            });
            ui.add_space(2.0);
            controls(ui, player, now, kind);
            ui.add_space(6.0);
            extra(ui);
        });
}

fn controls(ui: &mut egui::Ui, player: &Player, now: &Snapshot, kind: Kind) {
    let gap = 8.0;
    let width = (ui.available_width() - gap * 4.0) / 5.0;
    let speed = format!("{:.2}", now.speed);
    let speed = format!("{}×", speed.trim_end_matches('0').trim_end_matches('.'));
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        let mut key = |glyph: Option<Glyph>, name: &str, tone| {
            let size = vec2(width, 52.0);
            match glyph {
                Some(glyph) => {
                    let response = kit::button_sized(ui, size, Some(glyph), "", tone);
                    kit::named(&response, name);
                    response
                }
                None => kit::button_sized(ui, size, None, name, tone),
            }
        };
        let (glyph, name) = toggle(now);
        match kind {
            Kind::Music => {
                if key(Some(Glyph::Previous), "Previous", Tone::Dark).clicked() {
                    player.previous();
                }
                if key(Some(Glyph::Rewind), "Back 10 seconds", Tone::Dark).clicked() {
                    player.skip(-10.0);
                }
                if key(Some(glyph), name, Tone::Go).clicked() {
                    player.toggle();
                }
                let (repeat, next) = match now.repeat {
                    Repeat::Off => (Tone::Dark, Repeat::All),
                    Repeat::All => (Tone::Go, Repeat::One),
                    Repeat::One => (Tone::Go, Repeat::Off),
                };
                let glyph = (now.repeat != Repeat::One).then_some(Glyph::Repeat);
                let name = if glyph.is_some() { "Repeat" } else { "1" };
                let response = key(glyph, name, repeat);
                access::name(
                    &response,
                    match now.repeat {
                        Repeat::Off => "Repeat: off",
                        Repeat::All => "Repeat: all",
                        Repeat::One => "Repeat: this one",
                    },
                );
                if response.clicked() {
                    player.set_repeat(next);
                }
                if key(Some(Glyph::Next), "Next", Tone::Dark).clicked() {
                    player.next();
                }
            }
            Kind::Speech => {
                let response = key(None, &speed, Tone::Dark);
                access::name(&response, &format!("Speed {speed}"));
                if response.clicked() {
                    const SPEEDS: [f32; 6] = [0.8, 1.0, 1.25, 1.5, 1.75, 2.0];
                    let faster = SPEEDS.into_iter().find(|speed| *speed > now.speed + 0.01);
                    player.set_speed(faster.unwrap_or(SPEEDS[0]));
                }
                if key(Some(Glyph::Rewind), "Back 15 seconds", Tone::Dark).clicked() {
                    player.skip(-15.0);
                }
                if key(Some(glyph), name, Tone::Go).clicked() {
                    player.toggle();
                }
                if key(Some(Glyph::Skip), "Forward 30 seconds", Tone::Dark).clicked() {
                    player.skip(30.0);
                }
                if key(Some(Glyph::Next), "Next", Tone::Dark).clicked() {
                    player.next();
                }
            }
        }
    });
}
