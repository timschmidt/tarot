//! Alarms that ring on chosen days, and a pomodoro timer. The phone service rings
//! both, so they keep time with the app closed, and wake a sleeping phone.
pub mod model;

use crate::kit::{self, App, Command, Glyph, Header, Identity, Row, Store, Tone};
use eframe::egui::{self, vec2};
use model::{Alarm, DAYS, Phase, Pomodoro};

pub static IDENTITY: Identity = Identity {
    id: "org.tarot.Alarms",
    name: "Alarms",
    icon: include_str!("../../../../docs/Tarot_Design_Packet/icons/clock.svg"),
};

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Alarms,
    Pomodoro,
}

pub struct Alarms {
    store: Store,
    alarms: Vec<Alarm>,
    pomodoro: Pomodoro,
    tab: Tab,
    /// The alarm being changed, and whether it is new.
    editing: Option<(Alarm, bool)>,
    seen: Option<std::time::SystemTime>,
}

/// When a kept file last changed: the service writes too, when a timer moves on.
fn changed(store: &Store) -> Option<std::time::SystemTime> {
    [model::ALARMS, model::POMODORO]
        .iter()
        .filter_map(|name| {
            std::fs::metadata(store.path(name))
                .and_then(|meta| meta.modified())
                .ok()
        })
        .max()
}

fn stepper(
    ui: &mut egui::Ui,
    value: &mut i8,
    range: std::ops::RangeInclusive<i8>,
    step: i8,
    name: &str,
) {
    let (low, high) = (*range.start(), *range.end());
    ui.vertical(|ui| {
        let up = kit::button_sized(ui, vec2(84.0, 40.0), Some(Glyph::Up), "", Tone::Dark);
        kit::named(&up, &format!("{name} up"));
        let shown = ui.label(
            egui::RichText::new(format!("{value:02}"))
                .size(52.0)
                .color(kit::roles().text),
        );
        kit::readout(&shown, name, true);
        let down = kit::button_sized(ui, vec2(84.0, 40.0), Some(Glyph::Down), "", Tone::Dark);
        kit::named(&down, &format!("{name} down"));
        let span = high - low + 1;
        if up.clicked() {
            *value = (*value - low + step).rem_euclid(span) + low;
        }
        if down.clicked() {
            *value = (*value - low - step).rem_euclid(span) + low;
        }
    });
}

impl Alarms {
    pub fn new() -> Self {
        let store = model::store();
        Self {
            alarms: store.load(model::ALARMS),
            pomodoro: store.load(model::POMODORO),
            seen: changed(&store),
            store,
            tab: Tab::Alarms,
            editing: None,
        }
    }

    fn save_alarms(&mut self, ctx: &egui::Context) {
        if let Err(error) = self.store.save(model::ALARMS, &self.alarms) {
            kit::notice(ctx, format!("{error:#}"));
        }
        self.seen = changed(&self.store);
    }

    fn save_pomodoro(&mut self, ctx: &egui::Context) {
        if let Err(error) = self.store.save(model::POMODORO, &self.pomodoro) {
            kit::notice(ctx, format!("{error:#}"));
        }
        self.seen = changed(&self.store);
    }

    fn list(&mut self, ctx: &egui::Context) {
        if kit::footer(ctx, &[Command::new(Glyph::Plus, "New alarm")]) == Some(0) {
            let id = self.alarms.iter().map(|alarm| alarm.id).max().unwrap_or(0) + 1;
            self.editing = Some((Alarm::new(id), true));
            return;
        }
        if self.alarms.is_empty() {
            kit::page(ctx, |ui| {
                kit::empty(
                    ui,
                    Glyph::Clock,
                    "No alarms",
                    "Add one with the plus below.",
                )
            });
            return;
        }
        let now = jiff::Zoned::now().with_time_zone(model::here());
        let mut alarms = self.alarms.clone();
        alarms.sort_by_key(|alarm| (alarm.hour, alarm.minute));
        let mut toggled = None;
        kit::scroll(ctx, "alarms", |ui| {
            for alarm in &alarms {
                let time = format!("{}:{:02}", alarm.hour, alarm.minute);
                let mut under = alarm.days_said();
                if !alarm.label.is_empty() {
                    under = format!("{} · {under}", alarm.label);
                }
                if let Some(next) = alarm.next(&now) {
                    let minutes = (next.as_second() - now.timestamp().as_second() + 59) / 60;
                    under += &format!(
                        " · in {}",
                        if minutes >= 48 * 60 {
                            format!("{} days", (minutes + 12 * 60) / (24 * 60))
                        } else if minutes >= 60 {
                            format!("{} h {} min", minutes / 60, minutes % 60)
                        } else {
                            format!("{minutes} min")
                        }
                    );
                } else {
                    under += " · off";
                }
                let touch = Row::new(&time)
                    .subtitle(&under)
                    .glyph(Glyph::Clock)
                    .marked(alarm.enabled)
                    .command(
                        if alarm.enabled {
                            Glyph::Check
                        } else {
                            Glyph::Close
                        },
                        if alarm.enabled { "Turn off" } else { "Turn on" },
                    )
                    .show(ui, alarm.id);
                if touch.command {
                    toggled = Some(alarm.id);
                } else if touch.opened {
                    self.editing = Some((alarm.clone(), false));
                }
            }
        });
        if let Some(id) = toggled
            && let Some(alarm) = self.alarms.iter_mut().find(|alarm| alarm.id == id)
        {
            alarm.enabled = !alarm.enabled;
            alarm.snoozed = None;
            self.save_alarms(ctx);
        }
        ctx.request_repaint_after(std::time::Duration::from_secs(20));
    }

    fn edit(&mut self, ctx: &egui::Context) {
        let Some((mut alarm, new)) = self.editing.take() else {
            return;
        };
        let commands = if new {
            vec![Command::new(Glyph::Check, "Save")]
        } else {
            vec![
                Command::new(Glyph::Check, "Save"),
                Command::new(Glyph::Trash, "Delete"),
            ]
        };
        match kit::footer(ctx, &commands) {
            Some(0) => {
                alarm.enabled = true;
                alarm.snoozed = None;
                self.alarms.retain(|other| other.id != alarm.id);
                self.alarms.push(alarm);
                self.save_alarms(ctx);
                return;
            }
            Some(_) => {
                self.alarms.retain(|other| other.id != alarm.id);
                self.save_alarms(ctx);
                return;
            }
            None => {}
        }
        egui::TopBottomPanel::top("time")
            .frame(
                egui::Frame::NONE
                    .fill(kit::roles().dark_page)
                    .inner_margin(12),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.add_space((ui.available_width() - 2.0 * 84.0 - 40.0).max(0.0) / 2.0);
                    stepper(ui, &mut alarm.hour, 0..=23, 1, "Hour");
                    ui.label(egui::RichText::new(":").size(52.0).color(kit::roles().text));
                    stepper(ui, &mut alarm.minute, 0..=59, 1, "Minute");
                });
            });
        kit::scroll(ctx, "edit", |ui| {
            kit::section(ui, "Days");
            kit::inset(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    for (at, (_, name)) in DAYS.iter().enumerate() {
                        let on = alarm.days >> at & 1 == 1;
                        let response = kit::button_sized(
                            ui,
                            vec2(52.0, 40.0),
                            None,
                            name,
                            if on { Tone::Go } else { Tone::Plain },
                        );
                        if response.clicked() {
                            alarm.days ^= 1 << at;
                        }
                    }
                });
                ui.label(egui::RichText::new(alarm.days_said()).color(kit::roles().page_muted));
            });
            kit::section(ui, "Label");
            kit::inset(ui, |ui| kit::field(ui, &mut alarm.label, "Wake up", None));
        });
        self.editing = Some((alarm, new));
    }

    fn pomodoro(&mut self, ctx: &egui::Context) {
        let now = jiff::Timestamp::now();
        let timer = self.pomodoro.clone();
        let running = timer.running();
        let commands = [
            Command::new(
                if running { Glyph::Pause } else { Glyph::Play },
                if running { "Pause" } else { "Start" },
            ),
            Command::new(Glyph::Next, "Skip"),
            Command::new(Glyph::Refresh, "Reset"),
        ];
        match kit::footer(ctx, &commands) {
            Some(0) if running => self.pomodoro.pause(now),
            Some(0) => self.pomodoro.start(now),
            Some(1) => self.pomodoro.advance(now),
            Some(_) => self.pomodoro.reset(),
            None => {}
        }
        if self.pomodoro != timer {
            self.save_pomodoro(ctx);
        }
        let timer = self.pomodoro.clone();
        egui::TopBottomPanel::top("countdown")
            .frame(
                egui::Frame::NONE
                    .fill(kit::roles().dark_page)
                    .inner_margin(16),
            )
            .show(ctx, |ui| {
                ui.vertical_centered(|ui| {
                    ui.label(
                        egui::RichText::new(timer.phase.said())
                            .size(18.0)
                            .color(kit::roles().secondary),
                    );
                    let left = timer.left(now);
                    let shown = ui.label(
                        egui::RichText::new(format!("{}:{:02}", left / 60, left % 60))
                            .size(60.0)
                            .color(kit::roles().text),
                    );
                    kit::readout(&shown, "Time left", false);
                    let rounds = timer.rounds.max(1);
                    let dots: String = (0..rounds)
                        .map(|at| {
                            if at < timer.done || (at == timer.done && timer.phase != Phase::Work) {
                                "● "
                            } else {
                                "○ "
                            }
                        })
                        .collect();
                    ui.label(
                        egui::RichText::new(dots.trim_end())
                            .size(18.0)
                            .color(kit::roles().secondary),
                    );
                });
            });
        let mut lengths = [
            timer.work_minutes,
            timer.short_minutes,
            timer.long_minutes,
            timer.rounds,
        ];
        kit::scroll(ctx, "lengths", |ui| {
            kit::section(ui, "Lengths");
            for (at, (name, unit, low, high)) in [
                ("Focus", "min", 5, 90),
                ("Short break", "min", 1, 30),
                ("Long break", "min", 5, 60),
                ("Rounds before a long break", "", 1, 8),
            ]
            .into_iter()
            .enumerate()
            {
                kit::inset(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new(name).size(17.0));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let more = kit::button_sized(
                                ui,
                                vec2(44.0, 36.0),
                                Some(Glyph::Up),
                                "",
                                Tone::Plain,
                            );
                            kit::named(&more, &format!("More {name}"));
                            ui.label(
                                egui::RichText::new(format!("{} {unit}", lengths[at])).size(17.0),
                            );
                            let less = kit::button_sized(
                                ui,
                                vec2(44.0, 36.0),
                                Some(Glyph::Down),
                                "",
                                Tone::Plain,
                            );
                            kit::named(&less, &format!("Less {name}"));
                            if more.clicked() {
                                lengths[at] = (lengths[at]
                                    + if at == 3 {
                                        1
                                    } else {
                                        5.min(lengths[at].max(1))
                                    })
                                .min(high);
                            }
                            if less.clicked() {
                                lengths[at] = lengths[at]
                                    .saturating_sub(if at == 3 {
                                        1
                                    } else {
                                        5.min(lengths[at] / 2).max(1)
                                    })
                                    .max(low);
                            }
                        });
                    });
                });
            }
        });
        let [work, short, long, rounds] = lengths;
        if [work, short, long, rounds]
            != [
                timer.work_minutes,
                timer.short_minutes,
                timer.long_minutes,
                timer.rounds,
            ]
        {
            // A changed length applies from the next phase; a paused, untouched one starts afresh.
            self.pomodoro.work_minutes = work;
            self.pomodoro.short_minutes = short;
            self.pomodoro.long_minutes = long;
            self.pomodoro.rounds = rounds;
            if !self.pomodoro.running() {
                self.pomodoro.left_seconds = None;
            }
            self.save_pomodoro(ctx);
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(if running {
            500
        } else {
            5000
        }));
    }
}

impl App for Alarms {
    fn update(&mut self, ctx: &egui::Context, icon: egui::TextureId) {
        if self.editing.is_none() && changed(&self.store) != self.seen {
            self.alarms = self.store.load(model::ALARMS);
            self.pomodoro = self.store.load(model::POMODORO);
            self.seen = changed(&self.store);
        }
        let editing = self.editing.as_ref().map(|(_, new)| *new);
        let title = match editing {
            Some(true) => "New alarm",
            Some(false) => "Alarm",
            None => IDENTITY.name,
        };
        if kit::header(
            ctx,
            icon,
            &Header {
                title,
                back: editing.is_some(),
                ..Header::default()
            },
        )
        .back
        {
            self.editing = None;
        }
        if editing.is_some() {
            self.edit(ctx);
            return;
        }
        kit::tabs(
            ctx,
            &[(Tab::Alarms, "Alarms"), (Tab::Pomodoro, "Pomodoro")],
            &mut self.tab,
        );
        match self.tab {
            Tab::Alarms => self.list(ctx),
            Tab::Pomodoro => self.pomodoro(ctx),
        }
    }
}
