//! Heat, airflow, water, thermal expansion, dynamics and mechanisms: the ploceus-sim libraries
//! wired into the language and the digest.
//!
//! ```text
//! heat 2 W in board                 // a heat source spread through a part
//! heat 0.5 W on board.chip.top      // ... or near some faces, or `at {x, y, z}`
//! heat 60 degC on stand.base.bottom // faces held at a temperature (a heated bed, a hot mug)
//! ambient 35 degC                   // the room; or a preset: `ambient car`
//! fan 40 mm on box.grille toward +x // a fan in an opening, and the way it blows
//! loadcase summer { ambient car }   // per load case, like the loads
//!
//! check temperature(box) <= box.material.softening - 10
//! check keeps_shape(holder, in: car)        // glass transition / heat deflection
//! check air_rise(box) <= 10 K               // airflow network through the vents
//! check drain_time(dish) <= 30 s            // water: basins, drains, where it pools
//! check thermal_fit(axle, wheel, -20 degC..60 degC)
//! check stays_upright(lamp, push: 5 N)      // dynamics
//! check drive_torque(crank, case: lift) <= 0.5 N*m
//! ```
//!
//! Tiers (the agreed design): reduced models run on every build in milliseconds (centre of
//! mass, balance, tip and slide forces, heat-deflection margins, the airflow network); the
//! voxel heat solve runs when the design has `heat` lines, cached by the geometry and lines it
//! reads, inside its budget; dynamics and mechanism sweeps run when a check asks for them, or
//! when the reduced answer is within 30% of the limit. Every result says which tier answered,
//! what it assumed and what it skipped. `check` lines that need a simulation are deferred by
//! the evaluator (`defer`) and answered here, after every part, load and joint is read.

mod air;
mod dynamic;
mod expand;
pub(crate) mod heat;
pub use heat::HeatMap;
pub use ploceus_sim::thermal::ThermalResult;
mod mass;
mod mech;
mod oneway;
mod poses;
mod sequence;
mod tooth;
pub(crate) use sequence::WHOLE_RANGE;
mod studies;
mod water;
mod wear;

use ploceus_geom::math::Math;
use crate::value::{FaceSel, PartRef, Value};
use crate::{CheckReport, Ev, Fail, Model};
use ploceus_geom::{Vec3, v3};
use ploceus_kernel::{Mesh, MeshParams};
use ploceus_lang::ast::{Arg, BinOp, Expr, ExprKind, File, Item};
use ploceus_lang::units::{Dim, trim};
use ploceus_lang::{Diag, Span};
use std::cell::RefCell;
use std::collections::HashMap;

/// Load-line kinds read here instead of by `loads`.
pub(crate) const LINES: &[&str] = &["heat", "ambient", "fan", "contact"];

pub(crate) fn is_sim_line(kind: &str) -> bool {
    LINES.contains(&kind)
}

/// The simulated checks and measures, with their stable codes.
const CHECKS: &[(&str, &str)] = &[
    ("temperature", "C0400"),
    ("keeps_shape", "C0401"),
    ("air_rise", "C0402"),
    ("airflow", "C0403"),
    ("drain_time", "C0404"),
    ("water_left", "C0405"),
    ("thermal_fit", "C0406"),
    ("stays_upright", "C0410"),
    ("stays_put", "C0411"),
    ("survives_drop", "C0412"),
    ("drive_torque", "C0420"),
    ("cycle", "C0421"),
    ("holds_at", "C0422"),
    ("one_way", "C0424"),
    ("sequence", "C0426"),
    ("drive_time", "C0423"),
    ("wear", "C0425"),
    ("heating_time", "C0407"),
    ("cooling_time", "C0408"),
    ("heat_stress", "C0430"),
    ("heat_deflection", "C0431"),
    ("heat_safety", "C0432"),
    ("natural_frequency", "C0433"),
    ("resonance_gap", "C0434"),
    ("flex", "C0435"),
    ("flex_strain", "C0436"),
    ("flex_force", "C0437"),
    ("assembly_stress", "C0438"),
    ("assembly_safety", "C0439"),
    ("joint_gap", "C0440"),
    ("spare_material", "C0441"),
    ("shake_distance", "C0442"),
    ("shake_stress", "C0443"),
    ("shake_safety", "C0444"),
    ("weld_safety", "C0445"),
    ("weld_fatigue", "C0446"),
    ("gear_safety", "C0447"),
];

/// The code of a simulated check (`finding::check_code` falls back to this).
pub(crate) fn check_code(name: &str) -> Option<&'static str> {
    CHECKS.iter().find(|(n, _)| *n == name).map(|(_, c)| *c)
}

/// The detail a deferred check carries until `run` answers it.
pub(crate) const DEFERRED: &str = "(simulated after the build)";

/// The call a check makes: `name(args)`, alone or compared with a value.
pub(crate) fn call_of(e: &Expr) -> Option<(&str, &[Arg], Option<(BinOp, &Expr)>)> {
    let (call, cmp) = match &e.kind {
        ExprKind::Binary { op, lhs, rhs } => (lhs.as_ref(), Some((*op, rhs.as_ref()))),
        _ => (e, None),
    };
    match &call.kind {
        ExprKind::Call { callee, args } => match &callee.kind {
            ExprKind::Name(n) => Some((n.as_str(), args.as_slice(), cmp)),
            _ => None,
        },
        _ => None,
    }
}

fn named<'a>(args: &'a [Arg], name: &str) -> Option<&'a Expr> {
    args.iter().find(|a| a.name.as_ref().is_some_and(|n| n.name == name)).map(|a| &a.value)
}

fn positional(args: &[Arg]) -> Vec<&Expr> {
    args.iter().filter(|a| a.name.is_none()).map(|a| &a.value).collect()
}

/// The one thing a check of a single part asks about. None where nothing is given. (Asked of two, it answered for the first and did not say so.)
fn sole<'a>(name: &str, args: &'a [Arg]) -> Res<Option<&'a Expr>> {
    let pos = positional(args);
    if let [a, b, ..] = pos.as_slice() {
        let (a, b) = (crate::expr::render(a), crate::expr::render(b));
        return Err(format!("`{name}` answers for one part: write a line for each, `{name}({a}, …)` and `{name}({b}, …)`"));
    }
    Ok(pos.first().copied())
}

/// A `check` this module answers: a simulated measure, or `tip_angle`/`water_held` in a pose
/// or under a load case.
pub(crate) fn defer(text: &str, e: &Expr) -> Option<CheckReport> {
    let (name, args, _) = call_of(e)?;
    let ours = check_code(name).is_some()
        || (matches!(name, "tip_angle" | "water_held") && (named(args, "pose").is_some() || named(args, "case").is_some()))
        || (poses::POSED.contains(&name) && named(args, "pose").is_some());
    // A named argument the measure does not take is an error, not deferred.
    if ours && (matches!(name, "tip_angle" | "water_held") || poses::POSED.contains(&name)) && let Err(why) = crate::checks::check_measure_args(name, args) {
        return Some(CheckReport { text: text.to_string(), pass: None, detail: why, look: None });
    }
    ours.then(|| CheckReport { text: text.to_string(), pass: None, detail: DEFERRED.into(), look: None })
}

/// What a simulated check found: a measure (value, its kind, how it was found) or a verdict.
pub(crate) enum Answer {
    Measure(f64, Dim, String),
    /// A measure, and by how much (in its own unit) it may be off for the grid it was solved on: a
    /// limit kept by less is not proven to be.
    Near(f64, Dim, String, f64),
    Verdict(bool, String),
}

type Res<T> = Result<T, String>;

/// A heat source, a held temperature, the room, a fan: the thermal and airflow lines of one case.
#[derive(Clone, Debug, Default)]
pub(crate) struct Climate {
    /// Room temperature (°C) and what it is (`35 °C`, `inside a parked car in summer`).
    pub ambient: Option<(f64, String)>,
    pub sources: Vec<Source>,
    pub held: Vec<Held>,
    pub fans: Vec<FanLine>,
    /// What is between two parts that touch (`contact` lines), and the line.
    pub contacts: Vec<(usize, usize, ploceus_sim::thermal::Joint, String)>,
    /// A line of it that could not be read: worked out without it, a part would pass for cooler
    /// than it gets.
    pub refused: Option<String>,
}

#[derive(Clone, Debug)]
pub(crate) struct Source {
    pub part: usize,
    pub watts: f64,
    pub region: ploceus_sim::thermal::Region,
    /// The faces it goes in by, if it was put on faces (`region` is then only about where they are).
    pub on: Vec<[Vec3; 3]>,
    /// Only this of them, if not all.
    pub within: ploceus_geom::Within,
    pub text: String,
}

#[derive(Clone, Debug)]
pub(crate) struct Held {
    pub part: usize,
    pub on: Vec<[Vec3; 3]>,
    /// Only this of them, if not all.
    pub within: ploceus_geom::Within,
    pub temp_c: f64,
    pub text: String,
}

#[derive(Clone, Debug)]
pub(crate) struct FanLine {
    pub size_mm: f64,
    /// Middle of the faces it is on.
    pub at: Vec3,
    /// Blows into the part (against the faces' outward normal).
    /// The way it blows.
    pub toward: Vec3,
    /// The box of the faces it is on, and their mean outward normal (zero for a hole's wall).
    pub lo: Vec3,
    pub hi: Vec3,
    pub normal: Vec3,
    pub text: String,
}

impl Climate {
    pub fn ambient_c(&self) -> f64 {
        self.ambient.as_ref().map_or(25.0, |a| a.0)
    }
    pub fn is_empty(&self) -> bool {
        self.refused.is_none() && self.ambient.is_none() && self.sources.is_empty() && self.held.is_empty() && self.fans.is_empty()
    }
}

/// Everything the simulations read, shared by the checks and notes of one build.
pub(crate) struct Cx<'a> {
    pub ev: &'a Ev,
    pub model: &'a Model,
    /// The design as written, to try a change to a part (`None`: not at hand).
    pub file: Option<&'a File>,
    /// Thermal lines by case: `main` (the lines outside any `loadcase`), then each case.
    pub climates: Vec<(String, Climate)>,
    meshes: RefCell<HashMap<usize, std::rc::Rc<Mesh>>>,
    pub heat_runs: RefCell<HashMap<String, std::rc::Rc<Res<heat::HeatRun>>>>,
    pub air_runs: RefCell<HashMap<String, std::rc::Rc<Res<air::AirRun>>>>,
    pub diags: RefCell<Vec<Diag>>,
    pub studied: RefCell<Vec<crate::studies::Studied>>,
}

impl<'a> Cx<'a> {
    fn new(ev: &'a Ev, model: &'a Model) -> Cx<'a> {
        Cx {
            ev,
            model,
            file: None,
            climates: Vec::new(),
            meshes: RefCell::new(HashMap::new()),
            heat_runs: RefCell::new(HashMap::new()),
            air_runs: RefCell::new(HashMap::new()),
            diags: RefCell::new(Vec::new()),
            studied: RefCell::new(Vec::new()),
        }
    }

    /// A part's mesh in place (made once per build).
    pub fn mesh(&self, i: usize) -> Option<std::rc::Rc<Mesh>> {
        if let Some(m) = self.meshes.borrow().get(&i) {
            return Some(m.clone());
        }
        let b = self.ev.parts.get(i)?.body.as_ref()?;
        let m = std::rc::Rc::new(ploceus_kernel::tessellate(b, &MeshParams { chord_tol: 0.05, max_angle: 0.3 }));
        self.meshes.borrow_mut().insert(i, m.clone());
        Some(m)
    }

    pub fn part(&self, name: &str) -> Res<usize> {
        let i = *self.ev.part_index.get(name).ok_or_else(|| {
            let s = ploceus_lang::diag::suggest(name, self.ev.part_index.keys().map(String::as_str));
            format!("no part `{name}`{}", s.map(|s| format!(": did you mean `{s}`?")).unwrap_or_default())
        })?;
        if self.ev.parts.get(i).and_then(|p| p.body.as_ref()).is_none() {
            return Err(format!("`{name}` did not build"));
        }
        Ok(i)
    }

    /// The part an argument names (`box`, or `box.feature` taken as its part).
    pub fn part_arg(&self, e: &Expr) -> Res<usize> {
        match &e.kind {
            ExprKind::Name(n) => self.part(n),
            ExprKind::Field { base, .. } => self.part_arg(base),
            _ => Err(format!("give a part by name, got `{}`", crate::expr::render(e))),
        }
    }

    pub fn eval(&self, e: &Expr) -> Res<Value> {
        self.ev.eval(e, None, true).map_err(|f| match f {
            Fail::D(d) => match d.fix {
                Some(fx) if fx.starts_with("did you mean") => format!("{}: {fx}", d.message),
                _ => d.message,
            },
            Fail::Cascade(f) => format!("depends on `{f}`, which failed"),
        })
    }

    /// A number of the given kind: `5 N`, or a bare number read in the digest's unit.
    pub fn num(&self, e: &Expr, dim: Dim, what: &str) -> Res<f64> {
        match self.eval(e)? {
            Value::Num(x, None) => Ok(ploceus_lang::units::bare(x, dim)),
            Value::Num(x, Some(d)) if d.is_none() => Ok(ploceus_lang::units::bare(x, dim)),
            Value::Num(x, Some(d)) if d == dim => Ok(x),
            // A weight where a force is wanted.
            Value::Num(x, Some(d)) if dim == Dim::FORCE && d == Dim::MASS => Ok(x * ploceus_lang::units::G_MM),
            other => Err(format!("`{what}` takes {dim}, got {}", other.describe())),
        }
    }

    /// Mass (g) of a part as printed, and its material's name.
    pub fn mass_g(&self, i: usize) -> Res<(f64, String)> {
        self.weight(i).map(|w| (w.grams, w.material.to_string()))
    }

    /// What a part weighs as printed, and where.
    pub fn weight(&self, i: usize) -> Res<crate::material::Weight> {
        let p = &self.ev.parts[i];
        self.ev.weight_with(p).ok_or_else(|| crate::material::untold(p))
    }

    /// Faces or a point an expression names, as a region of a part: (part, triangles of the
    /// faces or none, a point on it).
    pub fn spot(&self, e: &Expr) -> Res<Spot> {
        let what = crate::expr::render(e);
        match self.eval(e)? {
            Value::Faces(PartRef::Other(i), feat, roles) => self.faces(i, &feat, Some(roles), e),
            Value::Feature(PartRef::Other(i), feat) => self.faces(i, &feat, None, e),
            Value::Part(i) => {
                let m = self.mesh(i).ok_or_else(|| format!("`{what}` did not build"))?;
                Ok(Spot::from_tris(i, m.triangles.iter().map(|t| t.map(|k| m.positions[k as usize])).collect()))
            }
            Value::Point(p) => self.point(p, &what),
            Value::Record(fs) => {
                let g = |n: &str| fs.iter().find(|(k, _)| k == n).and_then(|(_, v)| if let Value::Num(x, _) = v { Some(*x) } else { None });
                match (g("x"), g("y"), g("z")) {
                    (Some(x), Some(y), Some(z)) => self.point(v3(x, y, z), &what),
                    _ => Err("a point needs all of x, y and z: `{x: 0, y: 0, z: 40}`".into()),
                }
            }
            other => Err(format!("name faces (`board.chip.top`) or a point `{{x: 0, y: 0, z: 40}}`, got {}", other.describe())),
        }
    }

    fn faces(&self, i: usize, feat: &str, roles: Option<Vec<String>>, e: &Expr) -> Res<Spot> {
        let what = crate::expr::render(e);
        let p = &self.ev.parts[i];
        let b = p.body.as_ref().ok_or_else(|| format!("`{}` did not build", p.name))?;
        let sel = FaceSel::of(feat, roles.clone());
        let mut picked: Vec<bool> = b.faces.iter().map(|f| sel.has(&f.tag)).collect();
        // Where one of them is level with a neighbour and one face with it: this feature's stretch of it, as loads take it. (Heat
        // on a pocket whose floor was level with the next one's went in by its walls alone.) And a side of an outline by the way
        // it faces.
        let mut stretches: Vec<OfFace> = Vec::new();
        let ours = |t: &ploceus_kernel::Tag| t.feature == sel.feature && crate::value::is_copy(t.instance, sel.copy);
        if b.faces.iter().any(|f| !f.merged.is_empty() && (ours(&f.tag) || f.merged.iter().any(ours))) || !picked.iter().any(|x| *x) && b.faces.iter().any(|f| ours(&f.tag)) {
            let (_, p) = crate::loads::faces_named(self.ev, e).map_err(|d| d.map_or_else(|| format!("`{what}` depends on something that failed"), |d| d.message))?;
            picked = (0..b.faces.len()).map(|k| p.face_of.contains(&k) && p.stretches.iter().all(|s| !s.faces.contains(&k))).collect();
            let m = self.mesh(i).ok_or_else(|| format!("`{}` did not build", self.ev.parts[i].name))?;
            for s in &p.stretches {
                let on: Vec<[Vec3; 3]> = m.triangles.iter().zip(&m.tri_face).filter(|(_, f)| s.faces.contains(&f.ix())).map(|(t, _)| t.map(|k| m.positions[k as usize])).collect();
                // (Only the ends that cut it. The heat solve's cells are steps: across a floor the side of one may lie half a
                // cell beside the floor, and by the floor's own height none was of it.)
                let cuts = |&&(k, lo, hi): &&(usize, f64, f64)| on.iter().flatten().any(|q| !(lo - 0.02..=hi + 0.02).contains(&[q.x, q.y, q.z][k]));
                stretches.push((on.clone(), ploceus_geom::Within { axes: s.within.axes.iter().filter(cuts).copied().collect(), outlines: s.within.outlines.clone() }));
            }
        }
        if !picked.iter().any(|x| *x) && stretches.is_empty() {
            let mut present: Vec<String> = b.faces.iter().filter(|f| f.tag.feature == sel.feature).map(|f| format!("{}.{}.{}", p.name, f.tag.feature, f.tag.role)).collect();
            present.sort();
            present.dedup();
            return Err(format!("`{what}` names no face of the finished `{}`{}", p.name, if present.is_empty() { String::new() } else { format!(" (its faces from `{}`: {})", sel.feature, present.join(", ")) }));
        }
        let m = self.mesh(i).ok_or_else(|| format!("`{}` did not build", p.name))?;
        let tris: Vec<[Vec3; 3]> = m.triangles.iter().zip(&m.tri_face).filter(|(_, f)| picked[f.ix()]).map(|(t, _)| t.map(|k| m.positions[k as usize])).collect();
        let all = tris.iter().copied().chain(stretches.iter().flat_map(|(on, within)| crate::loads::of_stretch(on, within))).collect();
        Ok(Spot { tris, stretches, ..Spot::from_tris(i, all) })
    }

    fn point(&self, q: Vec3, what: &str) -> Res<Spot> {
        let mut best: Option<(f64, usize)> = None;
        for i in 0..self.ev.parts.len() {
            let Some(b) = self.ev.parts[i].body.as_ref() else { continue };
            let d = if crate::inside_body(b, q) {
                0.0
            } else {
                let Some(m) = self.mesh(i) else { continue };
                m.triangles.iter().map(|t| closest(q, t.map(|k| m.positions[k as usize])).distance(q)).fold(f64::INFINITY, f64::min)
            };
            if best.is_none_or(|x| d < x.0) {
                best = Some((d, i));
            }
        }
        match best {
            Some((d, i)) if d <= 1.0 => Ok(Spot { part: i, tris: Vec::new(), stretches: Vec::new(), point: q, normal: Vec3::ZERO, lo: q, hi: q }),
            Some((d, i)) => Err(format!("`{what}` ({}) is {} mm from the nearest part, `{}`: put it on or in a part", crate::checks::pt(q), trim((d * 10.0).round() / 10.0), self.ev.parts[i].name)),
            None => Err("there is no part for the point to be on".into()),
        }
    }

    /// The thermal lines of a case (`case:` on a check), or the design's own.
    pub fn climate(&self, args: &[Arg]) -> Res<(String, Climate)> {
        let whole = |c: (String, Climate)| match &c.1.refused {
            Some(why) => Err(why.clone()),
            None => Ok(c),
        };
        if let Some(c) = named(args, "case") {
            let name = match &c.kind {
                ExprKind::Name(n) => n.clone(),
                ExprKind::Str(s) => s.clone(),
                _ => return Err("`case:` names a load case: `case: summer`".into()),
            };
            return self.climates.iter().find(|(n, _)| *n == name).cloned().map(whole).unwrap_or_else(|| {
                let names: Vec<String> = self.climates.iter().map(|(n, _)| format!("`{n}`")).collect();
                Err(format!("no load case `{name}` with heat, ambient or fan lines{}", if names.is_empty() { String::new() } else { format!(" (there are {})", names.join(", ")) }))
            });
        }
        whole(self.climates.first().cloned().unwrap_or_else(|| ("main".into(), Climate::default())))
    }
}

/// The triangles of a face, and what of it is meant.
pub(crate) type OfFace = (Vec<[Vec3; 3]>, ploceus_geom::Within);

/// Faces of a part (or a point on it), with their extent and mean outward normal.
#[derive(Clone, Debug)]
pub(crate) struct Spot {
    pub part: usize,
    pub tris: Vec<[Vec3; 3]>,
    /// Stretches of other faces that are theirs too: all of each face, and what of it.
    pub stretches: Vec<OfFace>,
    /// Their area centroid (or the point given), mean outward normal (zero when they face
    /// every way), and box.
    pub point: Vec3,
    pub normal: Vec3,
    pub lo: Vec3,
    pub hi: Vec3,
}

impl Spot {
    fn from_tris(part: usize, tris: Vec<[Vec3; 3]>) -> Spot {
        let (mut area, mut c, mut n) = (0.0, Vec3::ZERO, Vec3::ZERO);
        let (mut lo, mut hi) = (v3(f64::INFINITY, f64::INFINITY, f64::INFINITY), v3(f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY));
        for t in &tris {
            let cr = (t[1] - t[0]).cross(t[2] - t[0]);
            let a = cr.length() / 2.0;
            area += a;
            c += (t[0] + t[1] + t[2]) * (a / 3.0);
            n += cr * 0.5;
            for p in t {
                lo = lo.min(*p);
                hi = hi.max(*p);
            }
        }
        let point = if area > 0.0 { c / area } else { lo };
        let normal = if n.length() > 1e-6 * area.max(1e-12) { n.normalized() } else { Vec3::ZERO };
        Spot { part, tris, stretches: Vec::new(), point, normal, lo, hi }
    }

    /// The area of its triangles, mm².
    pub fn area(&self) -> f64 {
        self.tris.iter().map(|t| (t[1] - t[0]).cross(t[2] - t[0]).length() / 2.0).sum()
    }

    /// As a region of cells for the heat solver: the faces' box grown by `grow`, or a ball
    /// round the point.
    pub fn region(&self, grow: f64) -> ploceus_sim::thermal::Region {
        if self.tris.is_empty() {
            ploceus_sim::thermal::Region::Sphere { center: self.point, radius: grow.max(3.0) }
        } else {
            let g = v3(grow, grow, grow);
            ploceus_sim::thermal::Region::Box { lo: self.lo - g, hi: self.hi + g }
        }
    }
}

pub(crate) fn closest(p: Vec3, [a, b, c]: [Vec3; 3]) -> Vec3 {
    let (ab, ac, ap) = (b - a, c - a, p - a);
    let (d1, d2) = (ab.dot(ap), ac.dot(ap));
    if d1 <= 0.0 && d2 <= 0.0 {
        return a;
    }
    let bp = p - b;
    let (d3, d4) = (ab.dot(bp), ac.dot(bp));
    if d3 >= 0.0 && d4 <= d3 {
        return b;
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        return a + ab * (d1 / (d1 - d3));
    }
    let cp = p - c;
    let (d5, d6) = (ab.dot(cp), ac.dot(cp));
    if d6 >= 0.0 && d5 <= d6 {
        return c;
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        return a + ac * (d2 / (d2 - d6));
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        return b + (c - b) * ((d4 - d3) / ((d4 - d3) + (d5 - d6)));
    }
    let denom = 1.0 / (va + vb + vc);
    a + ab * (vb * denom) + ac * (vc * denom)
}

/// The world point and outward face name of a part nearest `q` (`dish.tray.floor`).
pub(crate) fn face_near(cx: &Cx, i: usize, q: Vec3) -> Option<String> {
    let m = cx.mesh(i)?;
    let b = cx.ev.parts[i].body.as_ref()?;
    let mut best = (f64::INFINITY, None);
    for (t, f) in m.triangles.iter().zip(&m.tri_face) {
        let d = closest(q, t.map(|k| m.positions[k as usize])).distance(q);
        if d < best.0 {
            best = (d, Some(*f));
        }
    }
    let f = best.1?;
    let tag = &b.faces[f.ix()].tag;
    Some(format!("{}.{}.{}", cx.ev.parts[i].name, tag.feature, tag.role))
}

/// The outward face of a part near `q` that faces most along `dir` (the face a part lands on:
/// the floor-facing one among those within 1.5 mm, not an inside face behind it).
pub(crate) fn face_toward(cx: &Cx, i: usize, q: Vec3, dir: Vec3) -> Option<String> {
    let m = cx.mesh(i)?;
    let b = cx.ev.parts[i].body.as_ref()?;
    let tris: Vec<([Vec3; 3], ploceus_kernel::FaceId)> = m.triangles.iter().zip(&m.tri_face).map(|(t, f)| (t.map(|k| m.positions[k as usize]), *f)).collect();
    let near = tris.iter().map(|(t, _)| closest(q, *t).distance(q)).fold(f64::INFINITY, f64::min);
    let mut best: Option<(f64, ploceus_kernel::FaceId)> = None;
    for (t, f) in &tris {
        if closest(q, *t).distance(q) > near + 1.5 {
            continue;
        }
        let n = (t[1] - t[0]).cross(t[2] - t[0]);
        if n.length() < 1e-12 {
            continue;
        }
        let along = n.normalized().dot(dir);
        if best.is_none_or(|x| along > x.0) {
            best = Some((along, *f));
        }
    }
    let tag = &b.faces[best?.1.ix()].tag;
    Some(format!("{}.{}.{}", cx.ev.parts[i].name, tag.feature, tag.role))
}

/// A part's mesh as the heat and water solvers take it.
pub(crate) fn solid_mesh(m: &Mesh) -> ploceus_sim::solidmesh::SolidMesh {
    ploceus_sim::solidmesh::SolidMesh::new(m.positions.clone(), m.triangles.clone())
}

/// A part's mesh as the dynamics and kinematics solvers take it.
pub(crate) fn tri_mesh(m: &Mesh) -> ploceus_sim::dynamics::TriMesh {
    ploceus_sim::dynamics::TriMesh { positions: m.positions.clone(), triangles: m.triangles.clone() }
}

/// A part's material as the thermal checks know it (conductivity, Tg, heat deflection,
/// expansion, stiffness), from its `material` or the printer's, and whether it was assumed.
pub(crate) fn thermal_material(cx: &Cx, i: usize) -> Res<(ploceus_sim::softening::ThermalMaterial, bool)> {
    thermal_of(&cx.ev.parts[i])
}

pub(crate) fn thermal_of(p: &crate::PartModel) -> Res<(ploceus_sim::softening::ThermalMaterial, bool)> {
    let (m, assumed) = made_of(p)?;
    if m.conducts().is_none() {
        return Err(lacks(m, "conductivity", "167 W/m/K"));
    }
    Ok((ploceus_sim::softening::thermal(m), assumed))
}

/// What a part is made of, and whether that was assumed.
pub(crate) fn made_of(p: &crate::PartModel) -> Res<(&'static crate::material::Material, bool)> {
    crate::material::of(p).map(|o| (o.row, o.assumed)).ok_or_else(|| crate::material::untold(p))
}

/// A material of the design's own that does not say what a check needs.
pub(crate) fn lacks(m: &crate::material::Material, key: &str, ex: &str) -> String {
    format!("the material `{}` does not say its {}: add `{key}: {ex}` to it", m.name, key.replace('_', " "))
}

/// `pose: "lid=60, arm=90"`: joint values by part.
pub(crate) fn pose_values(cx: &Cx, e: &Expr) -> Res<Vec<(String, f64)>> {
    let s = match &e.kind {
        // (`"lid={open}"`: a param or a sum of them in braces, as in any text.)
        ExprKind::Str(s) => cx.ev.words(s, e.span)?,
        // `pose: {lid: 60, arm: swing/2}`: worked out.
        ExprKind::Record(fields) => {
            let mut out = Vec::new();
            for (k, v) in fields {
                let x = match cx.ev.eval(v, None, true) {
                    Ok(Value::Num(x, Some(d))) if d == Dim::ANGLE => trim(x.to_degrees()),
                    Ok(Value::Num(x, _)) => trim(x),
                    Ok(Value::Words(w)) if w.len() == 1 => w[0].clone(),
                    _ => return Err(format!("`pose:` takes a number for `{}` (degrees for a hinge, mm for a slide), or `min` / `max`", k.name)),
                };
                out.push(format!("{}={x}", k.name));
            }
            out.join(", ")
        }
        _ => return Err("`pose:` takes joint values: `pose: {lid: 60, arm: 90}`, or in quotes `pose: \"lid=60, arm=90\"`".into()),
    };
    crate::loops::read_pose(cx.model, &s)
}

/// Read the thermal and airflow lines: by case, with problems located.
fn climates(ev: &Ev, file: &File, cx_diags: &mut Vec<Diag>, cx: &Cx) -> Vec<(String, Climate)> {
    let mut shared = Climate::default();
    let mut cases: Vec<(String, Climate)> = Vec::new();
    for it in &file.items {
        let Item::Loads { case, lines, .. } = it else { continue };
        let mut mine = Climate::default();
        let mut any = false;
        for l in lines.iter().filter(|l| is_sim_line(&l.kind.name)) {
            any = true;
            if let Err(d) = heat::read_line(cx, l, &mut mine) {
                let what: Vec<String> = std::iter::once(l.kind.name.clone()).chain(l.value.as_ref().map(crate::expr::render)).collect();
                mine.refused.get_or_insert_with(|| format!("the line `{}` could not be read, so nothing is worked out without it: see `problems`", what.join(" ")));
                cx_diags.push(d);
            }
        }
        if !any {
            continue;
        }
        match case {
            None => {
                if mine.ambient.is_some() {
                    if shared.ambient.is_some() {
                        let span = lines.first().map_or(Span::default(), |l| l.span);
                        cx_diags.push(Diag::error("E0670", "the room has one `ambient` line outside the load cases", span).fix("keep one; give other temperatures in a `loadcase name { ambient … }`"));
                    } else {
                        shared.ambient = mine.ambient;
                    }
                }
                shared.sources.extend(mine.sources);
                shared.held.extend(mine.held);
                shared.fans.extend(mine.fans);
                shared.contacts.extend(mine.contacts);
                shared.refused = shared.refused.take().or(mine.refused);
            }
            Some(c) => cases.push((c.name.clone(), mine)),
        }
    }
    let _ = ev;
    let mut out = Vec::new();
    if !shared.is_empty() || cases.is_empty() {
        out.push(("main".to_string(), shared.clone()));
    }
    for (n, c) in cases {
        let mut all = shared.clone();
        if c.ambient.is_some() {
            all.ambient = c.ambient;
        }
        all.sources.extend(c.sources);
        all.held.extend(c.held);
        all.fans.extend(c.fans);
        all.contacts.extend(c.contacts);
        all.refused = all.refused.or(c.refused);
        out.push((n, all));
    }
    if out.iter().all(|(_, c)| c.is_empty()) {
        out.clear();
    }
    out
}

/// Answer every deferred check and add the facts the reduced models give on every build.
/// `units`: the file each line is from, when there are several (a line's values are its file's).
pub(crate) fn run(ev: &mut Ev, file: &File, units: &[usize], model: &mut Model) {
    let t0 = std::time::Instant::now();
    let (answers, notes, diags, heat, studied) = {
        let snapshot: &Model = model;
        let around = crate::asked::Around::new(ev, file, snapshot);
        let mut cx = Cx::new(ev, snapshot);
        let mut d = Vec::new();
        let cl = climates(ev, file, &mut d, &cx);
        cx.climates = cl;
        cx.file = Some(file);
        cx.diags.borrow_mut().extend(d);
        // The deferred checks, in the order they are written.
        let of = |own: &dyn Fn(usize) -> bool| -> Vec<(&Expr, String)> {
            file.items
                .iter()
                .enumerate()
                .filter(|(k, _)| own(units.get(*k).copied().unwrap_or(0)))
                .filter_map(|(_, it)| if let Item::Check { expr, .. } | Item::Require { expr, .. } = it { Some((expr, crate::expr::check_text(expr))) } else { None })
                .filter(|(expr, text)| defer(text, expr).is_some())
                .collect()
        };
        let asked = of(&|u| u == 0);
        let tell = |(expr, text): &(&Expr, String)| {
            let told = |r| crate::stated::told(ev, file, &snapshot.loads, expr, r);
            if let Some(mut r) = around.known(ev, text) {
                if r.waits() && let Some(why) = crate::sim::bad_ignore(ev, file, expr) {
                    r.detail = why;
                }
                return told(r);
            }
            let before = cx.diags.borrow().len();
            let r = answer(&cx, expr, text.clone());
            around.keep(ev, &r, &cx.diags.borrow()[before..], Vec::new());
            let r = told(r);
            crate::progress::answered(text, &r);
            r
        };
        // What is measured in a pose takes no solve: told first, so that it is known when a
        // solve is stopped by a limit.
        let mut early: Vec<Option<CheckReport>> = asked.iter().map(|a| call_of(a.0).is_some_and(|c| poses::POSED.contains(&c.0)).then(|| tell(a))).collect();
        let slow: Vec<(&Expr, String)> = asked.iter().zip(&early).filter(|x| x.1.is_none()).map(|x| x.0.clone()).collect();
        let slow: Vec<(&Expr, String)> = slow.into_iter().filter(|(_, text)| around.known(ev, text).is_none()).collect();
        // (What gets how warm is told of every design that heats something, unless nothing is
        // to be solved.)
        let heat_told = ev.run.heat();
        crate::ahead::physics(ev, snapshot, file, if heat_told { &cx.climates } else { &[] }, &slow);
        let mut answers: Vec<(String, CheckReport)> = asked.iter().zip(&mut early).map(|(a, e)| (a.1.clone(), e.take().unwrap_or_else(|| tell(a)))).collect();
        let mut others: Vec<usize> = units.iter().copied().filter(|&u| u != 0).collect();
        others.dedup();
        for u in others {
            let asked = of(&|x| x == u);
            if asked.is_empty() {
                continue;
            }
            let mut own = ev.copy();
            own.reads.begin();
            own.vars = ev.scopes[u].clone();
            own.here = ev.unit_at.get(&u).copied();
            let parts = File { items: file.items.iter().zip(units).filter(|(it, of)| **of == u && matches!(it, Item::Part(_))).map(|x| x.0.clone()).collect() };
            let was = crate::printer::speaking_of(crate::printer::said(&parts));
            let mut there = Cx::new(&own, snapshot);
            there.climates = cx.climates.clone();
            there.file = Some(file);
            answers.extend(asked.iter().map(|(expr, text)| {
                let r = around.known(&own, text).unwrap_or_else(|| {
                    let before = there.diags.borrow().len();
                    let r = answer(&there, expr, text.clone());
                    around.keep(&own, &r, &there.diags.borrow()[before..], ev.reads.so_far());
                    r
                });
                (text.clone(), crate::stated::told(ev, file, &snapshot.loads, expr, r))
            }));
            crate::printer::speaking_of(was);
            cx.diags.borrow_mut().extend(there.diags.into_inner());
            cx.studied.borrow_mut().extend(there.studied.into_inner());
        }
        let mut notes = Vec::new();
        if answers.iter().any(|a| !a.1.waits()) {
            let pass = answers.iter().filter(|a| a.1.pass == Some(true)).count();
            let fail = answers.iter().filter(|a| a.1.pass == Some(false)).count();
            let unrun: Vec<String> = answers.iter().filter(|a| a.1.pass.is_none() && !a.1.waits()).map(|a| format!("`{}`", a.0)).collect();
            notes.push(format!(
                "simulations: {} check{} simulated after the build ({pass} pass, {fail} fail){}; each says which tier answered it",
                answers.iter().filter(|a| !a.1.waits()).count(),
                if answers.iter().filter(|a| !a.1.waits()).count() == 1 { "" } else { "s" },
                if unrun.is_empty() { String::new() } else { format!(", not answered: {}", unrun.join(", ")) }
            ));
        }
        // Facts on every build (reduced tier) and the heat solve when there is heat.
        let mut notes = crate::Note::all("N0705", notes);
        if heat_told {
            notes.extend(crate::Note::all("N0700", heat::facts(&cx)));
            notes.extend(crate::Note::all("N0701", air::facts(&cx)));
        }
        notes.extend(crate::Note::all("N0702", water::facts(&cx)));
        notes.extend(crate::Note::all("N0703", mass::balance_facts(&cx)));
        mass::heavy_solids(&cx, file);
        let heat = if heat_told { heat::maps(&cx) } else { Vec::new() };
        let heat_waits = !heat_told && cx.climates.iter().any(|(_, c)| !c.sources.is_empty() || !c.held.is_empty());
        around.done(ev);
        let studied = cx.studied.into_inner();
        let mut diags = cx.diags.into_inner();
        diags.sort_by_key(|d| d.span.start);
        (answers, notes, diags, (heat, heat_waits), studied)
    };
    (model.heat, model.heat_waits) = heat;
    model.studied = studied;
    for (text, r) in answers {
        if let Some(c) = model.checks.iter_mut().find(|c| c.text == text && c.detail == DEFERRED) {
            *c = r;
        }
    }
    // A deferred check this file does not hold (another file's): say so rather than pass it by.
    for c in model.checks.iter_mut().filter(|c| c.detail == DEFERRED) {
        c.detail = "not simulated: write it in the design's own file".into();
    }
    model.notes.extend(notes);
    ev.diags.extend(diags);
    crate::cache::trace(&format!("simulations: {:.1} ms", t0.elapsed().as_secs_f64() * 1e3));
}

/// One piece of what the deferred checks and the facts given on every build work out.
pub(crate) enum Rehearsal<'a> {
    /// A case's heat solve (or, without heat, its airflow).
    Case(&'a (String, Climate)),
    /// The water facts.
    Water,
    Check(&'a (&'a Expr, String)),
}

/// Works out a piece, for what it leaves in the solvers' caches.
pub(crate) fn rehearse(ev: &Ev, model: &Model, file: &File, climates: &[(String, Climate)], piece: &Rehearsal) {
    let mut cx = Cx::new(ev, model);
    cx.climates = climates.to_vec();
    cx.file = Some(file);
    match piece {
        Rehearsal::Check((expr, text)) => {
            answer(&cx, expr, text.clone());
        }
        // The case solves share geometry but are otherwise independent.
        // Facts are still formatted on the original context in source order.
        Rehearsal::Case((case, c)) => {
            if !c.sources.is_empty() || !c.held.is_empty() {
                heat::run(&cx, case, c);
            } else if !c.fans.is_empty() {
                air::run(&cx, case, c);
            }
        }
        Rehearsal::Water => {
            water::facts(&cx);
        }
    }
}

fn measured(cx: &Cx, name: &str, args: &[Arg], cmp: Option<(BinOp, &Expr)>, text: &str) -> Res<Answer> {
    match name {
        "temperature" => heat::temperature(cx, args, cmp.is_some_and(|c| matches!(c.0, BinOp::Gt | BinOp::Ge))),
        "keeps_shape" => heat::keeps_shape(cx, args),
        "air_rise" | "airflow" => air::check(cx, name, args),
        "drain_time" | "water_left" => water::check(cx, name, args),
        "thermal_fit" => expand::check(cx, args),
        "stays_upright" => dynamic::stays_upright(cx, args),
        "stays_put" => dynamic::stays_put(cx, args),
        "survives_drop" => dynamic::survives_drop(cx, args),
        "drive_torque" => mech::drive_torque(cx, args),
        "cycle" => mech::cycle(cx, args),
        "holds_at" => mech::holds_at(cx, args),
        "one_way" => oneway::one_way(cx, args),
        "sequence" => sequence::check(cx, args),
        "drive_time" => mech::drive_time(cx, args),
        "wear" => wear::check(cx, args),
        "gear_safety" => tooth::check(cx, args),
        "heating_time" | "cooling_time" => heat::how_long(cx, name, args),
        _ if studies::NAMES.contains(&name) => studies::check(cx, text, name, args, cmp.and_then(|c| cx.ev.eval(c.1, None, false).ok()), cmp.is_some_and(|c| matches!(c.0, BinOp::Lt | BinOp::Le))),
        "tip_angle" => poses::tip_angle(cx, args),
        "water_held" => poses::water_held(cx, args),
        _ if poses::POSED.contains(&name) => poses::posed_measure(cx, name, args),
        _ => Err(format!("`{name}` is not simulated")),
    }
}

/// A check on heat that names no case, where several have heat, air or a room of their own: the worst
/// of them.
fn worst_climate(cx: &Cx, e: &Expr, text: &str) -> Option<CheckReport> {
    const BY_CLIMATE: [&str; 5] = ["temperature", "air_rise", "airflow", "heating_time", "cooling_time"];
    let (name, args, cmp) = call_of(e)?;
    if !BY_CLIMATE.contains(&name) || cx.climates.len() < 2 || named(args, "case").is_some() {
        return None;
    }
    // (How long it takes to warm is asked of the cases that warm it.)
    let warms = |c: &Climate| !name.ends_with("_time") || !c.sources.is_empty() || !c.held.is_empty() || c.refused.is_some();
    let cases: Vec<&String> = cx.climates.iter().filter(|(_, c)| warms(c)).map(|(n, _)| n).collect();
    let least = cmp.is_some_and(|c| matches!(c.0, BinOp::Gt | BinOp::Ge));
    let mut worst: Option<(CheckReport, f64)> = None;
    for case in &cases {
        let mut own = e.clone();
        let arg = Arg { name: Some(ploceus_lang::ast::Ident { name: "case".into(), span: e.span }), value: Expr { kind: ExprKind::Name((*case).clone()), span: e.span } };
        args_of(&mut own)?.push(arg);
        let (_, args, _) = call_of(&own)?;
        let value = match measured(cx, name, args, cmp, text) {
            Ok(Answer::Measure(v, ..) | Answer::Near(v, ..)) => v,
            _ => f64::NAN,
        };
        // (An estimate that keeps the limit in one case is no pass, but another may still miss it.)
        let r = found(cx, &own, text.to_string());
        // (One that cannot be answered leaves the worst unknown.)
        if value.is_nan() || r.pass.is_none() {
            return Some(CheckReport { detail: format!("case {case}: {}", r.detail), ..r });
        }
        if worst.as_ref().is_none_or(|w| if least { value < w.1 } else { value > w.1 }) {
            worst = Some((r, value));
        }
        if let Some(w) = worst.as_mut().filter(|w| w.1 == value && !w.0.detail.contains(", the worst of ")) {
            w.0.detail += &format!(" [case {case}, the worst of {}]", cases.len());
        }
    }
    worst.map(|w| crate::estimates::told(w.0))
}

/// The arguments of the call a check makes.
fn args_of(e: &mut Expr) -> Option<&mut Vec<Arg>> {
    match &mut e.kind {
        ExprKind::Call { args, .. } => Some(args),
        ExprKind::Binary { lhs, .. } => args_of(lhs),
        _ => None,
    }
}

/// One deferred check.
fn answer(cx: &Cx, e: &Expr, text: String) -> CheckReport {
    let _running = call_of(e).map(|(what, args, _)| {
        let word = |e: Option<&Expr>| e.and_then(|e| if let ExprKind::Name(n) = &e.kind { Some(n.clone()) } else { None }).unwrap_or_default();
        crate::running::start(&word(args.first().map(|a| &a.value)), what, &word(named(args, "case")))
    });
    crate::estimates::told(found(cx, e, text))
}

fn found(cx: &Cx, e: &Expr, text: String) -> CheckReport {
    let Some((name, args, cmp)) = call_of(e) else {
        return CheckReport { text, pass: None, detail: "not a simulated check".into(), look: None };
    };
    if let Some(r) = worst_climate(cx, e, &text) {
        return r;
    }
    let (got, off) = match measured(cx, name, args, cmp, &text) {
        Ok(Answer::Near(v, dim, how, off)) => (Ok(Answer::Measure(v, dim, how)), off),
        got => (got, 0.0),
    };
    match (got, cmp) {
        (Ok(Answer::Near(..)), _) => unreachable!("made a measure above"),
        (Err(why), _) => CheckReport { text, pass: None, detail: why, look: None },
        (Ok(Answer::Verdict(pass, detail)), None) => CheckReport { text, pass: Some(pass), detail, look: None },
        (Ok(Answer::Verdict(_, detail)), Some(_)) => CheckReport { text, pass: None, detail: format!("`{name}` is a pass/fail check, not a measure: write `check {name}(…)` alone ({detail})"), look: None },
        (Ok(Answer::Measure(v, dim, how)), None) => CheckReport { text, pass: None, detail: format!("{} is {}{how}; compare it with a value: `check {name}(…) <= …`", name, shown(v, dim)), look: None },
        (Ok(Answer::Measure(v, dim, how)), Some((op, rhs))) => {
            let shown = format!("{name} is {}{how}", shown(v, dim));
            match cx.ev.eval(rhs, None, false).and_then(|r| crate::expr::binary(op, Value::Num(v, Some(dim)), r, e.span)) {
                Ok(Value::Bool(b)) if off > 0.0 && matches!(cx.ev.eval(rhs, None, false), Ok(Value::Num(l, _)) if (v - l).abs() < off) => CheckReport {
                    text,
                    pass: None,
                    detail: if off.is_finite() {
                        format!("not proven: it {} the limit by less than it may be off by ({}), so give it a little more room. {shown}", if b { "keeps" } else { "misses" }, spread(off, dim))
                    } else {
                        format!("not proven: a finer grid still changes the figure, so it is not known yet; so far it {} the limit. {shown}", if b { "keeps" } else { "misses" })
                    },
                    look: None,
                },
                Ok(Value::Bool(b)) => {
                    // What it measures holds, of a part that would no longer be whole.
                    if b && how.contains(studies::TEARS) {
                        cx.diags.borrow_mut().push(
                            Diag::warning("W0649", format!("`{text}` holds, but bent that far the material is stretched past what it takes even once: it cracks or stays bent, and what is worked out past that is not to be trusted"), e.span)
                                .fix("thin or lengthen what bends, or round its root, until `check flex_strain(…)` is under what the material takes (the check's line says how much), or use a stretchier one"),
                        );
                    }
                    CheckReport { text, pass: Some(b), detail: shown, look: None }
                }
                Ok(_) => CheckReport { text, pass: None, detail: "a check compares with <, <=, >, >= or ==".into(), look: None },
                Err(_) => CheckReport { text, pass: None, detail: format!("{shown}; {}", crate::expr::unread_limit(cx.ev, rhs, dim)), look: None },
            }
        }
    }
}

/// A measure as the digest shows it: `never` for a time that does not end.
fn shown(v: f64, dim: Dim) -> String {
    match (v.is_finite(), dim == Dim::TIME) {
        // (A strain of 0.00137 is not 0.001.)
        (true, _) if dim == Dim::NONE && (1e-6..0.1).contains(&v.abs()) => format!("{v:.2e}").parse::<f64>().map_or_else(|_| v.to_string(), |v| v.to_string()),
        (true, _) => ploceus_lang::units::show(round_sig(v, dim), dim),
        (false, true) => "never".into(),
        (false, false) => if v > 0.0 { "unbounded".into() } else { "-unbounded".into() },
    }
}

/// By how much a measure may be off, said (a temperature's is a difference, not one of its own).
fn spread(off: f64, dim: Dim) -> String {
    match dim {
        Dim::TEMPERATURE | Dim::TEMP_DELTA => format!("{} °C", r1(off)),
        _ if !off.is_finite() => "there is nothing to tell by".into(),
        _ => shown(off, dim),
    }
}

/// A value rounded for showing (a temperature to 0.1 °C, others to 3 significant figures).
pub(crate) fn round_sig(v: f64, dim: Dim) -> f64 {
    if dim == Dim::TEMPERATURE {
        let c = v - ploceus_lang::units::ZERO_C;
        return (c * 10.0).round() / 10.0 + ploceus_lang::units::ZERO_C;
    }
    if v == 0.0 || !v.is_finite() {
        return v;
    }
    let mag = 10f64.dpowf(v.abs().dlog10().floor() - 2.0);
    (v / mag).round() * mag
}

/// A point as the digest prints it.
pub(crate) fn pt(p: Vec3) -> String {
    crate::checks::pt(p)
}

pub(crate) fn r1(x: f64) -> String {
    trim((x * 10.0).round() / 10.0)
}

/// The language reference for these lines and checks (`ploceus docs sim`).
pub fn docs() -> &'static str {
    include_str!("docs.txt")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_small_strain_is_not_rounded_away() {
        assert_eq!(shown(0.000379, Dim::NONE), "0.000379");
        assert_eq!(shown(0.013719, Dim::NONE), "0.0137");
        assert_eq!(shown(0.0, Dim::NONE), "0");
        assert_eq!(shown(1.94, Dim::NONE), "1.94");
    }
}
