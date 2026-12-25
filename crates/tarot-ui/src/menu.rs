//! Shared Nocturne material and anchored, bounded top-menu surfaces.
use crate::theme::roles;
use egui::{
    Color32, FontId, Id, Pos2, Rect, Sense, Stroke, Vec2,
    accesskit::{HasPopup, Toggled},
};
use tarot_core::{
    Command, Layout, ShellModel, SystemPage,
    menu::{Action, Item, Panel, Target},
};
pub(crate) mod glyph;
use glyph::Glyph;

fn background(rect: Rect) -> egui::Shape {
    let radius = 10.0_f32.min(rect.width() / 2.0).min(rect.height() / 2.0);
    let mut edge = Vec::new();
    for (center, start) in [
        (rect.left_top() + Vec2::splat(radius), std::f32::consts::PI),
        (
            rect.right_top() + Vec2::new(-radius, radius),
            std::f32::consts::PI * 1.5,
        ),
        (rect.right_bottom() - Vec2::splat(radius), 0.0),
        (
            rect.left_bottom() + Vec2::new(radius, -radius),
            std::f32::consts::FRAC_PI_2,
        ),
    ] {
        for step in 0..=8 {
            let angle = start + std::f32::consts::FRAC_PI_2 * step as f32 / 8.0;
            edge.push(center + Vec2::new(angle.cos(), angle.sin()) * radius);
        }
    }
    let color = |y: f32| {
        let t = ((y - rect.top()) / rect.height().max(1.0)).clamp(0.0, 1.0);
        let [top, bottom] = roles().menu;
        let mix =
            |top: u8, bottom: u8| (f32::from(top) - (f32::from(top) - f32::from(bottom)) * t) as u8;
        Color32::from_rgb(
            mix(top.r(), bottom.r()),
            mix(top.g(), bottom.g()),
            mix(top.b(), bottom.b()),
        )
    };
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(rect.center(), color(rect.center().y));
    for p in &edge {
        mesh.colored_vertex(*p, color(p.y));
    }
    for at in 0..edge.len() {
        mesh.add_triangle(0, at as u32 + 1, ((at + 1) % edge.len()) as u32 + 1);
    }
    egui::Shape::Vec(vec![
        egui::epaint::Shadow {
            offset: [0, 5],
            blur: 12,
            spread: 0,
            color: Color32::from_black_alpha(150),
        }
        .as_shape(rect, 10_u8)
        .into(),
        egui::Shape::mesh(mesh),
        egui::Shape::rect_stroke(
            rect,
            10.0,
            Stroke::new(0.7_f32, roles().menu_edge),
            egui::StrokeKind::Inside,
        ),
    ])
}

pub(crate) fn panel(
    ctx: &egui::Context,
    model: &ShellModel,
    layout: Layout,
    commands: &mut Vec<Command>,
    contents: impl FnOnce(&mut egui::Ui, &mut Vec<Command>),
) {
    let visual = model.menu_visual();
    let full = Rect::from_min_max(
        Pos2::new(0.0, Layout::STATUS),
        Pos2::new(layout.width, layout.gesture().y),
    );
    ctx.set_sublayer(
        egui::LayerId::new(egui::Order::Foreground, "top_menu_scrim".into()),
        egui::LayerId::new(egui::Order::Foreground, "top_menu_panel".into()),
    );
    egui::Area::new("top_menu_scrim".into())
        .order(egui::Order::Foreground)
        .fixed_pos(full.min)
        .movable(false)
        .fade_in(false)
        .show(ctx, |ui| {
            ui.set_min_size(full.size());
            ui.painter().rect_filled(
                full,
                0.0,
                crate::theme::alpha(roles().scrim, (120.0 * visual.scrim).round() as u8),
            );
            let outside = ui.interact(
                full,
                Id::new(("top_menu_dismiss", model.menus.revision)),
                Sense::click(),
            );
            outside.widget_info(|| {
                egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Close menu")
            });
            if outside.clicked() {
                commands.push(Command::Menu(Action::Dismiss));
            }
        });
    let left = model.system_page == SystemPage::Activity;
    let width = (if left {
        236.0_f32
    } else if model.system_page == SystemPage::Device {
        250.0
    } else {
        440.0
    })
    .min(layout.width - 16.0)
    .max(1.0);
    let origin = Pos2::new(
        if left {
            4.0
        } else {
            layout.width - width - 4.0
        },
        Layout::STATUS,
    );
    let height = (layout.gesture().y - layout.keyboard_height - Layout::STATUS - 8.0).max(1.0);
    let clip = Rect::from_min_size(origin, Vec2::new(width, height));
    let origin = origin + Vec2::new(0.0, visual.offset_y);
    egui::Area::new("top_menu_panel".into())
        .order(egui::Order::Foreground)
        .fixed_pos(origin)
        .movable(false)
        .fade_in(false)
        .show(ctx, |ui| {
            ui.set_width(width);
            ui.set_max_height(height);
            ui.set_clip_rect(clip);
            ui.set_opacity(visual.opacity);
            if visual.closing || visual.opacity < 0.05 {
                ui.disable();
            }
            let shape = ui.painter().add(egui::Shape::Noop);
            let frame = egui::Frame::new().inner_margin(8.0).show(ui, |ui| {
                ui.style_mut().interaction.selectable_labels = false;
                ui.set_width((width - 16.0).max(1.0));
                ui.set_max_height((height - 16.0).max(1.0));
                ui.style_mut().visuals.override_text_color = Some(roles().menu_text);
                ui.style_mut().visuals.selection.bg_fill = roles().menu_selection;
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.spacing_mut().interact_size.y = 48.0;
                let service_revision = match model.system_page {
                    SystemPage::Power => (model.power.generation, 0),
                    // Sound keeps its scroll area stable and retires the controls
                    // inside each group with both service generations instead.
                    SystemPage::Audio => (0, 0),
                    SystemPage::Wifi => (model.network.generation, 0),
                    _ => (0, 0),
                };
                ui.push_id((model.menus.revision, service_revision), |ui| {
                    contents(ui, commands)
                });
            });
            ui.painter().set(shape, background(frame.response.rect));
        });
}

fn choose(commands: &mut Vec<Command>, model: &ShellModel, target: Target) {
    commands.push(Command::Menu(Action::Choose {
        revision: model.menus.revision,
        target,
    }));
}

fn row(ui: &mut egui::Ui, model: &ShellModel, item: Item, commands: &mut Vec<Command>) {
    let glyph = if model.system_page == SystemPage::Device {
        match item.target {
            Target::Page(SystemPage::Wifi) => Some(Glyph::Wifi),
            Target::Page(SystemPage::Audio) => Some(Glyph::Sound),
            Target::Page(SystemPage::Bluetooth) => Some(Glyph::Bluetooth),
            Target::Page(SystemPage::Power) => Some(Glyph::Power),
            Target::Page(SystemPage::Appearance) => Some(Glyph::Appearance),
            Target::Airplane => Some(Glyph::Airplane),
            Target::Notifications => Some(Glyph::Notifications),
            Target::Lock => Some(Glyph::Lock),
            _ => None,
        }
    } else {
        None
    };
    // Device rows keep one label column, with or without a packet glyph.
    let inset = if glyph.is_some() || model.system_page == SystemPage::Device {
        42.0
    } else if item.checked {
        30.0
    } else {
        12.0
    };
    let width = (ui.available_width() - inset - 24.0).max(1.0);
    let label = ui.painter().layout(
        item.label.clone(),
        // Packet 08: ~18-unit labels.
        FontId::proportional(18.0),
        if item.enabled {
            roles().menu_text
        } else {
            crate::theme::roles().disabled
        },
        width,
    );
    let has_detail = !item.detail.is_empty();
    let spoken_detail = crate::access::on(ui.ctx()).then(|| item.detail.clone());
    let detail = ui.painter().layout(
        item.detail,
        FontId::proportional(14.0),
        roles().menu_secondary,
        width,
    );
    let height = 56.0_f32.max(
        label.size().y
            + if !has_detail {
                20.0
            } else {
                detail.size().y + 16.0
            },
    );
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::hover());
    let response = ui.interact(
        rect,
        Id::new(("top_menu_row", model.menus.revision, &item.target)),
        if item.enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    response.widget_info(|| {
        if model.menus.panel == Panel::Pages {
            egui::WidgetInfo::selected(
                egui::WidgetType::SelectableLabel,
                item.enabled,
                item.checked,
                &item.label,
            )
        } else {
            egui::WidgetInfo::labeled(egui::WidgetType::Button, item.enabled, &item.label)
        }
    });
    crate::access::describe(&response, |node| {
        if let Some(detail) = spoken_detail.filter(|detail| !detail.is_empty()) {
            node.set_description(detail);
        }
        if item.submenu {
            node.set_has_popup(HasPopup::Menu);
        }
        if item.checked {
            node.set_toggled(Toggled::True);
        }
    });
    if model.menus.selected.as_ref() == Some(&item.target) {
        let id = Id::new("top_menu_selected_scroll");
        let token = (model.menus.revision, item.target.clone());
        if ui
            .ctx()
            .data_mut(|d| d.get_temp::<(u64, Target)>(id))
            .as_ref()
            != Some(&token)
        {
            ui.scroll_to_rect(rect, Some(egui::Align::Center));
            ui.ctx().data_mut(|d| d.insert_temp(id, token));
        }
        ui.painter().rect_filled(rect, 2.0, roles().menu_selected);
    }
    if response.is_pointer_button_down_on() {
        ui.painter().rect_filled(rect, 2.0, roles().menu_pressed);
    } else if response.hovered() {
        ui.painter()
            .rect_filled(rect, 2.0, Color32::from_white_alpha(12));
    }
    let top = rect.top()
        + (height
            - label.size().y
            - if !has_detail {
                0.0
            } else {
                detail.size().y + 3.0
            })
            / 2.0;
    let label_height = label.size().y;
    ui.painter().galley(
        Pos2::new(rect.left() + inset, top),
        label,
        roles().menu_text,
    );
    if has_detail {
        // Packet 08 sets a row's value right-aligned beneath its label.
        let device = model.system_page == SystemPage::Device;
        let x = if device {
            rect.right() - 12.0 - detail.size().x
        } else {
            rect.left() + inset
        };
        ui.painter().galley(
            Pos2::new(x, top + label_height + 3.0),
            detail,
            roles().menu_secondary,
        );
    }
    if item.checked {
        glyph::paint(
            ui.painter(),
            Pos2::new(rect.left() + 14.0, rect.center().y),
            Glyph::Check,
            roles().menu_secondary,
        );
    }
    if let Some(glyph) = glyph {
        glyph::paint(
            ui.painter(),
            Pos2::new(rect.left() + 20.0, rect.center().y),
            glyph,
            roles().menu_secondary,
        );
    }
    // The packet's device menu shows no chevrons on its top-level rows.
    if item.submenu && model.system_page != SystemPage::Device {
        glyph::paint_scaled(
            ui.painter(),
            Pos2::new(rect.right() - 12.0, rect.center().y),
            Glyph::Chevron,
            roles().menu_secondary,
            0.7,
        );
    }
    ui.painter().line_segment(
        [rect.left_bottom(), rect.right_bottom()],
        Stroke::new(0.7_f32, Color32::from_black_alpha(160)),
    );
    if response.gained_focus() {
        commands.push(Command::Menu(Action::Select(item.target.clone())));
    }
    if response.clicked() {
        choose(commands, model, item.target);
    }
}

pub(crate) fn header(
    ui: &mut egui::Ui,
    model: &ShellModel,
    title: &str,
    commands: &mut Vec<Command>,
) {
    ui.horizontal(|ui| {
        if glyph::button(ui, Glyph::Back, "Back", Some("Back"), Vec2::new(80.0, 44.0)).clicked() {
            commands.push(Command::Menu(Action::Back));
        }
        crate::theme::centered(
            ui,
            Vec2::new(ui.available_width(), 44.0),
            egui::RichText::new(title).size(18.0).strong(),
            1,
        )
        .on_hover_text(title);
    });
    ui.separator();
    let _ = model;
}

pub(crate) fn roots(
    ui: &mut egui::Ui,
    model: &ShellModel,
    layout: Layout,
    commands: &mut Vec<Command>,
) {
    // Navigation stays visible while a long list scrolls beneath it. A user
    // supplied page or window title cannot grow this header out of the viewport.
    if model.system_page == SystemPage::Activity && model.menus.panel != Panel::Root {
        let title = match model.menus.panel {
            Panel::Native(id) => model
                .app_menu
                .node(id)
                .map_or("Application", |n| n.label.as_str()),
            Panel::Pages => "Launcher pages",
            Panel::Page(id) => model
                .launcher
                .settings
                .page(id)
                .map_or("Page", |p| p.name.as_str()),
            Panel::Arrange(id) => model
                .cards
                .iter()
                .find(|c| c.id == id)
                .map_or("Arrange card", |c| c.title.as_str()),
            Panel::Root => unreachable!(),
        };
        header(ui, model, title, commands);
    }
    egui::ScrollArea::vertical()
        .id_salt(("top_menu_rows", model.system_page, model.menus.panel))
        .max_height(ui.available_height())
        .show(ui, |ui| {
            if model.system_page == SystemPage::Device {
                ui.add_space(4.0);
                ui.label(
                    egui::RichText::new(if model.date_label.is_empty() {
                        "Date unavailable"
                    } else {
                        &model.date_label
                    })
                    .font(crate::theme::bold(ui.ctx(), 17.0)),
                );
                ui.add_space(6.0);
                let battery = model.power.battery.level_label();
                let battery = if model.power.battery.available && model.power.battery.present {
                    format!("Battery {battery}")
                } else {
                    battery
                };
                ui.label(
                    egui::RichText::new(battery)
                        .size(15.0)
                        .color(roles().menu_secondary),
                );
                ui.add_space(12.0);
                ui.separator();
            } else if model.menus.panel == Panel::Root
                && matches!(model.view, tarot_core::View::App(_))
            {
                ui.label(
                    egui::RichText::new(
                        if model.app_menu_current() && !model.app_menu.nodes.is_empty() {
                            "Application commands"
                        } else {
                            "Card controls"
                        },
                    )
                    .size(14.0)
                    .color(roles().menu_secondary),
                );
            }
            if model.system_page == SystemPage::Activity
                && model.menus.panel == Panel::Root
                && matches!(model.view, tarot_core::View::App(_))
            {
                let message = match model.app_menu.status {
                    tarot_core::app_menu::Status::Loading => Some("Loading app commands…"),
                    tarot_core::app_menu::Status::Unavailable => Some("App commands unavailable"),
                    tarot_core::app_menu::Status::Uncertain => Some("Check the app for the result"),
                    _ => None,
                };
                if let Some(message) = message {
                    ui.label(
                        egui::RichText::new(message)
                            .size(14.0)
                            .color(roles().menu_secondary),
                    );
                }
            }
            let mut card_controls = false;
            for item in tarot_core::menu::items(model) {
                if model.system_page == SystemPage::Activity
                    && model.menus.panel == Panel::Root
                    && model.app_menu_current()
                    && !model.app_menu.nodes.is_empty()
                    && !matches!(
                        item.target,
                        Target::NativePage { .. } | Target::NativeAction { .. }
                    )
                    && !card_controls
                {
                    ui.separator();
                    ui.label(
                        egui::RichText::new("Card controls")
                            .size(14.0)
                            .color(roles().menu_secondary),
                    );
                    card_controls = true;
                }
                row(ui, model, item, commands);
            }
            if model.system_page == SystemPage::Device {
                ui.add_space(10.0);
                brightness(ui, model, commands);
            }
            let _ = layout;
        });
}

fn brightness(ui: &mut egui::Ui, model: &ShellModel, commands: &mut Vec<Command>) {
    let b = &model.power.brightness;
    let observed = b.percent().unwrap_or(50);
    let id = Id::new("top_menu_brightness_draft");
    let mut value = ui
        .ctx()
        .data_mut(|d| d.get_temp::<(u64, u64, u8)>(id))
        .filter(|(m, g, _)| *m == model.menus.revision && *g == model.power.generation)
        .map_or(observed, |(_, _, v)| v)
        .clamp(5, 100);
    ui.label(b.percent().map_or_else(
        || "Brightness unavailable".into(),
        |v| format!("Brightness {v}%"),
    ));
    let enabled = model.power.enabled && b.can_set && b.pending_percent.is_none();
    let r = ui
        .horizontal(|ui| {
            let (sun, _) = ui.allocate_exact_size(Vec2::new(28.0, 48.0), Sense::hover());
            glyph::paint(
                ui.painter(),
                sun.center(),
                Glyph::Sun,
                roles().menu_secondary,
            );
            ui.push_id((model.menus.revision, model.power.generation), |ui| {
                // Keep the actual egui slider's input, keyboard and accessibility
                // behavior; paint the packet's smaller thumb within its touch row.
                let r = ui
                    .scope(|ui| {
                        ui.spacing_mut().slider_width = ui.available_width();
                        ui.set_opacity(0.0);
                        ui.add_enabled(
                            enabled,
                            egui::Slider::new(&mut value, 5..=100)
                                .show_value(false)
                                .handle_shape(egui::style::HandleShape::Circle),
                        )
                    })
                    .inner;
                crate::access::name(&r, "Brightness");
                let radius = (r.rect.height() / 2.5).min(r.rect.width() / 2.0);
                let left = r.rect.left() + radius;
                let right = (r.rect.right() - radius).max(left);
                let center = Pos2::new(
                    left + (right - left) * (f32::from(value) - 5.0) / 95.0,
                    r.rect.center().y,
                );
                let rail = Rect::from_min_max(
                    Pos2::new(left, r.rect.center().y - 2.5),
                    Pos2::new(right, r.rect.center().y + 2.5),
                );
                let alpha = if enabled { 1.0 } else { 0.4 };
                ui.painter().rect_filled(rail, 2.5, roles().slider_rail);
                let fill = Rect::from_min_max(rail.min, Pos2::new(center.x, rail.bottom()));
                ui.painter()
                    .rect_filled(fill, 2.5, roles().slider_fill.gamma_multiply(alpha));
                ui.painter().circle_filled(
                    center + Vec2::new(0.0, 1.0),
                    12.0,
                    Color32::from_black_alpha(90),
                );
                ui.painter()
                    .circle_filled(center, 11.0, roles().slider_knob.gamma_multiply(alpha));
                ui.painter().circle_stroke(
                    center,
                    11.0,
                    Stroke::new(0.7_f32, roles().slider_knob_edge),
                );
                if r.has_focus() {
                    ui.painter().circle_stroke(
                        center,
                        13.5,
                        Stroke::new(1.5_f32, crate::theme::roles().focus),
                    );
                }
                r
            })
            .inner
        })
        .inner;
    if r.dragged() {
        ui.ctx()
            .data_mut(|d| d.insert_temp(id, (model.menus.revision, model.power.generation, value)));
    }
    if r.drag_stopped() || (r.changed() && !r.dragged()) {
        choose(
            commands,
            model,
            Target::Brightness {
                generation: model.power.generation,
                percent: value,
            },
        );
        ui.ctx().data_mut(|d| d.remove::<(u64, u64, u8)>(id));
    }
    if b.pending_percent.is_some() {
        ui.label("Changing brightness…");
    }
    if let Some(error) = b.action_error.as_ref().or(b.error.as_ref()) {
        ui.label(egui::RichText::new(error).color(crate::theme::roles().error));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, PointerButton};
    use tarot_core::{View, WindowId};

    fn render(
        ctx: &egui::Context,
        model: &ShellModel,
        size: Vec2,
        events: Vec<Event>,
    ) -> (Vec<Command>, egui::FullOutput) {
        crate::prepare_pointer_input(ctx, &events);
        let mut commands = vec![];
        let output = ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
                events,
                focused: true,
                ..Default::default()
            },
            |ctx| {
                commands = crate::show(
                    ctx,
                    model,
                    Layout {
                        width: size.x,
                        height: size.y,
                        notification_height: 0.0,
                        keyboard_height: 0.0,
                    },
                );
            },
        );
        (commands, output)
    }
    fn button(pos: Pos2, pressed: bool) -> Event {
        Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        }
    }
    fn position(output: &egui::FullOutput, label: &str) -> Pos2 {
        output
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Text(t)
                    if t.galley.job.text == label
                        && s.clip_rect.contains(t.pos + t.galley.size() * 0.5) =>
                {
                    Some(t.pos + t.galley.size() * 0.5)
                }
                _ => None,
            })
            .unwrap_or_else(|| panic!("{label} must be painted inside its viewport"))
    }
    fn settle(ctx: &egui::Context, model: &ShellModel, size: Vec2) -> egui::FullOutput {
        let mut last = None;
        for _ in 0..4 {
            last = Some(render(ctx, model, size, vec![]).1);
        }
        last.unwrap()
    }

    #[test]
    fn a_real_held_card_menu_press_cannot_close_after_switching_roots_and_back() {
        let ctx = egui::Context::default();
        let mut model = ShellModel::default();
        let size = Vec2::new(360.0, 720.0);
        model.add_window(WindowId(1), "Unsaved editor".into(), "editor".into());
        model.apply(Command::Menu(Action::ToggleActivity));
        let pos = position(&settle(&ctx, &model, size), "Close card");
        assert!(
            render(
                &ctx,
                &model,
                size,
                vec![Event::PointerMoved(pos), button(pos, true)]
            )
            .0
            .is_empty()
        );
        model.apply(Command::Menu(Action::ToggleDevice));
        render(&ctx, &model, size, vec![]);
        model.apply(Command::Menu(Action::ToggleActivity));
        settle(&ctx, &model, size);
        let commands = render(&ctx, &model, size, vec![button(pos, false)]).0;
        assert!(
            !commands
                .iter()
                .any(|c| matches!(c, Command::Menu(Action::Choose { .. }))),
            "{commands:?}"
        );
        assert!(!model.cards[0].closing);
        render(
            &ctx,
            &model,
            size,
            vec![Event::PointerMoved(pos), button(pos, true)],
        );
        let commands = render(&ctx, &model, size, vec![button(pos, false)]).0;
        assert_eq!(
            commands,
            vec![Command::Menu(Action::Choose {
                revision: model.menus.revision,
                target: Target::CloseCard(WindowId(1))
            })]
        );
    }

    #[test]
    fn outside_contact_dismisses_once_without_underlying_card_or_launcher_action() {
        let ctx = egui::Context::default();
        let mut model = ShellModel::default();
        let size = Vec2::new(360.0, 720.0);
        model.add_window(WindowId(1), "App".into(), "app".into());
        model.apply(Command::Overview);
        model.apply(Command::Menu(Action::ToggleActivity));
        settle(&ctx, &model, size);
        let pos = Pos2::new(320.0, 400.0);
        assert!(
            render(
                &ctx,
                &model,
                size,
                vec![Event::PointerMoved(pos), button(pos, true)]
            )
            .0
            .is_empty()
        );
        let commands = render(&ctx, &model, size, vec![button(pos, false)]).0;
        assert_eq!(commands, vec![Command::Menu(Action::Dismiss)]);
        for c in commands {
            model.apply(c);
        }
        assert_eq!(model.view, View::Overview);
        assert!(render(&ctx, &model, size, vec![]).0.is_empty());
    }

    #[test]
    fn opening_or_repainting_device_menu_never_changes_brightness_even_at_zero() {
        for size in [Vec2::new(360.0, 720.0), Vec2::new(720.0, 360.0)] {
            for observed in [0, 30, 100] {
                let ctx = egui::Context::default();
                let mut model = ShellModel::default();
                model.date_label = "Thursday, October 29".into();
                model.power.enabled = true;
                model.power.brightness.can_set = true;
                model.power.brightness.maximum = 100;
                model.power.brightness.actual = Some(observed);
                model.apply(Command::Menu(Action::ToggleDevice));
                for frame in 0..8 {
                    let (commands, output) = render(&ctx, &model, size, vec![]);
                    assert!(commands.is_empty(), "rendering emitted {commands:?}");
                    if frame == 7 {
                        position(&output, "Wi-Fi");
                    }
                    assert_eq!(model.power.brightness.actual, Some(observed));
                }
            }
        }
    }

    #[test]
    fn brightness_drag_commits_once_on_release_and_a_new_service_snapshot_retires_it() {
        for replace in [false, true] {
            let ctx = egui::Context::default();
            let mut model = ShellModel::default();
            let size = Vec2::new(360.0, 720.0);
            model.power.enabled = true;
            model.power.generation = 4;
            model.power.brightness.maximum = 100;
            model.power.brightness.actual = Some(30);
            model.power.brightness.can_set = true;
            model.apply(Command::Menu(Action::ToggleDevice));
            let output = settle(&ctx, &model, size);
            let handle = output
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    egui::Shape::Circle(c)
                        if c.fill == Color32::from_rgb(194, 202, 185) && c.radius > 10.0 =>
                    {
                        Some(c.center)
                    }
                    _ => None,
                })
                .expect("the rendered brightness handle must be visible");
            assert!(
                render(
                    &ctx,
                    &model,
                    size,
                    vec![Event::PointerMoved(handle), button(handle, true)]
                )
                .0
                .is_empty()
            );
            let end = handle + Vec2::new(50.0, 0.0);
            assert!(
                render(&ctx, &model, size, vec![Event::PointerMoved(end)])
                    .0
                    .is_empty()
            );
            if replace {
                model.power.generation += 1;
                render(&ctx, &model, size, vec![]);
            }
            let commands = render(&ctx, &model, size, vec![button(end, false)]).0;
            if replace {
                assert!(commands.is_empty(), "{commands:?}");
            } else {
                assert!(
                    matches!(
                        commands.as_slice(),
                        [Command::Menu(Action::Choose {
                            revision: _,
                            target: Target::Brightness {
                                generation: 4,
                                percent: 31..=100
                            }
                        })]
                    ),
                    "{commands:?}"
                );
            }
            assert_eq!(
                model.power.brightness.actual,
                Some(30),
                "the UI cannot invent confirmation"
            );
            assert!(render(&ctx, &model, size, vec![]).0.is_empty());
        }
    }

    #[test]
    fn audio_awake_status_does_not_move_power_controls() {
        let ctx = egui::Context::default();
        let mut model = ShellModel::default();
        let size = Vec2::new(360.0, 720.0);
        model.power.enabled = true;
        model.power.brightness.maximum = 100;
        model.power.brightness.actual = Some(50);
        model.audio_inhibition.enabled = true;
        model.apply(Command::SystemMenuOpen(true));
        model.apply(Command::SystemPage(SystemPage::Power));
        let initial = position(&settle(&ctx, &model, size), "Brightness: 50%");
        for (active, held, error) in [
            (true, false, None),
            (true, true, None),
            (
                true,
                false,
                Some("Audio sleep coordination unavailable; reconnecting".to_owned()),
            ),
            (false, false, None),
        ] {
            model.audio_inhibition.active = active;
            model.audio_inhibition.held = held;
            model.audio_inhibition.error = error;
            assert_eq!(
                position(&settle(&ctx, &model, size), "Brightness: 50%"),
                initial,
                "Audio status must not move controls under a held contact"
            );
        }
    }

    #[test]
    fn automatic_sleep_controls_are_honest_and_emit_one_change_per_touch() {
        use tarot_core::session_idle::{Readiness, Settings};
        let ctx = egui::Context::default();
        let mut model = ShellModel::default();
        let size = Vec2::new(360.0, 1600.0);
        model.power.enabled = true;
        model.lock_available = true;
        model.display.idle_configurable = true;
        model.apply(Command::SystemMenuOpen(true));
        model.apply(Command::SystemPage(SystemPage::Power));
        let output = settle(&ctx, &model, size);
        position(&output, "Automatic sleep is not available in this session.");
        model.display.sleep_available = true;
        let output = settle(&ctx, &model, size);
        let toggle = position(&output, "Sleep after the screen turns off");
        let mut commands = render(&ctx, &model, size, vec![Event::PointerMoved(toggle)]).0;
        commands.extend(render(&ctx, &model, size, vec![button(toggle, true)]).0);
        commands.extend(render(&ctx, &model, size, vec![button(toggle, false)]).0);
        assert_eq!(
            commands,
            [Command::SleepSettings(Settings {
                automatic: true,
                ..Settings::default()
            })]
        );
        // The UI cannot invent the saved state: repaint before confirmation is quiet.
        assert!(render(&ctx, &model, size, vec![]).0.is_empty());
        model.display.sleep.automatic = true;
        model.display.sleep_manager_action = Some("ignore".into());
        model.display.sleep_readiness = Readiness::Disabled;
        let output = settle(&ctx, &model, size);
        position(&output, "The system is not configured to sleep when idle.");
        position(&output, "Also sleep on external power");
        model.display.sleep_manager_action = Some("suspend".into());
        model.display.sleep_readiness = Readiness::PowerUnknown;
        position(
            &settle(&ctx, &model, size),
            "Power source is unknown, so sleep waits.",
        );
        model.display.sleep_error = true;
        position(&settle(&ctx, &model, size), "Sleep status is unavailable.");
        model.display.idle_configurable = false;
        let output = settle(&ctx, &model, size);
        assert!(!output.shapes.iter().any(|s| matches!(&s.shape,
            egui::Shape::Text(t) if t.galley.job.text == "Automatic sleep")));
    }

    #[test]
    fn startup_choice_reflects_observed_state_and_emits_one_request() {
        use tarot_core::display::{BootDestination, BootSnapshot};
        let ctx = egui::Context::default();
        let mut model = ShellModel::default();
        let size = Vec2::new(360.0, 1800.0);
        model.power.enabled = true;
        model.lock_available = true;
        model.display.idle_configurable = true;
        model.apply(Command::SystemMenuOpen(true));
        model.apply(Command::SystemPage(SystemPage::Power));
        let output = settle(&ctx, &model, size);
        assert!(!output.shapes.iter().any(|s| matches!(&s.shape,
            egui::Shape::Text(t) if t.galley.job.text == "At startup")));
        model.display.boot = BootSnapshot {
            available: true,
            current: Some(BootDestination::Greeter),
            pending: None,
            error: None,
        };
        let output = settle(&ctx, &model, size);
        let tarot = position(&output, "Start Tarot, locked");
        let mut commands = render(&ctx, &model, size, vec![Event::PointerMoved(tarot)]).0;
        commands.extend(render(&ctx, &model, size, vec![button(tarot, true)]).0);
        commands.extend(render(&ctx, &model, size, vec![button(tarot, false)]).0);
        assert_eq!(commands, [Command::BootDestination(BootDestination::Tarot)]);
        for command in commands {
            model.apply(command);
        }
        let output = settle(&ctx, &model, size);
        position(&output, "Waiting for administrator authentication…");
        // While pending, further touches cannot queue another change.
        let greeter = position(&output, "Show the login screen");
        let mut commands = render(&ctx, &model, size, vec![Event::PointerMoved(greeter)]).0;
        commands.extend(render(&ctx, &model, size, vec![button(greeter, true)]).0);
        commands.extend(render(&ctx, &model, size, vec![button(greeter, false)]).0);
        assert!(commands.is_empty(), "{commands:?}");
        model.display.boot.pending = None;
        model.display.boot.error = Some("Not changed: authorization was not given".into());
        position(
            &settle(&ctx, &model, size),
            "Not changed: authorization was not given",
        );
    }

    #[test]
    fn keep_android_ready_is_offered_only_with_waydroid_and_emits_one_change_per_touch() {
        let ctx = egui::Context::default();
        let mut model = ShellModel::default();
        let size = Vec2::new(360.0, 720.0);
        let painted = |output: &egui::FullOutput, label: &str| {
            output
                .shapes
                .iter()
                .any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.job.text == label))
        };
        let tap = |model: &ShellModel, label: &str| {
            let target = position(&settle(&ctx, model, size), label);
            let mut commands = render(&ctx, model, size, vec![Event::PointerMoved(target)]).0;
            commands.extend(render(&ctx, model, size, vec![button(target, true)]).0);
            commands.extend(render(&ctx, model, size, vec![button(target, false)]).0);
            commands
        };
        model.apply(Command::Menu(Action::ToggleDevice));
        assert!(!painted(&settle(&ctx, &model, size), "Android apps"));
        model.android.available = true;
        model.menus.invalidate();
        for command in tap(&model, "Android apps") {
            model.apply(command);
        }
        assert_eq!(model.system_page, SystemPage::Android);
        let output = settle(&ctx, &model, size);
        position(
            &output,
            "Starts Android in the background after you log in, so Android apps open \
             quickly. Uses about 1.4 GB of memory.",
        );
        let commands = tap(&model, "Keep Android ready");
        assert_eq!(commands, [Command::KeepAndroidReady(true)]);
        // The UI cannot invent the saved state: repaint before it applies is quiet.
        assert!(render(&ctx, &model, size, vec![]).0.is_empty());
        for command in commands {
            model.apply(command);
        }
        assert!(model.android.keep_ready);
        assert_eq!(
            tap(&model, "Keep Android ready"),
            [Command::KeepAndroidReady(false)]
        );
        model.android.settings_available = true;
        model.android.settings_error = Some("disk full".into());
        position(
            &settle(&ctx, &model, size),
            "Settings could not be saved. Changes apply until logout.",
        );
        // Back returns to the device menu, which still offers the page.
        model.apply(Command::Menu(Action::Back));
        assert_eq!(model.system_page, SystemPage::Device);
        position(&settle(&ctx, &model, size), "Android apps");
    }

    #[test]
    fn installed_android_apps_are_removed_in_two_touches() {
        use tarot_core::android::AppAction;
        let ctx = egui::Context::default();
        let size = Vec2::new(360.0, 720.0);
        let mut model = ShellModel::default();
        let id = "android.org.example.notes.desktop".to_owned();
        model.set_applications(vec![tarot_core::Application {
            id: id.clone(),
            name: "Notes".into(),
            description: String::new(),
            icon: None,
            keywords: Vec::new(),
            unavailable: None,
        }]);
        model.apply(Command::Menu(Action::ToggleDevice));
        let tap = |model: &mut ShellModel, label: &str| {
            let target = position(&settle(&ctx, model, size), label);
            let mut commands = render(&ctx, model, size, vec![Event::PointerMoved(target)]).0;
            commands.extend(render(&ctx, model, size, vec![button(target, true)]).0);
            commands.extend(render(&ctx, model, size, vec![button(target, false)]).0);
            for command in commands.clone() {
                model.apply(command);
            }
            commands
        };
        // Offered without Waydroid, and then without its switch.
        tap(&mut model, "Android apps");
        assert_eq!(model.system_page, SystemPage::Android);
        tap(&mut model, "Remove Notes…");
        position(
            &settle(&ctx, &model, size),
            "Remove Notes and everything saved in it?",
        );
        tap(&mut model, "Keep Notes");
        assert_eq!(model.android.removing, None);
        tap(&mut model, "Remove Notes…");
        assert_eq!(
            tap(&mut model, "Remove Notes"),
            [Command::AndroidApp(AppAction::ConfirmRemove(id))]
        );
        model.set_applications(Vec::new());
        position(
            &settle(&ctx, &model, size),
            "No Android apps are installed. Open an .apk file to install one.",
        );
    }

    #[test]
    fn one_sleep_switch_turns_on_the_setting_and_the_system_policy() {
        use tarot_core::{display::SleepPolicySnapshot, session_idle::Settings};
        let ctx = egui::Context::default();
        let mut model = ShellModel::default();
        let size = Vec2::new(360.0, 1800.0);
        model.power.enabled = true;
        model.lock_available = true;
        model.display.idle_configurable = true;
        model.display.sleep_available = true;
        model.apply(Command::SystemMenuOpen(true));
        model.apply(Command::SystemPage(SystemPage::Power));
        let policy = |enabled, package| SleepPolicySnapshot {
            available: true,
            enabled: Some(enabled),
            package,
            ..Default::default()
        };
        let tap = |model: &ShellModel| {
            let label = "Sleep after the screen turns off";
            let target = position(&settle(&ctx, model, size), label);
            let mut commands = render(&ctx, model, size, vec![Event::PointerMoved(target)]).0;
            commands.extend(render(&ctx, model, size, vec![button(target, true)]).0);
            commands.extend(render(&ctx, model, size, vec![button(target, false)]).0);
            commands
        };
        let saved = |automatic| {
            Command::SleepSettings(Settings {
                automatic,
                ..Settings::default()
            })
        };
        model.display.sleep_policy = policy(false, false);
        let commands = tap(&model);
        assert_eq!(commands, [Command::SleepPolicy(true), saved(true)]);
        for command in commands {
            model.apply(command);
        }
        model.display.sleep.automatic = true;
        position(
            &settle(&ctx, &model, size),
            "Waiting for administrator authentication…",
        );
        assert!(
            tap(&model).is_empty(),
            "a pending change cannot queue another"
        );
        // Declined: the setting alone puts nothing to sleep, so the switch is off
        // again, and the next touch asks once more.
        model.display.sleep_policy = policy(false, false);
        assert_eq!(tap(&model), [Command::SleepPolicy(true)]);
        model.display.sleep_policy = policy(true, false);
        model.display.sleep_policy.restart_required = true;
        position(
            &settle(&ctx, &model, size),
            "Restart the phone to finish turning this on.",
        );
        assert_eq!(tap(&model), [saved(false)], "off needs no administrator");
        // The package's policy is on already and is not changed here.
        model.display.sleep.automatic = false;
        model.display.sleep_policy = policy(true, true);
        assert_eq!(tap(&model), [saved(true)]);
    }

    #[test]
    fn sound_scroll_survives_service_updates_while_held_route_choices_retire() {
        use tarot_core::audio::{Availability, Output, Port, UiAction};
        for feedback_update in [false, true] {
            let ctx = egui::Context::default();
            let mut model = ShellModel::default();
            let size = Vec2::new(360.0, 720.0);
            model.audio.available = true;
            model.audio.enabled = true;
            model.audio.outputs = (0..10)
                .map(|i| Output {
                    id: i + 1,
                    label: format!("Output{i}"),
                    percent: 50,
                    muted: false,
                    default: true,
                    ports: if i == 9 {
                        vec![Port {
                            id: 900,
                            label: "Tail route".into(),
                            active: false,
                            available: Availability::Unknown,
                        }]
                    } else {
                        vec![]
                    },
                })
                .collect();
            model.apply(Command::Menu(Action::ToggleDevice));
            model.apply(Command::SystemPage(SystemPage::Audio));
            settle(&ctx, &model, size);
            render(
                &ctx,
                &model,
                size,
                vec![
                    Event::PointerMoved(Pos2::new(180.0, 500.0)),
                    Event::MouseWheel {
                        unit: egui::MouseWheelUnit::Point,
                        delta: Vec2::new(0.0, -6000.0),
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
            );
            // Wheel scrolling animates; wait until the route stops moving.
            let mut output = settle(&ctx, &model, size);
            let mut target = position(&output, "Tail route");
            for _ in 0..300 {
                output = render(&ctx, &model, size, vec![]).1;
                let next = position(&output, "Tail route");
                if next == target {
                    break;
                }
                target = next;
            }
            assert!(
                render(
                    &ctx,
                    &model,
                    size,
                    vec![Event::PointerMoved(target), button(target, true)]
                )
                .0
                .is_empty()
            );
            if feedback_update {
                model.feedback.generation += 1;
            } else {
                model.audio.generation += 1;
            }
            let output = render(&ctx, &model, size, vec![]).1;
            assert_eq!(
                position(&output, "Tail route"),
                target,
                "service updates must preserve scroll position"
            );
            assert!(
                render(&ctx, &model, size, vec![button(target, false)])
                    .0
                    .is_empty(),
                "old held choice must retire"
            );
            render(&ctx, &model, size, vec![button(target, true)]);
            assert_eq!(
                render(&ctx, &model, size, vec![button(target, false)]).0,
                vec![Command::Audio(UiAction::OutputPort {
                    output: 10,
                    port: 900
                })]
            );
        }
    }

    #[test]
    fn menu_label_drags_do_not_select_text_and_text_edits_keep_their_selection() {
        for emulate_old_selectable_labels in [true, false] {
            let ctx = egui::Context::default();
            let mut model = ShellModel::default();
            model.apply(Command::SystemMenuOpen(true));
            let mut text = "editable entry".to_owned();
            let mut draw = |events: Vec<Event>| {
                crate::prepare_pointer_input(&ctx, &events);
                let mut label = Rect::NOTHING;
                let mut entry = Rect::NOTHING;
                let output = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(360.0, 720.0))),
                        focused: true,
                        events,
                        ..Default::default()
                    },
                    |ctx| {
                        let mut commands = Vec::new();
                        panel(
                            ctx,
                            &model,
                            Layout {
                                width: 360.0,
                                height: 720.0,
                                notification_height: 0.0,
                                keyboard_height: 0.0,
                            },
                            &mut commands,
                            |ui, _| {
                                if emulate_old_selectable_labels {
                                    ui.style_mut().interaction.selectable_labels = true;
                                }
                                label = ui.label("A plain explanation label for scrolling").rect;
                                entry = ui.text_edit_singleline(&mut text).rect;
                            },
                        );
                    },
                );
                (output, label, entry)
            };
            for _ in 0..4 {
                draw(vec![]);
            }
            let (_, label, _) = draw(vec![]);
            let start = label.left_top() + Vec2::new(3.0, 8.0);
            draw(vec![Event::PointerMoved(start), button(start, true)]);
            for step in 1..=10 {
                draw(vec![Event::PointerMoved(
                    start + Vec2::new(step as f32 * 10.0, 0.0),
                )]);
            }
            draw(vec![button(start + Vec2::new(100.0, 0.0), false)]);
            let selected = ctx
                .plugin_or_default::<egui::text_selection::LabelSelectionState>()
                .lock()
                .has_selection();
            assert_eq!(
                selected, emulate_old_selectable_labels,
                "fixture reproduces the original label selection"
            );
            assert!(
                ctx.style().interaction.selectable_labels,
                "menu scope cannot change app/context defaults"
            );
            if !emulate_old_selectable_labels {
                let (_, _, entry) = draw(vec![]);
                let point = entry.center();
                draw(vec![Event::PointerMoved(point), button(point, true)]);
                draw(vec![button(point, false)]);
                draw(vec![Event::Key {
                    key: egui::Key::A,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers {
                        ctrl: true,
                        command: true,
                        ..Default::default()
                    },
                }]);
                let copied = draw(vec![Event::Copy]).0;
                assert!(
                    copied.platform_output.commands.iter().any(
                        |c| matches!(c,egui::OutputCommand::CopyText(t) if t=="editable entry")
                    ),
                    "TextEdit selection/copy must remain available"
                );
            }
        }
    }

    #[test]
    fn audio_modes_work_without_endpoints_and_reject_unavailable_or_pending_choices() {
        use tarot_core::audio::{Card, CardProfile, UiAction};
        let ctx = egui::Context::default();
        let mut model = ShellModel::default();
        let size = Vec2::new(360.0, 720.0);
        model.audio.enabled = true;
        model.audio.available = true;
        model.audio.cards = vec![Card {
            id: 30,
            label: "Built-in audio".into(),
            profiles: vec![
                CardProfile {
                    id: 31,
                    label: "Missing mode".into(),
                    available: false,
                    active: false,
                    outputs: 1,
                    inputs: 1,
                },
                CardProfile {
                    id: 32,
                    label: "Off".into(),
                    available: true,
                    active: true,
                    outputs: 0,
                    inputs: 0,
                },
                CardProfile {
                    id: 33,
                    label: "Playback".into(),
                    available: true,
                    active: false,
                    outputs: 1,
                    inputs: 0,
                },
            ],
        }];
        model.apply(Command::SystemMenuOpen(true));
        model.apply(Command::SystemPage(SystemPage::Audio));
        let header = position(&settle(&ctx, &model, size), "Audio device modes");
        render(
            &ctx,
            &model,
            size,
            vec![Event::PointerMoved(header), button(header, true)],
        );
        render(&ctx, &model, size, vec![button(header, false)]);
        for _ in 0..30 {
            render(&ctx, &model, size, vec![]);
        }
        render(
            &ctx,
            &model,
            size,
            vec![
                Event::PointerMoved(Pos2::new(180.0, 550.0)),
                Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: Vec2::new(0.0, -6000.0),
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        );
        let mut output = settle(&ctx, &model, size);
        for _ in 0..30 {
            output = render(&ctx, &model, size, vec![]).1;
        }
        let unavailable = position(&output, "Missing mode · Unavailable");
        render(
            &ctx,
            &model,
            size,
            vec![Event::PointerMoved(unavailable), button(unavailable, true)],
        );
        assert!(
            render(&ctx, &model, size, vec![button(unavailable, false)])
                .0
                .is_empty()
        );
        let active = position(&settle(&ctx, &model, size), "Off");
        render(
            &ctx,
            &model,
            size,
            vec![Event::PointerMoved(active), button(active, true)],
        );
        assert!(
            render(&ctx, &model, size, vec![button(active, false)])
                .0
                .is_empty(),
            "the active mode stays chosen"
        );
        let target = position(&settle(&ctx, &model, size), "Playback");
        render(
            &ctx,
            &model,
            size,
            vec![Event::PointerMoved(target), button(target, true)],
        );
        model.audio.generation += 1;
        render(&ctx, &model, size, vec![]);
        assert!(
            render(&ctx, &model, size, vec![button(target, false)])
                .0
                .is_empty(),
            "a held mode choice must retire when service state changes"
        );
        render(&ctx, &model, size, vec![button(target, true)]);
        assert_eq!(
            render(&ctx, &model, size, vec![button(target, false)]).0,
            vec![Command::Audio(UiAction::CardProfile {
                card: 30,
                profile: 33
            })]
        );
        model.audio.pending = Some(UiAction::CardProfile {
            card: 30,
            profile: 33,
        });
        let target = position(&settle(&ctx, &model, size), "Playback");
        render(
            &ctx,
            &model,
            size,
            vec![Event::PointerMoved(target), button(target, true)],
        );
        assert!(
            render(&ctx, &model, size, vec![button(target, false)])
                .0
                .is_empty()
        );
    }

    #[test]
    fn detail_page_back_is_reachable_by_tab_and_enter() {
        let ctx = egui::Context::default();
        let mut model = ShellModel::default();
        let size = Vec2::new(360.0, 720.0);
        model.apply(Command::Menu(Action::ToggleDevice));
        model.apply(Command::SystemPage(SystemPage::Power));
        let back = position(&settle(&ctx, &model, size), "Back");
        let key = |key, pressed| Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        let mut reached = false;
        for count in 1..=16 {
            render(&ctx, &model, size, vec![key(egui::Key::Tab, true)]);
            render(&ctx, &model, size, vec![key(egui::Key::Tab, false)]);
            if ctx
                .memory(|m| m.focused())
                .and_then(|id| ctx.read_response(id))
                .is_some_and(|r| {
                    r.rect.contains(back) && r.rect.width() <= 100.0 && r.rect.height() <= 60.0
                })
            {
                eprintln!("Back reached after {count} Tab presses");
                reached = true;
                break;
            }
        }
        assert!(reached, "Back must participate in keyboard focus traversal");
        assert_eq!(
            render(&ctx, &model, size, vec![key(egui::Key::Enter, true)]).0,
            vec![Command::Menu(Action::Back)]
        );
    }

    #[test]
    fn selected_page_has_a_painted_vector_mark_next_to_its_actual_row() {
        let ctx = egui::Context::default();
        let mut model = ShellModel::default();
        model.apply(Command::Launcher);
        model.apply(Command::Menu(Action::ToggleActivity));
        model.apply(Command::Menu(Action::Choose {
            revision: model.menus.revision,
            target: Target::Pages,
        }));
        let output = settle(&ctx, &model, Vec2::new(360.0, 720.0));
        let row = output
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Text(t)
                    if t.galley.job.text == "Applications"
                        && t.pos.y > 90.0
                        && s.clip_rect.right() <= 240.0 =>
                {
                    Some(t.pos + t.galley.size() * 0.5)
                }
                _ => None,
            })
            .expect("the selected page row must be visible");
        assert!(
            output.shapes.iter().any(|s| match &s.shape {
                egui::Shape::Path(p) if p.points.len() == 3 => {
                    let [a, b, c] = p.points.as_slice() else {
                        return false;
                    };
                    a.x < b.x
                        && b.x < c.x
                        && a.y < b.y
                        && c.y < b.y
                        && (b.y - row.y).abs() < 10.0
                        && c.x < 40.0
                        && p.stroke.width >= 1.5
                }
                _ => false,
            }),
            "selection must be drawn rather than relying on a missing font glyph; row={row:?}, paths={:?}",
            output
                .shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    egui::Shape::Path(p) => Some((&p.points, p.stroke.width)),
                    _ => None,
                })
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn landscape_page_actions_keep_back_pinned_while_long_titles_and_rows_scroll() {
        let ctx = egui::Context::default();
        let mut model = ShellModel::default();
        let size = Vec2::new(720.0, 360.0);
        let name = "A deliberately long launcher page title that must stay bounded";
        model
            .launcher
            .settings
            .edit(tarot_core::launcher::Edit::Create(name.into()), &[])
            .unwrap();
        let page = model.launcher.settings.pages.last().unwrap().id;
        model.apply(Command::Launcher);
        model.apply(Command::Menu(Action::ToggleActivity));
        model.apply(Command::Menu(Action::Choose {
            revision: model.menus.revision,
            target: Target::Pages,
        }));
        model.apply(Command::Menu(Action::Choose {
            revision: model.menus.revision,
            target: Target::PageActions(page),
        }));
        let back = position(&settle(&ctx, &model, size), "Back");
        render(
            &ctx,
            &model,
            size,
            vec![
                Event::PointerMoved(Pos2::new(120.0, 190.0)),
                Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: Vec2::new(0.0, -1200.0),
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        );
        let mut last = None;
        for _ in 0..30 {
            last = Some(render(&ctx, &model, size, vec![]).1);
        }
        let output = last.unwrap();
        assert_eq!(position(&output, "Back"), back);
        assert!(position(&output, "Remove page").y < size.y - Layout::GESTURE);
        render(
            &ctx,
            &model,
            size,
            vec![Event::PointerMoved(back), button(back, true)],
        );
        assert_eq!(
            render(&ctx, &model, size, vec![button(back, false)]).0,
            vec![Command::Menu(Action::Back)]
        );
    }

    #[test]
    fn landscape_credentials_scroll_to_real_controls_above_the_keyboard() {
        use tarot_core::network::{Input, InputTarget, PasswordKind, Secret};
        let ctx = egui::Context::default();
        let mut model = ShellModel::default();
        model.apply(Command::Launcher);
        model.apply(Command::JustType(tarot_core::search::Action::Open));
        model.apply(Command::SearchApplications("retained query".into()));
        model.apply(Command::SystemPage(SystemPage::Wifi));
        model.apply(Command::SystemMenuOpen(true));
        model.network_input = Some(Input {
            target: InputTarget::New(1),
            label: "A long network name for a constrained credential form".into(),
            kind: PasswordKind::Psk,
            password: Secret::new("fixture-only".into()),
            remember: true,
            keyboard: true,
        });
        let layout = Layout {
            width: 720.0,
            height: 360.0,
            notification_height: 0.0,
            keyboard_height: 160.0,
        };
        let frame = |events: Vec<Event>| {
            crate::prepare_pointer_input(&ctx, &events);
            let mut commands = vec![];
            let output = ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(720.0, 360.0))),
                    events,
                    focused: true,
                    ..Default::default()
                },
                |ctx| commands = crate::show(ctx, &model, layout),
            );
            (commands, output)
        };
        for _ in 0..4 {
            frame(vec![]);
        }
        frame(vec![
            Event::PointerMoved(Pos2::new(500.0, 110.0)),
            Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: Vec2::new(0.0, -1200.0),
                modifiers: egui::Modifiers::NONE,
            },
        ]);
        let mut last = None;
        for _ in 0..30 {
            last = Some(frame(vec![]).1);
        }
        let output = last.unwrap();
        let cancel = position(&output, "Cancel");
        let connect = position(&output, "Connect");
        assert!(cancel.y < layout.keyboard().y && connect.y < layout.keyboard().y);
        assert!(
            frame(vec![Event::PointerMoved(cancel), button(cancel, true)])
                .0
                .is_empty()
        );
        assert_eq!(
            frame(vec![button(cancel, false)]).0,
            vec![Command::CredentialCancel]
        );
        assert_eq!(model.launcher_query, "retained query");
        assert_eq!(
            model.network_input.as_ref().unwrap().password.expose(),
            "fixture-only"
        );
    }
}
