//! Shaking: how far a held part swings, and how hard that stresses it, when what holds it shakes
//! (a motor beside it, a truck ride) or something on it does (a wheel out of balance).
//!
//! ```text
//! let by = By::Speeds { hz: (45.0, 55.0), sway: Sway::Distance(0.2) };       // or By::Random(..)
//! let r = shake(&problem, &ShakeOptions { by, damping: 0.02, ..Default::default() })?;
//! r.hz                                    // the speed that did it
//! Load::Pull(Pull { at: r.pull, .. })     // what a solve of the part at that moment is loaded with
//! ```
//!
//! The answer is a sum over the ways the part rings ([`crate::modal`]): each goes along with the
//! shaking by how near its own speed is. The ways not found, all of them faster, go along as they
//! would with a slow push: that share is one solve of its own, less what the found ones have of it.
//!
//! None of that needs a fine mesh, but the stress in a round does. So the answer is what pulls on the
//! part at its worst moment, and a plain solve ([`crate::fea::solve`]) of it says how strong it is.
//!
//! Shaking at one speed goes round and round, so each spot has its worst at its own moment: with the
//! stress `a cos + b sin`, von Mises squared is a form in `a` and `b`, and its most over the round is
//! the larger eigenvalue of `[aa ab; ab bb]`. Random shaking has a mean square instead: the sum of
//! the same forms over the independent swings it is made of (Segalman, SAND98-0260).

use crate::fea::{self, FeaError, FeaProblem, Load, QuadMesh, shape_values};
use crate::modal::{Carried, Ringing, Steps, Ways, hertz};
use crate::sparse;
use crate::tetmesh::{P3, norm};
use ploceus_geom::math::Math;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

/// Earth's pull, mm/s2.
pub const G: f64 = 9806.65;

#[derive(Clone, Debug)]
pub enum By {
    /// Back and forth at the worst speed from one to another, Hz (or at one: twice the same).
    Speeds { hz: (f64, f64), sway: Sway },
    /// All speeds at once: how strong at each, as points (Hz, g2/Hz) joined by straight lines on
    /// log scales.
    Random(Vec<(f64, f64)>),
}

impl By {
    /// The fastest it shakes, Hz.
    pub fn top(&self) -> f64 {
        match self {
            By::Speeds { hz, .. } => hz.0.max(hz.1),
            By::Random(p) => p.last().map_or(0.0, |p| p.0),
        }
    }
}

/// What shakes it at one speed, and how much each way.
#[derive(Clone, Debug)]
pub enum Sway {
    /// What holds it goes this far, mm.
    Distance(f64),
    /// What holds it speeds up by this, mm/s2.
    Acceleration(f64),
    /// These push and pull on it.
    Loads(Vec<Load>),
}

#[derive(Clone, Debug)]
pub struct ShakeOptions {
    pub by: By,
    /// The ways what holds it may shake; the worst is answered. (Not of [`Sway::Loads`].)
    pub along: Vec<P3>,
    /// How much of it the part swallows, of critical.
    pub damping: f64,
    pub carried: Vec<Carried>,
    pub budget: Option<Duration>,
}

impl Default for ShakeOptions {
    fn default() -> Self {
        ShakeOptions { by: By::Random(Vec::new()), along: vec![[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]], damping: 0.02, carried: Vec::new(), budget: None }
    }
}

#[derive(Clone)]
pub struct ShakeResult {
    /// What pulls on its mass, mm/s2, at the moment its most stressed spot is worst (random: at one
    /// as strong as the root mean square there), and how much of the [`Sway::Loads`] is on it then.
    pub pull: Arc<dyn Fn(P3) -> P3 + Send + Sync>,
    pub pushed: f64,
    /// The furthest any spot of it goes over the whole round, mm, from where it rests and against
    /// what holds it (random: the root mean square), and where.
    pub far: (f64, P3),
    /// The way that did it, and at what speed (random: how often a second it goes to and fro).
    pub along: Option<P3>,
    pub hz: f64,
    /// The speeds it rings at that were counted, Hz.
    pub rings: Vec<f64>,
    /// All that moves, kg.
    pub mass: f64,
    /// How far the spot that moves most goes at each speed, over a little more than was asked.
    pub curve: Vec<(f64, f64)>,
    pub time: Duration,
}

/// `s^T V t`: von Mises squared, of one stress with itself.
fn form(s: &[f64; 6], t: &[f64; 6]) -> f64 {
    let d = s[0] * t[0] + s[1] * t[1] + s[2] * t[2];
    let o = 0.5 * (s[0] * t[1] + s[1] * t[0] + s[1] * t[2] + s[2] * t[1] + s[2] * t[0] + s[0] * t[2]);
    d - o + 3.0 * (s[3] * t[3] + s[4] * t[4] + s[5] * t[5])
}

/// A speed's strength from the points of a [`By::Random`], g2/Hz.
fn strength(psd: &[(f64, f64)], hz: f64) -> f64 {
    let Some(w) = psd.windows(2).find(|w| hz >= w[0].0 && hz <= w[1].0) else { return 0.0 };
    let ((a, x), (b, y)) = (w[0], w[1]);
    if b <= a || x <= 0.0 || y <= 0.0 { x.max(y) } else { x * (y / x).dpowf((hz / a).dln() / (b / a).dln()) }
}

/// The root mean square of random shaking, g.
pub fn overall(psd: &[(f64, f64)]) -> f64 {
    let (Some(a), Some(b)) = (psd.first(), psd.last()) else { return 0.0 };
    let n = 4000;
    let at = |i: usize| a.0 * (b.0 / a.0).dpowf(i as f64 / n as f64);
    (0..n).map(|i| 0.5 * (at(i + 1) - at(i)) * (strength(psd, at(i).max(a.0)) + strength(psd, at(i + 1).min(b.0)))).sum::<f64>().sqrt()
}

/// What each way of ringing does at a speed, for a push of one on it: `re + i im`, s2.
fn answers_to(own: f64, at: f64, damping: f64) -> (f64, f64) {
    let (w, o) = (own * std::f64::consts::TAU, at * std::f64::consts::TAU);
    let (re, im) = (w * w - o * o, 2.0 * damping * w * o);
    let d = re * re + im * im;
    (re / d, -im / d)
}

/// One way the shaking goes: how it catches each way of ringing, and all of it as a slow push.
struct Way {
    along: Option<P3>,
    /// Per way of ringing.
    catches: Vec<f64>,
}

/// The fields everything is a sum of, per node: the ways it rings, and for each [`Way`] what is left
/// of the slow push.
struct Fields<'a>(Vec<&'a Shape>);

/// Sums of fields that go on independently, or a quarter turn apart.
struct Swings(Vec<Vec<(usize, f64)>>);

impl Swings {
    fn stress(&self, f: &Fields, node: usize) -> Vec<[f64; 6]> {
        (0..self.0.len()).map(|k| self.stress_of(k, f, node)).collect()
    }
    #[inline(always)]
    fn stress_of(&self, swing: usize, f: &Fields, node: usize) -> [f64; 6] {
        let mut out = [0.0; 6];
        self.0[swing].iter().for_each(|&(k, x)| { let s = &f.0[k].1[node]; (0..6).for_each(|c| out[c] += x * s[c]) });
        out
    }
    fn moves(&self, f: &Fields, node: usize) -> Vec<P3> {
        self.0.iter().map(|s| { let mut out = [0.0; 3]; s.iter().for_each(|&(k, x)| (0..3).for_each(|c| out[c] += x * f.0[k].0[node][c])); out }).collect()
    }
}

/// The most of `a cos + b sin`, squared, from the products of `a` and `b`.
fn round(aa: f64, bb: f64, ab: f64) -> f64 {
    0.5 * (aa + bb) + (0.25 * (aa - bb).powi(2) + ab * ab).sqrt()
}

/// How a held part rings, worked out once for all that is asked of it.
pub struct Rung {
    problem: FeaProblem,
    r: Arc<Ringing>,
    mass: f64,
    ways: Ways,
    /// Where finding them stopped, for whoever needs more.
    on: Mutex<Option<Steps>>,
    /// It has all the ways that were to be looked for: more are not worth it.
    full: bool,
    time: Duration,
    /// The found ways, moving and stressed; and shaken along x, y and z: how each way of ringing
    /// catches that, and what is left of it as a slow push.
    rings: OnceLock<Shapes>,
    along: OnceLock<[(Vec<f64>, Shape); 3]>,
}

type Shape = (Vec<P3>, Vec<[f64; 6]>);
type Shapes = Vec<Shape>;

impl Rung {
    /// At least its six slowest ways, and on to `reach` Hz.
    pub fn new(problem: &FeaProblem, carried: &[Carried], reach: f64, budget: Duration) -> Result<Rung, FeaError> {
        let start = Instant::now();
        let deadline = start + budget;
        // (What pushes on it is put on the mesh it rings on, which is made without that: with its rims all the same.)
        let areas = problem.options.areas.clone().unwrap_or_else(|| fea::outlines(&[problem]));
        let mut problem = problem.clone();
        problem.options.areas = Some(areas);
        Rung::of(&problem, Arc::new(Ringing::new(&problem, carried, deadline)?), reach, start, deadline, None)
    }
    /// The same, on to `reach` Hz: from where this one stopped, to what it comes to from the start.
    pub fn further(&self, reach: f64, budget: Duration) -> Result<Rung, FeaError> {
        let start = Instant::now();
        let on = self.on.lock().unwrap_or_else(|e| e.into_inner()).take();
        Rung::of(&self.problem, self.r.clone(), reach, start, start + budget, on)
    }
    fn of(problem: &FeaProblem, r: Arc<Ringing>, reach: f64, start: Instant, deadline: Instant, on: Option<Steps>) -> Result<Rung, FeaError> {
        const MOST: usize = 30;
        let mass = r.mass();
        let total = mass.total();
        if !(total > 0.0) {
            return Err(FeaError::NoLoads);
        }
        let (ways, on) = r.ways(&mass, 6, MOST, reach, 140, 1e-4, deadline, on)?;
        drop(mass);
        r.written(&ways);
        let mut problem = problem.clone();
        if r.solid {
            problem.options.layer = None;
        }
        Ok(Rung { problem, mass: total, full: ways.found.len() >= MOST, time: start.elapsed(), rings: OnceLock::new(), along: OnceLock::new(), on: Mutex::new(Some(on)), ways, r })
    }
    /// About how much memory it takes: most of it the equations, solved for good, and the steps taken.
    pub fn bytes(&self) -> usize {
        let steps = self.on.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map_or(0, |s| s.bytes());
        let ways = self.ways.found.iter().map(|f| 8 * f.1.len()).sum::<usize>();
        // (Each way moved and stressed: what the nodes move by, and six stresses for each.)
        steps + 10 * ways + self.r.model.mesh.bytes() + self.r.model.equations.get().map_or(0, |s| s.bytes())
    }
    /// Whether it knows enough ways for shaking up to `top` Hz.
    pub fn covers(&self, top: f64) -> bool {
        self.full || self.ways.found.last().is_some_and(|f| hertz(f.0) >= REACH * top)
    }
    /// Whether time ran out before all the ways looked for were found.
    pub fn cut(&self) -> bool {
        self.ways.cut
    }
    /// How it rings, by itself: every way it knows.
    pub fn modes(&self) -> crate::modal::ModalResult {
        crate::modal::told(&self.r, &self.ways, self.time)
    }
    fn shape(&self, u: &[f64]) -> Shape {
        let u: Vec<P3> = u.chunks_exact(3).map(|c| [c[0], c[1], c[2]]).collect();
        let mesh = &self.r.model.mesh;
        let s = fea::recover(mesh, &fea::element_stresses(mesh, &self.r.model.d, &u, 1)).stress;
        (u, s)
    }
    fn rings(&self) -> &Shapes {
        self.rings.get_or_init(|| crate::pool::map(self.ways.found.len(), |k| self.shape(&self.ways.found[k].1)))
    }
    /// How each way it rings catches a push (`x f`, per mm/s2), and what is left of it.
    fn pushed(&self, f: &[f64], deadline: Instant) -> Result<(Vec<f64>, Shape), FeaError> {
        let model = &self.r.model;
        let catches: Vec<f64> = self.ways.found.iter().map(|w| sparse::dot(&w.1, f)).collect();
        let mut held: Vec<f64> = f.iter().map(|x| 1e-3 * x).collect();
        crate::modal::sparse_project(&model.proj, &mut held);
        let mut left = vec![0.0; f.len()];
        if !fea::solve_system(model, &held, &mut left, 1e-7, Some(deadline)).converged {
            return Err(FeaError::OutOfTime { stage: "solving for the slow part of it".into(), budget: self.time, used: None });
        }
        for (c, (mu, x)) in catches.iter().zip(&self.ways.found) {
            left.iter_mut().zip(x).for_each(|(l, x)| *l -= 1e-3 * mu * c * x);
        }
        Ok((catches, self.shape(&left)))
    }
    fn along(&self, deadline: Instant) -> Result<&[(Vec<f64>, Shape); 3], FeaError> {
        if self.along.get().is_none() {
            let mass = self.r.mass();
            let dim = 3 * self.r.model.mesh.nodes.len();
            let one = |k: usize| {
                // (Seen from what holds it, the part is pushed the other way.)
                let all: Vec<f64> = (0..dim).map(|i| if i % 3 == k { -1.0 } else { 0.0 }).collect();
                let mut f = vec![0.0; dim];
                mass.mul(&all, &mut f);
                self.pushed(&f, deadline)
            };
            let _ = self.along.set([one(0)?, one(1)?, one(2)?]);
        }
        Ok(self.along.get().expect("just set"))
    }
}

/// How far past the fastest shaking the ways it rings are counted one by one.
pub const REACH: f64 = 1.5;

pub fn shake(problem: &FeaProblem, opts: &ShakeOptions) -> Result<ShakeResult, FeaError> {
    let budget = opts.budget.unwrap_or(problem.options.budget * 4);
    shake_rung(&Rung::new(problem, &opts.carried, REACH * opts.by.top(), budget)?, opts)
}

/// As [`shake`], of a part whose ways of ringing are known (`carried` is what they were found with).
pub fn shake_rung(rung: &Rung, opts: &ShakeOptions) -> Result<ShakeResult, FeaError> {
    let start = Instant::now();
    let budget = opts.budget.unwrap_or(rung.problem.options.budget * 4);
    let deadline = start + budget;
    let late = |stage: &str| FeaError::OutOfTime { stage: stage.into(), budget, used: None };
    let (problem, r, found) = (&rung.problem, &rung.r, &rung.ways.found);
    let model = &r.model;
    let mesh = &model.mesh;
    let (n, dim) = (mesh.nodes.len(), 3 * mesh.nodes.len());
    let rings: Vec<f64> = found.iter().map(|f| hertz(f.0)).collect();

    // How each way it may be shaken catches each way it rings, and what is left of it.
    let (ways, left): (Vec<Way>, Vec<Shape>) = match &opts.by {
        By::Speeds { sway: Sway::Loads(l), .. } => {
            let p = FeaProblem { loads: l.clone(), ..problem.clone() };
            let f: Vec<f64> = fea::build_model(&p, &r.size, Some(deadline), p.options.max_tets)?.0.f.iter().map(|x| 1e3 * x).collect();
            if f.len() != 3 * r.model.mesh.nodes.len() {
                return Err(FeaError::Material("what pushes on it came out on another mesh than it rings on".into()));
            }
            let (catches, left) = rung.pushed(&f, deadline)?;
            (vec![Way { along: None, catches }], vec![left])
        }
        _ => {
            let xyz = rung.along(deadline)?;
            opts.along.iter().map(|a| {
                let sum = |of: &dyn Fn(usize) -> f64| (0..3).map(|k| a[k] * of(k)).sum::<f64>();
                let catches = (0..found.len()).map(|w| sum(&|k| xyz[k].0[w])).collect();
                let moves = (0..n).map(|i| std::array::from_fn(|c| sum(&|k| xyz[k].1.0[i][c]))).collect();
                let stress = (0..n).map(|i| std::array::from_fn(|c| sum(&|k| xyz[k].1.1[i][c]))).collect();
                (Way { along: Some(*a), catches }, (moves, stress))
            }).unzip()
        }
    };
    let fields = Fields(rung.rings().iter().chain(&left).collect());

    // Where it is judged: off sharp inside corners and the rims of clamps, where stress has no end.
    // (By how much stress each spot has in each way it rings, and in what is left.)
    let each: Vec<Vec<f64>> = fields.0.iter().map(|f| f.1.iter().map(|t| form(t, t).max(0.0).sqrt()).collect()).collect();
    let counts = fea::off_edges(model, problem, &each);
    let judged: Vec<usize> = (0..n).filter(|&i| counts[i]).collect();
    let judged = if judged.is_empty() { (0..n).collect() } else { judged };
    // How it moves at one speed, shaken one way.
    let at = |w: usize, hz: f64| -> Swings {
        let by = match &opts.by {
            By::Speeds { sway: Sway::Distance(x), .. } => x * (std::f64::consts::TAU * hz).powi(2),
            By::Speeds { sway: Sway::Acceleration(a), .. } => *a,
            _ => 1.0,
        };
        let each: Vec<(f64, f64)> = rings.iter().map(|own| answers_to(*own, hz, opts.damping)).collect();
        let part = |f: &dyn Fn(&(f64, f64)) -> f64| each.iter().zip(&ways[w].catches).enumerate().map(|(k, (e, c))| (k, by * c * f(e))).collect::<Vec<_>>();
        let mut re = part(&|e| e.0);
        re.push((rings.len() + w, by));
        Swings(vec![re, part(&|e| e.1)])
    };
    let sines = matches!(opts.by, By::Speeds { .. });
    let square = |s: &Swings, i: usize| -> f64 {
        if sines {
            let t = [s.stress_of(0, &fields, i), s.stress_of(1, &fields, i)];
            round(form(&t[0], &t[0]), form(&t[1], &t[1]), form(&t[0], &t[1]))
        } else {
            (0..s.0.len()).map(|k| { let t = s.stress_of(k, &fields, i); form(&t, &t) }).sum()
        }
    };
    let far = |s: &Swings, i: usize| -> f64 {
        let t = s.moves(&fields, i);
        let dot = |a: &P3, b: &P3| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
        if sines { round(dot(&t[0], &t[0]), dot(&t[1], &t[1]), dot(&t[0], &t[1])) } else { t.iter().map(|t| dot(t, t)).sum() }.max(0.0).sqrt()
    };
    // The spot under most stress, of those judged.
    let worst = |s: &Swings| judged.iter().map(|&i| (square(s, i), i)).fold((0.0, judged[0]), |a, b| if b.0 > a.0 { b } else { a });

    // (the most stressed spot's stress squared and where; the swings; which way; the speed)
    let mut tries: Vec<(usize, f64)> = Vec::new();
    if let By::Speeds { hz: (lo, hi), .. } = &opts.by {
        let (lo, hi) = (lo.min(*hi).max(1e-6), hi.max(*lo));
        let mut speeds = vec![lo, hi];
        speeds.extend((1..12).map(|i| lo * (hi / lo).dpowf(i as f64 / 12.0)));
        // (It is worst right by a speed it rings at.)
        for own in &rings {
            speeds.extend([1.0 - opts.damping, 1.0, 1.0 + opts.damping].map(|k| own * k).into_iter().filter(|x| *x >= lo && *x <= hi));
        }
        speeds.sort_by(f64::total_cmp);
        speeds.dedup();
        tries.extend((0..ways.len()).flat_map(|w| speeds.iter().map(move |&s| (w, s))));
    } else {
        tries.extend((0..ways.len()).map(|w| (w, 0.0)));
    }
    let made: Vec<(Swings, f64)> = match &opts.by {
        By::Speeds { .. } => tries.iter().map(|&(w, hz)| (at(w, hz), hz)).collect(),
        By::Random(psd) => tries.iter().map(|&(w, _)| random(psd, &rings, &ways[w].catches, rings.len() + w, opts.damping)).collect(),
    };
    let scores = crate::pool::map(made.len(), |k| worst(&made[k].0));
    if Instant::now() > deadline {
        return Err(late("finding the worst moment"));
    }
    let best = (0..made.len()).max_by(|&a, &b| scores[a].0.total_cmp(&scores[b].0)).unwrap_or(0);
    let ((swings, hz), way, spot) = (&made[best], tries[best].0, scores[best].1);

    let moved: Vec<f64> = crate::pool::runs(n, 512, |i| far(swings, i));
    let end = (0..n).max_by(|&a, &b| moved[a].total_cmp(&moved[b])).unwrap_or(0);
    // One moment that has all of it at that spot: the sum of the swings, each by how much it goes
    // with the worst of them there.
    let s = swings.stress(&fields, spot);
    let m = s.len();
    let (vals, vecs) = fea::sym_eigen(m, &(0..m * m).map(|i| form(&s[i / m], &s[i % m])).collect::<Vec<_>>());
    let scale = (scores[best].0 / vals[m - 1].max(1e-300)).sqrt();
    // What pulls on it then: a way it rings pulls by its speed squared; the slow push by itself,
    // less what those have of it.
    let mut pull = vec![0.0; dim];
    let mut slow = 0.0;
    for (share, s) in vecs[m - 1].iter().zip(&swings.0) {
        for &(k, x) in s {
            let by = scale * share * x;
            match found.get(k) {
                Some((mu, x)) => pull.iter_mut().zip(x).for_each(|(p, x)| *p += by * 1e3 / mu * x),
                None => slow += by,
            }
        }
    }
    for (c, (_, x)) in ways[way].catches.iter().zip(found) {
        pull.iter_mut().zip(x).for_each(|(p, x)| *p -= slow * c * x);
    }
    if let Some(a) = ways[way].along {
        pull.iter_mut().enumerate().for_each(|(i, p)| *p -= slow * a[i % 3]);
    }

    // How far it goes by speed, where it goes furthest.
    let mut curve = Vec::new();
    if let By::Speeds { hz: (a, b), .. } = &opts.by {
        let (a, b) = (0.4 * a.min(*b).min(rings[0]), 1.6 * b.max(*a));
        let mut speeds: Vec<f64> = (0..=160).map(|i| a * (b / a).dpowf(i as f64 / 160.0)).collect();
        speeds.extend(rings.iter().flat_map(|own| (-6..=6).map(move |k| own * (1.0 + 0.5 * k as f64 * opts.damping))).filter(|x| *x > a && *x < b));
        speeds.sort_by(f64::total_cmp);
        curve = speeds.into_iter().map(|s| (s, far(&at(way, s), end))).collect();
    }
    let pull = Anywhere::new(mesh, pull.chunks_exact(3).map(|c| [c[0], c[1], c[2]]).collect());
    Ok(ShakeResult {
        pull: Arc::new(move |p| pull.at(p)),
        pushed: if ways[way].along.is_none() { slow } else { 0.0 },
        far: (moved[end], mesh.nodes[end]),
        along: ways[way].along,
        hz: *hz,
        rings,
        mass: rung.mass,
        curve,
        time: start.elapsed(),
    })
}

/// Random shaking as independent swings, each a sum of fields, and how often a second it goes to
/// and fro. `slow`: the field of what is left of the slow push.
fn random(psd: &[(f64, f64)], rings: &[f64], catches: &[f64], slow: usize, damping: f64) -> (Swings, f64) {
    let (lo, hi) = (psd[0].0, psd[psd.len() - 1].0);
    let mut at: Vec<f64> = (0..=600).map(|i| lo * (hi / lo).dpowf(i as f64 / 600.0)).chain(psd.iter().map(|p| p.0)).collect();
    // (A way it rings answers to a narrow band about its own speed.)
    at.extend(rings.iter().flat_map(|own| (-60..=60).map(move |k| own * (1.0 + 0.2 * k as f64 * damping))).filter(|x| *x > lo && *x < hi));
    at.sort_by(f64::total_cmp);
    at.dedup();
    let m = rings.len() + 1;
    let mut c = vec![0.0; m * m];
    let mut last: Option<(f64, Vec<f64>)> = None;
    let mut fast = vec![0.0; m * m];
    for f in at {
        let s = strength(psd, f) * G * G;
        let mut z: Vec<(f64, f64)> = rings.iter().zip(catches).map(|(own, c)| { let e = answers_to(*own, f, damping); (c * e.0, c * e.1) }).collect();
        z.push((1.0, 0.0));
        let now: Vec<f64> = (0..m * m).map(|i| { let (a, b) = (z[i / m], z[i % m]); s * (a.0 * b.0 + a.1 * b.1) }).collect();
        if let Some((g, before)) = &last {
            for i in 0..m * m {
                c[i] += 0.5 * (f - g) * (now[i] + before[i]);
                fast[i] += 0.5 * (f - g) * (now[i] * f * f + before[i] * g * g);
            }
        }
        last = Some((f, now));
    }
    // (Scaled first: the slow push is in other units than the rest.)
    let size: Vec<f64> = (0..m).map(|i| c[i * m + i].max(1e-300).sqrt()).collect();
    let even: Vec<f64> = (0..m * m).map(|i| c[i] / (size[i / m] * size[i % m])).collect();
    let (vals, vecs) = fea::sym_eigen(m, &even);
    let swings = vals.iter().zip(&vecs).filter(|(v, _)| **v > 1e-9 * m as f64).map(|(v, x)| (0..m).map(|k| (if k + 1 == m { slow } else { k }, v.sqrt() * x[k] * size[k])).collect()).collect();
    // How often: of the ways it rings, by what each does (the slow push hardly counts).
    let (a, b) = (0..m - 1).map(|i| i * m + i).fold((0.0, 0.0), |s, i| (s.0 + c[i], s.1 + fast[i]));
    (Swings(swings), if a > 0.0 { (b / a).sqrt() } else { 0.0 })
}

/// Something known at each node of a mesh, anywhere in the part.
struct Anywhere {
    tets: Vec<([P3; 4], [u32; 10])>,
    values: Vec<P3>,
    lo: P3,
    cell: f64,
    dims: [usize; 3],
    /// The elements over each cell of a grid.
    over: Vec<Vec<u32>>,
}

impl Anywhere {
    fn new(mesh: &QuadMesh, values: Vec<P3>) -> Anywhere {
        let (lo, hi) = fea::bbox(&mesh.nodes);
        let box_ = (0..3).map(|k| (hi[k] - lo[k]).max(1e-3)).product::<f64>();
        let cell = (box_ / mesh.tets.len().max(1) as f64).dcbrt().max(1e-3);
        let dims: [usize; 3] = std::array::from_fn(|k| ((hi[k] - lo[k]) / cell) as usize + 1);
        let tets: Vec<([P3; 4], [u32; 10])> = mesh.tets.iter().enumerate().map(|(e, t)| (mesh.corner_points(e), *t)).collect();
        let mut out = Anywhere { tets, values, lo, cell, dims, over: vec![Vec::new(); dims[0] * dims[1] * dims[2]] };
        for e in 0..out.tets.len() {
            let c = out.tets[e].0;
            let of = |f: fn(f64, f64) -> f64| -> P3 { std::array::from_fn(|k| c[1..].iter().fold(c[0][k], |a, p| f(a, p[k]))) };
            let (a, b) = (out.cell_of(of(f64::min)), out.cell_of(of(f64::max)));
            for x in a[0]..=b[0] {
                for y in a[1]..=b[1] {
                    for z in a[2]..=b[2] {
                        let i = out.index([x, y, z]);
                        out.over[i].push(e as u32);
                    }
                }
            }
        }
        out
    }
    fn cell_of(&self, p: P3) -> [usize; 3] {
        std::array::from_fn(|k| (((p[k] - self.lo[k]) / self.cell).max(0.0) as usize).min(self.dims[k] - 1))
    }
    fn index(&self, c: [usize; 3]) -> usize {
        (c[2] * self.dims[1] + c[1]) * self.dims[0] + c[0]
    }
    /// (Just outside, as by a round face this mesh is flat across: of the nearest element about.)
    fn at(&self, p: P3) -> P3 {
        let c = self.cell_of(p);
        let mut best: Option<(f64, u32, [f64; 4])> = None;
        for reach in 0..self.dims.iter().copied().max().unwrap_or(1) {
            let from = c.map(|x| x.saturating_sub(reach));
            let to: [usize; 3] = std::array::from_fn(|k| (c[k] + reach).min(self.dims[k] - 1));
            for x in from[0]..=to[0] {
                for y in from[1]..=to[1] {
                    for z in from[2]..=to[2] {
                        for &e in &self.over[self.index([x, y, z])] {
                            let t = &self.tets[e as usize].0;
                            let (g, _) = fea::bary_gradients(t);
                            let d: P3 = std::array::from_fn(|k| p[k] - t[0][k]);
                            let mut l = [0.0; 4];
                            (1..4).for_each(|i| l[i] = g[i][0] * d[0] + g[i][1] * d[1] + g[i][2] * d[2]);
                            l[0] = 1.0 - l[1] - l[2] - l[3];
                            // How far outside, mm: a face's gradient is one over its height.
                            let out = l.iter().zip(&g).map(|(l, g)| -l / norm(*g).max(1e-12)).fold(f64::NEG_INFINITY, f64::max);
                            if best.is_none_or(|b| out < b.0) {
                                best = Some((out, e, l));
                            }
                        }
                    }
                }
            }
            if best.is_some_and(|b| b.0 <= reach as f64 * self.cell) {
                break;
            }
        }
        let Some((_, e, l)) = best else { return [0.0; 3] };
        // (Kept to the element: past it, what it says runs away.)
        let l = l.map(|x| x.max(0.0));
        let all: f64 = l.iter().sum();
        let n = shape_values(l.map(|x| x / all));
        let mut out = [0.0; 3];
        for (n, v) in n.iter().zip(&self.tets[e as usize].1) {
            (0..3).for_each(|k| out[k] += n * self.values[*v as usize][k]);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A piece that nothing holds is said to be loose, not given a frequency.
    #[test]
    fn a_loose_piece_does_not_ring() {
        let (mut vertices, mut triangles) = crate::tetmesh::box_surface([0.0; 3], [60.0, 12.0, 4.0]);
        let end: Vec<u32> = (0..triangles.len() as u32).filter(|&t| triangles[t as usize].iter().all(|&v| vertices[v as usize][0] < 1e-9)).collect();
        let (more, t) = crate::tetmesh::box_surface([0.0, 0.0, 5.0], [60.0, 12.0, 9.0]);
        let n = vertices.len() as u32;
        vertices.extend(more);
        triangles.extend(t.iter().map(|t| t.map(|i| i + n)));
        let mut problem = FeaProblem {
            vertices,
            triangles,
            material: crate::fea::Elastic::isotropic(2100.0, 0.35, 1.24e3),
            supports: vec![crate::fea::Support::fixed("end", end.clone())],
            loads: Vec::new(),
            options: crate::fea::FeaOptions { initial_tets: 600, ..Default::default() },
        };
        let r = Rung::new(&problem, &[], 10.0, Duration::from_secs(60));
        assert!(matches!(r, Err(FeaError::NotHeld { .. })));
        // Held as well, both ring.
        let half = problem.triangles.len() as u32 / 2;
        problem.supports.push(crate::fea::Support::fixed("other end", end.iter().map(|t| t + half).collect()));
        assert!(Rung::new(&problem, &[], 10.0, Duration::from_secs(60)).is_ok());
    }

    /// Going on from where it stopped finds what looking from the start does, to the last bit.
    #[test]
    fn going_on_is_as_from_the_start() {
        let (vertices, triangles) = crate::tetmesh::box_surface([0.0; 3], [60.0, 12.0, 4.0]);
        let end: Vec<u32> = (0..triangles.len() as u32).filter(|&t| triangles[t as usize].iter().all(|&v| vertices[v as usize][0] < 1e-9)).collect();
        let problem = FeaProblem {
            vertices,
            triangles,
            material: crate::fea::Elastic::isotropic(2100.0, 0.35, 1.24e3),
            supports: vec![crate::fea::Support::fixed("end", end)],
            loads: Vec::new(),
            options: crate::fea::FeaOptions { initial_tets: 600, ..Default::default() },
        };
        let time = Duration::from_secs(60);
        let bits = |r: &Rung| r.ways.found.iter().map(|(f, x)| (f.to_bits(), x.iter().map(|v| v.to_bits()).collect::<Vec<u64>>())).collect::<Vec<_>>();
        let short = Rung::new(&problem, &[], 10.0, time).unwrap();
        let far = 1.5 * hertz(short.ways.found.last().unwrap().0);
        let (on, whole) = (short.further(far, time).unwrap(), Rung::new(&problem, &[], far, time).unwrap());
        assert!(on.ways.found.len() > short.ways.found.len());
        assert!(bits(&on) == bits(&whole));
    }
}
