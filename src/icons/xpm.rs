//! X PixMap, the oldest of the three formats that the icon theme specification allows. It is
//! C source, but only its strings are read; nothing here follows the C syntax any further.
use std::collections::HashMap;

/// XPM is for small pictures, and one pixel can take four bytes of text.
const MAX_SIDE: usize = 512;
const MAX_COLORS: usize = 4096;
const MAX_KEY: usize = 4;

pub struct Picture {
    pub width: usize,
    pub height: usize,
    /// Straight alpha; an XPM pixel is either opaque or not there.
    pub rgba: Vec<u8>,
}

pub fn read(bytes: &[u8]) -> Option<Picture> {
    let mut strings = Strings(bytes);
    let header = strings.next()?;
    let mut numbers = std::str::from_utf8(&header)
        .ok()?
        .split_ascii_whitespace()
        .map(str::parse::<usize>);
    let mut number = |limit: usize| {
        numbers
            .next()?
            .ok()
            .filter(|value| (1..=limit).contains(value))
    };
    let (width, height) = (number(MAX_SIDE)?, number(MAX_SIDE)?);
    let (count, key) = (number(MAX_COLORS)?, number(MAX_KEY)?);
    let mut colors = HashMap::with_capacity(count);
    for _ in 0..count {
        let line = strings.next()?;
        let (name, rest) = line.split_at_checked(key)?;
        colors.insert(
            name.to_owned(),
            color_line(std::str::from_utf8(rest).ok()?)?,
        );
    }
    let mut rgba = Vec::with_capacity(width * height * 4);
    for _ in 0..height {
        let line = strings.next()?;
        if line.len() != width * key {
            return None;
        }
        for name in line.chunks_exact(key) {
            rgba.extend_from_slice(colors.get(name)?);
        }
    }
    Some(Picture {
        width,
        height,
        rgba,
    })
}

/// The quoted strings of a C file, without those in comments.
struct Strings<'a>(&'a [u8]);
impl Iterator for Strings<'_> {
    type Item = Vec<u8>;
    fn next(&mut self) -> Option<Vec<u8>> {
        loop {
            let (first, rest) = self.0.split_first()?;
            self.0 = rest;
            match first {
                b'/' if rest.first() == Some(&b'*') => {
                    let end = rest.windows(2).skip(1).position(|two| two == b"*/")?;
                    self.0 = &rest[end + 3..];
                }
                b'"' => break,
                _ => {}
            }
        }
        let mut text = Vec::new();
        loop {
            let (first, rest) = self.0.split_first()?;
            self.0 = rest;
            match first {
                b'"' => return Some(text),
                b'\\' => {
                    let (escaped, rest) = rest.split_first()?;
                    text.push(*escaped);
                    self.0 = rest;
                }
                byte => text.push(*byte),
            }
        }
    }
}

/// A color has a value for each kind of screen: "c" for color, "g" and "g4" for greys, "m" for
/// black and white, and "s" is a name for it. A value can be of several words.
fn color_line(line: &str) -> Option<[u8; 4]> {
    let mut best: Option<(usize, String)> = None;
    let mut kind = None;
    let mut value = String::new();
    let mut take = |kind: Option<usize>, value: &mut String| {
        let value = std::mem::take(value);
        if let Some(kind) = kind
            && !value.is_empty()
            && best.as_ref().is_none_or(|(old, _)| kind < *old)
        {
            best = Some((kind, value));
        }
    };
    for word in line.split_ascii_whitespace() {
        let next = match word {
            "c" => Some(0),
            "g" => Some(1),
            "g4" => Some(2),
            "m" => Some(3),
            "s" => Some(4),
            _ => None,
        };
        // A kind is always followed by a value, so "c" right after a kind is the value.
        if let Some(next) = next
            && (kind.is_none() || !value.is_empty())
        {
            take(kind, &mut value);
            kind = Some(next);
        } else {
            value.push_str(word);
        }
    }
    take(kind, &mut value);
    let (kind, value) = best?;
    (kind < 4).then(|| color(&value.to_ascii_lowercase()))?
}

fn color(value: &str) -> Option<[u8; 4]> {
    if value == "none" {
        return Some([0; 4]);
    }
    if let Some(digits) = value.strip_prefix('#') {
        let each = digits.len() / 3;
        if !digits.len().is_multiple_of(3) || !(1..=4).contains(&each) || !digits.is_ascii() {
            return None;
        }
        let part = |at: usize| {
            let digits = &digits[at * each..(at + 1) * each];
            let value = u32::from_str_radix(digits, 16).ok()?;
            Some((value * 255 / (16u32.pow(each as u32) - 1)) as u8)
        };
        return Some([part(0)?, part(1)?, part(2)?, 255]);
    }
    let grey = value
        .strip_prefix("gray")
        .or_else(|| value.strip_prefix("grey"));
    if let Some(percent) = grey.and_then(|text| text.parse::<u32>().ok())
        && percent <= 100
    {
        let level = ((percent * 255 + 50) / 100) as u8;
        return Some([level, level, level, 255]);
    }
    let (_, value) = NAMES.iter().find(|(name, _)| *name == value)?;
    let [_, red, green, blue] = value.to_be_bytes();
    Some([red, green, blue, 255])
}

/// X11's names, as far as icons use them.
const NAMES: [(&str, u32); 54] = [
    ("black", 0x000000),
    ("white", 0xFFFFFF),
    ("gray", 0xBEBEBE),
    ("grey", 0xBEBEBE),
    ("lightgray", 0xD3D3D3),
    ("lightgrey", 0xD3D3D3),
    ("darkgray", 0xA9A9A9),
    ("darkgrey", 0xA9A9A9),
    ("dimgray", 0x696969),
    ("dimgrey", 0x696969),
    ("slategray", 0x708090),
    ("slategrey", 0x708090),
    ("gainsboro", 0xDCDCDC),
    ("whitesmoke", 0xF5F5F5),
    ("snow", 0xFFFAFA),
    ("ivory", 0xFFFFF0),
    ("beige", 0xF5F5DC),
    ("wheat", 0xF5DEB3),
    ("tan", 0xD2B48C),
    ("khaki", 0xF0E68C),
    ("red", 0xFF0000),
    ("darkred", 0x8B0000),
    ("firebrick", 0xB22222),
    ("tomato", 0xFF6347),
    ("coral", 0xFF7F50),
    ("salmon", 0xFA8072),
    ("pink", 0xFFC0CB),
    ("maroon", 0xB03060),
    ("magenta", 0xFF00FF),
    ("violet", 0xEE82EE),
    ("purple", 0xA020F0),
    ("orchid", 0xDA70D6),
    ("orange", 0xFFA500),
    ("darkorange", 0xFF8C00),
    ("gold", 0xFFD700),
    ("yellow", 0xFFFF00),
    ("lightyellow", 0xFFFFE0),
    ("brown", 0xA52A2A),
    ("sienna", 0xA0522D),
    ("chocolate", 0xD2691E),
    ("green", 0x00FF00),
    ("darkgreen", 0x006400),
    ("forestgreen", 0x228B22),
    ("seagreen", 0x2E8B57),
    ("limegreen", 0x32CD32),
    ("lightgreen", 0x90EE90),
    ("cyan", 0x00FFFF),
    ("turquoise", 0x40E0D0),
    ("blue", 0x0000FF),
    ("darkblue", 0x00008B),
    ("navy", 0x000080),
    ("royalblue", 0x4169E1),
    ("steelblue", 0x4682B4),
    ("lightblue", 0xADD8E6),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_with_names_greys_and_nothing() {
        let picture = read(
            br##"/* XPM */ static char * icon[] = { /* "not" this */
"3 2 5 1 0 0",
"  c None",
". s border m black c light blue",
"c c #F00",
"\" g gray50 m white",
"\\ c #000080008000",
" .c", "\"\\ " };"##,
        )
        .unwrap();
        assert_eq!((picture.width, picture.height), (3, 2));
        let pixels: Vec<_> = picture.rgba.as_chunks::<4>().0.to_vec();
        assert_eq!(pixels[0], [0; 4]);
        assert_eq!(pixels[1], [0xAD, 0xD8, 0xE6, 255]);
        assert_eq!(pixels[2], [255, 0, 0, 255]);
        assert_eq!(pixels[3], [128, 128, 128, 255]);
        assert_eq!(pixels[4], [0, 127, 127, 255]);
        assert_eq!(pixels[5], [0; 4]);
    }

    #[test]
    fn several_letters_for_a_pixel() {
        let picture = read(br##""2 1 2 2","aa c #010203","ab c white","abaa""##).unwrap();
        assert_eq!(picture.rgba, [255, 255, 255, 255, 1, 2, 3, 255]);
    }

    #[test]
    fn broken_and_huge_files_are_refused() {
        for text in [
            "",
            "\"",
            "/*",
            "/*/",
            "\"\\",
            "\"1 1 1\"",
            "\"0 1 1 1\",\"a c red\",\"\"",
            "\"100000 100000 1 1\",\"a c red\"",
            "\"1 1 99999 1\"",
            "\"1 1 1 9\"",
            "\"1 1 1 1\",\"\"",
            "\"1 1 1 1\",\"a\",\"a\"",
            "\"1 1 1 1\",\"a s red\",\"a\"",
            "\"1 1 1 1\",\"a c nosuchcolor\",\"a\"",
            "\"1 1 1 1\",\"a c #12\",\"a\"",
            "\"1 1 1 1\",\"a c #ééé\",\"a\"",
            "\"1 1 1 1\",\"a c red\",\"b\"",
            "\"1 1 1 1\",\"a c red\",\"aa\"",
            "\"1 2 1 1\",\"a c red\",\"a\"",
        ] {
            assert!(read(text.as_bytes()).is_none(), "{text}");
        }
    }
}
