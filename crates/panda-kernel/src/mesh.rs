//! Watertight tessellation of a B-rep body, for display and STL/3MF export only.
//!
//! Each edge is sampled once and both faces reuse those samples, so the mesh is closed by
//! construction. Each face is triangulated in its (u, v) space with a constrained Delaunay
//! triangulation (scaled so parameter space is roughly isometric), then mapped onto the exact surface.
//! Every triangle remembers its B-rep face, which is how picking maps pixels to names.

use crate::topo::{Body, FaceId};
use panda_geom::{Surface, Vec2, Vec3, v2};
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
    /// Directed triangle edges without an opposite partner, with the face they belong to
    /// (for diagnosing a mesh that is not watertight).
    pub fn open_edges(&self) -> Vec<(Vec3, Vec3, FaceId)> {
        let mut count: HashMap<(u32, u32), (i32, FaceId)> = HashMap::new();
        for (t, f) in self.triangles.iter().zip(&self.tri_face) {
            for k in 0..3 {
                count.entry((t[k], t[(k + 1) % 3])).or_insert((0, *f)).0 += 1;
            }
        }
        count
            .iter()
            .filter(|(k, v)| v.0 != 1 || count.get(&(k.1, k.0)).map(|x| x.0) != Some(1))
            .map(|(&(a, b), &(_, f))| (self.positions[a as usize], self.positions[b as usize], f))
            .collect()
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
            let ts = e.curve.sample_params(e.t0, e.t1, params.chord_tol, params.max_angle);
            let n = ts.len() - 1;
            (0..=n)
                .map(|k| {
                    let t = ts[k];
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

    // The faces on each edge.
    let mut edge_faces: Vec<Vec<u32>> = vec![Vec::new(); b.edges.len()];
    for ce in &b.coedges {
        edge_faces[ce.edge.ix()].push(b.loops[ce.loop_.ix()].face.0);
    }
    let prof = std::env::var_os("PANDA_MESH_PROF").is_some();
    for fi in 0..b.faces.len() {
        let t = std::time::Instant::now();
        let n0 = mesh.triangles.len();
        tessellate_face(b, FaceId(fi as u32), &edge_samples, &edge_faces, params, &mut mesh);
        if prof {
            eprintln!("mesh face {} {}: {:?}, {} tris", fi, b.faces[fi].tag, t.elapsed(), mesh.triangles.len() - n0);
        }
    }
    mesh
}

fn tessellate_face(
    b: &Body,
    f: FaceId,
    samples: &[Vec<(f64, u32)>],
    edge_faces: &[Vec<u32>],
    params: &MeshParams,
    mesh: &mut Mesh,
) {
    let face = &b.faces[f.ix()];
    let s = b.surface_of(f).clone();
    let (su, sv) = s.metric_scale();
    // (spade refuses coordinates so tiny they are almost denormal: flush them.)
    let flush = |x: f64| if x.abs() < 1e-30 { 0.0 } else { x };
    let scale = |p: Vec2| Point2::new(flush(p.x * su), flush(p.y * sv));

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
    // Where each boundary point sits along its edge's samples.
    let mut along: HashMap<u32, Vec<(u32, usize)>> = HashMap::new();
    for &l in &face.loops {
        let mut poly = Vec::new();
        for &c in &b.loops[l.ix()].coedges {
            let ce = &b.coedges[c.ix()];
            let smp: &Vec<(f64, u32)> = &samples[ce.edge.ix()];
            for (k, &(_, id)) in smp.iter().enumerate() {
                along.entry(id).or_default().push((ce.edge.0, k));
            }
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
        // A boundary sampled at many heights (a swept handle's foot): keep levels about a
        // column spacing apart, or the rows multiply.
        if levels.len() > 200 {
            let gap = 0.5 * step_u * su / sv.max(1e-12);
            let mut kept: Vec<f64> = Vec::new();
            for &v in &levels {
                if kept.last().is_none_or(|&l| v - l >= gap) {
                    kept.push(v);
                }
            }
            levels = kept;
        }
        for &v in &levels {
            for i in 1..nu {
                let uv = v2(lo.x + (hi.x - lo.x) * i as f64 / nu as f64, v);
                if inside(&polys, uv) && boundary_gap(&polys, uv, su, sv) > 1e-3 {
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
        let (step_u, step_v) = match &s {
            Surface::Spline(sp) => spline_steps(sp, params),
            _ => (grid_step(su, params), grid_step(sv, params)),
        };
        let nu = (((hi.x - lo.x) / step_u).ceil() as usize).max(1);
        let nv = (((hi.y - lo.y) / step_v).ceil() as usize).max(1);
        for i in 1..nu {
            for j in 1..nv {
                let uv = v2(
                    lo.x + (hi.x - lo.x) * i as f64 / nu as f64,
                    lo.y + (hi.y - lo.y) * j as f64 / nv as f64,
                );
                if inside(&polys, uv) && boundary_gap(&polys, uv, su, sv) > 1e-3 {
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

    // A chord between two samples of one edge that are not neighbours: on a curved surface
    // the face across the edge may hold the same chord (an intersection curve can bend into
    // both faces), which would put four triangles on it. Split such chords.
    if !s.ruled_in_v() {
        for _round in 0..6 {
            let mut mids = Vec::new();
            for e in cdt.undirected_edges() {
                let [va, vb] = e.vertices().map(|h| *h.data());
                let (Some(la), Some(lb)) = (along.get(&va.id), along.get(&vb.id)) else { continue };
                // Two boundary points the face across shares too (on one edge, or on edges
                // with a common neighbour), and not neighbours along the boundary.
                let across = |e: u32| edge_faces[e as usize].iter().copied().filter(move |&g| g != f.0);
                let shared = la.iter().any(|&(ea, ka)| {
                    lb.iter().any(|&(eb, kb)| (ea == eb && ka.abs_diff(kb) >= 2) || (ea != eb && across(ea).any(|g| across(eb).any(|h| h == g))))
                });
                let chord = shared && !la.iter().any(|&(ea, ka)| lb.iter().any(|&(eb, kb)| ea == eb && ka.abs_diff(kb) == 1));
                if !chord {
                    continue;
                }
                let uv = (va.uv + vb.uv) * 0.5;
                // Not a chord across samples in a straight row (a sliver, dropped later).
                let len = (va.p.x - vb.p.x).hypot(va.p.y - vb.p.y);
                if inside(&polys, uv) && boundary_gap(&polys, uv, su, sv) > 1e-4 * len + 1e-9 {
                    mids.push(uv);
                }
            }
            if mids.is_empty() {
                break;
            }
            for uv in mids {
                mesh.positions.push(s.eval(uv.x, uv.y));
                let id = mesh.positions.len() as u32 - 1;
                let _ = cdt.insert(V { p: scale(uv), id, uv });
            }
        }
    }

    // The sliver test below works in the face's (u, v) box scaled to a unit square: the
    // metric scale can be far off for a face (a cone's is its radius at v = 0), and a sliver
    // must not pass for a real triangle because of it.
    let (blo, bhi) = uv_bounds(&polys);
    let ext = v2((bhi.x - blo.x).max(1e-300), (bhi.y - blo.y).max(1e-300));
    let unit = |uv: Vec2| Point2::new((uv.x - blo.x) / ext.x, (uv.y - blo.y) / ext.y);
    for tri in cdt.inner_faces() {
        let vs = tri.vertices().map(|h| *h.data());
        // Collinear boundary points can leave a zero-area sliver whose centroid sits on the boundary.
        let (p0, p1, p2) = (unit(vs[0].uv), unit(vs[1].uv), unit(vs[2].uv));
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

/// Grid steps in (u, v) on a spline surface: the parameter step over which the surface
/// turns by the angle a chord of the tolerance allows, at its most curved sample.
fn spline_steps(sp: &panda_geom::SplineSurface, params: &MeshParams) -> (f64, f64) {
    let (gu, gv) = sp.grid_dims();
    let (mut su, mut sv) = (f64::INFINITY, f64::INFINITY);
    let (mut lu, mut lv) = (0.0f64, 0.0f64);
    for i in 0..gu {
        for j in 0..gv {
            let (u, v, _) = sp.grid_point(i, j);
            let d = sp.derivs(u, v);
            lu = lu.max(d[1][0].length());
            lv = lv.max(d[0][1].length());
            for (t, tt, step) in [(d[1][0], d[2][0], &mut su), (d[0][1], d[0][2], &mut sv)] {
                let l = t.length();
                if l < 1e-12 {
                    continue;
                }
                let turn = t.cross(tt).length() / (l * l); // radians per unit parameter
                if turn < 1e-12 {
                    continue;
                }
                *step = step.min(grid_step(l / turn, params) / turn);
            }
        }
    }
    // Straight one way (a NURBS cylinder along its axis): rows there as far apart as the
    // columns are, so no triangle reaches across a wide turn of the curved direction.
    if su.is_finite() && !sv.is_finite() && lv > 0.0 {
        sv = su * lu / lv;
    } else if sv.is_finite() && !su.is_finite() && lu > 0.0 {
        su = sv * lv / lu;
    }
    let (a, b) = (sp.domain_u(), sp.domain_v());
    (su.min(a.1 - a.0), sv.min(b.1 - b.0))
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
