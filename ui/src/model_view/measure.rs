//! What the parts menu (`menu.rs`) measures. One face gives its area, perimeter, size, and the
//! diameter of a round one; two give the distance between them (along the normal when they are
//! parallel, between axes for holes and shafts, else the shortest), the angle between them, and
//! how far apart their centres are. A whole feature gives its size, or the diameter its holes or
//! shafts share. Values are of the design as assembled (joints posed), drawn where the parts are
//! on screen.

use std::collections::{HashMap, HashSet};

use egui::{Align2, Color32, Pos2, Rect, Stroke, StrokeKind, Ui, pos2, vec2};
use glam::{Quat, Vec3};

use super::{ORANGE, PickPart, UNITS, direction, length_text, thousands, trimmed};
use crate::data::ModelKind;
use crate::theme::{Theme, alpha, mono, sans};
use crate::viewer::Camera;
use crate::widgets::{self, cr, galley, put};

/// What a measurement was worked out for: the design, the faces, and the poses.
#[derive(Clone, PartialEq)]
pub(crate) struct MeasureKey {
    kind: ModelKind,
    faces: Vec<(&'static str, u32)>,
    feature: Option<(&'static str, String)>,
    poses: Vec<u32>,
}

impl MeasureKey {
    pub(crate) fn new(kind: ModelKind, faces: &[(&'static str, u32)], feature: Option<(&'static str, String)>, rotations: &[(&'static str, Quat)], offsets: &[(&'static str, Vec3)]) -> Self {
        let mut poses = vec![];
        for (_, q) in rotations {
            poses.extend(q.to_array().map(f32::to_bits));
        }
        for (_, o) in offsets {
            poses.extend(o.to_array().map(f32::to_bits));
        }
        Self { kind, faces: faces.to_vec(), feature, poses }
    }
}

/// One measured face.
#[derive(Clone)]
pub(crate) struct FaceGeo {
    pub part: &'static str,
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
    /// A round flat face: its radius, about its centre.
    pub disc: Option<f32>,
    /// It is an edge, not a face.
    pub edge: Option<Edge>,
    /// Less than half of a cylinder or ball, as a rounded corner is: it has a radius, not a
    /// diameter.
    pub arc: bool,
}

/// What an edge has that a face does not.
#[derive(Clone, Copy)]
pub(crate) struct Edge {
    pub length: f32,
    /// The way a straight one runs.
    pub line: Option<Vec3>,
    /// A circle all the way round.
    pub round: bool,
}

/// A feature measured whole.
#[derive(Clone)]
pub(crate) struct Whole {
    pub part: &'static str,
    pub lo: Vec3,
    pub hi: Vec3,
    pub area: f32,
    /// How many of it a pattern made.
    pub count: usize,
    /// Its only face, or the first of several alike: holes, shafts or corners of one radius.
    pub one: Option<FaceGeo>,
}

/// Between two faces.
#[derive(Clone)]
pub(crate) struct Pair {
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
    /// Between two rounds on one axis.
    pub wall: bool,
}

#[derive(Clone, Default)]
pub(crate) struct Measurement {
    pub faces: Vec<FaceGeo>,
    pub pair: Option<Pair>,
    pub whole: Option<Whole>,
    /// No card beside the view has the values: all of them are drawn on the part.
    pub alone: bool,
}

impl Measurement {
    /// The one value to read first: what it is, the number and its unit.
    pub(crate) fn headline(&self, unit: usize) -> Option<(&'static str, String, String)> {
        let len = |what, d: f32| Some((what, length_text(d, unit), UNITS[unit].0.to_string()));
        if let Some(p) = &self.pair {
            return match (p.gap, p.axis_dist) {
                (Some(g), _) => len("Normal distance", g),
                (_, Some(d)) => len("Center distance", d),
                _ => len("Minimum distance", p.min.0),
            };
        }
        if let Some(w) = self.whole.as_ref().filter(|w| w.one.is_none()) {
            let size = (w.hi - w.lo).to_array().map(|d| length_text(d, unit)).join(" × ");
            return Some(("Size", size, UNITS[unit].0.to_string()));
        }
        let f = self.one()?;
        if let Some(e) = f.edge {
            return match f.radius {
                Some(r) if e.round => len("Diameter", 2.0 * r),
                Some(r) => len("Radius", r),
                None => len("Length", e.length),
            };
        }
        match f.bore() {
            Some(r) if f.arc => len("Radius", r),
            Some(r) => len("Diameter", 2.0 * r),
            None => Some(("Area", area_number(f.area, unit), format!("{}²", UNITS[unit].0))),
        }
    }

    /// The one face measured, or the one a whole feature comes down to.
    fn one(&self) -> Option<&FaceGeo> {
        match &self.whole {
            Some(w) => w.one.as_ref(),
            None => self.faces.first(),
        }
    }

    /// Everything else there is to say: label and value.
    pub(crate) fn details(&self, unit: usize) -> Vec<(&'static str, String)> {
        let len = |d: f32| format!("{} {}", length_text(d, unit), UNITS[unit].0);
        let mut out = vec![];
        if let Some(w) = &self.whole {
            if w.count > 1 {
                out.push(("Count", w.count.to_string()));
            }
            // (Of one face the lines below have it.)
            if w.one.is_none() || w.count > 1 {
                out.push(("Total area", area_text(w.area, unit)));
            }
        }
        match (self.faces.as_slice(), &self.pair) {
            ([a, b], Some(p)) => {
                if p.gap.is_some() || p.axis_dist.is_some() {
                    out.push(("Minimum distance", len(p.min.0)));
                }
                if let Some(ang) = p.angle {
                    out.push(("Angle", format!("{ang:.2}°")));
                }
                out.push(("Center to center", len(p.delta.length())));
                let d = p.delta;
                out.push(("dX · dY · dZ", format!("{} · {} · {}", length_text(d.x, unit), length_text(d.y, unit), length_text(d.z, unit))));
                if a.area > 0.0 && b.area > 0.0 {
                    out.push(("Total area", area_text(a.area + b.area, unit)));
                }
            }
            _ => {
                let Some(f) = self.one() else { return out };
                if let Some(e) = f.edge {
                    if let Some(r) = f.radius {
                        if e.round {
                            out.push(("Radius", len(r)));
                            out.push(("Circumference", len(e.length)));
                        } else {
                            out.push(("Length", len(e.length)));
                            out.push(("Angle", format!("{:.2}°", (e.length / r).to_degrees())));
                        }
                    }
                    if let Some(d) = e.line {
                        out.push(("Direction", direction(d)));
                    }
                    return out;
                }
                let many = self.whole.as_ref().is_some_and(|w| w.count > 1);
                if let Some(r) = f.bore() {
                    if !f.arc {
                        out.push(("Radius", len(r)));
                    }
                    if !many {
                        out.push(("Area", area_text(f.area, unit)));
                    }
                } else if let Some(r) = f.disc {
                    out.push(("Diameter", len(2.0 * r)));
                }
                if let Some((a, b)) = f.axis_span {
                    out.push(("Length", len(b - a)));
                }
                if f.perimeter > 0.0 && !many {
                    out.push(("Perimeter", len(f.perimeter)));
                }
                if let Some(n) = f.normal {
                    // A face square to an axis: its size along the other two.
                    if let Some(i) = (0..3).find(|&i| n[i].abs() > 0.9999).filter(|_| f.disc.is_none()) {
                        let ext = f.hi - f.lo;
                        let [a, b] = match i {
                            0 => [ext.y, ext.z],
                            1 => [ext.x, ext.z],
                            _ => [ext.x, ext.y],
                        };
                        out.push(("Size", format!("{} × {} {}", length_text(a, unit), length_text(b, unit), UNITS[unit].0)));
                    }
                    out.push(("Normal", direction(n)));
                }
            }
        }
        out
    }
}

impl FaceGeo {
    /// The radius of a hole, a shaft or a ball: what one asks of it first.
    fn bore(&self) -> Option<f32> {
        self.radius.filter(|_| matches!(self.surface.as_str(), "Cylinder" | "Sphere"))
    }
}

fn area_number(a: f32, unit: usize) -> String {
    let (sym, _, scale, dec) = UNITS[unit];
    if sym == "mm" {
        return trimmed(thousands(a as f64, if a >= 100.0 { 1 } else { 2 }));
    }
    trimmed(format!("{:.*}", dec + 1, a / (scale * scale)))
}

fn area_text(a: f32, unit: usize) -> String {
    format!("{} {}²", area_number(a, unit), UNITS[unit].0)
}

/// Measure the picked faces.
pub(crate) fn measure(picks: &[PickPart], real: Option<&crate::real::Build>, sel: &[(&'static str, u32)], rotations: &[(&'static str, Quat)], offsets: &[(&'static str, Vec3)]) -> Measurement {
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
    Measurement { faces, pair, whole: None, alone: false }
}

/// Measure all of `faces`, those of one feature of `part`.
pub(crate) fn measure_feature(picks: &[PickPart], real: &crate::real::Build, part: &'static str, faces: &[u32], rotations: &[(&'static str, Quat)], offsets: &[(&'static str, Vec3)]) -> Option<Measurement> {
    let pp = picks.iter().find(|p| p.name == part)?;
    let rp = real.part(part)?;
    let rot = rotations.iter().find(|x| x.0 == part).map_or(Quat::IDENTITY, |x| x.1);
    let off = offsets.iter().find(|x| x.0 == part).map_or(Vec3::ZERO, |x| x.1);
    let of: HashSet<u32> = faces.iter().copied().collect();
    let (mut lo, mut hi) = (Vec3::MAX, Vec3::MIN);
    for v in pp.tris.iter().zip(&pp.face).filter(|(_, f)| of.contains(f)).flat_map(|(t, _)| t) {
        let v = rot * *v + off;
        (lo, hi) = (lo.min(v), hi.max(v));
    }
    if lo.x > hi.x {
        return None;
    }
    let made: Vec<&crate::real::Face> = faces.iter().filter_map(|&f| rp.faces.get(f as usize)).collect();
    let first = made.first()?;
    let alike = first.surface == "cylinder" && made.iter().all(|f| f.surface == first.surface && matches!((f.radius, first.radius), (Some(a), Some(b)) if (a - b).abs() < 1e-4));
    let one = if alike || made.len() == 1 { face_geo(pp, faces[0], rot, off, Some(rp)).map(|g| g.0) } else { None };
    // (A pattern numbers what it makes; corners rounded together are counted one by one.)
    let instances = made.iter().map(|f| f.instance).collect::<HashSet<_>>().len();
    let count = if instances == 1 && one.as_ref().is_some_and(|o| o.arc) { made.len() } else { instances };
    let area = made.iter().map(|f| f.area as f32).sum();
    Some(Measurement { whole: Some(Whole { part, lo, hi, area, count, one }), ..Default::default() })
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
    let (mut area, mut c, mut facing) = (0.0f32, Vec3::ZERO, Vec3::ZERO);
    let (mut lo, mut hi) = (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN));
    let mut normals = vec![];
    // Edges keyed by their ends (to a thousandth of a mm): those used once are the outline.
    let key = |v: Vec3| ((v.x * 1000.0).round() as i64, (v.y * 1000.0).round() as i64, (v.z * 1000.0).round() as i64);
    let mut edges: HashMap<_, (u32, [Vec3; 2])> = HashMap::new();
    for t in &tris {
        let cr = (t[1] - t[0]).cross(t[2] - t[0]);
        let a = cr.length() / 2.0;
        area += a;
        facing += cr / 2.0;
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
    let disc = normal.and_then(|n| disc(&outline, centroid, n));
    // (All the way round, the ways it faces cancel out; over half of it they come to 0.64.)
    let arc = radius.is_some() && facing.length() > 0.7 * area;
    let area = rf.map(|f| f.area as f32).unwrap_or(area);
    Some((FaceGeo { edge: None, part: pp.name, surface, area, perimeter, centroid, normal, radius, axis, lo, hi, rect, axis_span, disc, arc }, Mesh { tris, outline }))
}

/// Something picked on a part looked at by itself.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Pick {
    Face(u32),
    Edge(u32),
}

/// Measure one or two faces or edges of a bought part.
pub(crate) fn measure_bought(part: &crate::real::Part, curves: &[crate::real::Curve], tris: &PickPart, picks: &[Pick]) -> Measurement {
    let (faces, meshes): (Vec<FaceGeo>, Vec<Mesh>) = picks
        .iter()
        .filter_map(|p| match *p {
            Pick::Face(f) => face_geo(tris, f, Quat::IDENTITY, Vec3::ZERO, Some(part)),
            Pick::Edge(e) => Some(edge_geo(part.name, curves.get(e as usize)?)),
        })
        .unzip();
    let mut pair = (faces.len() == 2).then(|| pair(&faces[0], &faces[1], &meshes[0], &meshes[1]));
    // Two rounds on one axis: the wall between them says more than that their axes are 0 apart.
    if let Some(p) = &mut pair
        && p.gap.is_none()
        && p.axis_dist.is_some_and(|d| d < 1e-3)
        && let [a, b] = faces.as_slice()
        && let (Some(r1), Some(r2), Some((at, d))) = (a.radius, b.radius, a.axis)
        && (r1 - r2).abs() > 1e-3
    {
        // How much of the axis each is along.
        let along = |f: &FaceGeo| {
            let c = (f.centroid - at).dot(d);
            f.axis.zip(f.axis_span).map_or((c, c), |((o, e), (t0, t1))| {
                let (x, y) = ((o + e * t0 - at).dot(d), (o + e * t1 - at).dot(d));
                (x.min(y), x.max(y))
            })
        };
        let (s, t) = (along(a), along(b));
        let (lo, hi) = (s.0.max(t.0), s.1.min(t.1));
        if lo <= hi + 1e-3 {
            let out = p.min.1 - at;
            let w = (out - d * out.dot(d)).normalize_or(d.any_orthonormal_vector());
            let mid = at + d * (lo + hi) / 2.0;
            p.gap = Some((r1 - r2).abs());
            p.wall = true;
            p.dim = (mid + w * r1, mid + w * r2);
        }
    }
    Measurement { faces, pair, whole: None, alone: true }
}

fn edge_geo(part: &'static str, c: &crate::real::Curve) -> (FaceGeo, Mesh) {
    let (lo, hi) = c.points.iter().flatten().fold((Vec3::MAX, Vec3::MIN), |(a, b), p| (a.min(*p), b.max(*p)));
    let round = c.closed && c.circle.is_some();
    // A round one is placed by its centre, any other by its middle.
    let centroid = match c.circle {
        Some((at, ..)) if round => at,
        _ => c.points[c.points.len() / 2][if c.points.len() > 1 { 0 } else { 1 }],
    };
    let centroid = if c.line.is_some() { (lo + hi) / 2.0 } else { centroid };
    let surface = if c.line.is_some() { "Line" } else if c.circle.is_some() { if round { "Circle" } else { "Arc" } } else { "Curve" };
    let geo = FaceGeo {
        part,
        surface: surface.into(),
        area: 0.0,
        perimeter: 0.0,
        centroid,
        normal: None,
        radius: c.circle.map(|x| x.2 as f32),
        axis: c.circle.map(|x| (x.0, x.1)),
        lo,
        hi,
        rect: None,
        axis_span: None,
        disc: None,
        edge: Some(Edge { length: c.length as f32, line: c.line, round }),
        arc: !round,
    };
    (geo, Mesh { tris: vec![], outline: c.points.clone() })
}

/// The radius of a flat face with a round rim about `c`: the outermost of its outline is as far
/// from `c` all the way round. (Holes in it are no matter.)
fn disc(outline: &[[Vec3; 2]], c: Vec3, n: Vec3) -> Option<f32> {
    let r = outline.iter().map(|e| e[0].distance(c)).fold(0.0, f32::max);
    let u = n.any_orthonormal_vector();
    let v = n.cross(u);
    const PARTS: usize = 16;
    let mut seen = [false; PARTS];
    for e in outline {
        for p in e {
            if p.distance(c) > r * 0.998 {
                let d = *p - c;
                let turn = d.dot(v).atan2(d.dot(u)) / std::f32::consts::TAU + 0.5;
                seen[((turn * PARTS as f32) as usize).min(PARTS - 1)] = true;
            }
        }
    }
    (r > 1e-3 && seen.iter().all(|s| *s)).then_some(r)
}

fn pair(a: &FaceGeo, b: &FaceGeo, ma: &Mesh, mb: &Mesh) -> Pair {
    let min = min_distance(ma, mb);
    let delta = b.centroid - a.centroid;
    let mut out = Pair { gap: None, angle: None, axis_dist: None, min, delta, dim: (min.1, min.2), wall: false };
    let line = |f: &FaceGeo| f.edge.and_then(|e| e.line);
    let along = |x: Vec3, y: Vec3| x.dot(y).abs() > 0.9999;
    // From `p` square to the flat face `f`.
    let to_flat = |f: &FaceGeo, n: Vec3, p: Vec3| {
        let g = (p - f.centroid).dot(n);
        (g.abs(), (p - n * g, p))
    };
    match (line(a), line(b)) {
        (Some(d1), Some(d2)) => {
            if along(d1, d2) {
                let q = b.centroid + d2 * (a.centroid - b.centroid).dot(d2);
                out.gap = Some(a.centroid.distance(q));
                out.dim = (a.centroid, q);
            } else {
                out.angle = Some(d1.dot(d2).abs().clamp(-1.0, 1.0).acos().to_degrees());
            }
            return out;
        }
        // A straight edge along a flat face.
        (Some(d), None) | (None, Some(d)) => {
            let (edge, face) = if line(a).is_some() { (a, b) } else { (b, a) };
            if let Some(n) = face.normal {
                if n.dot(d).abs() < 1e-4 {
                    let (g, dim) = to_flat(face, n, edge.centroid);
                    out.gap = Some(g);
                    out.dim = if line(a).is_some() { (dim.1, dim.0) } else { dim };
                } else {
                    out.angle = Some(90.0 - n.dot(d).abs().clamp(-1.0, 1.0).acos().to_degrees());
                }
            }
            return out;
        }
        (None, None) => {}
    }
    match (a, b) {
        // A round edge level with a flat face.
        (f, e) | (e, f) if e.edge.is_some() && matches!((f.normal, e.axis), (Some(n), Some((_, d))) if along(n, d)) => {
            let (n, c) = (f.normal.unwrap_or(Vec3::Z), e.axis.map_or(e.centroid, |x| x.0));
            let (g, dim) = to_flat(f, n, c);
            out.gap = Some(g);
            out.dim = if std::ptr::eq(e, a) { (dim.1, dim.0) } else { dim };
            return out;
        }
        _ => {}
    }
    // Round edges on one axis: from centre to centre along it.
    if let (Some(_), Some(_), Some((p1, d1)), Some((p2, d2))) = (a.edge, b.edge, a.axis, b.axis)
        && along(d1, d2)
        && (p2 - p1 - d1 * (p2 - p1).dot(d1)).length() < 1e-3
    {
        out.axis_dist = Some(p1.distance(p2));
        out.dim = (p1, p2);
        return out;
    }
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
        let mut seen = HashSet::new();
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

// ---------------------------------------------------------------- on the model

/// The picked faces' numbers on the model, and what they measure, drawn as
/// dimensions are in CAD (SolidWorks' Measure): between two faces a dimension
/// line with arrows and extension lines back to the faces, the value on it;
/// on one face, dimensions spanning it (its two sides, across a round one, or a
/// cylinder's diameter and length), and on a whole feature its box's three. `show` is how much of it all is there yet.
#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_measure(ui: &Ui, t: &Theme, ws: Rect, cam: &Camera, m: &Measurement, explode_of: &dyn Fn(&str) -> Vec3, unit: usize, show: f32) {
    let mut p = ui.painter().with_clip_rect(ws.intersect(ui.clip_rect()));
    p.multiply_opacity(show);
    let to = |v: Vec3| cam.project(v, ws.size()).map(|q| q + ws.min.to_vec2());
    let len = |d: f32| format!("{} {}", length_text(d, unit), UNITS[unit].0);
    let label = m.pair.as_ref().and_then(|_| m.headline(unit)).map(|(_, n, u)| format!("{n} {u}")).unwrap_or_default();
    let dims = Dims { ui, t, p: &p, tags: Default::default() };
    // What is too short on screen for a dimension is written out where nothing else says it.
    let short = |d: Option<f32>| m.alone && d.is_some_and(|d| d < 40.0);
    // A dimension's ends that a face's marker would cover, and which way is out.
    let mut ends: Vec<(Pos2, egui::Vec2)> = vec![];
    if let Some(pair) = &m.pair {
        let (ea, eb) = (explode_of(m.faces[0].part), explode_of(m.faces[1].part));
        let (a3, b3) = (pair.dim.0 + ea, pair.dim.1 + eb);
        if let (Some(a), Some(b)) = (to(a3), to(b3)) {
            // Extension lines from where the faces are (their centres) to the dimension's ends.
            // (Of a wall those are on the axis, away from it all.)
            let anchors = if pair.wall { [a3, b3] } else { [m.faces[0].centroid + ea, m.faces[1].centroid + eb] };
            let exts = [(anchors[0], a3), (anchors[1], b3)].map(|(f, d)| (f.distance(d) > 1e-3).then(|| to(f)).flatten());
            for (e, end) in exts.iter().zip([a, b]) {
                if let Some(e) = e {
                    dims.extension(*e, end);
                }
            }
            let headline = pair.gap.or(pair.axis_dist).unwrap_or(pair.min.0);
            if headline > 1e-4 {
                dims.dimension(a, b, &label);
                let u = (b - a).normalized();
                ends.extend([(a, -u), (b, u)]);
            } else {
                // Touching: no length to draw, the value at the contact.
                dims.tag(a - vec2(0.0, 18.0), &label);
            }
            if let Some(ang) = pair.angle {
                let mid = pos2((a.x + b.x) / 2.0, (a.y + b.y) / 2.0);
                dims.tag(mid + vec2(0.0, if headline > 1e-4 { 28.0 } else { 10.0 }), &format!("∠ {ang:.1}°"));
            }
        }
    }
    if let Some(w) = m.whole.as_ref().filter(|w| w.one.is_none()) {
        dims.size(cam, &to, w.lo + explode_of(w.part), w.hi + explode_of(w.part), &len);
    } else if let Some(f) = m.one().filter(|_| m.pair.is_none()) {
        let e = explode_of(f.part);
        // A round face, or a round edge: its radius and the way it looks.
        let round = match f.edge {
            Some(x) => f.radius.zip(f.axis.map(|a| a.1)).filter(|_| x.round),
            None => f.disc.zip(f.normal),
        };
        match (f.rect, f.axis, f.radius, f.axis_span) {
            // Across it, along its long way on screen, set out past its rim.
            _ if round.is_some() => {
                let ((r, n), c) = (round.unwrap_or_default(), f.centroid + e);
                let w = match n.cross(cam.eye() - c).normalize_or_zero() {
                    Vec3::ZERO => n.any_orthonormal_vector(),
                    w => w,
                };
                let v = n.cross(w) * r;
                if let (Some(a), Some(b), Some(mid), Some(rim)) = (to(c - w * r), to(c + w * r), to(c), to(c + v))
                    && a.distance(b) >= 24.0
                {
                    // The side the face looks to, off the part behind it; lower left if it looks at one.
                    let u = (b - a).normalized();
                    let side = vec2(-u.y, u.x);
                    let out = to(c + n * r).map_or(0.0, |q| (q - mid).dot(side));
                    let flip = if out.abs() > 2.0 { out < 0.0 } else { side.y - side.x * 0.5 < 0.0 };
                    let side = if flip { -side } else { side };
                    dims.set_out(a, b, side * ((rim - mid).dot(side).abs() + 22.0), &format!("⌀ {}", len(2.0 * r)));
                }
            }
            _ if f.edge.is_some() && f.radius.is_none() => {
                let x = f.edge.map_or(0.0, |x| x.length);
                let ends = f.edge.and_then(|x| x.line).map(|d| (to(f.centroid + e - d * x / 2.0), to(f.centroid + e + d * x / 2.0)));
                match (ends, to(f.centroid + e), to(cam.target)) {
                    (Some((Some(a), Some(b))), _, Some(mid)) if a.distance(b) >= 24.0 => dims.offset_dimension(a, b, mid, &len(x)),
                    (_, Some(at), _) => dims.tag(at - vec2(0.0, 24.0), &len(x)),
                    _ => {}
                }
            }
            (Some((c, su, sv)), _, _, _) if [su, sv].iter().any(|s| short(to(c + e).zip(to(c + e + *s)).map(|(a, b)| a.distance(b)))) => {
                if let Some(at) = to(c + e + (su + sv) / 2.0) {
                    dims.tag(at - vec2(0.0, 26.0), &format!("{} × {}", length_text(su.length(), unit), len(sv.length())));
                }
            }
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
                // Diameter: across the axis, square to it and to the line of sight. Of a rounded
                // corner, its radius: from the axis to its middle.
                let w = if f.arc { (f.centroid + e - ax).normalize_or_zero() } else { d.cross(cam.eye() - ax).normalize_or_zero() };
                if f.arc {
                    if let (Some(a), Some(b)) = (to(ax), to(ax + w * r)) {
                        dims.dimension(a, b, &format!("R {}", len(r)));
                    }
                } else if w != Vec3::ZERO
                    && let (Some(a), Some(b)) = (to(ax - w * r), to(ax + w * r))
                {
                    let long = span.map(|(t0, t1)| t1 - t0).filter(|l| *l > 1e-3);
                    let on_screen = span.and_then(|(t0, t1)| Some(to(ax + d * t0)?.distance(to(ax + d * t1)?)));
                    let more = long.filter(|_| short(on_screen)).map(|l| format!(" × {}", length_text(l, unit))).unwrap_or_default();
                    dims.dimension(a, b, &format!("⌀ {}{more} {}", length_text(2.0 * r, unit), UNITS[unit].0));
                }
                // Length: along the side nearest the lower left, pushed out.
                if let Some((t0, t1)) = span.filter(|(t0, t1)| t1 - t0 > 1e-3)
                    && w != Vec3::ZERO
                {
                    let sides = [w * r, if f.arc { w * r } else { -w * r }].map(|o| Some((to(ax + d * t0 + o)?, to(ax + d * t1 + o)?)));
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
        if m.alone
            && dims.tags.borrow().is_empty()
            && let (Some(at), Some((what, n, u))) = (to(f.centroid + e), m.headline(unit))
        {
            let sign = match what {
                "Diameter" => "⌀ ",
                "Radius" => "R ",
                _ => "",
            };
            dims.tag(at - vec2(0.0, 26.0), &format!("{sign}{n} {u}"));
        }
    }
    for (i, f) in m.faces.iter().enumerate() {
        let at = match &m.pair {
            Some(p) if p.wall => if i == 0 { p.dim.0 } else { p.dim.1 },
            _ => f.centroid,
        };
        let Some(mut q) = to(at + explode_of(f.part)) else { continue };
        // On a dimension's end: step past its arrow, so the arrow shows.
        if let Some((e, out)) = ends.iter().find(|(e, _)| e.distance(q) < 18.0) {
            q = *e + *out * 18.0;
        }
        let r = clear_of(Rect::from_center_size(q, vec2(22.0, 22.0)), &dims.tags.borrow());
        badge(ui, &p, r.center(), i, true);
    }
}

/// A measured face's number, as the menu and the model both show it.
pub(crate) fn badge(ui: &Ui, p: &egui::Painter, at: Pos2, i: usize, ring: bool) {
    p.circle(at, 9.0, ORANGE, if ring { Stroke::new(2.0, Color32::WHITE) } else { Stroke::NONE });
    put(p, at, Align2::CENTER_CENTER, galley(ui, (i + 1).to_string(), sans(10.5, 700), Color32::WHITE));
}

/// Dimensions drawn over the view: thin orange lines with a halo of the view's colour,
/// arrowheads, and the value on a tag.
struct Dims<'a> {
    ui: &'a Ui,
    t: &'a Theme,
    p: &'a egui::Painter,
    /// Where the values are, for nothing else to cover them.
    tags: std::cell::RefCell<Vec<Rect>>,
}

/// `r` moved the shortest way off `taken`, with a small gap.
fn clear_of(mut r: Rect, taken: &[Rect]) -> Rect {
    const GAP: f32 = 3.0;
    // (Off one may be onto the next: a few goes, then it stays where it got to.)
    for _ in 0..4 {
        let Some(t) = taken.iter().map(|t| t.expand(GAP - 0.5)).find(|t| t.intersects(r)) else { break };
        let ways = [vec2(t.left() - r.right() - 0.5, 0.0), vec2(t.right() - r.left() + 0.5, 0.0), vec2(0.0, t.top() - r.bottom() - 0.5), vec2(0.0, t.bottom() - r.top() + 0.5)];
        r = r.translate(ways.into_iter().min_by(|a, b| a.length().total_cmp(&b.length())).unwrap_or_default());
    }
    r
}

impl Dims<'_> {
    fn line(&self, a: Pos2, b: Pos2, w: f32) {
        self.p.line_segment([a, b], Stroke::new(w + 2.0, alpha(self.t.viewer, 0.8)));
        self.p.line_segment([a, b], Stroke::new(w, ORANGE));
    }

    /// An arrowhead with its tip at `tip`, pointing along `dir`.
    fn arrow(&self, tip: Pos2, dir: egui::Vec2) {
        let n = vec2(-dir.y, dir.x);
        let pts = vec![tip, tip - dir * 9.0 + n * 3.6, tip - dir * 9.0 - n * 3.6];
        self.p.add(egui::Shape::convex_polygon(pts.clone(), ORANGE, Stroke::new(1.0, alpha(self.t.viewer, 0.8))));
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

    /// The value on a tag at `at`.
    fn tag(&self, at: Pos2, text: &str) {
        let g = galley(self.ui, text, mono(11.5, 600), self.t.text);
        let r = clear_of(Rect::from_center_size(at, g.size() + vec2(16.0, 9.0)), &self.tags.borrow());
        self.tags.borrow_mut().push(r);
        widgets::shadows(self.p, r, cr(8.0), &self.t.shadow_sm());
        self.p.rect(r, cr(8.0), self.t.surface, Stroke::new(1.0, self.t.line), StrokeKind::Inside);
        put(self.p, r.center(), Align2::CENTER_CENTER, g);
    }

    /// A dimension from `a` to `b`: the line, arrows at both ends (inside, or
    /// outside pointing in when it is too short for them), the value on it.
    fn dimension(&self, a: Pos2, b: Pos2, text: &str) {
        self.dimension_out(a, b, None, text);
    }

    /// The same, with the value on the side `out` when it does not fit on the line.
    fn dimension_out(&self, a: Pos2, b: Pos2, out: Option<egui::Vec2>, text: &str) {
        let d = b - a;
        let l = d.length();
        if l < 1.0 {
            self.tag(a, text);
            return;
        }
        let u = d / l;
        let g = galley(self.ui, text, mono(11.5, 600), Color32::WHITE);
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
            self.tag(mid, text);
        } else {
            let n = vec2(-u.y, u.x);
            let flip = match out {
                Some(out) => n.dot(out) < 0.0,
                None => n.y > 0.0 || (n.y == 0.0 && n.x > 0.0),
            };
            let n = if flip { -n } else { n };
            let off = (n.x * tag_w / 2.0).abs() + (n.y * 11.0).abs() + 8.0;
            self.tag(mid + n * off, text);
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
        self.set_out(a, b, n * 22.0, text);
    }

    /// A box's three sides, each along an edge of its outline on screen: the one lower left.
    fn size(&self, cam: &Camera, to: &dyn Fn(Vec3) -> Option<Pos2>, lo: Vec3, hi: Vec3, len: &dyn Fn(f32) -> String) {
        let Some(centre) = to((lo + hi) / 2.0) else { return };
        let eye = cam.eye();
        // Whether the box's side at the low or high end of axis `i` looks at the eye.
        let seen = |i: usize, high: bool| if high { eye[i] > hi[i] } else { eye[i] < lo[i] };
        for i in 0..3 {
            let (j, k) = ((i + 1) % 3, (i + 2) % 3);
            let edges = [(false, false), (false, true), (true, false), (true, true)].map(|(hj, hk)| {
                let mut a = lo;
                a[j] = if hj { hi[j] } else { lo[j] };
                a[k] = if hk { hi[k] } else { lo[k] };
                let mut b = a;
                b[i] = hi[i];
                // On the outline, one of the two sides it joins is seen and the other is not.
                Some((seen(j, hj) != seen(k, hk), to(a)?, to(b)?))
            });
            let low = |q: &(bool, Pos2, Pos2)| (q.1.y + q.2.y) - (q.1.x + q.2.x) * 0.5;
            let pick = edges.iter().flatten().max_by(|a, b| a.0.cmp(&b.0).then(low(a).total_cmp(&low(b))));
            // Too small on screen to hold a dimension: the card has it.
            if let Some(&(_, a, b)) = pick.filter(|(_, a, b)| a.distance(*b) >= 40.0) {
                self.offset_dimension(a, b, centre, &len(hi[i] - lo[i]));
            }
        }
    }

    /// A dimension of `a`–`b` moved out by `by`, with extension lines back to them.
    fn set_out(&self, a: Pos2, b: Pos2, by: egui::Vec2, text: &str) {
        self.extension(a, a + by);
        self.extension(b, b + by);
        // (Away from what it measures, not back over it.)
        self.dimension_out(a + by, b + by, Some(by), text);
    }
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
    fn faces_and_the_gap_between_them() {
        let mut tris = square(20.0, 10.0, 0.0);
        tris.extend(square(20.0, 10.0, 7.5));
        let picks = [PickPart { name: "plate", reference: false, face: vec![0, 0, 1, 1], tris }];
        let m = measure(&picks, None, &[("plate", 0)], &[], &[]);
        let f = &m.faces[0];
        assert!((f.area - 200.0).abs() < 1e-3 && (f.perimeter - 60.0).abs() < 1e-3);
        assert_eq!((f.surface.as_str(), f.disc), ("Plane", None));
        assert_eq!(m.headline(0), Some(("Area", "200".into(), "mm²".into())));
        assert_eq!(m.headline(1), Some(("Area", "2".into(), "cm²".into())));
        assert!(m.details(0).contains(&("Size", "20 × 10 mm".into())), "{:?}", m.details(0));
        let m = measure(&picks, None, &[("plate", 0), ("plate", 1)], &[], &[]);
        assert_eq!(m.headline(0), Some(("Normal distance", "7.5".into(), "mm".into())));
        let p = m.pair.unwrap();
        assert!((p.gap.unwrap() - 7.5).abs() < 1e-4 && (p.min.0 - 7.5).abs() < 1e-4);
    }

    #[test]
    fn a_round_face_has_a_diameter_and_a_square_one_has_none() {
        // A ring, 11 mm across with a 4 mm hole, as a fan of quads.
        let at = |r: f32, i: usize| {
            let a = i as f32 / 48.0 * std::f32::consts::TAU;
            vec3(3.0 + r * a.cos(), r * a.sin(), 1.0)
        };
        let tris: Vec<[Vec3; 3]> = (0..48).flat_map(|i| [[at(2.0, i), at(5.5, i), at(5.5, i + 1)], [at(2.0, i), at(5.5, i + 1), at(2.0, i + 1)]]).collect();
        let picks = [PickPart { name: "washer", reference: false, face: vec![0; tris.len()], tris }];
        let m = measure(&picks, None, &[("washer", 0)], &[], &[]);
        assert!((m.faces[0].disc.unwrap() - 5.5).abs() < 1e-3);
        assert!(m.details(0).contains(&("Diameter", "11 mm".into())), "{:?}", m.details(0));
        let square = square(10.0, 10.0, 0.0);
        let picks = [PickPart { name: "tile", reference: false, face: vec![0; 2], tris: square }];
        assert_eq!(measure(&picks, None, &[("tile", 0)], &[], &[]).faces[0].disc, None);
    }

    #[test]
    fn a_feature_is_measured_whole() {
        let src = "part plate material PLA {\n  body = box(40, 20, h: 5)\n  holes = cut hole(d: 4) on body.top at [{x: -10}, {x: 10}] through\n}\n";
        let b = crate::real::build(src, std::path::Path::new("measure.weave"));
        assert_eq!(b.errors, 0, "{}", b.digest);
        let p = b.part("plate").unwrap();
        let picks = [PickPart { name: "plate", reference: false, face: p.tri_face.clone(), tris: p.tris.clone() }];
        let whole = |f: &str| measure_feature(&picks, &b, "plate", &super::super::faces_of(p, f), &[], &[]).unwrap();
        let body = whole("body");
        assert_eq!(body.headline(0), Some(("Size", "40 × 20 × 5".into(), "mm".into())));
        // Two holes of one size: that, and how many.
        let holes = whole("holes");
        assert_eq!(holes.headline(0), Some(("Diameter", "4".into(), "mm".into())));
        let lines = holes.details(0);
        assert!(lines.contains(&("Count", "2".into())) && lines.contains(&("Length", "5 mm".into())), "{lines:?}");
    }

    #[test]
    fn nothing_covers_a_value() {
        let tag = Rect::from_center_size(pos2(100.0, 100.0), vec2(80.0, 24.0));
        let badge = Rect::from_center_size(pos2(110.0, 104.0), vec2(22.0, 22.0));
        let moved = clear_of(badge, &[tag]);
        assert!(!moved.intersects(tag) && moved.center().x == 110.0 && moved.top() > tag.bottom(), "{moved:?}");
        // One already clear stays.
        assert_eq!(clear_of(moved, &[tag]), moved);
    }
}
