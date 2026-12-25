//! The status menu shows observed state, with separate pending/error feedback.
use crate::controls::Switch as _;
use egui::Vec2;
use tarot_core::{Command, Layout, ShellModel, SystemPage, power::UiAction};

/// The accessible name of the status area that opens the device menu.
pub fn status_label(model: &ShellModel) -> String {
    let battery = &model.power.battery;
    if battery.available && battery.present {
        format!(
            "Device menu, battery {}{}",
            battery.level_label(),
            if battery.state == tarot_core::power::ChargeState::Charging {
                ", charging"
            } else {
                ""
            }
        )
    } else {
        "Device menu".into()
    }
}

/// The packet's status glyphs, drawn right-aligned from observed state only:
/// Wi-Fi while connected, then the battery at its reported level. Unknown
/// state draws nothing, so no fictional signal or charge is shown.
pub fn paint_status(painter: &egui::Painter, model: &ShellModel, right: f32, center_y: f32) {
    use crate::menu::glyph::{Glyph, paint_scaled};
    let mut x = right;
    let battery = &model.power.battery;
    if battery.available && battery.present {
        let body =
            egui::Rect::from_min_size(egui::pos2(x - 24.0, center_y - 6.0), Vec2::new(21.0, 12.0));
        painter.rect_stroke(
            body,
            2.0,
            egui::Stroke::new(1.4_f32, crate::theme::roles().text),
            egui::StrokeKind::Inside,
        );
        painter.rect_filled(
            egui::Rect::from_min_size(
                egui::pos2(body.right(), center_y - 2.5),
                Vec2::new(2.0, 5.0),
            ),
            1.0,
            crate::theme::roles().text,
        );
        if let Some(percent) = battery.percent {
            let fill = body.shrink(2.5);
            let width = fill.width() * f32::from(percent.min(100)) / 100.0;
            let color = if battery.state == tarot_core::power::ChargeState::Charging {
                crate::theme::roles().text
            } else if percent <= 15 {
                crate::theme::roles().battery_low
            } else {
                crate::theme::roles().battery
            };
            painter.rect_filled(
                egui::Rect::from_min_size(fill.min, Vec2::new(width.max(1.0), fill.height())),
                1.0,
                color,
            );
        }
        x = body.left() - 8.0;
    }
    // Wi-Fi may be switched on again during airplane mode; then both are true.
    if model.airplane.on {
        paint_scaled(
            painter,
            egui::pos2(x - 8.0, center_y),
            Glyph::Airplane,
            crate::theme::roles().text,
            0.62,
        );
        x -= 21.0;
    }
    if model.network.state == tarot_core::network::State::Connected {
        paint_scaled(
            painter,
            egui::pos2(x - 8.0, center_y - 1.0),
            Glyph::Wifi,
            crate::theme::roles().text,
            0.62,
        );
    }
}

pub fn show(ctx: &egui::Context, model: &ShellModel, layout: Layout, commands: &mut Vec<Command>) {
    if !model.system_menu_open {
        return;
    }
    crate::menu::panel(ctx, model, layout, commands, |ui, commands| {
        if matches!(model.system_page, SystemPage::Device | SystemPage::Activity) {
            crate::menu::roots(ui, model, layout, commands);
            return;
        }
        // Service pages stack ordinary controls; the root rows stay flush.
        ui.spacing_mut().item_spacing.y = 6.0;
        ui.horizontal(|ui| {
            if crate::menu::glyph::button(
                ui,
                crate::menu::glyph::Glyph::Back,
                "Back",
                Some("Back"),
                Vec2::new(80.0, 48.0),
            )
            .clicked()
            {
                if model.system_page == SystemPage::Authorization {
                    commands.push(Command::SystemMenuOpen(false));
                } else if model.system_page == SystemPage::Bluetooth
                    && model.bluetooth.prompt.is_some()
                {
                    if let Some(p) = &model.bluetooth.prompt {
                        commands.push(Command::Bluetooth(tarot_core::bluetooth::Action::Service(
                            tarot_core::bluetooth::UiAction::Reply {
                                request: p.id,
                                answer: tarot_core::bluetooth::Answer::Reject,
                            },
                        )));
                    }
                } else if model.system_page == SystemPage::Bluetooth
                    && model.bluetooth_ui.selected.is_some()
                {
                    commands.push(Command::Bluetooth(tarot_core::bluetooth::Action::Back));
                } else {
                    commands.push(Command::Menu(tarot_core::menu::Action::Back));
                }
            }
            let title = match model.system_page {
                SystemPage::Wifi => "Wi-Fi",
                SystemPage::Authorization => "Authentication",
                SystemPage::Bluetooth => "Bluetooth",
                SystemPage::Audio => "Sound",
                SystemPage::Android => "Android apps",
                SystemPage::ButtonsLights => "Buttons & lights",
                SystemPage::Appearance => "Appearance",
                SystemPage::Question => super::question::title(model),
                _ => "Power & display",
            };
            crate::theme::centered(
                ui,
                Vec2::new((ui.available_width() - 56.0).max(1.0), 48.0),
                egui::RichText::new(title).size(20.0).strong(),
                2,
            );
            if crate::menu::glyph::button(
                ui,
                crate::menu::glyph::Glyph::Close,
                "Close menu",
                None,
                Vec2::splat(48.0),
            )
            .clicked()
            {
                commands.push(Command::Menu(tarot_core::menu::Action::Dismiss));
            }
        });
        ui.separator();
        match model.system_page {
            SystemPage::Authorization => super::authorization::show(ui, model, commands),
            SystemPage::Audio => super::audio::show(ui, model, layout, commands),
            SystemPage::Bluetooth => super::bluetooth::show(ui, model, commands),
            SystemPage::Android => android_controls(ui, model, commands),
            SystemPage::ButtonsLights => super::buttons_lights::show(ui, model, commands),
            SystemPage::Appearance => super::appearance::show(ui, model, commands),
            SystemPage::Question => super::question::show(ui, model, commands),
            SystemPage::Wifi => {
                if model.network_input.is_some() {
                    egui::ScrollArea::vertical()
                        .id_salt("network_credentials")
                        .max_height(ui.available_height().max(1.0))
                        .show(ui, |ui| super::credentials::show(ui, model, commands));
                } else {
                    super::wifi::show(ui, model, layout, commands);
                }
            }
            _ => power_controls(ui, model, layout, commands),
        }
    });
}

fn power_controls(
    ui: &mut egui::Ui,
    model: &ShellModel,
    _layout: Layout,
    commands: &mut Vec<Command>,
) {
    egui::ScrollArea::vertical()
        .id_salt("power_controls")
        .max_height(ui.available_height().max(1.0))
        .show(ui, |ui| {
            if !model.power.enabled {
                ui.label("System services are disabled for this session.");
            }
            let battery = &model.power.battery;
            ui.label(egui::RichText::new(battery.level_label()).strong());
            if battery.available && battery.present {
                ui.label(battery.state.label());
            }
            if let Some(external) = battery.external_power {
                ui.label(if external {
                    "External power connected"
                } else {
                    "On battery power"
                });
            }
            if let Some(error) = &battery.error {
                ui.colored_label(crate::theme::roles().error, error);
            }
            ui.separator();
            let inhibition = &model.audio_inhibition;
            if inhibition.enabled {
                let status = if inhibition.error.is_some() {
                    "Audio may be interrupted by sleep"
                } else if inhibition.held {
                    "Audio keeps the phone awake"
                } else if inhibition.active {
                    "Requesting awake time for audio…"
                } else {
                    "No active audio streams"
                };
                let status = egui::RichText::new(status).color(if inhibition.error.is_some() {
                    crate::theme::roles().error
                } else {
                    crate::theme::roles().text
                });
                // Keep the row and following controls stationary when a
                // background stream starts/stops or a grant arrives/fails.
                crate::theme::centered(ui, Vec2::new(ui.available_width(), 48.0), status, 2);
            }
            if model.sensors.enabled {
                let mut locked = model.rotation_locked;
                if ui.switch(&mut locked, "Rotation lock").changed() {
                    commands.push(Command::RotationLock(locked));
                }
                if !model.sensors.available {
                    ui.label("Rotation sensor unavailable");
                } else if !model.sensors.has_accelerometer {
                    ui.label("No orientation sensor");
                }
                ui.separator();
            }
            let brightness = &model.power.brightness;
            ui.label(format!(
                "Brightness: {}",
                brightness
                    .percent()
                    .map_or_else(|| "unknown".into(), |p| format!("{p}%"))
            ));
            if let Some(percent) = brightness.pending_percent {
                ui.label(format!("Changing to {percent}%…"));
            }
            let enabled = brightness.can_set && brightness.pending_percent.is_none();
            ui.horizontal(|ui| {
                let percent = brightness.percent().unwrap_or(50);
                for (label, name, target) in [
                    ("−", "Dimmer", percent.saturating_sub(10).max(5)),
                    ("40%", "Brightness 40%", 40),
                    ("60%", "Brightness 60%", 60),
                    ("+", "Brighter", percent.saturating_add(10).min(100)),
                ] {
                    let step = ui.add_enabled(
                        enabled,
                        egui::Button::new(label).min_size(Vec2::new(64.0, 48.0)),
                    );
                    crate::access::name(&step, name);
                    if step.clicked() {
                        commands.push(Command::Power(UiAction::Brightness { percent: target }));
                    }
                }
            });
            if let Some(error) = &brightness.error {
                ui.colored_label(crate::theme::roles().error, error);
            }
            if let Some(error) = &brightness.action_error {
                ui.colored_label(crate::theme::roles().error, error);
            }
            ui.separator();
            if ui
                .add_sized(
                    [ui.available_width(), 48.0],
                    egui::Button::new(format!("Wi-Fi: {}", model.network.state.label())),
                )
                .clicked()
            {
                commands.push(Command::SystemPage(SystemPage::Wifi));
            }
            if ui
                .add_sized([ui.available_width(), 48.0], egui::Button::new("Audio"))
                .clicked()
            {
                commands.push(Command::SystemPage(SystemPage::Audio));
            }
            if model.lock_available
                && ui
                    .add_sized([ui.available_width(), 48.0], egui::Button::new("Lock"))
                    .clicked()
            {
                commands.push(Command::Lock);
            }
            ui.separator();
            idle_controls(ui, model, commands);
            sleep_controls(ui, model, commands);
            boot_controls(ui, model, commands);
            if model.display.settings_available {
                if model.display.settings_error.is_some() {
                    ui.colored_label(
                        crate::theme::roles().error,
                        "Settings could not be saved. Changes apply until logout.",
                    );
                } else if !model.display.settings_saved {
                    ui.label("Saving settings…");
                }
            }
        });
}

/// Android apps: those installed with `tarot-android`, and Waydroid's background
/// session where Waydroid is set up.
fn android_controls(ui: &mut egui::Ui, model: &ShellModel, commands: &mut Vec<Command>) {
    egui::ScrollArea::vertical()
        .id_salt("android_controls")
        .max_height(ui.available_height().max(1.0))
        .show(ui, |ui| {
            let installed = model.android_apps().next().is_some();
            if !model.android.available && !installed {
                // The page is offered only with apps, so the last one was removed.
                ui.label("No Android apps are installed. Open an .apk file to install one.");
                return;
            }
            for app in model.android_apps() {
                ui.push_id(&app.id, |ui| installed_app(ui, model, app, commands));
            }
            if model.android.available {
                keep_ready(ui, &model.android, commands);
            }
        });
}

fn installed_app(
    ui: &mut egui::Ui,
    model: &ShellModel,
    app: &tarot_core::Application,
    commands: &mut Vec<Command>,
) {
    use tarot_core::android::AppAction;
    let mut button = |ui: &mut egui::Ui, label: String, action: AppAction| {
        let size = egui::vec2(ui.available_width(), 48.0);
        if ui.add(egui::Button::new(label).min_size(size)).clicked() {
            commands.push(Command::AndroidApp(action));
        }
    };
    if model.android.removing.as_ref() != Some(&app.id) {
        let label = format!("Remove {}…", app.name);
        button(ui, label, AppAction::AskRemove(app.id.clone()));
        return;
    }
    ui.label(format!("Remove {} and everything saved in it?", app.name));
    let remove = AppAction::ConfirmRemove(app.id.clone());
    button(ui, format!("Remove {}", app.name), remove);
    button(ui, format!("Keep {}", app.name), AppAction::Keep);
}

fn keep_ready(
    ui: &mut egui::Ui,
    android: &tarot_core::android::Snapshot,
    commands: &mut Vec<Command>,
) {
    let mut keep_ready = android.keep_ready;
    ui.scope(|ui| {
        ui.spacing_mut().interact_size.y = 44.0;
        if ui.switch(&mut keep_ready, "Keep Android ready").changed() {
            commands.push(Command::KeepAndroidReady(keep_ready));
        }
    });
    ui.label(
        egui::RichText::new(
            "Starts Android in the background after you log in, so Android apps \
             open quickly. Uses about 1.4 GB of memory.",
        )
        .color(crate::theme::roles().secondary),
    );
    if android.settings_available {
        if android.settings_error.is_some() {
            ui.colored_label(
                crate::theme::roles().error,
                "Settings could not be saved. Changes apply until logout.",
            );
        } else if !android.settings_saved {
            ui.label("Saving settings…");
        }
    }
}

fn timeout_label(seconds: u32) -> String {
    if seconds == 0 {
        "Immediately".into()
    } else if seconds.is_multiple_of(60) {
        format!("{} min", seconds / 60)
    } else {
        format!("{seconds} sec")
    }
}

fn idle_controls(ui: &mut egui::Ui, model: &ShellModel, commands: &mut Vec<Command>) {
    if !model.lock_available {
        return;
    }
    ui.label(egui::RichText::new("Automatic locking").strong());
    if !model.display.idle_configurable {
        ui.label("Idle settings are managed for this session.");
        return;
    }
    let previous = model.display.idle;
    let mut settings = previous;
    const TIMES: [u32; 9] = [30, 60, 120, 180, 300, 600, 900, 1800, 3600];
    ui.scope(|ui| {
        ui.spacing_mut().interact_size.y = 44.0;
        ui.label("Lock after inactivity");
        let choice = egui::ComboBox::from_id_salt("idle_lock_timeout")
            .selected_text(timeout_label(settings.lock_after_seconds))
            .width(ui.available_width())
            .show_ui(ui, |ui| {
                for seconds in TIMES {
                    ui.selectable_value(
                        &mut settings.lock_after_seconds,
                        seconds,
                        timeout_label(seconds),
                    );
                }
            });
        crate::access::name(&choice.response, "Lock after inactivity");
        if model.display.panel_power_available {
            ui.switch(
                &mut settings.screen_off_enabled,
                "Turn screen off automatically",
            );
            ui.add_enabled_ui(settings.screen_off_enabled, |ui| {
                ui.label("Screen off after inactivity");
                let choice = egui::ComboBox::from_id_salt("idle_off_timeout")
                    .selected_text(timeout_label(settings.off_after_seconds))
                    .width(ui.available_width())
                    .show_ui(ui, |ui| {
                        for seconds in TIMES
                            .into_iter()
                            .filter(|s| *s >= settings.lock_after_seconds)
                        {
                            ui.selectable_value(
                                &mut settings.off_after_seconds,
                                seconds,
                                timeout_label(seconds),
                            );
                        }
                    });
                crate::access::name(&choice.response, "Screen off after inactivity");
            });
        } else {
            ui.label("Screen power control is unavailable in this session.");
        }
    });
    if settings != previous {
        if settings.screen_off_enabled {
            settings.off_after_seconds =
                settings.off_after_seconds.max(settings.lock_after_seconds);
        }
        commands.push(Command::IdleTimeouts(settings));
    }
}

/// Persistent automatic-sleep policy. The session only reports protected
/// idleness; the system's own idle action decides whether sleep follows.
fn sleep_controls(ui: &mut egui::Ui, model: &ShellModel, commands: &mut Vec<Command>) {
    use tarot_core::session_idle::{Readiness, Settings};
    let display = &model.display;
    if !model.lock_available || !display.idle_configurable {
        return;
    }
    ui.separator();
    ui.label(egui::RichText::new("Automatic sleep").strong());
    if !display.sleep_available {
        ui.label("Automatic sleep is not available in this session.");
        return;
    }
    let previous = display.sleep;
    let mut settings = previous;
    ui.scope(|ui| {
        ui.spacing_mut().interact_size.y = 44.0;
        ui.switch(&mut settings.automatic, "Sleep after the screen turns off");
        ui.add_enabled_ui(settings.automatic, |ui| {
            ui.label("Sleep after screen off");
            let choice = egui::ComboBox::from_id_salt("sleep_after_off")
                .selected_text(timeout_label(settings.after_off_seconds))
                .width(ui.available_width())
                .show_ui(ui, |ui| {
                    for seconds in Settings::DELAYS {
                        ui.selectable_value(
                            &mut settings.after_off_seconds,
                            seconds,
                            timeout_label(seconds),
                        );
                    }
                });
            crate::access::name(&choice.response, "Sleep after screen off");
            ui.switch(
                &mut settings.on_external_power,
                "Also sleep on external power",
            );
        });
    });
    let policy = &display.sleep_policy;
    if policy.available {
        let mut allowed = policy.pending.or(policy.enabled).unwrap_or(false);
        ui.add_enabled_ui(
            policy.pending.is_none() && policy.enabled.is_some() && !policy.package,
            |ui| {
                ui.spacing_mut().interact_size.y = 44.0;
                if ui
                    .switch(&mut allowed, "Let the system sleep when idle")
                    .changed()
                {
                    commands.push(Command::SleepPolicy(allowed));
                }
            },
        );
        let note = if policy.package {
            Some("Turned on by the tarot-automatic-sleep package.")
        } else if policy.pending.is_some() {
            Some("Waiting for administrator authentication…")
        } else if policy.restart_required {
            Some("Restart the phone to finish turning this on.")
        } else {
            None
        };
        if let Some(note) = note {
            ui.label(note);
        }
        if let Some(error) = &policy.error {
            ui.colored_label(crate::theme::roles().error, error);
        }
    }
    let status = if display.sleep_error {
        Some("Sleep status is unavailable.")
    } else if !settings.automatic {
        None
    } else if display.sleep_manager_action.as_deref() == Some("ignore")
        && policy.enabled != Some(true)
    {
        Some("The system is not configured to sleep when idle.")
    } else if display.sleep_readiness == Readiness::PowerUnknown {
        Some("Power source is unknown, so sleep waits.")
    } else {
        None
    };
    if let Some(status) = status {
        ui.label(status);
    }
    if settings != previous {
        commands.push(Command::SleepSettings(settings));
    }
}

/// What the phone shows at boot. The radio reflects the observed system file;
/// a choice stays pending until the helper finishes and the file is reread.
fn boot_controls(ui: &mut egui::Ui, model: &ShellModel, commands: &mut Vec<Command>) {
    use tarot_core::display::BootDestination;
    let boot = &model.display.boot;
    if !model.lock_available || !boot.available {
        return;
    }
    ui.separator();
    ui.label(egui::RichText::new("At startup").strong());
    let shown = boot.pending.or(boot.current);
    ui.add_enabled_ui(boot.pending.is_none() && boot.current.is_some(), |ui| {
        ui.spacing_mut().interact_size.y = 44.0;
        for (choice, label) in [
            (BootDestination::Greeter, "Show the login screen"),
            (BootDestination::Tarot, "Start Tarot, locked"),
        ] {
            if ui.radio(shown == Some(choice), label).clicked() && shown != Some(choice) {
                commands.push(Command::BootDestination(choice));
            }
        }
    });
    ui.label("Tarot still asks for your password before showing anything. Changes apply at the next restart.");
    if boot.pending.is_some() {
        ui.label("Waiting for administrator authentication…");
    }
    if let Some(error) = &boot.error {
        ui.colored_label(crate::theme::roles().error, error);
    }
}
