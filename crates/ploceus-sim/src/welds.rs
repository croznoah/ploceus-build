//! Welds: how hard each bead between two parts works, by hand formulas on the force and moment that
//! go through it ([`crate::assembly`] says which).
//!
//! ```text
//! let rule = Rule::of(&a.material, &b.material)?;             // or why these cannot be welded
//! let r = carry(&beads, force, moment, about);                // force per mm, along each bead
//! r.throat(&beads, i).used(&rule)                             // 1: all that EN 1993-1-8 lets it take
//! ```
//!
//! A bead is a line. The two parts are taken as stiff where they meet, so along the line the force
//! changes evenly, as the elastic method of every weld table has it (EN 1993-1-8, 2.5 and 4.9). A
//! fillet is judged across its throat, by the directional method (4.5.3.2); a butt weld that goes
//! right through as strong as the weaker part (4.7.1). The safety that is in those rules (1.25) is
//! in what is told here: 1 is where the standard draws the line, for loads as they are given.
//! `docs/rule-sources.md` has where every number is from.

use crate::material::{Class, Material};
use crate::tetmesh::P3;
use ploceus_geom::math::Math;

/// A stretch of weld: from here to there along the corner between two parts.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bead {
    pub ends: [P3; 2],
    /// Out of the face it sits on, and away from the part that stands on that.
    pub up: P3,
    pub out: P3,
    /// Its throat: the least there is of it, mm.
    pub throat: f64,
    /// How much of its length counts: the start and the end of a run are not full size.
    pub counts: f64,
}

fn dot(a: P3, b: P3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: P3, b: P3) -> P3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn add(a: P3, b: P3, k: f64) -> P3 {
    [a[0] + k * b[0], a[1] + k * b[1], a[2] + k * b[2]]
}

impl Bead {
    pub fn length(&self) -> f64 {
        crate::tetmesh::norm(add(self.ends[1], self.ends[0], -1.0))
    }
    pub fn along(&self) -> P3 {
        add([0.0; 3], add(self.ends[1], self.ends[0], -1.0), 1.0 / self.length().max(1e-12))
    }
    pub fn at(&self, k: f64) -> P3 {
        add(self.ends[0], add(self.ends[1], self.ends[0], -1.0), k)
    }
}

/// How a line or a face passes on a force and a moment: a move and a turn of one side against the
/// other, each place pulling back by how far it is moved.
#[derive(Clone, Copy, Debug)]
pub struct Carry {
    about: P3,
    moved: P3,
    turned: P3,
    /// It is one line of weld, which has only its own thickness against being bent open.
    lone: bool,
}

/// One place of what carries: where, how much of it (mm of line, mm2 of face), and what else it
/// resists being turned by about an axis of its own (a bead's thickness: `throat^2 / 12`).
struct Place {
    at: P3,
    much: f64,
    own: Option<(P3, f64)>,
}

fn share(places: &[Place], force: P3, moment: P3, about: P3) -> Carry {
    let all: f64 = places.iter().map(|p| p.much).sum();
    let mid = places.iter().fold([0.0; 3], |m, p| add(m, p.at, p.much / all.max(1e-12)));
    // About its middle, moving and turning have nothing to do with each other.
    let m = {
        let arm = cross(add(about, mid, -1.0), force);
        add(moment, arm, 1.0)
    };
    let mut k = [[0.0; 3]; 3];
    for p in places {
        let r = add(p.at, mid, -1.0);
        for (i, row) in k.iter_mut().enumerate() {
            for (j, x) in row.iter_mut().enumerate() {
                *x += p.much * (if i == j { dot(r, r) } else { 0.0 } - r[i] * r[j]);
                if let Some((t, own)) = p.own {
                    *x += p.much * own * t[i] * t[j];
                }
            }
        }
    }
    // (All in one line and a face with no width: nothing is asked of the way it cannot resist.)
    let floor = 1e-9 * (k[0][0] + k[1][1] + k[2][2]).max(1e-12);
    (0..3).for_each(|i| k[i][i] += floor);
    Carry { about: mid, moved: add([0.0; 3], force, 1.0 / all.max(1e-12)), turned: solve3(k, m), lone: places.iter().any(|p| p.own.is_some()) }
}

fn solve3(k: [[f64; 3]; 3], m: P3) -> P3 {
    let col = |j: usize| -> P3 { [k[0][j], k[1][j], k[2][j]] };
    let (a, b, c) = (col(0), col(1), col(2));
    let d = dot(a, cross(b, c));
    [dot(m, cross(b, c)) / d, dot(a, cross(m, c)) / d, dot(a, cross(b, m)) / d]
}

impl Carry {
    /// The force at a place, for each of what it has there: N/mm of a line, MPa of a face.
    pub fn at(&self, p: P3) -> P3 {
        add(self.moved, cross(self.turned, add(p, self.about, -1.0)), 1.0)
    }
}

/// Beads that together pass on `force` (N) and `moment` (N mm, about `about`).
pub fn carry(beads: &[Bead], force: P3, moment: P3, about: P3) -> Carry {
    // (Each as its two ends and its middle, by Simpson: exact for how a line resists turning.)
    let (from, way) = beads.first().map_or(([0.0; 3], [1.0, 0.0, 0.0]), |b| (b.ends[0], b.along()));
    let off = |p: P3| crate::tetmesh::norm(cross(add(p, from, -1.0), way));
    let lone = beads.iter().all(|b| b.ends.iter().all(|&p| off(p) < b.throat));
    let places: Vec<Place> = beads
        .iter()
        .flat_map(|b| [(0.0, 1.0 / 6.0), (0.5, 4.0 / 6.0), (1.0, 1.0 / 6.0)].map(|(k, w)| Place { at: b.at(k), much: w * b.length() * b.counts, own: lone.then(|| (b.along(), b.throat * b.throat / 12.0)) }))
        .collect();
    share(&places, force, moment, about)
}

/// A whole face (places on it, and the area of each, mm2) that passes them on.
pub fn carry_face(face: &[(P3, f64)], force: P3, moment: P3, about: P3) -> Carry {
    share(&face.iter().map(|&(at, much)| Place { at, much, own: None }).collect::<Vec<_>>(), force, moment, about)
}

/// The stress across a weld's throat, MPa: pulled apart, sheared across it and along it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Throat {
    pub pull: f64,
    pub across: f64,
    pub along: f64,
}

impl Throat {
    /// Of a fillet, under this force and what bends it open about its own line, for each mm of it (N/mm, N).
    pub fn of(b: &Bead, q: P3, bends: f64) -> Throat {
        // The throat runs from the corner out between the two faces: half of what lifts and half
        // of what pushes out pulls on it, half shears it.
        let (up, out) = (dot(q, b.up), dot(q, b.out));
        let half = std::f64::consts::FRAC_1_SQRT_2 / b.throat;
        // (Bent open as a plate as thick as it: `6 m / a^2`.)
        let pull = half * (up - out);
        Throat { pull: pull + (6.0 * bends.abs() / b.throat.powi(2)).copysign(pull), across: half * (up + out), along: dot(q, b.along()) / b.throat }
    }
    /// All of it as one stress: `sqrt(s^2 + 3 (t^2 + t^2))` (EN 1993-1-8, eq. 4.1).
    pub fn whole(&self) -> f64 {
        (self.pull.powi(2) + 3.0 * (self.across.powi(2) + self.along.powi(2))).sqrt()
    }
    /// How much of what the weld takes is used (1: all of it).
    pub fn used(&self, rule: &Rule) -> f64 {
        (self.whole() / rule.holds).max(self.pull.abs() / rule.pulls)
    }
}

impl Carry {
    /// What bends one line about itself is told some other way: by what is held in from it, which knows whether that
    /// opens its root or presses it shut.
    pub fn no_bending(mut self) -> Carry {
        self.lone = false;
        self
    }
    /// A fillet's throat, at a share `k` of the way along the bead.
    pub fn throat(&self, b: &Bead, k: f64) -> Throat {
        // (A line by itself, welded on one side only, bends open about itself: `m = turned · a^2 / 12`.)
        let bends = if self.lone { dot(self.turned, b.along()) * b.throat.powi(2) / 12.0 } else { 0.0 };
        Throat::of(b, self.at(b.at(k)), bends)
    }
    /// A butt weld's, at a place of the face it fills; `up`: square to that face.
    pub fn butt(&self, at: P3, up: P3) -> Throat {
        let q = self.at(at);
        let pull = dot(q, up);
        Throat { pull, across: crate::tetmesh::norm(add(q, up, -pull)), along: 0.0 }
    }
}

/// The partial factor of a joint (EN 1993-1-8, table 2.1; EN 1999-1-1, table 8.1).
pub const FACTOR: f64 = 1.25;

/// What a weld between two materials takes.
#[derive(Clone, Debug, PartialEq)]
pub struct Rule {
    /// The most the whole of the stress across a fillet's throat may be, MPa, and what pulls it
    /// apart by itself; the 1.25 is in both.
    pub holds: f64,
    pub pulls: f64,
    /// The same for a butt weld: as strong as the weaker part beside it.
    pub butt: f64,
    /// Aluminium goes soft beside a weld: what it still takes there, MPa.
    pub soft: Option<f64>,
    pub aluminium: bool,
    /// What it is judged as, and what to do for it to hold.
    pub judged: String,
    pub care: Vec<&'static str>,
}

impl Rule {
    pub fn of(a: &Material, b: &Material) -> Result<Rule, String> {
        let (x, y) = (Rule::one(a)?, Rule::one(b)?);
        let family = |m: &Material| (m.class == Class::Aluminium, m.class == Class::Stainless);
        if family(a) != family(b) {
            return Err(match (a.class, b.class) {
                (Class::Aluminium, _) | (_, Class::Aluminium) => format!("{} and {} do not weld to each other: they make a brittle joint", a.name, b.name),
                _ => format!("{} to {} takes a filler of its own, and how strong that is depends on it: not worked out", a.name, b.name),
            });
        }
        let mut care = x.care.clone();
        care.extend(y.care.iter().filter(|c| !x.care.contains(c)));
        let least = |f: fn(&Rule) -> f64| f(&x).min(f(&y));
        Ok(Rule {
            holds: least(|r| r.holds),
            pulls: least(|r| r.pulls),
            butt: least(|r| r.butt),
            soft: x.soft.zip(y.soft).map(|(a, b)| a.min(b)),
            aluminium: x.aluminium,
            judged: if x.holds <= y.holds { x.judged } else { y.judged },
            care,
        })
    }

    fn one(m: &Material) -> Result<Rule, String> {
        // `beta`: the filler against its steel (EN 1993-1-8, table 4.1).
        let steel = |fu: f64, fy: f64, beta: f64, part: f64, judged: String, care: Vec<&'static str>| Rule {
            holds: fu / (beta * FACTOR),
            pulls: 0.9 * fu / FACTOR,
            butt: fy / part,
            soft: None,
            aluminium: false,
            judged,
            care,
        };
        const PREHEAT_1045: &str = "heat it to 150–250 °C before welding and let it cool slowly";
        const PREHEAT_4140: &str = "heat it to 200–315 °C before welding and let it cool slowly";
        // EN 1999-1-1: how strong the weld is (table 8.8, filler 5356; 3003 as 3103 with 4043A) and
        // what the metal beside it still takes before it bends (table 3.2, MIG).
        let alloy = |weld: f64, soft: f64, judged: &str| Rule {
            holds: weld / FACTOR,
            pulls: f64::INFINITY,
            butt: (weld / FACTOR).min(soft / 1.1),
            soft: Some(soft / 1.1),
            aluminium: true,
            judged: judged.into(),
            care: Vec::new(),
        };
        let is = |s: &str| m.name.contains(s);
        let no = |why: &str| Err(format!("{} {why}", m.name));
        match m.class {
            Class::Aluminium if is("6061") => Ok(alloy(190.0, 115.0, "6061 with 5356 filler")),
            Class::Aluminium if is("6063") => Ok(alloy(160.0, 60.0, "6063 with 5356 filler")),
            Class::Aluminium if is("6082") => Ok(alloy(210.0, 125.0, "6082 with 5356 filler")),
            Class::Aluminium if is("5052") => Ok(alloy(170.0, 80.0, "5052 with 5356 filler")),
            Class::Aluminium if is("3003") => Ok(alloy(95.0, 44.0, "3003, by the numbers for 3103, with 4043 filler")),
            Class::Aluminium if is("7075") || is("2024") => no("cracks when it is arc welded: use 6061, 6082 or 5052, or screws"),
            Class::Aluminium => no("is a casting: how strong a weld in it is has no number to go by; use 6061 or 5052, or screws"),
            // (Cold drawn and hardened steel go back towards their soft state beside a weld.)
            Class::Steel if is("1018") => Ok(steel(360.0, 235.0, 0.8, 1.0, "as S235, as welding undoes its cold drawing".into(), vec![])),
            Class::Steel if is("1045") => Ok(steel(540.0, 460.0, 1.0, 1.0, "as S460".into(), vec![PREHEAT_1045])),
            Class::Steel if is("4140") => Ok(steel(540.0, 460.0, 1.0, 1.0, "as S460, as strong as common filler is".into(), vec![PREHEAT_4140])),
            Class::Steel if is("alvani") => Ok(steel(m.tensile_xy, m.yield_xy, 0.8, 1.0, m.name.into(), vec!["take the zinc off 25–100 mm round the weld, and air the room: its fumes are harmful"])),
            Class::Steel if is("Tool") || is("Spring") => no("is hardened: it cracks beside a weld, or goes soft; use screws, or weld S235, S355 or 1018"),
            Class::Steel => {
                let beta = [(235.0, 0.8), (275.0, 0.85), (355.0, 0.9)].iter().find(|b| m.yield_xy <= b.0).map_or(1.0, |b| b.1);
                // (EN 1993 asks for the least the grade is sold with, not for what is measured on average.)
                let least = if is("S235") { 360.0 } else if is("S355") { 470.0 } else { 540.0 };
                Ok(steel(m.tensile_xy.min(least), m.yield_xy.min(460.0), beta, 1.0, m.name.into(), vec![]))
            }
            Class::Stainless if is("17-4") => no("loses its hardening beside a weld until it is hardened again: how strong it then is is not worked out"),
            Class::Stainless => Ok(steel(m.tensile_xy, m.yield_xy, 1.0, 1.1, m.name.into(), vec![])),
            Class::Metal if is("rass") || is("ronze") => no("is brazed or soldered, not arc welded"),
            Class::Metal if is("iron") => no("cracks when it is welded cold, and how strong a weld in it is has no number to go by: use screws"),
            Class::Metal => no("is welded by specialists, and how strong that is has no number to go by here: use steel, stainless or 6061, or screws"),
            _ => no("is not welded with an arc: `glued:` or screws hold it"),
        }
    }

    /// How far beside a weld aluminium goes soft, mm, by how thick it is (EN 1999-1-1, 6.1.6.3, MIG).
    pub fn soft_for(thick: f64) -> f64 {
        match thick {
            t if t <= 6.0 => 20.0,
            t if t <= 12.0 => 30.0,
            t if t <= 25.0 => 35.0,
            _ => 40.0,
        }
    }
}

/// The least leg of a fillet that a part this thick (the thinner of the two) should have, mm: less
/// and the metal takes the heat away too fast (AISC 360, table J2.4).
pub fn least_leg(thinner: f64) -> f64 {
    match thinner {
        t if t <= 6.0 => 3.0,
        t if t <= 13.0 => 5.0,
        t if t <= 19.0 => 6.0,
        _ => 8.0,
    }
}

/// The factor on how strong a weld nobody looks after is, load after load (EN 1993-1-9, table 3.1:
/// safe life, low consequence).
pub const FATIGUE_FACTOR: f64 = 1.15;

/// Where a weld tires.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Tires {
    /// Through a fillet, from its corner.
    Root,
    /// Through a butt weld: whether it is looked through (X-ray, ultrasound) for gaps.
    Butt { checked: bool },
    /// Beside it, in the part, where a stretch of this length is attached, and how thick the part is, mm.
    Toe(f64, f64),
    /// Beside it, in a plate with something welded to its edge that goes on along it (EN 1993-1-9, table 8.4, a gusset
    /// without a round at its end).
    Edge,
    /// Beside it, in a plate that lies flat on the other and hands on its pull through the weld (table 8.5, a lap joint).
    Lap,
}

impl Tires {
    /// The range of stress it takes two million times, MPa, and how fast that grows for fewer.
    fn class(self, aluminium: bool) -> (f64, f64) {
        match (self, aluminium) {
            (Tires::Root, false) => (36.0, 3.0),
            (Tires::Butt { checked: false }, false) => (36.0, 3.0),
            (Tires::Butt { checked: true }, false) => (71.0, 3.0),
            // (Longer than 120: the thicker and the longer the lower, table 8.5.)
            (Tires::Toe(l, t), false) => ([(50.0, 80.0), (80.0, 71.0), (100.0, 63.0), (120.0, 56.0)].iter().find(|x| l < x.0).map_or(
                if t <= 20.0 { 56.0 } else if l <= 200.0 || t <= 30.0 { 50.0 } else if l <= 300.0 || t <= 50.0 { 45.0 } else { 40.0 }, |x| x.1), 3.0),
            (Tires::Edge, false) => (40.0, 3.0),
            (Tires::Lap, false) => (45.0, 3.0),
            // EN 1999-1-3.
            (Tires::Root, true) => (25.0, 3.4),
            (Tires::Butt { .. }, true) => (36.0, 4.3),
            (Tires::Toe(..) | Tires::Edge | Tires::Lap, true) => (23.0, 3.4),
        }
    }

    /// How many times this stress, coming and going, it takes that often. A weld is pulled tight as
    /// it cools: what counts is how much the stress changes, not where it starts.
    pub fn takes(self, t: Throat, cycles: f64, aluminium: bool) -> f64 {
        let (class, slope) = self.class(aluminium);
        let n = cycles.max(1e4);
        // (Steel shaken by the same load each time stops tiring at five million; aluminium is taken
        // to go on.)
        let often = if aluminium { n } else { n.min(5e6) };
        let takes = class * (2e6 / often).dpowf(1.0 / slope) / FATIGUE_FACTOR;
        if aluminium {
            return takes / (t.pull.powi(2) + t.across.powi(2) + t.along.powi(2)).sqrt().max(1e-12);
        }
        let sheared = 80.0 * (2e6 / n.min(1e8)).dpowf(0.2) / FATIGUE_FACTOR;
        // Pulled and sheared at once: `(s / s_R)^3 + (t / t_R)^5 = 1` (EN 1993-1-9, 8 (3)).
        let (s, t) = ((t.pull.powi(2) + t.across.powi(2)).sqrt() / takes, t.along.abs() / sheared);
        let tired = |k: f64| (k * s).powi(3) + (k * t).powi(5);
        let (mut lo, mut hi) = (0.0, 1.0 / s.max(t).max(1e-12));
        for _ in 0..50 {
            let k = 0.5 * (lo + hi);
            if tired(k) > 1.0 { hi = k } else { lo = k }
        }
        lo
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::material::lookup;

    fn near(got: f64, want: f64, what: &str) {
        assert!((got - want).abs() <= 0.005 * want.abs(), "{what}: got {got}, wanted {want}");
    }
    fn bead(a: P3, b: P3, out: P3, leg: f64) -> Bead {
        Bead { ends: [a, b], up: [0.0, 0.0, 1.0], out, throat: leg * std::f64::consts::FRAC_1_SQRT_2, counts: 1.0 }
    }
    /// A plate 10 thick and 100 wide standing on another, welded both sides.
    fn tee(leg: f64) -> [Bead; 2] {
        [bead([-50.0, 5.0, 0.0], [50.0, 5.0, 0.0], [0.0, 1.0, 0.0], leg), bead([-50.0, -5.0, 0.0], [50.0, -5.0, 0.0], [0.0, -1.0, 0.0], leg)]
    }

    #[test]
    fn a_plate_pulled_off_loads_both_throats_as_the_code_has_it() {
        let b = tee(5.0);
        let a = 5.0 / 2f64.sqrt();
        let r = carry(&b, [0.0, 0.0, 40_000.0], [0.0; 3], [0.0; 3]);
        let t = r.throat(&b[0], 0.3);
        // 40 kN over 200 mm: 200 N/mm, half of it (by the root of two) each way across the throat.
        near(t.pull, 200.0 / a / 2f64.sqrt(), "pulled");
        near(t.whole(), 2f64.sqrt() * 200.0 / a, "the whole of it");
        // S235: 360 / (0.8 · 1.25) = 360 MPa.
        near(t.used(&Rule::of(lookup("steel").unwrap(), lookup("steel").unwrap()).unwrap()), 2f64.sqrt() * 200.0 / a / 360.0, "of S235");
        // Pushed along it: all of that is shear.
        let t = carry(&b, [40_000.0, 0.0, 0.0], [0.0; 3], [0.0; 3]).throat(&b[1], 0.9);
        near(t.whole(), 3f64.sqrt() * 200.0 / a, "along");
    }

    #[test]
    fn a_bracket_bends_its_welds_as_the_line_tables_have_it() {
        let b = tee(6.0);
        // Pushed along x, 80 above: a moment about y. S = b² / 3 for two lines (Blodgett).
        let r = carry(&b, [1000.0, 0.0, 0.0], [0.0; 3], [0.0, 0.0, 80.0]);
        near(r.at(b[0].ends[1])[2].abs(), 1000.0 * 80.0 / (100.0 * 100.0 / 3.0), "at its end");
        assert!(r.at(b[0].ends[1])[2] < 0.0 && r.at(b[0].ends[0])[2] > 0.0, "it lifts at the end the push comes from");
        // Pushed across, about x: the two lines pull against each other, 10 apart.
        let r = carry(&b, [0.0, 500.0, 0.0], [0.0; 3], [0.0, 0.0, 80.0]);
        near(r.at(b[1].at(0.5))[2].abs(), 500.0 * 80.0 / 10.0 / 100.0, "across");
        // Twisted about z: `J = b (3 d² + b²) / 6` for two lines `d` apart.
        let r = carry(&b, [0.0; 3], [0.0, 0.0, 1e5], [0.0; 3]);
        near(crate::tetmesh::norm(r.at(b[0].ends[1])), 1e5 * (50f64.powi(2) + 25.0).sqrt() / (100.0 * (3.0 * 100.0 + 1e4) / 6.0), "twisted");
    }

    #[test]
    fn one_line_by_itself_bends_as_a_thin_plate() {
        let b = [tee(6.0)[0]];
        let r = carry(&b, [0.0; 3], [2000.0, 0.0, 0.0], [0.0; 3]);
        near(r.throat(&b[0], 0.5).pull.abs(), 6.0 * 2000.0 / 100.0 / b[0].throat.powi(2), "6 m / a²");
    }

    #[test]
    fn a_butt_weld_carries_as_the_plate_does() {
        let face: Vec<(P3, f64)> = (0..100).flat_map(|i| (0..10).map(move |j| ([i as f64 - 49.5, j as f64 - 4.5, 0.0], 1.0))).collect();
        let r = carry_face(&face, [0.0, 0.0, 10_000.0], [0.0, 1e5, 0.0], [0.0; 3]);
        let t = r.butt([-50.0, 0.0, 0.0], [0.0, 0.0, 1.0]);
        near(t.pull, 10.0 + 1e5 / (10.0 * 100.0 * 100.0 / 6.0), "N / A + M / W");
    }

    #[test]
    fn what_can_be_welded_and_what_cannot() {
        let of = |a: &str, b: &str| Rule::of(lookup(a).unwrap(), lookup(b).unwrap());
        near(of("s355", "steel").unwrap().holds, 360.0, "the weaker of two steels");
        near(of("s355", "s355").unwrap().holds, 470.0 / 0.9 / 1.25, "S355");
        near(of("304", "304").unwrap().holds, 505.0 / 1.25, "304");
        near(of("6061", "6061").unwrap().holds, 152.0, "6061");
        near(of("6061", "6061").unwrap().soft.unwrap(), 115.0 / 1.1, "6061 beside it");
        assert!(of("4140", "steel").unwrap().care[0].contains("200"));
        for (a, b) in [("7075", "6061"), ("brass", "brass"), ("PLA", "PLA"), ("steel", "6061"), ("304", "steel"), ("o1", "o1"), ("castiron", "steel"), ("ti64", "ti64")] {
            assert!(of(a, b).is_err(), "{a} to {b}");
        }
    }

    #[test]
    fn it_tires_by_the_classes_of_the_code() {
        let pulled = |s: f64| Throat { pull: s, ..Default::default() };
        near(Tires::Root.takes(pulled(36.0), 2e6, false), 1.0 / 1.15, "at two million");
        near(Tires::Root.takes(pulled(36.0), 1e5, false), 20f64.dpowf(1.0 / 3.0) / 1.15, "at a hundred thousand");
        near(Tires::Root.takes(pulled(36.0), 1e9, false), 0.737 / 1.15, "for ever");
        near(Tires::Root.takes(Throat { along: 80.0, ..Default::default() }, 2e6, false), 1.0 / 1.15, "sheared");
        assert!(Tires::Butt { checked: true }.takes(pulled(36.0), 2e6, false) > 1.7);
        near(Tires::Edge.takes(pulled(40.0), 2e6, false), 1.0 / 1.15, "a gusset on an edge");
        near(Tires::Lap.takes(pulled(45.0), 2e6, false), 1.0 / 1.15, "a lap");
        // EN 1993-1-9, table 8.5: by how long what is attached is, and past 120 mm by how thick the plate is.
        for (l, t, class) in [(40.0, 60.0, 80.0), (110.0, 60.0, 56.0), (150.0, 20.0, 56.0), (150.0, 60.0, 50.0), (250.0, 25.0, 50.0), (250.0, 60.0, 45.0), (400.0, 40.0, 45.0), (400.0, 60.0, 40.0)] {
            near(Tires::Toe(l, t).takes(pulled(50.0), 2e6, false), class / FATIGUE_FACTOR / 50.0, "beside a long one");
        }
        assert!(Tires::Toe(20.0, 8.0).takes(pulled(50.0), 1e6, true) < Tires::Toe(20.0, 8.0).takes(pulled(50.0), 1e6, false));
    }
}
