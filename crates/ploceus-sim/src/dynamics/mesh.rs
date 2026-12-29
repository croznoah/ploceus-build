//! Triangle meshes for rigid-body work: mass properties, a bounding-volume tree, and signed
//! distance from a point to a closed mesh (sign from angle-weighted pseudo-normals, so it is
//! right at faces, edges and corners alike). Units are millimetres.

use ploceus_geom::math::Math;
use super::math::Mat3;
use ploceus_geom::{Vec3, v3};
use std::collections::HashMap;

/// A closed, outward-oriented triangle mesh (mm).
#[derive(Clone, Debug, Default)]
pub struct TriMesh {
    pub positions: Vec<Vec3>,
    pub triangles: Vec<[u32; 3]>,
}

/// Volume (mm³), centroid (mm) and inertia tensor about the centroid for unit density (mm⁵).
#[derive(Clone, Copy, Debug)]
pub struct MeshMass {
    pub volume: f64,
    pub centroid: Vec3,
    pub inertia: Mat3,
}

impl TriMesh {
    /// Axis-aligned box of `size` centred on `center`.
    pub fn cuboid(size: Vec3, center: Vec3) -> TriMesh {
        let h = size * 0.5;
        let mut positions = Vec::new();
        for i in 0..8 {
            let s = v3(if i & 1 != 0 { 1.0 } else { -1.0 }, if i & 2 != 0 { 1.0 } else { -1.0 }, if i & 4 != 0 { 1.0 } else { -1.0 });
            positions.push(center + v3(s.x * h.x, s.y * h.y, s.z * h.z));
        }
        let quads = [[0, 2, 3, 1], [4, 5, 7, 6], [0, 1, 5, 4], [2, 6, 7, 3], [0, 4, 6, 2], [1, 3, 7, 5]];
        let mut triangles = Vec::new();
        for q in quads {
            triangles.push([q[0], q[1], q[2]]);
            triangles.push([q[0], q[2], q[3]]);
        }
        TriMesh { positions, triangles }
    }

    /// Sphere of radius `r` about `center`: a subdivided icosahedron (`levels` 0..=5) with its
    /// vertices pushed onto the sphere.
    pub fn icosphere(r: f64, center: Vec3, levels: u32) -> TriMesh {
        let t = (1.0 + 5f64.sqrt()) / 2.0;
        let mut p: Vec<Vec3> = [
            v3(-1.0, t, 0.0), v3(1.0, t, 0.0), v3(-1.0, -t, 0.0), v3(1.0, -t, 0.0),
            v3(0.0, -1.0, t), v3(0.0, 1.0, t), v3(0.0, -1.0, -t), v3(0.0, 1.0, -t),
            v3(t, 0.0, -1.0), v3(t, 0.0, 1.0), v3(-t, 0.0, -1.0), v3(-t, 0.0, 1.0),
        ]
        .iter()
        .map(|v| v.normalized())
        .collect();
        let mut tris: Vec<[u32; 3]> = vec![
            [0, 11, 5], [0, 5, 1], [0, 1, 7], [0, 7, 10], [0, 10, 11], [1, 5, 9], [5, 11, 4], [11, 10, 2], [10, 7, 6], [7, 1, 8],
            [3, 9, 4], [3, 4, 2], [3, 2, 6], [3, 6, 8], [3, 8, 9], [4, 9, 5], [2, 4, 11], [6, 2, 10], [8, 6, 7], [9, 8, 1],
        ];
        for _ in 0..levels.min(5) {
            let mut mid: HashMap<(u32, u32), u32> = HashMap::new();
            let mut next = Vec::with_capacity(tris.len() * 4);
            let mut m = |a: u32, b: u32, p: &mut Vec<Vec3>| -> u32 {
                let k = (a.min(b), a.max(b));
                *mid.entry(k).or_insert_with(|| {
                    p.push(((p[a as usize] + p[b as usize]) * 0.5).normalized());
                    (p.len() - 1) as u32
                })
            };
            for [a, b, c] in tris {
                let (ab, bc, ca) = (m(a, b, &mut p), m(b, c, &mut p), m(c, a, &mut p));
                next.extend([[a, ab, ca], [b, bc, ab], [c, ca, bc], [ab, bc, ca]]);
            }
            tris = next;
        }
        TriMesh { positions: p.into_iter().map(|v| center + v * r).collect(), triangles: tris }
    }

    /// Cylinder of radius `r` and height `h` along `+z` from `base`, with `n` sides.
    pub fn cylinder(r: f64, h: f64, base: Vec3, n: usize) -> TriMesh {
        let n = n.max(3);
        let mut positions = vec![base, base + v3(0.0, 0.0, h)];
        for i in 0..n {
            let a = std::f64::consts::TAU * i as f64 / n as f64;
            let (s, c) = a.dsin_cos();
            positions.push(base + v3(r * c, r * s, 0.0));
            positions.push(base + v3(r * c, r * s, h));
        }
        let mut triangles = Vec::new();
        for i in 0..n {
            let j = (i + 1) % n;
            let (b0, t0, b1, t1) = ((2 + 2 * i) as u32, (3 + 2 * i) as u32, (2 + 2 * j) as u32, (3 + 2 * j) as u32);
            triangles.push([0, b1, b0]);
            triangles.push([1, t0, t1]);
            triangles.push([b0, b1, t1]);
            triangles.push([b0, t1, t0]);
        }
        TriMesh { positions, triangles }
    }

    /// The same mesh with every point moved by `f`.
    pub fn map(&self, f: impl Fn(Vec3) -> Vec3) -> TriMesh {
        TriMesh { positions: self.positions.iter().map(|&p| f(p)).collect(), triangles: self.triangles.clone() }
    }

    pub fn bounds(&self) -> (Vec3, Vec3) {
        let mut lo = v3(f64::INFINITY, f64::INFINITY, f64::INFINITY);
        let mut hi = -lo;
        for &p in &self.positions {
            lo = lo.min(p);
            hi = hi.max(p);
        }
        (lo, hi)
    }

    fn tri(&self, i: usize) -> [Vec3; 3] {
        self.triangles[i].map(|k| self.positions[k as usize])
    }

    /// Mass properties for unit density (divergence theorem over the triangles).
    pub fn mass(&self) -> MeshMass {
        let (mut vol, mut first) = (0.0, Vec3::ZERO);
        let mut c = [[0.0; 3]; 3];
        for t in 0..self.triangles.len() {
            let [a, b, d] = self.tri(t);
            let det = a.dot(b.cross(d));
            vol += det / 6.0;
            first += (a + b + d) * (det / 24.0);
            let s = a + b + d;
            let (va, vb, vd, vs) = (a.to_array(), b.to_array(), d.to_array(), s.to_array());
            for i in 0..3 {
                for j in 0..3 {
                    c[i][j] += det / 120.0 * (va[i] * va[j] + vb[i] * vb[j] + vd[i] * vd[j] + vs[i] * vs[j]);
                }
            }
        }
        let centroid = if vol.abs() > 1e-300 { first / vol } else { Vec3::ZERO };
        // Covariance about the centroid, then inertia = tr(C)·I − C.
        let ca = centroid.to_array();
        for i in 0..3 {
            for j in 0..3 {
                c[i][j] -= vol * ca[i] * ca[j];
            }
        }
        let tr = c[0][0] + c[1][1] + c[2][2];
        let mut inertia = [[0.0; 3]; 3];
        for i in 0..3 {
            for j in 0..3 {
                inertia[i][j] = if i == j { tr } else { 0.0 } - c[i][j];
            }
        }
        MeshMass { volume: vol, centroid, inertia: Mat3(inertia) }
    }
}

/// Axis-aligned box.
#[derive(Clone, Copy, Debug)]
pub struct Aabb {
    pub lo: Vec3,
    pub hi: Vec3,
}

impl Aabb {
    pub const EMPTY: Aabb = Aabb { lo: v3(f64::INFINITY, f64::INFINITY, f64::INFINITY), hi: v3(f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY) };
    pub fn of(points: &[Vec3]) -> Aabb {
        let mut b = Aabb::EMPTY;
        for &p in points {
            b.add(p);
        }
        b
    }
    pub fn add(&mut self, p: Vec3) {
        self.lo = self.lo.min(p);
        self.hi = self.hi.max(p);
    }
    pub fn union(&self, o: &Aabb) -> Aabb {
        Aabb { lo: self.lo.min(o.lo), hi: self.hi.max(o.hi) }
    }
    pub fn grow(&self, r: f64) -> Aabb {
        Aabb { lo: self.lo - v3(r, r, r), hi: self.hi + v3(r, r, r) }
    }
    pub fn overlaps(&self, o: &Aabb) -> bool {
        self.lo.x <= o.hi.x && o.lo.x <= self.hi.x && self.lo.y <= o.hi.y && o.lo.y <= self.hi.y && self.lo.z <= o.hi.z && o.lo.z <= self.hi.z
    }
    pub fn contains(&self, p: Vec3) -> bool {
        p.x >= self.lo.x && p.x <= self.hi.x && p.y >= self.lo.y && p.y <= self.hi.y && p.z >= self.lo.z && p.z <= self.hi.z
    }
    /// Squared distance from `p` to the box (0 inside).
    pub fn dist_sq(&self, p: Vec3) -> f64 {
        let d = (self.lo - p).max(p - self.hi).max(Vec3::ZERO);
        d.length_sq()
    }
    pub fn center(&self) -> Vec3 {
        (self.lo + self.hi) * 0.5
    }
    pub fn diagonal(&self) -> f64 {
        (self.hi - self.lo).length()
    }
    /// Box around this box's corners after `f` (a rigid motion).
    pub fn transformed(&self, f: impl Fn(Vec3) -> Vec3) -> Aabb {
        let mut b = Aabb::EMPTY;
        for i in 0..8 {
            b.add(f(v3(
                if i & 1 != 0 { self.hi.x } else { self.lo.x },
                if i & 2 != 0 { self.hi.y } else { self.lo.y },
                if i & 4 != 0 { self.hi.z } else { self.lo.z },
            )));
        }
        b
    }
}

#[derive(Clone, Debug)]
struct Node {
    bb: Aabb,
    /// Leaf: items[start..start+count]; inner: children at `start` and `start + 1`... encoded
    /// as left = start, right = count (count == u32::MAX marks inner via `leaf == false`).
    leaf: bool,
    a: u32,
    b: u32,
}

/// Bounding-volume tree over items with boxes (triangles or points).
#[derive(Clone, Debug, Default)]
pub struct Bvh {
    nodes: Vec<Node>,
    items: Vec<u32>,
}

impl Bvh {
    pub fn build(boxes: &[Aabb]) -> Bvh {
        let mut items: Vec<u32> = (0..boxes.len() as u32).collect();
        let mut nodes = Vec::new();
        if !boxes.is_empty() {
            Self::split(boxes, &mut items, 0, boxes.len(), &mut nodes);
        }
        Bvh { nodes, items }
    }

    fn split(boxes: &[Aabb], items: &mut [u32], start: usize, end: usize, nodes: &mut Vec<Node>) -> u32 {
        let mut bb = Aabb::EMPTY;
        for &i in &items[start..end] {
            bb = bb.union(&boxes[i as usize]);
        }
        let me = nodes.len();
        nodes.push(Node { bb, leaf: true, a: start as u32, b: (end - start) as u32 });
        if end - start <= 4 {
            return me as u32;
        }
        let ext = bb.hi - bb.lo;
        let axis = if ext.x >= ext.y && ext.x >= ext.z { 0 } else if ext.y >= ext.z { 1 } else { 2 };
        let mid = (start + end) / 2;
        items[start..end].select_nth_unstable_by(mid - start, |&p, &q| {
            let (cp, cq) = (boxes[p as usize].center()[axis], boxes[q as usize].center()[axis]);
            cp.total_cmp(&cq)
        });
        let l = Self::split(boxes, items, start, mid, nodes);
        let r = Self::split(boxes, items, mid, end, nodes);
        nodes[me].leaf = false;
        nodes[me].a = l;
        nodes[me].b = r;
        me as u32
    }

    pub fn bounds(&self) -> Aabb {
        self.nodes.first().map(|n| n.bb).unwrap_or(Aabb::EMPTY)
    }

    /// Every item whose box overlaps `q`.
    pub fn query_box(&self, q: &Aabb, out: &mut Vec<u32>) {
        if self.nodes.is_empty() {
            return;
        }
        let mut stack = vec![0u32];
        while let Some(n) = stack.pop() {
            let nd = &self.nodes[n as usize];
            if !nd.bb.overlaps(q) {
                continue;
            }
            if nd.leaf {
                out.extend_from_slice(&self.items[nd.a as usize..(nd.a + nd.b) as usize]);
            } else {
                stack.push(nd.a);
                stack.push(nd.b);
            }
        }
    }

    /// Nearest item to `p` under `dist_sq(item)`, searching only within `max_sq`.
    pub fn nearest(&self, p: Vec3, max_sq: f64, mut dist_sq: impl FnMut(u32) -> f64) -> Option<(u32, f64)> {
        if self.nodes.is_empty() {
            return None;
        }
        let mut best: Option<(u32, f64)> = None;
        let mut bound = max_sq;
        // Nodes to look in, with how far each is. (Halved each time, so never many at once.)
        let mut stack = [(0u32, 0.0f64); 72];
        stack[0].1 = self.nodes[0].bb.dist_sq(p);
        let mut top = 1;
        while top > 0 {
            top -= 1;
            let (n, far) = stack[top];
            if far > bound {
                continue;
            }
            let nd = &self.nodes[n as usize];
            if nd.leaf {
                for &i in &self.items[nd.a as usize..(nd.a + nd.b) as usize] {
                    let d = dist_sq(i);
                    if d <= bound {
                        bound = d;
                        best = Some((i, d));
                    }
                }
            } else {
                let (l, r) = ((nd.a, self.nodes[nd.a as usize].bb.dist_sq(p)), (nd.b, self.nodes[nd.b as usize].bb.dist_sq(p)));
                // Visit the nearer child first (pushed last).
                let (near, away) = if l.1 < r.1 { (l, r) } else { (r, l) };
                for c in [away, near] {
                    if c.1 <= bound {
                        stack[top] = c;
                        top += 1;
                    }
                }
            }
        }
        best
    }
}

/// A node of [`Collider::sample_balls`].
pub(crate) struct Ball {
    pub center: Vec3,
    pub radius: f64,
    /// Whether it holds points (`b` of them from the `a`th) or two more (`a` and `b`).
    pub leaf: bool,
    pub a: u32,
    pub b: u32,
}

/// Which part of a triangle a closest point lies on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Feature {
    Face,
    /// Edge from corner i to corner (i+1)%3.
    Edge(u8),
    Vertex(u8),
}

/// Closest point on triangle `abc` to `p` (Ericson, Real-Time Collision Detection 5.1.5).
pub fn closest_on_triangle(p: Vec3, a: Vec3, b: Vec3, c: Vec3) -> (Vec3, Feature) {
    let (ab, ac, ap) = (b - a, c - a, p - a);
    let (d1, d2) = (ab.dot(ap), ac.dot(ap));
    if d1 <= 0.0 && d2 <= 0.0 {
        return (a, Feature::Vertex(0));
    }
    let bp = p - b;
    let (d3, d4) = (ab.dot(bp), ac.dot(bp));
    if d3 >= 0.0 && d4 <= d3 {
        return (b, Feature::Vertex(1));
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        let v = d1 / (d1 - d3);
        return (a + ab * v, Feature::Edge(0));
    }
    let cp = p - c;
    let (d5, d6) = (ab.dot(cp), ac.dot(cp));
    if d6 >= 0.0 && d5 <= d6 {
        return (c, Feature::Vertex(2));
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        let w = d2 / (d2 - d6);
        return (a + ac * w, Feature::Edge(2));
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        let w = (d4 - d3) / ((d4 - d3) + (d5 - d6));
        return (b + (c - b) * w, Feature::Edge(1));
    }
    let denom = 1.0 / (va + vb + vc);
    let (v, w) = (vb * denom, vc * denom);
    (a + ab * v + ac * w, Feature::Face)
}

/// How near the line from `a` to `b` comes to the one from `c` to `d`, and how far along the first.
fn between_lines(a: Vec3, b: Vec3, c: Vec3, d: Vec3) -> (f64, f64) {
    let (u, v, w) = (b - a, d - c, a - c);
    let (uu, vv, uv, uw, vw) = (u.length_sq(), v.length_sq(), u.dot(v), u.dot(w), v.dot(w));
    let part = |x: f64, y: f64| if y > 0.0 { (x / y).clamp(0.0, 1.0) } else { 0.0 };
    let den = uu * vv - uv * uv;
    let s = if den > 1e-12 * uu * vv { ((uv * vw - vv * uw) / den).clamp(0.0, 1.0) } else { 0.0 };
    // (Nearest on the second to that, then on the first to what that gives.)
    let t = part(uv * s + vw, vv);
    let s = part(uv * t - uw, uu);
    ((a.lerp(b, s) - c.lerp(d, t)).length(), s)
}

/// The nearest surface point to a query point.
#[derive(Clone, Copy, Debug)]
pub struct SurfacePoint {
    /// Signed distance: negative inside the mesh (mm).
    pub dist: f64,
    pub point: Vec3,
    /// Outward unit normal there (the direction to push a point out).
    pub normal: Vec3,
    pub triangle: u32,
}

/// A mesh ready for distance queries, with points spread over its surface to test against
/// other meshes (corners, plus points along long edges).
#[derive(Clone, Debug)]
pub struct Collider {
    pub mesh: TriMesh,
    tris: Bvh,
    face_n: Vec<Vec3>,
    vert_n: Vec<Vec3>,
    edge_n: HashMap<(u32, u32), Vec3>,
    /// Corners and edges where the surface nearly doubles back on itself.
    vert_fold: Vec<bool>,
    edge_fold: std::collections::HashSet<(u32, u32)>,
    /// Sample points on the surface (local coordinates).
    pub samples: Vec<Vec3>,
    /// Each sample's outward pseudo-normal and the cosine of the widest angle a touching
    /// surface's normal may make with it (the feature's normal cone, plus some slack). A sample
    /// on a flat face only touches things it faces; a corner touches more.
    pub sample_normals: Vec<(Vec3, f64)>,
    sample_bvh: Bvh,
    /// The edges the surface bends at (not those across a flat face), in pieces no longer than the points are apart.
    pub(crate) edges: Vec<(Vec3, Vec3)>,
    edge_bvh: Bvh,
    pub bounds: Aabb,
}

impl Collider {
    /// `spacing`: the longest gap between sample points along an edge (mm); 0 for a default
    /// of a twelfth of the mesh's size.
    pub fn new(mesh: TriMesh, spacing: f64) -> Collider {
        let n = mesh.triangles.len();
        let mut boxes = Vec::with_capacity(n);
        let mut face_n = Vec::with_capacity(n);
        let mut vert_n = vec![Vec3::ZERO; mesh.positions.len()];
        let mut edge_n: HashMap<(u32, u32), Vec3> = HashMap::new();
        for t in 0..n {
            let [a, b, c] = mesh.tri(t);
            boxes.push(Aabb::of(&[a, b, c]));
            let fnrm = (b - a).cross(c - a).try_normalized().unwrap_or(Vec3::Z);
            face_n.push(fnrm);
            let idx = mesh.triangles[t];
            let pts = [a, b, c];
            for k in 0..3 {
                let (p0, p1, p2) = (pts[k], pts[(k + 1) % 3], pts[(k + 2) % 3]);
                let (e1, e2) = ((p1 - p0).try_normalized(), (p2 - p0).try_normalized());
                if let (Some(e1), Some(e2)) = (e1, e2) {
                    let ang = e1.dot(e2).clamp(-1.0, 1.0).dacos();
                    vert_n[idx[k] as usize] += fnrm * ang;
                }
                let (i, j) = (idx[k], idx[(k + 1) % 3]);
                *edge_n.entry((i.min(j), i.max(j))).or_insert(Vec3::ZERO) += fnrm;
            }
        }
        for v in vert_n.iter_mut() {
            *v = v.try_normalized().unwrap_or(Vec3::Z);
        }
        for v in edge_n.values_mut() {
            *v = v.try_normalized().unwrap_or(Vec3::Z);
        }
        let bounds = Aabb::of(&mesh.positions);
        let spacing = if spacing > 0.0 { spacing } else { (bounds.diagonal() / 12.0).max(1e-6) };
        // Normal cones: the widest angle from a feature's pseudo-normal to its faces' normals.
        let mut vert_cone = vec![0.0f64; mesh.positions.len()];
        let mut edge_cone: HashMap<(u32, u32), f64> = HashMap::new();
        for t in 0..n {
            let idx = mesh.triangles[t];
            for k in 0..3 {
                let vi = idx[k] as usize;
                vert_cone[vi] = vert_cone[vi].max(vert_n[vi].dot(face_n[t]).clamp(-1.0, 1.0).dacos());
                let (i, j) = (idx[k], idx[(k + 1) % 3]);
                let key = (i.min(j), i.max(j));
                let a = edge_n[&key].dot(face_n[t]).clamp(-1.0, 1.0).dacos();
                let e = edge_cone.entry(key).or_insert(0.0);
                *e = e.max(a);
            }
        }
        const FOLD: f64 = 1.3; // rad: faces over 150° apart
        let vert_fold: Vec<bool> = vert_cone.iter().map(|&a| a > FOLD).collect();
        let edge_fold = edge_cone.iter().filter(|e| *e.1 > FOLD).map(|e| *e.0).collect();
        const SLACK: f64 = 0.35; // rad, about 20°
        let cone = |a: f64| (a + SLACK).min(1.55).dcos();
        let mut samples = mesh.positions.clone();
        let mut sample_normals: Vec<(Vec3, f64)> = (0..samples.len()).map(|i| (vert_n[i], cone(vert_cone[i]))).collect();
        let mut keys: Vec<(u32, u32)> = edge_n.keys().copied().collect();
        keys.sort_unstable();
        for (i, j) in keys {
            let (p, q) = (mesh.positions[i as usize], mesh.positions[j as usize]);
            let k = ((p - q).length() / spacing).ceil() as usize;
            for s in 1..k {
                samples.push(p.lerp(q, s as f64 / k as f64));
                sample_normals.push((edge_n[&(i, j)], cone(edge_cone[&(i, j)])));
            }
        }
        let mut bends: Vec<(u32, u32)> = edge_cone.iter().filter(|e| *e.1 > 1e-3).map(|e| *e.0).collect();
        bends.sort_unstable();
        let mut edges = Vec::with_capacity(bends.len());
        for (i, j) in bends {
            let (p, q) = (mesh.positions[i as usize], mesh.positions[j as usize]);
            let k = ((p - q).length() / spacing).ceil().max(1.0) as usize;
            edges.extend((0..k).map(|s| (p.lerp(q, s as f64 / k as f64), p.lerp(q, (s + 1) as f64 / k as f64))));
        }
        let eboxes: Vec<Aabb> = edges.iter().map(|e| Aabb::of(&[e.0, e.1])).collect();
        let sboxes: Vec<Aabb> = samples.iter().map(|&p| Aabb { lo: p, hi: p }).collect();
        Collider { tris: Bvh::build(&boxes), face_n, vert_n, edge_n, vert_fold, edge_fold, sample_bvh: Bvh::build(&sboxes), edges, edge_bvh: Bvh::build(&eboxes), samples, sample_normals, bounds, mesh }
    }

    /// The tree over the sample points, each node as a ball that holds its points, and the
    /// points in the order of its leaves.
    pub(crate) fn sample_balls(&self) -> (Vec<Ball>, &[u32]) {
        let t = &self.sample_bvh;
        let mut balls: Vec<Ball> = t.nodes.iter().map(|n| Ball { center: n.bb.center(), radius: 0.0, leaf: n.leaf, a: n.a, b: n.b }).collect();
        // Children come after their parent, so the points under each node are known by then.
        let mut span = vec![(0u32, 0u32); balls.len()];
        for k in (0..balls.len()).rev() {
            let n = &balls[k];
            span[k] = if n.leaf { (n.a, n.a + n.b) } else { (span[n.a as usize].0, span[n.b as usize].1) };
            let c = n.center;
            let far = t.items[span[k].0 as usize..span[k].1 as usize].iter().map(|&i| (self.samples[i as usize] - c).length_sq()).fold(0.0, f64::max);
            balls[k].radius = far.sqrt();
        }
        (balls, &t.items)
    }

    /// How far local point `p` is from one triangle.
    pub(crate) fn distance_to(&self, p: Vec3, triangle: u32) -> f64 {
        let [a, b, c] = self.mesh.tri(triangle as usize);
        let d = (closest_on_triangle(p, a, b, c).0 - p).length();
        if d.is_finite() { d } else { f64::INFINITY }
    }

    /// Nearest surface point to local point `p`, if within `max` (mm) of the surface.
    pub fn nearest(&self, p: Vec3, max: f64) -> Option<SurfacePoint> {
        let (t, d2) = self.tris.nearest(p, max * max, |i| {
            let [a, b, c] = self.mesh.tri(i as usize);
            (closest_on_triangle(p, a, b, c).0 - p).length_sq()
        })?;
        let [a, b, c] = self.mesh.tri(t as usize);
        let (q, f) = closest_on_triangle(p, a, b, c);
        let idx = self.mesh.triangles[t as usize];
        let pn = match f {
            Feature::Face => self.face_n[t as usize],
            Feature::Vertex(k) => self.vert_n[idx[k as usize] as usize],
            Feature::Edge(k) => {
                let (i, j) = (idx[k as usize], idx[(k as usize + 1) % 3]);
                self.edge_n.get(&(i.min(j), i.max(j))).copied().unwrap_or(self.face_n[t as usize])
            }
        };
        let d = d2.sqrt();
        let off = p - q;
        let inside = off.dot(pn) < 0.0;
        // Where the surface doubles back on itself (a knife edge, a sliver folded over in the
        // mesh) the sum of the normals says nothing: count the surface crossed on the way out.
        let folded = match f {
            Feature::Face => false,
            Feature::Vertex(k) => self.vert_fold[idx[k as usize] as usize],
            Feature::Edge(k) => {
                let (i, j) = (idx[k as usize], idx[(k as usize + 1) % 3]);
                self.edge_fold.contains(&(i.min(j), i.max(j)))
            }
        };
        let inside = if folded && d > 1e-9 { self.crossed_odd(p) } else { inside };
        let normal = if d > 1e-9 { if inside { -off / d } else { off / d } } else { pn };
        Some(SurfacePoint { dist: if inside { -d } else { d }, point: q, normal, triangle: t })
    }

    /// Whether the way from `p` along +x crosses the surface an odd number of times. (An edge
    /// two triangles share is worked out from the same two corners in both, so it counts once.)
    fn crossed_odd(&self, p: Vec3) -> bool {
        if !self.bounds.contains(p) {
            return false;
        }
        let mut near = Vec::new();
        self.tris.query_box(&Aabb { lo: p, hi: Vec3 { x: self.bounds.hi.x, ..p } }, &mut near);
        let mut odd = false;
        for t in near {
            let c = self.mesh.tri(t as usize);
            let mut hit = false;
            for k in 0..3 {
                let (a, b) = (c[k], c[(k + 1) % 3]);
                let (a, b) = if (a.y, a.z, a.x) <= (b.y, b.z, b.x) { (a, b) } else { (b, a) };
                if (a.y > p.y) != (b.y > p.y) && p.z < a.z + (b.z - a.z) * (p.y - a.y) / (b.y - a.y) {
                    hit = !hit;
                }
            }
            let n = (c[1] - c[0]).cross(c[2] - c[0]);
            if hit && n.x != 0.0 && (c[0] - p).dot(n) / n.x > 0.0 {
                odd = !odd;
            }
        }
        odd
    }

    /// Is local point `p` inside the closed mesh?
    pub fn contains(&self, p: Vec3) -> bool {
        if !self.bounds.contains(p) {
            return false;
        }
        self.nearest(p, f64::INFINITY).is_some_and(|s| s.dist < 0.0)
    }

    /// The pieces of `edges` that come within the box `q` (local coordinates).
    pub(crate) fn edges_in(&self, q: &Aabb, out: &mut Vec<u32>) {
        out.clear();
        self.edge_bvh.query_box(q, out);
        out.sort_unstable();
    }

    /// Tells how far triangle `t` is from the line from `a` to `b` in each way it may be nearest, and how far along that is.
    fn to_line(&self, t: u32, a: Vec3, b: Vec3, told: &mut impl FnMut(f64, f64)) {
        let c = self.mesh.tri(t as usize);
        // Through it, ...
        let n = self.face_n[t as usize];
        let (da, db) = ((a - c[0]).dot(n), (b - c[0]).dot(n));
        if (da > 0.0) != (db > 0.0) {
            let t = da / (da - db);
            let p = a.lerp(b, t);
            told((closest_on_triangle(p, c[0], c[1], c[2]).0 - p).length(), t);
        }
        // ... or nearest at an end, or at one of its sides.
        for (p, t) in [(a, 0.0), (b, 1.0)] {
            told((closest_on_triangle(p, c[0], c[1], c[2]).0 - p).length(), t);
        }
        for k in 0..3 {
            let (d, t) = between_lines(a, b, c[k], c[(k + 1) % 3]);
            told(d, t);
        }
    }

    /// The triangles within `reach` of the line from `a` to `b` (local coordinates).
    pub(crate) fn beside(&self, a: Vec3, b: Vec3, reach: f64, out: &mut Vec<u32>) {
        out.clear();
        self.tris.query_box(&Aabb::of(&[a, b]).grow(reach), out);
        out.retain(|&t| {
            let mut near = false;
            self.to_line(t, a, b, &mut |d, _| near |= d <= reach);
            near
        });
    }

    /// How near the straight line from `a` to `b` (local coordinates) comes to the surface, or how deep it goes under it
    /// (below zero), and where on the line: `None` where that is more than `reach` away. (Exact for the nearest; the
    /// deepest is closed in on.) `but`: triangles that do not count.
    pub(crate) fn along(&self, a: Vec3, b: Vec3, reach: f64, but: &dyn Fn(u32) -> bool, tris: &mut Vec<u32>) -> Option<(f64, Vec3)> {
        const ON: f64 = 1e-6;
        tris.clear();
        let by = Aabb::of(&[a, b]).grow(reach.max(0.0) + ON);
        self.tris.query_box(&by, tris);
        let at = |t: f64| a.lerp(b, t);
        let (mut near, mut ways) = (None::<(f64, f64)>, Vec::new());
        for &t in tris.iter() {
            let c = self.mesh.tri(t as usize);
            // (A leaf holds four.)
            if but(t) || !Aabb::of(&c).overlaps(&by) {
                continue;
            }
            let mut told = |d: f64, t: f64| {
                if d < ON {
                    ways.push(t);
                }
                if near.is_none_or(|n| d < n.0) {
                    near = Some((d, t));
                }
            };
            self.to_line(t, a, b, &mut told);
        }
        let signed = |t: f64| self.nearest(at(t), f64::INFINITY).map_or(f64::INFINITY, |s| s.dist);
        if near.is_none() && reach >= 0.0 {
            return None;
        }
        let (d, t) = near.unwrap_or((f64::INFINITY, 0.5));
        let out = |t: f64| !self.bounds.contains(at(t)) || signed(t) > 0.0;
        if ways.is_empty() && out(t) {
            return (d <= reach).then(|| (d, at(t)));
        }
        // Under it from one place it goes through to the next.
        ways.extend([0.0, 1.0]);
        ways.sort_unstable_by(f64::total_cmp);
        let mut deep = (0.0, t);
        for w in ways.windows(2).filter(|w| (w[1] - w[0]) * (b - a).length() > 1e-3) {
            const PARTS: usize = 8;
            let (mut lo, mut hi) = (w[0], w[1]);
            for _ in 0..4 {
                let to = |k: usize| lo + (hi - lo) * k as f64 / PARTS as f64;
                let (mut best, mut k) = (f64::INFINITY, 0);
                for i in 0..=PARTS {
                    let d = signed(to(i));
                    if d < best {
                        (best, k) = (d, i);
                    }
                }
                if best < deep.0 {
                    deep = (best, to(k));
                }
                if best >= 0.0 {
                    break;
                }
                (lo, hi) = (to(k.saturating_sub(1)), to((k + 1).min(PARTS)));
            }
        }
        Some((deep.0, at(deep.1)))
    }

    /// Sample points (indices into `samples`) inside the box `q` (local coordinates).
    pub fn samples_in(&self, q: &Aabb, out: &mut Vec<u32>) {
        self.sample_bvh.query_box(q, out);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_knife_edge_tells_inside_from_outside() {
        // A wedge 100 long and 1 thick, and points round its edge on both sides.
        let p = [v3(0.0, 0.0, 0.0), v3(100.0, 0.5, 0.0), v3(100.0, -0.5, 0.0), v3(0.0, 0.0, 10.0), v3(100.0, 0.5, 10.0), v3(100.0, -0.5, 10.0)];
        let t = vec![[0, 1, 2], [3, 5, 4], [0, 3, 4], [0, 4, 1], [0, 2, 5], [0, 5, 3], [1, 4, 5], [1, 5, 2]];
        let m = TriMesh { positions: p.to_vec(), triangles: t, ..Default::default() };
        let m = if m.mass().volume < 0.0 { TriMesh { triangles: m.triangles.iter().map(|t| [t[0], t[2], t[1]]).collect(), ..m } } else { m };
        let c = Collider::new(m, 0.0);
        for (q, inside) in [(v3(-1.0, 0.3, 5.0), false), (v3(-1.0, -0.3, 5.0), false), (v3(-0.01, 0.2, 5.0), false), (v3(50.0, 0.0, 5.0), true), (v3(1.0, 0.0, 5.0), true), (v3(1.0, 0.4, 5.0), false)] {
            assert_eq!(c.contains(q), inside, "{q:?}");
            assert_eq!(c.nearest(q, 1e9).unwrap().dist < 0.0, inside, "{q:?}");
        }
    }

    #[test]
    fn mass_of_box_and_sphere() {
        let m = TriMesh::cuboid(v3(2.0, 4.0, 6.0), v3(1.0, 2.0, 3.0)).mass();
        assert!((m.volume - 48.0).abs() < 1e-9);
        assert!((m.centroid - v3(1.0, 2.0, 3.0)).length() < 1e-9);
        // Ixx = V (b² + c²) / 12
        assert!((m.inertia.0[0][0] - 48.0 * (16.0 + 36.0) / 12.0).abs() < 1e-6);
        assert!(m.inertia.0[0][1].abs() < 1e-9);
        let s = TriMesh::icosphere(10.0, Vec3::ZERO, 4).mass();
        let v = 4.0 / 3.0 * std::f64::consts::PI * 1000.0;
        assert!((s.volume - v).abs() / v < 0.01);
        let i = 0.4 * s.volume * 100.0;
        assert!((s.inertia.0[2][2] - i).abs() / i < 0.02);
    }

    #[test]
    fn signed_distance_box() {
        let c = Collider::new(TriMesh::cuboid(v3(10.0, 10.0, 10.0), Vec3::ZERO), 0.0);
        let s = c.nearest(v3(0.0, 0.0, 7.0), 10.0).unwrap();
        assert!((s.dist - 2.0).abs() < 1e-9 && (s.normal - Vec3::Z).length() < 1e-9);
        let s = c.nearest(v3(1.0, 0.5, 4.0), 10.0).unwrap();
        assert!((s.dist + 1.0).abs() < 1e-9 && (s.normal - Vec3::Z).length() < 1e-9);
        // Near a corner outside: distance to the corner.
        let s = c.nearest(v3(6.0, 6.0, 6.0), 10.0).unwrap();
        assert!((s.dist - 3f64.sqrt()).abs() < 1e-9);
        assert!(c.contains(v3(4.9, -4.9, 4.9)));
        assert!(!c.contains(v3(5.1, 0.0, 0.0)));
        assert!(c.nearest(v3(0.0, 0.0, 30.0), 10.0).is_none());
    }
}
