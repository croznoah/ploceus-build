//! Several parts at once: what each carries where they are pressed, glued and screwed together, and
//! whether the joints stay shut.
//!
//! ```text
//! let r: AssemblyResult = solve(&bodies, &joints, &bolts, &AssemblyOptions::default())?;
//! r.bodies[0]            // that part's own result, as a solve of it alone gives
//! r.joints[0].opened     // how far apart two faces come that lay on each other
//! r.bolts[0].tension     // what the screw pulls with
//! ```
//!
//! Each part has its own mesh; they need not match. A joint is sampled at three points of every
//! face on one side, each held against the face of the other part across from it by a stiff spring:
//! both ways when glued; only while it is pressed, and sideways only as far as friction goes, when
//! not. Which points press is found by solving again until all are on their side. A screw is a
//! rod between where its head sits and where its thread holds, tightened first; then the loads go
//! on.
//!
//! The parts' own stiffness is a [`System`] like any other, which preconditions the whole; the
//! joints are added on the side, one product at a time.

use crate::fea::{self, FeaError, FeaProblem, FeaResult, Model, shape_values};
use crate::multigrid::{Each, Elements, Kin, Link, System, upper_index, worth};
use crate::sparse::{CgOptions, CgReport};
use crate::tetmesh::{P3, SizeGrid, TriIndex, closest_on_tri, norm};
use std::time::{Duration, Instant};

/// Two parts whose faces meet.
#[derive(Clone, Debug)]
pub struct Joint {
    pub parts: (usize, usize),
    pub glued: bool,
    /// What it slides at, of what presses it.
    pub friction: f64,
}

/// A screw through one part into another.
#[derive(Clone, Debug)]
pub struct Bolt {
    pub name: String,
    /// Whose face its head sits on, and what its thread holds in.
    pub parts: (usize, usize),
    /// Where the head sits, and the way the screw goes in from there.
    pub head: P3,
    pub way: P3,
    /// Its size, mm.
    pub d: f64,
    /// How far it goes before its thread holds, and how far its thread goes in.
    pub free: f64,
    pub thread: f64,
    /// How wide the hole its thread holds in is, where that is wider than the screw: an insert's.
    pub bore: f64,
    /// It goes through both, and a nut `free` along it pulls on the second part's face there.
    pub nut: bool,
    /// What it is tightened to, N.
    pub preload: f64,
    /// Its material's modulus, MPa.
    pub e: f64,
    /// Judged by what it holds, not by the stress round it: a coarse run needs no fine mesh there
    /// (a frame with dozens of wood screws).
    pub by_hold: bool,
}

#[derive(Clone, Debug)]
pub struct AssemblyOptions {
    pub budget: Duration,
    /// Faces this near each other, mm, may come to touch.
    pub reach: f64,
    pub max_tets: usize,
}

impl Default for AssemblyOptions {
    fn default() -> Self {
        AssemblyOptions { budget: Duration::from_secs(10), reach: 0.5, max_tets: 120_000 }
    }
}

/// A spot of a joint: where it is, how far apart the faces are there (under 0: pressed in), and what
/// they press with, MPa (under 0: glue that pulls).
#[derive(Clone, Copy, Debug)]
pub struct Spot {
    pub at: P3,
    pub gap: f64,
    pub press: f64,
    /// How much of the face it stands for, mm2, and with what the second part pushes the first
    /// there, N.
    pub area: f64,
    pub push: P3,
}

#[derive(Clone, Debug)]
pub struct JointResult {
    pub parts: (usize, usize),
    pub glued: bool,
    /// How much of the faces lies against each other, mm2, unloaded and loaded.
    pub area: (f64, f64),
    /// The furthest apart two faces come that lay on each other, mm, and where.
    pub opened: f64,
    pub opened_at: P3,
    /// What the parts press on each other with, and pull sideways, N.
    pub press: f64,
    pub shear: f64,
    /// Where it presses hardest, and with what, MPa.
    pub hardest: (f64, P3),
    /// Of glue: the most it is pulled apart or sheared with, MPa.
    pub glue: f64,
    /// How much of what presses is about to slide or does.
    pub slides: f64,
    pub spots: Vec<Spot>,
}

#[derive(Clone, Debug)]
pub struct BoltResult {
    pub name: String,
    pub tension: f64,
    pub shear: f64,
}

#[derive(Clone, Debug)]
pub struct AssemblyResult {
    pub bodies: Vec<FeaResult>,
    pub joints: Vec<JointResult>,
    pub bolts: Vec<BoltResult>,
    /// Parts that nothing ends up holding: they come off, or were loose from the start.
    pub loose: Vec<usize>,
    /// How much of the push between parts was still changing sides when it stopped (0..1).
    pub unsettled: f64,
    pub rounds: usize,
    pub iterations: usize,
    pub time: Duration,
}

/// Faces this near lie on each other: what two round faces made of flat facets are off by.
const ON: f64 = 0.05;

/// How much more one part's face pushes back for each mm another goes into it, of its own
/// stiffness (MPa a mm, a MPa).
const FIRM: f64 = 0.1;

fn dot(a: P3, b: P3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn sub(a: P3, b: P3) -> P3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

/// A point where one part's face lies across from another's.
struct Point {
    joint: usize,
    /// The nodes of both faces, with how each counts in how far the first is from the second.
    c: [(u32, f64); 12],
    /// Out of the second part.
    n: P3,
    gap: f64,
    area: f64,
    at: P3,
    k: f64,
    on: bool,
    /// Sideways, of `k`: less where it slides.
    grip: f64,
}

impl Point {
    /// How far the first has moved from the second.
    fn apart(&self, u: &[f64]) -> P3 {
        let mut s = [0.0; 3];
        for &(v, c) in &self.c {
            (0..3).for_each(|k| s[k] += c * u[3 * v as usize + k]);
        }
        s
    }
    /// Its spring, both ways and sideways.
    fn spring(&self) -> [f64; 9] {
        let n = self.n;
        std::array::from_fn(|t| {
            let nn = n[t / 3] * n[t % 3];
            self.area * self.k * (nn + self.grip * (if t % 4 == 0 { 1.0 } else { 0.0 } - nn))
        })
    }
}

/// A screw's hold on both parts: how far its thread moves from its head.
struct Rod {
    nodes: Vec<(u32, f64)>,
    way: P3,
    along: f64,
    across: f64,
    /// How far it was stretched when it was tightened, and what it pulled with.
    from: f64,
    pull: f64,
}

impl Rod {
    fn apart(&self, u: &[f64]) -> P3 {
        let mut s = [0.0; 3];
        for &(v, c) in &self.nodes {
            (0..3).for_each(|k| s[k] += c * u[3 * v as usize + k]);
        }
        s
    }
    fn spring(&self) -> [f64; 9] {
        std::array::from_fn(|t| {
            let nn = self.way[t / 3] * self.way[t % 3];
            self.along * nn + self.across * (if t % 4 == 0 { 1.0 } else { 0.0 } - nn)
        })
    }
}

fn times(m: &[f64; 9], x: P3) -> P3 {
    std::array::from_fn(|r| m[3 * r] * x[0] + m[3 * r + 1] * x[1] + m[3 * r + 2] * x[2])
}

/// Where the points of `p` lie on a triangle, by its corners.
fn within(p: P3, t: [P3; 3]) -> P3 {
    let (a, b, c) = (sub(t[1], t[0]), sub(t[2], t[0]), sub(p, t[0]));
    let (aa, ab, bb, ca, cb) = (dot(a, a), dot(a, b), dot(b, b), dot(c, a), dot(c, b));
    let d = aa * bb - ab * ab;
    let (v, w) = ((bb * ca - ab * cb) / d, (aa * cb - ab * ca) / d);
    [1.0 - v - w, v, w]
}

fn face_shapes([a, b, c]: P3) -> [f64; 6] {
    // (A tetrahedron's on its side: the fourth corner counts nothing.)
    let n = shape_values([a, b, c, 0.0]);
    [n[0], n[1], n[2], n[4], n[5], n[6]]
}

/// Where faces of `a` lie across from faces of `b`.
#[allow(clippy::too_many_arguments)]
fn across(joint: usize, a: &Model, b: &Model, from: (u32, u32), k: f64, reach: f64, deadline: Instant) -> Result<Vec<Point>, ()> {
    let corners = |m: &Model, f: &fea::Face6| -> [P3; 3] { std::array::from_fn(|i| m.mesh.nodes[f.v[i] as usize]) };
    let boxed = |t: &[P3; 3]| -> (P3, P3) { (std::array::from_fn(|k| t.iter().map(|p| p[k]).fold(f64::INFINITY, f64::min)), std::array::from_fn(|k| t.iter().map(|p| p[k]).fold(f64::NEG_INFINITY, f64::max))) };
    let (alo, ahi) = fea::bbox(&a.mesh.nodes);
    let others: Vec<([P3; 3], P3, P3, P3, usize)> = b
        .mesh
        .boundary
        .iter()
        .enumerate()
        .filter_map(|(i, f)| {
            let t = corners(b, f);
            let (lo, hi) = boxed(&t);
            (0..3).all(|k| hi[k] >= alo[k] - reach && lo[k] <= ahi[k] + reach).then(|| (t, fea::face_area_normal(f, &b.mesh.nodes).1, lo, hi, i))
        })
        .collect();
    if others.is_empty() {
        return Ok(Vec::new());
    }
    // A grid of them.
    let size = others.iter().map(|o| (0..3).map(|k| o.3[k] - o.2[k]).fold(0.0, f64::max)).sum::<f64>() / others.len() as f64;
    let cell = (size + reach).max(1e-6);
    let key = |p: P3| p.map(|x| (x / cell).floor() as i64);
    let mut grid: std::collections::HashMap<[i64; 3], Vec<u32>> = Default::default();
    for (i, o) in others.iter().enumerate() {
        let (lo, hi) = (key(o.2.map(|x| x - reach)), key(o.3.map(|x| x + reach)));
        for x in lo[0]..=hi[0] {
            for y in lo[1]..=hi[1] {
                for z in lo[2]..=hi[2] {
                    grid.entry([x, y, z]).or_default().push(i as u32);
                }
            }
        }
    }
    let found = crate::pool::runs(a.mesh.boundary.len(), 32, |fi| {
        let f = &a.mesh.boundary[fi];
        let (area, normal, _) = fea::face_area_normal(f, &a.mesh.nodes);
        let t = corners(a, f);
        let mut out = Vec::new();
        if Instant::now() > deadline {
            return out;
        }
        for l in [[2.0 / 3.0, 1.0 / 6.0, 1.0 / 6.0], [1.0 / 6.0, 2.0 / 3.0, 1.0 / 6.0], [1.0 / 6.0, 1.0 / 6.0, 2.0 / 3.0]] {
            let p: P3 = std::array::from_fn(|k| (0..3).map(|i| l[i] * t[i][k]).sum());
            let mut near: Option<(f64, usize, P3)> = None;
            for &i in grid.get(&key(p)).into_iter().flatten() {
                let o = &others[i as usize];
                if dot(o.1, normal) > -0.7 {
                    continue;
                }
                let q = closest_on_tri(p, o.0[0], o.0[1], o.0[2]);
                let d = norm(sub(p, q));
                if near.is_none_or(|n| d < n.0) {
                    near = Some((d, i as usize, q));
                }
            }
            let Some((d, i, q)) = near else { continue };
            let o = &others[i];
            let gap = dot(sub(p, q), o.1);
            // (Past the edge of the other face there is nothing across from it.)
            if d > reach || (d * d - gap * gap).max(0.0).sqrt() > 0.02 + 0.1 * d {
                continue;
            }
            let (own, other) = (face_shapes(l), face_shapes(within(q, o.0)));
            let g = &b.mesh.boundary[o.4];
            let c = std::array::from_fn(|k| if k < 6 { (from.0 + f.v[k], own[k]) } else { (from.1 + g.v[k - 6], -other[k - 6]) });
            out.push(Point { joint, c, n: o.1, gap: if gap.abs() <= ON { 0.0 } else { gap }, area: area / 3.0, at: p, k, on: false, grip: 0.0 });
        }
        out
    });
    if Instant::now() > deadline { Err(()) } else { Ok(found.into_iter().flatten().collect()) }
}

/// How far the faces are apart at `points`, by the parts' own surfaces: a hole meshed with few
/// elements is a polygon, whose flats would press on a pin that lies loose in it.
fn true_gaps(points: &mut [Point], a: &FeaProblem, b: &FeaProblem) {
    if points.iter().all(|p| p.gap == 0.0) {
        return;
    }
    let (own, other) = (TriIndex::new(&a.vertices, &a.triangles), TriIndex::new(&b.vertices, &b.triangles));
    // The surface's point nearest `p`, of the faces that look `way`, and its facet's normal.
    let foot = |i: &TriIndex, of: &FeaProblem, p: P3, way: P3| -> Option<(P3, P3)> {
        let t = i.nearest_by(p, |t| if dot(i.normals[t as usize], way) > 0.5 { 0.0 } else { 1e3 }).0;
        let n = i.normals[t as usize];
        if dot(n, way) <= 0.5 {
            return None;
        }
        let [x, y, z] = i.t[t as usize].map(|v| i.v[v as usize]);
        let flat = closest_on_tri(p, x, y, z);
        let exact = of.options.surface.as_ref().and_then(|s| s.0.project(s.0.face_of(t), p));
        // (No farther from its facet than a coarse one lies off the surface.)
        Some((exact.filter(|e| norm(sub(*e, closest_on_tri(*e, x, y, z))) < 1.5).unwrap_or(flat), n))
    };
    // Where the line through `p` along `n` meets the surface itself. (Square to it would run off a
    // chamfer round a bore, past its edge, and into the pin.)
    let along = |i: &TriIndex, of: &FeaProblem, p: P3, n: P3| -> Option<P3> {
        let t = i.nearest_by(p, |t| if dot(i.normals[t as usize], n) < -0.5 { 0.0 } else { 1e3 }).0;
        if dot(i.normals[t as usize], n) >= -0.5 {
            return None;
        }
        let s = of.options.surface.as_ref()?;
        let mut at = p;
        for _ in 0..6 {
            let off = sub(s.0.project(s.0.face_of(t), at)?, at);
            let far = norm(off);
            if far < 1e-5 {
                return Some(at);
            }
            let c = dot(off, n) / far;
            if c.abs() < 0.4 {
                return None;
            }
            at = std::array::from_fn(|k| at[k] + n[k] * far / c);
            if norm(sub(at, p)) > 1.5 {
                return None;
            }
        }
        Some(at)
    };
    let gaps = crate::pool::runs(points.len(), 64, |i| {
        let p = &points[i];
        let gap = (p.gap != 0.0).then(|| {
            let at = match along(&own, a, p.at, p.n) {
                Some(at) => at,
                None => foot(&own, a, p.at, p.n.map(|x| -x))?.0,
            };
            let (q, n) = foot(&other, b, at, p.n)?;
            let d = sub(at, q);
            Some(norm(d).copysign(dot(d, n)))
        });
        vec![gap.flatten()]
    });
    for (p, gap) in points.iter_mut().zip(gaps.into_iter().flatten()) {
        if let Some(g) = gap {
            p.gap = if g.abs() <= ON { 0.0 } else { g };
        }
    }
}

/// The nodes round a screw's head or thread, each with its share.
fn round(m: &Model, near: impl Fn(P3, P3) -> bool, at: P3) -> Vec<(u32, f64)> {
    let mut out: std::collections::BTreeMap<u32, f64> = Default::default();
    for f in &m.mesh.boundary {
        let (a, n, c) = fea::face_area_normal(f, &m.mesh.nodes);
        if near(c, n) {
            f.v[3..].iter().for_each(|&v| *out.entry(v).or_default() += a);
        }
    }
    if out.is_empty() {
        // Nothing there (a hole not modelled): the nodes about it.
        let mut by: Vec<(f64, u32)> = m.mesh.nodes.iter().enumerate().map(|(i, p)| (norm(sub(*p, at)), i as u32)).collect();
        by.sort_by(|a, b| a.0.total_cmp(&b.0));
        by.truncate(12);
        out.extend(by.into_iter().map(|b| (b.1, 1.0)));
    }
    let all: f64 = out.values().sum();
    out.into_iter().map(|(v, a)| (v, a / all)).collect()
}

/// Solves several parts together. `bodies`: each part's shape, material, own supports and own loads
/// (either may be empty). `glued` joints and tightened `bolts` hold them to each other.
pub fn solve(bodies: &[FeaProblem], joints: &[Joint], bolts: &[Bolt], opts: &AssemblyOptions) -> Result<AssemblyResult, FeaError> {
    let start = Instant::now();
    let deadline = start + opts.budget;
    let dbg = std::env::var_os("PLOCEUS_SIM_DEBUG").is_some();
    let out_of_time = |stage: &str| FeaError::OutOfTime { stage: stage.to_string(), budget: opts.budget, used: None };
    if bodies.iter().all(|b| b.supports.is_empty()) {
        return Err(FeaError::NoSupports);
    }
    // Each part's mesh, finer round its screws.
    let made = crate::pool::map(bodies.len(), |i| {
        let p = &bodies[i];
        let (lo, hi) = fea::bbox(&p.vertices);
        let volume = crate::tetmesh::enclosed_volume(&p.vertices, &p.triangles).abs();
        let h = p.options.size.unwrap_or_else(|| fea::auto_size(volume, p.options.initial_tets));
        let longest = (0..3).map(|k| hi[k] - lo[k]).fold(0.0, f64::max);
        let mut size = SizeGrid::uniform(lo, hi, h, ((longest / (h * 0.5)).ceil() as usize).clamp(4, 96));
        for b in bolts {
            let fine = (if p.options.walls >= 4.0 && b.by_hold { 2.5 } else { 0.6 } * b.d).min(h);
            if b.parts.0 == i {
                size.refine_ball(b.head, 1.2 * b.d, fine);
            }
            if b.parts.1 == i {
                size.refine_ball(std::array::from_fn(|k| b.head[k] + b.way[k] * (b.free + 0.5 * b.thread)), if b.nut { 1.2 * b.d } else { 0.5 * b.thread + 0.5 * b.d }, fine);
            }
        }
        size.limit_gradation(0.6);
        let mut q = p.clone();
        q.options.surface = None;
        match fea::build_model_of(&q, &size, Some(deadline), opts.max_tets, false, true) {
            // (No sheet after all: as the solid it is.)
            Err(FeaError::Mesh(_)) if q.options.layer.is_some() => {
                q.options.layer = None;
                fea::build_model_of(&q, &size, Some(deadline), opts.max_tets, false, true)
            }
            m => m,
        }
        .map(|m| (m.0, size, q))
    });
    // (That it is too many pieces is told as it is: the caller tries again with larger ones.)
    let named = |(body, m): (usize, Result<_, FeaError>)| m.map_err(|e| if matches!(e, FeaError::Mesh(crate::tetmesh::MeshError::TooManyElements { .. })) { e } else { FeaError::Of { body, error: Box::new(e) } });
    let made = made.into_iter().enumerate().map(named).collect::<Result<Vec<_>, _>>()?;
    let models: Vec<&Model> = made.iter().map(|m| &m.0).collect();
    if dbg {
        eprintln!("  assembly: {:?} tets at {:?}", models.iter().map(|m| m.mesh.tets.len()).collect::<Vec<_>>(), start.elapsed());
    }
    let mut from = vec![0u32];
    let mut first_tet = vec![0usize];
    for m in &models {
        from.push(from[from.len() - 1] + m.mesh.nodes.len() as u32);
        first_tet.push(first_tet[first_tet.len() - 1] + m.mesh.tets.len());
    }
    let n = from[models.len()] as usize;
    let dim = 3 * n;
    if first_tet[models.len()] > opts.max_tets {
        let estimated = first_tet[models.len()];
        return Err(FeaError::Mesh(crate::tetmesh::MeshError::TooManyElements { estimated, cap: opts.max_tets, suggested_size: 0.0 }));
    }
    let stiff: Vec<f64> = bodies.iter().map(|b| b.material.stiffness()[2][2]).collect();

    // Where they meet.
    let mut points: Vec<Point> = Vec::new();
    for (j, joint) in joints.iter().enumerate() {
        let (a, b) = joint.parts;
        // (The finer of the two is held against the other.)
        let mean = |m: &Model| m.mesh.boundary.iter().map(|f| fea::face_area_normal(f, &m.mesh.nodes).0).sum::<f64>() / m.mesh.boundary.len() as f64;
        let (a, b) = if mean(models[a]) <= mean(models[b]) { (a, b) } else { (b, a) };
        let k = FIRM * stiff[a].min(stiff[b]);
        let mut found = across(j, models[a], models[b], (from[a], from[b]), k, if joint.glued { opts.reach.min(0.3) } else { opts.reach }, deadline).map_err(|_| out_of_time("finding where the parts meet"))?;
        if !joint.glued {
            true_gaps(&mut found, &bodies[a], &bodies[b]);
        }
        for p in &mut found {
            p.on = joint.glued || p.gap <= ON;
            p.grip = if joint.glued { 1.0 } else { joint.friction };
            if joint.glued {
                p.gap = 0.0;
            }
        }
        points.extend(found);
    }
    let mut rods: Vec<Rod> = bolts
        .iter()
        .map(|b| {
            let (i, j) = b.parts;
            let off = |p: P3| {
                let r = sub(p, b.head);
                let t = dot(r, b.way);
                (t, norm(std::array::from_fn(|k| r[k] - t * b.way[k])))
            };
            let head = round(models[i], |c, n| { let (t, r) = off(c); t.abs() < 0.3 * b.d && r < 1.1 * b.d && dot(n, b.way) < -0.7 }, b.head);
            let hold: P3 = std::array::from_fn(|k| b.head[k] + b.way[k] * (b.free + 0.5 * b.thread));
            let thread = if b.nut { round(models[j], |c, n| { let (t, r) = off(c); (t - b.free).abs() < 0.3 * b.d && r < 1.1 * b.d && dot(n, b.way) > 0.7 }, hold) } else { round(models[j], |c, n| { let (t, r) = off(c); t > b.free - 0.1 && t < b.free + b.thread && r < (0.8 * b.d).max(0.5 * b.bore + 0.3) && dot(n, b.way).abs() < 0.5 }, hold) };
            let nodes = thread.into_iter().map(|(v, w)| (from[j] + v, w)).chain(head.into_iter().map(|(v, w)| (from[i] + v, -w))).collect();
            // The rod between, about half way into the thread; sideways as much as the plastic
            // round it gives way.
            let along = b.e * std::f64::consts::FRAC_PI_4 * (0.85 * b.d).powi(2) / (b.free + 0.4 * b.thread).max(b.d);
            Rod { nodes, way: b.way, along, across: 0.5 * stiff[i].min(stiff[j]) * b.d, from: 0.0, pull: b.preload }
        })
        .collect();

    let nodes: Vec<P3> = models.iter().flat_map(|m| m.mesh.nodes.iter().copied()).collect();
    let proj: Vec<[f64; 9]> = models.iter().flat_map(|m| m.proj.iter().copied()).collect();
    let tets: Vec<[u32; 10]> = models.iter().enumerate().flat_map(|(i, m)| m.mesh.tets.iter().map(move |t| (i, t))).map(|(i, t)| t.map(|v| v + from[i])).collect();
    let load: Vec<f64> = models.iter().flat_map(|m| m.f.iter().copied()).collect();
    let tensors: Vec<_> = models.iter().map(|m| fea::tensor_of(&m.d)).collect();
    let part_of = |e: usize| first_tet.partition_point(|&f| f <= e) - 1;
    // Each node's element, for what is held to it.
    let mut home = vec![u32::MAX; n];
    tets.iter().enumerate().for_each(|(e, t)| t.iter().for_each(|&v| home[v as usize] = e as u32));
    // Something very soft holds all of it, so that a loose part shows by how far it goes.
    let soft: Vec<f64> = (0..models.len())
        .flat_map(|i| {
            let (lo, hi) = fea::bbox(&models[i].mesh.nodes);
            let k = 1e-7 * stiff[i] * norm(sub(hi, lo));
            let m = models[i].mesh.nodes.len();
            std::iter::repeat_n(k / m as f64, m)
        })
        .collect();
    let blocks = |e: usize| {
        let i = part_of(e);
        fea::stiffness(&models[i].mesh, e - first_tet[i], &tensors[i])
    };
    // What rests on something outside: those nodes and their springs, and which way is in.
    let rests: Vec<(u32, [f64; 9], P3)> = made
        .iter()
        .enumerate()
        .flat_map(|(i, (m, _, p))| {
            let way: std::collections::HashMap<u32, P3> = fea::Rests::of(m, p).0.into_iter().map(|r| (r.0, r.1)).collect();
            let base = from[i];
            m.springs.iter().map(move |s| (base + s.0, s.1, way.get(&s.0).copied().unwrap_or([0.0; 3]))).collect::<Vec<_>>()
        })
        .collect();
    let mut resting = vec![true; rests.len()];

    // Parts moved about as a whole by more than half of their size, or never held.
    let far: Vec<f64> = models.iter().map(|m| { let (lo, hi) = fea::bbox(&m.mesh.nodes); norm(sub(hi, lo)) }).collect();
    let gone = |u: &[f64]| -> Vec<usize> {
        (0..models.len())
            .filter(|&i| {
                let r = 3 * from[i] as usize..3 * from[i + 1] as usize;
                let k = r.len() as f64 / 3.0;
                let mean: P3 = std::array::from_fn(|k3| u[r.clone()].iter().skip(k3).step_by(3).sum::<f64>() / k);
                norm(mean) > 0.5 * far[i]
            })
            .collect()
    };

    // Mostly sheets and tubes of one layer of elements, which multigrid takes hundreds of steps for
    // (and thick parts, a few dozen).
    let layered: usize = made.iter().filter(|m| m.2.options.layer.is_some()).map(|m| m.0.mesh.tets.len()).sum();
    let thin = 2 * layered > tets.len();
    // (Every spot that may press at all, so one order does for every round.)
    let kin = Kin::of(points.iter().map(|p| p.c.iter().map(|c| c.0).collect()).chain(rods.iter().map(|r| r.nodes.iter().map(|n| n.0).collect())).collect());
    let mut system = System::new(
        &Elements {
            nodes: n,
            tets: &tets,
            blocks: &|e| {
                let mut el = blocks(e);
                for (k, &v) in tets[e].iter().enumerate().filter(|v| home[*v.1 as usize] == e as u32) {
                    let to = &mut el.quadratic[upper_index(10, k, k)];
                    (0..3).for_each(|t| to[4 * t] += soft[v as usize]);
                }
                el
            },
            free: &proj,
            at: &nodes,
            worth: if thin { worth::LAYER } else { worth::AGAIN },
            kin: Some(&kin),
            last: &[],
            changes: true,
        },
        0,
    );
    // By multigrid, helped along by how the parts move as a whole.
    let mut spine = (!system.direct()).then(|| crate::spine::Spine::new(&models.iter().map(|m| (&m.mesh.nodes[..], &m.mesh.tets[..])).collect::<Vec<_>>(), &proj, &nodes, &system));
    // What was linked and resting in the round before.
    let mut linked: (Vec<Link>, Vec<bool>) = Default::default();
    let mut u = vec![0.0; dim];
    let (mut rounds, mut iterations) = (0, 0);
    // How far the part that moved farthest went last round, over its own size.
    let mut went = 0.0;
    // Parts that came off: nothing presses on them any more, and the rest settles without them.
    let mut off = vec![false; models.len()];
    let mut unsettled = 0.0;
    let pushes: f64 = load.chunks(3).map(|f| norm([f[0], f[1], f[2]])).sum();
    let mut cg = CgReport { iterations: 0, rel_residual: 1.0, converged: false, timed_out: false };
    let tightened = bolts.iter().any(|b| b.preload > 0.0);
    // (Of a welded frame, what only lies on it settles as soon without a soft start.)
    let mostly_glued = joints.iter().all(|j| j.glued) || rods.is_empty() && 5 * points.iter().filter(|p| !joints[p.joint].glued).count() <= points.len();
    // First the screws alone, then everything.
    for loaded in if tightened { vec![false, true] } else { vec![true] } {
        if loaded && tightened {
            for (r, b) in rods.iter_mut().zip(bolts) {
                r.from = dot(r.apart(&u), r.way);
                r.pull = b.preload;
            }
        }
        // (Soft first: which points press then settles in a few rounds.)
        let mut firm: &[f64] = if loaded && tightened || mostly_glued { &[1.0] } else { &[0.05, 1.0] };
        // (With nothing that could come apart there is nothing to find out first.)
        let mut last = if rods.is_empty() && rests.is_empty() && joints.iter().all(|j| j.glued) { 0.0 } else { 1.0 };
        // (Once nearly nothing changes sides any more, all the rest is solved to the end.)
        let mut close = false;
        for round in 0..60 {
            rounds += 1;
            let by = firm[0];
            let springs: Vec<([f64; 9], P3)> = points.iter().filter(|p| p.on).map(|p| (p.spring().map(|x| by * x), p.n)).collect();
            let links: Vec<Link> = points
                .iter()
                .filter(|p| p.on)
                .zip(&springs)
                .map(|(p, s)| Link { nodes: p.c.to_vec(), spring: s.0 })
                .chain(rods.iter().map(|r| Link { nodes: r.nodes.clone(), spring: Rod { along: if loaded { r.along } else { 0.0 }, nodes: Vec::new(), ..*r }.spring() }))
                .collect();
            let held: Vec<(u32, [f64; 9])> = rests.iter().zip(&resting).filter(|r| *r.1).map(|(r, _)| (r.0, r.1)).collect();
            if rounds == 1 || links != linked.0 || resting != linked.1 {
                system.relink(&links, &held);
                if let Some(s) = &mut spine {
                    let held: Vec<([(u32, f64); 1], [f64; 9])> = held.iter().map(|h| ([(h.0, 1.0)], h.1)).collect();
                    s.joined(&nodes, held.iter().map(|h| (&h.0[..], h.1)).chain(links.iter().map(|l| (&l.nodes[..], l.spring))));
                }
                linked = (links, resting.clone());
            }
            let on: Vec<&Point> = points.iter().filter(|p| p.on).collect();
            let mut b = if loaded { load.clone() } else { vec![0.0; dim] };
            for (p, (s, _)) in on.iter().zip(&springs) {
                if p.gap != 0.0 {
                    let f = times(s, p.n.map(|x| -p.gap * x));
                    for &(v, c) in &p.c {
                        (0..3).for_each(|k| b[3 * v as usize + k] += c * f[k]);
                    }
                }
            }
            for r in &rods {
                let pull = r.pull - if loaded { r.along * r.from } else { 0.0 };
                for &(v, c) in &r.nodes {
                    (0..3).for_each(|k| b[3 * v as usize + k] -= c * pull * r.way[k]);
                }
            }
            crate::modal::sparse_project(&proj, &mut b);
            let settling = firm.len() > 1 || last > 0.02;
            // (What the loads change is little beside how hard the screws pull: it goes by the
            // loads. How the screws alone settle is only where that starts from. And where most of it
            // still changes sides, ten times rougher changes sides as well.)
            let size = |v: &[f64]| v.iter().map(|x| x * x).sum::<f64>().sqrt();
            let rough = if loaded && tightened { (0.2 * size(&load) / size(&b).max(1e-300)).clamp(1e-6, 1e-3) } else { 1e-3 };
            close |= last <= 0.008 || !loaded;
            let tol = if settling { (10.0 * rough).min(0.01) } else if !close { rough } else if loaded { (0.01 * rough).clamp(1e-6, 1e-5) } else { 1e-4 };
            let aid = |each: Each, r: &[f64], z: &mut [f64]| { spine.iter().for_each(|s| s.go(each, &nodes, r, z)) };
            cg = system.solve_with(&b, &mut u, &CgOptions { tol, max_iter: 3000, deadline: Some(deadline), threads: 0 }, false, spine.is_some().then_some(&aid));
            iterations += cg.iterations;
            if cg.timed_out || Instant::now() > deadline {
                return Err(out_of_time("solving for how the parts press on each other"));
            }
            // What is on the wrong side now, of all that presses.
            let (mut right, mut wrong) = (0.0, 0.0);
            for p in &mut points {
                let j = &joints[p.joint];
                if j.glued || off[j.parts.0] || off[j.parts.1] {
                    continue;
                }
                let s = p.apart(&u);
                let gap = p.gap + dot(s, p.n);
                let press = -p.k * p.area * gap;
                if (press > 0.0) == p.on { right += press.max(0.0) } else { wrong += press.abs() }
                p.on = press > 0.0;
                // (It slides with no more than friction holds it by.)
                let side = norm(std::array::from_fn(|k| s[k] - dot(s, p.n) * p.n[k]));
                let grip = if side > 1e-12 { (j.friction * -gap / side).clamp(0.0, j.friction) } else { j.friction };
                let grip = grip.max(1e-5);
                if p.on {
                    wrong += 0.3 * (p.k * p.area * side * (p.grip - grip)).abs();
                }
                p.grip = grip;
            }
            for (r, on) in rests.iter().zip(&mut resting) {
                let v = 3 * r.0 as usize;
                let into = dot([u[v], u[v + 1], u[v + 2]], r.2);
                let push = into.abs() * dot(times(&r.1, r.2), r.2);
                if (into > 0.0) == *on { right += push * (into > 0.0) as u8 as f64 } else { wrong += push }
                *on = into > 0.0;
            }
            // (A part that only lies there, with nothing on it, never quite settles: thousandths of a
            // newton that change nothing beside the loads.)
            last = if wrong > 0.0 { wrong / (right + wrong).max(if loaded { 0.1 * pushes } else { 0.0 }) } else { 0.0 };
            unsettled = last;
            if dbg {
                eprintln!("  assembly: round {round}{}, firm {by}: {:.3}% of the push on the wrong side, {} iterations, {} of {} points on, {:?}", if loaded { "" } else { " (tightening)" }, 100.0 * last, cg.iterations, points.iter().filter(|p| p.on).count(), points.len(), start.elapsed());
            }
            // One that comes off goes many times farther each round, as ever fewer points touch it:
            // which of them are the last changes nothing.
            let goes = (0..models.len())
                .map(|i| u[3 * from[i] as usize..3 * from[i + 1] as usize].chunks(3).map(|x| norm([x[0], x[1], x[2]])).fold(0.0, f64::max) / far[i])
                .fold(0.0, f64::max);
            if loaded && cg.converged && went > 1.0 && goes > 2.0 * went {
                let more: Vec<usize> = gone(&u).into_iter().filter(|&i| !off[i]).collect();
                if !more.is_empty() {
                    more.iter().for_each(|&i| off[i] = true);
                    if off.iter().all(|o| *o) {
                        break;
                    }
                    for p in points.iter_mut().filter(|p| !joints[p.joint].glued && [joints[p.joint].parts.0, joints[p.joint].parts.1].iter().any(|&i| off[i])) {
                        p.on = false;
                    }
                    went = 0.0;
                    continue;
                }
            }
            went = goes;
            if last < if firm.len() > 1 { 0.05 } else if loaded { 0.008 } else { 0.012 } {
                if firm.len() > 1 {
                    firm = &firm[1..];
                } else if !settling && close {
                    break;
                }
            }
        }
    }
    // (One that nothing holds has no place to settle in: that it goes, more than half its own size,
    // is the answer.)
    // (Pushed on, and in touch with nothing that is held in the end, straight or through others:
    // how far that goes says little when the push is light.)
    let mut kept: Vec<bool> = made.iter().map(|m| !m.2.supports.is_empty()).collect();
    let ties: std::collections::HashSet<(usize, usize)> = points.iter().filter(|p| p.on).map(|p| joints[p.joint].parts).chain(bolts.iter().map(|b| b.parts)).collect();
    while let Some(i) = ties.iter().find_map(|&(a, b)| if kept[a] == kept[b] { None } else if kept[a] { Some(b) } else { Some(a) }) {
        kept[i] = true;
    }
    let pushed = |i: usize| load[3 * from[i] as usize..3 * from[i + 1] as usize].iter().any(|f| f.abs() > 1e-9);
    let mut loose: Vec<usize> = { let g = gone(&u); (0..models.len()).filter(|&i| off[i] || g.contains(&i) || !kept[i] && pushed(i)).collect() };
    if (!cg.converged || unsettled > 0.05) && loose.is_empty() {
        return Err(out_of_time("solving for how the parts press on each other (it did not settle)"));
    }

    let joints_given = joints;
    // What came of it.
    let results = crate::pool::map(models.len(), |i| {
        let (m, size, p) = &made[i];
        fea::result_of(m, p, size, &u[3 * from[i] as usize..3 * from[i + 1] as usize], &cg)
    });
    let joints: Vec<JointResult> = joints
        .iter()
        .enumerate()
        .map(|(j, joint)| {
            let mut r = JointResult { parts: joint.parts, glued: joint.glued, area: (0.0, 0.0), opened: 0.0, opened_at: [0.0; 3], press: 0.0, shear: 0.0, hardest: (0.0, [0.0; 3]), glue: 0.0, slides: 0.0, spots: Vec::new() };
            let (mut push, mut sideways, mut sliding) = ([0.0; 3], [0.0; 3], 0.0);
            for p in points.iter().filter(|p| p.joint == j) {
                let s = p.apart(&u);
                let along = dot(s, p.n);
                let gap = p.gap + along;
                let press = if p.on { -p.k * gap } else { 0.0 };
                let side: P3 = std::array::from_fn(|k| if p.on { -p.k * p.grip * (s[k] - along * p.n[k]) } else { 0.0 });
                if p.gap <= ON {
                    r.area.0 += p.area;
                    let open = if joint.glued { 0.0 } else { gap };
                    if open > r.opened {
                        (r.opened, r.opened_at) = (open, p.at);
                    }
                }
                if p.on {
                    r.area.1 += p.area;
                    r.press += press.max(0.0) * p.area;
                    if !joint.glued && p.grip < 0.99 * joint.friction {
                        sliding += press * p.area;
                    }
                    if press > r.hardest.0 {
                        r.hardest = (press, p.at);
                    }
                    r.glue = r.glue.max(if joint.glued { ((-press).max(0.0).powi(2) + 3.0 * dot(side, side)).sqrt() } else { 0.0 });
                }
                (0..3).for_each(|k| {
                    push[k] += press * p.n[k] * p.area;
                    sideways[k] += side[k] * p.area;
                });
                r.spots.push(Spot { at: p.at, gap, press, area: p.area, push: std::array::from_fn(|k| (press * p.n[k] + side[k]) * p.area) });
            }
            r.shear = norm(sideways);
            r.slides = if r.press > 0.0 { sliding / r.press } else { 0.0 };
            r
        })
        .collect();
    // (Held back by more than friction gives: it slides away, however far the last round took it.)
    for (r, joint) in joints.iter().zip(joints_given) {
        let r: &JointResult = r;
        if !joint.glued && r.press > 0.0 && r.shear > 1.1 * joint.friction * r.press {
            for i in [joint.parts.0, joint.parts.1] {
                if made[i].2.supports.is_empty() && !loose.contains(&i) {
                    loose.push(i);
                }
            }
        }
    }
    loose.sort_unstable();
    let bolts = bolts
        .iter()
        .zip(&rods)
        .map(|(b, r)| {
            let s = r.apart(&u);
            let along = dot(s, r.way);
            BoltResult { name: b.name.clone(), tension: (r.pull + r.along * (along - r.from)).max(0.0), shear: r.across * norm(std::array::from_fn(|k| s[k] - along * r.way[k])) }
        })
        .collect();

    Ok(AssemblyResult { bodies: results, joints, bolts, loose, unsettled, rounds, iterations, time: start.elapsed() })
}
