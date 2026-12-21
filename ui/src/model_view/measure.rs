//! Measuring by faces, as in CAD: pick faces on the model and read off what
//! they measure. One face gives its area, perimeter, size, and a cylinder's
//! diameter; two give the distance between them (along the normal when they
//! are parallel, between axes for holes and shafts, else the shortest), the
//! angle between them, and how far apart their centres are. Values are of the
//! design as assembled (joints posed), drawn where the parts are on screen.

use std::collections::HashMap;

use egui::{Align2, Color32, CursorIcon, Pos2, Rect, Sense, Stroke, Ui, pos2, vec2};
use glam::{Quat, Vec3};

use super::{Action, ModelState, ORANGE, PickPart, UNITS, cover, direction, length_text, thousands};
use crate::data::ModelKind;
use crate::icons;
use crate::theme::{Theme, alpha, hex, mono, sans};
use crate::viewer::Camera;
use crate::widgets::{self, cr, galley, galley_elide, lerp_color, put};

/// What a measurement was worked out for: the design, the faces, and the poses.
#[derive(Clone, PartialEq)]
pub(super) struct MeasureKey {
    kind: ModelKind,
    faces: Vec<(&'static str, u32)>,
    poses: Vec<u32>,
}

impl MeasureKey {
    pub(super) fn new(kind: ModelKind, faces: &[(&'static str, u32)], rotations: &[(&'static str, Quat)], offsets: &[(&'static str, Vec3)]) -> Self {
        let mut poses = vec![];
        for (_, q) in rotations {
            poses.extend(q.to_array().map(f32::to_bits));
        }
        for (_, o) in offsets {
            poses.extend(o.to_array().map(f32::to_bits));
        }
        Self { kind, faces: faces.to_vec(), poses }
    }
}

/// One measured face.
#[derive(Clone)]
pub(super) struct FaceGeo {
    pub part: &'static str,
    /// `part.feature.role` for a part built from a file.
    pub name: String,
    /// "Plane", "Cylinder", ...
    pub surface: String,
    pub area: f32,
    pub perimeter: f32,
    pub centroid: Vec3,
    /// A flat face's outward normal.
    pub normal: Option<Vec3>,
    pub radius: Option<f32>,
    /// A cylinder's axis: a point on it (level with the face's centre) and its direction.
    pub axis: Option<(Vec3, Vec3)>,
    pub lo: Vec3,
    pub hi: Vec3,
    /// A flat face's extent in its own plane, lined up with its longest edge (or
    /// the axes, for a face square to one): a corner and the two sides from it.
    pub rect: Option<(Vec3, Vec3, Vec3)>,
    /// A cylinder's length along its axis, from the axis point: where it starts and ends.
    pub axis_span: Option<(f32, f32)>,
}

/// Between two faces.
#[derive(Clone)]
pub(super) struct Pair {
    /// Parallel flat faces: the distance along their normal.
    pub gap: Option<f32>,
    /// Flat faces that are not parallel: the angle between their normals, degrees.
    pub angle: Option<f32>,
    /// Holes and shafts: between their axes (parallel), or an axis and a flat face.
    pub axis_dist: Option<f32>,
    /// The shortest distance and where it runs.
    pub min: (f32, Vec3, Vec3),
    /// From the first face's centre to the second's.
    pub delta: Vec3,
    /// The dimension line drawn on the model: from the first face to the second.
    pub dim: (Vec3, Vec3),
}

#[derive(Clone, Default)]
pub(super) struct Measurement {
    pub faces: Vec<FaceGeo>,
    pub pair: Option<Pair>,
}

impl Measurement {
    /// The headline value: what the dimension line on the model says.
    fn headline(&self, unit: usize) -> Option<String> {
        let len = |d: f32| format!("{} {}", length_text(d, unit), UNITS[unit].0);
        if let Some(p) = &self.pair {
            return Some(len(p.gap.or(p.axis_dist).unwrap_or(p.min.0)));
        }
        let f = self.faces.first()?;
        Some(match (f.radius, f.surface.as_str()) {
            (Some(r), "Cylinder" | "Sphere") => format!("⌀ {}", len(2.0 * r)),
            _ => area_text(f.area, unit),
        })
    }

    /// The results card's rows: label, value, and whether it is the headline.
    fn rows(&self, unit: usize) -> Vec<(&'static str, String, bool)> {
        let len = |d: f32| format!("{} {}", length_text(d, unit), UNITS[unit].0);
        let mut out = vec![];
        match (self.faces.as_slice(), &self.pair) {
            ([f], _) => {
                if let (Some(r), "Cylinder" | "Sphere") = (f.radius, f.surface.as_str()) {
                    out.push(("Diameter", len(2.0 * r), true));
                    out.push(("Radius", len(r), false));
                }
                out.push(("Area", area_text(f.area, unit), out.is_empty()));
                if f.perimeter > 0.0 {
                    out.push(("Perimeter", len(f.perimeter), false));
                }
                if let Some(n) = f.normal {
                    // A face square to an axis: its size along the other two.
                    if let Some(i) = (0..3).find(|&i| n[i].abs() > 0.9999) {
                        let ext = f.hi - f.lo;
                        let [a, b] = match i {
                            0 => [ext.y, ext.z],
                            1 => [ext.x, ext.z],
                            _ => [ext.x, ext.y],
                        };
                        out.push(("Size", format!("{} × {} {}", length_text(a, unit), length_text(b, unit), UNITS[unit].0), false));
                    }
                    out.push(("Normal", direction(n), false));
                }
            }
            ([a, b], Some(p)) => {
                if let Some(g) = p.gap {
                    out.push(("Normal distance", len(g), true));
                } else if let Some(d) = p.axis_dist {
                    out.push(("Center distance", len(d), true));
                }
                out.push(("Minimum distance", len(p.min.0), out.is_empty()));
                if let Some(ang) = p.angle {
                    out.push(("Angle", format!("{ang:.2}°"), false));
                }
                out.push(("Center to center", len(p.delta.length()), false));
                let d = p.delta;
                out.push(("dX · dY · dZ", format!("{} · {} · {}", length_text(d.x, unit), length_text(d.y, unit), length_text(d.z, unit)), false));
                out.push(("Total area", area_text(a.area + b.area, unit), false));
            }
            (fs, _) if fs.len() > 2 => {
                out.push(("Total area", area_text(fs.iter().map(|f| f.area).sum(), unit), true));
                out.push(("Total perimeter", len(fs.iter().map(|f| f.perimeter).sum()), false));
            }
            _ => {}
        }
        out
    }
}

fn area_text(a: f32, unit: usize) -> String {
    let (sym, _, scale, dec) = UNITS[unit];
    if sym == "mm" {
        return format!("{} mm²", thousands(a as f64, if a >= 100.0 { 1 } else { 2 }));
    }
    let v = a / (scale * scale);
    let s = format!("{:.*}", dec + 1, v);
    let s = if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_string() } else { s };
    format!("{s} {sym}²")
}

/// Measure the picked faces.
pub(super) fn measure(picks: &[PickPart], real: Option<&crate::real::Build>, sel: &[(&'static str, u32)], rotations: &[(&'static str, Quat)], offsets: &[(&'static str, Vec3)]) -> Measurement {
    let mut faces = vec![];
    let mut meshes = vec![];
    for &(part, face) in sel {
        let Some(pp) = picks.iter().find(|p| p.name == part) else { continue };
        let rot = rotations.iter().find(|x| x.0 == part).map(|x| x.1).unwrap_or(Quat::IDENTITY);
        let off = offsets.iter().find(|x| x.0 == part).map(|x| x.1).unwrap_or(Vec3::ZERO);
        let rp = real.and_then(|b| b.part(part));
        if let Some((g, mesh)) = face_geo(pp, face, rot, off, rp) {
            faces.push(g);
            meshes.push(mesh);
        }
    }
    let pair = (faces.len() == 2).then(|| pair(&faces[0], &faces[1], &meshes[0], &meshes[1]));
    Measurement { faces, pair }
}

/// A face's triangles and the edges round its outline.
struct Mesh {
    tris: Vec<[Vec3; 3]>,
    outline: Vec<[Vec3; 2]>,
}

fn face_geo(pp: &PickPart, face: u32, rot: Quat, off: Vec3, real: Option<&crate::real::Part>) -> Option<(FaceGeo, Mesh)> {
    let tris: Vec<[Vec3; 3]> = pp.tris.iter().zip(&pp.face).filter(|(_, f)| **f == face).map(|(t, _)| t.map(|v| rot * v + off)).collect();
    if tris.is_empty() {
        return None;
    }
    let (mut area, mut c) = (0.0f32, Vec3::ZERO);
    let (mut lo, mut hi) = (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN));
    let mut normals = vec![];
    // Edges keyed by their ends (to a thousandth of a mm): those used once are the outline.
    let key = |v: Vec3| ((v.x * 1000.0).round() as i64, (v.y * 1000.0).round() as i64, (v.z * 1000.0).round() as i64);
    let mut edges: HashMap<_, (u32, [Vec3; 2])> = HashMap::new();
    for t in &tris {
        let cr = (t[1] - t[0]).cross(t[2] - t[0]);
        let a = cr.length() / 2.0;
        area += a;
        c += (t[0] + t[1] + t[2]) / 3.0 * a;
        if a > 1e-9 {
            normals.push((cr.normalize(), (t[0] + t[1] + t[2]) / 3.0));
        }
        for v in t {
            lo = lo.min(*v);
            hi = hi.max(*v);
        }
        for (u, v) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
            let (ku, kv) = (key(u), key(v));
            let k = if ku < kv { (ku, kv) } else { (kv, ku) };
            edges.entry(k).or_insert((0, [u, v])).0 += 1;
        }
    }
    let outline: Vec<[Vec3; 2]> = edges.into_values().filter(|e| e.0 == 1).map(|e| e.1).collect();
    let perimeter = outline.iter().map(|e| e[0].distance(e[1])).sum();
    let centroid = if area > 0.0 { c / area } else { (lo + hi) / 2.0 };
    let n0 = normals.first().map(|n| n.0);
    let flat = n0.filter(|n0| normals.iter().all(|n| n.0.dot(*n0) > 0.9999));
    let rf = real.and_then(|p| p.faces.get(face as usize));
    let normal = rf.and_then(|f| f.plane).map(|(_, n)| (rot * n).normalize()).or(flat);
    let surface = match rf {
        Some(f) => f.surface[..1].to_uppercase() + &f.surface[1..],
        None if normal.is_some() => "Plane".into(),
        None => "Surface".into(),
    };
    let radius = rf.and_then(|f| f.radius).map(|r| r as f32);
    // A cylinder's axis runs square to all its normals: across the two most
    // different ones. A point on it is each triangle's centre moved in by the radius.
    let axis = match (radius, n0) {
        (Some(r), Some(n0)) if surface == "Cylinder" => {
            let nk = normals.iter().map(|n| n.0).min_by(|a, b| a.dot(n0).abs().total_cmp(&b.dot(n0).abs()))?;
            let dir = n0.cross(nk).normalize_or_zero();
            (dir != Vec3::ZERO).then(|| {
                let mut p = Vec3::ZERO;
                for (n, cen) in &normals {
                    let radial = (*n - dir * n.dot(dir)).normalize_or_zero();
                    p += *cen - radial * r;
                }
                let p = p / normals.len() as f32;
                // Level with the face's centre.
                (p + dir * (centroid - p).dot(dir), dir)
            })
        }
        _ => None,
    };
    // The face's extent, for the dimensions drawn on it.
    let verts = || tris.iter().flatten().copied();
    let rect = normal.and_then(|n| {
        let u = match (0..3).find(|&i| n[i].abs() > 0.9999) {
            // Square to an axis: its sides run along the other two, as Size reads.
            Some(i) => [Vec3::X, Vec3::Y, Vec3::Z][if i == 0 { 1 } else { 0 }],
            None => {
                let e = outline.iter().max_by(|a, b| a[0].distance_squared(a[1]).total_cmp(&b[0].distance_squared(b[1])))?;
                let d = e[1] - e[0];
                (d - n * d.dot(n)).normalize_or_zero()
            }
        };
        if u == Vec3::ZERO {
            return None;
        }
        let v = n.cross(u).normalize();
        let (mut u0, mut u1, mut v0, mut v1) = (f32::MAX, f32::MIN, f32::MAX, f32::MIN);
        for q in verts() {
            let (a, b) = (q.dot(u), q.dot(v));
            (u0, u1, v0, v1) = (u0.min(a), u1.max(a), v0.min(b), v1.max(b));
        }
        let corner = u * u0 + v * v0 + n * centroid.dot(n);
        Some((corner, u * (u1 - u0), v * (v1 - v0)))
    });
    let axis_span = axis.map(|(p, d)| verts().map(|q| (q - p).dot(d)).fold((f32::MAX, f32::MIN), |(a, b), t| (a.min(t), b.max(t))));
    let name = match real {
        Some(p) => p.face_name(face),
        None => format!("{} · face {}", pp.name.replace('_', " "), face + 1),
    };
    let area = rf.map(|f| f.area as f32).unwrap_or(area);
    Some((FaceGeo { part: pp.name, name, surface, area, perimeter, centroid, normal, radius, axis, lo, hi, rect, axis_span }, Mesh { tris, outline }))
}

fn pair(a: &FaceGeo, b: &FaceGeo, ma: &Mesh, mb: &Mesh) -> Pair {
    let min = min_distance(ma, mb);
    let delta = b.centroid - a.centroid;
    let mut out = Pair { gap: None, angle: None, axis_dist: None, min, delta, dim: (min.1, min.2) };
    match (a.normal, b.normal, a.axis, b.axis) {
        (Some(n1), Some(n2), _, _) => {
            let c = n1.dot(n2).clamp(-1.0, 1.0);
            if c.abs() > 0.9999 {
                let g = delta.dot(n1);
                out.gap = Some(g.abs());
                // Square across, midway between the two faces' centres.
                let m = (a.centroid + b.centroid) / 2.0;
                let on_a = m - n1 * (m - a.centroid).dot(n1);
                out.dim = (on_a, on_a + n1 * g);
            } else {
                out.angle = Some(c.acos().to_degrees());
            }
        }
        // Two holes or shafts side by side.
        (_, _, Some((p1, d1)), Some((p2, d2))) if d1.dot(d2).abs() > 0.9999 => {
            let q = p2 + d2 * (p1 - p2).dot(d2);
            out.axis_dist = Some(p1.distance(q));
            out.dim = (p1, q);
        }
        (_, _, Some((_, d1)), Some((_, d2))) => out.angle = Some(d1.dot(d2).abs().clamp(-1.0, 1.0).acos().to_degrees()),
        // A hole and a flat face along it.
        (Some(n), None, None, Some((p, d))) if n.dot(d).abs() < 1e-3 => {
            let g = (p - a.centroid).dot(n);
            out.axis_dist = Some(g.abs());
            out.dim = (p - n * g, p);
        }
        (None, Some(n), Some((p, d)), None) if n.dot(d).abs() < 1e-3 => {
            let g = (p - b.centroid).dot(n);
            out.axis_dist = Some(g.abs());
            out.dim = (p, p - n * g);
        }
        _ => {}
    }
    out
}

/// The shortest distance between two faces: every corner of one against the
/// triangles of the other, and the outlines against each other.
fn min_distance(a: &Mesh, b: &Mesh) -> (f32, Vec3, Vec3) {
    let mut best = (f32::MAX, Vec3::ZERO, Vec3::ZERO);
    let verts = |m: &Mesh| {
        let mut seen = std::collections::HashSet::new();
        m.tris.iter().flatten().copied().filter(|v| seen.insert(v.to_array().map(f32::to_bits))).collect::<Vec<Vec3>>()
    };
    for (from, to, flip) in [(a, b, false), (b, a, true)] {
        for v in verts(from) {
            for t in &to.tris {
                let q = closest_on_tri(v, t);
                let d = v.distance(q);
                if d < best.0 {
                    best = if flip { (d, q, v) } else { (d, v, q) };
                }
            }
        }
    }
    for e in &a.outline {
        for f in &b.outline {
            let (p, q) = closest_segments(e[0], e[1], f[0], f[1]);
            let d = p.distance(q);
            if d < best.0 {
                best = (d, p, q);
            }
        }
    }
    best
}

/// The point of triangle `t` closest to `p` (Ericson, Real-Time Collision Detection 5.1.5).
fn closest_on_tri(p: Vec3, t: &[Vec3; 3]) -> Vec3 {
    let [a, b, c] = *t;
    let (ab, ac, ap) = (b - a, c - a, p - a);
    let (d1, d2) = (ab.dot(ap), ac.dot(ap));
    if d1 <= 0.0 && d2 <= 0.0 {
        return a;
    }
    let bp = p - b;
    let (d3, d4) = (ab.dot(bp), ac.dot(bp));
    if d3 >= 0.0 && d4 <= d3 {
        return b;
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        return a + ab * (d1 / (d1 - d3));
    }
    let cp = p - c;
    let (d5, d6) = (ab.dot(cp), ac.dot(cp));
    if d6 >= 0.0 && d5 <= d6 {
        return c;
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        return a + ac * (d2 / (d2 - d6));
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        return b + (c - b) * ((d4 - d3) / ((d4 - d3) + (d5 - d6)));
    }
    let denom = 1.0 / (va + vb + vc);
    a + ab * (vb * denom) + ac * (vc * denom)
}

/// The closest points of segments p1–q1 and p2–q2 (Ericson 5.1.9).
fn closest_segments(p1: Vec3, q1: Vec3, p2: Vec3, q2: Vec3) -> (Vec3, Vec3) {
    let (d1, d2, r) = (q1 - p1, q2 - p2, p1 - p2);
    let (a, e, f) = (d1.dot(d1), d2.dot(d2), d2.dot(r));
    let (s, t);
    if a <= 1e-12 && e <= 1e-12 {
        return (p1, p2);
    }
    if a <= 1e-12 {
        s = 0.0;
        t = (f / e).clamp(0.0, 1.0);
    } else {
        let c = d1.dot(r);
        if e <= 1e-12 {
            t = 0.0;
            s = (-c / a).clamp(0.0, 1.0);
        } else {
            let b = d1.dot(d2);
            let denom = a * e - b * b;
            let s0 = if denom.abs() > 1e-12 { ((b * f - c * e) / denom).clamp(0.0, 1.0) } else { 0.0 };
            let t0 = (b * s0 + f) / e;
            if t0 < 0.0 {
                t = 0.0;
                s = (-c / a).clamp(0.0, 1.0);
            } else if t0 > 1.0 {
                t = 1.0;
                s = ((b - c) / a).clamp(0.0, 1.0);
            } else {
                t = t0;
                s = s0;
            }
        }
    }
    (p1 + d1 * s, p2 + d2 * t)
}

/// Flat faces of a mesh with no B-rep faces: triangles in the same plane
/// share a face number.
pub(super) fn plane_groups(tris: &[[Vec3; 3]]) -> Vec<u32> {
    let mut ids: HashMap<(i32, i32, i32, i32), u32> = HashMap::new();
    tris.iter()
        .map(|t| {
            let n = (t[1] - t[0]).cross(t[2] - t[0]).normalize_or_zero();
            let d = n.dot(t[0]);
            let k = ((n.x * 500.0).round() as i32, (n.y * 500.0).round() as i32, (n.z * 500.0).round() as i32, (d * 50.0).round() as i32);
            let next = ids.len() as u32;
            *ids.entry(k).or_insert(next)
        })
        .collect()
}

// ---------------------------------------------------------------- on the model

/// The picked faces' numbers on the model, and what they measure, drawn as
/// dimensions are in CAD (SolidWorks' Measure): between two faces a dimension
/// line with arrows and extension lines back to the faces, the value on it;
/// on one face, dimensions spanning it (its two sides, or a cylinder's
/// diameter and length), its area beside its marker.
pub(super) fn draw_measure(ui: &Ui, t: &Theme, ws: Rect, cam: &Camera, m: &Measurement, explode_of: &dyn Fn(&str) -> Vec3, unit: usize) {
    let p = ui.painter().with_clip_rect(ws.intersect(ui.clip_rect()));
    let to = |v: Vec3| cam.project(v, ws.size()).map(|q| q + ws.min.to_vec2());
    let len = |d: f32| format!("{} {}", length_text(d, unit), UNITS[unit].0);
    // Labels fade in as what they say changes (`fade 140ms var(--ease)`).
    let label = m.headline(unit).unwrap_or_default();
    let lid = ui.scope_id().with(("measure-label", m.faces.len(), &label));
    let fade_at = widgets::appeared(ui.ctx(), lid, true);
    let mut lp = p.clone();
    if let Some(at) = fade_at {
        lp.multiply_opacity(widgets::play(ui.ctx(), at, 0.0, 0.14, widgets::ease));
    }
    let dims = Dims { ui, t, p: &p, lp: &lp };
    // A dimension's ends that a face's marker would cover, and which way is out.
    let mut ends: Vec<(Pos2, egui::Vec2)> = vec![];
    if let Some(pair) = &m.pair {
        let (ea, eb) = (explode_of(m.faces[0].part), explode_of(m.faces[1].part));
        let (a3, b3) = (pair.dim.0 + ea, pair.dim.1 + eb);
        if let (Some(a), Some(b)) = (to(a3), to(b3)) {
            // Extension lines from where the faces are (their centres) to the dimension's ends.
            let anchors = [m.faces[0].centroid + ea, m.faces[1].centroid + eb];
            let exts = [(anchors[0], a3), (anchors[1], b3)].map(|(f, d)| (f.distance(d) > 1e-3).then(|| to(f)).flatten());
            for (e, end) in exts.iter().zip([a, b]) {
                if let Some(e) = e {
                    dims.extension(*e, end);
                }
            }
            let headline = pair.gap.or(pair.axis_dist).unwrap_or(pair.min.0);
            if headline > 1e-4 {
                dims.dimension(a, b, &label, true);
                let u = (b - a).normalized();
                ends.extend([(a, -u), (b, u)]);
            } else {
                // Touching: no length to draw, the value at the contact.
                dims.tag(a - vec2(0.0, 18.0), &label, true);
            }
            if let Some(ang) = pair.angle {
                let mid = pos2((a.x + b.x) / 2.0, (a.y + b.y) / 2.0);
                dims.tag(mid + vec2(0.0, if headline > 1e-4 { 28.0 } else { 10.0 }), &format!("∠ {ang:.1}°"), false);
            }
        }
    }
    if let [f] = m.faces.as_slice() {
        let e = explode_of(f.part);
        match (f.rect, f.axis, f.radius, f.axis_span) {
            (Some((c, su, sv)), _, _, _) => {
                // The two sides: each along whichever of its two edges sits lower
                // left on screen, pushed out from the face.
                let c = c + e;
                for (side, across) in [(su, sv), (sv, su)] {
                    if side.length() < 1e-3 {
                        continue;
                    }
                    let edges = [(c, c + side), (c + across, c + across + side)];
                    let scored = edges.map(|(x, y)| Some((to(x)?, to(y)?)));
                    let pick = scored.iter().flatten().max_by(|a, b| {
                        let s = |q: &(Pos2, Pos2)| (q.0.y + q.1.y) - (q.0.x + q.1.x) * 0.5;
                        s(a).total_cmp(&s(b))
                    });
                    let Some(&(a, b)) = pick else { continue };
                    // Too small on screen to hold a dimension: the card has it.
                    if a.distance(b) < 40.0 {
                        continue;
                    }
                    let centre = to(c + (su + sv) / 2.0).unwrap_or(pos2((a.x + b.x) / 2.0, (a.y + b.y) / 2.0));
                    dims.offset_dimension(a, b, centre, &len(side.length()));
                }
            }
            (None, Some((ax, d)), Some(r), span) => {
                let ax = ax + e;
                // Diameter: across the axis, square to it and to the line of sight.
                let w = d.cross(cam.eye() - ax).normalize_or_zero();
                if w != Vec3::ZERO
                    && let (Some(a), Some(b)) = (to(ax - w * r), to(ax + w * r))
                {
                    dims.dimension(a, b, &format!("⌀ {}", len(2.0 * r)), true);
                }
                // Length: along the side nearest the lower left, pushed out.
                if let Some((t0, t1)) = span.filter(|(t0, t1)| t1 - t0 > 1e-3)
                    && w != Vec3::ZERO
                {
                    let sides = [w * r, -w * r].map(|o| Some((to(ax + d * t0 + o)?, to(ax + d * t1 + o)?)));
                    let pick = sides.iter().flatten().max_by(|a, b| {
                        let s = |q: &(Pos2, Pos2)| (q.0.y + q.1.y) - (q.0.x + q.1.x) * 0.5;
                        s(a).total_cmp(&s(b))
                    });
                    if let (Some(&(a, b)), Some(centre)) = (pick, to(ax + d * (t0 + t1) / 2.0))
                        && a.distance(b) >= 40.0
                    {
                        dims.offset_dimension(a, b, centre, &len(t1 - t0));
                    }
                }
            }
            _ => {}
        }
    }
    for (i, f) in m.faces.iter().enumerate() {
        let Some(mut q) = to(f.centroid + explode_of(f.part)) else { continue };
        // On a dimension's end: step past its arrow, so the arrow shows.
        if let Some((e, out)) = ends.iter().find(|(e, _)| e.distance(q) < 18.0) {
            q = *e + *out * 18.0;
        }
        p.circle(q, 9.0, ORANGE, Stroke::new(2.0, Color32::WHITE));
        put(&p, q, Align2::CENTER_CENTER, galley(ui, (i + 1).to_string(), sans(10.5, 700), Color32::WHITE));
        // One face: its area (a cylinder's diameter is on its dimension) by its marker.
        if m.faces.len() == 1 {
            let text = area_text(f.area, unit);
            let g = galley(ui, &text, mono(11.5, 650), t.text);
            dims.tag(q + vec2(16.0 + (g.size().x + 18.0) / 2.0, 0.0), &text, f.radius.is_none());
        }
    }
}

/// Dimensions drawn over the view: thin orange lines with a white halo,
/// arrowheads, and the value on a tag.
struct Dims<'a> {
    ui: &'a Ui,
    t: &'a Theme,
    /// Lines.
    p: &'a egui::Painter,
    /// Tags (they fade as their text changes).
    lp: &'a egui::Painter,
}

impl Dims<'_> {
    fn line(&self, a: Pos2, b: Pos2, w: f32) {
        self.p.line_segment([a, b], Stroke::new(w + 2.0, alpha(Color32::WHITE, 0.9)));
        self.p.line_segment([a, b], Stroke::new(w, ORANGE));
    }

    /// An arrowhead with its tip at `tip`, pointing along `dir`.
    fn arrow(&self, tip: Pos2, dir: egui::Vec2) {
        let n = vec2(-dir.y, dir.x);
        let pts = vec![tip, tip - dir * 9.0 + n * 3.6, tip - dir * 9.0 - n * 3.6];
        self.p.add(egui::Shape::convex_polygon(pts.clone(), ORANGE, Stroke::new(1.0, alpha(Color32::WHITE, 0.9))));
        self.p.add(egui::Shape::convex_polygon(pts, ORANGE, Stroke::NONE));
    }

    /// An extension line from the geometry at `from` out to a dimension's end at
    /// `to`, running a little past it, with a small gap at the geometry.
    fn extension(&self, from: Pos2, to: Pos2) {
        let d = to - from;
        if d.length() < 4.0 {
            return;
        }
        let u = d.normalized();
        self.line(from + u * 3.0, to + u * 5.0, 1.0);
    }

    /// The value on a tag at `at`: the accent tag for the headline.
    fn tag(&self, at: Pos2, text: &str, strong: bool) -> Rect {
        let (fill, fg) = if strong { (self.t.accent, self.t.on_accent) } else { (self.t.raised, self.t.text) };
        let g = galley(self.ui, text, mono(11.5, 650), fg);
        let r = Rect::from_center_size(at, g.size() + vec2(16.0, 8.0));
        widgets::shadows(self.lp, r, cr(7.0), &self.t.shadow_sm());
        self.lp.rect_filled(r, cr(7.0), fill);
        put(self.lp, r.center(), Align2::CENTER_CENTER, g);
        r
    }

    /// A dimension from `a` to `b`: the line, arrows at both ends (inside, or
    /// outside pointing in when it is too short for them), the value on it.
    fn dimension(&self, a: Pos2, b: Pos2, text: &str, strong: bool) {
        let d = b - a;
        let l = d.length();
        if l < 1.0 {
            self.tag(a, text, strong);
            return;
        }
        let u = d / l;
        let g = galley(self.ui, text, mono(11.5, 650), Color32::WHITE);
        let tag_w = g.size().x + 16.0;
        if l >= 26.0 {
            self.line(a + u * 6.0, b - u * 6.0, 1.5);
            self.arrow(a, -u);
            self.arrow(b, u);
        } else {
            // Too short: arrows outside, pointing in, with short leaders.
            self.line(a - u * 16.0, b + u * 16.0, 1.5);
            self.arrow(a, u);
            self.arrow(b, -u);
        }
        let mid = a + d / 2.0;
        // The value sits on the line when the line is long enough to hold it
        // clear of the arrows; beside it otherwise.
        let along = (u.x * tag_w).abs() + (u.y * 22.0).abs();
        if l > along + 24.0 {
            self.tag(mid, text, strong);
        } else {
            let n = vec2(-u.y, u.x);
            let n = if n.y > 0.0 || (n.y == 0.0 && n.x > 0.0) { -n } else { n };
            let off = (n.x * tag_w / 2.0).abs() + (n.y * 11.0).abs() + 8.0;
            self.tag(mid + n * off, text, strong);
        }
    }

    /// A dimension of the edge `a`–`b`, set out 22px from it away from
    /// `centre` (the face's middle), with extension lines from the edge.
    fn offset_dimension(&self, a: Pos2, b: Pos2, centre: Pos2, text: &str) {
        let d = b - a;
        if d.length() < 2.0 {
            return;
        }
        let u = d.normalized();
        let mut n = vec2(-u.y, u.x);
        let mid = a + d / 2.0;
        if (mid - centre).dot(n) < 0.0 {
            n = -n;
        }
        let (oa, ob) = (a + n * 22.0, b + n * 22.0);
        self.extension(a, oa);
        self.extension(b, ob);
        self.dimension(oa, ob, text, false);
    }
}

// ---------------------------------------------------------------- the card

/// The measure card under the toolbar: what to do, the picked faces, and the
/// results, with the unit picker and Done. Returns its height, which slides
/// as rows come and go.
#[allow(clippy::too_many_arguments)]
pub(super) fn measure_card(ui: &mut Ui, t: &Theme, ws: Rect, top: f32, st: &mut ModelState, m: Option<&Measurement>, actions: &mut Vec<Action>) -> f32 {
    let empty = Measurement::default();
    let m = m.unwrap_or(&empty);
    let rows = m.rows(st.unit);
    let ctx = ui.ctx().clone();
    let id = ui.scope_id().with("measure-card");
    let w = 340f32.min(ws.width() - 28.0);
    const HEAD: f32 = 50.0;
    const FACE: f32 = 26.0;
    const ROW: f32 = 24.0;
    let body = if m.faces.is_empty() { 0.0 } else { 4.0 + m.faces.len() as f32 * FACE + 8.0 + 1.0 + 6.0 + rows.len() as f32 * ROW + 8.0 };
    // The card's height eases to fit what it holds (`--ease`, 240ms).
    let h = widgets::tween(&ctx, id.with("h"), HEAD + body, 0.24, widgets::ease);
    let r = Rect::from_min_size(pos2(ws.left() + 14.0, top), vec2(w, h));
    let p = ui.painter().clone();
    // `.measure-bar`: backdrop-filter blur(14px).
    widgets::card_blur(&p, r, 16.0, t.raised, Some(t.line), &t.shadow(), 14.0);
    cover(ui, r, "measure-card");
    let p = p.with_clip_rect(r.intersect(p.clip_rect()));

    // ---- head: icon, title and hint, unit, Done
    let cy = r.top() + HEAD / 2.0;
    let icon = Rect::from_min_size(pos2(r.left() + 8.0, cy - 17.0), vec2(34.0, 34.0));
    p.rect_filled(icon, cr(10.0), Color32::from_rgba_unmultiplied(0xf0, 0x80, 0x2e, 0x1a));
    icons::paint(&p, icons::RULER, icon.center(), 17.0, hex(0xef7925));
    let x = icon.right() + 10.0;
    let hint = match m.faces.len() {
        0 => "Click a face to measure it".to_string(),
        1 => "Click another face to compare".to_string(),
        n => format!("{n} faces selected"),
    };
    // Done and the unit button, from the right.
    let g = galley(ui, "Done", sans(12.5, 600), t.text);
    let dr = Rect::from_min_size(pos2(r.right() - 8.0 - g.size().x - 28.0, cy - 15.0), vec2(g.size().x + 28.0, 30.0));
    let resp = ui.interact(dr, id.with("done"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand).on_hover_text("Stop measuring (Esc)");
    let hv = widgets::hover_css(ui, &resp);
    p.rect_filled(dr, cr(10.0), lerp_color(t.accent_bg, t.line2, hv));
    put(&p, dr.center(), Align2::CENTER_CENTER, g);
    if resp.clicked() {
        st.measuring = false;
        st.measured.clear();
    }
    let g = galley(ui, UNITS[st.unit].0, sans(13.0, 600), t.text2);
    let gw = g.size().x;
    let uw = (gw + 4.0 + 13.0 + 10.0).max(44.0);
    let ur = Rect::from_min_size(pos2(dr.left() - 4.0 - uw, cy - 15.0), vec2(uw, 30.0));
    let resp = ui.interact(ur, id.with("unit"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand).on_hover_text("Units");
    let hv = widgets::hover_css(ui, &resp);
    if hv > 0.0 {
        p.rect_filled(ur, cr(9.0), alpha(t.accent_bg, hv));
    }
    let sx = ur.center().x - (gw + 4.0 + 13.0) / 2.0;
    put(&p, pos2(sx, cy), Align2::LEFT_CENTER, g);
    icons::paint(&p, icons::CHEVRON_DOWN, pos2(sx + gw + 4.0 + 6.5, cy), 13.0, t.muted);
    if resp.clicked() {
        actions.push(Action::UnitMenu(pos2(ur.left(), ur.bottom() + 6.0)));
    }
    let tw = ur.left() - 8.0 - x;
    put(&p, pos2(x, cy - 8.0), Align2::LEFT_CENTER, galley(ui, "Measure", sans(13.5, 650), t.text));
    put(&p, pos2(x, cy + 9.0), Align2::LEFT_CENTER, galley_elide(ui, &hint, sans(11.5, 500), t.muted, tw));
    if m.faces.is_empty() {
        return h;
    }

    // ---- the faces, numbered as on the model; each can be dropped
    // What the card holds fades in when it changes (`fade 160ms`).
    let key = id.with(("content", m.faces.iter().map(|f| f.name.clone()).collect::<Vec<_>>(), st.unit));
    let k = widgets::appeared(&ctx, key, true).map_or(1.0, |at| widgets::play(&ctx, at, 0.0, 0.16, widgets::ease));
    let mut cp = p.clone();
    cp.multiply_opacity(k);
    let (l, rgt) = (r.left() + 12.0, r.right() - 12.0);
    let mut y = r.top() + HEAD + 4.0;
    let mut drop = None;
    for (i, f) in m.faces.iter().enumerate() {
        let rr = Rect::from_min_max(pos2(l - 4.0, y), pos2(rgt + 4.0, y + FACE));
        let resp = ui.interact(rr, id.with(("face", i)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand).on_hover_text("Click to drop this face");
        let hv = widgets::hover_css(ui, &resp);
        if hv > 0.0 {
            cp.rect_filled(rr, cr(8.0), alpha(t.accent_bg, hv));
        }
        let c = pos2(l + 9.0, rr.center().y);
        cp.circle_filled(c, 9.0, ORANGE);
        put(&cp, c, Align2::CENTER_CENTER, galley(ui, (i + 1).to_string(), sans(10.5, 700), Color32::WHITE));
        let kind = galley(ui, &f.surface, sans(11.5, 500), t.muted);
        let kw = kind.size().x;
        put(&cp, pos2(rgt - 22.0, rr.center().y), Align2::RIGHT_CENTER, kind);
        icons::paint(&cp, icons::X, pos2(rgt - 7.0, rr.center().y), 12.0, lerp_color(t.muted, t.text, hv));
        put(&cp, pos2(l + 26.0, rr.center().y), Align2::LEFT_CENTER, galley_elide(ui, &f.name, mono(11.5, 600), t.text, rgt - 22.0 - kw - 10.0 - l - 26.0));
        if resp.clicked() {
            drop = Some(i);
        }
        y += FACE;
    }
    if let Some(i) = drop
        && i < st.measured.len()
    {
        st.measured.remove(i);
    }
    y += 8.0;
    widgets::hline(&cp, r.left() + 1.0, r.right() - 1.0, y + 0.5, t.line);
    y += 1.0 + 6.0;

    // ---- the results: label on the left, value on the right; the headline bigger
    for (label, value, strong) in rows {
        let cyr = y + ROW / 2.0;
        put(&cp, pos2(l, cyr), Align2::LEFT_CENTER, galley(ui, label, sans(12.5, if strong { 600 } else { 500 }), if strong { t.text } else { t.text2 }));
        let (font, fg) = if strong { (mono(14.0, 700), t.text) } else { (mono(12.0, 500), t.text) };
        let g = galley(ui, &value, font, fg);
        let vr = Rect::from_min_size(pos2(rgt - g.size().x, cyr - g.size().y / 2.0), g.size());
        // Click a value to copy it.
        let resp = ui.interact(vr.expand(3.0), id.with(("value", label)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand).on_hover_text("Copy");
        if resp.clicked() {
            ctx.copy_text(value.clone());
        }
        if resp.hovered() {
            cp.rect_filled(vr.expand(3.0), cr(5.0), alpha(t.accent_bg, 1.0));
        }
        put(&cp, vr.min, Align2::LEFT_TOP, g);
        y += ROW;
    }
    h
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::vec3;

    /// A w × h square in the plane z = `z`, facing up, as two triangles.
    fn square(w: f32, h: f32, z: f32) -> Vec<[Vec3; 3]> {
        let (a, b, c, d) = (vec3(0.0, 0.0, z), vec3(w, 0.0, z), vec3(w, h, z), vec3(0.0, h, z));
        vec![[a, b, c], [a, c, d]]
    }

    #[test]
    fn closest_points() {
        let t = [vec3(0.0, 0.0, 0.0), vec3(10.0, 0.0, 0.0), vec3(0.0, 10.0, 0.0)];
        let near = |a: Vec3, b: Vec3| a.distance(b) < 1e-4;
        assert!(near(closest_on_tri(vec3(2.0, 2.0, 5.0), &t), vec3(2.0, 2.0, 0.0)), "{}", closest_on_tri(vec3(2.0, 2.0, 5.0), &t));
        assert!(near(closest_on_tri(vec3(-3.0, -3.0, 0.0), &t), vec3(0.0, 0.0, 0.0)));
        assert!(near(closest_on_tri(vec3(8.0, 8.0, 0.0), &t), vec3(5.0, 5.0, 0.0)));
        let (p, q) = closest_segments(vec3(0.0, 0.0, 0.0), vec3(10.0, 0.0, 0.0), vec3(5.0, -5.0, 3.0), vec3(5.0, 5.0, 3.0));
        assert!(p.distance(vec3(5.0, 0.0, 0.0)) < 1e-5 && q.distance(vec3(5.0, 0.0, 3.0)) < 1e-5);
    }

    #[test]
    fn flat_faces_of_a_mesh() {
        let mut tris = square(10.0, 10.0, 0.0);
        tris.extend(square(10.0, 10.0, 5.0));
        assert_eq!(plane_groups(&tris), [0, 0, 1, 1]);
    }

    #[test]
    fn faces_and_the_gap_between_them() {
        let tris = m_tris();
        let pp = PickPart { name: "plate", reference: false, face: plane_groups(&tris), tris };
        let m = measure(&[pp], None, &[("plate", 0)], &[], &[]);
        let f = &m.faces[0];
        assert!((f.area - 200.0).abs() < 1e-3 && (f.perimeter - 60.0).abs() < 1e-3);
        assert_eq!(f.surface, "Plane");
        let pp = PickPart { name: "plate", reference: false, face: plane_groups(&m_tris()), tris: m_tris() };
        let m = measure(&[pp], None, &[("plate", 0), ("plate", 1)], &[], &[]);
        assert_eq!(m.rows(0)[0].0, "Normal distance");
        let p = m.pair.unwrap();
        assert!((p.gap.unwrap() - 7.5).abs() < 1e-4 && (p.min.0 - 7.5).abs() < 1e-4);
    }

    fn m_tris() -> Vec<[Vec3; 3]> {
        let mut tris = square(20.0, 10.0, 0.0);
        tris.extend(square(20.0, 10.0, 7.5));
        tris
    }
}
