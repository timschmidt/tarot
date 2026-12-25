//! The SIM card's PIN, asked for where the keypad would be.
use crate::{
    kit::{self, Tone},
    tel::{
        line::{Connection, Wish},
        modem::{Lock, sim_code},
    },
};
use eframe::egui;
use zeroize::Zeroize;

#[derive(Default)]
pub struct Form {
    pin: String,
    /// A new PIN's second writing.
    again: String,
    puk: String,
    /// A code is with the modem. Another one now would use up a try.
    waiting: bool,
}

impl Form {
    pub fn answered(&mut self, ctx: &egui::Context, result: Result<(), String>) {
        self.waiting = false;
        self.forget();
        if let Err(error) = result {
            kit::notice(ctx, error);
        }
    }

    fn forget(&mut self) {
        for code in [&mut self.pin, &mut self.again, &mut self.puk] {
            code.zeroize();
        }
    }

    /// Why the codes cannot be sent yet; nothing when they can.
    fn missing(&self, lock: Lock) -> Option<&'static str> {
        if lock == Lock::Puk && !sim_code(&self.puk, Lock::Puk) {
            return Some("The PUK has 8 digits.");
        }
        if !sim_code(&self.pin, Lock::Pin) {
            return Some("The PIN has 4 to 8 digits.");
        }
        (lock == Lock::Puk && self.pin != self.again).then_some("The new PINs are not the same.")
    }

    pub fn show(
        &mut self,
        ctx: &egui::Context,
        lock: Lock,
        tries: Option<u32>,
        connection: &Connection,
    ) {
        kit::scroll(ctx, "sim", |ui| {
            kit::section(
                ui,
                match lock {
                    Lock::Pin => "The SIM card asks for its PIN",
                    Lock::Puk => "The PIN was wrong too often",
                },
            );
            kit::inset(ui, |ui| {
                if lock == Lock::Puk {
                    ui.label("The PUK is on the card's papers, or your operator has it.");
                    kit::secret_field(ui, &mut self.puk, "PUK");
                    kit::secret_field(ui, &mut self.pin, "New PIN");
                    kit::secret_field(ui, &mut self.again, "New PIN again");
                } else {
                    kit::secret_field(ui, &mut self.pin, "PIN");
                }
                if let Some(text) = warning(lock, tries) {
                    ui.label(egui::RichText::new(text).color(kit::roles().destructive));
                }
                let missing = self.missing(lock);
                let label = if self.waiting {
                    "Unlocking…"
                } else {
                    "Unlock"
                };
                let button = ui
                    .add_enabled_ui(missing.is_none() && !self.waiting, |ui| {
                        kit::button_sized(
                            ui,
                            egui::vec2(ui.available_width(), 48.0),
                            None,
                            label,
                            Tone::Go,
                        )
                    })
                    .inner;
                kit::named(&button, "Unlock");
                if button.clicked() {
                    self.waiting = true;
                    let pin = std::mem::take(&mut self.pin);
                    connection.ask(match lock {
                        Lock::Pin => Wish::Pin(pin),
                        Lock::Puk => Wish::Puk(std::mem::take(&mut self.puk), pin),
                    });
                    self.forget();
                } else if let Some(missing) = missing.filter(|_| !self.pin.is_empty()) {
                    ui.label(
                        egui::RichText::new(missing)
                            .size(13.0)
                            .color(kit::roles().page_muted),
                    );
                }
            });
        });
    }
}

/// Said while there are few tries left. A card whose PUK was wrong too often is
/// lost for good.
fn warning(lock: Lock, tries: Option<u32>) -> Option<String> {
    let tries = tries.filter(|tries| *tries < 3)?;
    let left = match tries {
        1 => "One try is left.".to_owned(),
        tries => format!("{tries} tries are left."),
    };
    Some(match lock {
        Lock::Pin => left,
        Lock::Puk => format!("{left} Then the card is locked for good."),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_whole_codes_can_be_sent() {
        let mut form = Form::default();
        assert!(form.missing(Lock::Pin).is_some());
        form.pin = "1234".into();
        assert_eq!(form.missing(Lock::Pin), None);
        assert!(form.missing(Lock::Puk).unwrap().contains("PUK"));
        form.puk = "12345678".into();
        assert!(form.missing(Lock::Puk).unwrap().contains("same"));
        form.again = "1234".into();
        assert_eq!(form.missing(Lock::Puk), None);
    }

    #[test]
    fn few_tries_are_a_warning() {
        assert_eq!(warning(Lock::Pin, None), None);
        assert_eq!(warning(Lock::Pin, Some(3)), None);
        assert_eq!(warning(Lock::Pin, Some(1)).unwrap(), "One try is left.");
        assert!(warning(Lock::Puk, Some(2)).unwrap().contains("for good"));
    }
}
