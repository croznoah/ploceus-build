//! Joints between parts, written in an `assembly` block, and the check that each moving part
//! clears the rest of the design over its whole range of motion.
//!
//! ```text
//! assembly {
//!   lid hinge +x at {y: 32, z: 40} range [0, 110]   "the lid opens"
//!   lid hinge box.pin range [0, 110]                  // axis of a feature (a pin, a hole)
//!   drawer slide +y range [0, 120]
//!   knob hinge +z                                     // turns all the way round
//! }
//! ```
//! Parts are built where they are assembled (the joint's 0); the range is in degrees for a
//! hinge and millimetres for a slide, measured from there.

use crate::value::{PartRef, Value};
use crate::{Ev, Fail, Model};
use panda_geom::{Frame, Vec3, v3};
use panda_kernel::{BoolOp, Body, boolean, mass_props};
use panda_lang::ast::{ExprKind, File, Item, Statement};
use panda_lang::units::trim;
use panda_lang::{Diag, Span};

#[derive(Clone, Debug, PartialEq)]
pub enum JointKind {
    Hinge,
    Slide,
}

/// A part's motion: about (hinge) or along (slide) `axis`, through `point`, over `range`
/// (degrees or millimetres from where the part is built).
#[derive(Clone, Debug)]
pub struct Joint {
    pub part: String,
    pub kind: JointKind,
    pub axis: Vec3,
    pub point: Vec3,
    pub range: (f64, f64),
    pub label: Option<String>,
}

impl Joint {
    /// Where the part is at joint value `v`: the frame taking its built coordinates to world.
    pub fn pose(&self, v: f64) -> Frame {
        match self.kind {
            JointKind::Slide => Frame { origin: self.axis * v, ..Frame::WORLD },
            JointKind::Hinge => {
                let (s, c) = v.to_radians().sin_cos();
                let k = self.axis;
                let rot = |e: Vec3| e * c + k.cross(e) * s + k * (k.dot(e) * (1.0 - c));
                let p = self.point;
                Frame { origin: p - rot(p), x: rot(Vec3::X), y: rot(Vec3::Y), z: rot(Vec3::Z) }
            }
        }
    }
    pub fn unit(&self) -> &'static str {
        if self.kind == JointKind::Hinge { "°" } else { " mm" }
    }
    pub fn describe(&self) -> String {
        let ax = dir_name(self.axis);
        match self.kind {
            JointKind::Hinge => format!(
                "`{}` hinge about {ax} through ({}, {}, {}), {}..{}°",
                self.part,
                trim(r2(self.point.x)),
                trim(r2(self.point.y)),
                trim(r2(self.point.z)),
                trim(self.range.0),
                trim(self.range.1)
            ),
            JointKind::Slide => format!("`{}` slide along {ax}, {}..{} mm", self.part, trim(self.range.0), trim(self.range.1)),
        }
    }
}

fn r2(x: f64) -> f64 {
    (x * 100.0).round() / 100.0
}

fn dir_name(d: Vec3) -> String {
    for (n, a) in [("x", Vec3::X), ("y", Vec3::Y), ("z", Vec3::Z)] {
        if d.dot(a) > 1.0 - 1e-9 {
            return format!("+{n}");
        }
        if d.dot(a) < -1.0 + 1e-9 {
            return format!("-{n}");
        }
    }
    format!("({}, {}, {})", trim(r2(d.x)), trim(r2(d.y)), trim(r2(d.z)))
}

fn err(code: &'static str, msg: impl Into<String>, span: Span) -> Diag {
    Diag::error(code, msg, span)
}

/// Read the assembly blocks into joints.
pub(crate) fn joints(ev: &mut Ev, file: &panda_lang::ast::File) -> Vec<Joint> {
    let mut out = Vec::new();
    for item in &file.items {
        let Item::Assembly { lines, .. } = item else { continue };
        for st in lines {
            match joint(ev, st) {
                Ok(j) => out.push(j),
                Err(d) => ev.diags.push(d),
            }
        }
    }
    out
}

fn joint(ev: &mut Ev, st: &Statement) -> Result<Joint, Diag> {
    let part = st.subject.name.clone();
    let Some(&pi) = ev.part_index.get(&part) else {
        let names: Vec<&str> = ev.part_index.keys().map(|s| s.as_str()).collect();
        let mut d = err("E0570", format!("no part `{part}` to move"), st.subject.span);
        if let Some(s) = panda_lang::diag::suggest(&part, names.iter().copied()) {
            d = d.fix(format!("did you mean `{s}`?"));
        }
        return Err(d);
    };
    let _ = pi;
    let mut kind = None;
    let mut axis: Option<Vec3> = None;
    let mut point: Option<Vec3> = None;
    let mut range: Option<(f64, f64)> = None;
    let val = |ev: &Ev, c: &panda_lang::ast::Clause| -> Result<(Value, Span), Diag> {
        let e = c.value.as_ref().ok_or_else(|| err("E0571", format!("`{}` needs a value", c.kw.name), c.kw.span))?;
        ev.eval(e, None, false).map(|v| (v, e.span)).map_err(|f| match f {
            Fail::D(d) => d,
            _ => err("E0571", "this value depends on a feature that failed", e.span),
        })
    };
    for c in &st.clauses {
        match c.kw.name.as_str() {
            k @ ("hinge" | "slide") => {
                kind = Some(if k == "hinge" { JointKind::Hinge } else { JointKind::Slide });
                let (v, s) = val(ev, c)?;
                match v {
                    Value::Dir(d) => axis = Some(dir_vec(&d)),
                    // The axis of a feature: a pin, a hole, a boss.
                    Value::Feature(pr, f) | Value::Faces(pr, f, _) => {
                        let owner = match pr {
                            PartRef::Other(i) => i,
                            PartRef::Current => return Err(err("E0572", "name the part the feature is on: `box.pin`", s)),
                        };
                        let fi = ev.parts[owner].feats.iter().find(|x| x.name == f).ok_or_else(|| err("E0572", format!("`{f}` did not build"), s))?;
                        let fr = fi.instances[0].frame;
                        axis = Some(fr.z);
                        point = point.or(Some(fr.origin));
                    }
                    other => {
                        return Err(err("E0572", format!("`{k}` takes a direction (+x, -y, z) or a feature whose axis it turns about, got {}", other.describe()), s)
                            .fix(format!("e.g. `{part} {k} +x at {{y: 30, z: 40}} range [0, 110]`")));
                    }
                }
            }
            "at" => {
                let (v, s) = val(ev, c)?;
                point = Some(match v {
                    Value::Point(p) => p,
                    Value::Record(fields) => {
                        let g = |n: &str| fields.iter().find(|(k, _)| k == n).and_then(|(_, v)| if let Value::Num(x, _) = v { Some(*x) } else { None }).unwrap_or(0.0);
                        v3(g("x"), g("y"), g("z"))
                    }
                    other => return Err(err("E0573", format!("`at` takes the point the axis goes through, like {{y: 30, z: 40}}, got {}", other.describe()), s)),
                });
            }
            "range" => {
                let (v, s) = val(ev, c)?;
                let nums: Vec<f64> = match &v {
                    Value::List(xs) => xs.iter().filter_map(|x| if let Value::Num(n, _) = x { Some(*n) } else { None }).collect(),
                    Value::Size(xs) => xs.clone(),
                    _ => vec![],
                };
                if nums.len() != 2 || nums[0] >= nums[1] {
                    return Err(err("E0574", format!("`range` takes [from, to] with from < to, got {}", v.describe()), s).fix("e.g. `range [0, 110]` (degrees for a hinge, mm for a slide)"));
                }
                range = Some((nums[0], nums[1]));
            }
            other => {
                return Err(err("E0575", format!("`{other}` does not belong in an assembly line"), c.kw.span)
                    .fix(format!("an assembly line is `{part} hinge +x at {{…}} range [0, 110]` or `{part} slide +y range [0, 50]`")));
            }
        }
    }
    let Some(kind) = kind else {
        return Err(err("E0576", format!("how does `{part}` move?"), st.span).fix(format!("`{part} hinge +x at {{y: 30, z: 40}} range [0, 110]` or `{part} slide +y range [0, 50]`")));
    };
    let axis = axis.unwrap_or(Vec3::Z).normalized();
    let range = match (range, &kind) {
        (Some(r), _) => r,
        (None, JointKind::Hinge) => (0.0, 360.0),
        (None, JointKind::Slide) => return Err(err("E0574", "how far does it slide? add `range [from, to]` in mm", st.span)),
    };
    // Statement spans of subject lines; keep the point on the axis nearest the origin
    // tidy for a slide (it has none).
    let point = if kind == JointKind::Slide { Vec3::ZERO } else { point.unwrap_or(Vec3::ZERO) };
    let _ = ExprKind::Name(String::new());
    Ok(Joint { part, kind, axis, point, range, label: st.label.clone() })
}

fn dir_vec(d: &str) -> Vec3 {
    let s = if d.starts_with('-') { -1.0 } else { 1.0 };
    match d.trim_start_matches(['+', '-']) {
        "x" => Vec3::X * s,
        "y" => Vec3::Y * s,
        _ => Vec3::Z * s,
    }
}

fn overlap(a: &Body, b: &Body) -> Option<(f64, Vec3)> {
    let (alo, ahi) = a.bounds()?;
    let (blo, bhi) = b.bounds()?;
    let gap = 1e-6;
    if alo.x >= bhi.x - gap || blo.x >= ahi.x - gap || alo.y >= bhi.y - gap || blo.y >= ahi.y - gap || alo.z >= bhi.z - gap || blo.z >= ahi.z - gap {
        return None;
    }
    let common = boolean(a, b, BoolOp::Intersect).ok()?;
    let mp = mass_props(&common);
    (mp.volume > 1e-2).then_some((mp.volume, mp.centroid))
}

/// Move each jointed part through its range and report what it runs into.
pub(crate) fn check(ev: &mut Ev, file: &panda_lang::ast::File, model: &mut Model, joints: &[Joint]) -> usize {
    let spans: Vec<(String, Span)> = file
        .items
        .iter()
        .filter_map(|i| if let Item::Assembly { lines, .. } = i { Some(lines) } else { None })
        .flatten()
        .map(|s| (s.subject.name.clone(), s.span))
        .collect();
    let mut checked = 0;
    for (ji, j) in joints.iter().enumerate() {
        let Some(&pi) = ev.part_index.get(&j.part) else { continue };
        let Some(body) = ev.parts.get(pi).and_then(|p| p.body.clone()) else { continue };
        let span = spans.get(ji).map(|s| s.1).unwrap_or_default();
        // Parts that move with this one (another joint on the same part is a different
        // motion; parts are checked against everything that stays put).
        let others: Vec<(String, Body)> = ev.parts.iter().enumerate().filter(|(k, _)| *k != pi).filter_map(|(_, p)| Some((p.name.clone(), p.body.clone()?))).collect();
        let steps = if j.kind == JointKind::Hinge { 36 } else { 24 };
        let at = |k: usize| j.range.0 + (j.range.1 - j.range.0) * k as f64 / steps as f64;
        let mut hits: Vec<(String, f64, f64, f64, Vec3)> = Vec::new(); // part, from, to, worst volume, where
        for (name, ob) in &others {
            let mut run: Option<(f64, f64, f64, Vec3)> = None;
            for k in 0..=steps {
                let v = at(k);
                let moved = body.placed(&j.pose(v));
                if let Some((vol, c)) = overlap(&moved, ob) {
                    run = Some(match run {
                        None => (v, v, vol, c),
                        Some((a, _, w, wc)) => (a, v, w.max(vol), if vol > w { c } else { wc }),
                    });
                }
            }
            if let Some((mut a, b, w, c)) = run {
                // Find where it first touches, between the last free step and the first hit.
                let first = (0..=steps).map(at).find(|v| (*v - a).abs() < 1e-9).unwrap_or(a);
                if first > j.range.0 {
                    let (mut lo, mut hi) = (first - (j.range.1 - j.range.0) / steps as f64, first);
                    for _ in 0..6 {
                        let m = (lo + hi) / 2.0;
                        if overlap(&body.placed(&j.pose(m)), ob).is_some() { hi = m } else { lo = m }
                    }
                    a = hi;
                }
                hits.push((name.clone(), a, b, w, c));
            }
        }
        checked += 1;
        let u = j.unit();
        if hits.is_empty() {
            model.notes.push(format!("motion: {}: moves freely, hits nothing", j.describe()));
        } else {
            for (name, a, b, w, c) in hits {
                let at0 = a <= j.range.0 + 1e-9;
                let msg = format!(
                    "`{}` runs into `{name}` {} ({} mm³ at most, near ({}, {}, {}))",
                    j.part,
                    if at0 && b >= j.range.1 - 1e-9 {
                        format!("over its whole {}..{}{u}", trim(j.range.0), trim(j.range.1))
                    } else if at0 {
                        format!("from {}{u} to {}{u}", trim(j.range.0), trim(r2(b)))
                    } else {
                        format!("from {}{u} on (free up to there)", trim(r2(a)))
                    },
                    trim(r2(w)),
                    trim(r2(c.x)),
                    trim(r2(c.y)),
                    trim(r2(c.z))
                );
                ev.diags.push(
                    Diag::warning("W0570", msg, span)
                        .path(j.part.clone())
                        .fix("make room for the motion (clearance, a chamfer or rounded edge where it swings past, the hinge axis further out), or limit `range`"),
                );
            }
            model.notes.push(format!("motion: {}: see W0570", j.describe()));
        }
    }
    checked
}

/// A body's coarse mesh for rays, and sample points just inside it: a few per triangle,
/// nudged in from the surface so rays from them do not graze the faces they lie on.
fn samples(b: &Body) -> (crate::checks::Bvh, Vec<Vec3>) {
    let m = panda_kernel::tessellate(b, &panda_kernel::MeshParams { chord_tol: 0.05, max_angle: 0.3 });
    let mut out = Vec::new();
    for t in &m.triangles {
        let [a, b, c] = t.map(|i| m.positions[i as usize]);
        let n = (b - a).cross(c - a);
        let len = n.length();
        if len < 1e-12 {
            continue;
        }
        let inward = -n / len * 0.02;
        let g = (a + b + c) / 3.0;
        for p in [g, (g + a) / 2.0, (g + b) / 2.0, (g + c) / 2.0] {
            out.push(p + inward);
        }
    }
    (crate::checks::Bvh::new(m), out)
}

/// Does `a` moving along `d` run into `b`? Points of `a` cast forward onto `b`'s mesh, points
/// of `b` cast backward onto `a`'s (vertex-ray blocking test on samples of both surfaces).
fn blocked(a: &crate::checks::Bvh, sa: &[Vec3], b: &crate::checks::Bvh, sb: &[Vec3], d: Vec3, ba: (Vec3, Vec3), bb: (Vec3, Vec3)) -> bool {
    let tol = 0.05;
    // Only points whose sweep can reach the other's box.
    let ahead = |p: Vec3, dir: Vec3, (lo, hi): (Vec3, Vec3)| -> bool {
        (0..3).all(|k| {
            let (pk, dk, l, h) = (p[k], dir[k], lo[k] - 1e-6, hi[k] + 1e-6);
            if dk.abs() < 0.5 { pk >= l && pk <= h } else if dk > 0.0 { pk <= h } else { pk >= l }
        })
    };
    sa.iter().any(|&p| ahead(p, d, bb) && b.first_hit(p, d, tol).is_some()) || sb.iter().any(|&p| ahead(p, -d, ba) && a.first_hit(p, -d, tol).is_some())
}

/// Parts that sit together but cannot be pulled apart in any straight line along x, y or z:
/// printed separately they cannot be put together (a pin fused inside a closed bore, a lid
/// trapped under a lip). Printed in place, every gap between them must print open.
pub(crate) fn locked(ev: &mut Ev, file: &File) {
    let spans: Vec<Span> = file.items.iter().filter_map(|i| if let Item::Part(p) = i { Some(p.name.span) } else { None }).collect();
    let n = ev.parts.len().min(spans.len());
    let mut cache: Vec<Option<(crate::checks::Bvh, Vec<Vec3>)>> = (0..n).map(|_| None).collect();
    let dirs = [v3(1.0, 0.0, 0.0), v3(-1.0, 0.0, 0.0), v3(0.0, 1.0, 0.0), v3(0.0, -1.0, 0.0), v3(0.0, 0.0, 1.0), v3(0.0, 0.0, -1.0)];
    for i in 0..n {
        for j in i + 1..n {
            if ev.parts[i].reference && ev.parts[j].reference {
                continue;
            }
            let (Some(a), Some(b)) = (&ev.parts[i].body, &ev.parts[j].body) else { continue };
            let (Some(ba), Some(bb)) = (a.bounds(), b.bounds()) else { continue };
            // Only parts whose boxes meet (one inside, around or against the other).
            let gap = (0..3).map(|k| (ba.0[k] - bb.1[k]).max(bb.0[k] - ba.1[k])).fold(f64::MIN, f64::max);
            if gap > 0.5 {
                continue;
            }
            // A lid screwed onto a jar comes off by unscrewing.
            if crate::checks::screwed(ev, i, j) {
                continue;
            }
            let (na, nb) = (ev.parts[i].name.clone(), ev.parts[j].name.clone());
            // Overlapping parts are reported already (W0520).
            if ev.diags.iter().any(|g| g.code == "W0520" && g.message.contains(&format!("`{na}`")) && g.message.contains(&format!("`{nb}`"))) {
                continue;
            }
            if cache[i].is_none() {
                cache[i] = Some(samples(a));
            }
            if cache[j].is_none() {
                cache[j] = Some(samples(b));
            }
            let ((ta, sa), (tb, sb)) = (cache[i].as_ref().unwrap(), cache[j].as_ref().unwrap());
            if dirs.iter().any(|&d| !blocked(ta, sa, tb, sb, d, ba, bb)) {
                continue;
            }
            let (lo, hi) = ((0..3).map(|k| ba.0[k].max(bb.0[k])).collect::<Vec<_>>(), (0..3).map(|k| ba.1[k].min(bb.1[k])).collect::<Vec<_>>());
            ev.diags.push(
                Diag::warning(
                    "W0577",
                    format!(
                        "`{nb}` and `{na}` are locked together: neither comes off the other in a straight line along x, y or z (they interlock around x {}..{}, y {}..{}, z {}..{}). Printed as separate parts they cannot be put together",
                        trim(r2(lo[0])), trim(r2(hi[0])), trim(r2(lo[1])), trim(r2(hi[1])), trim(r2(lo[2])), trim(r2(hi[2]))
                    ),
                    spans[j],
                )
                .fix("make a way in: a separate pin pushed in from the end, an open-sided (C-shaped) knuckle that snaps on, or a lip it slides past; or, if they are printed together already assembled (print in place), keep every gap between them at least 0.3 mm"),
            );
        }
    }
}
