//! Geometric queries the language needs for placement: where a face is, how thick a wall is.

use crate::topo::{Body, FaceId};
use crate::uvpoly::{FacePoly, face_loops, loops_contain};
use panda_geom::{Frame, Surface, Vec2, Vec3, tol, v2};

/// A flat face as a placement target: frame at its area centroid with z along the outward
/// normal (x/y as `Frame::from_normal`), and its extent in that frame's (x, y).
#[derive(Clone, Copy, Debug)]
pub struct FacePlace {
    pub frame: Frame,
    pub lo: Vec2,
    pub hi: Vec2,
    pub area: f64,
}

/// Placement data for a flat face; `None` if the face is curved.
pub fn face_place(b: &Body, f: FaceId) -> Option<FacePlace> {
    let face = &b.faces[f.ix()];
    let Surface::Plane { frame: pf } = *b.surface_of(f) else { return None };
    let n = if face.sense { pf.z } else { -pf.z };
    let (area, c) = crate::mass::face_area_centroid(b, f);
    let frame = Frame::from_normal(c, n);
    let (mut lo, mut hi) = (v2(f64::INFINITY, f64::INFINITY), v2(f64::NEG_INFINITY, f64::NEG_INFINITY));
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
    Some(FacePlace { frame, lo, hi, area: area.abs() })
}

/// Every crossing of the ray o + s d (s > 0) with the body's faces, nearest first.
pub fn ray_hits(b: &Body, o: Vec3, d: Vec3) -> Vec<(f64, FaceId)> {
    let mut out = Vec::new();
    for fi in 0..b.faces.len() {
        let f = FaceId(fi as u32);
        let s = *b.surface_of(f);
        let hits = crate::intersect::ray_surface(o, d, &s);
        if hits.iter().all(|&t| t <= tol::LINEAR) {
            continue;
        }
        let loops = face_loops(b, f);
        let poly = FacePoly::new(&loops, &s);
        for t in hits {
            if t <= tol::LINEAR {
                continue;
            }
            let uv = poly.unwrap_u(&s, s.project(o + d * t));
            if loops_contain(&loops, uv) != Some(false) {
                out.push((t, f));
            }
        }
    }
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
    out
}
