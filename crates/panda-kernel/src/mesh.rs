//! Watertight tessellation of a B-rep body, for display and STL/3MF export only.
//!
//! Each edge is sampled once and both faces reuse those samples, so the mesh is closed by
//! construction. Each face is triangulated in its (u, v) space with a constrained Delaunay
//! triangulation (scaled so parameter space is roughly isometric), then mapped onto the exact surface.
//! Every triangle remembers its B-rep face, which is how picking maps pixels to names.

use crate::topo::{Body, FaceId};
use panda_geom::{Vec2, Vec3, v2};
use spade::{ConstrainedDelaunayTriangulation, HasPosition, Point2, Triangulation};
use std::collections::HashMap;

#[derive(Clone, Copy, Debug)]
pub struct MeshParams {
    /// Max distance between a triangle and the exact surface (mm).
    pub chord_tol: f64,
    /// Max angle turned per segment on curved edges (rad).
    pub max_angle: f64,
}

impl Default for MeshParams {
    fn default() -> Self {
        MeshParams {
            chord_tol: 0.01,
            max_angle: 0.2,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Mesh {
    pub positions: Vec<Vec3>,
    pub triangles: Vec<[u32; 3]>,
    /// B-rep face of each triangle.
    pub tri_face: Vec<FaceId>,
}

impl Mesh {
    /// Every undirected edge shared by exactly two triangles, in opposite directions.
    pub fn is_watertight(&self) -> bool {
        let mut count: HashMap<(u32, u32), i32> = HashMap::new();
        for t in &self.triangles {
            for k in 0..3 {
                let (a, b) = (t[k], t[(k + 1) % 3]);
                *count.entry((a, b)).or_default() += 1;
            }
        }
        count
            .iter()
            .all(|(&(a, b), &n)| n == 1 && count.get(&(b, a)) == Some(&1))
    }
    /// Signed volume of the closed mesh.
    pub fn volume(&self) -> f64 {
        self.triangles
            .iter()
            .map(|t| {
                let [a, b, c] = t.map(|i| self.positions[i as usize]);
                a.dot(b.cross(c)) / 6.0
            })
            .sum()
    }
}

#[derive(Clone, Copy)]
struct V {
    p: Point2<f64>,
    id: u32,
    /// Unscaled (u, v): a seam vertex appears at two positions with one id.
    uv: Vec2,
}
impl HasPosition for V {
    type Scalar = f64;
    fn position(&self) -> Point2<f64> {
        self.p
    }
}

pub fn tessellate(b: &Body, params: &MeshParams) -> Mesh {
    let mut mesh = Mesh::default();
    // Shared vertices.
    let vert_ix: Vec<u32> = b
        .vertices
        .iter()
        .map(|v| {
            mesh.positions.push(v.point);
            mesh.positions.len() as u32 - 1
        })
        .collect();
    // Shared edge samples: (t, mesh index) from t0 to t1 inclusive.
    let edge_samples: Vec<Vec<(f64, u32)>> = b
        .edges
        .iter()
        .map(|e| {
            let n = e
                .curve
                .segments_for(e.t1 - e.t0, params.chord_tol, params.max_angle);
            (0..=n)
                .map(|k| {
                    let t = e.t0 + (e.t1 - e.t0) * k as f64 / n as f64;
                    let id = if k == 0 {
                        vert_ix[e.start.ix()]
                    } else if k == n {
                        vert_ix[e.end.ix()]
                    } else {
                        mesh.positions.push(e.curve.eval(t));
                        mesh.positions.len() as u32 - 1
                    };
                    (t, id)
                })
                .collect()
        })
        .collect();

    for fi in 0..b.faces.len() {
        tessellate_face(b, FaceId(fi as u32), &edge_samples, params, &mut mesh);
    }
    mesh
}

fn tessellate_face(
    b: &Body,
    f: FaceId,
    samples: &[Vec<(f64, u32)>],
    params: &MeshParams,
    mesh: &mut Mesh,
) {
    let face = &b.faces[f.ix()];
    let s = *b.surface_of(f);
    let (su, sv) = s.metric_scale();
    let scale = |p: Vec2| Point2::new(p.x * su, p.y * sv);

    // Boundary polygons in uv, each point tagged with its mesh vertex.
    let mut polys: Vec<Vec<(Vec2, u32)>> = Vec::new();
    // One uv position per vertex (two for a seam vertex, a period apart): pcurves meeting at
    // a vertex agree only to round-off.
    let mut seen: HashMap<u32, Vec<Vec2>> = HashMap::new();
    let mut snap = |uv: Vec2, id: u32| -> Vec2 {
        let list = seen.entry(id).or_default();
        if let Some(&q) = list.iter().find(|q| (**q - uv).length() < 1e-4) {
            return q;
        }
        list.push(uv);
        uv
    };
    for &l in &face.loops {
        let mut poly = Vec::new();
        for &c in &b.loops[l.ix()].coedges {
            let ce = &b.coedges[c.ix()];
            let smp: &Vec<(f64, u32)> = &samples[ce.edge.ix()];
            let ordered: Box<dyn Iterator<Item = &(f64, u32)>> = if ce.forward {
                Box::new(smp.iter())
            } else {
                Box::new(smp.iter().rev())
            };
            // Skip the last point: it starts the next coedge.
            let count = smp.len() - 1;
            for &(t, id) in ordered.take(count) {
                poly.push((snap(ce.pcurve.eval(t), id), id));
            }
        }
        polys.push(poly);
    }

    let mut cdt: ConstrainedDelaunayTriangulation<V> = ConstrainedDelaunayTriangulation::new();
    for poly in &polys {
        let handles: Vec<_> = poly
            .iter()
            .map(|&(uv, id)| {
                cdt.insert(V {
                    p: scale(uv),
                    id,
                    uv,
                })
                .expect("finite uv")
            })
            .collect();
        for k in 0..handles.len() {
            let (a, c) = (handles[k], handles[(k + 1) % handles.len()]);
            if a != c && cdt.can_add_constraint(a, c) {
                cdt.add_constraint(a, c);
            }
        }
    }

    // Interior points. A surface straight in v (cylinder, cone) needs columns of points only
    // at the heights of its boundary vertices, so no triangle spans a wide angle; a surface
    // curved both ways needs a grid.
    if s.ruled_in_v() && s.u_period().is_some() {
        let (lo, hi) = uv_bounds(&polys);
        let step_u = grid_step(su, params);
        let nu = (((hi.x - lo.x) / step_u).ceil() as usize).max(1);
        let mut levels: Vec<f64> = polys.iter().flatten().map(|p| p.0.y).collect();
        levels.sort_by(f64::total_cmp);
        levels.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
        for &v in &levels {
            for i in 1..nu {
                let uv = v2(lo.x + (hi.x - lo.x) * i as f64 / nu as f64, v);
                if inside(&polys, uv) && boundary_gap(&polys, uv, su, sv) > 1e-6 {
                    mesh.positions.push(s.eval(uv.x, uv.y));
                    let id = mesh.positions.len() as u32 - 1;
                    let _ = cdt.insert(V {
                        p: scale(uv),
                        id,
                        uv,
                    });
                }
            }
        }
    } else if !s.ruled_in_v() {
        let (lo, hi) = uv_bounds(&polys);
        let step_u = grid_step(su, params);
        let step_v = grid_step(sv, params);
        let nu = (((hi.x - lo.x) / step_u).ceil() as usize).max(1);
        let nv = (((hi.y - lo.y) / step_v).ceil() as usize).max(1);
        for i in 1..nu {
            for j in 1..nv {
                let uv = v2(
                    lo.x + (hi.x - lo.x) * i as f64 / nu as f64,
                    lo.y + (hi.y - lo.y) * j as f64 / nv as f64,
                );
                if inside(&polys, uv) && boundary_gap(&polys, uv, su, sv) > 1e-6 {
                    mesh.positions.push(s.eval(uv.x, uv.y));
                    let id = mesh.positions.len() as u32 - 1;
                    let _ = cdt.insert(V {
                        p: scale(uv),
                        id,
                        uv,
                    });
                }
            }
        }
    }

    for tri in cdt.inner_faces() {
        let vs = tri.vertices().map(|h| *h.data());
        // Collinear boundary points can leave a zero-area sliver whose centroid sits on the boundary.
        let (p0, p1, p2) = (vs[0].p, vs[1].p, vs[2].p);
        let area2 = ((p1.x - p0.x) * (p2.y - p0.y) - (p1.y - p0.y) * (p2.x - p0.x)).abs();
        let span = (p1.x - p0.x)
            .abs()
            .max((p1.y - p0.y).abs())
            .max((p2.x - p0.x).abs())
            .max((p2.y - p0.y).abs());
        if area2 <= 1e-12 * span * span {
            continue;
        }
        let c = (vs[0].uv + vs[1].uv + vs[2].uv) / 3.0;
        if !inside(&polys, c) {
            continue;
        }
        // CDT triangles are counter-clockwise in uv, so they face along the natural normal.
        let [a, bb, cc] = vs.map(|v| v.id);
        if a == bb || bb == cc || a == cc {
            continue;
        }
        mesh.triangles
            .push(if face.sense { [a, bb, cc] } else { [a, cc, bb] });
        mesh.tri_face.push(f);
    }
}

fn grid_step(scale: f64, params: &MeshParams) -> f64 {
    // Arc step for the chord tolerance on a radius ~ scale, expressed in parameter units.
    let r = scale.max(1e-6);
    let a = if params.chord_tol >= r {
        1.0
    } else {
        2.0 * (1.0 - params.chord_tol / r).acos()
    };
    a.min(params.max_angle).max(1e-3)
}

fn uv_bounds(polys: &[Vec<(Vec2, u32)>]) -> (Vec2, Vec2) {
    let mut lo = v2(f64::INFINITY, f64::INFINITY);
    let mut hi = v2(f64::NEG_INFINITY, f64::NEG_INFINITY);
    for p in polys.iter().flatten() {
        lo = v2(lo.x.min(p.0.x), lo.y.min(p.0.y));
        hi = v2(hi.x.max(p.0.x), hi.y.max(p.0.y));
    }
    (lo, hi)
}

/// Distance from `p` to the nearest boundary segment, in scaled (≈ mm) units.
fn boundary_gap(polys: &[Vec<(Vec2, u32)>], p: Vec2, su: f64, sv: f64) -> f64 {
    let sc = |q: Vec2| v2(q.x * su, q.y * sv);
    let ps = sc(p);
    let mut best = f64::INFINITY;
    for poly in polys {
        for k in 0..poly.len() {
            let (a, c) = (sc(poly[k].0), sc(poly[(k + 1) % poly.len()].0));
            let d = c - a;
            let l2 = d.dot(d);
            let t = if l2 > 0.0 {
                ((ps - a).dot(d) / l2).clamp(0.0, 1.0)
            } else {
                0.0
            };
            best = best.min((a + d * t - ps).length());
        }
    }
    best
}

/// Even–odd point-in-polygon over all loops.
fn inside(polys: &[Vec<(Vec2, u32)>], p: Vec2) -> bool {
    let mut odd = false;
    for poly in polys {
        let n = poly.len();
        for k in 0..n {
            let (a, c) = (poly[k].0, poly[(k + 1) % n].0);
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
