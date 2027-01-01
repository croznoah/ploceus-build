//! Linear eigenvalue buckling of thin walls and columns.
//!
//! ```text
//! let r: BucklingResult = buckling(&problem, &BucklingOptions::default())?;
//! r.factors[0]   // the applied loads times this factor is where the part first buckles
//! r.summary()    // agent-readable lines: factor, where the first mode moves most, notes
//! ```
//!
//! The problem is the same [`FeaProblem`] as a static run. The static stress under the
//! applied loads gives the geometric (stress) stiffness K_G; buckling happens at the load
//! factor lambda where (K + lambda K_G) phi = 0. Lanczos iteration in the K inner product on
//! K^-1 (-K_G) finds the largest mu = 1 / lambda first, so the lowest positive buckling
//! factors converge in a few steps. Each step is one AMG-preconditioned solve. A factor below
//! 1 means the part buckles before the full load is reached. Loads that put nothing in
//! compression give no positive factor and say so.

use crate::fea::{self, FeaError, FeaProblem, GAUSS4, Peak, TET10_EDGES, bary_gradients, shape_gradients, stress_at_bary};
use crate::sparse::{self, BlockCsr};
use crate::tetmesh::{P3, SizeGrid, norm};
use std::time::{Duration, Instant};

/// What presses is this share of what pulls at most: such a part is pulled, not pressed.
const PULLED: f64 = 0.02;
/// Freedoms from which a part is too big to wait for that to settle; smaller ones get the whole answer.
const BIG: usize = 20_000;
/// What a result says whose factor is only the least it can be.
pub const PULLS: &str = "buckling: these loads pull far more than they press, so its factor is at least this";

#[derive(Clone, Debug)]
pub struct BucklingOptions {
    /// How many buckling factors to report (lowest first).
    pub modes: usize,
    /// Upper bound on Lanczos steps.
    pub max_steps: usize,
    /// Relative accuracy wanted on the reported factors.
    pub tolerance: f64,
    /// Wall-clock budget for the whole run (static solve + eigen solve). None = use
    /// `problem.options.budget` times 4 (an eigen solve costs several static solves).
    pub budget: Option<Duration>,
    /// Once the lowest factor is shown to be over this, how far over does not matter: neither more
    /// steps nor a finer mesh. (Ask for well over what is needed: a coarse mesh is too stiff.)
    pub enough: Option<f64>,
    /// How many times the loads the part would bear by its stress alone. Where that is given, no finer
    /// mesh once a factor [`ROUGH`]ly known says what the loads do to it.
    pub alone: Option<f64>,
    /// How many times over it has to stand to be clear of what the loads break by their stress alone:
    /// looked for up to that where it is more than `enough`, which does where the steps run out.
    pub clear: Option<f64>,
}

/// By how much of itself a buckling factor may be off that nothing finer was tried against: a coarse
/// mesh is too stiff, by tens of percent where one element bends.
pub const ROUGH: f64 = 0.5;

/// What bending the way it buckles does to a part at half the load `b` that buckles it, for the loads
/// as they are given: at `s` times them it adds `s / (b - s)` times that. All 0 where it was not looked
/// at, or the factor is only the least it can be.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Leans {
    /// How much further it goes, of how far the loads alone take it.
    pub bends: f64,
    /// How much more the most it is stressed anywhere is, of what they alone give.
    pub strains: f64,
    /// The most stress that adds anywhere, of the same (which may be elsewhere).
    pub most: f64,
}

impl Leans {
    /// How many times as far as the loads alone would, it goes under `s` times them.
    pub fn bent(&self, b: f64, s: f64) -> f64 {
        if s >= b { f64::INFINITY } else { 1.0 + self.bends * s / (b - s) }
    }
    /// How many times as stressed it is. (Up to half of `b` no more than in step with what it adds
    /// there: the most of several things that each grow evenly bulges downward. Past that each grows
    /// on by no more than the most that is added anywhere.)
    pub fn stressed(&self, b: f64, s: f64) -> f64 {
        let t = s / (b - s);
        if s >= b { f64::INFINITY } else { 1.0 + self.strains * t.min(1.0) + self.most.max(self.strains) * (t - 1.0).max(0.0) }
    }
    /// How many times its loads something holds that would hold `safety` times them by its stress alone
    /// and buckles at `b` times them: less than either, where they bend it the way it buckles.
    pub fn nearing(&self, safety: f64, b: f64) -> f64 {
        if !safety.is_finite() || !b.is_finite() {
            return safety.min(b);
        }
        // s (from + by s / (b - s)) = safety
        let at = |from: f64, by: f64| {
            let p = from * b + safety;
            2.0 * b * safety / (p + (p * p + 4.0 * (by - from) * b * safety).max(0.0).sqrt())
        };
        let s = at(1.0, self.strains);
        if s <= 0.5 * b {
            return s;
        }
        let most = self.most.max(self.strains);
        at(1.0 + self.strains - most, most).clamp(0.5 * b, b)
    }
}

/// Whether a part that buckles at `b` times its loads, or as [`ROUGH`]ly less, bends as far under them,
/// is as stressed and holds as much (`safety` by its stress alone), to 2%.
pub(crate) fn will_do(b: f64, leans: &Leans, safety: f64) -> bool {
    let low = b / (1.0 + ROUGH);
    low > 1.0 && [leans.bent(low, 1.0) / leans.bent(b, 1.0), leans.stressed(low, 1.0) / leans.stressed(b, 1.0), leans.nearing(safety, b) / leans.nearing(safety, low)].iter().all(|x| *x <= 1.02)
}

impl BucklingOptions {
    /// So many times over and more, and how many exactly is not looked for.
    fn aim(&self) -> Option<f64> {
        self.enough.map(|e| e.max(self.clear.unwrap_or(0.0)))
    }
}

impl Default for BucklingOptions {
    fn default() -> Self {
        BucklingOptions { modes: 1, max_steps: 60, tolerance: 1e-4, budget: None, enough: None, alone: None, clear: None }
    }
}

#[derive(Clone, Debug)]
pub struct BucklingResult {
    /// Positive buckling load factors, lowest first.
    pub factors: Vec<f64>,
    /// First buckling mode per mesh node, scaled so its largest movement is 1.
    pub mode_shape: Vec<P3>,
    /// Where the first mode moves most.
    pub mode_peak: Option<Peak>,
    /// The mesh's elements.
    pub tets: usize,
    /// The lowest factor is only the least it can be: `enough`, or what pulls is far more.
    pub at_least: bool,
    /// What bending the way it buckles does to it.
    pub leans: Leans,
    /// The lowest factor met the tolerance.
    pub converged: bool,
    /// The factor is no closer known than what the loads do needs ([`BucklingOptions::alone`]).
    pub will_do: bool,
    /// Relative change of the lowest factor from the last coarser mesh, if there was one.
    pub change: Option<f64>,
    pub lanczos_steps: usize,
    pub notes: Vec<String>,
    pub time: Duration,
}

fn fmt_p(p: P3) -> String {
    format!("({:.1}, {:.1}, {:.1})", p[0], p[1], p[2])
}

impl BucklingResult {
    pub fn summary(&self) -> Vec<String> {
        let mut out = Vec::new();
        match self.factors.first() {
            Some(&f) => {
                let at = self.mode_peak.map(|p| format!("; the first mode moves most at {}", fmt_p(p.at))).unwrap_or_default();
                out.push(format!("buckling load factor {f:.3} (buckles at {f:.3} x the applied loads{at})"));
                if f < 1.0 {
                    out.push(format!("warning: buckles before the full load is reached (at {:.0}% of it): stiffen the wall or column that moves, or shorten it", f * 100.0));
                }
                if self.factors.len() > 1 {
                    let rest: Vec<String> = self.factors[1..].iter().map(|f| format!("{f:.3}")).collect();
                    out.push(format!("next buckling factors: {}", rest.join(", ")));
                }
            }
            None => out.push("no buckling under these loads (nothing is compressed enough to buckle)".into()),
        }
        out.push(format!("{} Lanczos steps, {:.0} ms", self.lanczos_steps, self.time.as_secs_f64() * 1000.0));
        out.extend(self.notes.iter().cloned());
        out
    }
}

/// No more anywhere than `most`, which is what counts of it (as for strength). At a sharp corner the stress has
/// no end, and where it nears how stiff the material is, the corner wrinkles by itself: sooner the smaller the
/// elements are, at a load that says nothing of the part. (One strap, by its mesh: 50, 57, 43, 29. It is 166.)
pub(crate) fn no_more_than(most: f64, mut es: Vec<[[f64; 6]; 4]>) -> Vec<[[f64; 6]; 4]> {
    for s in es.iter_mut().flatten() {
        let by = most / fea::von_mises(s).max(1e-300);
        if most > 0.0 && by < 1.0 {
            s.iter_mut().for_each(|x| *x *= by);
        }
    }
    es
}

/// Geometric stiffness from element stresses: K_G[a, b] = (grad N_a . sigma . grad N_b) I.
pub(crate) fn geometric_stiffness(model: &fea::Model, es: &[[[f64; 6]; 4]]) -> BlockCsr {
    let mut kg = fea::assemble(&model.mesh, model.threads, |e| turned(&model.mesh, e, &es[e]));
    kg.project_scaled(&model.proj, 0.0);
    kg
}

/// The same of one element, stressed by `es`.
fn turned(mesh: &fea::QuadMesh, e: usize, es: &[[f64; 6]; 4]) -> Box<[[f64; 9]; 100]> {
    let (gl, vol) = bary_gradients(&mesh.corner_points(e));
    let round = mesh.round(e);
    // (The stress is the walls'; infill carries as much less as it is softer.)
    // (And one made softer for being next to flat still passes on all that goes through it: with that
    // left whole it would buckle by itself, the flatter the sooner, and take the part for it.)
    let part = mesh.printed.as_ref().map_or(1.0, |p| p.mean_stiffness(e)) * mesh.tamed(e);
    let mut k = Box::new([[0.0; 9]; 100]);
    let mut s = [[0.0; 10]; 10];
    // (At the four points its own stiffness is summed at, where the stress is known, and as others do:
    // so an outside program says the same to five digits.)
    for l in GAUSS4.iter() {
        let (g, vol) = match &round {
            Some(x) => { let (g, det) = fea::iso_gradients(x, *l); (g, part * det / 6.0) }
            None => (shape_gradients(&gl, *l), part * vol),
        };
        let st = stress_at_bary(es, *l);
        // sigma as a 3x3 tensor
        let m = [[st[0], st[5], st[4]], [st[5], st[1], st[3]], [st[4], st[3], st[2]]];
        let mut sg = [[0.0; 3]; 10];
        for b in 0..10 {
            for i in 0..3 {
                sg[b][i] = m[i][0] * g[b][0] + m[i][1] * g[b][1] + m[i][2] * g[b][2];
            }
        }
        for a in 0..10 {
            for b in a..10 {
                s[a][b] += 0.25 * vol * (g[a][0] * sg[b][0] + g[a][1] * sg[b][1] + g[a][2] * sg[b][2]);
            }
        }
    }
    for a in 0..10 {
        for b in 0..10 {
            let v = if a <= b { s[a][b] } else { s[b][a] };
            k[a * 10 + b] = [v, 0.0, 0.0, 0.0, v, 0.0, 0.0, 0.0, v];
        }
    }
    k
}

/// Linear buckling analysis. See the module docs.
/// (On finer and finer meshes until the lowest factor settles, unless the problem's options say
/// `adaptive: false`: a coarse mesh is too stiff, and its factor too high.)
pub fn buckling(problem: &FeaProblem, opts: &BucklingOptions) -> Result<BucklingResult, FeaError> {
    let start = Instant::now();
    let mut best = once(problem, opts)?;
    if !problem.options.adaptive {
        return Ok(best);
    }
    let volume = crate::tetmesh::enclosed_volume(&problem.vertices, &problem.triangles).abs();
    let mut h = problem.options.size.unwrap_or_else(|| fea::auto_size(volume, problem.options.initial_tets));
    let mut finer = problem.clone();
    for _ in 0..problem.options.max_refinements {
        let Some(&was) = best.factors.first().filter(|_| best.converged) else { break };
        if opts.aim().is_some_and(|e| was >= e) || best.at_least && opts.enough.is_some_and(|e| was >= e) {
            break;
        }
        if opts.alone.is_some_and(|a| will_do(was, &best.leans, a)) {
            best.will_do = true;
            break;
        }
        // (Until the mesh is a finer one: walls thinner than the elements asked for set how large they are,
        // and asked for a little smaller they came out the same, with nothing shown.)
        let mut more = false;
        for _ in 0..FINER_TRIES {
            h /= 1.5;
            finer.options.size = Some(h);
            match fea::tets_of(&finer, &sizes(&finer), start + opts.budget.unwrap_or(problem.options.budget * 4)) {
                Ok(n) => more = n as f64 > 1.3 * best.tets as f64,
                // (Room for no finer one: what it changed last says how good it is.)
                Err(FeaError::Mesh(crate::tetmesh::MeshError::TooManyElements { .. })) => break,
                Err(e) => return Err(e),
            }
            if more {
                break;
            }
        }
        if !more {
            break;
        }
        let left = opts.budget.map(|b| b.saturating_sub(start.elapsed()));
        let now = match once(&finer, &BucklingOptions { budget: left, ..opts.clone() }) {
            Ok(r) => r,
            Err(FeaError::Mesh(crate::tetmesh::MeshError::TooManyElements { .. })) => break,
            Err(e) => return Err(e),
        };
        let change = now.factors.first().filter(|_| now.converged).map(|f| (f - was).abs() / f.abs().max(1e-300));
        best = BucklingResult { change, ..now };
        if change.is_none_or(|c| c <= problem.options.peak_tolerance) {
            break;
        }
    }
    best.time = start.elapsed();
    Ok(best)
}

/// How often a smaller size is asked for before the mesh has to be a finer one.
const FINER_TRIES: usize = 6;

/// The sizes a mesh of `problem` is made with.
fn sizes(problem: &FeaProblem) -> SizeGrid {
    let (lo, hi) = fea::bbox(&problem.vertices);
    let volume = crate::tetmesh::enclosed_volume(&problem.vertices, &problem.triangles).abs();
    let h0 = problem.options.size.unwrap_or_else(|| fea::auto_size(volume, problem.options.initial_tets));
    let longest = (hi[0] - lo[0]).max(hi[1] - lo[1]).max(hi[2] - lo[2]);
    let mut size = SizeGrid::uniform(lo, hi, h0, ((longest / (h0 * 0.5)).ceil() as usize).clamp(4, 96));
    fea::finer_at_patches(fea::patched(problem, volume).as_ref().unwrap_or(problem), &mut size);
    size
}

/// The factors on one mesh.
fn once(problem: &FeaProblem, opts: &BucklingOptions) -> Result<BucklingResult, FeaError> {
    let start = Instant::now();
    let budget = opts.budget.unwrap_or(problem.options.budget * 4);
    let deadline = start + budget;
    let volume = crate::tetmesh::enclosed_volume(&problem.vertices, &problem.triangles).abs();
    // (Loaded as the strength solve loads it: what bending adds is a share of what that finds.)
    let patched = fea::patched(problem, volume);
    let size = sizes(problem);
    let problem = patched.as_ref().unwrap_or(problem);
    // static run on one mesh (no refinement: buckling is a global property)
    // (What only pushes: it is held by the faces that still press once it is loaded.)
    let fea::StaticSolve { mut model, u, cg, .. } = fea::solve_on(problem, &size, Some(deadline), Some(deadline), problem.options.max_tets, None)?;
    if !cg.converged {
        return Err(FeaError::OutOfTime { stage: "solving for the buckling load's stresses".into(), budget, used: None });
    }
    // (Solved for one step after another.)
    model.worth = crate::multigrid::worth::OFTEN;
    model.equations = Default::default();
    let n = model.mesh.nodes.len();
    let threads = model.threads;
    let stresses = |u: &[f64]| fea::element_stresses(&model.mesh, &model.d, &by_node(u), threads);
    let es = stresses(&u);
    let judge = crate::judge::Judge::new(problem, &[]);
    let kg = geometric_stiffness(&model, &no_more_than(fea::hardest(&judge, problem, &model.mesh, &es), es));
    let k = model.system();
    // -K_G x
    let presses = |x: &[f64], y: &mut [f64]| {
        sparse::par_mul(&kg, x, y, threads);
        y.iter_mut().for_each(|v| *v = -*v);
    };
    let solve = |b: &[f64], x: &mut [f64]| k.solve(b, x, &sparse::CgOptions { tol: 1e-7, max_iter: 2000, deadline: Some(deadline), threads }, false);
    let stands = |s: f64, b: &[f64]| k.stands(b, &|each, x, y| pressed(&kg, s, each, x, y), None, &sparse::CgOptions { tol: SHOWN, max_iter: 1500, deadline: Some(deadline), threads });
    let gives = |u: &[f64], b: &[&[f64]]| k.gives(u, b, &|each, x, y| pressed(&kg, -1.0, each, x, y), None, &sparse::CgOptions { tol: OFF, max_iter: GIVES, deadline: Some(deadline), threads });
    let under = |s: f64, b: &[f64], x: &mut [f64]| k.under(b, &|each, x, y| pressed(&kg, s, each, x, y), None, &sparse::CgOptions { tol: LEANS, max_iter: 2000, deadline: Some(deadline), threads }, Some(x)) == Some(true);
    let found = lowest(&Pressed { presses: &presses, solve: &solve, holds: &|x, y| k.mul(x, y), free: &model.proj, stands: &stands, quick: Some(Quick { gives: &gives, under: &under }) }, &u, opts, deadline).map_err(|e| e.with(budget))?;
    if let Some(&f) = found.factors.first() {
        crate::calculix::write(crate::calculix::begin("buckling").as_ref(), &model, crate::calculix::Asked::Buckling(f, found.at_least));
    }
    let leans = found.leans.as_ref().map_or(Leans::default(), |added| {
        let x: Vec<f64> = u.iter().zip(added).map(|(u, a)| u + a).collect();
        let most = |u: &[f64]| fea::hardest(&judge, problem, &model.mesh, &stresses(u));
        let alone = most(&u).max(1e-300);
        Leans { bends: (furthest(&x) / furthest(&u).max(1e-300) - 1.0).max(0.0), strains: (most(&x) / alone - 1.0).max(0.0), most: most(added) / alone }
    });
    // first mode shape
    let mut mode_shape = by_node(found.mode.as_deref().unwrap_or(&vec![0.0; 3 * n]));
    let top = (0..n).max_by(|&a, &b| norm(mode_shape[a]).total_cmp(&norm(mode_shape[b])).then(b.cmp(&a)));
    let mode_peak = top.filter(|_| found.mode.is_some()).map(|i| Peak { value: 1.0, at: model.mesh.nodes[i] });
    let sc = top.map(|i| norm(mode_shape[i])).filter(|d| *d > 0.0).map_or(1.0, |d| 1.0 / d);
    mode_shape.iter_mut().flatten().for_each(|x| *x *= sc);
    let mut notes = Vec::new();
    if found.pulled {
        notes.push(PULLS.into());
    }
    let want = opts.modes.max(1);
    if !found.at_least && found.factors.len() < want && !found.factors.is_empty() {
        notes.push(format!("note: only {} of {} buckling factors found", found.factors.len(), want));
    }
    let _ = TET10_EDGES;
    if std::env::var_os("PLOCEUS_SIM_DEBUG").is_some() {
        eprintln!("  buckles at {:?}{} after {} steps, {} tets, adds {leans:?}", found.factors, if found.at_least { " or more" } else { "" }, found.steps, model.mesh.tets.len());
    }
    Ok(BucklingResult { factors: found.factors, mode_shape, mode_peak, tets: model.mesh.tets.len(), at_least: found.at_least, leans, converged: found.converged, will_do: false, change: None, lanczos_steps: found.steps, notes, time: start.elapsed() })
}

/// What a buckling solve is made of: the stiffness of what is loaded (alone, or parts together) and
/// what the stress in it takes away from that.
pub(crate) struct Pressed<'a> {
    /// `y = -K_G x`.
    pub presses: &'a dyn Fn(&[f64], &mut [f64]),
    /// `K x = b`.
    pub solve: &'a dyn Fn(&[f64], &mut [f64]) -> sparse::CgReport,
    /// `y = K x`.
    pub holds: &'a dyn Fn(&[f64], &mut [f64]),
    pub free: &'a [[f64; 9]],
    /// Whether it still stands under so many times its loads, by one solve of a push every way
    /// ([`crate::multigrid::System::stands`]); `None`: to be found out by the steps.
    pub stands: &'a dyn Fn(f64, &[f64]) -> Option<bool>,
    /// Without a solve to the end for each step, where there is that.
    pub quick: Option<Quick<'a>>,
}

/// The way it gives first, and where it goes, without steps that each want a solve to the end.
pub(crate) struct Quick<'a> {
    /// From where it is moved, and from some pushes ([`crate::multigrid::System::gives`]).
    pub gives: &'a dyn Fn(&[f64], &[&[f64]]) -> Option<crate::multigrid::Gives>,
    /// `(K + s K_G) x = b`.
    pub under: &'a dyn Fn(f64, &[f64], &mut [f64]) -> bool,
}

/// `y = s K_G x`, in as many pieces as there are threads for.
pub(crate) fn pressed(kg: &BlockCsr, s: f64, each: crate::multigrid::Each, x: &[f64], y: &mut [f64]) {
    const ROWS: usize = 2048;
    let y = crate::multigrid::Shared::of(y);
    each(kg.n.div_ceil(ROWS), &|k| {
        let (a, b) = (k * ROWS, ((k + 1) * ROWS).min(kg.n));
        // Safety: each piece has rows of its own.
        let own = unsafe { y.part(3 * a..3 * b) };
        kg.mul_rows(a, b, x, own);
        own.iter_mut().for_each(|v| *v *= s);
    });
}

/// How far down [`Pressed::stands`] solves: a way that gives is some thousandth of a push every way.
pub(crate) const SHOWN: f64 = 1e-6;
/// How far down it is solved how much further it goes.
pub(crate) const LEANS: f64 = 1e-6;
/// How far off the way that gives first may be, by how much holds that. (What it takes is then far closer: it goes with the square.)
pub(crate) const OFF: f64 = 1e-3;
/// So many steps at the most until what gives first has settled, and else steps that each solve to the end.
pub(crate) const GIVES: usize = 400;
/// More times over than is asked, by this much, it is looked whether it stands: the same answer then
/// does for somewhat larger loads.
const SPARE: f64 = 3.0;

pub(crate) struct Lowest {
    /// Lowest first; none where nothing presses.
    pub factors: Vec<f64>,
    pub mode: Option<Vec<f64>>,
    /// How much further each goes under half the load that buckles it, for the loads as given.
    pub leans: Option<Vec<f64>>,
    pub at_least: bool,
    /// That is as what pulls is far more.
    pub pulled: bool,
    pub converged: bool,
    pub steps: usize,
}

pub(crate) enum Stopped {
    Unloaded,
    After(usize),
}

impl Stopped {
    pub fn with(self, budget: Duration) -> FeaError {
        match self {
            Stopped::Unloaded => FeaError::NoLoads,
            // a factor from fewer Lanczos steps than the run needs would depend on machine load
            Stopped::After(n) => FeaError::OutOfTime { stage: format!("after {n} Lanczos steps"), budget, used: None },
        }
    }
}

/// What a run of steps came to.
struct Run {
    vs: Vec<Vec<f64>>,
    alpha: Vec<f64>,
    beta: Vec<f64>,
    ritz: Vec<(f64, Vec<f64>)>,
    at_least: Option<f64>,
    pulled: bool,
    converged: bool,
}

/// Lanczos steps from `v`, until the ways asked for have settled.
fn steps(it: &Pressed, mut v: Vec<f64>, opts: &BucklingOptions, deadline: Instant) -> Result<Run, Stopped> {
    let dim = v.len();
    let mut kv = vec![0.0; dim];
    (it.holds)(&v, &mut kv);
    let b0 = sparse::dot(&v, &kv).sqrt();
    v.iter_mut().for_each(|x| *x /= b0);
    kv.iter_mut().for_each(|x| *x /= b0);
    let mut vs: Vec<Vec<f64>> = vec![v];
    let mut kvs: Vec<Vec<f64>> = vec![kv];
    let mut alpha: Vec<f64> = Vec::new();
    let mut beta: Vec<f64> = Vec::new();
    let mut tmp = vec![0.0; dim];
    let mut w = vec![0.0; dim];
    let mut converged = false;
    let mut ritz: Vec<(f64, Vec<f64>)> = Vec::new();
    let want = opts.modes.max(1);
    let (mut at_least, mut pulled) = (None, false);
    for j in 0..opts.max_steps.min(dim) {
        (it.presses)(&vs[j], &mut tmp);
        let a = sparse::dot(&vs[j], &tmp);
        w.iter_mut().for_each(|x| *x = 0.0);
        let rep = (it.solve)(&tmp, &mut w);
        // an inner solve cut short by the clock is not this step: stop unconverged (no factor)
        // rather than judge convergence on it
        if rep.timed_out && !rep.converged {
            return Err(Stopped::After(j));
        }
        // full re-orthogonalisation in the K inner product (twice for safety)
        for _ in 0..2 {
            for i in 0..vs.len() {
                let h = sparse::dot(&w, &kvs[i]);
                for t in 0..dim {
                    w[t] -= h * vs[i][t];
                }
            }
        }
        project(it.free, &mut w);
        alpha.push(a);
        let mut kw = vec![0.0; dim];
        (it.holds)(&w, &mut kw);
        let b = sparse::dot(&w, &kw).max(0.0).sqrt();
        // Ritz values: mu = eigenvalues of T, buckling factor = 1 / mu for mu > 0
        let m = alpha.len();
        let (vals, vecs) = sparse::tridiag_eigen(&alpha, &beta);
        let mut pos: Vec<(f64, usize)> = vals.iter().copied().enumerate().filter(|(_, mu)| *mu > 0.0).map(|(i, mu)| (mu, i)).collect();
        pos.sort_by(|x, y| y.0.partial_cmp(&x.0).unwrap());
        ritz = pos.iter().take(want).map(|&(mu, i)| (mu, vecs[i].clone())).collect();
        // residual estimate for each wanted pair: |beta_{m+1} * y_m| / mu
        let all_ok = ritz.len() >= want.min(m) && ritz.iter().all(|(mu, y)| (b * y[m - 1]).abs() <= opts.tolerance * mu.abs());
        // Loads that pull have next to nothing to find here, and it settles slowly: once what
        // presses is shown to be a small share of what pulls, the least the factor can be will do.
        // So it will once it is enough.
        let pulls = vals.iter().copied().fold(0.0f64, f64::min).abs();
        let (mu, res) = ritz.first().map_or((0.0, b), |(mu, y)| (*mu, (b * y[m - 1]).abs()));
        pulled = dim > BIG && mu + 2.0 * res <= PULLED * pulls;
        // (Pulled or not, for as long as there are steps it is looked for how far from what matters that is.)
        let last = m == opts.max_steps.min(dim);
        let over = |e: Option<f64>| e.is_some_and(|e| (mu + 2.0 * res) * e <= 1.0);
        // (That it is over what was asked is no reason to stop before it has settled: the lowest way may not
        // have shown yet. Three parts of 24 were said to stand more than they do, by up to a sixth.)
        if !all_ok && m >= 8 && (pulled && over(opts.aim().map(|e| 0.5 * e).or(Some(0.0))) || last && (pulled || over(opts.enough))) {
            at_least = Some(1.0 / (mu + 2.0 * res).max(1e-300));
            converged = true;
            break;
        }
        pulled = false;
        let breakdown = b <= 1e-12 * a.abs().max(1e-300);
        if (all_ok && m >= 5.min(dim)) || breakdown {
            converged = !ritz.is_empty() || breakdown;
            break;
        }
        if Instant::now() > deadline {
            return Err(Stopped::After(m));
        }
        beta.push(b);
        w.iter_mut().for_each(|x| *x /= b);
        kw.iter_mut().for_each(|x| *x /= b);
        vs.push(std::mem::replace(&mut w, vec![0.0; dim]));
        kvs.push(kw);
    }
    Ok(Run { vs, alpha, beta, ritz, at_least, pulled, converged })
}

/// The lowest load factors at which something buckles. `u`: where the loads move it.
pub(crate) fn lowest(it: &Pressed, u: &[f64], opts: &BucklingOptions, deadline: Instant) -> Result<Lowest, Stopped> {
    let dim = u.len();
    // Started from where the loads move it, and as much from where a push every way at every node
    // does: what is loaded one way only often buckles another (a blade bent on edge goes sideways),
    // and from its own way alone the steps settle on a higher factor before that one shows.
    let mut ku = vec![0.0; dim];
    (it.holds)(u, &mut ku);
    let size = sparse::dot(u, &ku).sqrt();
    if !(size > 0.0) {
        return Err(Stopped::Unloaded);
    }
    let mut every: Vec<f64> = (0..dim).map(|i| ((i * 2654435761) % 1999) as f64 / 1999.0 - 0.5).collect();
    project(it.free, &mut every);
    // (Mostly it is nowhere near: shown by one solve where the steps are a dozen.)
    if let Some(e) = opts.aim().filter(|_| dim > BIG).and_then(|e| [SPARE * e, e].into_iter().find(|&e| (it.stands)(e, &every) == Some(true))) {
        return Ok(Lowest { factors: vec![e], mode: None, leans: None, at_least: true, pulled: false, converged: true, steps: 1 });
    }
    if let Some(quick) = it.quick.as_ref().filter(|_| dim > BIG && opts.modes <= 1) {
        // (Three at once, from starts that have nothing to do with each other: two that give at nearly the same load are told apart.)
        let any: Vec<f64> = (0..dim).map(|i| ((i * 1103515245 + 12345) % 2003) as f64 / 2003.0 - 0.5).collect();
        let mut by = vec![0.0; dim];
        (it.presses)(&any, &mut by);
        project(it.free, &mut by);
        if let Some(found) = (quick.gives)(u, &[&every, &by]) {
            // At the share s of the load that buckles it, `(K + s K_G) x = K u`: less u, what is added.
            let leans = if opts.aim().is_none_or(|e| found.share * e > 1.0) {
                let s = 0.5 / found.share;
                let (mut b, mut added) = (vec![0.0; dim], vec![0.0; dim]);
                (it.presses)(u, &mut b);
                b.iter_mut().for_each(|x| *x *= s);
                if (quick.under)(s, &b, &mut added) { Some(added) } else { None }
            } else {
                None
            };
            return Ok(Lowest { factors: vec![1.0 / found.share], mode: Some(found.way), leans, at_least: false, pulled: false, converged: true, steps: found.steps });
        }
    }
    let mut v = vec![0.0; dim];
    let rep = (it.solve)(&every, &mut v);
    if rep.timed_out && !rep.converged {
        return Err(Stopped::After(0));
    }
    project(it.free, &mut v);
    let mut kv = vec![0.0; dim];
    (it.holds)(&v, &mut kv);
    let more = size / sparse::dot(&v, &kv).sqrt().max(1e-300);
    v.iter_mut().zip(u).for_each(|(v, u)| *v = more * *v + u);
    let first = steps(it, v, opts, deadline)?;
    // Two ways that buckle at nearly the same load are not told apart by steps that began with hardly any
    // of the lower one: they settle, and on the higher. So once more, from a start that has nothing to do
    // with the first, and the lower of the two counts. (4% and 5% too much was said of two parts of 24.)
    let second = if first.at_least.is_none() && first.converged && !first.ritz.is_empty() {
        let any: Vec<f64> = (0..dim).map(|i| ((i * 1103515245 + 12345) % 2003) as f64 / 2003.0 - 0.5).collect();
        let (mut by, mut v) = (vec![0.0; dim], vec![0.0; dim]);
        (it.presses)(&any, &mut by);
        project(it.free, &mut by);
        let rep = (it.solve)(&by, &mut v);
        if rep.timed_out && !rep.converged {
            return Err(Stopped::After(first.alpha.len()));
        }
        project(it.free, &mut v);
        Some(steps(it, v, opts, deadline)?).filter(|r| r.at_least.is_none() && r.converged && r.ritz.first().is_some_and(|b| b.0 > first.ritz[0].0 * (1.0 + 2.0 * opts.tolerance)))
    } else {
        None
    };
    let Run { vs, alpha, beta, ritz, at_least, pulled, converged } = first;
    let mut tmp = vec![0.0; dim];
    let made_of = |vs: &[Vec<f64>], y: &[f64]| {
        let mut x = vec![0.0; dim];
        for (v, y) in vs.iter().zip(y) {
            for t in 0..dim {
                x[t] += y * v[t];
            }
        }
        x
    };
    let made = |y: &[f64]| made_of(&vs, y);
    let mode = match &second {
        Some(r) => r.ritz.first().map(|(_, y)| made_of(&r.vs, y)),
        None => ritz.first().map(|(_, y)| made(y)),
    };
    // (What the loads begin has next to nothing of a way only the second start found: how far it leans is
    // still told by the first.)
    let ritz = second.map_or(ritz, |r| r.ritz);
    // At the share s of the load that buckles it, (K + s K_G) x = K u. In what these steps span, that
    // is (I - s T) y = V' K u; the rest of u stays as it is. (Less u: what is added.)
    // (Nor where it is clear of what matters: whether that was found out by steps that also tell this, or
    // by the one solve that does not, hangs on the memory there is, and the answer may not.)
    let leans = ritz.first().filter(|(mu, _)| converged && at_least.is_none() && opts.aim().is_none_or(|e| mu * e > 1.0)).map(|(mu, _)| {
        let (vals, vecs) = sparse::tridiag_eigen(&alpha, &beta[..alpha.len() - 1]);
        let s = 0.5 / mu;
        let along: Vec<f64> = vs.iter().take(alpha.len()).map(|v| sparse::dot(v, &ku)).collect();
        let mut y = vec![0.0; alpha.len()];
        for (val, q) in vals.iter().zip(&vecs) {
            let more = sparse::dot(q, &along) * s * val / (1.0 - s * val);
            y.iter_mut().zip(q).for_each(|(y, x)| *y += more * x);
        }
        let mut added = made(&y);
        // (What the steps began with has some of every way in it, and what is left of that is little
        // to how far it goes and much to its stress. Put through `K x' = -s K_G (u + x)`, whose answer
        // it is, that all but goes: by how many times over each would buckle it.)
        for _ in 0..2 {
            let all: Vec<f64> = u.iter().zip(&added).map(|(u, a)| u + a).collect();
            (it.presses)(&all, &mut tmp);
            tmp.iter_mut().for_each(|x| *x *= s);
            if (it.solve)(&tmp, &mut added).timed_out {
                return None;
            }
            project(it.free, &mut added);
        }
        Some(added)
    });
    let leans = match leans {
        Some(None) => return Err(Stopped::After(alpha.len())),
        l => l.flatten(),
    };
    let factors: Vec<f64> = match at_least {
        Some(f) => vec![f],
        None => ritz.iter().map(|(mu, _)| 1.0 / mu).collect(),
    };
    Ok(Lowest { factors, mode, leans, at_least: at_least.is_some(), pulled, converged, steps: alpha.len() })
}

pub(crate) fn by_node(u: &[f64]) -> Vec<P3> {
    u.chunks_exact(3).map(|c| [c[0], c[1], c[2]]).collect()
}

/// How far what goes furthest goes.
pub(crate) fn furthest(u: &[f64]) -> f64 {
    u.chunks_exact(3).map(|c| norm([c[0], c[1], c[2]])).fold(0.0, f64::max)
}

fn project(proj: &[[f64; 9]], x: &mut [f64]) {
    for (i, p) in proj.iter().enumerate() {
        if sparse::is_identity(p) {
            continue;
        }
        let v = [x[3 * i], x[3 * i + 1], x[3 * i + 2]];
        for a in 0..3 {
            x[3 * i + a] = p[a * 3] * v[0] + p[a * 3 + 1] * v[1] + p[a * 3 + 2] * v[2];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fea::{Elastic, FeaOptions, Load, Support};

    /// An element next to flat is made softer, and what the stress in it takes away is as much less: with
    /// that left whole, lettered parts buckled at a hundredth of their loads, in one such element.
    #[test]
    fn a_flat_element_buckles_no_sooner_than_any_other() {
        let sooner = |high: f64| {
            let points = vec![[0.0; 3], [1.0, 0.0, 0.0], [0.3, 0.9, 0.0], [0.4, 0.3, high]];
            let lin = crate::tetmesh::TetMesh { points, tets: vec![[0, 1, 2, 3]], boundary: Vec::new(), stats: Default::default(), through: Vec::new() };
            let mut mesh = fea::QuadMesh::from_linear(&lin);
            mesh.tame();
            let d = Elastic::isotropic(2300.0, 0.35, 1240.0).stiffness();
            let k = fea::stiffness(&mesh, 0, &fea::tensor_of(&d)).quadratic;
            // Pressed through its height, as what is beside it passes on.
            let g = turned(&mesh, 0, &[[0.0, 0.0, -1.0, 0.0, 0.0, 0.0]; 4]);
            let all = |k: &[f64; 9]| k[0] + k[4] + k[8];
            let own: f64 = (0..10).map(|a| all(&k[crate::multigrid::upper_index(10, a, a)])).sum();
            own / -(0..10).map(|a| all(&g[11 * a])).sum::<f64>()
        };
        let sound = sooner(0.8);
        for high in [1e-2, 1e-4, 1e-6, 1e-9] {
            assert!(sooner(high) > 0.3 * sound, "{high}: {} {sound}", sooner(high));
        }
    }

    /// The lowest way is found also where the start has next to nothing of it and the next is close by, and
    /// is not guessed at before the steps have settled: 266 was said of a rocker that buckles at 254, and
    /// "3899 or more" of an upright that does at 3366.
    #[test]
    fn the_lowest_way_is_found_from_a_poor_start() {
        let n = 3 * 2000;
        // Each freedom a way of its own: this one the start hardly has.
        let has = |i: usize| (((i * 2654435761) % 1999) as f64 / 1999.0 - 0.5).abs();
        let poor = (1..n).min_by(|&a, &b| has(a).total_cmp(&has(b))).unwrap();
        let mut mu: Vec<f64> = (0..n).map(|i| 1.0 / (300.0 + i as f64)).collect();
        mu[poor] = 1.0 / 254.0;
        mu[(poor + n / 2) % n] = 1.0 / 257.0;
        let presses = |x: &[f64], y: &mut [f64]| y.iter_mut().zip(x).zip(&mu).for_each(|((y, x), m)| *y = m * x);
        let same = |b: &[f64], x: &mut [f64]| {
            x.copy_from_slice(b);
            sparse::CgReport { iterations: 1, rel_residual: 0.0, converged: true, timed_out: false }
        };
        let free = vec![[1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0]; n / 3];
        let it = Pressed { presses: &presses, solve: &same, holds: &|x, y| y.copy_from_slice(x), free: &free, stands: &|_, _| None, quick: None };
        let u: Vec<f64> = (0..n).map(|i| if i == poor { 0.0 } else { 1.0 }).collect();
        for opts in [BucklingOptions::default(), BucklingOptions { enough: Some(2.0), clear: Some(2.0), ..Default::default() }] {
            let Ok(got) = lowest(&it, &u, &opts, Instant::now() + Duration::from_secs(60)) else { panic!("no answer") };
            assert!((got.factors[0] - 254.0).abs() < 0.1, "{:?}, at least: {}", got.factors, got.at_least);
        }
    }

    /// One solve tells a load a column just stands from one that just buckles it.
    #[test]
    fn what_stands_is_told_from_what_does_not() {
        let (w, l) = (10.0, 120.0);
        let at = |i: u32| [w * (i & 1) as f64, w * (i >> 1 & 1) as f64, l * (i >> 2) as f64];
        let sides: [[u32; 4]; 6] = [[0, 2, 3, 1], [4, 5, 7, 6], [0, 1, 5, 4], [2, 6, 7, 3], [0, 4, 6, 2], [1, 3, 7, 5]];
        let triangles: Vec<[u32; 3]> = sides.iter().flat_map(|s| [[s[0], s[1], s[2]], [s[0], s[2], s[3]]]).collect();
        let options = FeaOptions { size: Some(3.0), adaptive: false, ..Default::default() };
        let p = FeaProblem { vertices: (0..8).map(at).collect(), triangles, material: Elastic::isotropic(2300.0, 0.35, 1240.0), supports: vec![Support::fixed("foot", vec![0, 1])], loads: vec![Load::force("press", vec![2, 3], [0.3, 0.0, -10.0])], options };
        let size = SizeGrid::uniform([0.0; 3], [w, w, l], 3.0, 40);
        let Ok(mut s) = fea::solve_on(&p, &size, None, None, 200_000, None) else { panic!("not solved") };
        let factor = once(&p, &BucklingOptions::default()).unwrap().factors[0];
        // (By steps, not by a factor.)
        s.model.worth = 0.0;
        s.model.equations = Default::default();
        let u: Vec<P3> = by_node(&s.u);
        let kg = geometric_stiffness(&s.model, &fea::element_stresses(&s.model.mesh, &s.model.d, &u, 2));
        let k = s.model.system();
        assert!(!k.direct());
        let mut push: Vec<f64> = (0..s.u.len()).map(|i| ((i * 2654435761) % 1999) as f64 / 1999.0 - 0.5).collect();
        project(&s.model.proj, &mut push);
        for (times, stands) in [(0.5, true), (0.98, true), (1.02, false), (3.0, false), (40.0, false)] {
            let got = k.stands(&push, &|each, x, y| pressed(&kg, times * factor, each, x, y), None, &sparse::CgOptions { tol: SHOWN, max_iter: 3000, deadline: None, threads: 2 });
            assert_eq!(got, Some(stands), "at {times} of what buckles it");
        }
    }
}
