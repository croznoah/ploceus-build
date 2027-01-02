//! Structural simulation in the build: the solvers of `ploceus_sim` read the design's load cases
//! (`load`, `pressure`, `fixed`, `gravity`, `loadcase`) and answer `check` lines and digest
//! facts.
//!
//! Tiers (the agreed simulation design):
//! - reduced models found from the geometry (a cantilever or fixed-fixed beam cut into
//!   sections, a plate held round its edge, a pressure vessel) run on every build, for every
//!   loaded part, in milliseconds: the `structural:` notes;
//! - FEA answers every check that reads a part's strength, stiffness or buckling: each load case
//!   solved once, on finer and finer meshes until what it is judged by settles, cached by everything
//!   it reads (`sim::fea`). The limit has no say in it. A check that keeps its limit by less than the
//!   last finer mesh changed is not proven, and says so;
//!
//! Every answer says which tier gave it, its assumptions, and what was skipped.
//!
//! Checks: `deflection(part, at: …)`, `stress(part)`, `safety_factor(part)`, `buckling(part)`,
//! `fatigue(part, cycles: N)`, `creep(part, at: …, for: 1 year)`, and for details:
//! `snap_strain(part.hook)`, `hinge_strain(part.hinge, angle: 180 deg)`,
//! `pullout(part.screws)`, `strip_torque(part.screws)`, `bearing(part.holes, load: 200 N,
//! toward: +x)`. Each takes `case: name` to read one load case (otherwise the worst).

mod beam;
pub(crate) mod details;
pub mod fea;
pub(crate) mod mat;
mod plate;
mod root;
pub(crate) mod section;
mod shapes;

use ploceus_geom::math::Math;
use crate::loads::LoadCase;
use crate::value::{PartRef, Value};
use crate::{CheckReport, Ev, Model};
use mat::SimMat;
use ploceus_geom::{Vec3, v3};
use ploceus_lang::ast::{Arg, BinOp, Expr, ExprKind, File, Item};
use ploceus_lang::diag::{Diag, Span};
use ploceus_lang::units::{Dim, show, trim};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::collections::HashMap;
use std::time::Duration;

/// The measures checks can use here.
pub(crate) const MEASURES: &[&str] = &["deflection", "stress", "safety_factor", "buckling", "fatigue", "creep", "snap_strain", "hinge_strain", "pullout", "strip_torque", "bearing"];

/// The processor time this process may use before the system ends it, s (0: as much as it likes).
static PROCESSOR: AtomicU64 = AtomicU64::new(0);
/// What of it is for everything after the simulations: the checks, the digest, the pictures.
const AFTER: f64 = 8.0;

/// An agent's shell gives each command so much processor time, and all threads count towards it: a
/// long run must end before that does, or the whole build is lost with it.
pub fn set_processor_limit(secs: f64) {
    PROCESSOR.store(secs as u64, Ordering::Relaxed);
}

/// How long all threads together can still work.
fn processor_left() -> Duration {
    let most = PROCESSOR.load(Ordering::Relaxed) as f64;
    let used = ploceus_sim::budget::processor_used().filter(|_| most > 0.0);
    // (Solves keep about nine tenths of them busy.)
    let threads = (0.9 * std::thread::available_parallelism().map_or(1, |n| n.get()) as f64).max(1.0);
    // (A run is let go on for half as long again before it is refused: that must fit too.)
    used.map_or(Duration::MAX, |u| Duration::from_secs_f64(((most - u.as_secs_f64() - AFTER.min(0.2 * most)) / threads / 1.5).max(0.2)))
}

/// As long as a solve takes: a day, which none does, or all the processor time there is.
const AS_LONG_AS_IT_TAKES: Duration = Duration::from_secs(86_400);

/// How long a solve may take: as long as it needs. Only where the system would end this process first
/// (see [`set_processor_limit`]) is it stopped, and then it has no answer: how long it takes never
/// changes what it answers.
pub(crate) fn within() -> Duration {
    AS_LONG_AS_IT_TAKES.min(processor_left())
}

/// Why a run was stopped, if it was.
pub(crate) fn short_of_processor() -> String {
    match PROCESSOR.load(Ordering::Relaxed) {
        n if n > 0 => format!("; a command here may use {n} s of processor time, all threads together, and going on would have ended the build: what is solved is kept, so build again and it goes on from there"),
        _ => String::new(),
    }
}

static REDUCED_ONLY: AtomicBool = AtomicBool::new(false);

/// Answer every structural check in this process from the reduced models and the FEA cache
/// only, never solving FEA now (`ploceus optimize` screens its samples this way, then builds the
/// candidates it picks with the full tiered rule).
pub fn set_reduced_only(on: bool) {
    REDUCED_ONLY.store(on, Ordering::Relaxed);
}

/// Whether [`set_reduced_only`] is on.
pub fn reduced_only() -> bool {
    REDUCED_ONLY.load(Ordering::Relaxed)
}

pub(crate) fn g(x: f64) -> String {
    if !x.is_finite() {
        return if x > 0.0 { "unbounded".into() } else { "-unbounded".into() };
    }
    let a = x.abs();
    let r = if a >= 100.0 {
        x.round()
    } else if a >= 10.0 {
        (x * 10.0).round() / 10.0
    } else if a >= 1.0 {
        (x * 100.0).round() / 100.0
    } else {
        let digits = (-(a.max(1e-12).dlog10().floor()) as i32 + 2).min(9);
        let k = 10f64.powi(digits);
        (x * k).round() / k
    };
    if a < 1.0 && a > 0.0 {
        let s = format!("{r:.9}");
        let s = s.trim_end_matches('0').trim_end_matches('.');
        return s.to_string();
    }
    trim(r)
}

pub(crate) fn fmt_pt(p: Vec3) -> String {
    crate::checks::pt(p)
}

/// How a tier answers a point asked about.
#[derive(Clone, Debug)]
pub(crate) enum Probe {
    /// The beam's centreline deflection by distance along it.
    Beam { origin: Vec3, e: Vec3, profile: Vec<(f64, Vec3)> },
    /// Displacements FEA worked out at the points asked about.
    Points(Vec<(Vec3, Vec3)>),
    /// Only the peak is known.
    Max,
    /// The flat-plate model's deflections over its outline.
    Plate(Box<plate::Field>),
}

/// An inside corner at a step in a beam's section (7.S5).
#[derive(Clone, Debug)]
pub(crate) struct Corner {
    pub at: Vec3,
    pub big: f64,
    pub small: f64,
    pub r: f64,
    pub sharp: bool,
    pub kt: f64,
    pub at_least: bool,
    pub nominal: f64,
    pub shoulder: Option<String>,
    pub member: Option<String>,
    /// The fillet radius that brings Kt down, and the Kt it gives.
    pub fix_r: Option<(f64, f64)>,
}

/// What one tier says about one part under one load case.
#[derive(Clone, Debug)]
pub(crate) struct Answer {
    /// Which tier and model: "reduced: cantilever beam …", "FEA: 4,210 quadratic tets".
    pub tier: String,
    /// By how much of itself its stress, and how far it moves, may still be off: what the last finer mesh
    /// changed. (`None`: there was none to tell.)
    pub off: (Option<f64>, Option<f64>),
    /// What counts of the stress after many loads, and where, when that was asked.
    pub lasts: Option<(f64, Vec3, Vec3)>,
    /// By how much of itself that may still be off, where it is known apart from the rest.
    pub lasts_off: Option<f64>,
    pub buckling_off: Option<f64>,
    /// How much further it bends and how much more it is stressed at half of what buckles it, of itself.
    pub leans: ploceus_sim::buckling::Leans,
    pub fea: bool,
    pub max_defl: f64,
    pub defl_at: Vec3,
    pub defl_dir: Vec3,
    /// Peak stress (MPa): bending + axial for a beam, von Mises for FEA.
    pub stress: f64,
    pub stress_at: Vec3,
    /// The direction the peak stress pulls along (for the printed strength there).
    pub stress_dir: Vec3,
    pub layer_tension: Option<(f64, Vec3)>,
    /// Where a print is nearest what it holds, when that is not where the stress is highest: the stress there,
    /// where, and which way it pulls.
    pub weakest: Option<(f64, Vec3, Vec3)>,
    pub safety: f64,
    pub safety_why: String,
    pub assumptions: Vec<String>,
    pub notes: Vec<String>,
    pub probe: Probe,
    pub buckling: Option<(f64, String)>,
    pub corners: Vec<Corner>,
}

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

impl Answer {
    /// How `p` moves, when this tier knows it there.
    fn moved_at(&self, p: Vec3) -> Option<Vec3> {
        match &self.probe {
            Probe::Points(ps) => ps.iter().find(|(q, _)| (*q - p).length() < 1e-6).map(|x| x.1).filter(|d| d.x.is_finite()),
            _ => None,
        }
    }

    /// Deflection at `p` (mm), and whether it is the peak instead (the tier knows no more).
    fn deflection_at(&self, p: Vec3) -> (f64, bool) {
        match &self.probe {
            Probe::Beam { origin, e, profile } => {
                let s = (p - *origin).dot(*e);
                let k = profile.iter().position(|(x, _)| *x >= s).unwrap_or(profile.len() - 1);
                if k == 0 {
                    return (profile[0].1.length(), false);
                }
                let (a, b) = (profile[k - 1], profile[k]);
                let t = ((s - a.0) / (b.0 - a.0).max(1e-12)).clamp(0.0, 1.0);
                ((a.1 + (b.1 - a.1) * t).length(), false)
            }
            Probe::Points(ps) => match ps.iter().find(|(q, _)| (*q - p).length() < 1e-6) {
                Some((_, d)) if d.x.is_finite() => (d.length(), false),
                _ => (self.max_defl, true),
            },
            Probe::Plate(f) => match f.at(p) {
                Some(d) => (d, false),
                None => (self.max_defl, true),
            },
            Probe::Max => (self.max_defl, true),
        }
    }

    /// Whether `p` was probed and is not in the part's material (no displacement of its own).
    fn probe_outside(&self, p: Vec3) -> bool {
        matches!(&self.probe, Probe::Points(ps) if ps.iter().any(|(q, d)| (*q - p).length() < 1e-6 && !d.x.is_finite()))
    }
}

/// The state of one build's simulations.
pub(crate) struct Sim<'a> {
    /// The design, to build a part again without some of its features (`ignore:`).
    file: &'a File,
    mats: HashMap<usize, Result<SimMat, String>>,
    meshes: HashMap<usize, ploceus_kernel::Mesh>,
    reduced: HashMap<(usize, String), Result<Answer, String>>,
    /// The one-piece section all the load passes through, for parts no reduced model takes.
    roots: HashMap<(usize, String), Option<root::Bound>>,
    fea: HashMap<String, Result<Answer, String>>,
    /// For each case: cycles and time on its load lines.
    case_extra: HashMap<String, (Option<f64>, Option<f64>)>,
    /// The design's `hardware` lines.
    hardware: Vec<Item>,
    /// Only what was solved before and is kept is wanted now.
    recall: bool,
    /// Every point any check asks about on each part (`at:`), so one FEA run per part and case
    /// answers all its checks.
    probes: HashMap<usize, Vec<Vec3>>,
    /// The parts that a check asks when they buckle, or how far they creep, which gets them nearer to
    /// that: of any check, run now or not, so that one by itself is solved as among all of them.
    exactly: std::collections::HashSet<usize>,
    pub diags: Vec<Diag>,
}

impl<'a> Sim<'a> {
    fn new(file: &'a File, ev: &Ev, cases: &[LoadCase]) -> Sim<'a> {
        let mut s = Sim { file, mats: HashMap::new(), meshes: HashMap::new(), reduced: HashMap::new(), roots: HashMap::new(), fea: HashMap::new(), case_extra: HashMap::new(), hardware: file.items.iter().filter(|i| matches!(i, Item::Hardware { .. })).cloned().collect(), probes: HashMap::new(), exactly: all_checks(ev, file).iter().filter_map(|d| buckles(ev, &d.expr)).collect(), diags: Vec::new(), recall: false };
        // `cycles:` and `for:` on load lines, by the case each line is in.
        let mut lines: Vec<(Span, &ploceus_lang::ast::LoadLine)> = Vec::new();
        for it in &file.items {
            if let Item::Loads { lines: ls, .. } = it {
                for l in ls {
                    lines.push((l.span, l));
                }
            }
        }
        for c in cases {
            let (mut cyc, mut hours) = (None, None);
            for ld in &c.loads {
                let Some((_, l)) = lines.iter().find(|(sp, _)| *sp == ld.span) else { continue };
                for cl in &l.clauses {
                    let Some(v) = &cl.value else { continue };
                    match cl.kw.name.as_str() {
                        "cycles" => match ev.eval(v, None, false) {
                            Ok(Value::Num(x, d)) if d.is_none_or(|d| d.is_none()) && x >= 1.0 => cyc = Some(cyc.map_or(x, |c: f64| c.max(x))),
                            Ok(o) => s.diags.push(Diag::error("E0644", format!("`cycles` is how many times the load comes and goes, a number of at least 1, got {}", o.describe()), v.span).fix("e.g. `cycles: 10000`")),
                            Err(_) => {}
                        },
                        "for" => match ev.eval(v, None, false) {
                            Ok(Value::Num(x, Some(d))) if d == Dim::TIME && x > 0.0 => hours = Some(hours.map_or(x / 3600.0, |h: f64| h.max(x / 3600.0))),
                            Ok(o) => s.diags.push(Diag::error("E0644", format!("`for` is how long the load stays on, a time, got {}", o.describe()), v.span).fix("e.g. `for: 1 year`, `for: 500 h`")),
                            Err(_) => {}
                        },
                        _ => {}
                    }
                }
            }
            s.case_extra.insert(c.name.clone(), (cyc, hours));
        }
        s
    }

    fn mat(&mut self, ev: &Ev, i: usize) -> Result<SimMat, String> {
        if !self.mats.contains_key(&i) {
            // (The loads are known by now, so `print: auto` picks the side the printing did.)
            let pm = &ev.parts[i];
            let (side, how) = crate::printing::side_for(pm, &crate::printing::loads(), None);
            let m = mat::of(pm, &crate::printer::current(), &side, how);
            self.mats.insert(i, m);
        }
        self.mats[&i].clone()
    }

    fn mesh(&mut self, ev: &Ev, i: usize) -> Option<&ploceus_kernel::Mesh> {
        if !self.meshes.contains_key(&i) {
            let b = ev.parts.get(i)?.body.as_ref()?;
            self.meshes.insert(i, ploceus_kernel::tessellate(b, &ploceus_kernel::MeshParams { chord_tol: 0.05, max_angle: 0.35 }));
        }
        self.meshes.get(&i)
    }

    /// The reduced answer, or why the part is not a clean beam, plate or vessel.
    fn reduced(&mut self, ev: &Ev, i: usize, case: &LoadCase) -> Result<Answer, String> {
        let key = (i, case.name.clone());
        if let Some(r) = self.reduced.get(&key) {
            return r.clone();
        }
        let r = (|| {
            let m = self.mat(ev, i)?.in_room(case.room.as_ref());
            let pm = &ev.parts[i];
            let body = pm.body.clone().ok_or_else(|| format!("`{}` did not build", pm.name))?;
            let mesh = self.mesh(ev, i).ok_or("no mesh")?.clone();
            if let Some(why) = &case.refused {
                return Err(why.clone());
            }
            if case.supports.iter().any(|s| s.pushes && s.part == pm.name) {
                return Err("held in part by something that only pushes (`rests`)".into());
            }
            let b = beam::solve(pm, &body, &mesh, case, &m);
            if b.is_ok() {
                return b;
            }
            if let Ok(a) = shapes::vessel(pm, &body, case, &m) {
                return Ok(a);
            }
            if let Ok(a) = shapes::plate(pm, &body, &mesh, case, &m) {
                return Ok(a);
            }
            // A flat part of one thickness loaded across it, whatever its outline.
            if let Ok(a) = plate::solve(pm, &mesh, case, &m) {
                return Ok(a);
            }
            Err(format!("not a clean beam, plate or pressure vessel ({})", b.err().unwrap_or_default()))
        })();
        self.reduced.insert(key, r.clone());
        r
    }

    /// The bound at the one-piece section between the supports and the loads (`root`).
    fn root(&mut self, ev: &Ev, i: usize, case: &LoadCase) -> Option<root::Bound> {
        let key = (i, case.name.clone());
        if let Some(r) = self.roots.get(&key) {
            return r.clone();
        }
        let m = self.mat(ev, i).ok().map(|m| m.in_room(case.room.as_ref()));
        let name = ev.parts[i].name.clone();
        let r = match (m, self.mesh(ev, i).cloned()) {
            _ if case.refused.is_some() => None,
            (Some(m), Some(mesh)) => root::bound(&name, &mesh, case, &m),
            _ => None,
        };
        self.roots.insert(key, r.clone());
        r
    }

    /// FEA's answer, with its stress raised to what statics says the most loaded section carries
    /// where FEA has less and has not settled: a mesh too coarse to bend right. (Settled, it knows better
    /// than a slice through two arms taken for one beam, which is over by a seventh.)
    fn at_least_root(&mut self, ev: &Ev, i: usize, case: &LoadCase, mut a: Answer) -> Answer {
        let Some(b) = self.root(ev, i, case).filter(|b| b.stress > a.stress) else { return a };
        if a.off.0.is_some_and(f64::is_finite) {
            // (It never should be far under: that is how a root left out as a spike was found.)
            if b.stress > 1.05 * a.stress && std::env::var_os("PLOCEUS_SIM_DEBUG").is_some() {
                eprintln!("  UNDER BY HAND: `{}` {}: {} MPa, and {}", ev.parts[i].name, case.name, g(a.stress), b.text());
            }
            return a;
        }
        a.stress = b.stress;
        a.stress_at = b.at;
        a.stress_dir = b.dir;
        let sf = b.yield_ / b.stress;
        if sf < a.safety {
            a.safety = sf;
            a.safety_why = format!("against yield {} MPa along the part{}, by beam bending: the section through {} ({}) carries all the load, more than FEA shows beside the sharp edge there", g(b.yield_), if b.way.is_empty() { String::new() } else { format!(" ({})", b.way) }, fmt_pt(b.centre), b.size);
        }
        a
    }

    /// The FEA answer, kept.
    fn fea(&mut self, ev: &Ev, i: usize, case: &LoadCase, probes: &[Vec3], enough: Option<f64>, cycles: Option<f64>) -> Result<Answer, String> {
        // One run per part and case answers every check on the part: it is asked about
        // all the points any check names (gathered before the checks run).
        let mut all: Vec<Vec3> = self.probes.get(&i).cloned().unwrap_or_default();
        for p in probes {
            if !all.iter().any(|q| (*q - *p).length() < 1e-9) {
                all.push(*p);
            }
        }
        let exactly = self.exactly.contains(&i);
        let key = format!("{i} {} {}", case.name, cycles.or(enough.filter(|e| *e != fea::ENOUGH)).map_or(String::new(), |n| format!("{} {n}", if cycles.is_some() { "tires" } else { "buckles" })));
        if let Some(r) = self.fea.get(&key) {
            return r.clone();
        }
        if let Some(why) = &case.refused {
            return Err(why.clone());
        }
        let m = self.mat(ev, i)?.in_room(case.room.as_ref());
        let pm = &ev.parts[i];
        let body = pm.body.clone().ok_or_else(|| format!("`{}` did not build", pm.name))?;
        let r = match fea::run(pm, &body, case, &m, &all, fea::Effort { enough, exactly, cycles, cache_only: self.recall || reduced_only() }) {
            Err(e) if e == fea::NOT_CACHED && self.recall => Err("not solved here".to_string()),
            Err(e) if e == fea::NOT_CACHED => Err("screened on the reduced models (`ploceus optimize`): FEA runs when this candidate is confirmed".to_string()),
            o => o.map(|o| self.at_least_root(ev, i, case, fea::answer(&o, &m))),
        };
        self.fea.insert(key, r.clone());
        r
    }
}

/// Whether a check line is one of these measures (it waits for the loads).
pub(crate) fn is_sim_check(e: &Expr) -> bool {
    let call = match &e.kind {
        ExprKind::Binary { lhs, .. } => &lhs.kind,
        k => k,
    };
    matches!(call, ExprKind::Call { callee, .. } if matches!(&callee.kind, ExprKind::Name(n) if MEASURES.contains(&n.as_str())))
}

/// The part a whole-part structural check reads (`stress(arm)`, not `snap_strain(lid.clip)`).
fn structural_part(ev: &Ev, e: &Expr) -> Option<usize> {
    let ExprKind::Binary { lhs, .. } = &e.kind else { return None };
    let ExprKind::Call { args, .. } = &lhs.kind else { return None };
    let ExprKind::Name(p) = &args.iter().find(|a| a.name.is_none())?.value.kind else { return None };
    ev.part_index.get(p).copied()
}

/// The part and point a `deflection(part, at: …)` or `creep(part, at: …)` check asks about.
fn probe_of(ev: &Ev, e: &Expr) -> Option<(usize, Vec<Vec3>)> {
    let ExprKind::Binary { lhs, .. } = &e.kind else { return None };
    let ExprKind::Call { args, .. } = &lhs.kind else { return None };
    let at = named(args, "at")?;
    let ExprKind::Name(p) = &args.iter().find(|a| a.name.is_none())?.value.kind else { return None };
    let i = *ev.part_index.get(p)?;
    Some((i, points_of(ev, at).ok()?))
}

/// The part whose buckling factor a check hangs on.
fn buckles(ev: &Ev, e: &Expr) -> Option<usize> {
    let ExprKind::Binary { lhs, .. } = &e.kind else { return None };
    let ExprKind::Call { callee, args } = &lhs.kind else { return None };
    let ExprKind::Name(what) = &callee.kind else { return None };
    let ExprKind::Name(p) = &args.iter().find(|a| a.name.is_none())?.value.kind else { return None };
    matches!(what.as_str(), "buckling" | "creep").then(|| ev.part_index.get(p).copied()).flatten()
}

/// A check line waiting for the loads: where its report is, the line, and the values it is
/// read with.
#[derive(Clone)]
pub(crate) struct Deferred {
    pub index: usize,
    pub expr: Expr,
    pub vars: crate::reads::Vars,
}

impl Deferred {
    /// For another thread: what it reads is not noted here.
    pub(crate) fn copy(&self) -> Deferred {
        Deferred { index: self.index, expr: self.expr.clone(), vars: self.vars.with(&crate::reads::Reads::new()) }
    }
}

/// Every check line of `file` that waits for the loads, read with the values there are now.
pub(crate) fn all_checks(ev: &Ev, file: &File) -> Vec<Deferred> {
    let asks = |it: &Item| match it {
        Item::Check { expr, .. } | Item::Require { expr, .. } if is_sim_check(expr) => Some(Deferred { index: 0, expr: expr.clone(), vars: ev.vars.with(&crate::reads::Reads::new()) }),
        _ => None,
    };
    file.items.iter().filter_map(asks).collect()
}

/// Works the checks out ahead of the build, all at once, for the solves they leave remembered
/// (see [`crate::ahead`]). A solve that runs out of time here on a busy machine is
/// not remembered: the build then does it itself.
pub(crate) fn rehearse(ev: &mut Ev, file: &File, checks: &[Deferred]) {
    if reduced_only() {
        return;
    }
    let (mut cases, _) = crate::loads::read(ev, file);
    let texts: Vec<String> = checks.iter().map(|d| crate::expr::check_text(&d.expr)).collect();
    settle(ev, file, &mut cases, (ev.run.solve != crate::asked::Which::All).then_some(&texts[..]));
    if cases.is_empty() {
        return;
    }
    crate::printing::set_loads(cases.clone());
    let probes = probes_of(ev, checks);
    let all: Vec<(&Deferred, Vec<LoadCase>)> = checks.iter().flat_map(|d| by_case(ev, &cases, &d.expr).into_iter().map(move |c| (d, c))).collect();
    crate::ahead::each(&all, |(d, some)| {
        let mut ev = ev.copy();
        ev.vars = d.vars.with(&ev.reads);
        let mut sim = Sim::new(file, &ev, &cases);
        sim.probes = probes.clone();
        check(&mut ev, &mut sim, some, &d.expr);
    });
}

/// The cases a check goes through, shared out: each on its own, as those of one part have their
/// equations in common, which take several loads at once in little more time than one. (Those with
/// something that only pushes have equations each of their own, which take a lot of memory: so many
/// at a time.)
const ONE_WAY: usize = 3;
fn by_case(ev: &Ev, cases: &[LoadCase], e: &Expr) -> Vec<Vec<LoadCase>> {
    let one = || vec![cases.to_vec()];
    let ExprKind::Binary { lhs, .. } = &e.kind else { return one() };
    let ExprKind::Call { callee, args } = &lhs.kind else { return one() };
    let ExprKind::Name(n) = &callee.kind else { return one() };
    if !["deflection", "stress", "safety_factor", "buckling", "fatigue", "creep"].contains(&n.as_str()) {
        return one();
    }
    let Some(i) = structural_part(ev, e) else { return one() };
    let Ok(its) = cases_of(ev, cases, i, args) else { return one() };
    let part = &ev.parts[i].name;
    let (one_way, plain): (Vec<&LoadCase>, Vec<&LoadCase>) = its.into_iter().partition(|c| c.supports.iter().any(|s| s.pushes && &s.part == part));
    let mut out: Vec<Vec<LoadCase>> = plain.into_iter().map(|c| vec![c.clone()]).collect();
    for k in 0..one_way.len().min(ONE_WAY) {
        out.push(one_way.iter().skip(k).step_by(ONE_WAY).map(|c| (*c).clone()).collect());
    }
    out
}

/// Points spread over the faces a load is on, just inside the part, each with the area it stands for.
fn on_face(l: &crate::loads::Load) -> Vec<(Vec3, f64)> {
    let Some(f) = &l.faces else { return Vec::new() };
    let step = f.triangles.len().div_ceil(24).max(1);
    f.triangles.iter().zip(&f.normals).zip(&f.areas).step_by(step).map(|((t, n), a)| ((t[0] + t[1] + t[2]) / 3.0 - *n * (0.05 * a.sqrt()), *a)).collect()
}

/// The force behind each `load 1.2 mm on …`: the case is solved with a guess, the forces scaled
/// by how far they should have moved it and did, and again until they do. (Once where one push is
/// all there is on the part, since how far it goes is then in proportion; twice for arms alike; a
/// few times where they pull on each other or something lifts off its `rests`.)
/// (Only for the checks about to be solved, `asked`: any other case says it is not worked out.)
fn settle(ev: &Ev, file: &File, cases: &mut [LoadCase], asked: Option<&[String]>) {
    for k in 0..cases.len() {
        let mut parts: Vec<String> = cases[k].loads.iter().filter(|l| l.moved.is_some()).map(|l| l.part.clone()).collect();
        parts.dedup();
        if !parts.is_empty() && asked.is_some_and(|a| !a.iter().any(|t| takes(t, &cases[k].name, &parts))) {
            cases[k].refused.get_or_insert_with(|| crate::asked::NOT_RUN.to_string());
            continue;
        }
        for part in parts {
            let Some(i) = ev.parts.iter().position(|p| p.name == part) else { continue };
            cases[k].loads.iter_mut().filter(|l| l.part == part && l.moved.is_some()).for_each(|l| l.magnitude = 10.0);
            let mut why = Some("the pushed loads did not settle".to_string());
            let alone = cases[k].loads.iter().filter(|l| l.part == part).count() == 1 && !cases[k].gravity.as_ref().is_some_and(|g| g.parts.iter().any(|p| p.0 == part));
            for _ in 0..6 {
                let case = cases[k].clone();
                let points: Vec<Vec3> = case.loads.iter().filter(|l| l.part == part && l.moved.is_some()).flat_map(|l| std::iter::once(l.point).chain(on_face(l).into_iter().map(|p| p.0))).collect();
                let mut sim = Sim::new(file, ev, &cases[k..k + 1]);
                let a = match sim.fea(ev, i, &case, &points, None, None) {
                    Ok(a) => a,
                    Err(e) => {
                        why = Some(e);
                        break;
                    }
                };
                let mut off = 0.0f64;
                for l in cases[k].loads.iter_mut().filter(|l| l.part == part) {
                    let Some(want) = l.moved else { continue };
                    // (The middle of two lips, or of what is left of a round, may lie off the part.)
                    let went = a.moved_at(l.point).map(|d| d.dot(l.direction)).unwrap_or_else(|| {
                        let (sum, area) = on_face(l).into_iter().filter_map(|(p, area)| Some((a.moved_at(p)?.dot(l.direction) * area, area))).fold((0.0, 0.0), |s, x| (s.0 + x.0, s.1 + x.1));
                        if area > 0.0 { sum / area } else { 0.0 }
                    });
                    if went <= 1e-9 {
                        why = Some(format!("`{}` does not move that way when it is pushed", l.what));
                        off = f64::INFINITY;
                        break;
                    }
                    off = off.max((went / want - 1.0).abs());
                    l.magnitude *= want / went;
                }
                if off < 0.03 || alone && off.is_finite() {
                    why = None;
                    break;
                }
                if !off.is_finite() {
                    break;
                }
            }
            if let Some(w) = why {
                let l = cases[k].loads.iter().find(|l| l.part == part && l.moved.is_some());
                cases[k].refused = Some(format!("{} `{}` {} mm could not be worked out: {w}", crate::loads::PUSHES, l.map_or("", |l| &l.what), l.and_then(|l| l.moved).map_or(String::new(), trim)));
            }
        }
    }
}

/// Whether the check may read what a load case pushes on `parts`.
fn takes(check: &str, case: &str, parts: &[String]) -> bool {
    let word = |c: char| !(c.is_alphanumeric() || c == '_');
    if let Some((_, of)) = check.split_once("case: ") {
        return of.split(word).next() == Some(case);
    }
    // (Those of one part on its own; any other may read what is on the parts round it.)
    let own = ["safety_factor(", "stress(", "deflection(", "flex_strain(", "flex_force(", "buckling(", "stiffness("].iter().any(|m| check.starts_with(m));
    !own || check.split(word).any(|w| parts.iter().any(|p| p == w || p.split('[').next() == Some(w)))
}

/// Every point the checks ask about, by part.
fn probes_of(ev: &mut Ev, checks: &[Deferred]) -> HashMap<usize, Vec<Vec3>> {
    let mut probes: HashMap<usize, Vec<Vec3>> = HashMap::new();
    let saved = ev.vars.clone();
    for d in checks {
        ev.vars = d.vars.clone();
        if let Some((i, ps)) = probe_of(ev, &d.expr) {
            let v = probes.entry(i).or_default();
            for p in ps {
                if !v.iter().any(|q| (*q - p).length() < 1e-9) {
                    v.push(p);
                }
            }
        }
    }
    ev.vars = saved;
    probes
}

/// Run the simulations once the parts are built and the loads read: the checks that wait for
/// them, the `structural:` facts, and the stress-concentration warnings.
pub(crate) fn run(ev: &mut Ev, file: &File, model: &mut Model) {
    let deferred = std::mem::take(&mut ev.sim_checks);
    if deferred.is_empty() && model.loads.is_empty() {
        return;
    }
    let saved = ev.vars.clone();
    let asked = crate::asked::Around::new(ev, file, model);
    let texts: Vec<String> = deferred.iter().map(|d| model.checks.get(d.index).map(|c| c.text.clone()).unwrap_or_default()).collect();
    let told: Vec<Option<crate::CheckReport>> = deferred.iter().zip(&texts).map(|(d, t)| { ev.vars = d.vars.clone(); asked.known(ev, t) }).collect();
    ev.vars = saved.clone();
    let to_solve: Option<Vec<String>> = (ev.run.solve != crate::asked::Which::All).then(|| {
        let sims = texts.iter().zip(&told).filter(|(_, r)| r.is_none()).map(|(t, _)| t.clone());
        sims.chain(model.checks.iter().map(|c| &c.text).filter(|t| !texts.contains(t) && ev.run.wants(t)).cloned()).collect()
    });
    settle(ev, file, &mut model.loads, to_solve.as_deref());
    let cases = model.loads.clone();
    let mut sim = Sim::new(file, ev, &cases);
    sim.probes = probes_of(ev, &deferred);
    let mut known: Vec<Deferred> = Vec::new();
    for (d, told) in deferred.into_iter().zip(told) {
        ev.vars = d.vars.clone();
        if let Some(r) = told {
            if !r.waits() {
                known.push(d.clone());
            }
            // (An `ignore:` that cannot be is said now, not after the wait for a solve.)
            let mut r = r;
            if r.waits() && let Some(why) = bad_ignore(ev, file, &d.expr) {
                r.detail = why;
            }
            if let Some(slot) = model.checks.get_mut(d.index) {
                *slot = crate::stated::told(ev, file, &cases, &d.expr, r);
            }
            continue;
        }
        let before = ev.diags.len();
        let r = ploceus_kernel::times::timed(|| format!("check: {}", model.checks.get(d.index).map_or("a simulation", |c| c.text.as_str())), || check(ev, &mut sim, &cases, &d.expr));
        asked.keep(ev, &r, &ev.diags[before..], Vec::new());
        if let Some(slot) = model.checks.get_mut(d.index) {
            *slot = crate::stated::told(ev, file, &cases, &d.expr, r);
        }
    }
    asked.done(ev);
    // The solves behind the answers that were known are looked up where they are kept, never made
    // again: the facts below are then those of the build that solved them.
    sim.recall = true;
    for d in known {
        ev.vars = d.vars;
        let (before, own) = (ev.diags.len(), sim.diags.len());
        check(ev, &mut sim, &cases, &d.expr);
        ev.diags.truncate(before);
        sim.diags.truncate(own);
    }
    sim.recall = false;
    ev.vars = saved;
    // Facts: every loaded, held part in every case, by the reduced model (and FEA when a check
    // ran it).
    let spans = crate::checks::part_spans(file);
    let mut warned: Vec<String> = Vec::new();
    for c in cases.iter().filter(|c| c.refused.as_deref() != Some(crate::asked::NOT_RUN)) {
        let mut parts: Vec<String> = c.loads.iter().map(|l| l.part.clone()).collect();
        if let Some(gv) = &c.gravity {
            parts.extend(gv.parts.iter().map(|p| p.0.clone()));
        }
        parts.dedup();
        let mut seen = Vec::new();
        for p in parts {
            if seen.contains(&p) {
                continue;
            }
            if !c.supports.iter().any(|s| s.part == p) {
                // Loaded, held only through other parts (pegs, a snap, contact): its stress is
                // not solved. Whether it stays on is, when the build let it go with these loads.
                let Some(l) = c.loads.iter().find(|l| l.part == p) else { continue };
                seen.push(p.clone());
                // (Solved with what holds it, when a check asks for that.)
                let asked = |t: &str| ["assembly_safety(", "assembly_stress(", "joint_gap("].iter().any(|m| t.strip_prefix(m).is_some_and(|r| r.split([')', '<', '>', '=']).next().is_some_and(|r| r.split(',').any(|a| a.trim() == p))));
                if c.supports.is_empty() || model.checks.iter().any(|k| asked(&k.text)) {
                    continue;
                }
                let n = c.loads.iter().filter(|l| l.part == p).fold(Vec3::ZERO, |a, l| a + l.resultant()).length();
                if ev.held_loads.iter().any(|(q, k)| *q == p && *k == c.name) {
                    model.notes.push(crate::Note::new("N0641", format!("structural: `{p}` case {}: no `fixed` on it, so its strength under the {} N on it is not solved; it hangs on other parts, and whether it stays on under these loads is checked (its part line, or W0541). For its strength, `check assembly_safety({p}) >= 2` solves it with what it hangs on, or add `fixed {p}.<feature>.<face>` where it bears", c.name, g(n))));
                } else {
                    // What holds it, where the build knows: screws or a joint (a part's own solve does
                    // not carry a load across either).
                    let mut by: Vec<String> = ev.screwed.iter().filter_map(|(a, b)| if *a == p && *b != p { Some(b) } else if *b == p && *a != p { Some(a) } else { None }).map(|q| format!("`{q}`")).collect();
                    by.dedup();
                    let jointed = model.joints.iter().any(|jt| jt.part == p);
                    let welded = model.welds.iter().find_map(|w| if w.names.0 == p { Some(&w.names.1) } else if w.names.1 == p { Some(&w.names.0) } else { None });
                    let (held, fix) = if let Some(q) = welded {
                        (format!(" and welded to `{q}`, with no `fixed` on it, so its strength under this load is not checked yet"), format!("`check assembly_safety({p}) >= 2` solves it as one piece with `{q}` (the weld itself is judged by `weld_safety({p}) >= 1.5`, a check of its own)"))
                    } else if !by.is_empty() {
                        (format!(" and screwed to {}, with no `fixed` on it, so its strength under this load is not checked yet", by.join(", ")), format!("`check assembly_safety({p}) >= 2` solves it together with {0}, its screws and the faces between them; or add `fixed {p}.<feature>.<face>` on the face screwed to {0} (quicker, as if the screws held that face rigidly)", by[0]))
                    } else if jointed {
                        (" and moves on a joint, with no `fixed` on it, so its strength under this load is not checked yet".to_string(), format!("`check assembly_safety({p}) >= 2` solves it together with what it lies on; or, held by a pin or a bearing, add `fixed {p}.<feature>.<face>` where that carries it"))
                    } else {
                        (", but nothing holds it in the model: no `fixed` on it, and the build does not let it go on what it rests or hangs on, so neither its strength nor whether it stays on is checked".to_string(), format!("add `fixed {p}.<feature>.<face>` where it bears on what holds it (its stress is then solved), or `check assembly_safety({p}) >= 2` to solve it with the parts it touches, and `check moves({p}, load: …)` for whether it stays on"))
                    };
                    let turns = c.loads.iter().filter(|l| l.part == p && l.kind == crate::loads::LoadKind::Torque).map(|l| l.magnitude).fold(0.0, f64::max);
                    let how_much = if n < 1e-6 && turns > 0.0 { ploceus_lang::units::show(turns, ploceus_lang::units::Dim::TORQUE) } else { format!("{} N", g(n)) };
                    ev.diags.push(Diag::warning("W0740", format!("`{p}` is loaded in case `{}` ({how_much}){held}", c.name), l.span).fix(fix));
                }
                continue;
            }
            seen.push(p.clone());
            let Some(&i) = ev.part_index.get(&p) else { continue };
            if ev.parts.get(i).is_none_or(|pm| pm.body.is_none()) {
                continue;
            }
            let red = sim.reduced(ev, i, c);
            // The FEA a check ran on it (the same every build: the plain one before those that asked for more).
            let key = format!("{i} {} ", c.name);
            let mut runs: Vec<(&String, &Answer)> = sim.fea.iter().filter(|(k, _)| k.starts_with(&key)).filter_map(|(k, a)| Some((k, a.as_ref().ok()?))).collect();
            runs.sort_by_key(|r| r.0);
            let ran: Option<Answer> = runs.first().map(|r| r.1.clone());
            let m = sim.mat(ev, i).map(|m| m.in_room(c.room.as_ref()));
            let lies = m.as_ref().map(|m| format!("; {} {}{}", m.name, m.lies, mat::inside_note(&ev.parts[i], m).map(|n| format!("; {n}")).unwrap_or_default())).unwrap_or_default();
            // A check no solve can save is answered already, as `ploceus test` would before it solves.
            if red.is_err()
                && ran.is_none()
                && let Some(b) = sim.root(ev, i, c)
            {
                let sf = b.yield_ / b.stress.max(1e-12);
                for k in model.checks.iter_mut().filter(|k| k.pass.is_none() && k.detail == crate::asked::NOT_RUN) {
                    let Some((of, least)) = k.text.strip_prefix("safety_factor(").and_then(|r| r.split_once(") >= ")) else { continue };
                    let mut args = of.split(',').map(str::trim);
                    let (own, case) = (args.next() == Some(p.as_str()), args.next());
                    let this = case.is_none_or(|a| a.strip_prefix("case:").is_some_and(|n| n.trim() == c.name)) && args.next().is_none();
                    if own && this && least.trim().parse::<f64>().is_ok_and(|l| sf < l) {
                        k.pass = Some(false);
                        k.detail = format!("{} at most, in case {}, so no solve is needed: {}. Make that section deeper in the direction it bends (stress goes as 1/depth²) or wider, or shorten the reach from it to the load", g(sf), c.name, b.text());
                    }
                }
            }
            let text = match (&red, &ran) {
                (_, Some(f)) => format!("structural: `{p}` case {}, {}: {}{lies}{}", c.name, f.tier, facts(f), match &red {
                    Ok(r) => format!("; the reduced model ({}) gave {} mm and {} MPa", r.tier.trim_start_matches("reduced: "), g(r.max_defl), g(r.stress)),
                    Err(why) => format!("; FEA because it is {why}"),
                }),
                (Ok(r), None) => format!("structural: `{p}` case {}, {}: {}{lies}; a hand formula: FEA runs when a check reads it", c.name, r.tier, facts(r)),
                // (A bound far below what the part takes says nothing of it.)
                (Err(why), None) => match sim.root(ev, i, c).filter(|b| b.stress * 20.0 > b.yield_) {
                    // (The figure before why there is no better one: a long note is cut at its end.)
                    Some(b) => format!("structural: `{p}` case {}: no fast answer but a bound: {}; it is {why}; FEA runs when a check reads it (`check stress({p}) <= {p}.material.yield / 2`){lies}", c.name, b.text()),
                    None => format!("structural: `{p}` case {}: {why}, so no fast answer; FEA runs when a check reads it (`check stress({p}) <= {p}.material.yield / 2`){lies}", c.name),
                },
            };
            // (What comes to it through another part is not in any of these figures.)
            let left: Vec<String> = c.through.iter().filter(|t| t.0 == p).map(|t| format!("{} N on `{}`", g(t.2), t.1)).collect();
            let text = if left.is_empty() { text } else { format!("{text}; WITHOUT what comes to it through another part ({}): `assembly_safety({p})` has that", left.join(", ")) };
            model.notes.push(crate::Note::new("N0600", text));
            model.strength.push(Strength {
                part: p.clone(),
                case: c.name.clone(),
                // (All three of the one place its safety is of.)
                answer: ran.as_ref().or(red.as_ref().ok()).map(|a| (a, a.weakest.unwrap_or((a.stress, a.stress_at, a.stress_dir)))).map(|(a, (stress, stress_at, dir))| StrengthAnswer {
                    deflection: a.max_defl,
                    stress,
                    stress_at,
                    yields: m.as_ref().map_or(0.0, |m| m.yield_along(dir)),
                    safety: a.safety,
                    fea: a.fea,
                    tier: a.tier.clone(),
                }),
                inside: m.as_ref().ok().and_then(|m| m.inside),
                solid: m.as_ref().ok().filter(|_| crate::infill::has_core(&ev.parts[i])).and_then(|m| mat::inside_note(&ev.parts[i], m)),
            });
            if let Some((b, how)) = red.as_ref().ok().and_then(|r| r.buckling.as_ref()).filter(|b| b.0 < 1.0) {
                let span = spans.iter().find(|(n, _)| *n == p).map(|x| x.1).unwrap_or_default();
                sim.diags.push(Diag::warning("W0643", format!("`{p}` buckles in case {}: it takes {} of the load ({how})", c.name, g(*b)), span).fix("make it thicker across its thinnest direction, shorter, or hold its far end too".to_string()));
            }
            // Inside corners that concentrate stress.
            if let Ok(r) = &red {
                let yld = m.as_ref().map(|m| m.yield_along(r.stress_dir)).unwrap_or(0.0);
                for k in &r.corners {
                    if k.kt < 1.3 || k.nominal <= 0.0 {
                        continue;
                    }
                    let (msg, fix) = beam::corner_text(k, &p, yld);
                    let key = format!("{p} {}", fmt_pt(k.at));
                    if warned.contains(&key) {
                        continue;
                    }
                    warned.push(key);
                    if k.sharp && k.kt * k.nominal >= yld / 3.0 {
                        let span = spans.iter().find(|(n, _)| *n == p).map(|x| x.1).unwrap_or_default();
                        let mut d = Diag::warning("W0644", format!("`{p}` case {}: {msg}", c.name), span);
                        if let Some(m) = &k.member {
                            d = d.path(format!("{p}.{m}"));
                        }
                        if let Some(f) = fix {
                            d = d.fix(f);
                        }
                        sim.diags.push(d);
                    } else {
                        model.notes.push(crate::Note::new("N0601", format!("stress concentration: `{p}` case {}: {msg}", c.name)));
                    }
                }
            }
        }
    }
    ev.diags.append(&mut sim.diags);
}

fn facts(a: &Answer) -> String {
    let dir = if a.defl_dir.length() > 0.5 { format!(" toward {}", crate::part::lean_name(a.defl_dir)) } else { String::new() };
    let mut s = format!(
        "deflection {} mm at {}{dir}; stress {} MPa at {}; safety factor {} {}",
        g(a.max_defl),
        fmt_pt(a.defl_at),
        g(a.stress),
        fmt_pt(a.stress_at),
        g(a.safety),
        a.safety_why
    );
    // (Hundreds of times the load says only that it does not buckle.)
    if let Some((b, why)) = a.buckling.as_ref().filter(|b| b.0 < 500.0) {
        s += &format!("; buckling factor {} ({why})", g(*b));
    }
    if let Some((t, at)) = a.layer_tension {
        s += &format!("; pulls its layers apart at {} MPa near {}", g(t), fmt_pt(at));
    }
    for n in &a.notes {
        s += &format!("; {n}");
    }
    s += &format!(". Assumes {}", a.assumptions.join("; "));
    s
}

// ---------------------------------------------------------------------------------------------
// Checks

fn named<'a>(args: &'a [Arg], n: &str) -> Option<&'a Expr> {
    args.iter().find(|a| a.name.as_ref().is_some_and(|k| k.name == n)).map(|a| &a.value)
}

/// What a measure found.
struct Measured {
    value: f64,
    dim: Dim,
    detail: String,
    fix: Option<String>,
    /// It does not hold, whatever the limit it is checked against.
    fails: bool,
}

/// The design with one part built without some of its features, and the loads on it read again.
pub(crate) struct Plain {
    pub ev: Ev,
    pub cases: Vec<LoadCase>,
    /// What to say after the answer.
    pub said: String,
}

/// Why the `ignore:` of a check cannot be, where it has one that cannot.
pub(crate) fn bad_ignore(ev: &Ev, file: &File, check: &Expr) -> Option<String> {
    let (n, args, _) = crate::physics::call_of(check)?;
    let asked = named(args, "ignore")?;
    let i = part_of(ev, args, n).ok()?;
    left_out(&ev.parts[i].name, file, asked).err()
}

/// The part as it is written, and what `ignore:` leaves out of it; or why that cannot be.
fn left_out<'a>(part: &str, file: &'a File, asked: &Expr) -> Result<(&'a ploceus_lang::ast::Part, Vec<String>), String> {
    let mut gone: Vec<String> = Vec::new();
    for x in if let ExprKind::List(xs) = &asked.kind { xs.iter().collect::<Vec<_>>() } else { vec![asked] } {
        let f = crate::expr::render(x);
        gone.push(f.strip_prefix(&format!("{part}.")).unwrap_or(&f).to_string());
    }
    let whole = file.items.iter().find_map(|it| if let Item::Part(p) = it { (p.name.name == part).then_some(p) } else { None }).ok_or_else(|| format!("`ignore:` needs `{part}` written out in this file"))?;
    // `ignore: [plume]`, `[plume[2]]`: every copy a loop made of it, or that one.
    gone = gone
        .into_iter()
        .flat_map(|f| {
            let f = f.replace(['[', ']'], "");
            let copies: Vec<String> = whole.features.iter().map(|x| x.name.name.clone()).filter(|x| x.strip_prefix(f.as_str()).is_some_and(|k| !k.is_empty() && k.bytes().all(|c| c.is_ascii_digit()))).collect();
            if whole.features.iter().any(|x| x.name.name == f) || copies.is_empty() { vec![f] } else { copies }
        })
        .collect();
    if let Some(f) = gone.iter().find(|f| !whole.features.iter().any(|x| x.name.name == **f)) {
        return Err(format!("`ignore: {f}`: `{part}` has no feature of that name; it has {}", list(&whole.features.iter().skip(1).map(|x| x.name.name.clone()).collect::<Vec<_>>())));
    }
    if gone.contains(&whole.features[0].name.name) {
        gone.retain(|f| *f != whole.features[0].name.name);
        return Err(format!("`{}` is what `{part}` starts from, so it cannot be left out{}", whole.features[0].name.name, if gone.is_empty() { String::new() } else { format!(": `ignore: [{}]`", gone.join(", ")) }));
    }
    Ok((whole, gone))
}

/// A part built without some of its features (`ignore: [heads, lead]`): small details that carry
/// nothing but need more elements than a run has.
pub(crate) fn without(ev: &Ev, file: &File, i: usize, asked: &Expr) -> Result<Plain, String> {
    let part = &ev.parts[i].name;
    let (whole, mut gone) = left_out(part, file, asked)?;
    let asked = gone.clone();
    let mut plain = whole.clone();
    plain.features.clear();
    for f in &whole.features {
        // (What is made on or round a feature left out goes with it.)
        if gone.contains(&f.name.name) || ploceus_lang::parser::feature_uses(f).iter().any(|u| gone.contains(u)) {
            if !gone.contains(&f.name.name) {
                gone.push(f.name.name.clone());
            }
        } else {
            plain.features.push(f.clone());
        }
    }
    let mut ev = ev.copy();
    let pm = ev.again(&plain, i);
    if pm.body.is_none() || ev.diags.iter().any(|d| d.severity == ploceus_lang::Severity::Error) {
        let own = ev.diags.iter().find(|d| d.severity == ploceus_lang::Severity::Error).map_or(String::new(), |d| format!(": {}", d.message));
        return Err(format!("`{part}` does not build without {}{own}", list(&gone)));
    }
    ev.parts[i] = pm;
    let (mut cases, _) = crate::loads::read(&ev, file);
    let had = crate::printing::loads();
    for c in had.iter().filter(|c| c.loads.iter().any(|l| l.part == *part)) {
        let same = cases.iter().find(|k| k.name == c.name).is_some_and(|k| k.loads.len() == c.loads.len() && k.supports.len() == c.supports.len());
        if !same {
            return Err(format!("a load or support of case {} is on a feature that `ignore:` leaves out ({}): keep that one", c.name, list(&gone)));
        }
    }
    settle(&ev, file, &mut cases, None);
    let also = if gone.len() > asked.len() { format!(", and what is made on them, {}", list(&gone[asked.len()..])) } else { String::new() };
    let said = format!("; solved without {}{also}, so a stress they raise is not in it", list(&asked));
    Ok(Plain { ev, cases, said })
}

/// A measure on a part without what `ignore:` names.
fn plainer(ev: &Ev, sim: &mut Sim, n: &str, args: &[Arg], limit: Option<f64>, less: bool) -> Result<Measured, String> {
    let i = part_of(ev, args, n)?;
    let Plain { ev, cases, said } = without(ev, sim.file, i, named(args, "ignore").expect("the caller looked"))?;
    let mut own = Sim::new(sim.file, &ev, &cases);
    let args: Vec<Arg> = args.iter().filter(|a| a.name.as_ref().is_none_or(|n| n.name != "ignore")).cloned().collect();
    let r = structural(&ev, &mut own, &cases, n, &args, limit, less);
    r.map(|mut m| {
        m.detail += &said;
        m
    })
}

/// The same measure without the small details that made it too fine to solve (`why` names them:
/// screw holes, bosses, rounds), when each is under 2% of the part: what the designer would
/// write in `ignore:`, done here, and said. `why` again when that does not do it.
fn lighter(ev: &Ev, sim: &mut Sim, n: &str, args: &[Arg], limit: Option<f64>, less: bool, why: String) -> Result<Measured, String> {
    let Ok(i) = part_of(ev, args, n) else { return Err(why) };
    let feats = &ev.parts[i].features;
    let whole = feats.last().and_then(|f| f.volume).unwrap_or(0.0);
    let small = |f: &str| feats.iter().position(|x| x.name == f).is_some_and(|k| k > 0 && feats[k].volume.zip(feats[k - 1].volume).is_some_and(|(a, b)| (a - b).abs() <= 0.02 * whole));
    let named_in = |s: &str| -> Vec<String> {
        s.split_once("`ignore: [").and_then(|x| x.1.split_once(']')).map(|x| x.0.split(", ").map(str::to_string).collect()).unwrap_or_default()
    };
    let part = &ev.parts[i].name;
    let mut gone: Vec<String> = match named(args, "ignore").map(|e| &e.kind) {
        Some(ExprKind::List(xs)) => xs.iter().map(crate::expr::render).collect(),
        Some(_) => return Err(why),
        None => Vec::new(),
    };
    gone.iter_mut().for_each(|g| *g = g.strip_prefix(&format!("{part}.")).unwrap_or(g).to_string());
    let asked = gone.len();
    let mut said = why.clone();
    for _ in 0..4 {
        let more: Vec<String> = named_in(&said).into_iter().filter(|f| !gone.contains(f) && small(f)).collect();
        if more.is_empty() {
            break;
        }
        gone.extend(more);
        let at = args.first().map_or(Span::default(), |a| a.value.span);
        let word = |f: &String| Expr { kind: ExprKind::Name(f.clone()), span: at };
        let mut with: Vec<Arg> = args.iter().filter(|a| a.name.as_ref().is_none_or(|k| k.name != "ignore")).cloned().collect();
        with.push(Arg { name: Some(ploceus_lang::ast::Ident { name: "ignore".into(), span: at }), value: Expr { kind: ExprKind::List(gone.iter().map(word).collect()), span: at } });
        match plainer(ev, sim, n, &with, limit, less) {
            Ok(mut m) => {
                m.detail += &format!(" ({} left out by the build: too fine to solve with them, and each under 2% of `{part}`)", list(&gone[asked..]));
                return Ok(m);
            }
            Err(e) => said = e,
        }
    }
    // (Where thin walls are what costs, no detail left out gets it there.)
    if said.contains("walls are thin for its size")
        && let (Some(i), Some(tip)) = (said.find("if what they do is not"), said.find("or give them a larger radius"))
    {
        said.replace_range(i..tip + "or give them a larger radius".len(), "leaving small details out does not get it there: thicker walls would");
        return Err(said);
    }
    // The last word names every detail in the way, not one more each time.
    Err(match named_in(&said) {
        v if !v.is_empty() && gone.len() > asked => said.replacen(&format!("`ignore: [{}]`", v.join(", ")), &format!("`ignore: [{}]`", gone.iter().chain(&v).cloned().collect::<Vec<_>>().join(", ")), 1),
        _ => why,
    })
}

fn list(names: &[String]) -> String {
    names.iter().map(|n| format!("`{n}`")).collect::<Vec<_>>().join(", ")
}

fn check(ev: &mut Ev, sim: &mut Sim, cases: &[LoadCase], e: &Expr) -> CheckReport {
    crate::estimates::told(found(ev, sim, cases, e))
}

fn found(ev: &mut Ev, sim: &mut Sim, cases: &[LoadCase], e: &Expr) -> CheckReport {
    let text = crate::expr::check_text(e);
    let skip = |detail: String| CheckReport { text: text.clone(), pass: None, detail, look: None };
    let ExprKind::Binary { op, lhs, rhs } = &e.kind else { return skip("compare it with a limit: `check stress(arm) <= 20 MPa`".into()) };
    let ExprKind::Call { callee, args } = &lhs.kind else { return skip("not a measure".into()) };
    let ExprKind::Name(n) = &callee.kind else { return skip("not a measure".into()) };
    let limit_v = match ev.eval(rhs, None, false) {
        Ok(v) => v,
        Err(crate::Fail::D(d)) => return skip(d.message),
        Err(crate::Fail::Cascade(f)) => return skip(format!("depends on `{f}`, which failed")),
    };
    let limit = match &limit_v {
        Value::Num(x, _) => Some(*x),
        _ => None,
    };
    let less = matches!(op, BinOp::Lt | BinOp::Le);
    let got = match n.as_str() {
        "snap_strain" | "hinge_strain" | "pullout" | "strip_torque" | "bearing" => match crate::checks::stray_arg(n, args) {
            Some(why) => Err(why),
            None => details::measure(ev, sim, n, args),
        },
        _ if named(args, "ignore").is_some() => plainer(ev, sim, n, args, limit, less).or_else(|why| lighter(ev, sim, n, args, limit, less, why)),
        _ => structural(ev, sim, cases, n, args, limit, less).or_else(|why| lighter(ev, sim, n, args, limit, less, why)),
    };
    let m = match got {
        Ok(m) => m,
        Err(why) => return skip(why),
    };
    // (Told apart from the limit where three figures are not: `2 mm` does not say it is past 2 mm.)
    let mut value = show_value(m.value, m.dim);
    if let Some(l) = limit.filter(|l| *l != m.value && show_value(*l, m.dim) == value) {
        let (figures, unit) = value.split_once(' ').map_or((value.as_str(), String::new()), |(v, u)| (v, format!(" {u}")));
        // One decimal more than the first that shows a difference.
        let more = (0..6).find(|&n| (m.value - l).abs() * 10f64.powi(n) >= 1.0).map_or(6, |n| n as usize + 1);
        // (Where it is shown in the unit it is kept in.)
        if figures.parse::<f64>().is_ok_and(|v| (v - m.value).abs() <= 0.01 * m.value.abs()) {
            value = format!("{:.more$}{unit}", m.value);
        }
    }
    let shown = format!("{} is {}{}", crate::expr::check_text(lhs), value, m.detail);
    match crate::expr::binary(*op, Value::Num(m.value, Some(m.dim)), limit_v.clone(), e.span) {
        Ok(Value::Bool(b)) => {
            let b = b && !m.fails;
            let detail = match (&m.fix, b) {
                (Some(f), false) => format!("{shown}; fix: {f}"),
                _ => shown,
            };
            CheckReport { text, pass: Some(b), detail, look: None }
        }
        Ok(_) => skip("a check compares with <, <=, >, >= or ==".into()),
        Err(_) => skip(format!("{shown}; {}", crate::expr::other_limit(m.dim, &limit_v))),
    }
}

fn show_value(v: f64, d: Dim) -> String {
    if !v.is_finite() {
        return "unbounded".into();
    }
    if d.is_none() {
        return g(v);
    }
    // Three significant figures, in the dimension's unit.
    let r = g(v);
    let r: f64 = r.parse().unwrap_or(v);
    show(r, d)
}

/// The part a structural check reads.
fn part_of(ev: &Ev, args: &[Arg], n: &str) -> Result<usize, String> {
    let first = args.iter().find(|a| a.name.is_none()).ok_or_else(|| format!("`{n}` needs a part: `{n}(bracket)`"))?;
    match &first.value.kind {
        ExprKind::Name(p) => {
            let i = *ev.part_index.get(p).ok_or_else(|| format!("no part `{p}` (write the check below the parts)"))?;
            if ev.parts.get(i).is_none_or(|pm| pm.body.is_none()) {
                return Err(format!("`{p}` did not build"));
            }
            Ok(i)
        }
        _ => Err(format!("`{n}` reads a whole part: `{n}(bracket)`")),
    }
}

/// The points an expression names: a point, or the middle of faces, of each copy's by itself. (Of two wings on a beam the
/// middle between them was read, 1 mm where the outer one goes 2.5.)
pub(crate) fn points_of(ev: &Ev, e: &Expr) -> Result<Vec<Vec3>, String> {
    match ev.eval(e, None, false) {
        Ok(Value::Point(p)) => Ok(vec![p]),
        Ok(Value::Record(fs)) => {
            let gt = |k: &str| fs.iter().find(|(n, _)| n == k).and_then(|(_, v)| if let Value::Num(x, _) = v { Some(*x) } else { None });
            match (gt("x"), gt("y"), gt("z")) {
                (Some(x), Some(y), Some(z)) => Ok(vec![v3(x, y, z)]),
                _ => Err("a point needs x, y and z: `at: {x: 0, y: 60, z: 61}`, or name a face: `at: bracket.lip.top`".into()),
            }
        }
        // (As loads find them, what is level with a neighbour too: of two pads on a beam only the one near its held end was
        // read, 0.13 mm for a millimetre and more at the other.)
        Ok(Value::Faces(PartRef::Other(_), ..) | Value::Feature(PartRef::Other(_), _)) => match crate::loads::middles(ev, e) {
            Ok(p) => Ok(p),
            Err(Some(d)) => Err(d.message),
            Err(None) => Err(format!("`{}` depends on something that failed", crate::expr::render(e))),
        },
        Ok(v) => Err(format!("`at` takes a point or a face, got {}", v.describe())),
        Err(crate::Fail::D(d)) => Err(d.message),
        Err(crate::Fail::Cascade(f)) => Err(format!("depends on `{f}`, which failed")),
    }
}

/// The cases that load and hold part `i` (or the one named by `case:`).
fn cases_of<'a>(ev: &Ev, cases: &'a [LoadCase], i: usize, args: &[Arg]) -> Result<Vec<&'a LoadCase>, String> {
    let p = &ev.parts[i].name;
    let loads_it = |c: &LoadCase| c.loads.iter().any(|l| &l.part == p) || c.gravity.as_ref().is_some_and(|gv| gv.parts.iter().any(|x| &x.0 == p));
    let held = |c: &LoadCase| c.supports.iter().any(|s| &s.part == p);
    if let Some(e) = named(args, "case") {
        let want = match &e.kind {
            ExprKind::Name(n) => n.clone(),
            ExprKind::Str(s) => s.clone(),
            _ => return Err("`case` names a load case: `case: lean`".into()),
        };
        let c = cases.iter().find(|c| c.name == want).ok_or_else(|| crate::loads::no_case(&want, cases))?;
        if !loads_it(c) || !held(c) {
            return Err(format!("load case `{want}` does not both load and hold `{p}`"));
        }
        if let Some(why) = crate::loads::reached(&[p], cases, Some(&want)) {
            return Err(why);
        }
        return Ok(vec![c]);
    }
    let v: Vec<&LoadCase> = cases.iter().filter(|c| loads_it(c) && held(c)).collect();
    if v.is_empty() {
        if let Some(t) = crate::loads::unread(p, cases) {
            return Err(t);
        }
        let half = cases.iter().any(|c| loads_it(c));
        return Err(if half {
            let there = if ev.sources.files.is_empty() { "" } else { " (the `fixed`, `rests` and `load` lines of a file that is included or used stay in it: write those wanted again here)" };
            format!("nothing holds `{p}` where it is loaded: add the faces it is held by, `fixed {p}.<feature>.<face>`{there}; or, where only its screws, a weld or glue hold it, ask it with what they hold it to, `assembly_safety({p})`")
        } else {
            // (A tube that stands fixed, with the load on a fin welded to it.)
            let through = if cases.iter().any(|c| held(c) && !c.loads.is_empty()) { format!("; or, where a part that is joined to it hands its load on, ask them together, `assembly_safety({p})`") } else { String::new() };
            format!("nothing loads `{p}`: add what pushes on it and what holds it, `load 20 N at {p}.<feature>.top toward -z` and `fixed {p}.<feature>.<face>`{through}")
        });
    }
    if let Some(why) = crate::loads::amiss(p, cases).or_else(|| crate::loads::elsewhere(p, cases)).or_else(|| crate::loads::reached(&[p], cases, None)) {
        return Err(why);
    }
    Ok(v)
}

/// How long a part is, the longest way of its box, mm.
fn long_of(ev: &Ev, i: usize) -> f64 {
    ev.parts[i].body.as_ref().and_then(|b| b.bounds()).map_or(f64::INFINITY, |(lo, hi)| (hi - lo).x.max((hi - lo).y).max((hi - lo).z))
}

/// [`BRACE`], and for a sparse print to fill it, which is what it is short of first.
fn brace(m: &mat::SimMat) -> String {
    format!("{}{BRACE}", if m.core.is_some() { "print it more solid (`infill: 100` on its line, or in the `printer` block for all), " } else { "" })
}

/// What to do about a part that buckles.
const BRACE: &str = "make it thicker across its thinnest direction (what buckles it goes with the cube of that), shorter, or hold it from the side along the way: a flange, a rib or a brace (`check buckling(…)` says how many times over it is enough)";

/// The answer to a check, and what the hand formulas say to it. It is always FEA's, whatever the limit
/// is: hand formulas leave out what gathers at corners and holes.
fn decide(ev: &Ev, sim: &mut Sim, i: usize, case: &LoadCase, metric: &dyn Fn(&Answer) -> Option<f64>, probes: &[Vec3], enough: Option<f64>, cycles: Option<f64>) -> Result<(Answer, String), String> {
    let red = sim.reduced(ev, i, case);
    if reduced_only() && let Ok(r) = &red && metric(r).is_some() {
        let f = sim.fea(ev, i, case, probes, enough, cycles).ok().filter(|a| metric(a).is_some());
        return Ok((f.unwrap_or_else(|| r.clone()), "screened".into()));
    }
    let quick = red.as_ref().map(|r| format!("the reduced model ({}) gives {}", r.tier.trim_start_matches("reduced: "), metric(r).map(g).unwrap_or_else(|| "no figure".into())));
    match sim.fea(ev, i, case, probes, enough, cycles) {
        Ok(a) if metric(&a).is_some() => Ok((a, quick.unwrap_or_else(|why| format!("no hand formula: {why}")))),
        Ok(a) => Err(format!("{}{}", a.notes.iter().find(|n| n.contains("uckling")).cloned().unwrap_or_else(|| "FEA gave no figure for this".into()), quick.map(|q| format!("; {q}, which proves nothing")).unwrap_or_default())),
        Err(e) => Err(match quick {
            Ok(q) => format!("{e}; {q}, but a hand formula leaves out what gathers at corners and holes, so that proves nothing"),
            Err(why) => format!("{e} (nor is there a hand formula: it is {why})"),
        }),
    }
}

/// Whether a figure keeps its limit, or misses it, by more than it may be off by, or why not. `off`: by how
/// much of itself; [`UNSETTLED`] where a finer mesh still moved it.
pub(crate) fn proven(v: f64, limit: f64, less: bool, off: Option<f64>) -> Result<(), String> {
    if !v.is_finite() || !(limit > 0.0) || v <= 0.0 {
        return Ok(());
    }
    let keeps = if less { v <= limit } else { v >= limit };
    let room = if v > limit { v / limit - 1.0 } else { limit / v - 1.0 };
    let unsure = "that is the mesh, not settled at a sharp inside corner or a held edge, more than the part: round that corner, or leave details that carry nothing out (`ignore: [soft, low]` in the check)";
    match off {
        None => Err("its mesh could not be made any finer to see whether the figure holds".into()),
        // (Two meshes that agree by luck to the last digit prove no more than what a mesh is good for.)
        Some(o) if room >= if o > 0.0 { o.max(0.03) } else { o } => Ok(()),
        // (However much of itself it still moves by, beside a sharp corner that comes to some times as much. Two loads that cancel moved a bar by a
        // millionth of a mm, which each mesh changed by half, and 1.9 mm was not proven.)
        Some(_) if keeps && room >= FAR_CLEAR => Ok(()),
        // (Three times off is what is said of one that did not settle.)
        Some(o) if !(o <= 3.0) => Err(format!("a finer mesh still changes the figure, so it is not known yet; so far it {} the limit", if keeps { "keeps" } else { "misses" })),
        Some(o) => {
            let so = match keeps {
                _ if o > 0.5 => unsure,
                true => "give it a little more room",
                false => "make it a little stronger, or give it more room",
            };
            // (Of one that has not settled that is ten times what it still moved by: 17% read as a mesh that had moved it by 169%.)
            let shows = if o >= 0.5 { "the last finer mesh still moved it, so that it may be off by as much as" } else { "the last finer mesh shows it may be off by" };
            Err(format!("it {} by {}%, and {shows} {}%: {so}", if keeps { "keeps the limit" } else { "misses the limit" }, g(100.0 * room), g(100.0 * o.max(0.03))))
        }
    }
}

/// What is said of a figure that proves its limit kept or missed though a finer mesh still moved it.
pub(crate) fn rough(v: f64, off: Option<f64>) -> &'static str {
    if v.is_finite() && v != 0.0 && off.is_none_or(|o| o >= 0.5) { "a rough figure: the last finer mesh still moved it" } else { "" }
}

/// So many times inside its limit a figure keeps it, settled or not.
const FAR_CLEAR: f64 = 100.0;

/// How far off a figure may be that a finer mesh still moved: there is no telling.
pub(crate) const UNSETTLED: f64 = f64::INFINITY;

/// How far off a figure may be that the last finer mesh still changed by `c`: ten times that and half of
/// itself, so that only what is far from its limit is known. (Beside a sharp corner each finer mesh adds a
/// seventh, without end; and ten more would come to four times.) Past a quarter it may be anything.
pub(crate) fn unsure(c: f64) -> f64 {
    if c <= 0.25 { (10.0 * c).max(0.5) } else { UNSETTLED }
}

/// `deflection`, `stress`, `safety_factor`, `buckling`, `fatigue`, `creep`.
fn structural(ev: &Ev, sim: &mut Sim, cases: &[LoadCase], n: &str, args: &[Arg], limit: Option<f64>, less: bool) -> Result<Measured, String> {
    let allowed: &[&str] = match n {
        // (`fine` asks for what is always done now.)
        "deflection" => &["ignore", "at", "case", "fine"],
        "creep" => &["ignore", "at", "case", "fine", "for", "temp"],
        "fatigue" => &["ignore", "case", "fine", "cycles", "reversed"],
        _ => &["ignore", "case", "fine"],
    };
    if let Some(a) = args.iter().find(|a| a.name.as_ref().is_some_and(|k| !allowed.contains(&k.name.as_str()))) {
        let k = &a.name.as_ref().unwrap().name;
        return Err(format!("`{n}` has no `{k}`; it takes {}", allowed.iter().map(|x| format!("`{x}:`")).collect::<Vec<_>>().join(", ")));
    }
    let i = part_of(ev, args, n)?;
    let pname = ev.parts[i].name.clone();
    let cs = cases_of(ev, cases, i, args)?;
    let probes: Vec<Vec3> = match named(args, "at") {
        Some(e) => points_of(ev, e)?,
        None => Vec::new(),
    };
    // (Of several the one that is worst for the check.)
    let worst_at = |a: &Answer| {
        let of = |p: &Vec3| { let (v, peak) = a.deflection_at(*p); (peak, if less { -v } else { v }) };
        probes.iter().copied().min_by(|p, q| { let (p, q) = (of(p), of(q)); p.0.cmp(&q.0).then(p.1.total_cmp(&q.1)) })
    };
    // The point must be on the part: elsewhere its deflection is not this part's.
    for (p, (lo, hi)) in probes.iter().filter_map(|p| Some((*p, ev.parts[i].body.as_ref().and_then(|b| b.bounds())?))) {
        let out = (0..3).map(|k| (lo[k] - p[k]).max(p[k] - hi[k]).max(0.0)).fold(0.0f64, f64::max);
        if out > 0.5 {
            return Err(format!("{} is {} mm outside `{pname}`: `at` names a point or face on the part (`at: {pname}.<feature>.<face>`)", fmt_pt(p), g(out)));
        }
    }
    let cold = sim.mat(ev, i)?;
    // The value each case gives, by the tier the rule picks.
    let mut worst: Option<(f64, String, Answer, String, Option<String>)> = None;
    // The first case nothing could answer, and why: the others are still worked out.
    let mut open: Option<(String, String)> = None;
    let mut warmest = String::new();
    for c in cs {
        let m = cold.clone().in_room(c.room.as_ref());
        let (cyc, hours) = sim.case_extra.get(&c.name).cloned().unwrap_or((None, None));
        let metric: Box<dyn Fn(&Answer) -> Option<f64>> = match n {
            "deflection" => Box::new(|a: &Answer| Some(match worst_at(a) {
                Some(p) => a.deflection_at(p).0,
                None => a.max_defl,
            })),
            "stress" => Box::new(|a: &Answer| Some(a.stress)),
            "safety_factor" => Box::new(|a: &Answer| Some(a.safety)),
            "buckling" => Box::new(|a: &Answer| a.buckling.as_ref().map(|b| b.0)),
            _ => Box::new(|a: &Answer| Some(a.stress)),
        };
        let cycles = match named(args, "cycles").filter(|_| n == "fatigue") {
            Some(e) => match ev.eval(e, None, false) {
                Ok(Value::Num(x, d)) if d.is_none_or(|d| d.is_none()) && x >= 1.0 => Some(x),
                _ => return Err("`cycles` is a number of times, at least 1: `fatigue(arm, cycles: 10000)`".into()),
            },
            None if n == "fatigue" => Some(cyc.ok_or_else(|| format!("how many times does it flex? `fatigue({pname}, cycles: 10000)`, or `cycles: 10000` on the load line"))?),
            None => None,
        };
        // (How many times over it buckles goes with every run, and is shown to twice what is asked of it.)
        let enough = match limit {
            _ if cycles.is_some() => None,
            Some(l) if n == "buckling" && 2.0 * l > fea::ENOUGH => Some(2.0 * l),
            _ => Some(fea::ENOUGH),
        };
        let (a, why) = match decide(ev, sim, i, c, metric.as_ref(), &probes, enough, cycles) {
            Ok(x) => x,
            // No tier answered: the section all the load passes through still bounds the
            // peak stress from below, which can fail the check for certain.
            Err(why) => {
                let Some(b) = matches!(n, "stress" | "safety_factor").then(|| sim.root(ev, i, c)).flatten() else {
                    open.get_or_insert((c.name.clone(), why));
                    continue;
                };
                let sf = b.yield_ / b.stress.max(1e-12);
                let wall = wall_bending(ev, i, c).filter(|w| w.0 > 0.1 * b.stress);
                let says = |w: &Option<(f64, f64, Vec3)>| w.map_or(String::new(), |(s, t, at)| format!("; the {} mm wall pushed at {} bends there to about {} MPa, as a plate", g(t), fmt_pt(at), g(s)));
                let fix = format!("make the section through {} deeper in the direction it bends (stress goes as 1/depth²) or wider, or shorten the reach from it to the load", fmt_pt(b.centre));
                let not_proven = match (n, limit) {
                    ("stress", Some(l)) if less && b.stress > l => {
                        return Ok(Measured { value: b.stress, dim: Dim::PRESSURE, detail: format!(" at least, in case {} ({}) [bound at one section; {why}]", c.name, b.text()), fix: Some(fix), fails: false });
                    }
                    ("safety_factor", Some(l)) if !less && sf < l => {
                        return Ok(Measured { value: sf, dim: Dim::NONE, detail: format!(" at most, in case {} ({}) [bound at one section; {why}]", c.name, b.text()), fix: Some(fix), fails: false });
                    }
                    // Within the limit is no proof: a corner, a thin wall or a branch past that
                    // section can still be the weak place.
                    ("safety_factor", _) => {
                        let most = wall.as_ref().map_or(sf, |w| (b.yield_ / w.0).min(sf));
                        if most > 1000.0 {
                            format!("{why}; so its strength is not proven")
                        } else {
                            format!("{why}; hand formulas only say it is at most {} ({}{}), so its strength is not proven", g(most), b.text(), says(&wall))
                        }
                    }
                    _ => format!("{why}; hand formulas only say it is at least {} MPa ({}{}), so it is not proven", g(wall.as_ref().map_or(b.stress, |w| w.0.max(b.stress))), b.text(), says(&wall)),
                };
                open.get_or_insert((c.name.clone(), not_proven));
                continue;
            }
        };
        // Past the load that buckles it, neither how far it goes nor how stressed it is says anything, and
        // near it both are more than the loads alone would give.
        let nears = if !a.fea || n == "buckling" {
            None
        } else if cycles.is_none() {
            Some(a.clone())
        } else {
            sim.fea(ev, i, c, &probes, Some(fea::ENOUGH), None).ok()
        };
        let mut factor = f64::INFINITY;
        let long = long_of(ev, i);
        if let Some(near) = &nears {
            let Some((b, _)) = near.buckling else {
                let own = near.notes.iter().find(|n| n.contains("uckling")).cloned().unwrap_or_else(|| "there is no figure for that".into());
                open.get_or_insert((c.name.clone(), format!("not proven: whether it buckles first is not known ({own}). Leaving that out, it is {}", metric(&a).map(g).unwrap_or_default())));
                continue;
            };
            factor = b;
        }
        let leans = nears.as_ref().map(|a| a.leans).unwrap_or_default();
        // (An infinite factor: 1, as nothing is added.)
        let bent = |b: f64| leans.bent(b, 1.0);
        let stressed = |b: f64| if b.is_finite() { leans.stressed(b, 1.0) } else { 1.0 };
        let (bends, strains) = (bent(factor), stressed(factor));
        let near = |k: f64| if k > 1.02 { format!("; {}× what the loads alone give, as {} times them would buckle it", g(k), g(factor)) } else { String::new() };
        let at = worst_at(&a);
        let (v, extra, fix): (f64, String, Option<String>) = match n {
            // (What only bends, however far, does not buckle: it is past what a linear solve can say.)
            "deflection" | "stress" | "fatigue" | "creep" if factor <= 1.0 && factor * a.max_defl > 0.1 * long => {
                (if n == "fatigue" { 0.0 } else { f64::INFINITY }, format!(": these loads bend it by {} times its own length and more", g(factor * a.max_defl / long)), Some("make it thicker, shorter or of a stiffer material, or hold it nearer the load; for one that is meant to bend so far, `check flex_strain(…)`".into()))
            }
            "deflection" | "stress" | "fatigue" | "creep" if factor <= 1.0 => {
                (if n == "fatigue" { 0.0 } else { f64::INFINITY }, format!(": it buckles at {} times these loads, before they are all on it", g(factor)), Some(brace(&m)))
            }
            "deflection" => {
                let (v, peak) = match at {
                    Some(p) => a.deflection_at(p),
                    None => (a.max_defl, false),
                };
                let v = v * bends;
                // The most it moves anywhere says nothing of how much it moves at least there.
                if let (Some(p), true, false) = (at, peak, less) {
                    return Err(if a.probe_outside(p) {
                        format!("{} is not in the part's material, so it has no deflection of its own; name a point on it, `at: {{x: …, y: …, z: …}}`, or a face, `at: {}.<feature>.top`", fmt_pt(p), ev.parts[i].name)
                    } else {
                        format!("this tier gives only the most it moves, {} mm at {}, not what it moves at {}", g(a.max_defl), fmt_pt(a.defl_at), fmt_pt(p))
                    });
                }
                let whr = match (at, peak) {
                    (Some(p), false) => format!(" at {}", fmt_pt(p)),
                    (Some(p), true) if a.probe_outside(p) => format!(
                        " (its peak, at {}: {} is not in the part's material, a face's middle over a gap or slot, so it has no deflection of its own; name a point on it, `at: {{x: …, y: …, z: …}}`)",
                        fmt_pt(a.defl_at),
                        fmt_pt(p)
                    ),
                    (Some(_), true) => format!(" (its peak, at {}: this tier gives only the peak)", fmt_pt(a.defl_at)),
                    (None, _) => format!(" at {}", fmt_pt(a.defl_at)),
                } + &near(bends);
                let fix = limit.filter(|l| *l > 0.0 && v > *l).map(|l| stiffen_fix(ev, i, &a, &m, v / l, 3.0, "deflection"));
                (v, whr, fix)
            }
            "stress" => {
                let v = a.stress * strains;
                let soft = in_infill(&ev.parts[i], &m, a.stress_at);
                let fix = limit.filter(|l| *l > 0.0 && v > *l).map(|l| format!("{}{}", if soft { fill(&m) } else { String::new() }, stiffen_fix(ev, i, &a, &m, v / l, 2.0, "stress")));
                (v, format!(" at {}{}{}{}", fmt_pt(a.stress_at), whereabouts(&ev.parts[i], c, a.stress_at), if soft { IN_INFILL } else { "" }, near(strains)), fix)
            }
            "safety_factor" => {
                let soft = in_infill(&ev.parts[i], &m, a.stress_at);
                let fix = limit.filter(|l| a.safety < *l).map(|l| if a.safety > 0.9 * factor { brace(&m) } else { format!("{}{}", if soft { fill(&m) } else { String::new() }, stiffen_fix(ev, i, &a, &m, l / a.safety.max(1e-9), 2.0, "stress")) });
                // No two panes are as strong: a factor of 1 breaks half of them.
                let sure = m.m.creep.and_then(|c| c.cracks).map(|(_, s)| format!("; that is the mean, and a few in a thousand break at {} MPa: ask for {} or more, and `creep({pname}, for: 10 years)` for a load that stays on", g(m.m.tensile_xy * s), g((10.0 / s).ceil() / 10.0)));
                (a.safety, format!(" ({}; peak {} MPa at {}{}{}{})", a.safety_why, g(a.stress), fmt_pt(a.stress_at), whereabouts(&ev.parts[i], c, a.stress_at), if soft { IN_INFILL } else { "" }, sure.unwrap_or_default()), fix)
            }
            "buckling" => match &a.buckling {
                Some((b, how)) => {
                    let fix = limit.filter(|l| *b < *l).map(|l| format!("make the column stiffer across its thinnest direction: buckling load goes as the least second moment (thickness³ × width) over length², so about {}× the least I, or a shorter or braced span", g(l / b)));
                    (*b, format!(" ({how})"), fix)
                }
                None => {
                    let own = a.notes.iter().find(|n| n.contains("uckling")).cloned();
                    return Err(format!("no buckling figure for `{pname}` in case {}: {}", c.name, own.unwrap_or(why)));
                }
            },
            "fatigue" => {
                let cycles = cycles.expect("asked above");
                if m.m.fatigue.is_none() {
                    return Err(format!("Ploceus has no fatigue data for {}{}", m.m.name, if m.m.sources == "given in the design" { ": add `fatigue: 97 MPa` to it" } else { "" }));
                }
                let reversed = named(args, "reversed").is_some_and(|e| matches!(ev.eval(e, None, false), Ok(Value::Bool(true))));
                // A crack that grows a little each time starts in a depth of its own: far less than what breaks a plastic at once,
                // and more than the outermost spot that a metal first bends at. (The higher of the two was taken once: bars with
                // sharp notches had half of what they were measured to bear.)
                let (smax, from, way) = a.lasts.unwrap_or((a.stress, a.stress_at, a.stress_dir));
                let corner = if (smax / a.stress - 1.0).abs() > 0.02 { format!("; {} MPa near {}, over the {} mm a crack starts in", g(smax), fmt_pt(from), g(m.m.lasts(m.printed, cycles))) } else { String::new() };
                let smax = smax * strains;
                let smin = if reversed { -smax } else { 0.0 };
                let frame = m.frame();
                let r = ploceus_sim::fatigue::fatigue_life(&frame, way, smin, smax, ploceus_sim::fatigue::MeanStress::Goodman);
                let ratio = frame.strength_along(way) / m.m.tensile_xy;
                let allowed = ploceus_sim::fatigue::allowed_amplitude(&m.m, cycles, 0.0) * ratio;
                // (By how much more or less load: at a sharp notch the peak is over what a plain bar takes even once, and
                // it still lasts. That gave 0, and notched bars that lasted a million loads were "broken the first time".)
                let f = if m.m.fatigue.is_some_and(|f| f.peak) { allowed / smax } else { ploceus_sim::fatigue::load_factor(r.amplitude, r.mean, allowed, r.strength) };
                let fix = limit.filter(|l| f < *l).map(|l| stiffen_fix(ev, i, &a, &m, l / f.max(1e-9), 2.0, "stress"));
                (f, format!(" for {} cycles {} (fatigue factor: the {} {} allows over the {} MPa it gets; {}, data: {})", ploceus_sim::fatigue::cycles_fmt(cycles), if reversed { "fully reversed" } else { "from nothing to the full load" }, if m.m.fatigue.is_some_and(|f| f.peak) { "highest stress" } else { "amplitude" }, m.m.name, g(allowed / f), if r.static_failure && m.m.fatigue.is_some_and(|f| f.peak) { "it breaks the first time".to_string() } else if r.static_failure { "it lasts fewer than that".to_string() } else { format!("it lasts {}", r.cycles_text()) }, m.m.sources.split(';').find(|s| s.contains("fatigue")).unwrap_or(m.m.sources).trim()) + &corner + &near(strains), fix)
            }
            "creep" => {
                let hours = match named(args, "for") {
                    Some(e) => match ev.eval(e, None, false) {
                        Ok(Value::Num(x, Some(d))) if d == Dim::TIME && x > 0.0 => x / 3600.0,
                        _ => return Err("`for` is how long the load stays on: `creep(hook, for: 1 year)`".into()),
                    },
                    None => hours.ok_or_else(|| format!("for how long? `creep({pname}, for: 1 year)`, or `for: 1 year` on the load line"))?,
                };
                let temp = match named(args, "temp") {
                    Some(e) => match ev.eval(e, None, false) {
                        Ok(Value::Num(x, Some(d))) if d == Dim::TEMPERATURE => x - ploceus_lang::units::ZERO_C,
                        _ => return Err("`temp` is a temperature: `temp: 40 degC`".into()),
                    },
                    None => c.room.as_ref().map_or(23.0, |r| r.0.max(23.0)),
                };
                // (A metal used no hotter than it is meant to be does not creep that is worth counting.)
                if m.m.creep.is_none() && !(m.m.class.is_metal() && !m.m.creeps_cold && temp <= m.m.warm.1) {
                    return Err(if m.m.class.is_metal() && !m.m.creeps_cold && m.m.warm.1.is_finite() {
                        format!("{} creeps over {} °C, and Ploceus has no data for that", m.m.name, g(m.m.warm.1))
                    } else {
                        format!("Ploceus has no creep data for {}", m.m.name)
                    });
                }
                let initial = match at {
                    Some(p) => a.deflection_at(p).0,
                    None => a.max_defl,
                };
                // The creep law along the peak stress's direction in the print (across the
                // layers the bond creeps and breaks first).
                // (The law has the warmth in it.)
                let frame = cold.frame();
                let r = ploceus_sim::creep::creep_along(&frame, a.stress_dir, a.stress * strains, hours, temp);
                // (As it creeps it is as much less stiff, and that much nearer to where it buckles.)
                let buckles = factor <= r.growth;
                let d = initial * r.growth * bent(factor / r.growth);
                let v = if r.fails || buckles { f64::INFINITY } else { d };
                let cracks = m.m.creep.is_some_and(|c| c.cracks.is_some());
                let mut ex = if cracks {
                    let holds = ploceus_sim::creep::stress_for_rupture(&cold.m, frame.strength_along(a.stress_dir), hours, temp);
                    format!(" after {} (it does not sag, but cracks slowly: it bears {} MPa that long; {} MPa peak)", ploceus_sim::creep::hours_fmt(hours), g(holds), g(a.stress))
                } else if r.above_hdt {
                    format!(" after {} at {} °C (from {} mm at first; {} MPa peak)", ploceus_sim::creep::hours_fmt(hours), g(temp), g(initial), g(a.stress))
                } else {
                    format!(" after {} at {} °C (from {} mm at first; {} MPa peak, creep strain grows it {}×{})", ploceus_sim::creep::hours_fmt(hours), g(temp), g(initial), g(a.stress), g(r.growth), if r.fails { format!(", to {} mm, but it fails", g(d)) } else { String::new() })
                };
                // Why it fails, in the creep law's words: rupture before the time asked, strain
                // past half the elongation at break, or at or above the heat deflection
                // temperature.
                for w in &r.warnings {
                    ex += &format!("; {w}");
                }
                if buckles {
                    ex += &format!("; it buckles by then: {} times these loads would at first, and it gets {}× less stiff as it creeps", g(factor), g(r.growth));
                } else {
                    ex += &near(bent(factor / r.growth));
                }
                let fix = limit.filter(|l| v > *l).map(|l| if v.is_finite() { stiffen_fix(ev, i, &a, &m, v / l, 3.0, "deflection") } else { stiffen_fix(ev, i, &a, &m, 2.0, 2.0, "stress") });
                (v, ex, fix)
            }
            _ => unreachable!(),
        };
        let worse = match &worst {
            None => true,
            Some((w, ..)) => if less { v > *w } else { v < *w },
        };
        // What it is held against is kept by more than it may be off by, or it is not proven. (A life
        // goes with a power of the stress, and what creeps with one too.)
        // (And what nearing the load that buckles it adds is as far off as that is.)
        let by = nears.as_ref().map_or(Some(0.0), |a| if a.buckling.as_ref().is_some_and(|b| b.0.is_finite()) { a.buckling_off } else { Some(0.0) });
        let more = |f: &dyn Fn(f64) -> f64| by.map(|by| (f(factor / (1.0 + by)) / f(factor)).min(10.0));
        let with = |o: Option<f64>, more: Option<f64>| o.zip(more).map(|(o, m)| (1.0 + o) * m - 1.0);
        let off = match n {
            "deflection" => with(a.off.1, more(&bent)),
            "buckling" => a.buckling_off,
            "fatigue" => with(a.lasts_off.filter(|_| a.lasts.is_some()).or(a.off.0), more(&stressed)).map(|o| 1.5 * o),
            "creep" => with(a.off.0.zip(a.off.1).map(|(s, d)| 2.0 * s + d), more(&bent)),
            "stress" => with(a.off.0, more(&stressed)),
            _ => a.off.0,
        };
        if let Some(l) = limit
            && let Err(w) = proven(v, l, less, off)
        {
            open.get_or_insert((c.name.clone(), format!("not proven: {w}. It is {}{extra} in case {} [{}]", g(v), c.name, a.tier)));
            continue;
        }
        let said: Vec<&str> = [a.tier.as_str(), why.as_str(), rough(v, off)].into_iter().filter(|s| !s.is_empty()).collect();
        let body = format!("{extra} in case {} [{}]", c.name, said.join("; "));
        if worse {
            worst = Some((v, body, a, c.name.clone(), fix));
            warmest = m.warm_note();
        }
    }
    // One case without an answer leaves the check open, unless another fails it anyway.
    if let Some((c, why)) = &open {
        match &worst {
            None => return Err(why.clone()),
            Some((v, _, _, of, _)) if !limit.is_some_and(|l| if less { *v > l } else { *v < l }) => {
                let unit = match n { "deflection" | "creep" => " mm", "stress" => " MPa", _ => "" };
                // (One worked out but too near its limit has a figure, so it is not without an answer.)
                let how = if why.starts_with("not proven") { "is" } else { "has no answer:" };
                return Err(format!("case {c} {how} {why}. (Of the other cases, the worst is {of}, at {}{unit})", g(*v)));
            }
            _ => {}
        }
    }
    let Some((v, body, a, _case, fix)) = worst else {
        return Err("no load case".into());
    };
    let dim = match n {
        "deflection" | "creep" => Dim::LENGTH,
        "stress" => Dim::PRESSURE,
        _ => Dim::NONE,
    };
    let mut detail = body;
    // Past what linear theory covers: the figure is a sign, not a size.
    if let Some(n0) = a.notes.iter().find(|x| x.contains("linear theory is off")) {
        detail += &format!("; {n0}");
    } else if a.fea && a.max_defl > 0.1 * long_of(ev, i) {
        detail += &format!("; it moves {} mm, over a tenth of its {} mm length: linear theory is off, so the figures are a sign, not a size", g(a.max_defl), g(long_of(ev, i)));
    }
    // A solve the budget stopped before its solver converged: the figures are approximate.
    // (A residual already near the solver's tolerance changes nothing the digest shows.)
    let residual = |n: &str| n.split("residual ").nth(1).and_then(|r| r.split(')').next()).and_then(|r| r.parse::<f64>().ok()).unwrap_or(1.0);
    if a.fea && let Some(n0) = a.notes.iter().find(|x| x.contains("before converging") && residual(x) > 1e-4) {
        detail += &format!("; {}", n0.trim_start_matches("warning: "));
    }
    // The plate model's sharp inside corner: the figure is away from it.
    if let Some(n0) = a.notes.iter().find(|x| x.starts_with("warning: at a sharp inside corner of its outline")) {
        detail += &format!("; {}", n0.trim_start_matches("warning: "));
    }
    if a.fea && let Some(n0) = a.notes.iter().find(|x| x.starts_with("at a sharp inside edge") || x.starts_with("the peak is under the point load at")) {
        detail += &format!("; {n0}");
    }
    // (What bends or goes aside by how stiff it is names what that was. The others name what the stress is held against.)
    if matches!(n, "deflection" | "creep" | "buckling") {
        let (along, across) = (cold.m.e_xy / 1000.0, cold.m.e_z / 1000.0);
        let layers = if cold.printed && g(along) != g(across) { format!(" along its layers and {} across", g(across)) } else { String::new() };
        detail += &format!("; {}, {} GPa stiff{layers}", cold.m.name, g(along));
    }
    detail += &warmest;
    if let Some(n0) = mat::inside_note(&ev.parts[i], &cold) {
        detail += &format!("; assumes {n0}");
    }
    Ok(Measured { value: v, dim, detail, fix, fails: false })
}

/// What to change when a part bends or strains too much: deepen the section where it peaks
/// (stress goes as 1/depth², deflection as 1/depth³), and print it along the layers when the
/// peak runs across them.
fn stiffen_fix(ev: &Ev, i: usize, a: &Answer, m: &SimMat, over: f64, power: f64, what: &str) -> String {
    let pm = &ev.parts[i];
    let k = over.max(1.0).dpowf(1.0 / power);
    if what == "stress" && a.safety_why.contains(crate::studies::AS_A_WHOLE) {
        return format!("hold `{}` over about {}× as much area there, or at more places further apart", pm.name, g((over.max(1.0) * 100.0).ceil() / 100.0));
    }
    // (At the edge of a hole a deeper part is stressed there all the same.)
    let corner = if what == "stress" { inside_corner_at(pm, a.stress_at) } else { None };
    let cut = if what == "stress" && corner.is_none() { peak_at_cut(pm, a.stress_at, m.m.carries(m.printed).map_or(0.0, |d| 0.5 * d.min(5.0))) } else { None };
    let first = match (corner, cut) {
        (Some((f, g)), _) => format!("the stress peaks in the sharp inside corner where `{f}` meets `{g}`: round it as far as there is room, `fillet edges({f}, {g}) 3`; or "),
        (None, Some(c)) => format!("the stress peaks at the edge of `{c}`: move it to where the part bends less, make it smaller, or leave it out; or "),
        (None, None) => String::new(),
    };
    // (It goes the way it is stressed: squeezed or pulled straight along, which no depth or rib
    // changes, only how much of it there is across.)
    let straight = a.stress_dir.length() > 0.5 && a.defl_dir.length() > 0.5 && a.stress_dir.normalized().dot(a.defl_dir.normalized()).abs() > 0.95;
    let mut s = if straight {
        format!("{first}`{}` is squeezed or pulled straight along there, not bent: give it about {}× as much material across (a thicker wall, a larger diameter), a stronger material, or less load", pm.name, g((over.max(1.0) * 100.0).ceil() / 100.0))
    } else { format!(
        "{first}make `{}` about {}× deeper in the direction it bends near {} ({what} goes as 1/depth{}), or shorten the span, or add a rib along it",
        pm.name,
        g((k * 100.0).ceil() / 100.0),
        fmt_pt(if what == "stress" { a.stress_at } else { a.defl_at }),
        if power == 2.0 { "²" } else { "³" }
    ) };
    if m.across_layers(a.stress_dir)
        && let Some(side) = mat::side_along(pm, a.stress_dir)
    {
        s += &format!("; it is strained across the layers: print it on its side, `part {} print: {side}` (the layers then run along it, {} → {} MPa)", pm.name, g(m.m.tensile_z), g(m.m.tensile_xy));
    }
    s
}

/// The most a load bends the wall it pushes straight into (MPa), that wall's thickness and
/// where: a plate held at its edges under a load over a small patch (Roark's Formulas for
/// Stress and Strain, circular plates), the patch at least 2 mm in radius. What no section
/// through the whole part shows (a push on a thin can's side).
fn wall_bending(ev: &Ev, i: usize, c: &LoadCase) -> Option<(f64, f64, Vec3)> {
    let (lo, hi) = ev.parts[i].body.as_ref()?.bounds()?;
    let mut sizes = [hi.x - lo.x, hi.y - lo.y, hi.z - lo.z];
    sizes.sort_by(f64::total_cmp);
    let half = sizes[1] / 2.0;
    let mut most: Option<(f64, f64, Vec3)> = None;
    for l in c.loads.iter().filter(|l| l.part == ev.parts[i].name && l.kind == crate::loads::LoadKind::Force) {
        let back = (hi - lo).length() + 10.0;
        let mut hits: Vec<f64> = ev.rays(i, l.point - l.direction * back, l.direction).iter().map(|h| h.0 - back).collect();
        hits.sort_by(f64::total_cmp);
        let Some(t) = hits.chunks_exact(2).find(|w| w[0] < 1.0 && w[1] > -1.0).map(|w| w[1] - w[0]) else { continue };
        let area = l.faces.as_ref().filter(|_| l.spread).map_or(0.0, |f| f.triangles.iter().map(|t| (t[1] - t[0]).cross(t[2] - t[0]).length() / 2.0).sum::<f64>());
        let r = (area / std::f64::consts::PI).sqrt().max(2.0);
        let r = if r < 1.724 * t { (1.6 * r * r + t * t).sqrt() - 0.675 * t } else { r };
        if t < 0.05 || r >= half {
            continue;
        }
        // Only where it is a wall: about as thick a few times that far off on every side (a gear's
        // tooth is thin where it is pushed, and gets thick at once below).
        let across = l.direction.any_perpendicular();
        let up = l.direction.cross(across);
        let wall = (0..8).all(|k| {
            let a = k as f64 * std::f64::consts::FRAC_PI_4;
            let from = l.point + (across * a.dcos() + up * a.dsin()) * (2.5 * t) - l.direction * back;
            let mut hits: Vec<f64> = ev.rays(i, from, l.direction).iter().map(|h| h.0 - back).collect();
            hits.sort_by(f64::total_cmp);
            hits.chunks_exact(2).any(|w| w[0] < 1.0 + t && w[1] > -1.0 - t && (0.5..1.8).contains(&((w[1] - w[0]) / t)))
        });
        if !wall {
            continue;
        }
        let s = 3.0 * l.magnitude / (2.0 * std::f64::consts::PI * t * t) * (1.35 * (half / r).dln() + 1.0);
        if most.is_none_or(|m| s > m.0) {
            most = Some((s, t, l.point));
        }
    }
    most
}

/// Which face of a part a spot is on, or between which two, by the names a design has for them:
/// `, where `arm.side(+x)` meets `base.top``. Empty when it is inside, or nothing is near.
pub(crate) fn whereabouts(pm: &crate::PartModel, case: &LoadCase, p: Vec3) -> String {
    let Some(body) = &pm.body else { return String::new() };
    let near = faces_at(body, p, 0.0);
    let mut names: Vec<String> = near.iter().map(|n| body.faces[n.1].tag.to_string()).collect();
    names.dedup();
    let held = near.iter().take(2).any(|n| case.supports.iter().any(|s| s.part == pm.name && s.faces.face_of.contains(&n.1)));
    let held = if held { ", at a face that is held" } else { "" };
    match &names[..] {
        [] => String::new(),
        [a] => format!(", on `{a}`{held}"),
        [a, b, ..] => format!(", where `{a}` meets `{b}`{held}"),
    }
}

/// Whether a spot is in the infill of a print, deeper than its walls: strained as much as solid plastic would
/// be at the stress told, where the walls of an arm end on the soft inside of what it stands on.
pub(crate) fn in_infill(pm: &crate::PartModel, m: &mat::SimMat, p: Vec3) -> bool {
    let (Some(body), Some(core)) = (&pm.body, &m.core) else { return false };
    faces_at(body, p, core.sides.max(core.flats) + 0.1).is_empty()
}

/// That in words, and what helps most.
pub(crate) const IN_INFILL: &str = ", in its infill, behind the walls";
fn fill(m: &mat::SimMat) -> String {
    // More than it has now.
    let (walls, infill) = m.inside.map_or((2.0, 0.15), |i| (i.walls, i.infill));
    format!("print it more solid (`infill: {}` or `walls: {}` on its line, or in the `printer` block for all): it gives way in its infill, not in its walls; or ", if infill < 0.45 { 50 } else { 100 }, g((walls + 1.0).max(4.0)))
}

/// The two faces whose sharp inside corner `p` is in.
fn inside_corner_at(pm: &crate::PartModel, p: Vec3) -> Option<(String, String)> {
    let body = pm.body.as_ref()?;
    let near = faces_at(body, p, 0.0);
    let [a, b] = [near.first()?.1, near.get(1)?.1];
    let meets = (0..body.edges.len()).map(|e| ploceus_kernel::EdgeId(e as u32)).any(|e| {
        let f = body.edge_faces(e);
        f.len() == 2 && f.iter().all(|f| f.ix() == a || f.ix() == b) && f[0] != f[1] && !ploceus_kernel::edge_is_smooth(body, e) && !ploceus_kernel::edge_is_sharp_outside(body, e)
    });
    meets.then(|| (body.faces[a].tag.to_string(), body.faces[b].tag.to_string()))
}

/// The hole or cut whose edge `p` is on, or within `reach` of: a depth of the material counts there,
/// and where in it that is highest says little.
fn peak_at_cut(pm: &crate::PartModel, p: Vec3, reach: f64) -> Option<String> {
    let body = pm.body.as_ref()?;
    let near = faces_at(body, p, reach);
    if near.len() < 2 {
        return None;
    }
    near.iter().take(if reach > 0.0 { near.len() } else { 2 }).map(|n| body.faces[n.1].tag.feature.as_str()).find(|f| pm.cuts.iter().any(|c| c == f)).map(|f| f.to_string())
}

/// The faces of `body` that `p` lies on, or within `reach` of, the nearest first, with how far each is.
fn faces_at(body: &ploceus_kernel::Body, p: Vec3, reach: f64) -> Vec<(f64, usize)> {
    let mesh = ploceus_kernel::tessellate(body, &ploceus_kernel::MeshParams { chord_tol: 0.2, max_angle: 0.5 });
    let mut near: Vec<(f64, usize)> = Vec::new();
    for (t, f) in mesh.triangles.iter().zip(&mesh.tri_face) {
        let [a, b, c] = t.map(|v| mesh.positions[v as usize]);
        let d = (crate::loads::closest_on_triangle(p, a, b, c) - p).length();
        match near.iter_mut().find(|n| n.1 == f.ix()) {
            Some(n) => n.0 = n.0.min(d),
            None => near.push((d, f.ix())),
        }
    }
    near.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    // (A solve's own facets are off by so much.)
    let size = mesh.positions.iter().fold(0.0f64, |m, v| m.max((*v - mesh.positions[0]).length()));
    let off = (0.004 * size).clamp(0.1, 0.5);
    near.retain(|n| n.0 < off.max(reach));
    near
}

#[cfg(test)]
mod corner_tests {
    use super::{inside_corner_at, peak_at_cut};
    use ploceus_geom::v3;

    #[test]
    fn a_peak_in_an_inside_corner_is_not_the_bore_beside_it() {
        let m = crate::evaluate("part p material PLA {\n  body = box(60, 20, h: 6)\n  rib = add box(6, 20, h: 20) on body.top\n  bore = cut hole(d: 5) on body.top at {x: 7, y: 0} through\n}\n");
        let pm = &m.parts[0];
        let named = inside_corner_at(pm, v3(3.0, 0.0, 6.0)).expect("a corner");
        assert!([&named.0, &named.1].iter().any(|n| n.starts_with("rib.side")) && [&named.0, &named.1].iter().any(|n| *n == "body.top"), "{named:?}");
        // The rib's own top edge and the bore's rim are outside corners.
        assert!(inside_corner_at(pm, v3(3.0, 0.0, 26.0)).is_none());
        assert!(inside_corner_at(pm, v3(9.5, 0.0, 6.0)).is_none());
        assert_eq!(peak_at_cut(pm, v3(9.5, 0.0, 6.0), 1.0).as_deref(), Some("bore"));
    }
}
