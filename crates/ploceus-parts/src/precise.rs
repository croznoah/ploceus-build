//! How exact a part is to be made, as the design's lines say it.

use ploceus_geom::Vec3;
use ploceus_lang::Span;

/// ISO 2768-1: what a size with no tolerance of its own may be off, for its class.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum General {
    Fine,
    Medium,
    Coarse,
    VeryCoarse,
}

impl General {
    pub const ALL: [General; 4] = [General::Fine, General::Medium, General::Coarse, General::VeryCoarse];
    pub fn word(self) -> &'static str {
        ["fine", "medium", "coarse", "very_coarse"][self as usize]
    }
    pub fn letter(self) -> &'static str {
        ["f", "m", "c", "v"][self as usize]
    }
    /// Plus or minus, mm, at a length.
    pub fn at(self, len: f64) -> f64 {
        const BY: [f64; 6] = [3., 6., 30., 120., 400., 1000.];
        // (Fine stops at 2000 mm, and very coarse starts at 3: the nearest it has.)
        const OFF: [[f64; 7]; 4] = [[0.05, 0.05, 0.1, 0.15, 0.2, 0.3, 0.5], [0.1, 0.1, 0.2, 0.3, 0.5, 0.8, 1.2], [0.2, 0.3, 0.5, 0.8, 1.2, 2.0, 3.0], [0.5, 0.5, 1.0, 1.5, 2.5, 4.0, 6.0]];
        OFF[self as usize][BY.iter().position(|u| len.abs() <= *u).unwrap_or(6)]
    }
}

/// A shape a face, or a place an axis, is held to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Flatness,
    Straightness,
    Roundness,
    Cylindricity,
    Parallelism,
    Perpendicularity,
    Angularity,
    Position,
    Coaxiality,
    Runout,
    TotalRunout,
    Profile,
}

impl Kind {
    pub const ALL: [Kind; 12] = [
        Kind::Flatness,
        Kind::Straightness,
        Kind::Roundness,
        Kind::Cylindricity,
        Kind::Parallelism,
        Kind::Perpendicularity,
        Kind::Angularity,
        Kind::Position,
        Kind::Coaxiality,
        Kind::Runout,
        Kind::TotalRunout,
        Kind::Profile,
    ];
    pub fn word(self) -> &'static str {
        ["flatness", "straightness", "roundness", "cylindricity", "parallelism", "perpendicularity", "angularity", "position", "coaxiality", "runout", "total_runout", "profile"][self as usize]
    }
    /// Whether it says nothing without a datum. (A position or profile may go without.)
    pub fn needs(self) -> bool {
        matches!(self, Kind::Parallelism | Kind::Perpendicularity | Kind::Angularity | Kind::Coaxiality | Kind::Runout | Kind::TotalRunout)
    }
    /// The shape of the face alone, which is measured from nothing.
    pub fn alone(self) -> bool {
        matches!(self, Kind::Flatness | Kind::Straightness | Kind::Roundness | Kind::Cylindricity)
    }
}

/// What a line is about: one flat face, or a round one (of a hole made several times, every copy).
#[derive(Clone, Debug, PartialEq)]
pub enum Shape {
    Flat { o: Vec3, n: Vec3 },
    /// How far out it is, and each axis: a point on it, and which way it runs.
    Round { r: f64, axes: Vec<(Vec3, Vec3)>, hole: bool },
    Other,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    /// As the design names it, without its part: `base.top`.
    pub said: String,
    pub faces: Vec<usize>,
    pub shape: Shape,
    /// A spot on it.
    pub at: Vec3,
}

#[derive(Clone, Debug, PartialEq)]
pub enum What {
    Datum(char),
    /// How wide something round is. `fit`: as a fit's letters.
    Size { d: f64, fit: Option<String>, lo: f64, hi: f64 },
    /// How far it is along `dir` from one flat face to another; `whole`: from end to end of the part.
    Length { dir: Vec3, from: f64, to: f64, lo: f64, hi: f64, whole: bool },
    /// `round`: it may be off as far every way about, so its zone is a cylinder.
    Form { kind: Kind, zone: f64, round: bool, to: Vec<char> },
    /// Ra, µm.
    Finish(f64),
    General(General),
}

/// One line.
#[derive(Clone, Debug, PartialEq)]
pub struct Precise {
    pub part: String,
    /// `None`: the whole part.
    pub place: Option<Place>,
    pub what: What,
    pub span: Span,
}

/// While it lives, lengths are written in inches on this thread (a drawing is made; see
/// [`in_inches`]).
pub struct Inches(bool);

impl Drop for Inches {
    fn drop(&mut self) {
        INCHES.set(self.0);
    }
}

/// Write lengths in inches (or, with `false`, in millimetres) until the guard goes.
pub fn in_inches(on: bool) -> Inches {
    Inches(INCHES.replace(on))
}

pub fn inches() -> bool {
    INCHES.get()
}

/// `Ra 1.6`, or on a drawing in inches `Ra 63 µin`.
pub fn roughness(ra: f64) -> String {
    if inches() { format!("Ra {} µin", (ra / 0.0254).round()) } else { format!("Ra {}", num(ra)) }
}

/// `0.0105`, `8`: a length to a tenth of a micron, a very small one to a hundredth (in inches: to a
/// ten-thousandth).
pub fn num(x: f64) -> String {
    let x = if inches() { x / 25.4 } else { x };
    let s = if x.abs() < 0.01 && !inches() { format!("{x:.5}") } else { format!("{x:.4}") };
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0".into() } else { s.into() }
}

/// `±0.05`, `+0.015/0`, `-0.005/-0.014`.
pub fn bounds(lo: f64, hi: f64) -> String {
    let one = |x: f64| if x.abs() < 5e-6 { "0".to_string() } else { format!("{}{}", if x > 0.0 { "+" } else { "" }, num(x)) };
    if (lo + hi).abs() < 5e-6 { format!("±{}", num(hi)) } else { format!("({}/{})", one(hi), one(lo)) }
}

/// What follows a diameter: `H7 (+0.021/0)`, `±0.05`.
pub fn after(fit: &Option<String>, lo: f64, hi: f64) -> String {
    let b = bounds(lo, hi);
    match fit {
        Some(f) if b.starts_with('(') => format!("{f} {b}"),
        Some(f) => format!("{f} ({b})"),
        None => b,
    }
}

impl Precise {
    /// `position 0.1 to A, B`, `Ø8 H7 (+0.015/0)`.
    pub fn said(&self) -> String {
        match &self.what {
            What::Datum(c) => format!("datum {c}"),
            What::Size { d, fit, lo, hi } => format!("Ø{} {}", num(*d), after(fit, *lo, *hi)),
            What::Length { from, to, lo, hi, .. } => format!("{} {}", num((to - from).abs()), bounds(*lo, *hi)),
            What::Form { kind, zone, to, .. } => {
                let to = to.iter().map(|c| c.to_string()).collect::<Vec<_>>().join(", ");
                format!("{} {}{}{to}", kind.word().replace('_', " "), num(*zone), if to.is_empty() { "" } else { " to " })
            }
            What::Finish(ra) => roughness(*ra),
            What::General(g) => format!("ISO 2768-1 class {}", g.letter()),
        }
    }
    /// What it is of, as the design names it.
    pub fn of(&self) -> String {
        match &self.place {
            Some(p) => p.said.clone(),
            None => self.part.clone(),
        }
    }
}

thread_local! {
    static INCHES: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}
