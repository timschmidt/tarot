//! Fingerprints: the fingers kept on this phone's reader, adding one, and a check.
//! Through fprintd's interface, so it works with any reader that has one.
mod fprint;

use crate::kit::{self, App, Command, Glyph, Header, Identity, Row, Tasks};
use eframe::egui;
use fprint::Step;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering::Relaxed},
};

pub static IDENTITY: Identity = Identity {
    id: "org.tarot.Fingerprints",
    name: "Fingerprints",
    icon: include_str!("../../assets/icons/fingerprints.svg"),
};

enum Heard {
    Kept(Result<Vec<String>, String>),
    Step(Step),
    Deleted(Result<(), String>),
    Checked(Result<Option<bool>, String>),
}

#[derive(Clone, PartialEq)]
enum Page {
    List,
    Choose,
    /// The finger, the progress, and what to do now.
    Enrolling {
        finger: String,
        progress: (u32, Option<u32>),
        words: String,
        finished: Option<Result<(), String>>,
    },
    Checking {
        result: Option<Result<bool, String>>,
    },
}

pub struct Fingerprints {
    tasks: Tasks<Heard>,
    kept: Option<Result<Vec<String>, String>>,
    page: Page,
    stop: Arc<AtomicBool>,
    removing: Option<String>,
}

impl Fingerprints {
    pub fn new(ctx: &egui::Context) -> Self {
        let mut app = Self {
            tasks: Tasks::new(ctx),
            kept: None,
            page: Page::List,
            stop: Arc::default(),
            removing: None,
        };
        app.refresh();
        app
    }

    fn refresh(&mut self) {
        self.tasks
            .spawn(|| Heard::Kept(fprint::list().map_err(|error| format!("{error:#}"))));
    }

    /// Stop whatever the reader is doing for us.
    fn halt(&mut self) {
        self.stop.store(true, Relaxed);
    }

    fn enroll(&mut self, finger: &str) {
        self.halt();
        let stop = Arc::new(AtomicBool::new(false));
        self.stop = stop.clone();
        self.page = Page::Enrolling {
            finger: finger.into(),
            progress: (0, None),
            words: "Touch the reader".into(),
            finished: None,
        };
        let reporter = self.tasks.reporter();
        let finger = finger.to_owned();
        std::thread::spawn(move || {
            let tell = |step| {
                reporter.send(Heard::Step(step));
            };
            if let Err(error) = fprint::enroll(&finger, stop, tell) {
                reporter.send(Heard::Step(Step::Done(Err(format!("{error:#}")))));
            }
        });
    }

    fn check(&mut self) {
        self.halt();
        let stop = Arc::new(AtomicBool::new(false));
        self.stop = stop.clone();
        self.page = Page::Checking { result: None };
        let reporter = self.tasks.reporter();
        std::thread::spawn(move || {
            reporter.send(Heard::Checked(
                fprint::check(stop).map_err(|error| format!("{error:#}")),
            ));
        });
    }

    fn list(&mut self, ctx: &egui::Context) {
        let kept = match &self.kept {
            Some(Ok(kept)) => kept.clone(),
            Some(Err(error)) => {
                let error = error.clone();
                kit::page(ctx, |ui| {
                    kit::empty(ui, Glyph::Warning, "No fingerprint reader", &error)
                });
                return;
            }
            None => {
                kit::page(ctx, |ui| {
                    kit::empty(ui, Glyph::Clock, "Asking the reader…", "")
                });
                return;
            }
        };
        let mut commands = vec![Command::new(Glyph::Plus, "Add a fingerprint")];
        if !kept.is_empty() {
            commands.push(Command::new(Glyph::Check, "Check a finger"));
        }
        match kit::footer(ctx, &commands) {
            Some(0) => self.page = Page::Choose,
            Some(_) => self.check(),
            None => {}
        }
        if let Some(finger) = self.removing.clone() {
            match kit::confirm(
                ctx,
                &format!("Forget {}?", fprint::shown(&finger).to_lowercase()),
                "It will no longer be known.",
                "Forget",
            ) {
                Some(true) => {
                    self.removing = None;
                    self.tasks.spawn(move || {
                        Heard::Deleted(
                            fprint::delete(&finger).map_err(|error| format!("{error:#}")),
                        )
                    });
                }
                Some(false) => self.removing = None,
                None => {}
            }
        }
        if kept.is_empty() {
            kit::page(ctx, |ui| {
                kit::empty(
                    ui,
                    Glyph::Fingerprint,
                    "No fingerprints",
                    "Add one with the plus below.",
                )
            });
            return;
        }
        kit::scroll(ctx, "kept", |ui| {
            for finger in &kept {
                let touch = Row::new(fprint::shown(finger))
                    .glyph(Glyph::Fingerprint)
                    .command(Glyph::Trash, "Forget")
                    .show(ui, finger);
                if touch.command {
                    self.removing = Some(finger.clone());
                }
            }
        });
    }

    fn choose(&mut self, ctx: &egui::Context) {
        let kept = self.kept.clone().and_then(Result::ok).unwrap_or_default();
        kit::scroll(ctx, "choose", |ui| {
            kit::section(ui, "Which finger?");
            for (name, shown) in fprint::FINGERS {
                if kept.iter().any(|finger| finger == name) {
                    continue;
                }
                if Row::new(shown).show(ui, name).opened {
                    self.enroll(name);
                }
            }
        });
    }

    fn enrolling(&mut self, ctx: &egui::Context) {
        let Page::Enrolling {
            finger,
            progress,
            words,
            finished,
        } = self.page.clone()
        else {
            return;
        };
        let label = if finished.is_some() { "Done" } else { "Cancel" };
        if kit::footer(
            ctx,
            &[Command::new(
                if finished.is_some() {
                    Glyph::Check
                } else {
                    Glyph::Close
                },
                label,
            )],
        )
        .is_some()
        {
            self.halt();
            self.page = Page::List;
            self.refresh();
            return;
        }
        kit::page(ctx, |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space(20.0);
                ui.label(egui::RichText::new(fprint::shown(&finger)).size(22.0));
                ui.add_space(16.0);
                let (glyph, colour) = match &finished {
                    Some(Ok(())) => (Glyph::Check, kit::roles().accent),
                    Some(Err(_)) => (Glyph::Warning, kit::roles().destructive),
                    None => (Glyph::Fingerprint, kit::roles().page_muted),
                };
                let (rect, _) =
                    ui.allocate_exact_size(egui::vec2(96.0, 96.0), egui::Sense::hover());
                glyph.paint(ui.painter(), rect.center(), 80.0, colour);
                ui.add_space(12.0);
                let said = match &finished {
                    Some(Ok(())) => "Kept on this phone.".to_owned(),
                    Some(Err(error)) => error.clone(),
                    None => words.clone(),
                };
                let shown = ui.label(egui::RichText::new(&said).size(18.0));
                kit::readout(&shown, "Instructions", true);
                if finished.is_none() {
                    let (taken, of) = progress;
                    let line = match of {
                        Some(of) => format!("{taken} of {of} touches"),
                        None if taken > 0 => format!("{taken} touches so far"),
                        None => "Touch, lift, and touch again until this says it is done.".into(),
                    };
                    ui.label(
                        egui::RichText::new(line)
                            .size(15.0)
                            .color(kit::roles().page_muted),
                    );
                    if let Some(of) = of.filter(|of| *of > 0) {
                        ui.add_space(8.0);
                        ui.add(
                            egui::ProgressBar::new(taken as f32 / of as f32).desired_width(220.0),
                        );
                    }
                }
            });
        });
    }

    fn checking(&mut self, ctx: &egui::Context) {
        let Page::Checking { result } = self.page.clone() else {
            return;
        };
        if kit::footer(
            ctx,
            &[Command::new(
                Glyph::Close,
                if result.is_some() { "Done" } else { "Cancel" },
            )],
        )
        .is_some()
        {
            self.halt();
            self.page = Page::List;
            return;
        }
        let said = match result {
            None => "Touch the reader".to_owned(),
            Some(Ok(true)) => "That finger is known.".into(),
            Some(Ok(false)) => "That finger is not known.".into(),
            Some(Err(error)) => error,
        };
        kit::page(ctx, |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space(60.0);
                let shown = ui.label(egui::RichText::new(said).size(20.0));
                kit::readout(&shown, "Result", true);
            });
        });
    }
}

impl App for Fingerprints {
    fn update(&mut self, ctx: &egui::Context, icon: egui::TextureId) {
        while let Some(heard) = self.tasks.poll() {
            match heard {
                Heard::Kept(kept) => self.kept = Some(kept),
                Heard::Deleted(result) => {
                    if let Err(error) = result {
                        kit::notice(ctx, error);
                    }
                    self.refresh();
                }
                Heard::Checked(result) => {
                    if let Page::Checking { result: shown } = &mut self.page {
                        *shown = match result {
                            Ok(Some(known)) => Some(Ok(known)),
                            Ok(None) => None,
                            Err(error) => Some(Err(error)),
                        };
                    }
                }
                Heard::Step(step) => {
                    if let Page::Enrolling {
                        progress,
                        words,
                        finished,
                        ..
                    } = &mut self.page
                    {
                        match step {
                            Step::Progress(taken, of) => {
                                *progress = (taken, of);
                                if taken > 0 {
                                    *words = "Lift your finger, then touch again".into();
                                }
                            }
                            Step::Again(said) => *words = said.into(),
                            Step::Done(result) => *finished = Some(result),
                        }
                    }
                }
            }
        }
        let back = self.page != Page::List;
        let title = match &self.page {
            Page::Choose => "Add a fingerprint",
            Page::Enrolling { .. } => "Adding",
            Page::Checking { .. } => "Check",
            Page::List => IDENTITY.name,
        };
        if kit::header(
            ctx,
            icon,
            &Header {
                title,
                back,
                ..Header::default()
            },
        )
        .back
        {
            self.halt();
            self.page = Page::List;
            self.refresh();
        }
        match self.page {
            Page::List => self.list(ctx),
            Page::Choose => self.choose(ctx),
            Page::Enrolling { .. } => self.enrolling(ctx),
            Page::Checking { .. } => self.checking(ctx),
        }
    }

    fn closing(&mut self) {
        self.halt();
    }
}
