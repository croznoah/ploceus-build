//! Vibration: the frequencies a held part rings at, and how it moves at each.
//!
//! ```text
//! let r: ModalResult = modes(&problem, &ModalOptions::default())?;
//! r.modes[0].hz      // the lowest natural frequency
//! r.modes[0].shape   // how it moves there, per mesh node, its largest move 1
//! ```
//!
//! The problem is the same [`FeaProblem`] as a static run; only its loads do not count. Free
//! vibration is `K x = w^2 M x`, with the mass spread through the elements as their shapes say
//! (consistent). Lanczos on `K^-1 M` in the mass's inner product finds the slowest ones first, in
//! one solve a step. Weights the part carries go on the nodes of the faces they are on.

use crate::fea::{self, FeaError, FeaProblem, GAUSS11, shape_values};
use crate::sparse;
use crate::tetmesh::{MeshError, P3, SizeGrid, norm};
use std::time::{Duration, Instant};

#[derive(Clone, Debug)]
pub struct ModalOptions {
    /// How many to find, the slowest first.
    pub modes: usize,
    pub max_steps: usize,
    /// Relative accuracy wanted of the frequencies.
    pub tolerance: f64,
    /// Wall-clock budget. None: four times the problem's.
    pub budget: Option<Duration>,
    /// What the part carries: the triangles each weight sits on (none: spread over the ones near
    /// its point), and its mass, kg.
    pub carried: Vec<Carried>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Carried {
    pub on: CarriedOn,
    pub kg: f64,
    /// From the middle of what it sits on to its own, mm: it goes as that stretch of surface does,
    /// and swings as that turns.
    pub high: P3,
    /// How far out its weight lies: it is as six sixths of it, this far either way from its middle along
    /// each (a long bar across the end of a strip is slow to turn). All 0: a point.
    pub wide: [P3; 3],
}

/// Carried weights by the nodes they sit on.
#[derive(Clone, Debug, Default)]
pub(crate) struct Riding {
    /// Lying flat: so much on each node.
    flat: Vec<(u32, f64)>,
    /// Standing off: its mass, and how its middle goes with each node (`Σ B u`).
    off: Vec<(f64, Vec<(u32, [f64; 9])>)>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum CarriedOn {
    Triangles(Vec<u32>),
    Point(P3, f64),
    /// Round several points together, each as wide as this: what screws hold it by.
    Points(Vec<P3>, f64),
    /// All of the surface in this box: where something is glued on.
    Within(P3, P3),
}

impl Default for ModalOptions {
    fn default() -> Self {
        ModalOptions { modes: 6, max_steps: 80, tolerance: 1e-4, budget: None, carried: Vec::new() }
    }
}

/// One way the part rings.
#[derive(Clone, Debug)]
pub struct Mode {
    pub hz: f64,
    /// Per mesh node, its largest move 1.
    pub shape: Vec<P3>,
    /// The node that moves most, and where it is.
    pub peak: (usize, P3),
    /// How much of the mass moves with it when what holds the part shakes along x, y and z (0..1).
    pub share: P3,
}

#[derive(Clone, Debug)]
pub struct ModalResult {
    pub mesh: fea::QuadMesh,
    pub modes: Vec<Mode>,
    /// All that moves, kg.
    pub mass: f64,
    pub steps: usize,
    pub time: Duration,
    /// Time ran out before all that were asked for were found: these are the slowest.
    pub cut: bool,
}

/// The mean of `N_a N_b` over a straight quadratic tetrahedron.
fn overlaps() -> [[f64; 10]; 10] {
    let mut m = [[0.0; 10]; 10];
    for (l, w) in GAUSS11 {
        let n = shape_values(l);
        for a in 0..10 {
            for b in 0..10 {
                m[a][b] += w * n[a] * n[b];
            }
        }
    }
    m
}

/// The mass of a mesh: each element's (kg), and more on some nodes.
pub(crate) struct Mass<'a> {
    mesh: &'a fea::QuadMesh,
    overlaps: [[f64; 10]; 10],
    of: Vec<f64>,
    /// Of curved elements, their own instead (kg), and which each has (`u32::MAX`: none).
    round: (Vec<[[f64; 10]; 10]>, Vec<u32>),
    extra: Riding,
}

impl<'a> Mass<'a> {
    /// `density`: kg/m^3.
    pub fn new(mesh: &'a fea::QuadMesh, density: f64, extra: Riding) -> Mass<'a> {
        let per = |e: usize| 1e-9 * density * mesh.printed.as_ref().map_or(1.0, |p| p.weight(e));
        let of = (0..mesh.tets.len()).map(|e| mesh.shares(e).1.abs() * per(e)).collect();
        let mut round = (Vec::new(), vec![u32::MAX; mesh.tets.len()]);
        for e in 0..mesh.tets.len() {
            let Some(x) = mesh.round(e) else { continue };
            let mut m = [[0.0; 10]; 10];
            for (l, w) in GAUSS11 {
                let (n, v) = (shape_values(l), w * fea::iso_gradients(&x, l).1 / 6.0 * per(e));
                (0..100).for_each(|t| m[t / 10][t % 10] += v * n[t / 10] * n[t % 10]);
            }
            round.1[e] = round.0.len() as u32;
            round.0.push(m);
        }
        Mass { mesh, overlaps: overlaps(), of, round, extra }
    }
    pub fn total(&self) -> f64 {
        self.of.iter().sum::<f64>() + self.extra.flat.iter().map(|e| e.1).sum::<f64>() + self.extra.off.iter().map(|e| e.0).sum::<f64>()
    }
    /// `y = M x`.
    pub fn mul(&self, x: &[f64], y: &mut [f64]) {
        y.fill(0.0);
        for ((t, m), &own) in self.mesh.tets.iter().zip(&self.of).zip(&self.round.1) {
            let (by, m) = self.round.0.get(own as usize).map_or((&self.overlaps, *m), |o| (o, 1.0));
            let v: [P3; 10] = std::array::from_fn(|a| std::array::from_fn(|k| x[3 * t[a] as usize + k]));
            for a in 0..10 {
                let mut s = [0.0; 3];
                for b in 0..10 {
                    let w = by[a][b];
                    (0..3).for_each(|k| s[k] += w * v[b][k]);
                }
                (0..3).for_each(|k| y[3 * t[a] as usize + k] += m * s[k]);
            }
        }
        for &(v, m) in &self.extra.flat {
            (0..3).for_each(|k| y[3 * v as usize + k] += m * x[3 * v as usize + k]);
        }
        for (m, by) in &self.extra.off {
            let mut goes = [0.0; 3];
            for (v, b) in by {
                (0..9).for_each(|t| goes[t / 3] += b[t] * x[3 * *v as usize + t % 3]);
            }
            for (v, b) in by {
                (0..9).for_each(|t| y[3 * *v as usize + t % 3] += m * b[t] * goes[t / 3]);
            }
        }
    }
}

/// The faces no further than `r` from a point, or the nearest one.
fn round(areas: &[(f64, P3)], at: P3, r: f64) -> Vec<usize> {
    let far = |i: usize| norm(std::array::from_fn(|k| areas[i].1[k] - at[k]));
    let near = (0..areas.len()).min_by(|&a, &b| far(a).total_cmp(&far(b)));
    let r = near.map_or(r, |i| r.max(far(i) + 1e-9));
    (0..areas.len()).filter(|&i| far(i) <= r).collect()
}

/// How each carried weight falls on the nodes: by the area of the faces around them.
pub(crate) fn on_nodes(mesh: &fea::QuadMesh, carried: &[Carried]) -> Riding {
    let mut out: std::collections::BTreeMap<u32, f64> = Default::default();
    let mut off = Vec::new();
    let sixths = |c: &Carried| -> Vec<Carried> {
        if c.wide.iter().all(|w| norm(*w) == 0.0) {
            return vec![c.clone()];
        }
        let each = |w: &P3| [1.0, -1.0].map(|s| Carried { kg: c.kg / 6.0, high: std::array::from_fn(|k| c.high[k] + s * w[k]), wide: [[0.0; 3]; 3], ..c.clone() });
        c.wide.iter().flat_map(each).collect()
    };
    for c in &carried.iter().flat_map(sixths).collect::<Vec<_>>() {
        let areas: Vec<(f64, P3)> = mesh.boundary.iter().map(|f| { let (a, _, m) = fea::face_area_normal(f, &mesh.nodes); (a, m) }).collect();
        let faces: Vec<usize> = match &c.on {
            CarriedOn::Triangles(tris) => (0..areas.len()).filter(|&i| tris.contains(&mesh.boundary[i].source_tri)).collect(),
            CarriedOn::Point(at, r) => round(&areas, *at, *r),
            CarriedOn::Points(at, r) => {
                let mut all: Vec<usize> = at.iter().flat_map(|p| round(&areas, *p, *r)).collect();
                all.sort_unstable();
                all.dedup();
                all
            }
            CarriedOn::Within(lo, hi) => {
                let all: Vec<usize> = (0..areas.len()).filter(|&i| (0..3).all(|k| areas[i].1[k] >= lo[k] && areas[i].1[k] <= hi[k])).collect();
                if all.is_empty() { round(&areas, std::array::from_fn(|k| 0.5 * (lo[k] + hi[k])), 0.0) } else { all }
            }
        };
        let all: f64 = faces.iter().map(|&i| areas[i].0).sum();
        if norm(c.high) > 0.0 {
            let mut share: std::collections::BTreeMap<u32, f64> = Default::default();
            for i in faces {
                for &v in &mesh.boundary[i].v[3..] {
                    *share.entry(v).or_default() += areas[i].0 / all / 3.0;
                }
            }
            off.push((c.kg, off_by(&share.into_iter().collect::<Vec<_>>(), &mesh.nodes, c.high)));
            continue;
        }
        for i in faces {
            for &v in &mesh.boundary[i].v[3..] {
                *out.entry(v).or_default() += c.kg * areas[i].0 / all / 3.0;
            }
        }
    }
    Riding { flat: out.into_iter().collect(), off }
}

/// How a point `high` off the middle of some nodes goes with them, going and turning as they do on
/// the whole (by least squares, each by its share): for each node, `goes += B u`.
fn off_by(share: &[(u32, f64)], nodes: &[P3], high: P3) -> Vec<(u32, [f64; 9])> {
    let at = |v: u32| nodes[v as usize];
    let mid: P3 = std::array::from_fn(|k| share.iter().map(|&(v, a)| a * at(v)[k]).sum());
    let from = |v: u32| -> P3 { std::array::from_fn(|k| at(v)[k] - mid[k]) };
    let back = fea::inertia(share.iter().map(|&(v, a)| (from(v), a)));
    let cross = |d: P3| [0.0, -d[2], d[1], d[2], 0.0, -d[0], -d[1], d[0], 0.0];
    // They turn by `back Σ a d × u`, and the point goes by that turn times `high`.
    let arm = sparse::mat3_mul(&cross(high.map(|x| -x)), &back);
    share
        .iter()
        .map(|&(v, a)| {
            let m = sparse::mat3_mul(&arm, &cross(from(v)));
            (v, std::array::from_fn(|t| a * (if t % 4 == 0 { 1.0 } else { 0.0 } + m[t])))
        })
        .collect()
}

/// Ways of ringing as they are found: each one's `1 / w^2` (kg mm/N) and how it moves.
pub(crate) struct Ways {
    pub found: Vec<(f64, Vec<f64>)>,
    pub steps: usize,
    /// Time ran out before all that were asked for were found: these are the slowest.
    pub cut: bool,
}

/// The steps [`Ringing::ways`] has taken: each one's direction, that times the mass, and what ties
/// them to each other.
#[derive(Default)]
pub(crate) struct Steps {
    vs: Vec<Vec<f64>>,
    mvs: Vec<Vec<f64>>,
    alpha: Vec<f64>,
    beta: Vec<f64>,
}

impl Steps {
    pub fn bytes(&self) -> usize {
        self.vs.iter().chain(&self.mvs).map(|v| 8 * v.len()).sum()
    }
}

/// What rings: the mesh held as it is, and all that moves.
pub(crate) struct Ringing {
    pub model: fea::Model,
    pub size: SizeGrid,
    extra: Riding,
    density: f64,
    bare: bool,
    /// It was to be of one layer of elements, and is not.
    pub solid: bool,
}

impl Ringing {
    pub fn new(problem: &FeaProblem, carried: &[Carried], deadline: Instant) -> Result<Ringing, FeaError> {
        let (lo, hi) = fea::bbox(&problem.vertices);
        let volume = crate::tetmesh::enclosed_volume(&problem.vertices, &problem.triangles).abs();
        let h0 = problem.options.size.unwrap_or_else(|| fea::auto_size(volume, problem.options.initial_tets));
        let longest = (0..3).map(|k| hi[k] - lo[k]).fold(0.0, f64::max);
        let size = SizeGrid::uniform(lo, hi, h0, ((longest / (h0 * 0.5)).ceil() as usize).clamp(4, 96));
        let mut p = problem.clone();
        // (Loads: none of them change how it rings, and the heat's softening still counts.)
        p.options.grips = true;
        p.loads.retain(|l| matches!(l, fea::Load::Warmth(_)));
        if p.loads.is_empty() {
            p.loads.push(fea::Load::Gravity { g: [0.0, 0.0, -1.0] });
        }
        let mut solid = false;
        let (mut model, _) = match fea::build_model(&p, &size, Some(deadline), p.options.max_tets) {
            // (No sheet after all, as a tube with a lid on it: as the solid it is.)
            Err(FeaError::Mesh(MeshError::NotConforming { .. } | MeshError::Empty)) if p.options.layer.is_some() => {
                (p.options.layer, solid) = (None, true);
                fea::build_model(&p, &size, Some(deadline), p.options.max_tets)?
            }
            m => m?,
        };
        if fea::loose(&model) {
            return Err(FeaError::NotHeld { free: vec!["a piece of it is joined to nothing that is held".into()] });
        }
        let extra = on_nodes(&model.mesh, carried);
        // (Solved for one step after another.)
        model.worth = crate::multigrid::worth::OFTEN;
        Ok(Ringing { model, size, extra, density: problem.material.density, bare: carried.is_empty(), solid })
    }
    /// For CalculiX, where that is asked for (with nothing riding on it).
    pub fn written(&self, ways: &Ways) {
        if self.bare {
            let hz: Vec<f64> = ways.found.iter().take(6).map(|w| hertz(w.0)).collect();
            crate::calculix::write(crate::calculix::begin("ringing").as_ref(), &self.model, crate::calculix::Asked::Ringing(&hz, self.density));
        }
    }
    pub fn mass(&self) -> Mass<'_> {
        Mass::new(&self.model.mesh, self.density, self.extra.clone())
    }
    /// The slowest ways it rings: each one's `1 / w^2` (kg mm/N) and how it moves, `x M x` being
    /// 1 kg mm2; and the steps it took. At least `want` of them, and on until one is at `reach` Hz
    /// or there are `most`; when time runs out first, those it is already sure of (none: an error).
    /// `on`: the steps taken already, for fewer of the same.
    #[allow(clippy::too_many_arguments)]
    pub fn ways(&self, mass: &Mass, want: usize, most: usize, reach: f64, max_steps: usize, tolerance: f64, deadline: Instant, on: Option<Steps>) -> Result<(Ways, Steps), FeaError> {
        let start = Instant::now();
        let (model, budget) = (&self.model, deadline.saturating_duration_since(start));
        let dim = 3 * model.mesh.nodes.len();
        let mut found: Vec<(f64, Vec<f64>)> = Vec::new();
        let mut on = on.unwrap_or_else(|| {
            let mut v: Vec<f64> = (0..dim).map(|i| ((i * 2654435761) % 1999) as f64 / 1999.0 - 0.3).collect();
            sparse_project(&model.proj, &mut v);
            let mut mv = vec![0.0; dim];
            mass.mul(&v, &mut mv);
            let b = sparse::dot(&v, &mv).sqrt();
            v.iter_mut().chain(&mut mv).for_each(|x| *x /= b);
            Steps { vs: vec![v], mvs: vec![mv], ..Default::default() }
        });
        let (mut want, most) = (want.max(1), most.max(want).max(1));
        let (mut done, mut took) = (false, 0);
        // The slowest ways it is sure of so far, should time run out.
        let mut settled: Vec<(f64, Vec<f64>)> = Vec::new();
        for j in 0..max_steps.min(dim) {
            // (Unless whoever wanted fewer has taken it already.)
            if on.alpha.len() == j && !self.step(mass, &mut on, &[], deadline) {
                break;
            }
            let (m, a, b) = (j + 1, on.alpha[j], on.beta[j]);
            let (vals, vecs) = sparse::tridiag_eigen(&on.alpha[..m], &on.beta[..j]);
            let mut by: Vec<usize> = (0..m).filter(|&i| vals[i] > 0.0).collect();
            by.sort_by(|&x, &y| vals[y].total_cmp(&vals[x]));
            // (A frequency is off by half of what its square is; and by that error squared.)
            let sure = |i: usize| (b * vecs[i][m - 1]).abs() <= tolerance.sqrt() * 0.1 * vals[i];
            while want < most && by.len() >= want && by[..want].iter().all(|&i| sure(i)) && hertz(vals[by[want - 1]]) < reach {
                want += 1;
            }
            let all = by.len() >= want && by[..want].iter().all(|&i| sure(i));
            if all || b <= 1e-12 * a.abs().max(1e-300) {
                found = by.iter().take(want).map(|&i| (vals[i], vecs[i].clone())).collect();
                done = !found.is_empty();
                took = m;
                break;
            }
            settled = by.iter().take_while(|&&i| sure(i)).map(|&i| (vals[i], vecs[i].clone())).collect();
            took = m;
        }
        if !done {
            found = settled;
        }
        if found.is_empty() {
            return Err(FeaError::OutOfTime { stage: format!("after {} Lanczos steps", on.alpha.len()), budget, used: None });
        }
        let mut ways = crate::pool::map(found.len(), |k| (found[k].0, mixed(&found[k].1, &on.vs)));
        // One way it started from can have next to nothing of some way of ringing in it, and two that ring
        // nearly alike look like one. So once more from elsewhere, with all that was found left out: what is
        // slowest then has to be faster than all of that, or it was missed. (A rocker rang at 6,699 Hz between
        // two that were found, and nothing said so.)
        while done && took < dim {
            let known: Vec<(Vec<f64>, Vec<f64>)> = crate::pool::map(ways.len(), |k| {
                let mut mx = vec![0.0; dim];
                mass.mul(&ways[k].1, &mut mx);
                let by = 1.0 / sparse::dot(&ways[k].1, &mx).sqrt();
                (ways[k].1.iter().map(|x| by * x).collect(), mx.iter().map(|x| by * x).collect())
            });
            // (Smooth, as what rings slowly is: its like is in it, whatever way that goes.)
            let nodes = &model.mesh.nodes;
            let (lo, hi) = fea::bbox(nodes);
            let far = (0..3).map(|k| hi[k] - lo[k]).fold(1e-300, f64::max);
            let mut v: Vec<f64> = (0..dim)
                .map(|i| {
                    let (x, c) = (std::array::from_fn::<f64, 3, _>(|k| (nodes[i / 3][k] - lo[k]) / far - 0.5), i % 3 + 7 * ways.len());
                    let of = |t: usize| ((10 * c + t + 1) as u64 * 2654435761 % 1999) as f64 / 999.5 - 1.0;
                    [1.0, x[0], x[1], x[2], x[0] * x[1], x[1] * x[2], x[2] * x[0], x[0] * x[0], x[1] * x[1], x[2] * x[2]].iter().enumerate().map(|(t, y)| of(t) * y).sum()
                })
                .collect();
            sparse_project(&model.proj, &mut v);
            left_out(&mut v, &known);
            let mut mv = vec![0.0; dim];
            mass.mul(&v, &mut mv);
            let b = sparse::dot(&v, &mv).max(0.0).sqrt();
            if b <= 0.0 {
                break;
            }
            v.iter_mut().chain(&mut mv).for_each(|x| *x /= b);
            let mut anew = Steps { vs: vec![v], mvs: vec![mv], ..Default::default() };
            let mut next = None;
            for j in 0..max_steps.min(dim - ways.len()) {
                if !self.step(mass, &mut anew, &known, deadline) {
                    break;
                }
                let (vals, vecs) = sparse::tridiag_eigen(&anew.alpha, &anew.beta[..j]);
                let Some(top) = (0..=j).max_by(|&a, &b| vals[a].total_cmp(&vals[b])) else { break };
                if (anew.beta[j] * vecs[top][j]).abs() <= tolerance.sqrt() * 0.1 * vals[top] {
                    next = Some((vals[top], vecs[top].clone()));
                    break;
                }
            }
            took += anew.alpha.len();
            // (Time ran out: what was found may lack one.)
            let Some((mu, y)) = next else {
                done = Instant::now() <= deadline;
                break;
            };
            let last = ways.iter().map(|w| w.0).fold(f64::INFINITY, f64::min);
            if mu <= last * (1.0 + 1e-6) {
                break;
            }
            let at = ways.iter().position(|w| w.0 < mu).unwrap_or(ways.len());
            ways.insert(at, (mu, mixed(&y, &anew.vs)));
        }
        ways.truncate(want);
        Ok((Ways { found: ways, steps: took, cut: !done }, on))
    }

    /// One more Lanczos step, with `known` (each and what `M` makes of it) left out. False: time ran out.
    fn step(&self, mass: &Mass, on: &mut Steps, known: &[(Vec<f64>, Vec<f64>)], deadline: Instant) -> bool {
        let model = &self.model;
        let Steps { vs, mvs, alpha, beta } = on;
        let (j, dim) = (alpha.len(), 3 * model.mesh.nodes.len());
        let mut rhs = mvs[j].clone();
        sparse_project(&model.proj, &mut rhs);
        let mut w = vec![0.0; dim];
        // (A step this near to exact leaves a frequency right to five figures.)
        let rep = model.system().solve_often(&rhs, &mut w, &sparse::CgOptions { tol: 1e-5, max_iter: 2000, deadline: Some(deadline), threads: model.threads });
        if rep.timed_out && !rep.converged || Instant::now() > deadline {
            return false;
        }
        sparse_project(&model.proj, &mut w);
        alpha.push(sparse::dot(&w, &mvs[j]));
        for _ in 0..2 {
            left_out(&mut w, known);
            let hs = crate::pool::map(vs.len(), |i| sparse::dot(&w, &mvs[i]));
            // (Some rows at a time, each less one direction after another.)
            const ROWS: usize = 4096;
            let rows: Vec<std::sync::Mutex<&mut [f64]>> = w.chunks_mut(ROWS).map(std::sync::Mutex::new).collect();
            crate::pool::map(rows.len(), |k| {
                let mut w = rows[k].lock().unwrap_or_else(|e| e.into_inner());
                for (h, v) in hs.iter().zip(vs.iter()) {
                    w.iter_mut().zip(&v[k * ROWS..]).for_each(|(w, v)| *w -= h * v);
                }
            });
        }
        let mut mw = vec![0.0; dim];
        mass.mul(&w, &mut mw);
        let b = sparse::dot(&w, &mw).max(0.0).sqrt();
        beta.push(b);
        w.iter_mut().chain(&mut mw).for_each(|x| *x /= b.max(1e-300));
        vs.push(w);
        mvs.push(mw);
        true
    }
}

/// So much of each of `vs`.
fn mixed(much: &[f64], vs: &[Vec<f64>]) -> Vec<f64> {
    let mut x = vec![0.0; vs[0].len()];
    for (y, v) in much.iter().zip(vs) {
        x.iter_mut().zip(v).for_each(|(x, v)| *x += y * v);
    }
    x
}

/// What is left of `w` without each of `known`, that being given with what the mass makes of it.
fn left_out(w: &mut [f64], known: &[(Vec<f64>, Vec<f64>)]) {
    for (x, mx) in known {
        let h = sparse::dot(w, mx);
        w.iter_mut().zip(x).for_each(|(w, x)| *w -= h * x);
    }
}

/// K in N/mm, M in kg: `1 / w^2` in kg mm/N = 1e-3 s^2.
pub(crate) fn hertz(mu: f64) -> f64 {
    (1.0 / (1e-3 * mu)).sqrt() / std::f64::consts::TAU
}

/// The frequencies the part rings at, held as it is, the slowest first.
pub fn modes(problem: &FeaProblem, opts: &ModalOptions) -> Result<ModalResult, FeaError> {
    let start = Instant::now();
    let deadline = start + opts.budget.unwrap_or(problem.options.budget * 4);
    let r = Ringing::new(problem, &opts.carried, deadline)?;
    let mass = r.mass();
    let total = mass.total();
    if !(total > 0.0) {
        return Err(FeaError::NoLoads);
    }
    let (ways, _) = r.ways(&mass, opts.modes, opts.modes, 0.0, opts.max_steps, opts.tolerance, deadline, None)?;
    drop(mass);
    r.written(&ways);
    Ok(told(&r, &ways, start.elapsed()))
}

/// Ways of ringing as they are answered.
pub(crate) fn told(r: &Ringing, ways: &Ways, time: Duration) -> ModalResult {
    let mass = r.mass();
    let total = mass.total();
    let n = r.model.mesh.nodes.len();
    let modes = ways
        .found
        .iter()
        .map(|(mu, x)| {
            let mut mx = vec![0.0; 3 * n];
            mass.mul(x, &mut mx);
            let own = sparse::dot(x, &mx);
            let share = std::array::from_fn(|k| mx.iter().skip(k).step_by(3).sum::<f64>().powi(2) / (own * total));
            let mut shape: Vec<P3> = x.chunks_exact(3).map(|c| [c[0], c[1], c[2]]).collect();
            let at = (0..n).max_by(|&a, &b| norm(shape[a]).total_cmp(&norm(shape[b]))).unwrap_or(0);
            let by = 1.0 / norm(shape[at]).max(1e-300);
            shape.iter_mut().flatten().for_each(|x| *x *= by);
            Mode { hz: hertz(*mu), peak: (at, r.model.mesh.nodes[at]), shape, share }
        })
        .collect();
    ModalResult { modes, mass: total, steps: ways.steps, time, cut: ways.cut, mesh: r.model.mesh.clone() }
}

/// How far a part swings at a shaking of `hz`, of how far a still push as strong would move it: one
/// mode's share. `damping`: of critical (plastic: about 0.02 to 0.05).
pub fn amplification(hz: f64, own: f64, damping: f64) -> f64 {
    let r = hz / own;
    1.0 / ((1.0 - r * r).powi(2) + (2.0 * damping * r).powi(2)).sqrt()
}

pub(crate) fn sparse_project(proj: &[[f64; 9]], x: &mut [f64]) {
    for (p, x) in proj.iter().zip(x.chunks_exact_mut(3)) {
        if !sparse::is_identity(p) {
            let v = [x[0], x[1], x[2]];
            (0..3).for_each(|a| x[a] = p[3 * a] * v[0] + p[3 * a + 1] * v[1] + p[3 * a + 2] * v[2]);
        }
    }
}
