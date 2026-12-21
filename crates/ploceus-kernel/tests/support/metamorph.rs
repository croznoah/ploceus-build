//! Metamorphic relations for the kernel fuzz: equivalent inputs must give equivalent results.
//!
//! A boolean case (two bodies) is run again in forms whose answer is known from the case's
//! own: operands swapped (union and intersection), both moved rigidly by an odd rotation and a
//! translation, both scaled uniformly, each combined with itself, both converted to exact
//! NURBS, built on one thread instead of several, and built with every result cache cold.
//! The blend families (`blendgen`) add their own: the same edges in another order (a closed
//! chain started from another edge, the list reversed) and the base moved rigidly.
//!
//! What a relation finds, by class:
//!
//! - `differs` (a failure): both forms built valid solids whose volume or area disagree by
//!   more than the kernel's resolution allows (`resolution`), so one of them is wrong.
//! - `failed` (a failure): the variant failed where the case did not (an invalid solid, a
//!   kernel-bug message, a panic).
//! - `asymmetric` (an investigation case): one form built and the other refused. Each is safe
//!   on its own (a refusal is allowed), but equivalent inputs must not split: operand-order
//!   asymmetry is how near:0xa001:1465 was found (the union refused, the swapped union built).
//! - `drift` (an investigation case): both built, and the volumes differ by more than
//!   round-off but within the kernel's resolution (a snap applied to one operand order and not
//!   the other, say).
//! - `topology` (an investigation case): both built with the same volume and area, but
//!   different face, edge or vertex counts.
//!
//! Every finding has a signature: the relation, the operation, the class and the refusal or
//! failure message without its numbers. Investigations are persisted with it (fuzz_nightly
//! `--investigate`), so one cause found on many cases reads as one line.

#![allow(dead_code)]

use super::fuzzgen::*;
use ploceus_geom::{Frame, Vec3, v3};
use ploceus_kernel::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Relation {
    /// union(b, a) and intersect(b, a) against union(a, b) and intersect(a, b).
    Swap,
    /// Both operands rotated by an odd angle about an odd axis and translated.
    Rigid,
    /// Both operands scaled uniformly (rebuilt from scaled shapes).
    Scale,
    /// union(a, a) = a, intersect(a, a) = a, subtract(a, a) = nothing.
    SelfOp,
    /// Both operands' analytic faces as exact NURBS.
    Nurbs,
    /// One worker thread against several.
    Threads,
    /// Every result cache cold against warm.
    Cache,
    /// Blends: the same edges in another order.
    EdgeOrder,
}

impl Relation {
    pub const ALL: [Relation; 8] = [Relation::Swap, Relation::Rigid, Relation::Scale, Relation::SelfOp, Relation::Nurbs, Relation::Threads, Relation::Cache, Relation::EdgeOrder];
    pub fn name(self) -> &'static str {
        match self {
            Relation::Swap => "swap",
            Relation::Rigid => "rigid",
            Relation::Scale => "scale",
            Relation::SelfOp => "self",
            Relation::Nurbs => "nurbs",
            Relation::Threads => "threads",
            Relation::Cache => "cache",
            Relation::EdgeOrder => "order",
        }
    }
    pub fn parse(s: &str) -> Option<Relation> {
        Relation::ALL.into_iter().find(|r| r.name() == s)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Class {
    Differs,
    Failed,
    Asymmetric,
    Drift,
    Topology,
}

impl Class {
    pub fn name(self) -> &'static str {
        match self {
            Class::Differs => "differs",
            Class::Failed => "failed",
            Class::Asymmetric => "asymmetric",
            Class::Drift => "drift",
            Class::Topology => "topology",
        }
    }
    /// A failure (one of the results is wrong), as opposed to a case to investigate.
    pub fn is_failure(self) -> bool {
        matches!(self, Class::Differs | Class::Failed)
    }
}

/// One operation's result, as the relations compare it.
#[derive(Debug, Clone)]
pub enum Res {
    Solid { vol: f64, area: f64, centroid: Vec3, faces: usize, edges: usize, verts: usize },
    Empty,
    Refused(String),
    Failed(String),
}

impl Res {
    pub fn of_body(r: &Body) -> Res {
        let mp = mass_props(r);
        let (v, e, f, _, _) = r.counts();
        Res::Solid { vol: mp.volume, area: mp.area, centroid: mp.centroid, faces: f, edges: e, verts: v }
    }
    fn short(&self) -> String {
        match self {
            Res::Solid { vol, area, faces, edges, verts, .. } => format!("solid {vol:.6} mm3, {area:.5} mm2, {faces}f/{edges}e/{verts}v"),
            Res::Empty => "empty".into(),
            Res::Refused(m) => format!("refused: {m}"),
            Res::Failed(m) => format!("FAILED: {m}"),
        }
    }
    pub fn is_refused(&self) -> bool {
        matches!(self, Res::Refused(_))
    }
}

/// The result of a kernel call, checked as the fuzz checks every result: a valid closed
/// solid with a watertight mesh, the empty result, a refusal in plain words, or a failure.
/// Panics are caught.
pub fn res_of(f: impl FnOnce() -> Result<Body, KernelError>, plain: fn(&str) -> bool) -> Res {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)) {
        Err(_) => Res::Failed("panicked".into()),
        Ok(Ok(r)) => match valid(&r) {
            Ok(()) => Res::of_body(&r),
            Err(e) => Res::Failed(e),
        },
        Ok(Err(e)) if e.message == "the result is empty" => Res::Empty,
        Ok(Err(e)) if plain(&e.message) => Res::Refused(e.message),
        Ok(Err(e)) => Res::Failed(e.to_string()),
    }
}

pub fn bool_res(a: &Body, b: &Body, op: BoolOp) -> Res {
    res_of(|| feature_boolean(a, b, op), plain_refusal)
}

/// A message without its numbers, for grouping (as fuzz_nightly's refusal reasons).
pub fn kind(m: &str) -> String {
    let k: String = m.chars().filter(|c| !c.is_ascii_digit() && *c != '.' && *c != '-').collect();
    let k = k.split(" near ").next().unwrap_or("").split(" (fix").next().unwrap_or("");
    k.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(90).collect()
}

#[derive(Debug, Clone)]
pub struct Finding {
    pub relation: Relation,
    /// The operation compared ("union", "fillet", ...).
    pub op: String,
    pub class: Class,
    pub detail: String,
    /// What groups findings with one cause: relation, operation, class and message kind.
    pub signature: String,
}

impl Finding {
    pub fn tag(&self) -> String {
        // FNV-1a of the signature: a short stable name for the group.
        let h = self.signature.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3));
        format!("mm-{:08x}", h as u32)
    }
}

/// How far two results of equivalent inputs may differ.
#[derive(Clone, Copy, Debug)]
pub struct Tol {
    /// Relative volume and area difference that is round-off (no finding).
    pub rel: f64,
    /// Scale of the variant: its volume is k^3 and its area k^2 times the case's.
    pub k: f64,
    /// The centroid of the variant is this frame applied to the case's (rigid moves).
    pub frame: Option<Frame>,
}

impl Tol {
    pub fn exact() -> Tol {
        Tol { rel: 1e-9, k: 1.0, frame: None }
    }
    pub fn round_off() -> Tol {
        Tol { rel: 1e-7, k: 1.0, frame: None }
    }
}

/// How far the kernel may move a face and still call the result right: its linear tolerance
/// is 1e-5 mm, but near-coincident operands are snapped together by up to 1e-4 mm
/// (`near_snap`), so a face of either result may sit that far from the exact one.
pub const MOVE: f64 = 1e-4;

/// The volume two valid results of one request may differ by and both be right: every face
/// of either may sit `MOVE` off, so the volumes are known to area x MOVE each, plus the
/// relative round-off.
pub fn resolution(vol: f64, area: f64, rel: f64) -> f64 {
    2.0 * area * MOVE + rel * vol.abs()
}

/// Compares the case's result `base` with the variant's `var` under `tol`.
pub fn compare(relation: Relation, op: &str, base: &Res, var: &Res, tol: Tol) -> Option<Finding> {
    let mk = |class: Class, key: &str, detail: String| Finding {
        relation,
        op: op.to_string(),
        class,
        signature: format!("{}:{op}:{}:{}", relation.name(), class.name(), key),
        detail,
    };
    let both = || format!("case {} / variant {}", base.short(), var.short());
    let (k2, k3) = (tol.k * tol.k, tol.k * tol.k * tol.k);
    match (base, var) {
        // A failure of the case itself is the base check's to report.
        (Res::Failed(_), _) => None,
        (_, Res::Failed(m)) => Some(mk(Class::Failed, &kind(m), both())),
        (Res::Refused(_), Res::Refused(_)) | (Res::Empty, Res::Empty) => None,
        (Res::Refused(m), _) => Some(mk(Class::Asymmetric, &format!("case refuses: {}", kind(m)), both())),
        (_, Res::Refused(m)) => Some(mk(Class::Asymmetric, &format!("variant refuses: {}", kind(m)), both())),
        (Res::Solid { vol, area, .. }, Res::Empty) | (Res::Empty, Res::Solid { vol, area, .. }) => {
            // An empty result against a sliver within the resolution is still a disagreement
            // on whether there is a solid: a drift, not a wrong volume.
            let class = if vol.abs() <= resolution(0.0, *area, 0.0) + 1e-6 { Class::Drift } else { Class::Differs };
            Some(mk(class, "solid against empty", both()))
        }
        (Res::Solid { vol: v0, area: a0, centroid: c0, faces: f0, edges: e0, verts: n0 }, Res::Solid { vol: v1, area: a1, centroid: c1, faces: f1, edges: e1, verts: n1 }) => {
            let (v1, a1) = (v1 / k3, a1 / k2);
            let dv = (v1 - v0).abs();
            let da = (a1 - a0).abs();
            let round = tol.rel * (v0.abs() + 1.0);
            let res = resolution(*v0, a0.max(a1), tol.rel);
            // The centroid moves with the operands (scaled by k, or by the rigid frame).
            let want_c = match &tol.frame {
                Some(fr) => fr.to_world(*c0),
                None => *c0 * tol.k,
            };
            let dc = (want_c - *c1).length() / tol.k;
            let detail = || format!("volume {v0:.9} vs {v1:.9} (diff {dv:.3e}), area {a0:.7} vs {a1:.7} (diff {da:.3e}), centroid off by {dc:.3e}, counts {f0}f/{e0}e/{n0}v vs {f1}f/{e1}e/{n1}v");
            // Below 1e-6 mm3 (the floor a sliver against empty is judged by above) two slivers
            // are the same answer: near 2 of seed 0x3e7a0001 under the odd rotation gives
            // 1e-9 or 1e-7 mm3 depending on the platform's rounding.
            if dv > res + 1e-6 {
                return Some(mk(Class::Differs, "volume", detail()));
            }
            // Equal volumes and different areas: a sliver at the tolerance (two faces 1e-5 mm
            // apart taken as touching one way and as overlapping the other) adds or removes a
            // lens of area without volume. Investigate; the volume says neither is wrong.
            if da > tol.rel * a0 + 1e-3 * a0.sqrt() {
                return Some(mk(Class::Drift, "area at equal volume", detail()));
            }
            // A centroid means something only for a solid thicker than the resolution.
            let solid = v0.abs() > 100.0 * resolution(0.0, *a0, 0.0);
            if dv > round || solid && dc > 1e-6 * (1.0 + c0.length()) + MOVE * a0 / v0.abs() {
                return Some(mk(Class::Drift, if dv > round { "volume within resolution" } else { "centroid" }, detail()));
            }
            if (f0, e0, n0) != (f1, e1, n1) {
                let key = format!("faces {:+} edges {:+} vertices {:+}", *f1 as i64 - *f0 as i64, *e1 as i64 - *e0 as i64, *n1 as i64 - *n0 as i64);
                return Some(mk(Class::Topology, &key, detail()));
            }
            None
        }
    }
}

/// The odd rigid moves the `rigid` relation uses, one picked per case: an odd axis and angle
/// with a translation, quarter and half turns (exact in floating point only for some faces),
/// and a turn about z alone.
/// `PLOCEUS_FUZZ_FRAME=k` picks move k for every case (to see which moves a case fails under).
pub fn rigid_frame(pick: u64) -> (Frame, &'static str) {
    let pick = std::env::var("PLOCEUS_FUZZ_FRAME").ok().and_then(|s| s.parse().ok()).unwrap_or(pick);
    let t = v3(13.7, -5.1, 2.9);
    match pick % 4 {
        0 => {
            // Rotation by 0.7 rad about (0.31, -0.57, 0.76): build the rotated axes by Rodrigues.
            let axis = v3(0.31, -0.57, 0.76).normalized();
            let rot = |v: Vec3, a: f64| v * a.cos() + axis.cross(v) * a.sin() + axis * (axis.dot(v) * (1.0 - a.cos()));
            (Frame::new(t, rot(Vec3::Z, 0.7), rot(Vec3::X, 0.7)), "0.7 rad about (0.31, -0.57, 0.76), moved (13.7, -5.1, 2.9)")
        }
        1 => (Frame::new(t, Vec3::Z, Vec3::Y), "quarter turn about z, moved"),
        2 => (Frame::new(v3(-3.3, 7.1, 0.4), -Vec3::Z, Vec3::X), "half turn about x, moved"),
        _ => {
            let a: f64 = 1.234;
            (Frame::new(v3(0.0, 0.0, 0.0), Vec3::Z, v3(a.cos(), a.sin(), 0.0)), "1.234 rad about z")
        }
    }
}

pub const SCALES: [f64; 3] = [0.5, 2.0, 3.7];

const OPS: [(BoolOp, &str); 3] = [(BoolOp::Union, "union"), (BoolOp::Intersect, "intersect"), (BoolOp::Subtract, "subtract")];

/// Runs `relations` on case `c`; `base` holds the case's own result for each of OPS (worked
/// out here when None). Returns the findings, at most one per relation and operation.
pub fn check_relations(c: &Case, relations: &[Relation]) -> Vec<Finding> {
    let mut out = Vec::new();
    let base: Vec<Res> = OPS.iter().map(|&(op, _)| bool_res(&c.a, &c.b, op)).collect();
    for &rel in relations {
        match rel {
            Relation::Swap => {
                for (k, &(op, name)) in OPS.iter().enumerate().take(2) {
                    let v = bool_res(&c.b, &c.a, op);
                    out.extend(compare(rel, name, &base[k], &v, Tol::round_off()));
                }
            }
            Relation::Rigid => {
                let (fr, _) = rigid_frame(c.index);
                let (a, b) = (c.a.placed(&fr), c.b.placed(&fr));
                for (k, &(op, name)) in OPS.iter().enumerate() {
                    let v = bool_res(&a, &b, op);
                    out.extend(compare(rel, name, &base[k], &v, Tol { rel: 1e-7, k: 1.0, frame: Some(fr) }));
                }
            }
            Relation::Scale => {
                // Gaps of the near family are set against the kernel's absolute tolerance:
                // scaling them is not an equivalent input.
                if c.family == Family::Near {
                    continue;
                }
                let k = SCALES[(c.index % SCALES.len() as u64) as usize];
                let Some(sc) = make_case_scaled(c.family, c.seed, c.index, k) else { continue };
                for (i, &(op, name)) in OPS.iter().enumerate() {
                    let v = bool_res(&sc.a, &sc.b, op);
                    out.extend(compare(rel, name, &base[i], &v, Tol { rel: 1e-7, k, frame: None }));
                }
            }
            Relation::SelfOp => {
                for (body, who) in [(&c.a, "a"), (&c.b, "b")] {
                    let me = Res::of_body(body);
                    for (op, name) in [(BoolOp::Union, "union"), (BoolOp::Intersect, "intersect")] {
                        let v = bool_res(body, body, op);
                        out.extend(compare(rel, &format!("{name}({who},{who})"), &me, &v, Tol::round_off()));
                    }
                    let v = bool_res(body, body, BoolOp::Subtract);
                    out.extend(compare(rel, &format!("subtract({who},{who})"), &Res::Empty, &v, Tol::round_off()));
                }
            }
            Relation::Nurbs => {
                // The spline family already compares with its analytic twin.
                if c.twin.is_some() {
                    continue;
                }
                let curves = c.index % 2 == 0;
                let (a, b) = (as_splines(&c.a, curves), as_splines(&c.b, curves));
                for (k, &(op, name)) in OPS.iter().enumerate() {
                    let v = bool_res(&a, &b, op);
                    // Spline faces are integrated numerically: round-off is looser.
                    out.extend(compare(rel, name, &base[k], &v, Tol { rel: 1e-6, k: 1.0, frame: None }));
                }
            }
            Relation::Threads => {
                for (k, &(op, name)) in OPS.iter().enumerate() {
                    let one = ploceus_kernel::par::with_threads(1, || bool_res(&c.a, &c.b, op));
                    out.extend(compare(rel, &format!("{name} 1 vs N"), &base[k], &one, Tol::exact()));
                }
            }
            Relation::Cache => {
                for (k, &(op, name)) in OPS.iter().enumerate() {
                    let cold = ploceus_kernel::pair_cache::cold(|| bool_res(&c.a, &c.b, op));
                    let warm = bool_res(&c.a, &c.b, op);
                    out.extend(compare(rel, &format!("{name} warm vs cold"), &cold, &warm, Tol::exact()));
                    out.extend(compare(rel, &format!("{name} first vs cold"), &base[k], &cold, Tol::exact()));
                }
            }
            Relation::EdgeOrder => {}
        }
    }
    out
}
