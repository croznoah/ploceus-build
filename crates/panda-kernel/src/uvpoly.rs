//! Faces as polygons in their (u, v) space, for inside tests and interior points.
//! Pcurves are sampled finely; this is only used to *locate* points, never to build geometry.

use crate::topo::{Body, FaceId};
use panda_geom::{PCurve, Surface, Vec2, Vec3, v2};
use spade::{ConstrainedDelaunayTriangulation, Point2, Triangulation};
use std::f64::consts::TAU;

/// A loop of oriented pcurve pieces: (pcurve, t_from, t_to).
pub type UvLoop = Vec<(PCurve, f64, f64)>;

pub fn sample_loop(l: &UvLoop) -> Vec<Vec2> {
    let mut out = Vec::new();
    for &(pc, a, b) in l {
        let n = match pc {
            PCurve::Line { .. } => 1,
            PCurve::Circle { .. } => ((b - a).abs() / (TAU / 48.0)).ceil().max(2.0) as usize,
        };
        for k in 0..n {
            out.push(pc.eval(a + (b - a) * k as f64 / n as f64));
        }
    }
    out
}

pub fn face_loops(b: &Body, f: FaceId) -> Vec<UvLoop> {
    b.faces[f.ix()]
        .loops
        .iter()
        .map(|&l| {
            b.loops[l.ix()]
                .coedges
                .iter()
                .map(|&c| {
                    let (t0, t1) = b.coedge_range(c);
                    (b.coedges[c.ix()].pcurve, t0, t1)
                })
                .collect()
        })
        .collect()
}

/// Polygons of a face's loops plus its u window (for periodic surfaces).
#[derive(Clone, Debug)]
pub struct FacePoly {
    pub polys: Vec<Vec<Vec2>>,
    pub umin: f64,
    pub umax: f64,
    pub scale: (f64, f64),
}

impl FacePoly {
    pub fn new(loops: &[UvLoop], s: &Surface) -> FacePoly {
        let polys: Vec<Vec<Vec2>> = loops.iter().map(sample_loop).collect();
        let (mut umin, mut umax) = (f64::INFINITY, f64::NEG_INFINITY);
        for p in polys.iter().flatten() {
            umin = umin.min(p.x);
            umax = umax.max(p.x);
        }
        FacePoly { polys, umin, umax, scale: s.metric_scale() }
    }

    /// Bring a projected u (in [0, 2pi)) into this face's u window.
    pub fn unwrap_u(&self, s: &Surface, mut uv: Vec2) -> Vec2 {
        if s.u_period().is_some() {
            let mid = (self.umin + self.umax) / 2.0;
            while uv.x < mid - std::f64::consts::PI {
                uv.x += TAU;
            }
            while uv.x > mid + std::f64::consts::PI {
                uv.x -= TAU;
            }
        }
        uv
    }

    /// Even–odd containment.
    pub fn contains(&self, p: Vec2) -> bool {
        let mut odd = false;
        for poly in &self.polys {
            let n = poly.len();
            for k in 0..n {
                let (a, c) = (poly[k], poly[(k + 1) % n]);
                if (a.y > p.y) != (c.y > p.y) {
                    let x = a.x + (p.y - a.y) / (c.y - a.y) * (c.x - a.x);
                    if x > p.x {
                        odd = !odd;
                    }
                }
            }
        }
        odd
    }

    /// Distance to the boundary in metric-scaled uv (≈ mm).
    pub fn boundary_distance(&self, p: Vec2) -> f64 {
        let (su, sv) = self.scale;
        let sc = |q: Vec2| v2(q.x * su, q.y * sv);
        let ps = sc(p);
        let mut best = f64::INFINITY;
        for poly in &self.polys {
            let n = poly.len();
            for k in 0..n {
                let (a, c) = (sc(poly[k]), sc(poly[(k + 1) % n]));
                best = best.min(seg_dist(ps, a, c));
            }
        }
        best
    }

    /// A point well inside the region: centroid of the largest triangle of its triangulation.
    pub fn interior_point(&self) -> Option<Vec2> {
        let (su, sv) = self.scale;
        let mut cdt: ConstrainedDelaunayTriangulation<Point2<f64>> = ConstrainedDelaunayTriangulation::new();
        for poly in &self.polys {
            let hs: Vec<_> = poly.iter().filter_map(|p| cdt.insert(Point2::new(p.x * su, p.y * sv)).ok()).collect();
            for k in 0..hs.len() {
                let (a, b) = (hs[k], hs[(k + 1) % hs.len()]);
                if a != b && cdt.can_add_constraint(a, b) {
                    cdt.add_constraint(a, b);
                }
            }
        }
        let mut best: Option<(f64, Vec2)> = None;
        for f in cdt.inner_faces() {
            let [a, b, c] = f.vertices().map(|v| v.position());
            let area = ((b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x)).abs() / 2.0;
            let cen = v2((a.x + b.x + c.x) / 3.0 / su, (a.y + b.y + c.y) / 3.0 / sv);
            if self.contains(cen) && best.is_none_or(|(ba, _)| area > ba) {
                best = Some((area, cen));
            }
        }
        best.map(|(_, p)| p)
    }
}

fn seg_dist(p: Vec2, a: Vec2, b: Vec2) -> f64 {
    let d = b - a;
    let l2 = d.dot(d);
    let t = if l2 > 0.0 { ((p - a).dot(d) / l2).clamp(0.0, 1.0) } else { 0.0 };
    p.distance(a + d * t)
}

/// Is a 3D point on this face (within `tol` of the surface and inside its loops)?
pub fn point_on_face(s: &Surface, fp: &FacePoly, p: Vec3, tol: f64) -> bool {
    let uv = fp.unwrap_u(s, s.project(p));
    s.eval(uv.x, uv.y).distance(p) <= tol && (fp.contains(uv) || fp.boundary_distance(uv) <= tol)
}

/// Exact even–odd containment against pcurve loops (no sampling). Probe rays that pass
/// through a vertex or touch a curve tangentially are retried in another direction;
/// `None` if every direction was degenerate.
pub fn loops_contain(loops: &[UvLoop], p: Vec2) -> Option<bool> {
    const DIRS: [f64; 6] = [0.3713, 1.9187, 2.7241, 4.0453, 5.4977, 3.3301];
    'dir: for &th in &DIRS {
        let d = v2(th.cos(), th.sin());
        let mut odd = false;
        for l in loops {
            for &(pc, a, b) in l {
                let (lo, hi) = if a < b { (a, b) } else { (b, a) };
                let eps = 1e-9 * (hi - lo).max(1e-9);
                match pc {
                    PCurve::Line { origin, dir } => {
                        let den = dir.cross(d);
                        let w = p - origin;
                        if den.abs() < 1e-14 * dir.length() {
                            if w.cross(d).abs() < 1e-12 {
                                continue 'dir;
                            }
                            continue;
                        }
                        let t = w.cross(d) / den;
                        let s = w.cross(dir) / den;
                        if t < lo - eps || t > hi + eps || s <= 0.0 {
                            continue;
                        }
                        if (t - lo).abs() <= eps || (t - hi).abs() <= eps {
                            continue 'dir;
                        }
                        odd = !odd;
                    }
                    PCurve::Circle { center, ax, ay } => {
                        let (ca, cb, cc) = (ax.cross(d), ay.cross(d), (center - p).cross(d));
                        let m = (ca * ca + cb * cb).sqrt();
                        if m < 1e-300 {
                            continue;
                        }
                        if (cc.abs() - m).abs() < 1e-12 * m {
                            continue 'dir; // tangent
                        }
                        for r in crate::intersect::trig_roots(ca, cb, cc) {
                            for k in -2..=2 {
                                let t = r + k as f64 * TAU;
                                if t < lo - eps || t > hi + eps {
                                    continue;
                                }
                                if (t - lo).abs() <= eps || (t - hi).abs() <= eps {
                                    continue 'dir;
                                }
                                if (pc.eval(t) - p).dot(d) > 0.0 {
                                    odd = !odd;
                                }
                            }
                        }
                    }
                }
            }
        }
        return Some(odd);
    }
    None
}

impl FacePoly {
    /// Points well inside the region, best first: centroids of the largest triangles of its
    /// triangulation. Callers verify them exactly.
    pub fn interior_candidates(&self, n: usize) -> Vec<Vec2> {
        let (su, sv) = self.scale;
        let mut cdt: ConstrainedDelaunayTriangulation<Point2<f64>> = ConstrainedDelaunayTriangulation::new();
        for poly in &self.polys {
            let hs: Vec<_> = poly.iter().filter_map(|p| cdt.insert(Point2::new(p.x * su, p.y * sv)).ok()).collect();
            for k in 0..hs.len() {
                let (a, b) = (hs[k], hs[(k + 1) % hs.len()]);
                if a != b && cdt.can_add_constraint(a, b) {
                    cdt.add_constraint(a, b);
                }
            }
        }
        let mut tris: Vec<(f64, Vec2)> = cdt
            .inner_faces()
            .map(|f| {
                let [a, b, c] = f.vertices().map(|v| v.position());
                let area = ((b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x)).abs() / 2.0;
                (area, v2((a.x + b.x + c.x) / 3.0 / su, (a.y + b.y + c.y) / 3.0 / sv))
            })
            .filter(|(_, c)| self.contains(*c))
            .collect();
        tris.sort_by(|a, b| b.0.total_cmp(&a.0));
        tris.into_iter().take(n).map(|t| t.1).collect()
    }
}
