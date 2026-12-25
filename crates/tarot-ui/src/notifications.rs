//! Non-modal notification well, retained source rail and live actions.
use crate::access;
use egui::{Color32, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2, accesskit::Live};
use tarot_core::{
    Command, Layout, ShellModel,
    notifications::{Notification, Surface, UiAction},
};

/// A sideways swipe, as in packet 05/06 (no dismiss buttons): returns the
/// row's current offset, whether it was tapped, and whether a swipe past 35% of
/// its width was released.
fn swipe(
    ui: &egui::Ui,
    rect: Rect,
    id: egui::Id,
    describe: impl Fn(&egui::Response),
) -> (f32, bool, bool) {
    // `Context::run` may repeat a pass, and the compositor keeps only the
    // final pass's commands; input events reach the first pass alone. Decide
    // once per frame and repeat that decision in later passes.
    let decided = id.with("decision");
    let frame = ui.ctx().cumulative_frame_nr();
    if ui.ctx().current_pass_index() > 0
        && let Some((at, decision)) = ui
            .ctx()
            .data(|d| d.get_temp::<(u64, (f32, bool, bool))>(decided))
        && at == frame
    {
        describe(&ui.interact(rect, id, Sense::click()));
        return decision;
    }
    let response = ui.interact(rect, id, Sense::click());
    describe(&response);
    let decision = swipe_events(ui, rect, id, &response);
    ui.ctx()
        .data_mut(|d| d.insert_temp(decided, (frame, decision)));
    decision
}

fn swipe_events(
    ui: &egui::Ui,
    rect: Rect,
    id: egui::Id,
    response: &egui::Response,
) -> (f32, bool, bool) {
    // Only clicks are sensed here, so a vertical drag still scrolls the
    // dashboard. The swipe is read from the frame's own press and release
    // events, which carry their positions: on the phone a whole touch swipe,
    // press included, can arrive in a single frame. A cancelled pointer is
    // released far off screen and never counts.
    let (buttons, latest, down) = ui.input(|i| {
        let buttons: Vec<(bool, Pos2)> = i
            .events
            .iter()
            .filter_map(|e| match e {
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    ..
                } => Some((*pressed, *pos)),
                _ => None,
            })
            .collect();
        (buttons, i.pointer.latest_pos(), i.pointer.primary_down())
    });
    let horizontal = |from: Pos2, to: Pos2| {
        let delta = to - from;
        (delta.x.abs() > 12.0 && delta.x.abs() > delta.y.abs() * 1.5).then_some(delta.x)
    };
    let mut origin = ui.ctx().data(|d| d.get_temp::<Pos2>(id));
    let (mut moved, mut dismissed) = (false, false);
    for (pressed, pos) in buttons {
        if pressed {
            origin = rect.contains(pos).then_some(pos);
        } else if let Some(start) = origin.take()
            && pos.x > -1000.0
            && pos.y > -1000.0
            && let Some(dx) = horizontal(start, pos)
        {
            moved = true;
            dismissed = dx.abs() > rect.width() * 0.35;
        }
    }
    let offset = match (origin, latest) {
        (Some(start), Some(at)) if down => horizontal(start, at).unwrap_or(0.0),
        _ => 0.0,
    };
    ui.ctx().data_mut(|d| match origin {
        Some(start) => d.insert_temp(id, start),
        None => d.remove::<Pos2>(id),
    });
    (
        offset,
        response.clicked() && !moved && offset == 0.0,
        dismissed,
    )
}

/// Packet 06's dashboard row: a dark vertical gradient with a hairline below.
fn row_material(rect: Rect) -> egui::Shape {
    let mut mesh = egui::Mesh::default();
    let [top, bottom] = crate::theme::roles().notice_row;
    mesh.colored_vertex(rect.left_top(), top);
    mesh.colored_vertex(rect.right_top(), top);
    mesh.colored_vertex(rect.right_bottom(), bottom);
    mesh.colored_vertex(rect.left_bottom(), bottom);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    egui::Shape::Vec(vec![
        egui::Shape::mesh(mesh),
        egui::Shape::line_segment(
            [rect.left_bottom(), rect.right_bottom()],
            Stroke::new(1.0_f32, Color32::from_black_alpha(170)),
        ),
    ])
}

pub(crate) fn entry(
    ui: &mut egui::Ui,
    model: &ShellModel,
    rect: Rect,
    commands: &mut Vec<Command>,
) {
    let count = model.notifications.items.len();
    let response = ui
        .put(
            rect,
            egui::Button::new(if count == 0 {
                String::new()
            } else {
                count.to_string()
            })
            .frame(false),
        )
        .on_hover_text("Open notification dashboard");
    response.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::WidgetType::Button,
            response.enabled(),
            format!("Notifications, {count} retained"),
        )
    });
    let center = Pos2::new(
        if count == 0 {
            rect.center().x
        } else {
            rect.left() + 18.0
        },
        rect.center().y,
    );
    crate::menu::glyph::paint(
        ui.painter(),
        center,
        crate::menu::glyph::Glyph::Notifications,
        crate::theme::roles().text,
    );
    if response.clicked() {
        commands.push(Command::NotificationsOpen(!model.notifications_open));
    }
}

fn action(commands: &mut Vec<Command>, value: UiAction) {
    commands.push(Command::Notification(value));
}

fn button(ui: &mut egui::Ui, text: &str) -> egui::Response {
    ui.add_sized([ui.available_width(), 48.0], egui::Button::new(text))
}

fn neutral_icon(ui: &egui::Ui, rect: Rect, count: usize) {
    let icon = Rect::from_center_size(rect.center(), Vec2::splat(26.0));
    ui.painter().rect(
        icon,
        6.0,
        crate::theme::roles().source,
        Stroke::new(1.0_f32, crate::theme::roles().source_edge),
        StrokeKind::Inside,
    );
    for x in [-6.0, 0.0, 6.0] {
        ui.painter().circle_filled(
            icon.center() + Vec2::new(x, 0.0),
            1.6,
            crate::theme::roles().bright,
        );
    }
    if count > 1 {
        let center = Pos2::new(icon.right(), icon.top());
        ui.painter()
            .circle_filled(center, 9.0, crate::theme::roles().badge);
        ui.painter().text(
            center,
            egui::Align2::CENTER_CENTER,
            count.to_string(),
            crate::theme::bold(ui.ctx(), 10.0),
            crate::theme::roles().bright,
        );
    }
}

fn rail(ui: &mut egui::Ui, model: &ShellModel, commands: &mut Vec<Command>) {
    let mut groups: Vec<(&Notification, usize)> = Vec::new();
    for item in &model.notifications.items {
        if let Some(group) = groups.iter_mut().find(|(n, _)| n.source == item.source) {
            group.1 += 1;
        } else {
            groups.push((item, 1));
        }
    }
    let capacity = (ui.available_width() / 48.0).floor().max(1.0) as usize;
    let overflow = groups.len() > capacity;
    let shown = groups
        .len()
        .min(capacity.saturating_sub(usize::from(overflow)));
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        if overflow {
            let label = format!("+{}", groups.len() - shown);
            let more = ui
                .add_sized([48.0, 48.0], egui::Button::new(label).frame(false))
                .on_hover_text("More notification sources");
            access::name(
                &more,
                &format!("{} more notification sources", groups.len() - shown),
            );
            if more.clicked() {
                commands.push(Command::NotificationsOpen(true));
            }
        }
        for (item, count) in groups[..shown].iter().rev() {
            let (rect, _) = ui.allocate_exact_size(Vec2::splat(48.0), Sense::hover());
            neutral_icon(ui, rect, *count);
            let source = ui.interact(
                rect,
                ui.id().with(("notification-source", item.source)),
                Sense::click(),
            );
            let text = format!("{}: {} retained", item.app_name, count);
            source.widget_info(|| {
                egui::WidgetInfo::labeled(egui::WidgetType::Button, source.enabled(), &text)
            });
            if source.on_hover_text(text).clicked() {
                ui.ctx().data_mut(|d| {
                    d.insert_temp(egui::Id::new("notification_rail_selection"), item.source)
                });
                commands.push(Command::NotificationsOpen(true));
            }
        }
    });
}

fn settings(ui: &mut egui::Ui, model: &ShellModel, commands: &mut Vec<Command>, compact: bool) {
    let mut controls = |ui: &mut egui::Ui| {
        let mut dnd = model.notifications.dnd;
        let mut privacy = model.notifications.hide_previews;
        let dnd_changed = ui
            .add_enabled(
                model.notifications.settings_available,
                crate::controls::Toggle::new(&mut dnd, "Do not disturb"),
            )
            .changed();
        let privacy_changed = ui
            .add_enabled(
                model.notifications.settings_available,
                crate::controls::Toggle::new(&mut privacy, "Hide banner previews"),
            )
            .changed();
        if dnd_changed || privacy_changed {
            action(
                commands,
                UiAction::Settings {
                    dnd,
                    hide_previews: privacy,
                },
            );
        }
        if ui
            .add_enabled(
                !model.notifications.items.is_empty(),
                egui::Button::new("Clear all"),
            )
            .clicked()
        {
            action(commands, UiAction::Clear);
        }
    };
    ui.spacing_mut().interact_size.y = 48.0;
    if compact {
        ui.horizontal(&mut controls);
    } else {
        controls(ui);
    }
    for error in [
        &model.notifications.error,
        &model.notifications.settings_error,
    ]
    .into_iter()
    .flatten()
    {
        ui.colored_label(crate::theme::roles().error, error);
    }
    if !model.notifications.available {
        ui.label("Notifications unavailable");
    }
}

fn item(
    ui: &mut egui::Ui,
    item: &Notification,
    commands: &mut Vec<Command>,
    force_expand: bool,
) -> egui::Response {
    ui.push_id((item.id, item.revision), |ui| {
        let key = egui::Id::new("notification_expanded_entries");
        let expanded = force_expand
            || ui.ctx().data_mut(|d| {
                d.get_temp::<Vec<(u32, u64)>>(key)
                    .unwrap_or_default()
                    .contains(&(item.id, item.revision))
            });
        let background = ui.painter().add(egui::Shape::Noop);
        let frame = egui::Frame::new()
            .inner_margin(egui::Margin::symmetric(4, 4))
            .show(ui, |ui| {
                let width = ui.available_width();
                let height = crate::theme::grow(48.0);
                let (row, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
                let summary = if item.summary.is_empty() {
                    "Notification"
                } else {
                    &item.summary
                };
                let detail = if !item.live {
                    "Earlier notification"
                } else if item.orphaned {
                    "Application disconnected"
                } else if item.body.is_empty() {
                    &item.app_name
                } else {
                    &item.body
                };
                let (offset, opened, dismissed) =
                    swipe(ui, row, ui.id().with("swipe"), |response| {
                        response.widget_info(|| {
                            egui::WidgetInfo::labeled(
                                egui::WidgetType::Button,
                                response.enabled(),
                                format!("{}: {summary}", item.app_name),
                            )
                        });
                        access::describe(response, |node| {
                            node.set_description(detail);
                            node.set_expanded(expanded);
                        });
                    });
                let content = row.translate(Vec2::new(offset, 0.0));
                let fade = 1.0 - (offset.abs() / row.width()).min(1.0);
                let icon = Rect::from_min_size(content.min, Vec2::splat(44.0));
                neutral_icon(ui, icon, 1);
                let label =
                    Rect::from_min_max(Pos2::new(icon.right() + 4.0, row.top()), content.max);
                let mut painter = ui.painter().clone();
                painter.set_opacity(fade);
                let write = |down: f32, text: &str, font, color| {
                    let text = crate::theme::line(&painter, text, font, color, label.width());
                    let at = Pos2::new(label.left(), label.top() + crate::theme::grow(down));
                    painter.galley(at, text, color);
                };
                write(
                    2.0,
                    summary,
                    crate::theme::bold(ui.ctx(), 16.0),
                    crate::theme::roles().bright,
                );
                write(
                    24.0,
                    detail.lines().next().unwrap_or_default(),
                    egui::FontId::proportional(tarot_core::design::TYPE_SECONDARY),
                    crate::theme::roles().secondary,
                );
                if opened {
                    ui.ctx().data_mut(|d| {
                        let mut entries = d.get_temp::<Vec<(u32, u64)>>(key).unwrap_or_default();
                        entries.retain(|identity| *identity != (item.id, item.revision));
                        if !expanded && entries.len() < tarot_core::notifications::MAX_ENTRIES {
                            entries.push((item.id, item.revision));
                        }
                        d.insert_temp(key, entries);
                    });
                }
                if dismissed {
                    action(
                        commands,
                        UiAction::Dismiss {
                            id: item.id,
                            revision: item.revision,
                        },
                    );
                }
                if expanded {
                    if !item.body.is_empty() {
                        ui.label(&item.body);
                    }
                    // A non-gesture path for keyboards and accessibility.
                    if button(ui, "Dismiss").clicked() {
                        action(
                            commands,
                            UiAction::Dismiss {
                                id: item.id,
                                revision: item.revision,
                            },
                        );
                    }
                    ui.label(
                        egui::RichText::new(&item.app_name)
                            .small()
                            .color(crate::theme::roles().secondary),
                    );
                    if item.live && !item.orphaned {
                        for choice in &item.actions {
                            if button(
                                ui,
                                if choice.label.is_empty() {
                                    "Open"
                                } else {
                                    &choice.label
                                },
                            )
                            .clicked()
                            {
                                action(
                                    commands,
                                    UiAction::Invoke {
                                        id: item.id,
                                        revision: item.revision,
                                        key: choice.key.clone(),
                                    },
                                );
                            }
                        }
                    }
                }
            });
        ui.painter()
            .set(background, row_material(frame.response.rect));
        frame.response
    })
    .inner
}

fn compact_item(ui: &mut egui::Ui, entry: &Notification, commands: &mut Vec<Command>) {
    ui.push_id(("compact-notification", entry.id, entry.revision), |ui| {
        let live = entry.live && !entry.orphaned;
        let default = live && entry.actions.iter().any(|a| a.key == "default");
        if ui
            .add_enabled(
                default,
                egui::Button::new(&entry.summary).min_size(Vec2::new(180.0, 48.0)),
            )
            .clicked()
        {
            action(
                commands,
                UiAction::Invoke {
                    id: entry.id,
                    revision: entry.revision,
                    key: "default".into(),
                },
            );
        }
        if live {
            for choice in entry.actions.iter().filter(|a| a.key != "default") {
                if ui
                    .add_sized([100.0, 48.0], egui::Button::new(&choice.label))
                    .clicked()
                {
                    action(
                        commands,
                        UiAction::Invoke {
                            id: entry.id,
                            revision: entry.revision,
                            key: choice.key.clone(),
                        },
                    );
                }
            }
        }
        if ui
            .add_sized(
                [48.0, 48.0],
                crate::menu::glyph::GlyphButton::new(
                    crate::menu::glyph::Glyph::Close,
                    "Dismiss notification",
                ),
            )
            .on_hover_text("Dismiss notification")
            .clicked()
        {
            action(
                commands,
                UiAction::Dismiss {
                    id: entry.id,
                    revision: entry.revision,
                },
            );
        }
    });
}

/// The active MPRIS player, with only the controls it offers. A request stays
/// pending until the player's own state is reread.
fn now_playing(ui: &mut egui::Ui, model: &ShellModel, commands: &mut Vec<Command>) {
    use crate::menu::glyph::{Glyph, paint};
    use tarot_core::media::{Action, Control, Status};
    let media = &model.media;
    let Some(player) = media.active() else {
        return;
    };
    let background = ui.painter().add(egui::Shape::Noop);
    let frame = egui::Frame::new()
        .inner_margin(egui::Margin::symmetric(8, 6))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(
                egui::RichText::new(&player.identity)
                    .small()
                    .color(crate::theme::roles().secondary),
            );
            let title = if player.title.is_empty() {
                "Nothing playing"
            } else {
                &player.title
            };
            ui.add(
                egui::Label::new(
                    egui::RichText::new(title)
                        .font(crate::theme::bold(ui.ctx(), 16.0))
                        .color(crate::theme::roles().text),
                )
                .truncate(),
            );
            if !player.artist.is_empty() {
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(&player.artist)
                            .size(tarot_core::design::TYPE_SECONDARY)
                            .color(crate::theme::roles().secondary),
                    )
                    .truncate(),
                );
            }
            let playing = player.status == Status::Playing;
            ui.horizontal(|ui| {
                for (action, glyph, label, enabled) in [
                    (
                        Action::Previous,
                        Glyph::Previous,
                        "Previous",
                        player.can_go_previous,
                    ),
                    (
                        Action::PlayPause,
                        if playing { Glyph::Pause } else { Glyph::Play },
                        if playing { "Pause" } else { "Play" },
                        if playing {
                            player.can_pause
                        } else {
                            player.can_play
                        },
                    ),
                    (Action::Next, Glyph::Next, "Next", player.can_go_next),
                ] {
                    let enabled = enabled && media.pending.is_none() && media.available;
                    // Transport glyphs sit on the row, showing the pressed fill only
                    // while touched, like the packet's dashboard controls.
                    let response = ui
                        .add_enabled(
                            enabled,
                            egui::Button::new("")
                                .frame_when_inactive(false)
                                .min_size(egui::vec2(64.0, 48.0)),
                        )
                        .on_hover_text(label);
                    response.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, label)
                    });
                    let color = if enabled {
                        ui.visuals().text_color()
                    } else {
                        ui.visuals().weak_text_color()
                    };
                    paint(ui.painter(), response.rect.center(), glyph, color);
                    if response.clicked() {
                        commands.push(Command::Media(Control {
                            player: player.id,
                            generation: media.generation,
                            action,
                        }));
                    }
                }
            });
            if let Some(error) = &media.error {
                ui.colored_label(crate::theme::roles().error, error);
            }
        });
    ui.painter()
        .set(background, row_material(frame.response.rect));
    ui.add_space(4.0);
}

fn dashboard(ui: &mut egui::Ui, model: &ShellModel, layout: Layout, commands: &mut Vec<Command>) {
    let key = egui::Id::new("notification_settings");
    let mut show_settings = ui
        .ctx()
        .data_mut(|d| d.get_temp::<bool>(key).unwrap_or(false));
    let compact = layout.notification_well().height < 112.0;
    if compact {
        // Landscape with a keyboard retains a full-width row, without covering
        // either the app or keyboard. The strip entry can always close it.
        if show_settings {
            ui.horizontal(|ui| {
                if ui
                    .add_sized(
                        [48.0, 48.0],
                        crate::menu::glyph::GlyphButton::new(
                            crate::menu::glyph::Glyph::Back,
                            "Back to notifications",
                        ),
                    )
                    .clicked()
                {
                    show_settings = false;
                }
                egui::ScrollArea::horizontal()
                    .id_salt("notification_compact_settings")
                    .show(ui, |ui| settings(ui, model, commands, true));
            });
        } else {
            ui.horizontal(|ui| {
                if ui
                    .add_sized([80.0, 48.0], egui::Button::new("Settings"))
                    .clicked()
                {
                    show_settings = true;
                }
                egui::ScrollArea::horizontal()
                    .id_salt("notification_compact_entries")
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            if model.notifications.items.is_empty() {
                                ui.label("No notifications");
                            }
                            for entry in &model.notifications.items {
                                compact_item(ui, entry, commands);
                            }
                        });
                    });
            });
        }
    } else {
        let settings_width = crate::theme::grow(72.0);
        ui.horizontal(|ui| {
            ui.add_space(8.0);
            ui.allocate_ui_with_layout(
                Vec2::new(
                    (ui.available_width() - 60.0 - settings_width).max(1.0),
                    48.0,
                ),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(format!(
                                "Notifications · {}",
                                model.notifications.items.len()
                            ))
                            .font(crate::theme::bold(ui.ctx(), 17.0))
                            .color(crate::theme::roles().text),
                        )
                        .truncate(),
                    );
                },
            );
            if ui
                .add_sized(
                    [settings_width, 48.0],
                    egui::Button::new(if show_settings { "Back" } else { "Settings" }),
                )
                .clicked()
            {
                show_settings = !show_settings;
            }
            if ui
                .add_sized(
                    [48.0, 48.0],
                    crate::menu::glyph::GlyphButton::new(
                        crate::menu::glyph::Glyph::Close,
                        "Close dashboard",
                    ),
                )
                .on_hover_text("Close dashboard")
                .clicked()
            {
                commands.push(Command::NotificationsOpen(false));
            }
        });
        egui::ScrollArea::vertical()
            .id_salt(if show_settings {
                "notification_settings_scroll"
            } else {
                "notification_entries"
            })
            .max_height(ui.available_height())
            .show(ui, |ui| {
                if show_settings {
                    settings(ui, model, commands, false);
                } else {
                    now_playing(ui, model, commands);
                    if model.notifications.items.is_empty() {
                        ui.horizontal(|ui| {
                            ui.add_space(12.0);
                            ui.label(
                                egui::RichText::new("No notifications")
                                    .color(crate::theme::roles().secondary),
                            );
                        });
                    }
                    let rail_source = ui.ctx().data_mut(|d| {
                        d.get_temp::<u32>(egui::Id::new("notification_rail_selection"))
                    });
                    let mut scrolled_source = false;
                    for entry in &model.notifications.items {
                        let selected = model.just_type_active()
                            && model.search.selected.as_ref()
                                == Some(&tarot_core::search::Target::Notification {
                                    id: entry.id,
                                    revision: entry.revision,
                                });
                        let response = item(ui, entry, commands, selected);
                        if selected {
                            let key = egui::Id::new("just_type_notification_scroll");
                            let selection = (
                                model.search.revision,
                                model.search.selection_revision,
                                entry.id,
                                entry.revision,
                            );
                            if ui
                                .ctx()
                                .data_mut(|d| d.get_temp::<(u64, u64, u32, u64)>(key))
                                != Some(selection)
                            {
                                ui.scroll_to_rect(response.rect, Some(egui::Align::Min));
                                ui.ctx().data_mut(|d| d.insert_temp(key, selection));
                            }
                        } else if !scrolled_source && rail_source == Some(entry.source) {
                            ui.scroll_to_rect(response.rect, Some(egui::Align::Min));
                            scrolled_source = true;
                        }
                        ui.add_space(4.0);
                    }
                    if scrolled_source {
                        ui.ctx().data_mut(|d| {
                            d.remove::<u32>(egui::Id::new("notification_rail_selection"))
                        });
                    }
                }
            });
    }
    ui.ctx().data_mut(|d| d.insert_temp(key, show_settings));
}

fn banner(ui: &mut egui::Ui, model: &ShellModel, commands: &mut Vec<Command>) {
    let Some((id, revision)) = model.notifications.banner else {
        return;
    };
    let Some(entry) = model
        .notifications
        .items
        .iter()
        .find(|n| n.id == id && n.revision == revision)
    else {
        return;
    };
    // Replacement changes the actual widget identity even if pixels stay put.
    ui.push_id((id, revision), |ui| {
        let compact = ui.available_height() < 72.0;
        ui.horizontal(|ui| {
            // Packet 05: the source icon, then left-aligned text.
            let (icon, _) = ui.allocate_exact_size(Vec2::splat(44.0), Sense::hover());
            neutral_icon(ui, icon, 1);
            let width = ui.available_width().max(1.0);
            ui.vertical(|ui| {
                ui.set_max_width(width);
                if !compact {
                    ui.label(
                        egui::RichText::new(&entry.app_name)
                            .small()
                            .color(crate::theme::roles().secondary),
                    );
                }
                let label = if model.notifications.hide_previews {
                    "New notification"
                } else {
                    &entry.summary
                };
                let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 48.0), Sense::hover());
                // Swiping the banner aside hides it; it stays in the dashboard.
                let (offset, tapped, swiped) =
                    swipe(ui, rect, ui.id().with("banner_swipe"), |response| {
                        response.widget_info(|| {
                            egui::WidgetInfo::labeled(
                                egui::WidgetType::Button,
                                response.enabled(),
                                format!("{}: {label}", entry.app_name),
                            )
                        });
                        // Read aloud as it arrives, as it is shown.
                        access::describe(response, |node| node.set_live(Live::Polite));
                    });
                if swiped {
                    action(commands, UiAction::HideBanner { id, revision });
                }
                let mut painter = ui.painter().with_clip_rect(rect);
                painter.set_opacity(1.0 - (offset.abs() / rect.width()).min(1.0));
                let text = crate::theme::line(
                    &painter,
                    label,
                    egui::FontId::proportional(tarot_core::design::TYPE_SECONDARY),
                    crate::theme::roles().text,
                    rect.width(),
                );
                painter.galley(
                    Pos2::new(rect.left() + offset, rect.center().y - text.size().y / 2.0),
                    text,
                    crate::theme::roles().text,
                );
                if tapped {
                    if entry.actions.iter().any(|a| a.key == "default")
                        && !entry.orphaned
                        && entry.live
                    {
                        action(
                            commands,
                            UiAction::Invoke {
                                id,
                                revision,
                                key: "default".into(),
                            },
                        );
                    } else {
                        commands.push(Command::NotificationsOpen(true));
                    }
                }
            });
        });
    });
}

pub fn show(ctx: &egui::Context, model: &ShellModel, layout: Layout, commands: &mut Vec<Command>) {
    ctx.data_mut(|d| {
        let key = egui::Id::new("notification_expanded_entries");
        let mut entries = d.get_temp::<Vec<(u32, u64)>>(key).unwrap_or_default();
        entries.retain(|&(id, revision)| {
            model
                .notifications
                .items
                .iter()
                .any(|n| n.id == id && n.revision == revision)
        });
        d.insert_temp(key, entries);
    });
    let surface = tarot_core::notifications::surface(model);
    if surface != Surface::Dashboard {
        ctx.data_mut(|d| d.remove::<bool>(egui::Id::new("notification_settings")));
    }
    let well = layout.notification_well();
    if well.height <= 0.0 {
        return;
    }
    let rect = Rect::from_min_size(
        Pos2::new(well.x, well.y),
        Vec2::new(well.width, well.height),
    );
    egui::Area::new("notification_well".into())
        .order(egui::Order::Foreground)
        .fixed_pos(rect.min)
        .constrain(false)
        .movable(false)
        .fade_in(false)
        .show(ctx, |ui| {
            ui.set_min_size(rect.size());
            ui.set_max_size(rect.size());
            ui.set_clip_rect(rect);
            ui.painter()
                .rect_filled(rect, 0.0, crate::theme::roles().notice);
            ui.painter().line_segment(
                [rect.left_top(), rect.right_top()],
                Stroke::new(1.0_f32, crate::theme::roles().notice_edge),
            );
            ui.spacing_mut().item_spacing = Vec2::new(4.0, 4.0);
            match surface {
                Surface::Hidden => {}
                Surface::Rail => rail(ui, model, commands),
                Surface::Banner => banner(ui, model, commands),
                Surface::Dashboard => dashboard(ui, model, layout, commands),
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    use tarot_core::notifications::{Action, Incoming, Store};

    fn incoming() -> Incoming {
        Incoming {
            app_name: "Fixture".into(),
            summary: "Synthetic message".into(),
            body: "Synthetic body".into(),
            actions: vec![Action {
                key: "default".into(),
                label: "Open".into(),
            }],
            urgency: 1,
            expire_ms: 0,
            resident: true,
            transient: false,
        }
    }
    fn layout(model: &ShellModel) -> Layout {
        Layout {
            width: 360.0,
            height: 720.0,
            keyboard_height: 0.0,
            notification_height: 0.0,
        }
        .with_notifications(model)
    }
    fn frame(ctx: &egui::Context, model: &ShellModel, events: Vec<egui::Event>) -> Vec<Command> {
        crate::prepare_pointer_input(ctx, &events);
        let mut commands = vec![];
        let _ = ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(360.0, 720.0))),
                events,
                focused: true,
                ..Default::default()
            },
            |ctx| {
                commands = crate::show(ctx, model, layout(model));
            },
        );
        commands
    }
    fn pointer(pos: Pos2, pressed: bool) -> Vec<egui::Event> {
        let mut events = vec![
            egui::Event::PointerMoved(pos),
            egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            },
        ];
        if !pressed {
            events.push(egui::Event::PointerGone);
        }
        events
    }
    #[test]
    fn a_held_banner_cannot_invoke_a_replacement_but_a_fresh_tap_can() {
        let ctx = egui::Context::default();
        let mut store = Store::default();
        let id = store.notify(":1.1", 0, incoming(), Duration::ZERO).unwrap();
        let mut model = ShellModel::default();
        model.add_window(tarot_core::WindowId(7), "Fixture".into(), "fixture".into());
        model.notifications = store.snapshot();
        for _ in 0..3 {
            assert!(frame(&ctx, &model, vec![]).is_empty());
        }
        let well = layout(&model).notification_well();
        let pos = Pos2::new(120.0, well.y + well.height * 0.5);
        assert!(frame(&ctx, &model, pointer(pos, true)).is_empty());
        store
            .notify(":1.1", id, incoming(), Duration::from_millis(50))
            .unwrap();
        model.notifications = store.snapshot();
        assert!(frame(&ctx, &model, pointer(pos, false)).is_empty());
        assert!(frame(&ctx, &model, vec![]).is_empty());
        assert!(frame(&ctx, &model, pointer(pos, true)).is_empty());
        assert_eq!(
            frame(&ctx, &model, pointer(pos, false)),
            vec![Command::Notification(UiAction::Invoke {
                id,
                revision: model.notifications.items[0].revision,
                key: "default".into()
            })]
        );
    }

    #[test]
    fn swiping_a_banner_aside_hides_it_and_a_short_drag_does_not() {
        // The last case delivers every move and the release in one frame, as
        // touch input can on the phone.
        // Batched cases deliver the moves and release (1) or the whole swipe,
        // press included (2), in one frame, as touch input can on the phone.
        for (distance, hides, batched) in [
            (160.0, true, 0),
            (20.0, false, 0),
            (160.0, true, 1),
            (160.0, true, 2),
            (20.0, false, 2),
        ] {
            let ctx = egui::Context::default();
            let mut store = Store::default();
            let id = store.notify(":1.1", 0, incoming(), Duration::ZERO).unwrap();
            let mut model = ShellModel::default();
            model.add_window(tarot_core::WindowId(7), "Fixture".into(), "fixture".into());
            model.notifications = store.snapshot();
            for _ in 0..3 {
                frame(&ctx, &model, vec![]);
            }
            let well = layout(&model).notification_well();
            let start = Pos2::new(120.0, well.y + well.height * 0.5);
            let press = pointer(start, true);
            let mut commands = if batched == 2 {
                vec![]
            } else {
                frame(&ctx, &model, press.clone())
            };
            let moves: Vec<_> = (1..=8)
                .map(|step| {
                    egui::Event::PointerMoved(start + Vec2::new(distance * step as f32 / 8.0, 0.0))
                })
                .collect();
            let release = pointer(start + Vec2::new(distance, 0.0), false);
            if batched == 2 {
                let all = press.into_iter().chain(moves).chain(release).collect();
                commands.extend(frame(&ctx, &model, all));
            } else if batched == 1 {
                commands.extend(frame(
                    &ctx,
                    &model,
                    moves.into_iter().chain(release).collect(),
                ));
            } else {
                for event in moves {
                    commands.extend(frame(&ctx, &model, vec![event]));
                }
                commands.extend(frame(&ctx, &model, release));
            }
            let hidden = commands.contains(&Command::Notification(UiAction::HideBanner {
                id,
                revision: model.notifications.items[0].revision,
            }));
            assert_eq!(hidden, hides, "distance {distance}, batched {batched}");
            assert!(
                !commands
                    .iter()
                    .any(|c| matches!(c, Command::Notification(UiAction::Invoke { .. }))),
                "a swipe never invokes"
            );
        }
    }

    #[test]
    fn swiping_a_dashboard_row_dismisses_it_even_in_one_frame() {
        for batched in [false, true] {
            let ctx = egui::Context::default();
            let mut store = Store::default();
            let id = store.notify(":1.1", 0, incoming(), Duration::ZERO).unwrap();
            let mut model = ShellModel::default();
            model.notifications = store.snapshot();
            model.apply(Command::NotificationsOpen(true));
            for _ in 0..3 {
                frame(&ctx, &model, vec![]);
            }
            let well = layout(&model).notification_well();
            // Header row, item spacing, row frame margin, then the row middle.
            let start = Pos2::new(60.0, well.y + 48.0 + 4.0 + 4.0 + 24.0);
            let press = pointer(start, true);
            let moves: Vec<_> = (1..=8)
                .map(|step| egui::Event::PointerMoved(start + Vec2::new(32.0 * step as f32, 0.0)))
                .collect();
            let release = pointer(start + Vec2::new(256.0, 0.0), false);
            let mut commands = vec![];
            if batched {
                let all = press.into_iter().chain(moves).chain(release).collect();
                commands.extend(frame(&ctx, &model, all));
            } else {
                commands.extend(frame(&ctx, &model, press));
                for event in moves {
                    commands.extend(frame(&ctx, &model, vec![event]));
                }
                commands.extend(frame(&ctx, &model, release));
            }
            assert!(
                commands.contains(&Command::Notification(UiAction::Dismiss {
                    id,
                    revision: model.notifications.items[0].revision,
                })),
                "batched {batched}: {commands:?}"
            );
        }
    }

    #[test]
    fn a_swipe_survives_a_repeated_egui_pass() {
        // egui may run a frame's UI twice; only the final pass's commands are
        // kept, as in the compositor, and input events reach the first pass.
        fn frame_with_discard(
            ctx: &egui::Context,
            model: &ShellModel,
            events: Vec<egui::Event>,
        ) -> Vec<Command> {
            crate::prepare_pointer_input(ctx, &events);
            let mut commands = vec![];
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(360.0, 720.0))),
                    events,
                    focused: true,
                    ..Default::default()
                },
                |ctx| {
                    if ctx.current_pass_index() == 0 {
                        ctx.request_discard("test: repeat this pass");
                    }
                    commands = crate::show(ctx, model, layout(model));
                },
            );
            commands
        }
        let ctx = egui::Context::default();
        let mut store = Store::default();
        let id = store.notify(":1.1", 0, incoming(), Duration::ZERO).unwrap();
        let mut model = ShellModel::default();
        model.notifications = store.snapshot();
        model.apply(Command::NotificationsOpen(true));
        for _ in 0..3 {
            frame(&ctx, &model, vec![]);
        }
        let well = layout(&model).notification_well();
        let start = Pos2::new(60.0, well.y + 48.0 + 4.0 + 4.0 + 24.0);
        let all =
            pointer(start, true)
                .into_iter()
                .chain((1..=8).map(|step| {
                    egui::Event::PointerMoved(start + Vec2::new(32.0 * step as f32, 0.0))
                }))
                .chain(pointer(start + Vec2::new(256.0, 0.0), false))
                .collect();
        let commands = frame_with_discard(&ctx, &model, all);
        assert!(
            commands.contains(&Command::Notification(UiAction::Dismiss {
                id,
                revision: model.notifications.items[0].revision,
            })),
            "{commands:?}"
        );
    }
}
