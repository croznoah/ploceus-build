//! Units are part of the type of a number. Internally lengths are mm and angles radians.
//!
//! A bare number takes the unit its use expects: a length where a length is expected
//! (mm), an angle where an angle is expected (degrees), a count where a count is expected.
//! So `h: 5` and `h: 5 mm` mean the same, and `5 mm + 30 deg` is an error.

use std::fmt;

/// Physical dimension as exponents of length and angle.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Dim {
    pub length: i8,
    pub angle: i8,
}

impl Dim {
    pub const NONE: Dim = Dim { length: 0, angle: 0 };
    pub const LENGTH: Dim = Dim { length: 1, angle: 0 };
    pub const AREA: Dim = Dim { length: 2, angle: 0 };
    pub const VOLUME: Dim = Dim { length: 3, angle: 0 };
    pub const ANGLE: Dim = Dim { length: 0, angle: 1 };

    pub fn times(self, o: Dim) -> Dim {
        Dim { length: self.length + o.length, angle: self.angle + o.angle }
    }
    pub fn per(self, o: Dim) -> Dim {
        Dim { length: self.length - o.length, angle: self.angle - o.angle }
    }
}

impl fmt::Display for Dim {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let s = match (self.length, self.angle) {
            (0, 0) => "a plain number".to_string(),
            (1, 0) => "a length".to_string(),
            (2, 0) => "an area".to_string(),
            (3, 0) => "a volume".to_string(),
            (0, 1) => "an angle".to_string(),
            (l, a) => format!("mm^{l} rad^{a}"),
        };
        f.write_str(&s)
    }
}

/// (scale to internal units, dimension) of a unit word.
pub fn unit(word: &str) -> Option<(f64, Dim)> {
    Some(match word {
        "mm" => (1.0, Dim::LENGTH),
        "cm" => (10.0, Dim::LENGTH),
        "m" => (1000.0, Dim::LENGTH),
        "inch" => (25.4, Dim::LENGTH),
        "deg" => (std::f64::consts::PI / 180.0, Dim::ANGLE),
        "rad" => (1.0, Dim::ANGLE),
        "mm2" => (1.0, Dim::AREA),
        "cm2" => (100.0, Dim::AREA),
        "mm3" => (1.0, Dim::VOLUME),
        "cm3" => (1000.0, Dim::VOLUME),
        "ml" => (1000.0, Dim::VOLUME),
        _ => return None,
    })
}

/// Format a value with its natural unit, as the digest prints it.
pub fn show(value: f64, dim: Dim) -> String {
    match (dim.length, dim.angle) {
        (1, 0) => format!("{} mm", trim(value)),
        (2, 0) => format!("{} mm²", trim(value)),
        (3, 0) => format!("{} mm³", trim(value)),
        (0, 1) => format!("{} deg", trim(value.to_degrees())),
        _ => trim(value),
    }
}

/// Up to 3 decimals, without trailing zeros.
pub fn trim(v: f64) -> String {
    let s = format!("{:.3}", v);
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0".into() } else { s.to_string() }
}
