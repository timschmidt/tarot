//! Output scale in 1/120 steps, the unit of Wayland's `wp_fractional_scale_v1`.
//! Keeping the exact numerator lets the compositor and its clients agree on
//! every buffer size instead of comparing rounded floating-point factors.
use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error as _};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub struct Scale(u32);

impl Scale {
    pub const DENOMINATOR: u32 = 120;
    pub const ONE: Self = Self(Self::DENOMINATOR);
    const MAX: u32 = 4 * Self::DENOMINATOR;

    pub const fn from_120ths(value: u32) -> Option<Self> {
        if value >= Self::DENOMINATOR && value <= Self::MAX {
            Some(Self(value))
        } else {
            None
        }
    }

    pub const fn from_integer(value: u32) -> Option<Self> {
        match value.checked_mul(Self::DENOMINATOR) {
            Some(value) => Self::from_120ths(value),
            None => None,
        }
    }

    /// Accepts only factors that are exact multiples of 1/120.
    pub fn from_factor(value: f64) -> Option<Self> {
        let parts = value * f64::from(Self::DENOMINATOR);
        let rounded = parts.round();
        // The cast saturates and from_120ths rejects everything out of range.
        ((parts - rounded).abs() < 1e-6)
            .then(|| Self::from_120ths(rounded as u32))
            .flatten()
    }

    pub const fn in_120ths(self) -> u32 {
        self.0
    }

    pub fn factor(self) -> f64 {
        f64::from(self.0) / f64::from(Self::DENOMINATOR)
    }

    /// The whole number advertised to clients without fractional scaling, which
    /// then draw at least as many pixels as the panel has.
    pub const fn integer_ceil(self) -> u32 {
        self.0.div_ceil(Self::DENOMINATOR)
    }

    /// Whole logical units that cover this many panel pixels.
    pub fn cover(self, pixels: u32) -> u32 {
        (u64::from(pixels) * u64::from(Self::DENOMINATOR)).div_ceil(u64::from(self.0)) as u32
    }

    /// Buffer pixels for a whole logical length, rounded half away from zero as
    /// the fractional-scale protocol requires.
    pub fn buffer(self, logical: u32) -> u32 {
        let parts = u64::from(logical) * u64::from(self.0) + u64::from(Self::DENOMINATOR / 2);
        u32::try_from(parts / u64::from(Self::DENOMINATOR)).unwrap_or(u32::MAX)
    }
}

impl Default for Scale {
    fn default() -> Self {
        Self::ONE
    }
}

impl std::fmt::Display for Scale {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{}", self.factor())
    }
}

const EXPECTED: &str = "Expected a scale from 1 to 4 in steps of 1/120, such as 1.5";

impl std::str::FromStr for Scale {
    type Err = String;
    fn from_str(value: &str) -> Result<Self, Self::Err> {
        value
            .parse()
            .ok()
            .and_then(Self::from_factor)
            .ok_or_else(|| EXPECTED.into())
    }
}

impl Serialize for Scale {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        if self.0.is_multiple_of(Self::DENOMINATOR) {
            serializer.serialize_u32(self.0 / Self::DENOMINATOR)
        } else {
            serializer.serialize_f64(self.factor())
        }
    }
}

impl<'de> Deserialize<'de> for Scale {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Number {
            Integer(u32),
            Factor(f64),
        }
        match Number::deserialize(deserializer)? {
            Number::Integer(value) => Self::from_integer(value),
            Number::Factor(value) => Self::from_factor(value),
        }
        .ok_or_else(|| D::Error::custom(EXPECTED))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_exact_bounded_factors_are_scales() {
        for (text, parts) in [
            ("1", 120),
            ("1.5", 180),
            ("2", 240),
            ("1.25", 150),
            ("4", 480),
        ] {
            let scale: Scale = text.parse().unwrap();
            assert_eq!(scale.in_120ths(), parts);
            assert_eq!(scale.to_string(), text);
        }
        for text in [
            "0", "0.99", "4.01", "1.501", "-2", "NaN", "inf", "1e30", "", "2x",
        ] {
            assert!(text.parse::<Scale>().is_err(), "{text}");
        }
        assert_eq!(Scale::from_integer(u32::MAX), None);
    }

    #[test]
    fn every_panel_is_covered_by_less_than_one_spare_unit() {
        for parts in Scale::DENOMINATOR..=Scale::MAX {
            let scale = Scale::from_120ths(parts).unwrap();
            for pixels in [1, 240, 480, 720, 853, 854, 1440, 4096] {
                let logical = scale.cover(pixels);
                assert!(scale.buffer(logical) >= pixels, "{scale} {pixels}");
                assert!(f64::from(logical - 1) * scale.factor() < f64::from(pixels));
            }
        }
    }

    #[test]
    fn integer_scales_keep_whole_panels_exact() {
        let two = Scale::from_integer(2).unwrap();
        assert_eq!((two.cover(720), two.cover(1440)), (360, 720));
        assert_eq!((two.buffer(360), two.buffer(720)), (720, 1440));
        assert_eq!(two.integer_ceil(), 2);
        let half = Scale::from_120ths(180).unwrap();
        assert_eq!((half.cover(480), half.cover(854)), (320, 570));
        assert_eq!((half.buffer(320), half.buffer(570)), (480, 855));
        assert_eq!(half.integer_ceil(), 2);
    }

    #[test]
    fn whole_scales_stay_integers_in_status_and_profiles() {
        let two = Scale::from_integer(2).unwrap();
        assert_eq!(serde_json::to_string(&two).unwrap(), "2");
        assert_eq!(serde_json::from_str::<Scale>("2").unwrap(), two);
        let half: Scale = serde_json::from_str("1.5").unwrap();
        assert_eq!(serde_json::to_string(&half).unwrap(), "1.5");
        for text in ["0", "5", "1.51", "-1", "\"2\"", "null"] {
            assert!(serde_json::from_str::<Scale>(text).is_err(), "{text}");
        }
    }
}
