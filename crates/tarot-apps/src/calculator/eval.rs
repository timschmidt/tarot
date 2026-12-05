//! Arithmetic as a phone's calculator does it: the usual precedence, and a percent
//! that means "of the number before" after + and −.

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Op {
    Add,
    Subtract,
    Multiply,
    Divide,
}

impl Op {
    pub fn symbol(self) -> char {
        match self {
            Op::Add => '+',
            Op::Subtract => '−',
            Op::Multiply => '×',
            Op::Divide => '÷',
        }
    }
}

/// A number as it was typed, with a percent sign after it or not.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Number {
    pub digits: String,
    pub negative: bool,
    pub percent: bool,
}

impl Number {
    fn value(&self) -> Option<f64> {
        let digits = if self.digits.is_empty() || self.digits == "." {
            "0"
        } else {
            &self.digits
        };
        let value: f64 = digits.parse().ok()?;
        Some(if self.negative { -value } else { value })
    }

    pub fn shown(&self) -> String {
        let mut text = String::new();
        if self.negative {
            text.push('−');
        }
        text += if self.digits.is_empty() {
            "0"
        } else {
            &self.digits
        };
        if self.percent {
            text.push('%');
        }
        text
    }
}

#[derive(Debug, PartialEq)]
pub enum Problem {
    DivideByZero,
    TooLarge,
}

impl Problem {
    pub fn say(&self) -> &'static str {
        match self {
            Problem::DivideByZero => "Cannot divide by zero",
            Problem::TooLarge => "Too large",
        }
    }
}

/// The value of first (op number)*. Percent after + or − is of the running total.
pub fn evaluate(first: &Number, rest: &[(Op, Number)]) -> Result<f64, Problem> {
    let plain = |number: &Number| {
        let value = number.value().unwrap_or(0.0);
        if number.percent { value / 100.0 } else { value }
    };
    // Sums of products: `total` holds what is added up, `term` the product in hand.
    let mut total = 0.0;
    let mut term = plain(first);
    for (op, number) in rest {
        let value = number.value().unwrap_or(0.0);
        match op {
            Op::Add | Op::Subtract => {
                total += term;
                // 200 + 10% is 220: ten percent of what came before.
                let value = if number.percent {
                    total * value / 100.0
                } else {
                    value
                };
                term = if *op == Op::Add { value } else { -value };
            }
            Op::Multiply => term *= plain(number),
            Op::Divide => {
                let divisor = plain(number);
                if divisor == 0.0 {
                    return Err(Problem::DivideByZero);
                }
                term /= divisor;
            }
        }
    }
    let result = total + term;
    if result.is_finite() {
        Ok(result)
    } else {
        Err(Problem::TooLarge)
    }
}

/// Twelve significant digits, without trailing zeros; very large or small in powers of ten.
pub fn format(value: f64) -> String {
    if value == 0.0 {
        return "0".into();
    }
    let magnitude = value.abs();
    let text = if !(1e-7..1e15).contains(&magnitude) {
        let text = format!("{value:.10e}");
        let (mantissa, exponent) = text.split_once('e').unwrap_or((&text, "0"));
        let mantissa = mantissa.trim_end_matches('0').trim_end_matches('.');
        format!("{mantissa}×10^{exponent}")
    } else {
        let decimals = (11 - magnitude.log10().floor() as i32).clamp(0, 15) as usize;
        let text = format!("{value:.decimals$}");
        if text.contains('.') {
            text.trim_end_matches('0').trim_end_matches('.').to_owned()
        } else {
            text
        }
    };
    text.replace('-', "−")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn number(text: &str) -> Number {
        Number {
            percent: text.ends_with('%'),
            negative: text.starts_with('-'),
            digits: text
                .trim_start_matches('-')
                .trim_end_matches('%')
                .to_owned(),
        }
    }

    fn calc(first: &str, rest: &[(Op, &str)]) -> Result<f64, Problem> {
        let rest: Vec<_> = rest.iter().map(|(op, text)| (*op, number(text))).collect();
        evaluate(&number(first), &rest)
    }

    #[test]
    fn precedence_and_percent_are_as_on_a_phone() {
        assert_eq!(calc("2", &[(Op::Add, "3"), (Op::Multiply, "4")]), Ok(14.0));
        assert_eq!(
            calc(
                "10",
                &[(Op::Subtract, "4"), (Op::Divide, "2"), (Op::Add, "1")]
            ),
            Ok(9.0)
        );
        assert_eq!(calc("200", &[(Op::Add, "10%")]), Ok(220.0));
        assert_eq!(calc("200", &[(Op::Subtract, "10%")]), Ok(180.0));
        assert_eq!(calc("50", &[(Op::Multiply, "10%")]), Ok(5.0));
        assert_eq!(calc("-3", &[(Op::Multiply, "-2")]), Ok(6.0));
        assert_eq!(calc("1", &[(Op::Divide, "0")]), Err(Problem::DivideByZero));
        assert_eq!(calc(".", &[]), Ok(0.0));
    }

    #[test]
    fn results_read_well() {
        assert_eq!(format(0.1 + 0.2), "0.3");
        assert_eq!(format(1.0 / 3.0), "0.333333333333");
        assert_eq!(format(-2.5), "−2.5");
        assert_eq!(format(123456789.0), "123456789");
        assert_eq!(format(1e20), "1×10^20");
        assert_eq!(format(2.5e-9), "2.5×10^−9");
    }
}
