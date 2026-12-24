//! Geometric queries the language needs for placement: where a face is, how thick a wall is.

use ploceus_geom::math::Math;
use crate::topo::{Body, FaceId};
use crate::uvpoly::{FacePoly, face_loops, loops_contain_cached};
use ploceus_geom::{Curve, Frame, Surface, Vec2, Vec3, tol, v2, v3};

/// A flat face as a placement target: frame at its area centroid with z along the outward
/// normal (x/y as `Frame::from_normal`), and its extent in that frame's (x, y).
#[derive(Clone, Debug)]
pub struct FacePlace {
    pub frame: Frame,
    pub lo: Vec2,
    pub hi: Vec2,
    pub area: f64,
    /// The outer boundary's corners in the frame's x, y, anticlockwise seen from outside,
    /// when that boundary is all straight lines.
    pub outline: Option<Vec<Vec2>>,
}

/// Placement data for a flat face; `None` if the face is curved.
pub fn face_place(b: &Body, f: FaceId) -> Option<FacePlace> {
    let face = &b.faces[f.ix()];
    let Surface::Plane { frame: pf } = *b.surface_of(f) else {
        return None;
    };
    let n = if face.sense { pf.z } else { -pf.z };
    let (area, c) = crate::mass::face_area_centroid(b, f);
    let frame = Frame::from_normal(c, n);
    let (mut lo, mut hi) = (
        v2(f64::INFINITY, f64::INFINITY),
        v2(f64::NEG_INFINITY, f64::NEG_INFINITY),
    );
    for &l in &face.loops {
        for &ce in &b.loops[l.ix()].coedges {
            let e = &b.edges[b.coedges[ce.ix()].edge.ix()];
            let k = e.curve.segments_for(e.t1 - e.t0, 1e-3, 0.05);
            for j in 0..=k {
                let p = frame.to_local(e.curve.eval(e.t0 + (e.t1 - e.t0) * j as f64 / k as f64));
                lo = v2(lo.x.min(p.x), lo.y.min(p.y));
                hi = v2(hi.x.max(p.x), hi.y.max(p.y));
            }
        }
    }
    // The outer loop (largest area) as corners, if it is all lines.
    let mut outline: Option<Vec<Vec2>> = None;
    let mut best = 0.0;
    for &l in &face.loops {
        let mut pts = Vec::new();
        let mut straight = true;
        for &ce in &b.loops[l.ix()].coedges {
            let co = &b.coedges[ce.ix()];
            let e = &b.edges[co.edge.ix()];
            if !matches!(e.curve, ploceus_geom::Curve::Line { .. }) {
                straight = false;
                break;
            }
            let t = if co.forward { e.t0 } else { e.t1 };
            { let q = frame.to_local(e.curve.eval(t)); pts.push(v2(q.x, q.y)); }
        }
        if !straight || pts.len() < 3 {
            continue;
        }
        let a: f64 = (0..pts.len()).map(|i| pts[i].cross(pts[(i + 1) % pts.len()])).sum::<f64>() / 2.0;
        if a.abs() > best {
            best = a.abs();
            if a < 0.0 {
                pts.reverse();
            }
            outline = Some(pts);
        }
    }
    Some(FacePlace {
        frame,
        lo,
        hi,
        area: area.abs(),
        outline,
    })
}

/// A round face (cylinder or cone) as a placement target. `axis` has its origin on the axis,
/// z along it; the face spans heights `h0..h1` along z. The radius at height h is
/// `radius + slope * h`. `convex` is false for the inside of a bore.
#[derive(Clone, Copy, Debug)]
pub struct RoundPlace {
    pub axis: Frame,
    pub radius: f64,
    pub slope: f64,
    pub h0: f64,
    pub h1: f64,
    pub convex: bool,
    /// For a face that covers only part of the way round (a rounded corner): the direction
    /// from the axis to the middle of the face. Zero for a face all the way round.
    pub mid: Vec3,
}

impl RoundPlace {
    pub fn radius_at(&self, h: f64) -> f64 {
        self.radius + self.slope * h
    }
    /// A frame on the surface at angle `a` (radians, from the axis frame's x towards its y)
    /// and height h: z along the outward normal, x around the axis, y along it (up the
    /// generator).
    pub fn frame_at(&self, a: f64, h: f64) -> Frame {
        let f = &self.axis;
        let radial = f.x * a.dcos() + f.y * a.dsin();
        let around = f.x * -a.dsin() + f.y * a.dcos();
        let origin = f.origin + f.z * h + radial * self.radius_at(h);
        // The generator leans out by the slope; the normal leans back.
        let up = (f.z + radial * self.slope).normalized();
        let n = (radial - f.z * self.slope).normalized();
        let n = if self.convex { n } else { -n };
        Frame { origin, x: if self.convex { around } else { -around }, y: up, z: n }
    }
}

/// Placement data for faces on one cylinder or cone (all faces of a round feature, which a
/// boolean may have split); `None` for other surfaces.
pub fn round_place(b: &Body, faces: &[FaceId]) -> Option<RoundPlace> {
    let f0 = *faces.first()?;
    let (frame, radius, slope) = match *b.surface_of(f0) {
        Surface::Cylinder { frame, radius } => (frame, radius, 0.0),
        Surface::Cone { frame, radius, half_angle } => (frame, radius, half_angle.dtan()),
        _ => return None,
    };
    let (mut h0, mut h1) = (f64::INFINITY, f64::NEG_INFINITY);
    let (mut sum, mut count) = (Vec3::ZERO, 0usize);
    for &f in faces {
        if !b.surface_of(f).same_domain(b.surface_of(f0), tol::LINEAR) {
            return None;
        }
        for &l in &b.faces[f.ix()].loops {
            for &ce in &b.loops[l.ix()].coedges {
                let e = &b.edges[b.coedges[ce.ix()].edge.ix()];
                let k = e.curve.segments_for(e.t1 - e.t0, 1e-3, 0.05);
                for j in 0..=k {
                    let p = e.curve.eval(e.t0 + (e.t1 - e.t0) * j as f64 / k as f64) - frame.origin;
                    let h = p.dot(frame.z);
                    h0 = h0.min(h);
                    h1 = h1.max(h);
                    let r = p - frame.z * h;
                    if r.length() > 1e-9 {
                        sum = sum + r.normalized();
                        count += 1;
                    }
                }
            }
        }
    }
    let mid = if count > 0 && sum.length() > 0.2 * count as f64 { sum.normalized() } else { Vec3::ZERO };
    Some(RoundPlace { axis: frame, radius, slope, h0, h1, convex: b.faces[f0.ix()].sense, mid })
}

/// Whether a cylinder's or cone's face goes most of the way round it: a bore or a pin, also one
/// that another hole or a slit breaks into, and no rounded corner.
pub fn goes_round(b: &Body, f: FaceId) -> bool {
    let (Surface::Cylinder { frame, .. } | Surface::Cone { frame, .. }) = *b.surface_of(f) else { return false };
    let mut at: Vec<f64> = Vec::new();
    for &l in &b.faces[f.ix()].loops {
        for &ce in &b.loops[l.ix()].coedges {
            let e = &b.edges[b.coedges[ce.ix()].edge.ix()];
            let k = e.curve.segments_for(e.t1 - e.t0, 1e-3, 0.05);
            at.extend((0..=k).map(|j| e.curve.eval(e.t0 + (e.t1 - e.t0) * j as f64 / k as f64) - frame.origin).map(|p| p.dot(frame.y).datan2(p.dot(frame.x))));
        }
    }
    at.sort_unstable_by(f64::total_cmp);
    let (Some(first), Some(last)) = (at.first(), at.last()) else { return false };
    let widest = at.windows(2).map(|w| w[1] - w[0]).fold(first + std::f64::consts::TAU - last, f64::max);
    widest < 0.9 * std::f64::consts::PI
}

/// A box round a flat, cylindrical or conical face's boundary curves (lines by their ends,
/// circles whole, splines by their control points): None for other faces, or a boundary
/// curve of another kind.
fn ruled_face_box(b: &Body, f: FaceId, s: &Surface) -> Option<(Vec3, Vec3)> {
    if !matches!(s, Surface::Plane { .. } | Surface::Cylinder { .. } | Surface::Cone { .. }) {
        return None;
    }
    let mut acc: Option<(Vec3, Vec3)> = None;
    let mut add = |p: Vec3| acc = Some(acc.map_or((p, p), |(lo, hi): (Vec3, Vec3)| (lo.min(p), hi.max(p))));
    for &l in &b.faces[f.ix()].loops {
        for &c in &b.loops[l.ix()].coedges {
            let e = &b.edges[b.coedges[c.ix()].edge.ix()];
            match &e.curve {
                Curve::Line { .. } => {
                    add(e.curve.eval(e.t0));
                    add(e.curve.eval(e.t1));
                }
                Curve::Circle { frame, radius } => {
                    let r = v3(*radius, *radius, *radius);
                    add(frame.origin - r);
                    add(frame.origin + r);
                }
                Curve::Spline(sp) if sp.weights.iter().all(|&w| w > 0.0) => {
                    for &q in &sp.ctrl {
                        add(q);
                    }
                }
                _ => return None,
            }
        }
    }
    acc
}

/// A body made ready for many rays: what a ray needs of a face is worked out when a ray first
/// meets its surface, and kept for the next one.
pub struct Rays<'a> {
    body: &'a Body,
    faces: Vec<(Option<Option<(Vec3, Vec3)>>, Option<std::sync::Arc<RayFace>>)>,
}

/// A face's loops as rays test them, remembered by the face's content across bodies and calls.
struct RayFace {
    loops: Vec<crate::uvpoly::UvLoop>,
    poly: FacePoly,
    cache: crate::uvpoly::UvCache,
}

static RAY_FACES: crate::memo::FaceMemo<std::sync::Arc<RayFace>> = crate::memo::FaceMemo::new(8192);

/// Every crossing of the ray o + s d (s > 0) with the body's faces, nearest first. (Many rays
/// at one body: `Rays`.)
pub fn ray_hits(b: &Body, o: Vec3, d: Vec3) -> Vec<(f64, FaceId)> {
    Rays::new(b).hits(o, d)
}

impl<'a> Rays<'a> {
    pub fn new(body: &'a Body) -> Rays<'a> {
        Rays { body, faces: (0..body.faces.len()).map(|_| (None, None)).collect() }
    }

    /// As `ray_hits`.
    pub fn hits(&mut self, o: Vec3, d: Vec3) -> Vec<(f64, FaceId)> {
        let b = self.body;
        let mut out = Vec::new();
        for fi in 0..b.faces.len() {
            let f = FaceId(fi as u32);
            let s = b.surface_of(f);
            let mut hits = crate::intersect::ray_surface(o, d, s);
            // A flat, cylindrical or conical face lies inside its boundary's box (each of its
            // points is on a ruling that leaves the face across the boundary both ways): hits
            // outside that box miss without sampling the face's loops.
            if !hits.is_empty()
                && let Some((lo, hi)) = *self.faces[fi].0.get_or_insert_with(|| ruled_face_box(b, f, s))
            {
                hits.retain(|&t| {
                    let p = o + d * t;
                    let m = 1e-5;
                    p.x >= lo.x - m && p.x <= hi.x + m && p.y >= lo.y - m && p.y <= hi.y + m && p.z >= lo.z - m && p.z <= hi.z + m
                });
            }
            if hits.iter().all(|&t| t <= tol::LINEAR) {
                continue;
            }
            let RayFace { loops, poly, cache } = &**self.faces[fi].1.get_or_insert_with(|| RAY_FACES.get(b, f, || {
                let loops = face_loops(b, f);
                let (poly, cache) = (FacePoly::new(&loops, s), crate::uvpoly::contain_cache(&loops));
                std::sync::Arc::new(RayFace { loops, poly, cache })
            }));
            for t in hits {
                if t <= tol::LINEAR {
                    continue;
                }
                let uv = poly.unwrap_u(s, s.project(o + d * t));
                // On a seam the point may sit at either end of the face's u range.
                let period = s.u_period().unwrap_or(0.0);
                // (Or exactly on the seam's line, where a cut across the seam leaves it inside the
                // face: a hair either side too.)
                let cands = if period > 0.0 {
                    let w = uv.x.rem_euclid(period);
                    let near_seam = w < 1e-6 || w > period - 1e-6;
                    let dus: &[f64] = if near_seam { &[0.0, 1e-7, -1e-7] } else { &[0.0] };
                    dus.iter().flat_map(|du| [-1.0, 0.0, 1.0].map(|k| v2(uv.x + du + k * period, uv.y))).collect()
                } else {
                    vec![uv]
                };
                if cands.iter().any(|&q| loops_contain_cached(loops, cache, q) != Some(false)) {
                    out.push((t, f));
                }
            }
        }
        out.sort_by(|a, b| a.0.total_cmp(&b.0));
        out
    }
}
