//! What the simulated checks and the lines about the whole design report, as [`crate::Model`] keeps it.

use crate::CheckReport;
use crate::mat;
use ploceus_geom::Vec3;
use ploceus_lang::units::trim;
use ploceus_lang::{Diag, Severity, Span};
use ploceus_sim::lighten::Hole;
use ploceus_sim::shaking;
use ploceus_sim::thermal::{ThermalResult, ThermalSetup};
use ploceus_sim::welds::{Bead, Rule};

/// A loaded, held part in one load case, as numbers: what its `structural:` note (N0600) says
/// in words, for the app.
#[derive(Clone, Debug)]
pub struct Strength {
    pub part: String,
    pub case: String,
    /// `None` when no quick model fits it and no check asked for FEA.
    pub answer: Option<StrengthAnswer>,
    /// The walls and infill of a printed part, as the numbers take it (`None`: not printed).
    pub inside: Option<mat::Inside>,
    /// What the numbers leave out: a gyroid or lattice core modelled in the part.
    pub solid: Option<String>,
}

#[derive(Clone, Debug)]
pub struct StrengthAnswer {
    /// Peak deflection, mm.
    pub deflection: f64,
    /// Peak stress, MPa.
    pub stress: f64,
    /// Where it peaks.
    pub stress_at: Vec3,
    /// The material's yield the way that stress pulls, as printed, MPa.
    pub yields: f64,
    /// Yield over stress.
    pub safety: f64,
    /// Whether FEA gave it (else a beam, plate or vessel formula).
    pub fea: bool,
    /// The model that answered, in the digest's words.
    pub tier: String,
}

/// How hot each part gets in one case, for a picture of it.
#[derive(Clone, Debug)]
pub struct HeatMap {
    /// The load case (`main` outside any).
    pub case: String,
    /// The design's parts the solve took, by index: what each cell's owner stands for.
    pub parts: Vec<usize>,
    /// The room, °C.
    pub ambient: f64,
    pub result: std::sync::Arc<ThermalResult>,
    /// What was solved, to follow it over time.
    pub setup: std::sync::Arc<ThermalSetup>,
}

/// A check on one of these as it was asked, for a picture of the same run.
#[derive(Clone, Debug)]
pub struct Studied {
    /// The check, as written.
    pub check: String,
    pub part: String,
    /// The load case it does worst in.
    pub case: String,
    pub ask: Ask,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Ask {
    /// What shakes it, Hz.
    Rings(Option<f64>),
    Shakes(Shaking),
    /// Its welds, taking the loads this many times over (or once).
    Welds(Option<f64>),
    Hot(WarmedBy),
    Bends,
    Holds { glued: Glued, tight: Option<f64>, between: Option<String> },
    /// Over these cases; the holes that were tried, and what came of it.
    Spares { want: Want, cases: Vec<String>, holes: Vec<Hole>, lines: Vec<String>, tried: Result<Tried, String> },
}

#[derive(Clone, Debug, PartialEq)]
pub enum WarmedBy {
    /// All of it at this, °C.
    Even(f64),
    /// By the heat solve of this case.
    Case(String),
}

/// What shakes a part.
#[derive(Clone, Debug, PartialEq)]
pub struct Shaking {
    pub by: ShakenBy,
    /// The way it goes (`None`: along x, y or z, whichever is worst).
    pub along: Option<Vec3>,
    /// How much of it the part swallows, of critical (`None`: what its material does).
    pub damping: Option<f64>,
    /// For how long, s (`None`: ten million times, or a [`Ride`]'s hour).
    pub lasts: Option<f64>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ShakenBy {
    /// What holds it goes to and fro at the worst speed from one to another, Hz, this far each way, mm.
    Distance((f64, f64), f64),
    /// The same, speeding up by this, mm/s2.
    Acceleration((f64, f64), f64),
    /// The case's own loads push and pull on it (its weights only ride along).
    Loads((f64, f64)),
    /// All speeds at once.
    Ride(Ride),
}

/// Shaking at all speeds at once, as points (Hz, g2/Hz).
#[derive(Clone, Debug, PartialEq)]
pub struct Ride {
    pub name: String,
    pub points: Vec<(f64, f64)>,
}

/// The rides known by name.
pub const RIDES: &[(&str, &str, &[(f64, f64)])] = &[
    // ASTM D4169-16, truck, the high level of its three: 0.70 g.
    ("truck", "a rough truck ride", &[(1.0, 0.00072), (3.0, 0.03), (4.0, 0.03), (6.0, 0.0012), (12.0, 0.0012), (16.0, 0.006), (25.0, 0.006), (30.0, 0.0012), (40.0, 0.006), (80.0, 0.006), (100.0, 0.0006), (200.0, 0.00003)]),
    // ISTA 2C and 3H, 2011: 0.30 g.
    ("air_ride", "a truck on air springs", &[(1.0, 0.0009), (2.0, 0.009), (3.0, 0.0072), (5.0, 0.00036), (10.0, 0.00036), (15.0, 0.0018), (50.0, 0.00108), (100.0, 0.00018)]),
    // NASA GSFC-STD-7000B, table 2.4-3, qualification: 14.1 g.
    ("launch", "a rocket launch", &[(20.0, 0.026), (50.0, 0.16), (800.0, 0.16), (2000.0, 0.026)]),
];

impl Ride {
    pub fn known(name: &str) -> Option<Ride> {
        RIDES.iter().find(|r| r.0 == name).map(|r| Ride { name: r.1.into(), points: r.2.to_vec() })
    }
    pub fn names() -> String {
        RIDES.iter().map(|r| format!("`{}`", r.0)).collect::<Vec<_>>().join(", ")
    }
    /// How hard it shakes over all, g (root mean square).
    pub fn overall(&self) -> f64 {
        shaking::overall(&self.points)
    }
}

/// Which parts are glued to each other: none, all that touch, or these.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Glued {
    #[default]
    None,
    All,
    These(Vec<String>),
}

impl Glued {
    pub fn is(&self, a: &str, b: &str) -> bool {
        match self {
            Glued::None => false,
            Glued::All => true,
            Glued::These(v) => v.iter().any(|x| x == a) && v.iter().any(|x| x == b),
        }
    }
}

/// What [`spare`] is asked for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Want {
    /// Stay this many times stronger than the loads.
    pub safety: f64,
    /// Bend no more than this many times as far as now (`None`: twice, or a 500th of the part's
    /// length if that is more, up to eight times).
    pub bend: Option<f64>,
    /// The way the holes go (`None`: the way the most can go).
    pub along: Option<Vec3>,
    pub least: f64,
}

impl Default for Want {
    fn default() -> Self {
        Want { safety: 2.0, bend: None, along: None, least: 5.0 }
    }
}

/// A part with the holes cut, built and solved again: what it weighs of what it did, its safety
/// and how much further it bends.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tried {
    pub weighs: f64,
    pub safety: f64,
    pub bends: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum WeldKind {
    /// In the corner; how long its legs are, mm.
    Fillet(f64),
    /// Right through the thinner part (`checked`: looked through for gaps, by X-ray or ultrasound).
    Butt { checked: bool },
}

/// One `weld` line, where its beads are.
#[derive(Clone, Debug)]
pub struct Weld {
    /// The parts, by index in the design, and by name.
    pub parts: (usize, usize),
    pub names: (String, String),
    pub kind: WeldKind,
    /// Stretches of bead (of a butt weld: the edge of what it fills), and which of the places the
    /// two touch each is at.
    pub beads: Vec<(Bead, usize)>,
    /// How long it is in all, mm.
    pub length: f64,
    /// How thick the two are where it is, mm: the one that stands and the one it stands on, or of
    /// a butt weld how thick that is.
    pub thick: (f64, f64),
    pub rule: Rule,
    pub span: Span,
}

impl Weld {
    /// `arm to base`.
    pub fn title(&self) -> String {
        format!("{} to {}", self.names.0, self.names.1)
    }
    pub fn said(&self) -> String {
        match self.kind {
            WeldKind::Fillet(leg) => format!("fillet {} mm (throat {} mm), {} mm long", trim(leg), trim((leg * 7.071).round() / 10.0), trim(self.length.round())),
            WeldKind::Butt { checked } => format!("butt, right through{}, {} mm thick", if checked { " and checked" } else { "" }, trim((10.0 * self.thick.0).round() / 10.0)),
        }
    }
    /// All of its bead is along one straight line, which it bends about.
    pub fn one_line(&self) -> bool {
        let Some((first, _)) = self.beads.first() else { return false };
        let (a, d) = (point(first.ends[0]), (point(first.ends[1]) - point(first.ends[0])).normalized());
        matches!(self.kind, WeldKind::Fillet(_)) && self.beads.iter().flat_map(|b| b.0.ends).all(|e| d.cross(point(e) - a).length() < 0.5)
    }
    pub fn joins(&self, a: &str, b: &str) -> bool {
        (self.names.0 == a && self.names.1 == b) || (self.names.0 == b && self.names.1 == a)
    }
}

fn point(p: [f64; 3]) -> Vec3 {
    Vec3 { x: p[0], y: p[1], z: p[2] }
}

/// What one variant built to.
#[derive(Clone, Debug)]
pub struct VariantReport {
    pub name: String,
    /// The params it sets, with their values as the digest prints them.
    pub given: Vec<(String, String)>,
    /// Each part: its name, its size (x, y, z mm) and volume (mm³), if it built.
    pub parts: Vec<(String, Option<[f64; 3]>, Option<f64>)>,
    pub checks: Vec<CheckReport>,
    /// Every problem of the variant's build (spans in the design's own text).
    pub diags: Vec<Diag>,
    pub elapsed_ms: f64,
    /// The `variant` line.
    pub span: Span,
}

impl VariantReport {
    pub fn errors(&self) -> usize {
        self.diags.iter().filter(|d| d.severity == Severity::Error).count()
    }
    /// Checks that ran and failed.
    pub fn failed(&self) -> impl Iterator<Item = &CheckReport> {
        self.checks.iter().filter(|c| c.pass == Some(false))
    }
}

/// A warning taken out of the count by an `accept` line.
#[derive(Clone, Debug, PartialEq)]
pub struct Accepted {
    pub diag: Diag,
    pub reason: String,
}
