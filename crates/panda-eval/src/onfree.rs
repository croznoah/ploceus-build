//! Features on free-form faces: a revolved spline's side, a smooth loft's or sweep's side, a
//! fillet's rolling-ball face. Such a face has no closed-form frame, so a spot on it is found
//! from the coordinates the agent gives: a line through them (along the coordinate left out,
//! out from the feature's axis at an `angle`, or along the face's normal) is cut with the
//! face, and the outermost hit is the spot. Its frame stands on the surface there: z along
//! the outward normal, y up the face (along the feature's axis, as on a cylinder), x round it.

use crate::Fail;
use crate::expr::{R, as_len};
use crate::value::Value;
use panda_geom::{Frame, Surface, Vec2, Vec3, v2, v3};
use panda_kernel::{Body, FaceId};
use panda_lang::Diag;
use panda_lang::diag::Span;
use panda_lang::units::trim;

/// Free-form faces as a placement target.
#[derive(Clone, Debug)]
pub(crate) struct FreePlace {
    /// The faces (one face a later feature may have split into several).
    pub faces: Vec<FaceId>,
    /// The feature's own frame: `angle` goes round its z, from its x (as on a cylinder), and
    /// "up the face" is along its z.
    pub axis: Frame,
    /// The spot a feature takes without `at`.
    pub mid: Frame,
    /// The faces' box, for saying where they are.
    pub lo: Vec3,
    pub hi: Vec3,
    /// What the face is ("spline surface"), for messages.
    pub kind: &'static str,
}

fn err(code: &'static str, msg: impl Into<String>, s: Span) -> Fail {
    Fail::D(Diag::error(code, msg, s))
}

/// The faces' (u, v) for a point on (or very near) face `f`.
fn uv_on(b: &Body, f: FaceId, p: Vec3) -> Vec2 {
    let s = b.surface_of(f);
    let uv = s.project(p);
    match s {
        Surface::Spline(sp) => {
            let (u, v) = sp.newton_project(p, uv.x, uv.y);
            v2(u, v)
        }
        _ => uv,
    }
}

/// The frame standing on face `f` at point `p` (on it): z the outward normal, y up the face
/// along `axis.z` (or, where the face looks along the axis, along the axis's y), x = y x z.
pub(crate) fn frame_on(b: &Body, f: FaceId, p: Vec3, axis: &Frame) -> Frame {
    let uv = uv_on(b, f, p);
    let n = b.face_normal(f, uv.x, uv.y);
    let origin = b.surface_of(f).eval(uv.x, uv.y);
    let up = axis.z - n * axis.z.dot(n);
    let y = if up.length() > 1e-3 { up.normalized() } else { (axis.y - n * axis.y.dot(n)).normalized() };
    Frame { origin, x: y.cross(n), y, z: n }
}

/// Where the line `o + t d` meets the faces, as (t, face), in order of t.
fn line_hits(b: &Body, faces: &[FaceId], o: Vec3, d: Vec3) -> Vec<(f64, FaceId)> {
    let mut out = Vec::new();
    for &f in faces {
        let s = b.surface_of(f);
        let ts = panda_kernel::intersect::ray_surface(o, d, s);
        if std::env::var_os("PANDA_FREE_DEBUG").is_some() {
            eprintln!("face {f:?} {} ts {ts:?}", b.faces[f.ix()].tag);
        }
        if ts.is_empty() {
            continue;
        }
        let loops = panda_kernel::uvpoly::face_loops(b, f);
        let poly = panda_kernel::uvpoly::FacePoly::new(&loops, s);
        for t in ts {
            let uv = poly.unwrap_u(s, s.project(o + d * t));
            let period = s.u_period().unwrap_or(0.0);
            // On a seam the point may sit at either end of the face's u range, or exactly on
            // the seam's line: try a hair either side too.
            let mut cands = vec![uv];
            if period > 0.0 {
                for du in [0.0, 1e-7, -1e-7] {
                    for k in [-1.0, 0.0, 1.0] {
                        cands.push(v2(uv.x + du + k * period, uv.y));
                    }
                }
            }
            if cands.iter().any(|&q| panda_kernel::uvpoly::loops_contain(&loops, q) != Some(false)) {
                out.push((t, f));
            }
        }
    }
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
    out
}

/// The free-form faces `ids` (all of one feature's face) as a placement target, or None when
/// they have no area (nothing to stand on).
pub(crate) fn free_place(b: &Body, ids: &[FaceId], axis: Frame) -> Option<FreePlace> {
    let f0 = *ids.first()?;
    let axis = canonical(axis);
    let (lo, hi) = ids.iter().filter_map(|&f| b.bulge_bounds(f).or_else(|| face_box(b, f))).fold((v3(f64::INFINITY, f64::INFINITY, f64::INFINITY), v3(f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY)), |(a, z), (l, h)| (a.min(l), z.max(h)));
    if !lo.x.is_finite() {
        return None;
    }
    let size = (hi - lo).length().max(1.0);
    let mesh = panda_kernel::tessellate(b, &panda_kernel::MeshParams { chord_tol: 2e-3 * size, max_angle: 0.3 });
    let (mut area, mut c, mut nsum) = (0.0, Vec3::ZERO, Vec3::ZERO);
    for (t, f) in mesh.triangles.iter().zip(&mesh.tri_face) {
        if ids.contains(f) {
            let [p, q, r] = t.map(|i| mesh.positions[i as usize]);
            let x = (q - p).cross(r - p);
            area += x.length() / 2.0;
            c = c + (p + q + r) * (x.length() / 6.0);
            nsum = nsum + x * 0.5;
        }
    }
    if area <= 0.0 {
        return None;
    }
    let c = c * (1.0 / area);
    let kind = b.surface_of(f0).kind();
    let mut fp = FreePlace { faces: ids.to_vec(), axis, mid: axis, lo, hi, kind };
    // A face that mostly looks one way (a dome, a bulge): the spot straight out from its
    // middle. One that wraps round its axis (a revolved side): at angle 0, half way up.
    let mid = if nsum.length() > 0.5 * area {
        let n = nsum.normalized();
        line_hits(b, ids, c - n * 2.0 * size, n).last().map(|&(t, f)| frame_on(b, f, c - n * 2.0 * size + n * t, &axis))
    } else {
        None
    };
    let mid = mid.or_else(|| {
        let h = (c - axis.origin).dot(axis.z);
        fp.toward(b, axis.origin + axis.z * h, axis.x)
    });
    // Last resort: the mesh point nearest the middle.
    let mid = mid.or_else(|| {
        let (k, _) = mesh.triangles.iter().zip(&mesh.tri_face).enumerate().filter(|(_, (_, f))| ids.contains(f)).map(|(k, (t, _))| (k, mesh.positions[t[0] as usize].distance(c))).min_by(|a, b| a.1.total_cmp(&b.1))?;
        let t = mesh.triangles[k];
        Some(frame_on(b, mesh.tri_face[k], mesh.positions[t[0] as usize], &axis))
    })?;
    fp.mid = mid;
    Some(fp)
}

/// The axis turned to point along +x, +y or +z (whichever it is closest to), its x along
/// the first part axis across it: angles read as on a cylinder whichever way the feature
/// was built (0 toward +x for an upright axis, 90 toward +y).
fn canonical(f: Frame) -> Frame {
    let a = f.z;
    let big = if a.x.abs() >= a.y.abs() && a.x.abs() >= a.z.abs() { a.x } else if a.y.abs() >= a.z.abs() { a.y } else { a.z };
    let z = if big < 0.0 { -a } else { a };
    let r = [Vec3::X, Vec3::Y, Vec3::Z].into_iter().find(|r| r.dot(z).abs() < 0.9).unwrap_or(Vec3::X);
    let x = (r - z * r.dot(z)).normalized();
    Frame { origin: f.origin, x, y: z.cross(x), z }
}

fn face_box(b: &Body, f: FaceId) -> Option<(Vec3, Vec3)> {
    let mut acc: Option<(Vec3, Vec3)> = None;
    for l in &b.faces[f.ix()].loops {
        for c in &b.loops[l.ix()].coedges {
            let e = &b.edges[b.coedges[c.ix()].edge.ix()];
            let (lo, hi) = e.curve.bounds(e.t0, e.t1);
            acc = Some(acc.map_or((lo, hi), |(a, z)| (a.min(lo), z.max(hi))));
        }
    }
    acc
}

impl FreePlace {
    /// The outermost spot where the line from `o` along `d` (both ways) meets the faces.
    fn toward(&self, b: &Body, o: Vec3, d: Vec3) -> Option<Frame> {
        let far = 2.0 * (self.hi - self.lo).length() + 2.0 * o.distance((self.lo + self.hi) * 0.5) + 1.0;
        let start = o - d * far;
        let &(t, f) = line_hits(b, &self.faces, start, d).last()?;
        Some(frame_on(b, f, start + d * t, &self.axis))
    }

    fn extent(&self) -> String {
        let (lo, hi) = (self.lo, self.hi);
        format!("x {}..{}, y {}..{}, z {}..{}", trim(lo.x), trim(hi.x), trim(lo.y), trim(hi.y), trim(lo.z), trim(hi.z))
    }

    /// The smallest radius the face bends with round `fr` (how far a foot of reach `w` falls
    /// away from the tangent plane), from the turn of its normal over a short step each way.
    pub fn bend(&self, b: &Body, fr: &Frame) -> f64 {
        let size = (self.hi - self.lo).length().max(1.0);
        let step = (0.02 * size).clamp(0.05, 1.0);
        let mut k: f64 = 0.0;
        let f = self.nearest_face(b, fr.origin);
        for d in [fr.x, -fr.x, fr.y, -fr.y] {
            let p = fr.origin + d * step;
            let uv = uv_on(b, f, p);
            let q = b.surface_of(f).eval(uv.x, uv.y);
            let n = b.face_normal(f, uv.x, uv.y);
            let dist = q.distance(fr.origin);
            if dist > 1e-9 {
                k = k.max((n - fr.z).length() / dist);
            }
        }
        if k < 1e-9 { f64::INFINITY } else { 1.0 / k }
    }

    fn nearest_face(&self, b: &Body, p: Vec3) -> FaceId {
        *self
            .faces
            .iter()
            .min_by(|&&f, &&g| {
                let d = |f: FaceId| {
                    let uv = uv_on(b, f, p);
                    b.surface_of(f).eval(uv.x, uv.y).distance(p)
                };
                d(f).total_cmp(&d(g))
            })
            .expect("faces")
    }

    /// Spots for `at`: records with part coordinates and/or `angle` (degrees round the
    /// feature's axis, as on a cylinder). Coordinates left out are found on the face: with
    /// all three, the nearest point of the face; with fewer, the line through them along the
    /// face's normal at its middle spot (kept square to the coordinates given) meets the face,
    /// and the outermost meeting is the spot; with `angle`, the line out from the axis at
    /// that angle (at the height given along the axis, or the middle spot's).
    pub fn frames(&self, b: &Body, v: &Value, s: Span) -> R<Vec<Frame>> {
        match v {
            Value::Record(fs) => Ok(vec![self.one(b, fs, s)?]),
            Value::List(xs) => {
                let mut out = Vec::new();
                for x in xs {
                    out.extend(self.frames(b, x, s)?);
                }
                Ok(out)
            }
            Value::Point(p) => Ok(vec![self.nearest(b, *p, s)?]),
            Value::Points(ps) => ps.iter().map(|p| self.nearest(b, *p, s)).collect(),
            other => Err(Fail::D(
                Diag::error("E0517", format!("on a free-form face, `at` takes coordinates or an angle, got {}", other.describe()), s)
                    .fix("e.g. at {z: 30} (the spot at that height, on the side facing you), at {angle: 90, z: 30}, or at {x: 20, y: 5, z: 30} (the nearest point of the face)"),
            )),
        }
    }

    fn nearest(&self, b: &Body, p: Vec3, s: Span) -> R<Frame> {
        // From the point's side: the line from it along the face's normal at its foot.
        let f = self.nearest_face(b, p);
        let uv = uv_on(b, f, p);
        let q = b.surface_of(f).eval(uv.x, uv.y);
        let n = b.face_normal(f, uv.x, uv.y);
        let back = 1.0 + 0.1 * (self.hi - self.lo).length();
        let hit = line_hits(b, &self.faces, q - n * back, n).into_iter().map(|(t, g)| (q - n * back + n * t, g)).min_by(|a, c| a.0.distance(q).total_cmp(&c.0.distance(q)));
        match hit {
            Some((x, g)) if x.distance(q) < 1e-3 => Ok(frame_on(b, g, x, &self.axis)),
            _ => {
                // The foot is off the faces (past their edge): the nearest spot is on the edge.
                Err(err("E0536", format!("the point ({}, {}, {}) is not over the face: its nearest point on the {} is past the face's edge", trim(p.x), trim(p.y), trim(p.z), self.kind), s))
                    .map_err(|e| with_fix(e, format!("the face spans {}", self.extent())))
            }
        }
    }

    fn one(&self, b: &Body, fs: &[(String, Value)], s: Span) -> R<Frame> {
        let mut angle: Option<f64> = None;
        let mut given: Vec<(Vec3, f64)> = Vec::new();
        for (k, x) in fs {
            match k.as_str() {
                "angle" => {
                    angle = Some(match x {
                        Value::Num(a, None) => a.to_radians(),
                        Value::Num(a, Some(d)) if *d == panda_lang::units::Dim::ANGLE => *a,
                        other => return Err(err("E0535", format!("`angle` is an angle, got {}", other.describe()), s)),
                    })
                }
                "x" | "y" | "z" => {
                    let e = match k.as_str() {
                        "x" => Vec3::X,
                        "y" => Vec3::Y,
                        _ => Vec3::Z,
                    };
                    given.push((e, as_len(x, s)?));
                }
                "lat" | "tube" => {
                    return Err(with_fix(err("E0535", format!("`{k}` places features on a sphere or torus; this face is a {}", self.kind), s), "give part coordinates (x, y, z) and/or `angle` round the feature's axis"));
                }
                other => return Err(with_fix(err("E0535", format!("`{other}` is not a coordinate"), s), "use x, y, z or angle")),
            }
        }
        let off = |what: String| with_fix(err("E0536", format!("no point of the face is at {what}"), s), format!("the face spans {}; pick a spot inside that", self.extent()));
        let desc = || fs.iter().map(|(k, v)| format!("{k}: {}", match v { Value::Num(x, _) => trim(*x), _ => v.describe() })).collect::<Vec<_>>().join(", ");
        if let Some(a) = angle {
            let ax = &self.axis;
            let mut h = (self.mid.origin - ax.origin).dot(ax.z);
            for (e, c) in &given {
                if e.dot(ax.z).abs() > 0.999 {
                    h = (c - ax.origin.dot(*e)) / ax.z.dot(*e);
                } else {
                    return Err(with_fix(err("E0537", "give `angle` or coordinates across the axis, not both", s), "with `angle`, give only the height along the feature's axis"));
                }
            }
            let dir = ax.x * a.cos() + ax.y * a.sin();
            // Out from the axis only (the far side of the axis is another angle).
            let o = ax.origin + ax.z * h;
            let far = 2.0 * (self.hi - self.lo).length() + o.distance((self.lo + self.hi) * 0.5) + 1.0;
            return line_hits(b, &self.faces, o, dir).last().filter(|x| x.0 <= far).map(|&(t, f)| frame_on(b, f, o + dir * t, &self.axis)).ok_or_else(|| off(format!("{{{}}}", desc())));
        }
        if given.is_empty() {
            return Ok(self.mid);
        }
        let mut p = self.mid.origin;
        for (e, c) in &given {
            p = p + *e * (c - p.dot(*e));
        }
        if given.len() == 3 {
            return self.nearest(b, p, s);
        }
        // Along the face's normal at its middle spot, kept square to the coordinates given;
        // where that leaves nothing (the face looks along the one coordinate given), out from
        // the axis toward the middle spot.
        let mut d = self.mid.z;
        for (e, _) in &given {
            d = d - *e * d.dot(*e);
        }
        if d.length() < 0.1 {
            d = self.mid.origin - self.axis.origin;
            for (e, _) in &given {
                d = d - *e * d.dot(*e);
            }
        }
        if d.length() < 1e-6 {
            let free: Vec<Vec3> = [Vec3::X, Vec3::Y, Vec3::Z].into_iter().filter(|a| !given.iter().any(|(e, _)| e.dot(*a) > 0.5)).collect();
            d = free[0];
        }
        self.toward(b, p, d.normalized()).ok_or_else(|| off(format!("{{{}}}", desc())))
    }
}

fn with_fix(f: Fail, fix: impl Into<String>) -> Fail {
    match f {
        Fail::D(d) => Fail::D(d.fix(fix)),
        other => other,
    }
}
