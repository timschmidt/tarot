use super::*;

const ROWS: [&str; 3] = ["qwertyuiop", "asdfghjkl", "zxcvbnm"];

/// Tarot's letter keys on a panel this many units wide.
fn keys(width: f32) -> Keys {
    let pitch = (width / 10.0, 50.0);
    let centers = ROWS.iter().enumerate().flat_map(move |(row, letters)| {
        let inset = (10 - letters.len()) as f32 * 0.5 + 0.5;
        letters.chars().enumerate().map(move |(column, letter)| {
            let x = (inset + column as f32) * pitch.0;
            (letter, (x, 60.0 + row as f32 * pitch.1))
        })
    });
    Keys::new(pitch, centers)
}

/// Deterministic noise, so a failure always reproduces.
struct Noise(u64);
impl Noise {
    fn uniform(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 40) as f32 / (1u64 << 24) as f32
    }
    /// Roughly normal with the given deviation.
    fn around(&mut self, deviation: f32) -> f32 {
        ((0..12).map(|_| self.uniform()).sum::<f32>() - 6.0) * deviation
    }
}

/// A plausible swipe: each key missed by a little, corners rounded, sampled as a
/// touchscreen would.
fn swipe(keys: &Keys, word: &str, noise: &mut Noise, deviation: f32) -> Vec<(f32, f32)> {
    let mut route = Vec::new();
    assert!(keys.route(word, &mut route), "{word}");
    for point in &mut route {
        point.0 += noise.around(deviation);
        point.1 += noise.around(deviation);
    }
    let mut path = vec![route[0]];
    for pair in route.windows(2) {
        let steps = (distance(pair[0], pair[1]) / 0.15).ceil().max(1.0) as usize;
        path.extend((1..=steps).map(|step| {
            let along = step as f32 / steps as f32;
            (
                pair[0].0 + (pair[1].0 - pair[0].0) * along,
                pair[0].1 + (pair[1].1 - pair[0].1) * along,
            )
        }));
    }
    let last = path.len() - 1;
    (0..path.len())
        .map(|at| {
            let reach = 2.min(at).min(last - at);
            let around = &path[at - reach..=at + reach];
            let count = around.len() as f32;
            (
                around.iter().map(|p| p.0).sum::<f32>() / count * keys.pitch.0,
                around.iter().map(|p| p.1).sum::<f32>() / count * keys.pitch.1,
            )
        })
        .collect()
}

#[test]
fn careful_swipes_give_the_intended_word() {
    for width in [310.0, 350.0, 560.0] {
        let keys = keys(width);
        for word in [
            "the", "and", "hello", "world", "phone", "keyboard", "swipe", "tarot", "don't",
            "morning", "message", "question", "people", "London", "because",
        ] {
            let path = swipe(&keys, word, &mut Noise(1), 0.0);
            let found = recognize(english(), &keys, &path, 4);
            assert_eq!(found.first(), Some(&word), "{word} at {width}: {found:?}");
        }
    }
}

#[test]
fn sloppy_swipes_of_common_words_are_usually_right_and_nearly_always_offered() {
    let keys = keys(310.0);
    let mut noise = Noise(0x7a40_7000);
    let common: Vec<&str> = include_str!("../assets/en_US.txt")
        .lines()
        .filter_map(|line| line.split_once(' '))
        .map(|(_, word)| word)
        .filter(|word| word.len() >= 3 && word.bytes().all(|byte| byte.is_ascii_lowercase()))
        .take(1500)
        .collect();
    let (mut first, mut offered) = (0, 0);
    for word in &common {
        let path = swipe(&keys, word, &mut noise, 0.22);
        let found = recognize(english(), &keys, &path, 4);
        first += usize::from(found.first() == Some(word));
        offered += usize::from(found.contains(word));
    }
    let share = |count: usize| count as f32 / common.len() as f32;
    println!("first {:.3}, offered {:.3}", share(first), share(offered));
    assert!(share(first) >= 0.88, "{}", share(first));
    assert!(share(offered) >= 0.98, "{}", share(offered));
}

#[test]
fn taps_flat_input_and_unusable_points_give_no_word() {
    let keys = keys(350.0);
    let here = (100.0, 100.0);
    for path in [
        vec![],
        vec![here],
        vec![here; 600],
        vec![here, (101.0, 101.0)],
        vec![(f32::NAN, 1.0), (f32::INFINITY, 2.0), here],
        vec![(-1e30, 1e30), (1e30, -1e30)],
        vec![(9000.0, 9000.0), (9400.0, 9000.0)],
    ] {
        assert!(recognize(english(), &keys, &path, 4).is_empty(), "{path:?}");
    }
    let none = Keys::new((0.0, f32::NAN), []);
    assert!(recognize(english(), &none, &[(0.0, 0.0), (50.0, 0.0)], 4).is_empty());
}

#[test]
fn the_word_list_is_complete_and_malformed_lines_are_skipped() {
    let words = include_str!("../assets/en_US.txt").lines().count();
    // Single letters other than these have no swipe.
    assert!(english().len() > words - 40 && english().len() > 30_000);
    let lexicon = Lexicon::parse("5 ab\nx cd\n300 ef\n7\n\n9 g\n9 h-i\n9 naïve\n9 don't\n");
    assert_eq!(lexicon.len(), 2);
    assert!(!lexicon.is_empty());
}

#[test]
fn very_long_input_is_bounded_and_still_recognized() {
    let keys = keys(350.0);
    let short = swipe(&keys, "keyboard", &mut Noise(3), 0.05);
    let long: Vec<_> = short
        .windows(2)
        .flat_map(|pair| {
            (0..400).map(move |step| {
                let along = step as f32 / 400.0;
                (
                    pair[0].0 + (pair[1].0 - pair[0].0) * along,
                    pair[0].1 + (pair[1].1 - pair[0].1) * along,
                )
            })
        })
        .collect();
    assert!(long.len() > 10_000);
    assert!(recognize(english(), &keys, &long, 4).contains(&"keyboard"));
}

#[test]
fn a_word_that_is_listed_twice_is_offered_once() {
    let keys = keys(360.0);
    let path = swipe(&keys, "pot", &mut Noise(7), 0.0);
    // Between the two in likelihood comes another word.
    let lexicon = Lexicon::parse("250 pot\n150 pit\n20 pot\n");
    assert_eq!(recognize(&lexicon, &keys, &path, 4), ["pot", "pit"]);
}
