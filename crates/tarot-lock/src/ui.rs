//! Lock presentation never hands the credential to egui or the clipboard.
use egui::{Align2, Color32, FontId, Rect, Sense, Stroke, Vec2};
use tarot_ui::{
    access, identity,
    keyboard::{Action, KeyboardUi},
    lock_cover, lock_pad,
    theme::roles,
};
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Ready,
    Checking,
    Rejected,
    Unavailable,
}
#[derive(Default)]
pub struct View {
    pub editing: bool,
    pub keyboard: bool,
    /// The password is typed on the number pad, where there is room for it.
    pub pad: bool,
    keys: KeyboardUi,
    /// What the call panel asked for in the last frame.
    pub call_wish: Option<crate::calls::Wish>,
    /// Upward travel of the current swipe. egui reports drag movement only
    /// per frame, and not at all on the release frame, so it is kept here.
    swipe: Option<f32>,
}

/// Upward travel that opens password entry, like a tap on the lock.
const SWIPE_TRAVEL: f32 = 48.0;
pub struct Frame<'a> {
    pub count: usize,
    pub status: Status,
    pub retry_seconds: u64,
    pub acknowledged: bool,
    pub clock: &'a str,
    pub date: &'a str,
    pub notifications: u32,
    pub call: Option<&'a crate::calls::Shown>,
}
fn message(frame: &Frame<'_>, secret: &str) -> String {
    if !frame.acknowledged {
        return "Securing display…".into();
    }
    if frame.retry_seconds > 0 {
        return format!("Try again in {}s", frame.retry_seconds);
    }
    match frame.status {
        Status::Ready => "Enter your device password".into(),
        Status::Checking => "Checking…".into(),
        Status::Rejected => format!("{secret} not accepted. Try again."),
        Status::Unavailable => "Authentication unavailable. Try again.".into(),
    }
}
/// What a screen reader says for it. The seconds are not for reading aloud one after the other.
fn spoken(frame: &Frame<'_>, secret: &str) -> String {
    if frame.acknowledged && frame.retry_seconds > 0 {
        return format!("{secret} not accepted. Wait a moment.");
    }
    message(frame, secret)
}
/// A call takes the lower part of the lock screen, as the design packet shows it.
const CALL_HEIGHT: f32 = 210.0;

impl View {
    pub fn new(pad: bool) -> Self {
        Self {
            pad,
            ..Default::default()
        }
    }
    fn call_panel(&mut self, ctx: &egui::Context, call: &crate::calls::Shown) {
        egui::TopBottomPanel::bottom("lock_call")
            .exact_height(CALL_HEIGHT.min(ctx.content_rect().height() * 0.5))
            .frame(egui::Frame::new().fill(roles().call).inner_margin(16))
            .show(ctx, |ui| {
                ui.vertical_centered(|ui| {
                    ui.label(
                        egui::RichText::new(&call.who)
                            .size(26.0)
                            .color(roles().lock_text),
                    );
                    let state = match (call.ringing, call.since) {
                        (true, _) => "Incoming call".to_owned(),
                        (false, Some(since)) => {
                            let seconds = since.elapsed().as_secs();
                            format!("{}:{:02}", seconds / 60, seconds % 60)
                        }
                        (false, None) => "Calling…".to_owned(),
                    };
                    ui.label(
                        egui::RichText::new(state)
                            .size(17.0)
                            .color(roles().call_state),
                    );
                });
                ui.add_space(ui.available_height() - 62.0);
                let width = ui.available_width();
                let button = |ui: &mut egui::Ui, label: &str, fill: Color32, wide: f32| {
                    let text = egui::RichText::new(label)
                        .size(20.0)
                        .color(roles().action_text);
                    ui.add_sized(
                        [wide, 58.0],
                        egui::Button::new(text).fill(fill).corner_radius(10.0),
                    )
                    .clicked()
                };
                let red = roles().call_decline;
                let green = roles().call_answer;
                if call.ringing {
                    ui.horizontal(|ui| {
                        let half = (width - 12.0) / 2.0;
                        ui.spacing_mut().item_spacing.x = 12.0;
                        if button(ui, "Decline", red, half) {
                            self.call_wish = Some(crate::calls::Wish::HangUp(call.path.clone()));
                        }
                        if button(ui, "Answer", green, half) {
                            self.call_wish = Some(crate::calls::Wish::Answer(call.path.clone()));
                        }
                    });
                } else if button(ui, "End call", red, width) {
                    self.call_wish = Some(crate::calls::Wish::HangUp(call.path.clone()));
                }
            });
    }

    pub fn reset(&mut self) {
        self.editing = false;
        self.keyboard = false;
        self.swipe = None;
        self.keys.reset();
    }
    /// The password keyboard or the number pad is on screen.
    pub fn typing(&self) -> bool {
        self.editing && self.keyboard
    }
    pub fn show(&mut self, ctx: &egui::Context, frame: Frame<'_>) -> Vec<Action> {
        tarot_ui::theme::install(ctx);
        if let Some(call) = frame.call {
            self.call_panel(ctx, call);
        }
        let mut actions = Vec::new();
        let ready =
            frame.acknowledged && frame.status != Status::Checking && frame.retry_seconds == 0;
        let mut room = ctx.content_rect().size();
        if frame.call.is_some() {
            room.y -= CALL_HEIGHT.min(room.y * 0.5);
        }
        let pad_fits = lock_pad::fits(room);
        let pad = self.editing && self.pad && pad_fits;
        if self.typing() && !pad {
            egui::TopBottomPanel::bottom("private_lock_keyboard")
                .exact_height(240.0_f32.min(ctx.content_rect().height() * 0.5))
                .frame(egui::Frame::new().fill(roles().keys).inner_margin(5.0))
                .show(ctx, |ui| {
                    ui.add_enabled_ui(ready, |ui| {
                        actions = self.keys.show_in_ui(ui, false, true);
                    });
                });
        }
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(roles().lock))
            .show(ctx, |ui| {
                let rect = ui.max_rect();
                let painter = ui.painter().clone();
                let shade = roles().lock_shade;
                identity::backdrop(ctx, &painter, ctx.content_rect().size(), shade);
                let center = rect.center().x;
                let compact = self.editing && rect.height() < 430.0;
                let compact_clock = rect.height() >= 156.0;
                let line = |y| {
                    Rect::from_center_size(egui::pos2(center, y), Vec2::new(rect.width(), 28.0))
                };
                if self.editing && !pad && (!compact || compact_clock) {
                    painter.text(
                        egui::pos2(center, rect.top() + if compact { 20.0 } else { 100.0 }),
                        Align2::CENTER_CENTER,
                        frame.clock,
                        FontId::proportional(if compact { 22.0 } else { 58.0 }),
                        roles().lock_text,
                    );
                    let at = rect.top() + if compact { 20.0 } else { 100.0 };
                    access::text(ui, "clock", line(at), frame.clock);
                }
                if self.editing && !pad && !compact {
                    painter.text(
                        egui::pos2(center, rect.top() + 148.0),
                        Align2::CENTER_CENTER,
                        frame.date,
                        FontId::proportional(17.0),
                        roles().lock_date,
                    );
                    access::text(ui, "date", line(rect.top() + 148.0), frame.date);
                }
                if pad {
                    let message = if frame.status == Status::Ready && ready {
                        String::new()
                    } else {
                        message(&frame, "PIN")
                    };
                    let look = lock_pad::Pad {
                        count: frame.count,
                        message: &message,
                        spoken: &if message.is_empty() {
                            String::new()
                        } else {
                            spoken(&frame, "PIN")
                        },
                        ready,
                    };
                    if lock_pad::show(ui, rect, &look, &mut actions) {
                        self.pad = false;
                    }
                } else if self.editing {
                    let field = Rect::from_center_size(
                        egui::pos2(
                            center,
                            rect.top()
                                + if compact {
                                    if compact_clock { 62.0 } else { 22.0 }
                                } else {
                                    222.0
                                },
                        ),
                        Vec2::new(
                            (rect.width() - 40.0).min(360.0),
                            if compact { 38.0 } else { 46.0 },
                        ),
                    );
                    let response = ui.allocate_rect(field, Sense::click());
                    response.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::WidgetType::Button, ready, "")
                    });
                    access::secret(&response, "Device password", frame.count);
                    painter.rect_filled(field, 12.0, roles().lock_field);
                    painter.rect_stroke(
                        field,
                        12.0,
                        Stroke::new(1.0_f32, roles().lock_field_edge),
                        egui::StrokeKind::Inside,
                    );
                    let bullets = "•".repeat(frame.count.min(24));
                    painter.text(
                        field.center(),
                        Align2::CENTER_CENTER,
                        if bullets.is_empty() {
                            "Device password"
                        } else {
                            &bullets
                        },
                        FontId::proportional(20.0),
                        roles().lock_text,
                    );
                    if response.clicked() && ready {
                        self.keyboard = true;
                    }
                    let at = rect.top()
                        + if compact {
                            if compact_clock { 99.0 } else { 52.0 }
                        } else {
                            268.0
                        };
                    access::news(ui, "message", line(at), &spoken(&frame, "Password"));
                    painter.text(
                        egui::pos2(center, at),
                        Align2::CENTER_CENTER,
                        message(&frame, "Password"),
                        FontId::proportional(if compact { 12.0 } else { 14.0 }),
                        roles().lock_message,
                    );
                    let (unlock, cancel) = if compact {
                        button_row(rect)
                    } else {
                        (
                            Rect::from_center_size(
                                egui::pos2(center, rect.top() + 322.0),
                                Vec2::new(180.0, 44.0),
                            ),
                            Rect::from_center_size(
                                egui::pos2(center, rect.top() + 377.0),
                                Vec2::new(140.0, 38.0),
                            ),
                        )
                    };
                    if ui.put(unlock, egui::Button::new("Unlock")).clicked()
                        && ready
                        && frame.count > 0
                    {
                        actions.push(Action::Enter);
                    }
                    if ui.put(cancel, egui::Button::new("Cancel")).clicked()
                        && frame.status != Status::Checking
                    {
                        actions.push(Action::Hide);
                    }
                    if pad_fits
                        && rect.height() >= 230.0
                        && lock_pad::text_button(
                            ui,
                            Rect::from_center_size(
                                egui::pos2(
                                    center,
                                    if compact {
                                        rect.bottom() - 76.0
                                    } else {
                                        rect.top() + 428.0
                                    },
                                ),
                                Vec2::new(200.0, 36.0),
                            ),
                            "Use the number pad",
                        )
                    {
                        self.pad = true;
                    }
                } else {
                    // A swipe up may start anywhere on the lock screen; the
                    // lock itself also takes a tap. Both only open entry.
                    let screen = ui.interact(rect, ui.id().with("swipe"), Sense::drag());
                    let response =
                        ui.allocate_rect(lock_cover::puck(rect), Sense::click_and_drag());
                    response.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::WidgetType::Button, ready, "Unlock")
                    });
                    let mut swiped = false;
                    for drag in [&screen, &response] {
                        if drag.dragged()
                            && let Some(delta) = drag.total_drag_delta()
                        {
                            self.swipe = Some(-delta.y);
                        }
                        if drag.drag_stopped() {
                            swiped |= self.swipe.take().is_some_and(|up| up >= SWIPE_TRAVEL);
                        }
                    }
                    lock_cover::show(
                        ui,
                        rect,
                        &lock_cover::Cover {
                            clock: frame.clock,
                            date: frame.date,
                            notifications: frame.notifications,
                            up: self.swipe.unwrap_or(0.0),
                            travel: SWIPE_TRAVEL,
                        },
                    );
                    if ready && (response.clicked() || swiped) {
                        self.editing = true;
                        self.keyboard = true;
                    }
                }
            });
        actions
    }
}

/// Unlock and Cancel side by side above the keyboard, narrowed together on
/// panels below the 360-unit design width.
fn button_row(rect: Rect) -> (Rect, Rect) {
    let fit = (rect.width() / 360.0).min(1.0);
    let button = |offset: f32, width: f32| {
        Rect::from_center_size(
            egui::pos2(rect.center().x + offset * fit, rect.bottom() - 24.0),
            Vec2::new(width * fit, 38.0),
        )
    };
    (button(-88.0, 150.0), button(88.0, 120.0))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_button_row_fits_every_supported_width() {
        for width in [280.0, 320.0, 360.0, 570.0, 720.0] {
            let rect = Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(width, 330.0));
            let (unlock, cancel) = button_row(rect);
            for button in [unlock, cancel] {
                assert!(rect.shrink(4.0).contains_rect(button), "{width}");
            }
            assert!(unlock.right() + 12.0 < cancel.left(), "{width}");
            assert!(cancel.width() >= 88.0, "{width}");
        }
    }
    #[test]
    fn a_real_unlock_click_requires_presentation_and_no_pending_or_retry() {
        for (width, height, keyboard, position) in [
            (360.0, 720.0, false, egui::pos2(180.0, 330.0)),
            (720.0, 360.0, true, egui::pos2(272.0, 148.0)),
            (320.0, 570.0, true, egui::pos2(82.0, 306.0)),
            (360.0, 240.0, true, egui::pos2(92.0, 88.0)),
        ] {
            for (status, retry, ack, expected) in [
                (Status::Ready, 0, true, true),
                (Status::Checking, 0, true, false),
                (Status::Ready, 2, true, false),
                (Status::Ready, 0, false, false),
            ] {
                let ctx = egui::Context::default();
                let mut view = View {
                    editing: true,
                    keyboard,
                    ..Default::default()
                };
                let mut actions = Vec::new();
                for events in [
                    vec![],
                    vec![
                        egui::Event::PointerMoved(position),
                        egui::Event::PointerButton {
                            pos: position,
                            button: egui::PointerButton::Primary,
                            pressed: true,
                            modifiers: egui::Modifiers::NONE,
                        },
                    ],
                    vec![egui::Event::PointerButton {
                        pos: position,
                        button: egui::PointerButton::Primary,
                        pressed: false,
                        modifiers: egui::Modifiers::NONE,
                    }],
                ] {
                    let input = egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(width, height),
                        )),
                        events,
                        ..Default::default()
                    };
                    let _ = ctx.run(input, |ctx| {
                        actions = view.show(
                            ctx,
                            Frame {
                                count: 6,
                                status,
                                retry_seconds: retry,
                                acknowledged: ack,
                                clock: "12:34",
                                date: "Tuesday",
                                notifications: 0,
                                call: None,
                            },
                        );
                    });
                }
                assert_eq!(
                    actions.iter().any(|a| matches!(a, Action::Enter)),
                    expected,
                    "{width}x{height}"
                );
            }
        }
    }

    fn pointer(
        ctx: &egui::Context,
        view: &mut View,
        events: Vec<egui::Event>,
        ready: bool,
    ) -> Vec<Action> {
        let mut actions = Vec::new();
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(360.0, 720.0),
            )),
            events,
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| {
            actions = view.show(
                ctx,
                Frame {
                    count: 0,
                    status: Status::Ready,
                    retry_seconds: 0,
                    acknowledged: ready,
                    clock: "12:34",
                    date: "Tuesday",
                    notifications: 2,
                    call: None,
                },
            );
        });
        actions
    }

    fn swipe(from: egui::Pos2, dy: f32, ready: bool) -> bool {
        let ctx = egui::Context::default();
        let mut view = View::default();
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        pointer(&ctx, &mut view, vec![], ready);
        pointer(
            &ctx,
            &mut view,
            vec![egui::Event::PointerMoved(from), button(from, true)],
            ready,
        );
        let steps = 6;
        for step in 1..=steps {
            let at = from + egui::vec2(0.0, dy * step as f32 / steps as f32);
            pointer(&ctx, &mut view, vec![egui::Event::PointerMoved(at)], ready);
        }
        let end = from + egui::vec2(0.0, dy);
        pointer(&ctx, &mut view, vec![button(end, false)], ready);
        view.editing
    }

    #[test]
    fn the_number_pad_types_deletes_and_leaves_for_the_keyboard() {
        let ctx = egui::Context::default();
        let mut view = View {
            editing: true,
            keyboard: true,
            pad: true,
            ..Default::default()
        };
        let tap = |view: &mut View, at: egui::Pos2, ready: bool| {
            let button = |pressed| egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            pointer(&ctx, view, vec![], ready);
            pointer(
                &ctx,
                view,
                vec![egui::Event::PointerMoved(at), button(true)],
                ready,
            );
            pointer(&ctx, view, vec![button(false)], ready)
        };
        let five = egui::pos2(180.0, 330.0);
        let typed = tap(&mut view, five, true);
        assert!(matches!(&typed[..], [Action::Text(text)] if text == "5"));
        let deleted = tap(&mut view, egui::pos2(284.0, 482.0), true);
        assert!(matches!(deleted[..], [Action::Backspace]));
        // The locker itself refuses what is typed too early; the pad stays usable to leave.
        tap(&mut view, egui::pos2(180.0, 601.0), true);
        assert!(!view.pad && view.editing);
    }

    #[test]
    fn swiping_up_opens_password_entry_like_a_tap() {
        let lock = egui::pos2(180.0, 720.0 - 126.0);
        assert!(swipe(lock, -120.0, true), "swipe up from the lock");
        assert!(
            swipe(egui::pos2(90.0, 500.0), -120.0, true),
            "swipe up elsewhere"
        );
        assert!(!swipe(lock, -20.0, true), "a short drag is not a swipe");
        assert!(!swipe(egui::pos2(90.0, 300.0), 150.0, true), "swiping down");
        assert!(
            !swipe(lock, -120.0, false),
            "not before presentation is acknowledged"
        );
    }

    #[test]
    fn the_lock_is_described_without_the_password() {
        use egui::accesskit::{Action as Ask, ActionRequest, Node, NodeId, Role};
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut view = View::default();
        let mut show = |events| {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(320.0, 570.0),
                )),
                events,
                ..Default::default()
            };
            let output = ctx.run(input, |ctx| {
                view.show(
                    ctx,
                    Frame {
                        count: 7,
                        status: Status::Ready,
                        retry_seconds: 0,
                        acknowledged: true,
                        clock: "9:41",
                        date: "Thursday",
                        notifications: 3,
                        call: None,
                    },
                );
            });
            output.platform_output.accesskit_update.unwrap().nodes
        };
        let find = |nodes: &[(NodeId, Node)], wanted: &str| {
            let found = nodes.iter().find(|(_, node)| node.label() == Some(wanted));
            found.expect(wanted).clone()
        };
        let locked = show(vec![]);
        assert!(locked.iter().any(|(_, node)| node.value() == Some("9:41")));
        let says = |text| locked.iter().any(|(_, node)| node.value() == Some(text));
        assert!(says("Thursday") && says("3 notifications"));
        let (unlock, _) = find(&locked, "Unlock");
        show(vec![egui::Event::AccessKitActionRequest(ActionRequest {
            action: Ask::Click,
            target: unlock,
            data: None,
        })]);
        let (_, field) = find(&show(vec![]), "Device password");
        assert_eq!(field.role(), Role::PasswordInput);
        assert_eq!(field.value(), None);
        assert_eq!(field.description(), Some("7 characters"));
        // The number pad says as little.
        let (pad, _) = find(&show(vec![]), "Use the number pad");
        show(vec![egui::Event::AccessKitActionRequest(ActionRequest {
            action: Ask::Click,
            target: pad,
            data: None,
        })]);
        let (_, field) = find(&show(vec![]), "PIN");
        assert_eq!(field.role(), Role::PasswordInput);
        assert_eq!(field.value(), None);
        assert_eq!(field.description(), Some("7 characters"));
    }

    fn screens() -> Vec<(&'static str, View, Status, u64, Option<crate::calls::Shown>)> {
        let open = |keyboard| View {
            editing: true,
            keyboard,
            ..Default::default()
        };
        let pad = || View {
            pad: true,
            ..open(true)
        };
        let call = |ringing| {
            Some(crate::calls::Shown {
                path: "/call".into(),
                who: "Mara Ellis".into(),
                ringing,
                since: None,
            })
        };
        vec![
            ("lock", View::default(), Status::Ready, 0, None),
            ("lock-call", View::default(), Status::Ready, 0, call(true)),
            (
                "lock-calling",
                View::default(),
                Status::Ready,
                0,
                call(false),
            ),
            ("lock-entry", open(true), Status::Ready, 0, None),
            ("lock-closed", open(false), Status::Ready, 0, None),
            ("lock-rejected", open(true), Status::Rejected, 4, None),
            ("lock-checking", open(true), Status::Checking, 0, None),
            ("lock-unavailable", open(true), Status::Unavailable, 0, None),
            ("lock-pad", pad(), Status::Ready, 0, None),
            ("lock-pad-rejected", pad(), Status::Rejected, 4, None),
        ]
    }

    fn draw(
        stage: &mut tarot_ui::check::Stage,
        mut screen: (&str, View, Status, u64, Option<crate::calls::Shown>),
    ) {
        stage.show(|ctx| {
            screen.1.show(
                ctx,
                Frame {
                    count: 5,
                    status: screen.2,
                    retry_seconds: screen.3,
                    acknowledged: true,
                    clock: "12:48",
                    date: "Wednesday, September 30",
                    notifications: 3,
                    call: screen.4.as_ref(),
                },
            );
        });
    }

    #[test]
    fn text_fits_every_panel_and_can_be_read_in_every_theme() {
        use tarot_ui::check::{PANELS, Stage, looks};
        let mut faults = Vec::new();
        for text in tarot_core::appearance::TextSize::ALL {
            tarot_ui::theme::set(tarot_core::appearance::Settings {
                text,
                ..Default::default()
            });
            // The lock turns with the phone.
            let turned =
                PANELS.map(|(panel, [width, height], scale)| (panel, [height, width], scale));
            for (panel, [width, height], scale) in PANELS.into_iter().chain(turned) {
                for screen in screens() {
                    let name = screen.0;
                    let mut stage = Stage::new(width, height, scale);
                    draw(&mut stage, screen);
                    for fault in stage.misplaced() {
                        faults.push(format!(
                            "{panel} {width}x{height} {name} {text:?}: {fault:?}"
                        ));
                    }
                }
            }
        }
        let (_, [width, height], scale) = PANELS[1];
        for look in looks() {
            tarot_ui::theme::set(look);
            for screen in screens() {
                let name = screen.0;
                let mut stage = Stage::new(width, height, scale);
                draw(&mut stage, screen);
                for fault in stage.faint() {
                    faults.push(format!("{name} {look:?}: {fault:?}"));
                }
            }
        }
        assert!(faults.is_empty(), "{}: {faults:#?}", faults.len());
    }

    /// Kept to be looked at where `TAROT_SCREENS` says, in the look that the settings
    /// file at `TAROT_SETTINGS` has.
    #[test]
    fn pictures() {
        let Some(folder) = std::env::var_os("TAROT_SCREENS").map(std::path::PathBuf::from) else {
            return;
        };
        let _ = tarot_ui::theme::follow::start();
        let (_, [width, height], scale) = tarot_ui::check::PANELS[1];
        for screen in screens() {
            let path = folder.join(format!("{}.png", screen.0));
            let mut stage = tarot_ui::check::Stage::new(width, height, scale);
            draw(&mut stage, screen);
            stage.save(&path);
        }
    }
}
