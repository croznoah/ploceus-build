//! Coarse CFD of the air inside an enclosure: potential flow on a voxel grid of the air region,
//! with the openings' flows set by the same orifice and fan laws as the network model.
//!
//! The air inside is ideal (inviscid, irrotational) flow: a velocity potential φ with ∇²φ = 0
//! in the air cells, no flow through walls, and each opening's flow spread evenly over the cell
//! faces it opens onto. Steady potential flow has one Bernoulli constant, so the enclosure has
//! one total pressure `p0` (less the weight of its air with height, the chimney effect). Each
//! opening then obeys its law between the room and the static pressure just inside it, which is
//! `p0` less the dynamic pressure of the air approaching it (`½ρ|u|²`, read off the solved field
//! two cells in): an orifice `Q = Cd·A·√(2Δp/ρ)`, a fan by its curve. Iterate: flows → field →
//! approach speeds → flows. With the approach speeds zero this is exactly the one-node network,
//! which a simple box reproduces (the test); where the field matters (a vent the flow must turn
//! to reach) the split moves. Reported: each opening's flow, the speed field, and the dead
//! zones (air moving under a tenth of the mean speed), with the biggest one's place.
//!
//! What it is not: no jets, swirl, recirculation or viscosity (potential flow), one temperature
//! for the air inside. Units: mm, m³/h, Pa, m/s.

use crate::airflow::{self, BranchKind, air_density};
use std::time::{Duration, Instant};

/// A voxel grid of the air region: cell `c` at (i, j, k) = (c % nx, (c / nx) % ny, c / (nx ny)).
#[derive(Clone, Debug)]
pub struct AirGrid {
    pub n: [usize; 3],
    /// Corner of cell (0, 0, 0), mm.
    pub lo: [f64; 3],
    pub cell: f64,
    /// Whether each cell is air inside the enclosure.
    pub air: Vec<bool>,
}

impl AirGrid {
    pub fn centre(&self, c: usize) -> [f64; 3] {
        let (i, j, k) = (c % self.n[0], (c / self.n[0]) % self.n[1], c / (self.n[0] * self.n[1]));
        [self.lo[0] + (i as f64 + 0.5) * self.cell, self.lo[1] + (j as f64 + 0.5) * self.cell, self.lo[2] + (k as f64 + 0.5) * self.cell]
    }
    fn neighbours(&self, c: usize) -> [Option<usize>; 6] {
        let [nx, ny, nz] = self.n;
        let (i, j, k) = (c % nx, (c / nx) % ny, c / (nx * ny));
        [
            (i > 0).then(|| c - 1),
            (i + 1 < nx).then(|| c + 1),
            (j > 0).then(|| c - nx),
            (j + 1 < ny).then(|| c + nx),
            (k > 0).then(|| c - nx * ny),
            (k + 1 < nz).then(|| c + nx * ny),
        ]
    }
}

#[derive(Clone, Debug)]
pub enum OpeningKind {
    /// A hole to the room: open area (mm²) and discharge coefficient.
    Vent { area_mm2: f64, cd: f64 },
    /// A fan: its curve (m³/h, Pa); blowing in or out.
    Fan { curve: Vec<(f64, f64)>, blows_in: bool },
}

#[derive(Clone, Debug)]
pub struct Opening {
    pub name: String,
    pub kind: OpeningKind,
    /// The air cells it opens onto (the flow enters or leaves through them).
    pub cells: Vec<usize>,
    /// Height of its middle (mm), for the chimney effect.
    pub z_mm: f64,
}

#[derive(Clone, Debug)]
pub struct CfdSettings {
    pub room_c: f64,
    pub inside_c: f64,
    pub budget: Duration,
    /// Dead air: slower than this share of the mean speed.
    pub dead_share: f64,
}

impl Default for CfdSettings {
    fn default() -> Self {
        CfdSettings { room_c: 20.0, inside_c: 20.0, budget: Duration::from_millis(1500), dead_share: 0.1 }
    }
}

#[derive(Clone, Debug)]
pub struct CfdResult {
    /// Each opening's flow (m³/h, + into the enclosure).
    pub flows: Vec<(String, f64)>,
    /// The same openings as the one-node network gives them (no approach speeds).
    pub network: Vec<(String, f64)>,
    /// Speed per air cell (m/s; 0 for cells that are not air).
    pub speed: Vec<f64>,
    pub mean_speed: f64,
    /// Share of the air volume moving under `dead_share` of the mean speed.
    pub dead_share: f64,
    /// The biggest dead region: its volume (ml) and middle (mm).
    pub dead_zone: Option<(f64, [f64; 3])>,
    pub iterations: usize,
    pub converged: bool,
    pub budget_hit: bool,
    pub elapsed: Duration,
}

/// The openings' flows for a total pressure `p0` (Pa, at height 0) and approach dynamic
/// pressures `q` (Pa): + into the enclosure.
fn flows_at(op: &[Opening], p0: f64, q: &[f64], rho_in: f64, rho_room: f64) -> Vec<f64> {
    op.iter()
        .zip(q)
        .map(|(o, &qa)| {
            let z = o.z_mm * 1e-3;
            // Static pressure just inside, against the room's at that height.
            let inside = p0 - rho_in * airflow::G * z - qa;
            let room = -rho_room * airflow::G * z;
            let dp = room - inside; // > 0 pushes air in
            match &o.kind {
                OpeningKind::Vent { area_mm2, cd } => {
                    let a = cd * area_mm2 * 1e-6;
                    let rho = if dp > 0.0 { rho_room } else { rho_in };
                    dp.signum() * a * (2.0 * dp.abs() / rho).sqrt() * 3600.0
                }
                OpeningKind::Fan { curve, blows_in } => {
                    // The fan lifts air from its suction side to its outlet by its curve.
                    let lift = if *blows_in { -dp } else { dp };
                    let q = fan_flow(curve, lift);
                    if *blows_in { q } else { -q }
                }
            }
        })
        .collect()
}

/// A fan's flow (m³/h) against a pressure rise (Pa), from its curve (pressure falling with flow).
fn fan_flow(curve: &[(f64, f64)], rise: f64) -> f64 {
    if rise >= curve[0].1 {
        return curve[0].0;
    }
    for w in curve.windows(2) {
        if rise >= w[1].1 {
            let t = (w[0].1 - rise) / (w[0].1 - w[1].1).max(1e-12);
            return w[0].0 + t * (w[1].0 - w[0].0);
        }
    }
    let (a, b) = (curve[curve.len() - 2], curve[curve.len() - 1]);
    let slope = (b.1 - a.1) / (b.0 - a.0);
    b.0 + (rise - b.1) / slope.min(-1e-9)
}

/// The total pressure that balances the flows (bisection: the net inflow falls as p0 rises).
fn balance(op: &[Opening], q: &[f64], rho_in: f64, rho_room: f64) -> (f64, Vec<f64>) {
    let net = |p0: f64| flows_at(op, p0, q, rho_in, rho_room).iter().sum::<f64>();
    let (mut lo, mut hi) = (-1.0, 1.0);
    while net(lo) < 0.0 && lo > -1e6 {
        lo *= 2.0;
    }
    while net(hi) > 0.0 && hi < 1e6 {
        hi *= 2.0;
    }
    for _ in 0..200 {
        let m = 0.5 * (lo + hi);
        if net(m) > 0.0 { lo = m } else { hi = m }
    }
    let p0 = 0.5 * (lo + hi);
    (p0, flows_at(op, p0, q, rho_in, rho_room))
}

/// Solve the potential for the given opening flows (m³/h): returns per-cell velocity (m/s), or
/// `None` when `deadline` passed first.
fn field(g: &AirGrid, idx: &[Option<usize>], cells: &[usize], op: &[Opening], q: &[f64], phi: &mut Vec<f64>, deadline: Instant) -> Option<Vec<[f64; 3]>> {
    let n = cells.len();
    // Source per cell: each opening's flow spread over its cells (mm³/s).
    let mut b = vec![0.0; n];
    for (o, &f) in op.iter().zip(q) {
        let per = f / 3600.0 * 1e9 / o.cells.len().max(1) as f64;
        for &c in &o.cells {
            if let Some(i) = idx[c] {
                b[i] += per;
            }
        }
    }
    // Graph Laplacian with unit face conductance times the cell size (flux = h (φa − φb), mm³/s
    // with φ in mm²/s): A φ = b, singular (one free constant): CG on the mean-free part.
    let h = g.cell;
    let nb: Vec<Vec<usize>> = cells.iter().map(|&c| g.neighbours(c).into_iter().flatten().filter_map(|d| idx[d]).collect()).collect();
    let apply = |x: &[f64], y: &mut [f64]| {
        for i in 0..n {
            let mut s = 0.0;
            for &k in &nb[i] {
                s += x[i] - x[k];
            }
            y[i] = h * s;
        }
    };
    let mean = b.iter().sum::<f64>() / n as f64;
    for v in b.iter_mut() {
        *v -= mean;
    }
    phi.resize(n, 0.0);
    let mut r = vec![0.0; n];
    let mut ap = vec![0.0; n];
    apply(phi, &mut ap);
    for i in 0..n {
        r[i] = b[i] - ap[i];
    }
    let diag: Vec<f64> = nb.iter().map(|x| h * x.len().max(1) as f64).collect();
    let mut z: Vec<f64> = (0..n).map(|i| r[i] / diag[i]).collect();
    let mut p = z.clone();
    let mut rz: f64 = r.iter().zip(&z).map(|(a, b)| a * b).sum();
    let bn = b.iter().map(|x| x * x).sum::<f64>().sqrt().max(1e-30);
    for it in 0..4000 {
        if r.iter().map(|x| x * x).sum::<f64>().sqrt() < 1e-8 * bn {
            break;
        }
        if it % 50 == 0 && Instant::now() > deadline {
            return None;
        }
        apply(&p, &mut ap);
        let pap: f64 = p.iter().zip(&ap).map(|(a, b)| a * b).sum();
        if pap.abs() < 1e-300 {
            break;
        }
        let al = rz / pap;
        for i in 0..n {
            phi[i] += al * p[i];
            r[i] -= al * ap[i];
        }
        for i in 0..n {
            z[i] = r[i] / diag[i];
        }
        let rz2: f64 = r.iter().zip(&z).map(|(a, b)| a * b).sum();
        let be = rz2 / rz;
        rz = rz2;
        for i in 0..n {
            p[i] = z[i] + be * p[i];
        }
    }
    // Velocity: the mean of the face fluxes each way (mm/s), walls carry none. u = −∇φ is
    // the flow from high to low potential; the openings' sources sit inside their cells.
    let stride = [1usize, g.n[0], g.n[0] * g.n[1]];
    let vel = (0..n)
        .map(|i| {
            let c = cells[i];
            let mut u = [0.0; 3];
            for (ax, s) in stride.iter().enumerate() {
                let co = [c % g.n[0], (c / g.n[0]) % g.n[1], c / (g.n[0] * g.n[1])][ax];
                let minus = (co > 0).then(|| c - s).and_then(|d| idx[d]).map_or(0.0, |k| phi[k] - phi[i]);
                let plus = (co + 1 < g.n[ax]).then(|| c + s).and_then(|d| idx[d]).map_or(0.0, |k| phi[i] - phi[k]);
                // Face velocities (mm/s): flux / face area = (φ difference) h / h² ... per mm.
                u[ax] = 0.5 * (minus + plus) / h * 1e-3;
            }
            u
        })
        .collect();
    Some(vel)
}

/// What a run that did not finish within its budget says (no flows: they would depend on how
/// busy the machine was, not only on the enclosure).
pub const OUT_OF_TIME: &str = "did not finish within its budget; a run that cannot finish gives no flows rather than different ones, so build again when the machine is less busy";

/// Run the coarse CFD. The answer depends on the grid and openings only: its iterations stop
/// at fixed tolerances and counts; the budget only decides whether it answers (past it:
/// `Err`, [`OUT_OF_TIME`]).
pub fn solve(g: &AirGrid, op: &[Opening], set: &CfdSettings) -> Result<CfdResult, String> {
    let t0 = Instant::now();
    let deadline = t0 + set.budget;
    let cells: Vec<usize> = (0..g.air.len()).filter(|&c| g.air[c]).collect();
    if cells.is_empty() {
        return Err("no air cells".into());
    }
    if op.is_empty() {
        return Err("no openings: the air cannot move".into());
    }
    let mut idx = vec![None; g.air.len()];
    for (i, &c) in cells.iter().enumerate() {
        idx[c] = Some(i);
    }
    for o in op {
        if o.cells.iter().all(|&c| idx[c].is_none()) {
            return Err(format!("opening `{}` touches no air cell", o.name));
        }
    }
    let rho_in = air_density(set.inside_c);
    let rho_room = air_density(set.room_c);
    // The approach layer: air cells two cells in from each opening.
    let layer: Vec<Vec<usize>> = op
        .iter()
        .map(|o| {
            let mut seen: std::collections::HashSet<usize> = o.cells.iter().copied().collect();
            let mut front: Vec<usize> = o.cells.clone();
            for _ in 0..2 {
                let mut next = Vec::new();
                for &c in &front {
                    for d in g.neighbours(c).into_iter().flatten() {
                        if idx[d].is_some() && seen.insert(d) {
                            next.push(d);
                        }
                    }
                }
                if next.is_empty() {
                    break;
                }
                front = next;
            }
            front.into_iter().filter_map(|c| idx[c]).collect()
        })
        .collect();
    let zero = vec![0.0; op.len()];
    let (_, network) = balance(op, &zero, rho_in, rho_room);
    let mut q = network.clone();
    let mut qa = zero.clone();
    let mut phi = Vec::new();
    let mut vel = Vec::new();
    let mut iterations = 0;
    let mut converged = false;
    for _ in 0..30 {
        iterations += 1;
        vel = field(g, &idx, &cells, op, &q, &mut phi, deadline).ok_or_else(|| format!("{OUT_OF_TIME} ({} ms)", set.budget.as_millis()))?;
        for (k, l) in layer.iter().enumerate() {
            let m = if l.is_empty() { 0.0 } else { l.iter().map(|&i| vel[i].iter().map(|x| x * x).sum::<f64>()).sum::<f64>() / l.len() as f64 };
            qa[k] = 0.5 * rho_in * m;
        }
        let (_, q2) = balance(op, &qa, rho_in, rho_room);
        let change = q.iter().zip(&q2).map(|(a, b)| (a - b).abs()).fold(0.0, f64::max);
        let scale = q2.iter().map(|x| x.abs()).fold(1e-12, f64::max);
        for (a, b) in q.iter_mut().zip(&q2) {
            *a = 0.5 * (*a + b);
        }
        if change < 1e-4 * scale {
            converged = true;
            break;
        }
        if Instant::now() > deadline {
            return Err(format!("{OUT_OF_TIME} ({} ms)", set.budget.as_millis()));
        }
    }
    let mut speed = vec![0.0; g.air.len()];
    let sp: Vec<f64> = vel.iter().map(|u| (u[0] * u[0] + u[1] * u[1] + u[2] * u[2]).sqrt()).collect();
    for (i, &c) in cells.iter().enumerate() {
        speed[c] = sp[i];
    }
    let mean = sp.iter().sum::<f64>() / sp.len() as f64;
    let slow: Vec<bool> = (0..g.air.len()).map(|c| idx[c].is_some_and(|i| sp[i] < set.dead_share * mean)).collect();
    let dead = slow.iter().filter(|x| **x).count() as f64 / cells.len() as f64;
    // The biggest connected slow region.
    let mut seen = vec![false; g.air.len()];
    let mut best: Option<(usize, [f64; 3])> = None;
    for &c in &cells {
        if !slow[c] || seen[c] {
            continue;
        }
        let mut stack = vec![c];
        seen[c] = true;
        let (mut count, mut sum) = (0usize, [0.0; 3]);
        while let Some(a) = stack.pop() {
            count += 1;
            let p = g.centre(a);
            for k in 0..3 {
                sum[k] += p[k];
            }
            for d in g.neighbours(a).into_iter().flatten() {
                if slow[d] && !seen[d] {
                    seen[d] = true;
                    stack.push(d);
                }
            }
        }
        if best.is_none_or(|b| count > b.0) {
            best = Some((count, sum.map(|s| s / count as f64)));
        }
    }
    let names = |v: &[f64]| op.iter().zip(v).map(|(o, f)| (o.name.clone(), *f)).collect::<Vec<_>>();
    Ok(CfdResult {
        flows: names(&q),
        network: names(&network),
        speed,
        mean_speed: mean,
        dead_share: dead,
        dead_zone: best.map(|(n, c)| (n as f64 * g.cell.powi(3) / 1000.0, c)),
        iterations,
        converged,
        // (kept for callers: a run past its budget is refused above, never returned)
        budget_hit: false,
        elapsed: t0.elapsed(),
    })
}

/// The one-node network of the same openings, for comparison (`airflow::solve`).
pub fn network_of(op: &[Opening], set: &CfdSettings) -> Result<Vec<(String, f64)>, airflow::AirflowError> {
    let mut net = airflow::Network::default();
    let room = net.room("room", set.room_c);
    let inn = net.inside("inside", 0.0);
    for o in op {
        match &o.kind {
            OpeningKind::Vent { area_mm2, cd } => {
                net.add(&o.name, room, inn, BranchKind::Orifice { area_mm2: *area_mm2, cd: *cd }, o.z_mm);
            }
            OpeningKind::Fan { curve, blows_in } => {
                let (a, b) = if *blows_in { (room, inn) } else { (inn, room) };
                net.add(&o.name, a, b, BranchKind::Fan { curve: curve.clone() }, o.z_mm);
            }
        }
    }
    let r = airflow::solve(&net)?;
    Ok(op.iter().map(|o| {
        let f = r.branch(&o.name).map_or(0.0, |b| b.m3h);
        let into = match &o.kind {
            OpeningKind::Fan { blows_in: false, .. } => -f,
            _ => f,
        };
        (o.name.clone(), into)
    }).collect())
}
