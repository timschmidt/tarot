//! Contacts, conversations and the actions for what was typed.
use super::{choose, header, row};
use crate::{
    access,
    menu::glyph::{Glyph, GlyphButton},
    theme,
};
use egui::{Pos2, Rect, Vec2};
use tarot_core::{
    Command, Layout, ShellModel, people,
    search::{self, Target},
};

/// Where the next row goes, from the top of the results.
pub(super) struct Column {
    pub origin: Pos2,
    pub y: f32,
    pub layout: Layout,
    pub compact: bool,
}

impl Column {
    fn header(&mut self, ui: &egui::Ui, title: &str) {
        if !self.compact || self.y > 0.0 {
            header(ui, self.origin, self.y, title, self.layout.width);
            self.y += theme::grow(25.0);
        }
    }

    fn row(&mut self) -> Rect {
        let height = theme::grow(if self.compact { 56.0 } else { 64.0 });
        let at = self.origin + Vec2::new(0.0, self.y);
        self.y += height;
        Rect::from_min_size(at, Vec2::new(self.layout.width, height))
    }
}

pub(super) fn found(
    ui: &mut egui::Ui,
    model: &ShellModel,
    column: &mut Column,
    commands: &mut Vec<Command>,
) {
    let found = &model.search.found;
    let has = |id| people::installed(&model.applications, id);
    let (phone, messages) = (has(people::PHONE), has(people::MESSAGES));
    if !found.people.is_empty() && (phone || messages) {
        column.header(ui, "CONTACTS");
        for person in &found.people {
            let rect = column.row();
            let card = person.card.clone();
            let number = person.number.clone();
            let call = Target::Call {
                card: card.clone(),
                number: number.clone(),
            };
            let text = Target::Text { card, number };
            let mut buttons = Vec::new();
            if phone {
                buttons.push((call.clone(), Glyph::Phone, format!("Call {}", person.name)));
            }
            if messages {
                buttons.push((
                    text.clone(),
                    Glyph::Message,
                    format!("Write to {}", person.name),
                ));
            }
            let mut body = rect;
            body.max.x -= 8.0 + 48.0 * buttons.len() as f32;
            let first = if phone { call } else { text };
            // The number tells two rows of one person apart, so its kind gives way first.
            let font = egui::FontId::proportional(14.0);
            let color = theme::roles().page_muted;
            let whole = ui
                .painter()
                .layout_no_wrap(person.detail.clone(), font, color);
            let detail = match person.detail.split_once(" · ") {
                Some((_, number)) if whole.size().x > body.width() - 36.0 => number,
                _ => &person.detail,
            };
            row(ui, model, first, body, &person.name, detail, commands);
            let mut x = body.right();
            for (target, glyph, label) in buttons {
                let place =
                    Rect::from_center_size(Pos2::new(x + 24.0, rect.center().y), Vec2::splat(48.0));
                x += 48.0;
                if !ui.is_rect_visible(place) && !access::on(ui.ctx()) {
                    continue;
                }
                // The row shows it when calling is chosen with the arrow keys.
                if glyph == Glyph::Message && model.search.selected.as_ref() == Some(&target) {
                    ui.painter()
                        .rect_filled(place.shrink(2.0), 4.0, theme::roles().divider);
                }
                let salt = (model.search.revision, format!("{target:?}"));
                let button = ui.push_id(salt, |ui| {
                    ui.put(
                        place,
                        GlyphButton::new(glyph, &label)
                            .frame(false)
                            .color(theme::roles().page_muted),
                    )
                });
                if button.inner.clicked() {
                    choose(commands, model, target);
                }
            }
        }
        column.y += 8.0;
    }
    if !found.conversations.is_empty() && messages {
        column.header(ui, "MESSAGES");
        for conversation in &found.conversations {
            let rect = column.row();
            row(
                ui,
                model,
                Target::Conversation(conversation.thread.clone()),
                rect,
                &conversation.name,
                &conversation.text,
                commands,
            );
        }
        column.y += 8.0;
    }
}

pub(super) fn actions(
    ui: &mut egui::Ui,
    model: &ShellModel,
    column: &mut Column,
    commands: &mut Vec<Command>,
) {
    let actions = search::actions(model);
    if actions.is_empty() {
        return;
    }
    column.header(ui, "ACTIONS");
    let typed = model.launcher_query.trim();
    for target in actions {
        let (title, detail) = match &target {
            Target::Call { .. } => (format!("Call {typed}"), "Open Phone with this number"),
            Target::Text { .. } => (
                format!("Write to {typed}"),
                "Open Messages with this number",
            ),
            Target::NewMessage => ("New message".into(), "Start a message with this text"),
            Target::NewContact => ("New contact".into(), "Add this to your contacts"),
            _ => ("Open website".into(), "Use the default browser"),
        };
        let rect = column.row();
        row(ui, model, target, rect, &title, detail, commands);
    }
    column.y += 8.0;
}
