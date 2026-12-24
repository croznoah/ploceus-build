//! Units are part of the type of a number.
//!
//! Internally every quantity is in one consistent system, the one structural codes use with
//! millimetres: length mm, mass tonne, time s, temperature K, angle rad. So a force is in N
//! (t·mm/s²), a stress in MPa (N/mm²), a torque or energy in N·mm, a power in mW (N·mm/s) and
//! a density in t/mm³, and products and quotients of quantities need no conversion factors:
//! `20 N / 4 mm2` is 5 MPa, `2 kg * 9.81 m/s2` is 19.62 N.
//!
//! A bare number takes the unit its use expects, the one the digest prints for that kind of
//! quantity: a length where a length is expected (mm), an angle where an angle is expected
//! (degrees), a mass in g, a temperature in °C, a stress in MPa, and so on (see [`bare`]). So
//! `h: 5` and `h: 5 mm` mean the same, and `5 mm + 30 deg` is an error.
//!
//! Temperatures: `degC` is a temperature, `K` a difference of temperatures (as engineers write
//! ΔT). Subtracting two temperatures gives a difference; a temperature plus a difference is a
//! temperature; adding two temperatures is an error.

use std::fmt;

/// Physical dimension as exponents of the base quantities.
///
/// `abs_temp` marks a temperature on a scale (`20 degC`) rather than a difference of two
/// (`5 K`): they print differently and only some sums of them make sense.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Dim {
    pub length: i8,
    pub mass: i8,
    pub time: i8,
    pub temp: i8,
    pub angle: i8,
    pub abs_temp: bool,
}

const fn d(length: i8, mass: i8, time: i8, temp: i8, angle: i8) -> Dim {
    Dim { length, mass, time, temp, angle, abs_temp: false }
}

impl Dim {
    pub const NONE: Dim = d(0, 0, 0, 0, 0);
    pub const LENGTH: Dim = d(1, 0, 0, 0, 0);
    pub const AREA: Dim = d(2, 0, 0, 0, 0);
    pub const VOLUME: Dim = d(3, 0, 0, 0, 0);
    pub const ANGLE: Dim = d(0, 0, 0, 0, 1);
    pub const MASS: Dim = d(0, 1, 0, 0, 0);
    pub const TIME: Dim = d(0, 0, 1, 0, 0);
    /// A temperature on a scale (`20 degC`), stored in K.
    pub const TEMPERATURE: Dim = Dim { abs_temp: true, ..d(0, 0, 0, 1, 0) };
    /// A difference of temperatures (`5 K`).
    pub const TEMP_DELTA: Dim = d(0, 0, 0, 1, 0);
    /// N = t·mm/s².
    pub const FORCE: Dim = d(1, 1, -2, 0, 0);
    /// MPa = N/mm².
    pub const PRESSURE: Dim = d(-1, 1, -2, 0, 0);
    /// N·mm: a torque, or an energy (mJ).
    pub const TORQUE: Dim = d(2, 1, -2, 0, 0);
    pub const ENERGY: Dim = Dim::TORQUE;
    /// N·mm/s (mW).
    pub const POWER: Dim = d(2, 1, -3, 0, 0);
    /// t/mm³.
    pub const DENSITY: Dim = d(-3, 1, 0, 0, 0);
    /// mm/s.
    pub const VELOCITY: Dim = d(1, 0, -1, 0, 0);
    /// mm/s².
    pub const ACCELERATION: Dim = d(1, 0, -2, 0, 0);
    /// rad/s.
    pub const ANGULAR_VELOCITY: Dim = d(0, 0, -1, 0, 1);
    /// 1/s.
    pub const FREQUENCY: Dim = d(0, 0, -1, 0, 0);
    /// N/mm.
    pub const STIFFNESS: Dim = d(0, 1, -2, 0, 0);
    /// 1/K: thermal expansion.
    pub const PER_KELVIN: Dim = d(0, 0, 0, -1, 0);
    /// W/(m·K), stored as N/(s·K): thermal conductivity.
    pub const CONDUCTIVITY: Dim = d(1, 1, -3, -1, 0);
    /// K/W, stored as K·s/(N·mm): how much hotter one side of a joint gets for each watt through it.
    pub const HEAT_JOINT: Dim = d(-2, -1, 3, 1, 0);
    /// J/(kg·K), stored as mm²/(s²·K): specific heat.
    pub const SPECIFIC_HEAT: Dim = d(2, 0, -2, -1, 0);
    /// mm³/s: a volume flow (air through a vent, water through a drain).
    pub const FLOW: Dim = d(3, 0, -1, 0, 0);

    fn exps(self) -> [i8; 5] {
        [self.length, self.mass, self.time, self.temp, self.angle]
    }
    fn from_exps(e: [i8; 5]) -> Dim {
        d(e[0], e[1], e[2], e[3], e[4])
    }
    /// The same exponents (a temperature and a difference of temperatures are).
    pub fn same_kind(self, o: Dim) -> bool {
        self.exps() == o.exps()
    }
    pub fn is_none(self) -> bool {
        self.exps() == [0; 5]
    }

    /// The dimension of a product. A plain number keeps the other side as it is.
    pub fn times(self, o: Dim) -> Dim {
        if o.is_none() {
            return self;
        }
        if self.is_none() {
            return o;
        }
        let (a, b) = (self.exps(), o.exps());
        Dim::from_exps(std::array::from_fn(|i| a[i] + b[i]))
    }
    /// The dimension of a quotient.
    pub fn per(self, o: Dim) -> Dim {
        if o.is_none() {
            return self;
        }
        let (a, b) = (self.exps(), o.exps());
        Dim::from_exps(std::array::from_fn(|i| a[i] - b[i]))
    }
    /// A whole power (`mm` to the 2 is an area).
    pub fn pow(self, n: i8) -> Dim {
        if n == 1 {
            return self;
        }
        Dim::from_exps(self.exps().map(|e| e * n))
    }
    /// The square root, as `sqrt` gives it (halved exponents).
    pub fn sqrt(self) -> Dim {
        Dim::from_exps(self.exps().map(|e| e / 2))
    }
    /// Whether `sqrt` of this has whole exponents.
    pub fn has_sqrt(self) -> bool {
        self.exps().iter().all(|e| e % 2 == 0)
    }

    /// The dimension of `a + b` (`sub`: `a - b`), when the sum means something.
    pub fn sum(self, o: Dim, sub: bool) -> Result<Dim, String> {
        if !self.same_kind(o) {
            return Err(format!("{self} and {o} are different kinds of quantity"));
        }
        if self.temp != 0 && self.exps() == Dim::TEMPERATURE.exps() {
            return match (self.abs_temp, o.abs_temp, sub) {
                (true, true, true) => Ok(Dim::TEMP_DELTA),
                (true, true, false) => Err("two temperatures cannot be added; add a difference in K (`20 degC + 5 K`)".into()),
                (true, false, _) => Ok(Dim::TEMPERATURE),
                (false, true, false) => Ok(Dim::TEMPERATURE),
                (false, true, true) => Err("a difference minus a temperature means nothing; write the temperature first".into()),
                (false, false, _) => Ok(Dim::TEMP_DELTA),
            };
        }
        Ok(self)
    }

    /// Whether two quantities can be compared (`<=`, `==`).
    pub fn comparable(self, o: Dim) -> Result<(), String> {
        if self == o {
            Ok(())
        } else if self.same_kind(o) && self.temp == 1 {
            Err("one is a point on the scale, the other a difference: write both in degC, or subtract a temperature first (`t - 20 degC <= 5 K`)".into())
        } else {
            Err(format!("{self} and {o} are different kinds of quantity"))
        }
    }
}

/// Standard gravity (m/s²): the weight of 1 kg in newtons.
pub const G: f64 = 9.80665;
/// Standard gravity in internal units (mm/s²).
pub const G_MM: f64 = 9806.65;
/// 0 °C in K.
pub const ZERO_C: f64 = 273.15;

/// Named kinds, with the units the language reads for them, in the order of [`Dim::fmt`].
const KINDS: &[(Dim, &str, &str)] = &[
    (Dim::NONE, "a plain number", ""),
    // Everyone knows the units of these.
    (Dim::LENGTH, "a length", ""),
    (Dim::AREA, "an area", ""),
    (Dim::VOLUME, "a volume", ""),
    (Dim::ANGLE, "an angle", ""),
    (Dim::MASS, "a mass", "g, kg"),
    (Dim::TIME, "a time", "s, min, h, day, year"),
    (Dim::TEMPERATURE, "a temperature", "degC"),
    (Dim::TEMP_DELTA, "a difference of temperatures", "K"),
    (Dim::FORCE, "a force", "N, kN, or the weight of g, kg"),
    (Dim::PRESSURE, "a pressure or stress", "Pa, kPa, MPa, GPa"),
    (Dim::TORQUE, "a torque or energy", "N*mm, N*m, J"),
    (Dim::POWER, "a power", "W, kW"),
    (Dim::DENSITY, "a density", "g/cm3, kg/m3"),
    (Dim::VELOCITY, "a speed", "mm/s, m/s"),
    (Dim::ACCELERATION, "an acceleration", "mm/s2, m/s2, gee"),
    (Dim::ANGULAR_VELOCITY, "an angular speed", "rpm, rad/s, deg/s"),
    (Dim::FREQUENCY, "a frequency", "Hz, 1/s"),
    (Dim::STIFFNESS, "a stiffness", "N/mm"),
    (Dim::PER_KELVIN, "a thermal expansion", "1/K"),
    (Dim::CONDUCTIVITY, "a thermal conductivity", "W/m/K"),
    (Dim::SPECIFIC_HEAT, "a specific heat", "J/kg/K"),
    (Dim::HEAT_JOINT, "a thermal resistance", "K/W"),
    (Dim::FLOW, "a volume flow", "m3/h, ml/s"),
];

impl Dim {
    /// Whether it is a kind of quantity with a name (a length, a force), not a leftover like mm^-3.
    pub fn named(self) -> bool {
        self.is_none() || KINDS.iter().any(|k| k.0 == self)
    }
}

impl fmt::Display for Dim {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some((_, name, units)) = KINDS.iter().find(|k| k.0 == *self) {
            return if units.is_empty() { f.write_str(name) } else { write!(f, "{name} ({units})") };
        }
        write!(f, "a quantity in {}", base_units(*self))
    }
}

/// The base units of a dimension, like `mm²·s⁻¹`.
fn base_units(d: Dim) -> String {
    let names = ["mm", "t", "s", "K", "rad"];
    let mut parts = Vec::new();
    for (e, n) in d.exps().iter().zip(names) {
        match e {
            0 => {}
            1 => parts.push(n.to_string()),
            e => parts.push(format!("{n}^{e}")),
        }
    }
    if parts.is_empty() { "1".into() } else { parts.join("·") }
}

/// One unit word: (scale to internal units, dimension). Temperatures on a scale are not here
/// (see [`quantity`]).
fn base(word: &str) -> Option<(f64, Dim)> {
    use std::f64::consts::PI;
    Some(match word {
        "mm" => (1.0, Dim::LENGTH),
        "cm" => (10.0, Dim::LENGTH),
        "m" => (1000.0, Dim::LENGTH),
        "inch" => (25.4, Dim::LENGTH),
        "ft" => (304.8, Dim::LENGTH),
        "deg" => (PI / 180.0, Dim::ANGLE),
        "rad" => (1.0, Dim::ANGLE),
        "ml" => (1000.0, Dim::VOLUME),
        "g" => (1e-6, Dim::MASS),
        "kg" => (1e-3, Dim::MASS),
        // (A pound is a mass, as a kilogram is: as a load, each is what it weighs.)
        "lb" => (0.45359237e-3, Dim::MASS),
        "oz" => (28.349523125e-6, Dim::MASS),
        "lbf" => (4.4482216152605, Dim::FORCE),
        "N" => (1.0, Dim::FORCE),
        "kN" => (1000.0, Dim::FORCE),
        "Pa" => (1e-6, Dim::PRESSURE),
        "kPa" => (1e-3, Dim::PRESSURE),
        "MPa" => (1.0, Dim::PRESSURE),
        "GPa" => (1000.0, Dim::PRESSURE),
        "psi" => (6.894757293168361e-3, Dim::PRESSURE),
        "ksi" => (6.894757293168361, Dim::PRESSURE),
        "J" => (1000.0, Dim::ENERGY),
        "W" => (1000.0, Dim::POWER),
        "kW" => (1e6, Dim::POWER),
        "ms" => (1e-3, Dim::TIME),
        "s" => (1.0, Dim::TIME),
        "min" => (60.0, Dim::TIME),
        "h" => (3600.0, Dim::TIME),
        // The digest writes times as "3 days", "2 years": what it writes reads back.
        "day" | "days" => (86400.0, Dim::TIME),
        "year" | "years" => (365.25 * 86400.0, Dim::TIME),
        "K" => (1.0, Dim::TEMP_DELTA),
        "rpm" => (2.0 * PI / 60.0, Dim::ANGULAR_VELOCITY),
        "Hz" => (1.0, Dim::FREQUENCY),
        // (`g` is a gram.)
        "gee" => (G_MM, Dim::ACCELERATION),
        _ => return None,
    })
}

/// A unit word with an optional whole power written after it (`mm2`, `s2`, `m3`).
fn powered(word: &str) -> Option<(f64, Dim)> {
    if let Some(u) = base(word) {
        return Some(u);
    }
    let digits = word.len() - word.trim_end_matches(|c: char| c.is_ascii_digit()).len();
    if digits == 0 || digits == word.len() {
        // `1/s`: a bare 1 in a compound unit.
        return (word == "1").then_some((1.0, Dim::NONE));
    }
    let (w, p) = word.split_at(word.len() - digits);
    let p: i8 = p.parse().ok().filter(|p| (2..=4).contains(p))?;
    let (k, d) = base(w)?;
    Some((k.powi(p as i32), d.pow(p)))
}

/// Whether `word` is a unit the language reads after a number: one unit (`mm`, `MPa`,
/// `degC`), or units joined by `*` and `/` without spaces (`N*mm`, `g/cm3`, `m/s2`, `W/m/K`).
pub fn is_unit(word: &str) -> bool {
    word.split(['*', '/']).next().is_some_and(is_unit_word) && quantity(1.0, word).is_some()
}

/// Whether `word` can start a unit after a number (the lexer reads compounds from here).
pub fn is_unit_word(word: &str) -> bool {
    matches!(word, "degC" | "degF") || (word != "1" && powered(word).is_some())
}

/// (scale to internal units, dimension) of a unit, for units without an offset.
pub fn unit(word: &str) -> Option<(f64, Dim)> {
    if matches!(word, "degC" | "degF") {
        return None;
    }
    let mut k = 1.0;
    let mut dim = Dim::NONE;
    let mut div = false;
    let mut rest = word;
    loop {
        let end = rest.find(['*', '/']).unwrap_or(rest.len());
        let (w, tail) = rest.split_at(end);
        let (s, d) = powered(w)?;
        if div {
            k /= s;
            dim = dim.per(d);
        } else {
            k *= s;
            dim = dim.times(d);
        }
        if tail.is_empty() {
            break;
        }
        div = tail.starts_with('/');
        rest = &tail[1..];
    }
    Some((k, dim))
}

/// A written number with its unit, in internal units (`20 degC` is 293.15 K).
pub fn quantity(value: f64, word: &str) -> Option<(f64, Dim)> {
    if word == "degC" {
        return Some((value + ZERO_C, Dim::TEMPERATURE));
    }
    if word == "degF" {
        return Some(((value - 32.0) / 1.8 + ZERO_C, Dim::TEMPERATURE));
    }
    let (k, d) = unit(word)?;
    Some((value * k, d))
}

/// A bare number where a quantity of kind `dim` is expected, in internal units: it is read in
/// the unit the digest prints for that kind (mm, deg, g, s, degC, MPa, N·mm, W, g/cm³, rpm …).
pub fn bare(value: f64, dim: Dim) -> f64 {
    value * display_unit(dim).1 + if dim == Dim::TEMPERATURE { ZERO_C } else { 0.0 }
}

/// The unit a kind of quantity is printed in, and its scale to internal units.
fn display_unit(dim: Dim) -> (&'static str, f64) {
    use std::f64::consts::PI;
    match dim {
        _ if dim == Dim::LENGTH => ("mm", 1.0),
        _ if dim == Dim::AREA => ("mm²", 1.0),
        _ if dim == Dim::VOLUME => ("mm³", 1.0),
        _ if dim == Dim::ANGLE => ("deg", PI / 180.0),
        _ if dim == Dim::MASS => ("g", 1e-6),
        _ if dim == Dim::TIME => ("s", 1.0),
        _ if dim == Dim::TEMPERATURE => ("°C", 1.0),
        _ if dim == Dim::TEMP_DELTA => ("K", 1.0),
        _ if dim == Dim::FORCE => ("N", 1.0),
        _ if dim == Dim::PRESSURE => ("MPa", 1.0),
        _ if dim == Dim::TORQUE => ("N·mm", 1.0),
        _ if dim == Dim::POWER => ("W", 1000.0),
        _ if dim == Dim::DENSITY => ("g/cm³", 1e-9),
        _ if dim == Dim::VELOCITY => ("mm/s", 1.0),
        _ if dim == Dim::ACCELERATION => ("mm/s²", 1.0),
        _ if dim == Dim::ANGULAR_VELOCITY => ("rpm", 2.0 * PI / 60.0),
        _ if dim == Dim::FREQUENCY => ("Hz", 1.0),
        _ if dim == Dim::STIFFNESS => ("N/mm", 1.0),
        _ if dim == Dim::PER_KELVIN => ("1/K", 1.0),
        _ if dim == Dim::CONDUCTIVITY => ("W/m/K", 1.0),
        _ if dim == Dim::SPECIFIC_HEAT => ("J/kg/K", 1e6),
        _ if dim == Dim::HEAT_JOINT => ("K/W", 1e-3),
        _ if dim == Dim::FLOW => ("m³/h", 1e9 / 3600.0),
        _ => ("", 1.0),
    }
}

/// A force from a value that is a force, a mass (its weight) or a bare number (N).
pub fn as_force(value: f64, dim: Option<Dim>) -> Option<f64> {
    match dim {
        None => Some(value),
        Some(d) if d == Dim::FORCE => Some(value),
        Some(d) if d == Dim::MASS => Some(value * G_MM),
        Some(d) if d.is_none() => Some(value),
        _ => None,
    }
}

/// Format a value with its natural unit, as the digest prints it.
pub fn show(value: f64, dim: Dim) -> String {
    // (In the unit a thousand times as large, from `from` on.)
    let big = |v: f64, small: &str, large: &str, from: f64| {
        if v.abs() >= from { format!("{} {large}", trim(v / 1000.0)) } else { format!("{} {small}", trim(v)) }
    };
    match dim {
        _ if dim.is_none() => trim(value),
        _ if dim == Dim::ANGLE => format!("{} deg", trim(value.to_degrees())),
        _ if dim == Dim::MASS => big(value * 1e6, "g", "kg", 1000.0),
        _ if dim == Dim::TIME => {
            let v = value;
            if v.abs() >= 2.0 * 365.25 * 86400.0 {
                format!("{} years", trim(v / (365.25 * 86400.0)))
            } else if v.abs() >= 2.0 * 86400.0 {
                format!("{} days", trim(v / 86400.0))
            } else if v.abs() >= 2.0 * 3600.0 {
                format!("{} h", trim(v / 3600.0))
            } else if v.abs() >= 120.0 {
                format!("{} min", trim(v / 60.0))
            } else {
                format!("{} s", trim(v))
            }
        }
        _ if dim == Dim::TEMPERATURE => format!("{} °C", trim(value - ZERO_C)),
        _ if dim == Dim::FORCE => big(value, "N", "kN", 10_000.0),
        _ if dim == Dim::PRESSURE => {
            if value.abs() >= 1000.0 {
                format!("{} GPa", trim(value / 1000.0))
            } else if value != 0.0 && value.abs() < 0.01 {
                format!("{} kPa", trim(value * 1000.0))
            } else {
                format!("{} MPa", trim(value))
            }
        }
        _ if dim == Dim::TORQUE => big(value, "N·mm", "N·m", 1000.0),
        _ if dim == Dim::POWER => big(value / 1000.0, "W", "kW", 10_000.0),
        _ if dim == Dim::VELOCITY => big(value, "mm/s", "m/s", 10_000.0),
        _ if dim == Dim::ACCELERATION => big(value, "mm/s²", "m/s²", 10_000.0),
        _ if dim == Dim::PER_KELVIN => format!("{}e-6 1/K", trim(value * 1e6)),
        _ => {
            let (u, k) = display_unit(dim);
            if u.is_empty() { format!("{} {}", trim(value), base_units(dim)) } else { format!("{} {u}", trim(value / k)) }
        }
    }
}

/// Up to 3 decimals, without trailing zeros.
pub fn trim(v: f64) -> String {
    let s = format!("{:.3}", v);
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0".into() } else { s.to_string() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_large_value_is_shown_in_the_unit_a_thousand_times_as_large() {
        assert_eq!(show(9_000.0, Dim::FORCE), "9000 N");
        assert_eq!(show(60_000.0, Dim::FORCE), "60 kN");
        assert_eq!(show(12_000.0, Dim::VELOCITY), "12 m/s");
        assert_eq!(show(5_000.0, Dim::TORQUE), "5 N·m");
    }

    fn q(v: f64, u: &str) -> (f64, Dim) {
        quantity(v, u).unwrap_or_else(|| panic!("{u} is a unit"))
    }
    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() <= 1e-9 * a.abs().max(b.abs()).max(1e-12)
    }

    #[test]
    fn units_in_one_system() {
        // 1 N on 1 mm² is 1 MPa; 1 MPa is 1e6 Pa.
        assert_eq!(q(1.0, "N"), (1.0, Dim::FORCE));
        assert!(close(q(1e6, "Pa").0, 1.0));
        assert!(close(q(1.0, "GPa").0, 1000.0));
        // 2 kg times 9.80665 m/s² is 19.6133 N.
        let (m, dm) = q(2.0, "kg");
        let (a, da) = q(9.80665, "m/s2");
        assert_eq!(dm.times(da), Dim::FORCE);
        assert!(close(m * a, 19.6133));
        // Torque: 1 N·m is 1000 N·mm, and is a force times a length.
        assert_eq!(q(1.0, "N*m"), (1000.0, Dim::TORQUE));
        assert_eq!(Dim::FORCE.times(Dim::LENGTH), Dim::TORQUE);
        // Energy and power: 1 J is 1000 N·mm, 1 W is 1 J/s.
        assert_eq!(q(1.0, "J").1, Dim::ENERGY);
        assert_eq!(Dim::ENERGY.per(Dim::TIME), Dim::POWER);
        assert!(close(q(1.0, "W").0, q(1.0, "J").0));
        // Density: PLA 1.24 g/cm³ = 1240 kg/m³, times a volume is a mass.
        assert!(close(q(1.24, "g/cm3").0, q(1240.0, "kg/m3").0));
        assert_eq!(Dim::DENSITY.times(Dim::VOLUME), Dim::MASS);
        assert!(close(q(1.24, "g/cm3").0 * 1000.0, q(1.24, "g").0));
        // Stress: a force over an area.
        assert_eq!(Dim::FORCE.per(Dim::AREA), Dim::PRESSURE);
        // Speeds, accelerations, angular speed, stiffness, time.
        assert!(close(q(1.0, "m/s").0, 1000.0));
        assert_eq!(q(1.0, "m/s").1, Dim::VELOCITY);
        assert!(close(q(60.0, "rpm").0, 2.0 * std::f64::consts::PI));
        assert_eq!(q(5.0, "N/mm"), (5.0, Dim::STIFFNESS));
        assert_eq!(q(2.0, "h"), (7200.0, Dim::TIME));
        assert!(close(q(1.0, "year").0, 31_557_600.0));
        assert_eq!(q(1.0, "1/s").1, Dim::FREQUENCY);
        assert_eq!(q(1.0, "W/m/K").1, Dim::CONDUCTIVITY);
        assert_eq!(q(1.0, "mm2"), (1.0, Dim::AREA));
        assert_eq!(q(1.0, "cm3"), (1000.0, Dim::VOLUME));
        assert!(!is_unit("M3") && !is_unit("wall") && !is_unit("degC*mm"));
    }

    #[test]
    fn temperatures() {
        let (t, d) = q(20.0, "degC");
        assert!(close(t, 293.15));
        assert_eq!(d, Dim::TEMPERATURE);
        assert_eq!(Dim::TEMPERATURE.sum(Dim::TEMPERATURE, true), Ok(Dim::TEMP_DELTA));
        assert!(Dim::TEMPERATURE.sum(Dim::TEMPERATURE, false).is_err());
        assert_eq!(Dim::TEMPERATURE.sum(Dim::TEMP_DELTA, false), Ok(Dim::TEMPERATURE));
        assert!(Dim::TEMPERATURE.comparable(Dim::TEMP_DELTA).is_err());
        assert_eq!(show(t, d), "20 °C");
        assert_eq!(show(5.0, Dim::TEMP_DELTA), "5 K");
        assert!(close(bare(60.0, Dim::TEMPERATURE), 333.15));
    }

    #[test]
    fn printing_and_bare_numbers() {
        assert_eq!(show(q(0.2, "MPa").0, Dim::PRESSURE), "0.2 MPa");
        assert_eq!(show(q(200.0, "Pa").0, Dim::PRESSURE), "0.2 kPa");
        assert_eq!(show(q(3.5, "GPa").0, Dim::PRESSURE), "3.5 GPa");
        assert_eq!(show(q(250.0, "g").0, Dim::MASS), "250 g");
        assert_eq!(show(q(2.5, "kg").0, Dim::MASS), "2.5 kg");
        assert_eq!(show(q(2.0, "N*m").0, Dim::TORQUE), "2 N·m");
        assert_eq!(show(q(150.0, "N*mm").0, Dim::TORQUE), "150 N·mm");
        assert_eq!(show(q(40.0, "W").0, Dim::POWER), "40 W");
        assert_eq!(show(q(1.27, "g/cm3").0, Dim::DENSITY), "1.27 g/cm³");
        assert_eq!(show(q(30.0, "rpm").0, Dim::ANGULAR_VELOCITY), "30 rpm");
        assert_eq!(show(q(3.0, "day").0, Dim::TIME), "3 days");
        // What the digest writes reads back.
        assert_eq!(q(3.0, "days"), q(3.0, "day"));
        assert_eq!(q(2.0, "years"), q(2.0, "year"));
        assert_eq!(show(q(90.0, "s").0, Dim::TIME), "90 s");
        // A bare number reads in the unit printed.
        for (v, u, dim) in [(5.0, "g", Dim::MASS), (2.0, "MPa", Dim::PRESSURE), (40.0, "W", Dim::POWER), (1.2, "g/cm3", Dim::DENSITY), (30.0, "rpm", Dim::ANGULAR_VELOCITY)] {
            assert!(close(bare(v, dim), q(v, u).0), "{u}");
        }
        assert_eq!(as_force(q(1.0, "kg").0, Some(Dim::MASS)).map(|f| (f * 1e4).round() / 1e4), Some(9.8067));
        assert_eq!(Dim::PRESSURE.to_string(), "a pressure or stress (Pa, kPa, MPa, GPa)");
        assert_eq!(Dim::LENGTH.times(Dim::TIME).to_string(), "a quantity in mm·s");
    }
}
