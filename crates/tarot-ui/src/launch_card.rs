//! Packet screens 23 and 24: a card for an application that has no window yet, or that did
//! not open. It is part of Home, between Just Type and the tray.
use crate::{
    access, material,
    theme::{alpha, roles},
};
use egui::{Align, Color32, FontId, Rect, Stroke, Vec2, text::LayoutJob};
use tarot_core::{Command, Layout, ShellModel, launch::LaunchFeedback};

/// How long each of the three dots is lit.
const BEAT: f64 = 0.4;

pub fn show(ui: &mut egui::Ui, model: &ShellModel, layout: Layout, commands: &mut Vec<Command>) {
    let Some((feedback, name)) = model.launch_card() else {
        return;
    };
    let card = layout.card(0, 0);
    // On a low screen a card reaches Just Type; this one has nothing to show there.
    let top = card
        .y
        .max(crate::just_type::affordance_rect(layout).bottom() + 10.0);
    let rect = Rect::from_min_max(
        egui::pos2(card.x, top),
        egui::pos2(card.x + card.width, card.y + card.height),
    );
    let painter = ui.painter().clone();
    painter.add(
        egui::Shadow {
            offset: [0, 6],
            blur: 14,
            spread: 0,
            color: alpha(roles().scrim, 130),
        }
        .as_shape(rect, 8.0),
    );
    material::surface(
        &painter,
        rect,
        8.0,
        roles().dark,
        Stroke::new(1.0_f32, roles().menu_edge),
    );
    let inner = rect.shrink2(Vec2::new(14.0, 0.0));
    let text = |words: String, font: FontId, color, rows| {
        let mut job = LayoutJob::simple(words, font, color, inner.width());
        job.halign = Align::Center;
        job.wrap.max_rows = rows;
        job.wrap.overflow_character = Some('…');
        painter.layout_job(job)
    };
    // A long name is cut, but never what is said about it.
    let title = |name: &str| {
        let words = feedback.title(name).trim_end_matches('.').to_owned();
        let size = if feedback.pending { 19.0 } else { 18.0 };
        text(words, crate::theme::bold(ui.ctx(), size), roles().text, 2)
    };
    let mut name_row = title(name);
    let mut shorter = name.to_owned();
    while name_row.elided && shorter.pop().is_some() {
        name_row = title(&format!("{}…", shorter.trim_end()));
    }
    let reason = (!feedback.pending).then(|| {
        text(
            feedback.message.clone(),
            FontId::proportional(15.0),
            roles().secondary,
            5,
        )
    });
    let below = match &reason {
        Some(reason) => 10.0 + reason.size().y + 20.0 + 48.0,
        None => 24.0,
    };
    // On a low screen, or with large text, the icon gives way to the words.
    let room = rect.height() - name_row.size().y - below - 24.0;
    let (icon, gap) = if room < 80.0 {
        (0.0, 0.0)
    } else {
        (64.0, 16.0)
    };
    let mut y = rect.center().y - (icon + gap + name_row.size().y + below) / 2.0;
    let middle = rect.center().x;
    if icon > 0.0 {
        let icon_rect =
            Rect::from_center_size(egui::pos2(middle, y + icon / 2.0), Vec2::splat(icon));
        icon_or_letter(ui.ctx(), &painter, model, feedback, icon_rect, commands);
        y += icon + gap;
    }
    let height = name_row.size().y;
    // One piece of news: what happened, and why.
    let said = match &reason {
        Some(_) => format!("{} {}", feedback.title(name), feedback.message),
        None => format!("Opening {name}"),
    };
    let place = Rect::from_center_size(
        egui::pos2(middle, y + height / 2.0),
        Vec2::new(inner.width(), height),
    );
    access::news(ui, "launch", place, &said);
    painter.galley(egui::pos2(middle, y), name_row, roles().text);
    y += height;
    let Some(reason) = reason else {
        // Moves only while something is awaited, and that has an end.
        let lit = if model.reduced_motion {
            0
        } else {
            let time = ui.input(|input| input.time);
            let beat = (time / BEAT).floor();
            ui.ctx()
                .request_repaint_after_secs(((beat + 1.0) * BEAT - time) as f32);
            beat as i64 % 3
        };
        for dot in 0..3 {
            let color = if dot == lit {
                roles().text
            } else {
                roles().disabled
            };
            painter.circle_filled(
                egui::pos2(middle + (dot - 1) as f32 * 14.0, y + 20.0),
                3.0,
                color,
            );
        }
        return;
    };
    y += 10.0;
    let height = reason.size().y;
    painter.galley(egui::pos2(middle, y), reason, roles().secondary);
    y += height + 20.0;
    let button = Rect::from_min_size(egui::pos2(middle - 69.0, y), Vec2::new(138.0, 48.0));
    if material::button(ui, button, "Try again").clicked() {
        commands.push(Command::RetryLaunch);
    }
    let close = Rect::from_min_size(
        egui::pos2(rect.right() - 48.0, rect.top()),
        Vec2::splat(48.0),
    );
    let close = ui.put(
        close,
        crate::menu::glyph::GlyphButton::new(crate::menu::glyph::Glyph::Close, "Dismiss")
            .frame(false)
            .color(roles().secondary),
    );
    if close.clicked() {
        commands.push(Command::DismissLaunchFeedback);
    }
}

fn icon_or_letter(
    ctx: &egui::Context,
    painter: &egui::Painter,
    model: &ShellModel,
    feedback: &LaunchFeedback,
    rect: Rect,
    commands: &mut Vec<Command>,
) {
    let id = &feedback.application_id;
    let white = Color32::WHITE;
    if crate::theme::paint_icon(ctx, painter, id, false, rect, white, model.calendar_day)
        || crate::native_icons::paint(ctx, painter, model, id, rect, white)
    {
        return;
    }
    crate::native_icons::request(model, id, commands);
    if let Some(app) = model.applications.iter().find(|app| app.id == *id) {
        crate::launcher::fallback_icon(painter, rect.center(), 28.0, app, 1.0);
    }
}
