//! Airflow through enclosures and ducts as a network: rooms and inside spaces are nodes of
//! well-mixed air, openings, ducts, filters and fans are branches between them. Solves the
//! flows and pressures (Newton on mass balance at every inside node), the temperature each
//! inside space reaches from the heat put into it, and the chimney (stack) effect that heat
//! drives through openings at different heights.
//!
//! Branch laws: orifice `Q = Cd·A·√(2Δp/ρ)`; duct Darcy-Weisbach with laminar `64/Re`,
//! turbulent Haaland, plus fitting losses `K`; filters and leaks `Δp = C·Qⁿ`; fans by their
//! curve (pressure against flow, points from the datasheet).
//!
//! Units: sizes in mm (areas mm²), flows m³/h, pressures Pa, heat W, temperatures °C. This is
//! the fast model; a coarse CFD of the air inside is not done (each space is one mixed node).

use ploceus_geom::math::Math;
use std::fmt::Write as _;

pub const G: f64 = 9.806_65;
pub const CP_AIR: f64 = 1006.0;
const R_AIR: f64 = 287.05;
const P_ATM: f64 = 101_325.0;
/// Dynamic viscosity of air near room temperature, Pa·s.
pub const MU_AIR: f64 = 1.81e-5;

pub fn air_density(temp_c: f64) -> f64 {
    P_ATM / (R_AIR * (temp_c + 273.15))
}

#[derive(Clone, Debug)]
pub enum NodeKind {
    /// The room outside: held at a gauge pressure (Pa, at height 0) and a temperature.
    Room { pressure_pa: f64, temp_c: f64 },
    /// A space inside the design (an enclosure, a duct junction), with heat put into its air.
    Inside { heat_w: f64 },
}

#[derive(Clone, Debug)]
pub struct Node {
    pub name: String,
    pub kind: NodeKind,
}

#[derive(Clone, Debug)]
pub enum BranchKind {
    /// A hole, slot or grille: open area and discharge coefficient (0.61 sharp edge, ~0.8 short tube, ~0.98 rounded inlet).
    Orifice { area_mm2: f64, cd: f64 },
    /// A duct: length, hydraulic diameter (4·area/perimeter), wall roughness (printed ≈ 0.1–0.3 mm), and the sum of fitting loss coefficients (bends ≈ 0.3–1 each).
    Duct { length_mm: f64, diameter_mm: f64, roughness_mm: f64, k_fittings: f64 },
    /// A filter, mesh or leak: `Δp = pa · (Q / at_m3h)^n`.
    PowerLaw { pa: f64, at_m3h: f64, n: f64 },
    /// A fan blowing from `from` to `to`: its curve as (flow m³/h, static pressure Pa), flow increasing.
    Fan { curve: Vec<(f64, f64)> },
}

#[derive(Clone, Debug)]
pub struct Branch {
    pub name: String,
    pub from: usize,
    pub to: usize,
    pub kind: BranchKind,
    /// Heights of its two ends, mm (the same for an opening in a wall).
    pub z_from_mm: f64,
    pub z_to_mm: f64,
}

#[derive(Clone, Debug, Default)]
pub struct Network {
    pub nodes: Vec<Node>,
    pub branches: Vec<Branch>,
    /// Inside nodes that lose heat through their walls to the (first) room, W/K.
    pub walls: Vec<(usize, f64)>,
}

impl Network {
    pub fn room(&mut self, name: &str, temp_c: f64) -> usize {
        self.room_at(name, 0.0, temp_c)
    }
    pub fn room_at(&mut self, name: &str, pressure_pa: f64, temp_c: f64) -> usize {
        self.nodes.push(Node { name: name.into(), kind: NodeKind::Room { pressure_pa, temp_c } });
        self.nodes.len() - 1
    }
    pub fn inside(&mut self, name: &str, heat_w: f64) -> usize {
        self.nodes.push(Node { name: name.into(), kind: NodeKind::Inside { heat_w } });
        self.nodes.len() - 1
    }
    pub fn add(&mut self, name: &str, from: usize, to: usize, kind: BranchKind, z_mm: f64) -> usize {
        self.add_sloped(name, from, to, kind, z_mm, z_mm)
    }
    pub fn add_sloped(&mut self, name: &str, from: usize, to: usize, kind: BranchKind, z_from_mm: f64, z_to_mm: f64) -> usize {
        self.branches.push(Branch { name: name.into(), from, to, kind, z_from_mm, z_to_mm });
        self.branches.len() - 1
    }
}

#[derive(Clone, Debug)]
pub struct BranchFlow {
    pub name: String,
    /// Volume flow, m³/h, positive from `from` to `to`.
    pub m3h: f64,
    /// Pressure drop across it in its flow direction (for a fan: the pressure it makes), Pa.
    pub dp_pa: f64,
    /// Mean air speed through its narrowest section, m/s.
    pub speed: f64,
    /// For a fan: its flow as a share of its free-air flow.
    pub fan_share: Option<f64>,
    /// For a fan: its flow is at or past the curve's shut-off end (stalled or pushed back).
    pub fan_stalled: bool,
}

#[derive(Clone, Debug)]
pub struct NodeState {
    pub name: String,
    pub pressure_pa: f64,
    pub temp_c: f64,
    /// Air flowing in, m³/h.
    pub inflow_m3h: f64,
}

#[derive(Clone, Debug)]
pub struct AirflowResult {
    pub branches: Vec<BranchFlow>,
    pub nodes: Vec<NodeState>,
    pub iterations: usize,
    pub converged: bool,
    pub notes: Vec<String>,
    /// For each node: air mass flow in × cp, W/K (what `thermal::ThermalSetup::vent_w_per_k` takes).
    pub vent_w_per_k: Vec<f64>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum AirflowError {
    BadBranch { branch: String, why: String },
    NoRoom,
    /// An inside node with heat and no way for air to reach it.
    Stagnant { node: String },
}

impl std::fmt::Display for AirflowError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AirflowError::BadBranch { branch, why } => write!(f, "`{branch}`: {why}"),
            AirflowError::NoRoom => write!(f, "the network has no room node: add the room the air comes from and goes to"),
            AirflowError::Stagnant { node } => write!(f, "`{node}` is heated but no air flows through it: give it a second opening (one low, one high) or a fan"),
        }
    }
}

/// Lowest slope of every branch law, Pa per m³/s: keeps the laws invertible at zero flow
/// without changing any real flow (0.1 mPa at 3600 m³/h: far below the resistance of even
/// a 200 mm opening at a chimney's millipascal draughts).
const R_LIN: f64 = 1e-4;

impl BranchKind {
    fn check(&self) -> Result<(), String> {
        match self {
            BranchKind::Orifice { area_mm2, cd } if !(*area_mm2 > 0.0 && *cd > 0.0 && *cd <= 1.0) => Err("an opening needs area > 0 and 0 < cd <= 1".into()),
            BranchKind::Duct { length_mm, diameter_mm, roughness_mm, k_fittings } if !(*length_mm >= 0.0 && *diameter_mm > 0.0 && *roughness_mm >= 0.0 && *k_fittings >= 0.0) => Err("a duct needs diameter > 0 and length, roughness, fittings >= 0".into()),
            BranchKind::PowerLaw { pa, at_m3h, n } if !(*pa > 0.0 && *at_m3h > 0.0 && (0.5..=1.0).contains(n)) => Err("a filter needs pa > 0, at_m3h > 0 and 0.5 <= n <= 1".into()),
            BranchKind::Fan { curve } => {
                if curve.len() < 2 || curve.windows(2).any(|w| !(w[1].0 > w[0].0 && w[1].1 <= w[0].1)) || curve[0].0 < 0.0 {
                    Err("a fan curve needs two or more (m³/h, Pa) points, flow rising and pressure falling".into())
                } else {
                    Ok(())
                }
            }
            _ => Ok(()),
        }
    }

    /// Narrowest flow area, m².
    fn area(&self) -> Option<f64> {
        match self {
            BranchKind::Orifice { area_mm2, .. } => Some(area_mm2 * 1e-6),
            BranchKind::Duct { diameter_mm, .. } => Some(std::f64::consts::PI / 4.0 * (diameter_mm * 1e-3).powi(2)),
            _ => None,
        }
    }

    /// Pressure lost (positive along the flow) for flow `q` m³/s at density `rho`; for a fan,
    /// minus the pressure it makes. Increasing in `q`.
    fn dp(&self, q: f64, rho: f64) -> f64 {
        let lin = R_LIN * q;
        lin + match self {
            BranchKind::Orifice { area_mm2, cd } => {
                let a = cd * area_mm2 * 1e-6;
                rho / 2.0 * q * q.abs() / (a * a)
            }
            BranchKind::Duct { length_mm, diameter_mm, roughness_mm, k_fittings } => {
                let d = diameter_mm * 1e-3;
                let a = std::f64::consts::PI / 4.0 * d * d;
                let v = q / a;
                let f = friction_factor(rho * v.abs() * d / MU_AIR, roughness_mm / diameter_mm);
                (f * length_mm / diameter_mm + k_fittings) * rho / 2.0 * v * v.abs()
            }
            BranchKind::PowerLaw { pa, at_m3h, n } => {
                let r = (q * 3600.0 / at_m3h).abs().dpowf(*n) * pa;
                r * q.signum()
            }
            BranchKind::Fan { curve } => -fan_pressure(curve, q * 3600.0),
        }
    }

    /// Flow for an effective driving pressure `dp` (Pa), and d(flow)/d(dp).
    fn flow(&self, dp: f64, rho: f64) -> (f64, f64) {
        let with_slope = |q: f64| {
            let h = 1e-9 + q.abs() * 1e-6;
            let slope = (self.dp(q + h, rho) - self.dp(q - h, rho)) / (2.0 * h);
            (q, 1.0 / slope.max(R_LIN))
        };
        // An opening's law is a quadratic.
        if let BranchKind::Orifice { area_mm2, cd } = self {
            let a = cd * area_mm2 * 1e-6;
            let k = rho / 2.0 / (a * a);
            return with_slope(2.0 * dp / (R_LIN + (R_LIN * R_LIN + 4.0 * k * dp.abs()).sqrt()));
        }
        // Bracket, then safeguarded Newton (secant slopes) on the monotone law.
        let f = |q: f64| self.dp(q, rho) - dp;
        let (mut lo, mut hi) = (-1e-3, 1e-3);
        while f(lo) > 0.0 && lo > -1e6 {
            lo *= 4.0;
        }
        while f(hi) < 0.0 && hi < 1e6 {
            hi *= 4.0;
        }
        let mut q = 0.0f64.clamp(lo, hi);
        for _ in 0..200 {
            let fq = f(q);
            if fq > 0.0 { hi = q } else { lo = q }
            let h = (hi - lo).abs().max(1e-12) * 1e-6 + q.abs() * 1e-7 + 1e-12;
            let slope = (f(q + h) - f(q - h)) / (2.0 * h);
            let mut next = q - fq / slope;
            if !(next > lo && next < hi) || !next.is_finite() {
                next = 0.5 * (lo + hi);
            }
            if (next - q).abs() <= 1e-13 + 1e-11 * q.abs() {
                q = next;
                break;
            }
            q = next;
        }
        with_slope(q)
    }
}

/// Darcy friction factor: laminar `64/Re`, turbulent Haaland, blended across 2300–4000.
pub fn friction_factor(re: f64, rel_rough: f64) -> f64 {
    let re = re.max(1e-9);
    let lam = |r: f64| 64.0 / r;
    let turb = |r: f64| {
        let x = -1.8 * ((rel_rough / 3.7).dpowf(1.11) + 6.9 / r).dlog10();
        1.0 / (x * x)
    };
    if re <= 2300.0 {
        lam(re)
    } else if re >= 4000.0 {
        turb(re)
    } else {
        let t = (re - 2300.0) / 1700.0;
        lam(2300.0) * (1.0 - t) + turb(4000.0) * t
    }
}

/// A fan's static pressure at a flow (m³/h), extended past its curve: steeply up for air
/// pushed backwards through it, on along its last slope past free air.
fn fan_pressure(curve: &[(f64, f64)], q: f64) -> f64 {
    let (q0, p0) = curve[0];
    let (qn, pn) = curve[curve.len() - 1];
    if q <= q0 {
        let back = (p0.max(1.0)) / (qn - q0).max(1e-9) * 10.0;
        return p0 + (q0 - q) * back;
    }
    if q >= qn {
        let (qa, pa) = curve[curve.len() - 2];
        let slope = ((pn - pa) / (qn - qa)).min(-1e-6);
        return pn + (q - qn) * slope;
    }
    let i = curve.windows(2).position(|w| q <= w[1].0).unwrap_or(curve.len() - 2);
    let (a, b) = (curve[i], curve[i + 1]);
    a.1 + (q - a.0) / (b.0 - a.0) * (b.1 - a.1)
}

/// Solve the network.
pub fn solve(net: &Network) -> Result<AirflowResult, AirflowError> {
    for b in &net.branches {
        b.kind.check().map_err(|why| AirflowError::BadBranch { branch: b.name.clone(), why })?;
        if b.from >= net.nodes.len() || b.to >= net.nodes.len() || b.from == b.to {
            return Err(AirflowError::BadBranch { branch: b.name.clone(), why: "must join two different nodes of the network".into() });
        }
    }
    let rooms: Vec<usize> = (0..net.nodes.len()).filter(|&i| matches!(net.nodes[i].kind, NodeKind::Room { .. })).collect();
    if rooms.is_empty() {
        return Err(AirflowError::NoRoom);
    }
    let n = net.nodes.len();
    let unknown: Vec<Option<usize>> = {
        let mut k = 0;
        (0..n).map(|i| if matches!(net.nodes[i].kind, NodeKind::Inside { .. }) { k += 1; Some(k - 1) } else { None }).collect()
    };
    let nu = unknown.iter().flatten().count();
    let room_t = match net.nodes[rooms[0]].kind { NodeKind::Room { temp_c, .. } => temp_c, _ => 20.0 };
    let leak: Vec<f64> = (0..n).map(|i| net.walls.iter().filter(|w| w.0 == i).map(|w| w.1).sum()).collect();
    // Heated spaces start a little warm, so a chimney has a draught to start from.
    let mut temp: Vec<f64> = net.nodes.iter().map(|nd| match nd.kind { NodeKind::Room { temp_c, .. } => temp_c, NodeKind::Inside { heat_w } => room_t + if heat_w > 0.0 { 5.0 } else { 0.0 } }).collect();
    let mut stagnant: Option<usize> = None;
    let mut p: Vec<f64> = net.nodes.iter().map(|nd| match nd.kind { NodeKind::Room { pressure_pa, .. } => pressure_pa, _ => 0.0 }).collect();
    let mut q = vec![0.0; net.branches.len()];
    let mut iterations = 0;
    let mut converged = false;
    let mut notes = Vec::new();

    // Outer loop: flows from densities, temperatures from flows, until temperatures settle.
    for _outer in 0..60 {
        let rho: Vec<f64> = temp.iter().map(|&t| air_density(t)).collect();
        // Driving pressure of a branch: hydrostatic pressures at its two ends, and the
        // weight of the air column in it (its upwind node's air).
        let drive = |b: &Branch, p: &[f64], up_rho: f64| {
            let (zf, zt) = (b.z_from_mm * 1e-3, b.z_to_mm * 1e-3);
            (p[b.from] - rho[b.from] * G * zf) - (p[b.to] - rho[b.to] * G * zt) - up_rho * G * (zt - zf)
        };
        let up = |b: &Branch, qb: f64| if qb >= 0.0 { rho[b.from] } else { rho[b.to] };
        let mut newton_ok = false;
        // Size of the last pressure step, Pa: a dead-end space (one opening, no heat) has a
        // law as steep as √Δp at zero flow, where round-off in the pressures alone leaves a
        // residual flow of ~1e-12; once the pressures stop moving that is converged.
        let mut last_step = f64::INFINITY;
        for it in 0..200 {
            iterations += 1;
            let mut res = vec![0.0; nu];
            let mut jac = vec![0.0; nu * nu];
            for (bi, b) in net.branches.iter().enumerate() {
                let r_up = up(b, q[bi]);
                let (qb, dq) = b.kind.flow(drive(b, &p, r_up), r_up);
                q[bi] = qb;
                let m = r_up * qb;
                let dm = r_up * dq;
                if let Some(i) = unknown[b.from] {
                    res[i] -= m;
                    jac[i * nu + i] -= dm;
                    if let Some(j) = unknown[b.to] {
                        jac[i * nu + j] += dm;
                    }
                }
                if let Some(j) = unknown[b.to] {
                    res[j] += m;
                    jac[j * nu + j] -= dm;
                    if let Some(i) = unknown[b.from] {
                        jac[j * nu + i] += dm;
                    }
                }
            }
            let scale = q.iter().zip(&net.branches).map(|(qb, b)| (qb * up(b, *qb)).abs()).fold(1e-9, f64::max);
            let norm = res.iter().map(|r| r.abs()).fold(0.0, f64::max);
            let p_mag = p.iter().map(|v| v.abs()).fold(1.0, f64::max);
            if norm <= 1e-10 * scale || (norm <= 1e-8 * scale && last_step <= 1e-11 * p_mag) {
                newton_ok = true;
                break;
            }
            // A node joined to nothing (all its branches gone): keep it solvable.
            for i in 0..nu {
                if jac[i * nu + i] == 0.0 {
                    jac[i * nu + i] = -1.0;
                }
            }
            let Some(dx) = gauss_solve(&mut jac, &mut res.iter().map(|r| -r).collect::<Vec<_>>(), nu) else { break };
            // Damped step: halve until the residual falls. Where that has not got there (openings
            // next to no flow, whose laws are as steep as a root at zero, hold it up), halve
            // between a step too short and one too long instead: more air comes in at every
            // node the lower its pressure, so along `dx` the inflow times `dx` falls through
            // zero once, and the pressures it does so at always lie nearer the answer.
            let mut step = 1.0;
            let base: Vec<f64> = p.clone();
            let sure = it >= 60;
            let start: f64 = res.iter().zip(&dx).map(|(r, d)| r * d).sum();
            let (mut short, mut long) = (0.0, f64::INFINITY);
            for _ in 0..if sure { 60 } else { 30 } {
                for i in 0..n {
                    if let Some(u) = unknown[i] {
                        p[i] = base[i] + step * dx[u];
                    }
                }
                let mut r2 = vec![0.0; nu];
                for (bi, b) in net.branches.iter().enumerate() {
                    let r_up = up(b, q[bi]);
                    let (qb, _) = b.kind.flow(drive(b, &p, r_up), r_up);
                    if let Some(i) = unknown[b.from] {
                        r2[i] -= r_up * qb;
                    }
                    if let Some(j) = unknown[b.to] {
                        r2[j] += r_up * qb;
                    }
                }
                if sure {
                    let now: f64 = r2.iter().zip(&dx).map(|(r, d)| r * d).sum();
                    if now.abs() <= 0.1 * start.abs() {
                        break;
                    }
                    if now * start > 0.0 { short = step } else { long = step }
                    step = if long.is_finite() { 0.5 * (short + long) } else { 2.0 * step };
                    continue;
                }
                if r2.iter().map(|r| r.abs()).fold(0.0, f64::max) < norm || step < 1e-6 {
                    break;
                }
                step *= 0.5;
            }
            last_step = dx.iter().map(|d| (d * step).abs()).fold(0.0, f64::max);
        }
        // Temperatures: each inside node mixes the air flowing in and adds its heat.
        let mut new_t = temp.clone();
        stagnant = None;
        // Air through a space counts when it is more than round-off next to the network's
        // biggest flow (a dead-end bay sees solver noise of ~1e-8 of it, not a draught).
        let m_floor = 1e-6 * q.iter().map(|v| v.abs()).fold(0.0, f64::max) * air_density(room_t) * CP_AIR + 1e-15;
        for _ in 0..500 {
            let mut change: f64 = 0.0;
            for i in 0..n {
                let NodeKind::Inside { heat_w } = net.nodes[i].kind else { continue };
                let (mut mc, mut mct, mut net_in) = (0.0, 0.0, 0.0);
                for (bi, b) in net.branches.iter().enumerate() {
                    let from = if q[bi] >= 0.0 { b.from } else { b.to };
                    let m = air_density(new_t[from]) * q[bi];
                    let src = if b.to == i && m > 0.0 { Some(b.from) } else if b.from == i && m < 0.0 { Some(b.to) } else { None };
                    if let Some(s) = src {
                        mc += m.abs() * CP_AIR;
                        mct += m.abs() * CP_AIR * new_t[s];
                    }
                    // (By the densities the flows were found with: they balance at those.)
                    if b.to == i {
                        net_in += rho[from] * q[bi] * CP_AIR;
                    } else if b.from == i {
                        net_in -= rho[from] * q[bi] * CP_AIR;
                    }
                }
                // Air that comes in and does not leave is the solver's leftover, not a draught
                // (one opening alone: whatever "flows" in it is the residual): no flow through.
                let t = if mc > m_floor && mc > 10.0 * net_in.abs() {
                    (mct + heat_w + leak[i] * room_t) / (mc + leak[i])
                } else if leak[i] > 0.0 {
                    // Still air: its heat has the walls to go by.
                    room_t + heat_w / leak[i]
                } else if heat_w > 0.0 {
                    // No air through it yet: it keeps warming (which may start a draught).
                    stagnant = Some(i);
                    temp[i] + 10.0
                } else {
                    room_t
                };
                change = change.max((t - new_t[i]).abs());
                new_t[i] = t;
            }
            if change < 1e-9 || stagnant.is_some() {
                break;
            }
        }
        let dt = temp.iter().zip(&new_t).map(|(a, b)| (a - b).abs()).fold(0.0, f64::max);
        // Relax: buoyancy and flow feed each other; half steps keep it from ringing.
        for i in 0..n {
            temp[i] = if matches!(net.nodes[i].kind, NodeKind::Inside { .. }) { 0.5 * (temp[i] + new_t[i]) } else { temp[i] };
        }
        if dt < 1e-4 && newton_ok && stagnant.is_none() {
            converged = true;
            break;
        }
    }
    if let Some(i) = stagnant {
        return Err(AirflowError::Stagnant { node: net.nodes[i].name.clone() });
    }
    if !converged {
        notes.push("flows and temperatures did not settle in 60 rounds; the numbers are the last round's".into());
    }

    // Results.
    let mut branches = Vec::new();
    for (bi, b) in net.branches.iter().enumerate() {
        let r_up = if q[bi] >= 0.0 { air_density(temp[b.from]) } else { air_density(temp[b.to]) };
        let m3h = q[bi] * 3600.0;
        let (mut fan_share, mut fan_stalled) = (None, false);
        let dp_pa = match &b.kind {
            BranchKind::Fan { curve } => {
                let free = free_air(curve);
                fan_share = Some(m3h / free);
                fan_stalled = m3h <= curve[0].0 + 1e-9;
                fan_pressure(curve, m3h)
            }
            k => k.dp(q[bi], r_up) * q[bi].signum() - R_LIN * q[bi].abs(),
        };
        let speed = b.kind.area().map_or(0.0, |a| q[bi].abs() / a);
        branches.push(BranchFlow { name: b.name.clone(), m3h, dp_pa, speed, fan_share, fan_stalled });
    }
    let mut nodes = Vec::new();
    let mut vent = Vec::new();
    for i in 0..n {
        let mut inflow = 0.0;
        let mut mcp = 0.0;
        for (bi, b) in net.branches.iter().enumerate() {
            if (b.to == i && q[bi] > 0.0) || (b.from == i && q[bi] < 0.0) {
                inflow += q[bi].abs() * 3600.0;
                mcp += q[bi].abs() * air_density(temp[if q[bi] > 0.0 { b.from } else { b.to }]) * CP_AIR;
            }
        }
        nodes.push(NodeState { name: net.nodes[i].name.clone(), pressure_pa: p[i], temp_c: temp[i], inflow_m3h: inflow });
        vent.push(mcp);
    }
    Ok(AirflowResult { branches, nodes, iterations, converged, notes, vent_w_per_k: vent })
}

fn free_air(curve: &[(f64, f64)]) -> f64 {
    // Where the extended curve crosses zero pressure.
    let (mut lo, mut hi) = (curve[0].0, curve[curve.len() - 1].0.max(1.0) * 100.0);
    for _ in 0..200 {
        let mid = 0.5 * (lo + hi);
        if fan_pressure(curve, mid) > 0.0 { lo = mid } else { hi = mid }
    }
    0.5 * (lo + hi)
}

pub(crate) fn gauss_solve(a: &mut [f64], b: &mut [f64], n: usize) -> Option<Vec<f64>> {
    for c in 0..n {
        let piv = (c..n).max_by(|&x, &y| a[x * n + c].abs().total_cmp(&a[y * n + c].abs()))?;
        if a[piv * n + c].abs() < 1e-300 {
            return None;
        }
        if piv != c {
            for k in 0..n {
                a.swap(c * n + k, piv * n + k);
            }
            b.swap(c, piv);
        }
        for r in c + 1..n {
            let f = a[r * n + c] / a[c * n + c];
            if f != 0.0 {
                for k in c..n {
                    a[r * n + k] -= f * a[c * n + k];
                }
                b[r] -= f * b[c];
            }
        }
    }
    let mut x = vec![0.0; n];
    for r in (0..n).rev() {
        let mut s = b[r];
        for k in r + 1..n {
            s -= a[r * n + k] * x[k];
        }
        x[r] = s / a[r * n + r];
    }
    Some(x)
}

impl AirflowResult {
    pub fn branch(&self, name: &str) -> Option<&BranchFlow> {
        self.branches.iter().find(|b| b.name == name)
    }
    pub fn node(&self, name: &str) -> Option<&NodeState> {
        self.nodes.iter().find(|n| n.name == name)
    }

    /// Lines for the digest.
    pub fn facts(&self, net: &Network) -> Vec<String> {
        let mut out = Vec::new();
        let room_t = self.nodes.iter().zip(&net.nodes).find(|(_, nd)| matches!(nd.kind, NodeKind::Room { .. })).map_or(20.0, |(s, _)| s.temp_c);
        for (s, nd) in self.nodes.iter().zip(&net.nodes) {
            if let NodeKind::Inside { heat_w } = nd.kind {
                let mut line = format!("air in `{}`: {:.1} m³/h through it, {:.1} °C ({:+.1} °C over the room", s.name, s.inflow_m3h, s.temp_c, s.temp_c - room_t);
                if heat_w > 0.0 {
                    let _ = write!(line, " with {heat_w:.1} W in it");
                }
                let _ = write!(line, "), {:+.2} Pa", s.pressure_pa);
                out.push(line);
            }
        }
        for (f, b) in self.branches.iter().zip(&net.branches) {
            let (a, c) = (&net.nodes[b.from].name, &net.nodes[b.to].name);
            let (src, dst) = if f.m3h >= 0.0 { (a, c) } else { (c, a) };
            match &b.kind {
                BranchKind::Fan { curve } => {
                    let shut = curve[0].1;
                    let mut line = format!("  fan `{}`: {:.1} m³/h against {:.1} Pa ({:.0}% of its free-air flow)", f.name, f.m3h, f.dp_pa, 100.0 * f.fan_share.unwrap_or(0.0));
                    if f.fan_stalled {
                        let _ = write!(line, ": STALLED, the openings it pushes through are too small for it; open them up or use a higher-pressure (blower) fan");
                    } else if f.dp_pa > 0.8 * shut {
                        let _ = write!(line, ": near stall (over 80% of its {shut:.0} Pa shut-off); bigger openings would let it move far more air");
                    }
                    out.push(line);
                }
                _ => {
                    let mut line = format!("  `{}`: {:.1} m³/h from `{}` to `{}`, {:.2} m/s, {:.2} Pa", f.name, f.m3h.abs(), src, dst, f.speed, f.dp_pa.abs());
                    if f.m3h < 0.0 {
                        let _ = write!(line, " (flows backwards from how it was drawn)");
                    }
                    if f.speed > 5.0 {
                        let _ = write!(line, "; fast enough to whistle and to be heard: widen it");
                    }
                    out.push(line);
                }
            }
        }
        out.push("  model: well-mixed air in each space (network model); no CFD of the air inside".into());
        out.extend(self.notes.iter().map(|n| format!("  note: {n}")));
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fan_curve_interpolates_and_extends() {
        let c = vec![(0.0, 40.0), (10.0, 30.0), (20.0, 0.0)];
        assert_eq!(fan_pressure(&c, 5.0), 35.0);
        assert_eq!(fan_pressure(&c, 15.0), 15.0);
        assert!(fan_pressure(&c, 25.0) < 0.0);
        assert!(fan_pressure(&c, -1.0) > 40.0);
        assert!((free_air(&c) - 20.0).abs() < 1e-6);
    }

    #[test]
    fn laws_invert() {
        let k = BranchKind::Duct { length_mm: 300.0, diameter_mm: 20.0, roughness_mm: 0.2, k_fittings: 1.5 };
        for dp in [-30.0, -0.5, 0.0, 1e-3, 2.0, 50.0] {
            let (q, _) = k.flow(dp, 1.2);
            assert!((k.dp(q, 1.2) - dp).abs() < 1e-8 * (1.0 + dp.abs()), "{dp}");
        }
    }
}
