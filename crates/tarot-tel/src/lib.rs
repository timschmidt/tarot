//! Calls, numbers and the address book. Tarot's phone apps use it, and so does the
//! lock screen, which must answer a call without an unlock.
pub mod audio;
pub mod contacts;
pub mod modem;

/// A number as the network takes it: digits, an optional leading +, and * or #
/// for service codes. Spaces and dashes that people write are dropped.
pub fn dialable(number: &str) -> Option<String> {
    let mut digits = String::new();
    for (at, character) in number.trim().chars().enumerate() {
        match character {
            '0'..='9' | '*' | '#' => digits.push(character),
            '+' if at == 0 => digits.push('+'),
            ' ' | '-' | '.' | '(' | ')' | '/' => {}
            _ => return None,
        }
    }
    let count = digits.chars().filter(char::is_ascii_digit).count();
    (1..=20).contains(&count).then_some(digits)
}

/// Whether two numbers reach the same phone: the same last nine digits, or the
/// same whole number if it is shorter.
pub fn same_number(a: &str, b: &str) -> bool {
    let tail = |number: &str| {
        let digits: Vec<char> = number.chars().filter(char::is_ascii_digit).collect();
        digits[digits.len().saturating_sub(9)..]
            .iter()
            .collect::<String>()
    };
    let (a, b) = (tail(a), tail(b));
    !a.is_empty() && a == b
}

/// How many texts the network makes of this one. Text in the phone network's own
/// alphabet has room for 160 characters, any other for 70; parts of a longer one lose
/// a little to their numbering.
pub fn text_parts(text: &str) -> usize {
    const PLAIN: &str = "@£$¥èéùìòÇ\nØø\rÅåΔ_ΦΓΛΩΠΨΣΘΞÆæßÉ !\"#¤%&'()*+,-./0123456789:;<=>?¡\
        ABCDEFGHIJKLMNOPQRSTUVWXYZÄÖÑÜ§¿abcdefghijklmnopqrstuvwxyzäöñüà";
    // These take two places.
    const WIDE: &str = "^{}\\[~]|€\u{c}";
    let places = text.chars().try_fold(0, |sum, character| {
        if PLAIN.contains(character) {
            Some(sum + 1)
        } else if WIDE.contains(character) {
            Some(sum + 2)
        } else {
            None
        }
    });
    let (length, whole, part) = match places {
        Some(length) => (length, 160, 153),
        None => (text.encode_utf16().count(), 70, 67),
    };
    if length <= whole {
        1
    } else {
        length.div_ceil(part)
    }
}

/// A number written for reading: groups, not one long row of digits.
pub fn readable(number: &str) -> String {
    let Some(digits) = dialable(number) else {
        return number.to_owned();
    };
    if let Some(rest) = digits.strip_prefix("+1").filter(|rest| rest.len() == 10) {
        return format!("+1 {} {} {}", &rest[..3], &rest[3..6], &rest[6..]);
    }
    if digits.len() == 10 && !digits.starts_with(['0', '+']) {
        return format!("({}) {}-{}", &digits[..3], &digits[3..6], &digits[6..]);
    }
    digits
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_cleaned_and_matched() {
        assert_eq!(dialable(" +1 (555) 010-9999 ").unwrap(), "+15550109999");
        assert_eq!(dialable("*#06#").unwrap(), "*#06#");
        for bad in ["", "1+2", "call me", "+", &"1".repeat(21)] {
            assert_eq!(dialable(bad), None, "{bad}");
        }
        assert!(same_number("+44 20 7946 0958", "020 7946 0958"));
        assert!(!same_number("911", "112"));
        assert!(!same_number("", ""));
        assert_eq!(readable("+15550109999"), "+1 555 010 9999");
        assert_eq!(readable("5550109999"), "(555) 010-9999");
        assert_eq!(readable("112"), "112");
    }

    #[test]
    fn long_and_foreign_texts_are_counted_in_parts() {
        assert_eq!(text_parts(""), 1);
        assert_eq!(text_parts(&"a".repeat(160)), 1);
        assert_eq!(text_parts(&"a".repeat(161)), 2);
        assert_eq!(text_parts(&"€".repeat(81)), 2);
        assert_eq!(text_parts(&"ж".repeat(70)), 1);
        assert_eq!(text_parts(&"ж".repeat(71)), 2);
        assert_eq!(text_parts(&"😀".repeat(36)), 2);
    }
}
