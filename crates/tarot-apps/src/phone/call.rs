//! The call screen of the design packet: who, how long, and what to do.
use crate::{
    kit::{self, Glyph, Tone},
    tel::{
        contacts::Book,
        line::{Connection, Line, Wish},
        modem::{Call, CallState},
        readable,
    },
};
use eframe::egui::{self, FontId, Sense, Vec2, vec2};
use std::time::Instant;

#[derive(Default)]
pub struct Screen {
    /// When the call that is shown began to talk.
    since: Option<(String, Instant)>,
    tones: Option<String>,
}

impl Screen {
    pub fn show(&mut self, ctx: &egui::Context, line: &Line, book: &Book, connection: &Connection) {
        // A ringing call comes first: it needs an answer.
        let mut calls: Vec<&Call> = line.calls.iter().filter(|call| call.state.live()).collect();
        calls.sort_by_key(|call| !call.state.ringing());
        let Some(call) = calls.first().copied() else {
            return;
        };
        if call.state == CallState::Active
            && self.since.as_ref().is_none_or(|since| since.0 != call.path)
        {
            self.since = Some((call.path.clone(), Instant::now()));
        }
        let person = book.named(&call.number);
        let name = person.map_or_else(|| readable(&call.number), |person| person.name.clone());
        let kind = person
            .and_then(|person| {
                person
                    .numbers
                    .iter()
                    .find(|own| crate::tel::same_number(&own.0, &call.number))
            })
            .map_or(String::new(), |own| own.1.clone());
        let state = match call.state {
            CallState::Dialing | CallState::RingingOut => "Calling…".to_owned(),
            CallState::RingingIn | CallState::Waiting => "Incoming call".to_owned(),
            CallState::Held => "On hold".to_owned(),
            _ => self.since.as_ref().map_or(String::new(), |since| {
                kit::clock(since.1.elapsed().as_secs_f64())
            }),
        };
        egui::CentralPanel::default()
            .frame(
                egui::Frame::NONE
                    .fill(kit::roles().dark_page)
                    .inner_margin(egui::Margin::symmetric(16, 18)),
            )
            .show(ctx, |ui| {
                ui.vertical_centered(|ui| {
                    ui.label(
                        egui::RichText::new(&name)
                            .size(28.0)
                            .color(kit::roles().text),
                    );
                    ui.label(
                        egui::RichText::new(&kind)
                            .size(16.0)
                            .color(kit::roles().secondary),
                    );
                    ui.add_space(10.0);
                    let side = (ui.available_height() - 260.0).clamp(0.0, 150.0);
                    if side > 60.0 {
                        let (area, _) = ui.allocate_exact_size(Vec2::splat(side), Sense::hover());
                        ui.painter()
                            .circle_filled(area.center(), side / 2.0, kit::roles().picture);
                        Glyph::Person.paint(
                            ui.painter(),
                            area.center(),
                            side * 0.7,
                            kit::roles().picture_glyph,
                        );
                        ui.add_space(8.0);
                    }
                    ui.label(
                        egui::RichText::new(&state)
                            .font(FontId::proportional(22.0))
                            .color(kit::roles().text),
                    );
                });
                ui.add_space(
                    ui.available_height() - if call.state.ringing() { 70.0 } else { 160.0 },
                );
                let width = ui.available_width();
                if call.state.ringing() {
                    ui.horizontal(|ui| {
                        let half = vec2((width - 12.0) / 2.0, 60.0);
                        ui.spacing_mut().item_spacing.x = 12.0;
                        if kit::button_sized(ui, half, None, "Decline", Tone::Stop).clicked() {
                            connection.ask(Wish::HangUp(call.path.clone()));
                        }
                        if kit::button_sized(ui, half, None, "Answer", Tone::Go).clicked() {
                            connection.ask(Wish::Answer(call.path.clone()));
                        }
                    });
                    return;
                }
                if let Some(tones) = &mut self.tones {
                    ui.label(
                        egui::RichText::new(tones.as_str())
                            .size(20.0)
                            .color(kit::roles().text),
                    );
                    ui.horizontal_wrapped(|ui| {
                        for digit in ["1", "2", "3", "4", "5", "6", "7", "8", "9", "*", "0", "#"] {
                            if kit::button_sized(
                                ui,
                                vec2((width - 50.0) / 6.0, 38.0),
                                None,
                                digit,
                                Tone::Dark,
                            )
                            .clicked()
                            {
                                tones.push_str(digit);
                                connection.ask(Wish::Tones(call.path.clone(), digit.to_owned()));
                            }
                        }
                    });
                } else {
                    let (speaker, muted) = line.audio.unwrap_or_default();
                    let third = vec2((width - 24.0) / 3.0, 80.0);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 12.0;
                        ui.add_enabled_ui(line.audio.is_some(), |ui| {
                            let tone = |on| if on { Tone::Go } else { Tone::Dark };
                            if kit::button_sized(
                                ui,
                                third,
                                Some(Glyph::Speaker),
                                "Speaker",
                                tone(speaker),
                            )
                            .clicked()
                            {
                                connection.ask(Wish::Speaker(!speaker));
                            }
                            if kit::button_sized(
                                ui,
                                third,
                                Some(Glyph::Microphone),
                                "Mute",
                                tone(muted),
                            )
                            .clicked()
                            {
                                connection.ask(Wish::Mute(!muted));
                            }
                        });
                        if kit::button_sized(ui, third, Some(Glyph::Keypad), "Keypad", Tone::Dark)
                            .clicked()
                        {
                            self.tones = Some(String::new());
                        }
                    });
                }
                ui.add_space(12.0);
                if kit::button_sized(ui, vec2(width, 60.0), None, "End call", Tone::Stop).clicked()
                {
                    self.tones = None;
                    connection.ask(Wish::HangUp(call.path.clone()));
                }
            });
    }
}
