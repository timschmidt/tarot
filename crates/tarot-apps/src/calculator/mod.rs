//! A calculator: the usual keys, the result as you type, and the last sum kept above.
mod eval;

use crate::kit::{self, App, Glyph, Header, Identity, Tone};
use eframe::egui::{self, vec2};
use eval::{Number, Op};
use tarot_ui::access;

pub static IDENTITY: Identity = Identity {
    id: "org.tarot.Calculator",
    name: "Calculator",
    icon: include_str!("../../assets/icons/calculator.svg"),
};

#[derive(Default)]
pub struct Calculator {
    first: Number,
    rest: Vec<(Op, Number)>,
    /// The last sum and its answer, shown above.
    last: Option<String>,
    /// The display shows an answer; a digit starts afresh, an operator goes on from it.
    answered: bool,
}

#[derive(Clone, Copy)]
enum Key {
    Digit(char),
    Point,
    Operator(Op),
    Percent,
    Sign,
    Clear,
    Delete,
    Equals,
}

const KEYS: [[(&str, Key); 4]; 5] = [
    [
        ("C", Key::Clear),
        ("⌫", Key::Delete),
        ("%", Key::Percent),
        ("÷", Key::Operator(Op::Divide)),
    ],
    [
        ("7", Key::Digit('7')),
        ("8", Key::Digit('8')),
        ("9", Key::Digit('9')),
        ("×", Key::Operator(Op::Multiply)),
    ],
    [
        ("4", Key::Digit('4')),
        ("5", Key::Digit('5')),
        ("6", Key::Digit('6')),
        ("−", Key::Operator(Op::Subtract)),
    ],
    [
        ("1", Key::Digit('1')),
        ("2", Key::Digit('2')),
        ("3", Key::Digit('3')),
        ("+", Key::Operator(Op::Add)),
    ],
    [
        ("±", Key::Sign),
        ("0", Key::Digit('0')),
        (".", Key::Point),
        ("=", Key::Equals),
    ],
];

impl Calculator {
    fn current(&mut self) -> &mut Number {
        match self.rest.last_mut() {
            Some((_, number)) => number,
            None => &mut self.first,
        }
    }

    fn expression(&self) -> String {
        let mut text = self.first.shown();
        for (op, number) in &self.rest {
            text += &format!(" {} {}", op.symbol(), number.shown());
        }
        text
    }

    fn answer(&self) -> Result<f64, eval::Problem> {
        eval::evaluate(&self.first, &self.rest)
    }

    fn press(&mut self, key: Key) {
        if self.answered && matches!(key, Key::Digit(_) | Key::Point) {
            *self = Self {
                last: self.last.take(),
                ..Self::default()
            };
        }
        self.answered = false;
        match key {
            Key::Digit(digit) => {
                let number = self.current();
                if number.percent || number.digits.len() >= 15 {
                    return;
                }
                if number.digits == "0" {
                    number.digits.clear();
                }
                number.digits.push(digit);
            }
            Key::Point => {
                let number = self.current();
                if !number.percent && !number.digits.contains('.') {
                    if number.digits.is_empty() {
                        number.digits.push('0');
                    }
                    number.digits.push('.');
                }
            }
            Key::Percent => {
                let number = self.current();
                if !number.digits.is_empty() {
                    number.percent = !number.percent;
                }
            }
            Key::Sign => {
                let number = self.current();
                number.negative = !number.negative;
            }
            Key::Operator(op) => match self.rest.last_mut() {
                // Two operators in a row: the second replaces the first.
                Some((last, number)) if number.digits.is_empty() => *last = op,
                _ => self.rest.push((op, Number::default())),
            },
            Key::Delete => {
                let number = self.current();
                if number.percent {
                    number.percent = false;
                } else if number.digits.pop().is_none() {
                    if number.negative {
                        number.negative = false;
                    } else {
                        self.rest.pop();
                    }
                }
            }
            Key::Clear => *self = Self::default(),
            Key::Equals => {
                if let Ok(value) = self.answer() {
                    self.last = Some(format!("{} =", self.expression()));
                    let shown = eval::format(value);
                    let plain = value.abs() < 1e15 && !shown.contains('^');
                    self.rest.clear();
                    self.first = Number {
                        digits: if plain {
                            format!("{}", value.abs())
                        } else {
                            String::new()
                        },
                        negative: value < 0.0,
                        percent: false,
                    };
                    if plain {
                        // The kept number is the readable one, not the float's long tail.
                        self.first.digits = shown.trim_start_matches('−').to_owned();
                    }
                    self.answered = true;
                }
            }
        }
    }
}

impl App for Calculator {
    fn update(&mut self, ctx: &egui::Context, icon: egui::TextureId) {
        kit::header(
            ctx,
            icon,
            &Header {
                title: IDENTITY.name,
                ..Header::default()
            },
        );
        let expression = self.expression();
        let answer = self.answer();
        egui::CentralPanel::default()
            .frame(
                egui::Frame::NONE
                    .fill(kit::roles().dark_page)
                    .inner_margin(10),
            )
            .show(ctx, |ui| {
                let gap = 8.0;
                let rows = KEYS.len() as f32;
                let display = (ui.available_height() * 0.28).clamp(90.0, 170.0);
                ui.allocate_ui(vec2(ui.available_width(), display), |ui| {
                    ui.with_layout(egui::Layout::top_down(egui::Align::Max), |ui| {
                        ui.set_min_height(display);
                        if let Some(last) = &self.last {
                            ui.label(
                                egui::RichText::new(last)
                                    .size(15.0)
                                    .color(kit::roles().secondary),
                            );
                        }
                        let size = if expression.chars().count() > 16 {
                            24.0
                        } else {
                            34.0
                        };
                        let shown = ui.add(
                            egui::Label::new(
                                egui::RichText::new(&expression)
                                    .size(size)
                                    .color(kit::roles().text),
                            )
                            .wrap(),
                        );
                        kit::readout(&shown, "Expression", true);
                        let under = match (&answer, self.rest.is_empty() || self.answered) {
                            (Err(problem), _) => problem.say().to_owned(),
                            (Ok(_), true) => String::new(),
                            (Ok(value), false) => format!("= {}", eval::format(*value)),
                        };
                        let said = ui.label(
                            egui::RichText::new(&under)
                                .size(20.0)
                                .color(kit::roles().secondary),
                        );
                        kit::readout(&said, "Answer", false);
                    });
                });
                ui.add_space(gap);
                // The rows' gaps are counted here; egui's own spacing would add to them.
                ui.spacing_mut().item_spacing.y = 0.0;
                let width = (ui.available_width() - 3.0 * gap) / 4.0;
                let height =
                    ((ui.available_height() - (rows - 1.0) * gap) / rows).clamp(36.0, 72.0);
                for (at, row) in KEYS.into_iter().enumerate() {
                    if at > 0 {
                        ui.add_space(gap);
                    }
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = gap;
                        for (label, key) in row {
                            let tone = match key {
                                Key::Equals => Tone::Go,
                                Key::Operator(_) | Key::Clear | Key::Delete | Key::Percent => {
                                    Tone::Plain
                                }
                                _ => Tone::Dark,
                            };
                            // The font has no ⌫; the kit draws it.
                            let glyph = matches!(key, Key::Delete).then_some(Glyph::Backspace);
                            let text = if glyph.is_some() { "" } else { label };
                            let response =
                                kit::button_sized(ui, vec2(width, height), glyph, text, tone);
                            kit::named(&response, label);
                            let spoken = match key {
                                Key::Delete => "Delete",
                                Key::Clear => "Clear",
                                Key::Sign => "Plus or minus",
                                _ => label,
                            };
                            access::name(&response, spoken);
                            if response.clicked() {
                                self.press(key);
                            }
                        }
                    });
                }
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn type_keys(calculator: &mut Calculator, keys: &str) {
        for symbol in keys.chars() {
            let key = KEYS
                .iter()
                .flatten()
                .find(|(label, _)| label.starts_with(symbol))
                .expect("a key")
                .1;
            calculator.press(key);
        }
    }

    #[test]
    fn keys_make_sums() {
        let mut calculator = Calculator::default();
        type_keys(&mut calculator, "12+3×4=");
        assert_eq!(calculator.first.shown(), "24");
        assert_eq!(calculator.last.as_deref(), Some("12 + 3 × 4 ="));
        // An operator goes on from the answer; a digit starts afresh.
        type_keys(&mut calculator, "÷2=");
        assert_eq!(calculator.first.shown(), "12");
        type_keys(&mut calculator, "7");
        assert_eq!(calculator.expression(), "7");
        // Operators replace each other, and Delete takes back what was typed.
        type_keys(&mut calculator, "+×9⌫5=");
        assert_eq!(calculator.first.shown(), "35");
        type_keys(&mut calculator, "C0.1+0.2=");
        assert_eq!(calculator.first.shown(), "0.3");
        type_keys(&mut calculator, "C5±×3=");
        assert_eq!(calculator.first.shown(), "−15");
    }
}
