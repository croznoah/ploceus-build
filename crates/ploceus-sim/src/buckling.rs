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

use crate::fea::{self, FeaError, FeaProblem, FeaResult, GAUSS11, Peak, TET10_EDGES, bary_gradients, shape_gradients, stress_at_bary};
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
}

impl Default for BucklingOptions {
    fn default() -> Self {
        BucklingOptions { modes: 1, max_steps: 60, tolerance: 1e-4, budget: None }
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
    /// The static solution the stresses came from.
    pub static_result: FeaResult,
    /// The lowest factor met the tolerance.
    pub converged: bool,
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

/// Geometric stiffness from element stresses: K_G[a, b] = (grad N_a . sigma . grad N_b) I.
fn geometric_stiffness(model: &fea::Model, es: &[[[f64; 6]; 4]]) -> BlockCsr {
    let mesh = &model.mesh;
    let mut kg = fea::assemble(mesh, model.threads, |e| {
        let p = mesh.corner_points(e);
        let (gl, vol) = bary_gradients(&p);
        // (The stress is the walls'; infill carries as much less as it is softer.)
        let vol = vol * mesh.printed.as_ref().map_or(1.0, |p| p.mean_stiffness(e));
        let mut k = Box::new([[0.0; 9]; 100]);
        let mut s = [[0.0; 10]; 10];
        for (l, w) in GAUSS11.iter() {
            let g = shape_gradients(&gl, *l);
            let st = stress_at_bary(&es[e], *l);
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
                    s[a][b] += w * vol * (g[a][0] * sg[b][0] + g[a][1] * sg[b][1] + g[a][2] * sg[b][2]);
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
    });
    kg.project_scaled(&model.proj, 0.0);
    kg
}

/// Linear buckling analysis. See the module docs.
pub fn buckling(problem: &FeaProblem, opts: &BucklingOptions) -> Result<BucklingResult, FeaError> {
    let start = Instant::now();
    let budget = opts.budget.unwrap_or(problem.options.budget * 4);
    let deadline = start + budget;
    let (lo, hi) = fea::bbox(&problem.vertices);
    let volume = crate::tetmesh::enclosed_volume(&problem.vertices, &problem.triangles).abs();
    let h0 = problem.options.size.unwrap_or_else(|| fea::auto_size(volume, problem.options.initial_tets));
    let longest = (hi[0] - lo[0]).max(hi[1] - lo[1]).max(hi[2] - lo[2]);
    let size = SizeGrid::uniform(lo, hi, h0, ((longest / (h0 * 0.5)).ceil() as usize).clamp(4, 96));
    // static run on one mesh (no refinement: buckling is a global property)
    let mut sp = problem.clone();
    // (the geometric stiffness is for straight-sided elements)
    sp.options.surface = None;
    sp.options.adaptive = false;
    sp.options.size = Some(h0);
    sp.options.budget = budget / 3;
    let static_result = fea::solve(&sp)?;
    // the same size field gives the same mesh (the mesher is deterministic): rebuild the
    // model for its matrices and reuse the static stresses
    let (mut model, _) = fea::build_model(&sp, &size, Some(deadline), sp.options.max_tets, false)?;
    // (Solved for one step after another.)
    model.worth = crate::multigrid::worth::OFTEN;
    let n = model.mesh.nodes.len();
    let same_mesh = model.mesh.nodes == static_result.mesh.nodes && model.mesh.tets == static_result.mesh.tets;
    let (u, es) = if same_mesh {
        let u: Vec<f64> = static_result.displacement.iter().flat_map(|d| d.iter().copied()).collect();
        (u, static_result.elem_stress.clone())
    } else {
        let mut u = vec![0.0; 3 * n];
        let rep = fea::solve_system(&model, &model.f, &mut u, problem.options.solver_tolerance, Some(deadline));
        if rep.timed_out && !rep.converged {
            return Err(FeaError::OutOfTime { stage: "solving for the buckling load's stresses".into(), budget, used: None });
        }
        let up: Vec<P3> = (0..n).map(|i| [u[3 * i], u[3 * i + 1], u[3 * i + 2]]).collect();
        let es = fea::element_stresses(&model.mesh, &model.d, &up, model.threads);
        (u, es)
    };
    let kg = geometric_stiffness(&model, &es);
    let dim = 3 * n;
    let threads = model.threads;
    let k = model.system();
    let mut notes = Vec::new();

    // -K_G x
    let neg_kg = |x: &[f64], y: &mut [f64]| {
        sparse::par_mul(&kg, x, y, threads);
        for v in y.iter_mut() {
            *v = -*v;
        }
    };
    let solve = |b: &[f64], x: &mut [f64]| -> sparse::CgReport {
        k.solve(b, x, &sparse::CgOptions { tol: 1e-9, max_iter: 2000, deadline: Some(deadline), threads }, false)
    };
    let kdot = |x: &[f64], kx: &mut [f64]| k.mul(x, kx);

    // start vector: the static displacement plus a little of everything, projected
    let most = norm_inf(&u).max(1e-12);
    let mut v: Vec<f64> = (0..dim).map(|i| u[i] + 1e-3 * (((i * 2654435761) % 1999) as f64 / 1999.0 - 0.5) * most).collect();
    project(&model.proj, &mut v);
    let mut kv = vec![0.0; dim];
    kdot(&v, &mut kv);
    let b0 = sparse::dot(&v, &kv).sqrt();
    if !(b0 > 0.0) {
        return Err(FeaError::NoLoads);
    }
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
    let mut timed_out = false;
    let mut at_least = None;
    for j in 0..opts.max_steps.min(dim) {
        neg_kg(&vs[j], &mut tmp);
        let a = sparse::dot(&vs[j], &tmp);
        w.iter_mut().for_each(|x| *x = 0.0);
        let rep = solve(&tmp, &mut w);
        // an inner solve cut short by the clock is not this step: stop unconverged (no factor)
        // rather than judge convergence on it
        if rep.timed_out && !rep.converged {
            timed_out = true;
            break;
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
        project(&model.proj, &mut w);
        alpha.push(a);
        let mut kw = vec![0.0; dim];
        kdot(&w, &mut kw);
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
        let pulls = vals.iter().copied().fold(0.0f64, f64::min).abs();
        let (mu, res) = ritz.first().map_or((0.0, b), |(mu, y)| (*mu, (b * y[m - 1]).abs()));
        if dim > BIG && m >= 8 && mu + 2.0 * res <= PULLED * pulls {
            at_least = Some(1.0 / (mu + 2.0 * res).max(1e-300));
            converged = true;
            break;
        }
        let breakdown = b <= 1e-12 * a.abs().max(1e-300);
        if (all_ok && m >= 2.min(dim)) || breakdown {
            converged = !ritz.is_empty() || breakdown;
            break;
        }
        if timed_out || Instant::now() > deadline {
            timed_out = true;
            break;
        }
        beta.push(b);
        w.iter_mut().for_each(|x| *x /= b);
        kw.iter_mut().for_each(|x| *x /= b);
        vs.push(std::mem::replace(&mut w, vec![0.0; dim]));
        kvs.push(kw);
    }
    if timed_out {
        // a factor from fewer Lanczos steps than the run needs would depend on machine load
        return Err(FeaError::OutOfTime { stage: format!("after {} Lanczos steps", alpha.len()), budget, used: None });
    }
    let factors: Vec<f64> = match at_least {
        Some(f) => {
            notes.push(PULLS.into());
            vec![f]
        }
        None => ritz.iter().map(|(mu, _)| 1.0 / mu).collect(),
    };
    // first mode shape
    let (mode_shape, mode_peak) = match ritz.first() {
        Some((_, y)) => {
            let mut phi = vec![0.0; dim];
            for (i, yi) in y.iter().enumerate() {
                for t in 0..dim {
                    phi[t] += yi * vs[i][t];
                }
            }
            let mut best = (0.0, 0usize);
            for i in 0..n {
                let d = norm([phi[3 * i], phi[3 * i + 1], phi[3 * i + 2]]);
                if d > best.0 {
                    best = (d, i);
                }
            }
            let sc = if best.0 > 0.0 { 1.0 / best.0 } else { 1.0 };
            let shape: Vec<P3> = (0..n).map(|i| [phi[3 * i] * sc, phi[3 * i + 1] * sc, phi[3 * i + 2] * sc]).collect();
            (shape, Some(Peak { value: 1.0, at: model.mesh.nodes[best.1] }))
        }
        None => (vec![[0.0; 3]; n], None),
    };
    if at_least.is_none() && factors.len() < want && !factors.is_empty() {
        notes.push(format!("note: only {} of {} buckling factors found", factors.len(), want));
    }
    let _ = TET10_EDGES;
    Ok(BucklingResult { factors, mode_shape, mode_peak, static_result, converged: converged && !timed_out, lanczos_steps: alpha.len(), notes, time: start.elapsed() })
}

fn norm_inf(x: &[f64]) -> f64 {
    x.iter().fold(0.0f64, |m, v| m.max(v.abs()))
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
