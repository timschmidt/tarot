//! An app's question, in the shell's own panel: no client can draw over it, and only an
//! assistive program can press its buttons or read it (docs/ACCESSIBILITY.md).
use crate::{native_icons, theme};
use egui::{Align2, Button, Color32, FontId, Label, Rect, RichText, Sense, Vec2};
use tarot_core::{
    Command, ShellModel,
    portal::{Answer, Question, Wish},
};

/// A tap meant for the app underneath must not become an answer.
const SETTLE: f64 = 0.7;

pub fn title(model: &ShellModel) -> &'static str {
    match model.portal.question.as_ref().map(|asked| &asked.wish) {
        Some(Wish::Screenshot) => "Screenshot",
        Some(Wish::OpenWith { .. }) => "Open with",
        _ => "Permission",
    }
}

fn text(ui: &mut egui::Ui, text: impl Into<RichText>) {
    ui.add(Label::new(text.into()).wrap());
}

fn icon(ui: &mut egui::Ui, model: &ShellModel, app: &str, rect: Rect, commands: &mut Vec<Command>) {
    let id = format!("{app}.desktop");
    native_icons::request(model, &id, commands);
    if !native_icons::paint(
        ui.ctx(),
        ui.painter(),
        model,
        &id,
        rect,
        // The icon's own colours.
        Color32::WHITE,
    ) {
        ui.painter().rect_filled(rect, 8.0, theme::roles().control);
        let letter = model.app_name(app).chars().next().unwrap_or('?');
        ui.painter().text(
            rect.center(),
            Align2::CENTER_CENTER,
            letter.to_uppercase(),
            FontId::proportional(rect.height() * 0.5),
            theme::roles().text,
        );
    }
}

/// Who asks: the name from the desktop entry and, smaller, the id that cannot be made up.
fn asker(ui: &mut egui::Ui, model: &ShellModel, asked: &Question, commands: &mut Vec<Command>) {
    if asked.app_id.is_empty() {
        text(
            ui,
            RichText::new("A program that did not say its name").strong(),
        );
        return;
    }
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(48.0), Sense::hover());
        icon(ui, model, &asked.app_id, rect, commands);
        ui.vertical(|ui| {
            text(ui, RichText::new(&model.portal.name).size(18.0).strong());
            if model.portal.name != asked.app_id {
                let id = RichText::new(&asked.app_id).size(13.0);
                text(ui, id.color(theme::roles().secondary));
            }
        });
    });
}

fn answer(ui: &mut egui::Ui, label: &str) -> bool {
    let size = Vec2::new(ui.available_width(), 48.0);
    ui.add_sized(size, Button::new(label).wrap()).clicked()
}

pub fn show(ui: &mut egui::Ui, model: &ShellModel, commands: &mut Vec<Command>) {
    let Some(asked) = &model.portal.question else {
        return;
    };
    let id = asked.id;
    let now = ui.input(|input| input.time);
    let since = ui.data_mut(|data| {
        let seen = data.get_temp_mut_or(egui::Id::new("portal_question_seen"), (id, now));
        if seen.0 != id {
            *seen = (id, now);
        }
        now - seen.1
    });
    let ready = model.portal.open && since >= SETTLE;
    if !ready {
        let rest = std::time::Duration::from_secs_f64((SETTLE - since).clamp(0.02, SETTLE));
        ui.ctx().request_repaint_after(rest);
    }
    let mut reply = None;
    egui::ScrollArea::vertical()
        .id_salt(("portal_question", id))
        .max_height(ui.available_height().max(1.0))
        .show(ui, |ui| match &asked.wish {
            Wish::Screenshot => {
                asker(ui, model, asked, commands);
                text(ui, "wants to take one picture of your screen.");
                let detail = RichText::new(
                    "The picture shows everything on the screen once this panel is closed. It is \
                     saved in Pictures and given to the app.",
                );
                text(ui, detail.size(14.0).color(theme::roles().secondary));
                ui.add_space(6.0);
                ui.add_enabled_ui(ready, |ui| {
                    if answer(ui, "Take the picture") {
                        reply = Some(Answer::Allowed);
                    }
                });
                if answer(ui, "Don’t allow") {
                    reply = Some(Answer::Denied);
                }
            }
            Wish::Access {
                title,
                subtitle,
                body,
                allow,
                deny,
            } => {
                asker(ui, model, asked, commands);
                text(ui, RichText::new(title).size(17.0));
                for detail in [subtitle, body] {
                    if !detail.is_empty() {
                        text(
                            ui,
                            RichText::new(detail)
                                .size(14.0)
                                .color(theme::roles().secondary),
                        );
                    }
                }
                ui.add_space(6.0);
                ui.add_enabled_ui(ready, |ui| {
                    if answer(ui, allow) {
                        reply = Some(Answer::Allowed);
                    }
                });
                if answer(ui, deny) {
                    reply = Some(Answer::Denied);
                }
            }
            Wish::OpenWith { what, apps, last } => {
                if !what.is_empty() {
                    text(ui, RichText::new(what).size(17.0));
                }
                if apps.is_empty() {
                    text(ui, "No installed app opens this.");
                }
                let first = last.iter().filter(|last| apps.contains(last));
                let others = apps.iter().filter(|app| Some(*app) != last.as_ref());
                ui.add_enabled_ui(ready, |ui| {
                    for app in first.chain(others) {
                        let name = model.app_name(app);
                        let size = Vec2::new(ui.available_width(), 56.0);
                        let row = ui.add_sized(size, Button::new(""));
                        row.widget_info(|| {
                            egui::WidgetInfo::labeled(egui::WidgetType::Button, ready, name)
                        });
                        let art = Rect::from_center_size(
                            row.rect.left_center() + Vec2::new(30.0, 0.0),
                            Vec2::splat(40.0),
                        );
                        icon(ui, model, app, art, commands);
                        let mut label = row.rect.shrink2(Vec2::new(8.0, 0.0));
                        label.min.x = art.right() + 10.0;
                        ui.put(
                            label,
                            Label::new(RichText::new(name).size(17.0))
                                .truncate()
                                .halign(egui::Align::Min)
                                .selectable(false),
                        );
                        if row.clicked() {
                            reply = Some(Answer::App(app.clone()));
                        }
                    }
                });
                if answer(ui, "Cancel") {
                    reply = Some(Answer::Denied);
                }
            }
        });
    if let Some(answer) = reply {
        commands.push(Command::PortalAnswer { id, answer });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, Modifiers, PointerButton, Pos2};
    use tarot_core::Layout;

    fn asked(wish: Wish) -> ShellModel {
        let app = |id: &str, name: &str| tarot_core::Application {
            id: format!("{id}.desktop"),
            name: name.into(),
            description: String::new(),
            icon: None,
            keywords: Vec::new(),
            unavailable: None,
        };
        let mut model = ShellModel::default();
        model.applications = vec![
            app("org.example.Notes", "Notes"),
            app("org.example.Write", "Write"),
        ];
        model.show_question(Question {
            id: 4,
            app_id: "org.example.Notes".into(),
            wish,
        });
        model
    }

    fn frame(
        ctx: &egui::Context,
        model: &ShellModel,
        time: f64,
        events: Vec<Event>,
    ) -> (Vec<Command>, Vec<(String, Rect, Rect)>) {
        crate::prepare_pointer_input(ctx, &events);
        let size = Vec2::new(320.0, 569.0);
        let mut commands = Vec::new();
        let output = ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
                time: Some(time),
                events,
                focused: true,
                ..Default::default()
            },
            |ctx| {
                let layout = Layout {
                    width: size.x,
                    height: size.y,
                    notification_height: 0.0,
                    keyboard_height: 0.0,
                };
                commands = crate::show(ctx, model, layout);
            },
        );
        let texts = output.shapes.iter().filter_map(|shape| match &shape.shape {
            egui::Shape::Text(text) => Some((
                text.galley.text().to_owned(),
                Rect::from_min_size(text.pos, text.galley.size()),
                shape.clip_rect,
            )),
            _ => None,
        });
        (commands, texts.collect())
    }

    fn tap(ctx: &egui::Context, model: &ShellModel, time: f64, label: &str) -> Vec<Command> {
        let mut texts = Vec::new();
        for step in 0..4 {
            texts = frame(ctx, model, time + f64::from(step) * 0.01, vec![]).1;
        }
        let (_, rect, clip) = texts
            .iter()
            .find(|(text, ..)| text == label)
            .unwrap_or_else(|| panic!("{label} is not shown: {texts:?}"));
        assert!(clip.contains_rect(*rect), "{label} is cut off");
        let pos = rect.center();
        let mut commands = Vec::new();
        for (step, pressed) in [(5, true), (6, false)] {
            let button = Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            };
            let events = vec![Event::PointerMoved(pos), button];
            commands.extend(frame(ctx, model, time + f64::from(step) * 0.01, events).0);
        }
        commands.retain(|command| matches!(command, Command::PortalAnswer { .. }));
        commands
    }

    fn reply(answer: Answer) -> Vec<Command> {
        vec![Command::PortalAnswer { id: 4, answer }]
    }

    #[test]
    fn a_hasty_tap_allows_nothing_but_can_refuse() {
        let model = asked(Wish::Screenshot);
        let ctx = egui::Context::default();
        assert!(tap(&ctx, &model, 10.0, "Take the picture").is_empty());
        assert_eq!(
            tap(&ctx, &model, 11.0, "Take the picture"),
            reply(Answer::Allowed)
        );
        let ctx = egui::Context::default();
        assert_eq!(
            tap(&ctx, &model, 10.0, "Don’t allow"),
            reply(Answer::Denied)
        );
    }

    #[test]
    fn the_last_app_comes_first_and_a_tap_chooses_it() {
        let model = asked(Wish::OpenWith {
            what: "list.txt".into(),
            apps: vec!["org.example.Notes".into(), "org.example.Write".into()],
            last: Some("org.example.Write".into()),
        });
        let ctx = egui::Context::default();
        frame(&ctx, &model, 10.0, vec![]);
        let texts = frame(&ctx, &model, 11.0, vec![]).1;
        let top = |name: &str| {
            texts
                .iter()
                .find(|(text, ..)| text == name)
                .unwrap()
                .1
                .top()
        };
        assert!(top("Write") < top("Notes"));
        assert_eq!(
            tap(&ctx, &model, 12.0, "Write"),
            reply(Answer::App("org.example.Write".into()))
        );
    }

    #[test]
    fn a_portal_question_shows_all_its_words() {
        let model = asked(Wish::Access {
            title: "Allow Notes to use the camera?".into(),
            subtitle: "It wants to take photos.".into(),
            body: "This can be changed later.".into(),
            allow: "Grant access".into(),
            deny: "Deny access".into(),
        });
        let ctx = egui::Context::default();
        frame(&ctx, &model, 10.0, vec![]);
        assert_eq!(
            tap(&ctx, &model, 11.0, "Grant access"),
            reply(Answer::Allowed)
        );
        let texts = frame(&ctx, &model, 12.0, vec![]).1;
        for words in ["Notes", "org.example.Notes", "It wants to take photos."] {
            assert!(texts.iter().any(|(text, ..)| text == words), "{words}");
        }
    }
}
