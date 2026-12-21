//! Quasi-static rigid motion: one part moves, the others stay where they are modelled.
//!
//! The moving part is pushed by gravity (at its centre of mass) and optional loads (forces
//! at points of it). It is slow: no speed, no bounce, no tumbling from momentum. Each step:
//!
//! 1. Contacts: points of the moving part near a fixed surface, and points of the fixed parts
//!    near the moving surface (so an edge on a face counts both ways), each with the way the
//!    moving part may go there (one-sided, the surface's normal).
//! 2. Held? With friction, the load must be balanced by contact forces inside their friction
//!    cones (an 8-sided pyramid each); without, by normal forces alone. Both are a small
//!    non-negative least-squares problem in the 6 numbers of a wrench.
//! 3. If not held, it moves the way the load drives it as far as the contacts allow: the load
//!    wrench projected onto the cone of allowed motions, measured by kinetic energy (the
//!    motion a heavily damped body would take). A short step that way, stopped short of the
//!    contacts ahead and pushing out of any penetration, then repeat.
//!
//! Friction only decides whether it is held: once it moves, it slides as if frictionless (a
//! ball slides down a slope instead of rolling, and ends up in the same place).

use crate::TriTree;
use ploceus_geom::{Vec3, v3};
use ploceus_kernel::{Body, Mesh, MeshParams};
use std::collections::HashMap;

/// Within this of a surface (mm) a point touches it.
const TOUCH: f64 = 0.08;
/// Steps stop this far short of a surface ahead (mm).
const SLOP: f64 = 0.02;
const MAX_STEPS: usize = 4000;

type M3 = [[f64; 3]; 3];
type W6 = [f64; 6];

fn mv(m: &M3, v: Vec3) -> Vec3 {
    v3(m[0][0] * v.x + m[0][1] * v.y + m[0][2] * v.z, m[1][0] * v.x + m[1][1] * v.y + m[1][2] * v.z, m[2][0] * v.x + m[2][1] * v.y + m[2][2] * v.z)
}
fn mtv(m: &M3, v: Vec3) -> Vec3 {
    v3(m[0][0] * v.x + m[1][0] * v.y + m[2][0] * v.z, m[0][1] * v.x + m[1][1] * v.y + m[2][1] * v.z, m[0][2] * v.x + m[1][2] * v.y + m[2][2] * v.z)
}
fn mm(a: &M3, b: &M3) -> M3 {
    let mut o = [[0.0; 3]; 3];
    for i in 0..3 {
        for j in 0..3 {
            o[i][j] = (0..3).map(|k| a[i][k] * b[k][j]).sum();
        }
    }
    o
}
const IDENT: M3 = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

/// Rotation by the vector `w` (axis times angle).
fn rot(w: Vec3) -> M3 {
    let t = w.length();
    if t < 1e-15 {
        return IDENT;
    }
    let k = w / t;
    let (s, c) = t.sin_cos();
    let v = 1.0 - c;
    [
        [c + k.x * k.x * v, k.x * k.y * v - k.z * s, k.x * k.z * v + k.y * s],
        [k.y * k.x * v + k.z * s, c + k.y * k.y * v, k.y * k.z * v - k.x * s],
        [k.z * k.x * v - k.y * s, k.z * k.y * v + k.x * s, c + k.z * k.z * v],
    ]
}

/// Back to a rotation after many small products (Gram–Schmidt on the columns).
fn orthonormalize(m: &mut M3) {
    let col = |m: &M3, j: usize| v3(m[0][j], m[1][j], m[2][j]);
    let a = col(m, 0).normalized();
    let b = (col(m, 1) - a * a.dot(col(m, 1))).normalized();
    let c = a.cross(b);
    for (j, v) in [a, b, c].iter().enumerate() {
        m[0][j] = v.x;
        m[1][j] = v.y;
        m[2][j] = v.z;
    }
}

fn angle_of(m: &M3) -> f64 {
    ((m[0][0] + m[1][1] + m[2][2] - 1.0) / 2.0).clamp(-1.0, 1.0).acos()
}

/// Volume and inertia tensor about the origin of a closed mesh (unit density).
fn mesh_inertia(m: &Mesh) -> (f64, M3) {
    let (mut vol, mut c) = (0.0, [[0.0; 3]; 3]);
    for t in &m.triangles {
        let [a, b, d] = t.map(|i| m.positions[i as usize]);
        let det = a.dot(b.cross(d));
        vol += det / 6.0;
        let s = a + b + d;
        let (va, vb, vd, vs) = (a.to_array(), b.to_array(), d.to_array(), s.to_array());
        for i in 0..3 {
            for j in 0..3 {
                c[i][j] += det / 120.0 * (va[i] * va[j] + vb[i] * vb[j] + vd[i] * vd[j] + vs[i] * vs[j]);
            }
        }
    }
    let tr = c[0][0] + c[1][1] + c[2][2];
    let mut inertia = [[0.0; 3]; 3];
    for i in 0..3 {
        for j in 0..3 {
            inertia[i][j] = if i == j { tr } else { 0.0 } - c[i][j];
        }
    }
    (vol, inertia)
}

/// Lower Cholesky factor of a symmetric positive 3x3 matrix.
fn chol3(a: &M3) -> M3 {
    let l00 = a[0][0].max(1e-30).sqrt();
    let l10 = a[1][0] / l00;
    let l20 = a[2][0] / l00;
    let l11 = (a[1][1] - l10 * l10).max(1e-30).sqrt();
    let l21 = (a[2][1] - l20 * l10) / l11;
    let l22 = (a[2][2] - l20 * l20 - l21 * l21).max(1e-30).sqrt();
    [[l00, 0.0, 0.0], [l10, l11, 0.0], [l20, l21, l22]]
}
fn lower_solve(l: &M3, b: Vec3) -> Vec3 {
    let x = b.x / l[0][0];
    let y = (b.y - l[1][0] * x) / l[1][1];
    let z = (b.z - l[2][0] * x - l[2][1] * y) / l[2][2];
    v3(x, y, z)
}
fn upper_solve(l: &M3, b: Vec3) -> Vec3 {
    // Lᵀ x = b
    let z = b.z / l[2][2];
    let y = (b.y - l[2][1] * z) / l[1][1];
    let x = (b.x - l[1][0] * y - l[2][0] * z) / l[0][0];
    v3(x, y, z)
}

/// The mass metric M = L Lᵀ (translation, rotation about the centre of mass), to map wrenches
/// and motions to coordinates where kinetic energy is the plain length.
struct Metric {
    sm: f64,
    l: M3,
}
impl Metric {
    /// L⁻¹ (force, torque).
    fn wrench(&self, f: Vec3, t: Vec3) -> W6 {
        let (a, b) = (f / self.sm, lower_solve(&self.l, t));
        [a.x, a.y, a.z, b.x, b.y, b.z]
    }
    /// L⁻ᵀ y: the motion (translation, rotation).
    fn motion(&self, y: &W6) -> (Vec3, Vec3) {
        (v3(y[0], y[1], y[2]) / self.sm, upper_solve(&self.l, v3(y[3], y[4], y[5])))
    }
    /// L y: the wrench (force, torque) that metric coordinates stand for.
    fn force(&self, y: &W6) -> (Vec3, Vec3) {
        let l = &self.l;
        let t = v3(l[0][0] * y[3], l[1][0] * y[3] + l[1][1] * y[4], l[2][0] * y[3] + l[2][1] * y[4] + l[2][2] * y[5]);
        (v3(y[0], y[1], y[2]) * self.sm, t)
    }
    /// Lᵀ (translation, rotation).
    fn coords(&self, v: Vec3, w: Vec3) -> W6 {
        let l = &self.l;
        let r = v3(l[0][0] * w.x + l[1][0] * w.y + l[2][0] * w.z, l[1][1] * w.y + l[2][1] * w.z, l[2][2] * w.z);
        let a = v * self.sm;
        [a.x, a.y, a.z, r.x, r.y, r.z]
    }
}

fn dot6(a: &W6, b: &W6) -> f64 {
    (0..6).map(|i| a[i] * b[i]).sum()
}
fn norm6(a: &W6) -> f64 {
    dot6(a, a).sqrt()
}

/// min |A x - t| over x >= 0 (Lawson and Hanson), A's columns 6-vectors: returns A x - t.
fn nnls(cols: &[W6], t: &W6) -> W6 {
    let k = cols.len();
    let mut x = vec![0.0; k];
    let mut passive: Vec<usize> = Vec::new();
    let mut in_p = vec![false; k];
    let resid = |x: &[f64]| {
        let mut r = *t;
        for (j, c) in cols.iter().enumerate() {
            if x[j] != 0.0 {
                for i in 0..6 {
                    r[i] -= x[j] * c[i];
                }
            }
        }
        r
    };
    let tol = 1e-11 * norm6(t).max(1e-300);
    let mut r = *t;
    for _ in 0..(3 * k + 30) {
        let mut best = (tol, usize::MAX);
        for (j, c) in cols.iter().enumerate() {
            if !in_p[j] {
                let w = dot6(c, &r);
                if w > best.0 {
                    best = (w, j);
                }
            }
        }
        if best.1 == usize::MAX {
            break;
        }
        passive.push(best.1);
        in_p[best.1] = true;
        for _ in 0..40 {
            let z = least_squares(cols, &passive, t);
            if z.iter().all(|&v| v > 1e-14) {
                for (n, &j) in passive.iter().enumerate() {
                    x[j] = z[n];
                }
                break;
            }
            let mut alpha = 1.0f64;
            for (n, &j) in passive.iter().enumerate() {
                if z[n] <= 1e-14 {
                    let d = x[j] - z[n];
                    if d > 0.0 {
                        alpha = alpha.min(x[j] / d);
                    }
                }
            }
            for (n, &j) in passive.iter().enumerate() {
                x[j] += alpha * (z[n] - x[j]);
            }
            let keep: Vec<usize> = passive.iter().copied().filter(|&j| x[j] > 1e-14).collect();
            for &j in &passive {
                if x[j] <= 1e-14 {
                    x[j] = 0.0;
                    in_p[j] = false;
                }
            }
            passive = keep;
            if passive.is_empty() {
                break;
            }
        }
        r = resid(&x);
    }
    let r = resid(&x);
    [-r[0], -r[1], -r[2], -r[3], -r[4], -r[5]]
}

/// Least squares on the chosen columns (normal equations, a touch of damping).
fn least_squares(cols: &[W6], idx: &[usize], t: &W6) -> Vec<f64> {
    let n = idx.len();
    let mut a = vec![vec![0.0; n + 1]; n];
    for i in 0..n {
        for j in 0..n {
            a[i][j] = dot6(&cols[idx[i]], &cols[idx[j]]);
        }
        a[i][i] += 1e-12;
        a[i][n] = dot6(&cols[idx[i]], t);
    }
    for c in 0..n {
        let p = (c..n).max_by(|&i, &j| a[i][c].abs().total_cmp(&a[j][c].abs())).unwrap();
        a.swap(c, p);
        let d = a[c][c];
        if d.abs() < 1e-300 {
            continue;
        }
        for r in 0..n {
            if r != c {
                let f = a[r][c] / d;
                if f != 0.0 {
                    for k in c..=n {
                        a[r][k] -= f * a[c][k];
                    }
                }
            }
        }
    }
    (0..n).map(|i| if a[i][i].abs() > 1e-300 { a[i][n] / a[i][i] } else { 0.0 }).collect()
}

/// The nearest point to `y0` with b·y >= s for every (b, s) (Hildreth's method).
fn project(y0: W6, rows: &[(W6, f64)]) -> W6 {
    let mut y = y0;
    let mut lam = vec![0.0; rows.len()];
    for _ in 0..200 {
        let mut most = 0.0f64;
        for (i, (b, s)) in rows.iter().enumerate() {
            let bb = dot6(b, b);
            if bb < 1e-30 {
                continue;
            }
            let d = ((s - dot6(b, &y)) / bb).max(-lam[i]);
            if d != 0.0 {
                lam[i] += d;
                for k in 0..6 {
                    y[k] += d * b[k];
                }
                most = most.max(d.abs() * bb.sqrt());
            }
        }
        if most < 1e-9 {
            break;
        }
    }
    y
}

/// A part held fixed, by name.
pub(crate) struct Fixed<'a> {
    pub name: &'a str,
    pub body: &'a Body,
    /// A mesh of it already made (its triangles' faces are the body's); else one is made.
    pub mesh: Option<&'a Mesh>,
}

pub(crate) struct Motion {
    /// Coefficient of friction (0: frictionless).
    pub friction: f64,
    /// Forces (N) at points of the moving part, as modelled.
    pub loads: Vec<(Vec3, Vec3)>,
    /// Stop when some point of it has moved this far (mm): it has come loose.
    pub limit: f64,
    /// Only fixed triangles reaching into this box count (where it can get to before the
    /// limit): less to set up around a small part on a large one.
    pub within: Option<(Vec3, Vec3)>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum End {
    /// The contacts balance the load.
    Held,
    /// It cannot move on, though the contacts do not quite balance the load (wedged).
    Wedged,
    /// It fell below everything fixed.
    FellOut,
    /// It moved further than the limit.
    TooFar,
    /// Still moving after the most steps.
    Steps,
    /// It overlaps a fixed part as modelled.
    Overlaps,
}

/// Where a contact is: a fixed part and the feature its face came from.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Owner {
    pub part: String,
    pub feature: String,
}

pub(crate) struct Outcome {
    pub end: End,
    /// The most any point of it moved (mm).
    pub moved: f64,
    /// How far it turned (radians).
    pub turned: f64,
    /// Where its centre of mass went.
    pub shift: Vec3,
    pub center: Vec3,
    /// Where it touches at the end, most points first.
    pub rests: Vec<Patch>,
    /// What it touched on the way, in order.
    pub path: Vec<usize>,
    /// What it turned about most.
    pub pivot: Option<Patch>,
    /// The deepest overlap as modelled (owner, depth, where).
    pub overlap: Option<(usize, f64, Vec3)>,
    pub owners: Vec<Owner>,
    pub steps: usize,
    /// Where it ended: the frame taking its modelled coordinates to where it is.
    pub placed: ploceus_geom::Frame,
}

/// Contacts close together: what they are on (most points first) and their middle.
pub(crate) struct Patch {
    pub owners: Vec<usize>,
    pub at: Vec3,
    pub lo: Vec3,
    pub hi: Vec3,
    pub count: usize,
}

/// Contacts as patches, the biggest first: points within `link` of each other, or on the same
/// owner facing the same way within `wide` (one flat face resting on another).
fn patches(pts: &[(usize, Vec3, Vec3)], link: f64, wide: f64) -> Vec<Patch> {
    let n = pts.len();
    let mut parent: Vec<usize> = (0..n).collect();
    fn root(p: &mut [usize], mut i: usize) -> usize {
        while p[i] != i {
            p[i] = p[p[i]];
            i = p[i];
        }
        i
    }
    for i in 0..n {
        for j in i + 1..n {
            let d = pts[i].1.distance(pts[j].1);
            if d < link || d < wide && pts[i].0 == pts[j].0 && pts[i].2.dot(pts[j].2) > 0.95 {
                let (a, b) = (root(&mut parent, i), root(&mut parent, j));
                if a != b {
                    parent[a.max(b)] = a.min(b);
                }
            }
        }
    }
    let mut out: Vec<(usize, Vec<(usize, usize)>, Vec3, usize, Vec3, Vec3)> = Vec::new();
    for i in 0..n {
        let r = root(&mut parent, i);
        let k = match out.iter().position(|o| o.0 == r) {
            Some(k) => k,
            None => {
                out.push((r, Vec::new(), Vec3::ZERO, 0, pts[i].1, pts[i].1));
                out.len() - 1
            }
        };
        let o = &mut out[k];
        o.2 += pts[i].1;
        o.3 += 1;
        o.4 = o.4.min(pts[i].1);
        o.5 = o.5.max(pts[i].1);
        match o.1.iter_mut().find(|x| x.0 == pts[i].0) {
            Some(x) => x.1 += 1,
            None => o.1.push((pts[i].0, 1)),
        }
    }
    let mut out: Vec<Patch> = out
        .into_iter()
        .map(|(_, mut owners, sum, count, lo, hi)| {
            owners.sort_by_key(|o| std::cmp::Reverse(o.1));
            Patch { owners: owners.into_iter().map(|x| x.0).collect(), at: sum / count as f64, lo, hi, count }
        })
        .collect();
    out.sort_by_key(|p| std::cmp::Reverse(p.count));
    out
}

struct Contact {
    p: Vec3,
    n: Vec3,
    gap: f64,
    owner: usize,
}

/// A point on a mesh's edges, the triangle it came from and the normals of the faces it lies
/// on (several at a vertex or an edge).
struct Sample {
    p: Vec3,
    tri: usize,
    normals: Vec<Vec3>,
}

/// Points along every edge of a mesh (and its vertices), about `step` apart.
fn samples(m: &Mesh, normals: &[Vec3], step: f64) -> Vec<Sample> {
    let push = |list: &mut Vec<Vec3>, n: Vec3| {
        if !list.iter().any(|x| x.dot(n) > 0.999) {
            list.push(n);
        }
    };
    let mut at_vertex: Vec<Vec<Vec3>> = vec![Vec::new(); m.positions.len()];
    let mut edges: HashMap<(u32, u32), (usize, Vec<Vec3>)> = HashMap::new();
    let mut order: Vec<(u32, u32)> = Vec::new();
    for (ti, t) in m.triangles.iter().enumerate() {
        for k in 0..3 {
            push(&mut at_vertex[t[k] as usize], normals[ti]);
            let e = (t[k].min(t[(k + 1) % 3]), t[k].max(t[(k + 1) % 3]));
            let entry = edges.entry(e).or_insert_with(|| {
                order.push(e);
                (ti, Vec::new())
            });
            push(&mut entry.1, normals[ti]);
        }
    }
    let mut out: Vec<Sample> = Vec::new();
    let mut done = vec![false; m.positions.len()];
    for (ti, t) in m.triangles.iter().enumerate() {
        for &v in t {
            if !done[v as usize] {
                done[v as usize] = true;
                out.push(Sample { p: m.positions[v as usize], tri: ti, normals: at_vertex[v as usize].clone() });
            }
        }
    }
    for e in order {
        let (ti, ns) = &edges[&e];
        let (p, q) = (m.positions[e.0 as usize], m.positions[e.1 as usize]);
        let n = (p.distance(q) / step).floor() as usize;
        for s in 1..=n {
            out.push(Sample { p: p + (q - p) * (s as f64 / (n + 1) as f64), tri: *ti, normals: ns.clone() });
        }
    }
    out
}

/// Which side of a surface a point is, `off` from its nearest point there (`d` away, on a
/// triangle with normal `n`): the gap (negative inside) and the way out, when the nearest
/// point is on the face itself. Nearest an edge or a corner, `None`: an edge passing close by
/// in nearly the same plane (a part sliding off the end of a ledge) is no obstacle, and a
/// face against an edge is found from the edge's side, by its points against the face.
fn side(off: Vec3, d: f64, n: Vec3) -> Option<(f64, Vec3)> {
    if d < 1e-6 {
        return Some((d, n));
    }
    let along = off.dot(n);
    if along.abs() < 0.98 * d {
        return None;
    }
    Some(if along < 0.0 { (-d, n) } else { (d, n) })
}

/// Whether the other surface, `to` away from a sample, is in front of one of the faces the
/// sample lies on (not off to the side, in the plane of the face it slides along).
fn facing(normals: &[Vec3], to: Vec3) -> bool {
    normals.iter().any(|n| n.dot(to) > 0.2)
}

fn tri_normals(m: &Mesh) -> Vec<Vec3> {
    m.triangles
        .iter()
        .map(|t| {
            let [a, b, c] = t.map(|i| m.positions[i as usize]);
            (b - a).cross(c - a).try_normalized().unwrap_or(Vec3::Z)
        })
        .collect()
}

pub(crate) fn mesh_of(b: &Body) -> Mesh {
    ploceus_kernel::tessellate(b, &MeshParams { chord_tol: 0.02, max_angle: 0.2 })
}

/// Release `moving` (mass in grams, centre of mass `com`) as modelled and follow it until it
/// is held, falls clear of everything, or comes loose.
pub(crate) fn release(moving: &Body, mass_g: f64, com: Vec3, fixed: &[Fixed], m: &Motion) -> Outcome {
    release_mesh(mesh_of(moving), mass_g, com, fixed, m)
}

/// `release` with a mesh of the moving part already made.
pub(crate) fn release_mesh(mut mesh: Mesh, mass_g: f64, com: Vec3, fixed: &[Fixed], m: &Motion) -> Outcome {
    // The moving part, about its centre of mass.
    for p in mesh.positions.iter_mut() {
        *p -= com;
    }
    let (vol, inertia) = mesh_inertia(&mesh);
    let vol = vol.abs().max(1e-9);
    let (lo, hi) = crate::mesh_box(&mesh).unwrap_or((Vec3::ZERO, Vec3::ZERO));
    let diag = (hi - lo).length().max(1.0);
    let radius = mesh.positions.iter().map(|p| p.length()).fold(0.0, f64::max).max(0.5);
    let spacing = (diag / 30.0).clamp(0.3, 2.0);
    let mov_tree = TriTree::new(&mesh);
    let mov_normals = tri_normals(&mesh);
    let mov_samples = samples(&mesh, &mov_normals, spacing);

    // The fixed parts, as one mesh, each triangle's owner known.
    let mut owners: Vec<Owner> = Vec::new();
    let mut owner_of: HashMap<(usize, String), usize> = HashMap::new();
    let mut world = Mesh { positions: Vec::new(), triangles: Vec::new(), tri_face: Vec::new() };
    let mut tri_owner: Vec<usize> = Vec::new();
    for (fi, f) in fixed.iter().enumerate() {
        let own;
        let fm = match f.mesh {
            Some(m) => m,
            None => {
                own = mesh_of(f.body);
                &own
            }
        };
        let base = world.positions.len() as u32;
        world.positions.extend(&fm.positions);
        for (t, face) in fm.triangles.iter().zip(&fm.tri_face) {
            if let Some((lo, hi)) = m.within {
                let ps = t.map(|i| fm.positions[i as usize]);
                if (0..3).any(|k| ps.iter().all(|p| p[k] < lo[k]) || ps.iter().all(|p| p[k] > hi[k])) {
                    continue;
                }
            }
            world.triangles.push(t.map(|i| i + base));
            world.tri_face.push(*face);
            let feature = f.body.faces[face.ix()].tag.feature.clone();
            let key = (fi, feature);
            let o = *owner_of.entry(key.clone()).or_insert_with(|| {
                owners.push(Owner { part: f.name.to_string(), feature: key.1.clone() });
                owners.len() - 1
            });
            tri_owner.push(o);
        }
    }
    let fix_tree = TriTree::new(&world);
    let fix_normals = tri_normals(&world);
    let fix_samples = samples(&world, &fix_normals, spacing);
    let (flo, fhi) = crate::mesh_box(&world).unwrap_or((v3(0.0, 0.0, f64::NEG_INFINITY), v3(0.0, 0.0, f64::NEG_INFINITY)));
    // Fixed samples in a grid, to find those near the moving part.
    let h_free = (diag / 3.0).clamp(1.0, 6.0);
    let h_touch = (diag / 50.0).clamp(0.1, 0.5);
    let reach = h_free + TOUCH;
    let cell = (2.0 * reach).max(diag / 3.0);
    let key = |p: Vec3| ((p.x / cell).floor() as i64, (p.y / cell).floor() as i64, (p.z / cell).floor() as i64);
    let mut grid: HashMap<(i64, i64, i64), Vec<u32>> = HashMap::new();
    for (i, sm) in fix_samples.iter().enumerate() {
        grid.entry(key(sm.p)).or_default().push(i as u32);
    }

    // Weight and loads, in newtons, at points of the part (relative to its centre of mass).
    let weight = mass_g / 1000.0 * ploceus_lang::units::G;
    let mut forces: Vec<(Vec3, Vec3)> = vec![(v3(0.0, 0.0, -weight), Vec3::ZERO)];
    forces.extend(m.loads.iter().map(|(f, p)| (*f, *p - com)));

    let (mut c, mut r) = (com, IDENT);
    // Lower bounds on each sample's distance to the other side, good until `travel` grows
    // past what it was when measured.
    let mut travel = 0.0f64;
    let mut mov_lb = vec![f64::NEG_INFINITY; mov_samples.len()];
    let mut fix_lb = vec![f64::NEG_INFINITY; fix_samples.len()];
    let far = 2.0 * reach;

    let mut out = Outcome { end: End::Steps, moved: 0.0, turned: 0.0, shift: Vec3::ZERO, center: com, rests: Vec::new(), path: Vec::new(), pivot: None, overlap: None, owners: Vec::new(), steps: 0, placed: ploceus_geom::Frame::WORLD };
    let mut pivots: Vec<(usize, Vec3, Vec3)> = Vec::new();
    let mut still = 0;
    let mut mark = (c, r);
    let mut last_active: Vec<Contact> = Vec::new();
    for step in 0..MAX_STEPS {
        out.steps = step;
        // Contacts.
        let mut cts: Vec<Contact> = Vec::new();
        let mut seen: HashMap<(i64, i64, i64, i64, i64, i64), usize> = HashMap::new();
        let mut add = |ct: Contact, cts: &mut Vec<Contact>| {
            let q = |x: f64| (x / spacing).round() as i64;
            let k = (q(ct.p.x), q(ct.p.y), q(ct.p.z), (ct.n.x * 4.0).round() as i64, (ct.n.y * 4.0).round() as i64, (ct.n.z * 4.0).round() as i64);
            match seen.get(&k) {
                Some(&i) => {
                    if ct.gap < cts[i].gap {
                        cts[i] = ct;
                    }
                }
                None => {
                    seen.insert(k, cts.len());
                    cts.push(ct);
                }
            }
        };
        let (blo, bhi) = (flo - v3(reach, reach, reach), fhi + v3(reach, reach, reach));
        for (i, sm) in mov_samples.iter().enumerate() {
            if mov_lb[i] - travel > reach {
                continue;
            }
            let p = c + mv(&r, sm.p);
            if p.x < blo.x || p.y < blo.y || p.z < blo.z || p.x > bhi.x || p.y > bhi.y || p.z > bhi.z {
                mov_lb[i] = travel + reach + (p - p.max(blo).min(bhi)).length();
                continue;
            }
            let Some((d, q, t)) = fix_tree.nearest_tri(p, far) else {
                mov_lb[i] = travel + far;
                continue;
            };
            mov_lb[i] = travel + d;
            if d > reach {
                continue;
            }
            let nt = fix_normals[t];
            let Some((gap, n)) = side(p - q, d, nt) else { continue };
            if gap > 1e-6 && !facing(&sm.normals, mtv(&r, -n)) {
                continue;
            }
            add(Contact { p, n, gap, owner: tri_owner[t] }, &mut cts);
        }
        // The moving part's box in the world, and the fixed samples near it.
        let corners = [v3(lo.x, lo.y, lo.z), v3(hi.x, lo.y, lo.z), v3(lo.x, hi.y, lo.z), v3(hi.x, hi.y, lo.z), v3(lo.x, lo.y, hi.z), v3(hi.x, lo.y, hi.z), v3(lo.x, hi.y, hi.z), v3(hi.x, hi.y, hi.z)];
        let (mut wlo, mut whi) = (v3(f64::INFINITY, f64::INFINITY, f64::INFINITY), v3(f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY));
        for k in corners {
            let p = c + mv(&r, k);
            wlo = wlo.min(p);
            whi = whi.max(p);
        }
        let (k0, k1) = (key(wlo - v3(reach, reach, reach)), key(whi + v3(reach, reach, reach)));
        if (k1.0 - k0.0 + 1) * (k1.1 - k0.1 + 1) * (k1.2 - k0.2 + 1) <= 1_000_000 {
            for gx in k0.0..=k1.0 {
                for gy in k0.1..=k1.1 {
                    for gz in k0.2..=k1.2 {
                        let Some(list) = grid.get(&(gx, gy, gz)) else { continue };
                        for &i in list {
                            let i = i as usize;
                            if fix_lb[i] - travel > reach {
                                continue;
                            }
                            let (f, t0) = (fix_samples[i].p, fix_samples[i].tri);
                            let fl = mtv(&r, f - c);
                            let Some((d, ql, t)) = mov_tree.nearest_tri(fl, far) else {
                                fix_lb[i] = travel + far;
                                continue;
                            };
                            fix_lb[i] = travel + d;
                            if d > reach {
                                continue;
                            }
                            let nl = mov_normals[t];
                            let Some((gap, nloc)) = side(fl - ql, d, nl) else { continue };
                            if gap > 1e-6 && !facing(&fix_samples[i].normals, -mv(&r, nloc)) {
                                continue;
                            }
                            add(Contact { p: c + mv(&r, ql), n: -mv(&r, nloc), gap, owner: tri_owner[t0] }, &mut cts);
                        }
                    }
                }
            }
        }
        if step == 0 {
            if let Some(worst) = cts.iter().filter(|k| k.gap < -0.15).min_by(|a, b| a.gap.total_cmp(&b.gap)) {
                out.overlap = Some((worst.owner, -worst.gap, worst.p));
                out.end = End::Overlaps;
                break;
            }
        }
        let active: Vec<&Contact> = cts.iter().filter(|k| k.gap <= TOUCH).collect();
        for k in &active {
            if !out.path.contains(&k.owner) {
                out.path.push(k.owner);
            }
        }

        // The load as a wrench about the centre of mass, in mass-metric coordinates.
        let iw = mm(&mm(&r, &inertia), &[[r[0][0], r[1][0], r[2][0]], [r[0][1], r[1][1], r[2][1]], [r[0][2], r[1][2], r[2][2]]]);
        let metric = Metric { sm: vol.sqrt(), l: chol3(&iw) };
        let (mut ft, mut tt) = (Vec3::ZERO, Vec3::ZERO);
        for (f, at) in &forces {
            ft += *f;
            tt += mv(&r, *at).cross(*f);
        }
        let g = metric.wrench(ft, tt);
        let gn = norm6(&g).max(1e-300);
        let neg = g.map(|x| -x);
        let col = |p: Vec3, n: Vec3| {
            let b = metric.wrench(n, (p - c).cross(n));
            let l = norm6(&b).max(1e-300);
            b.map(|x| x / l)
        };
        let mut held = false;
        if !active.is_empty() && m.friction > 0.0 {
            let mut gens = Vec::with_capacity(active.len() * 8);
            for k in &active {
                let t1 = k.n.any_perpendicular().normalized();
                let t2 = k.n.cross(t1);
                for j in 0..8 {
                    let a = j as f64 * std::f64::consts::FRAC_PI_4;
                    gens.push(col(k.p, k.n + (t1 * a.cos() + t2 * a.sin()) * m.friction));
                }
            }
            held = norm6(&nnls(&gens, &neg)) < 1e-6 * gn;
        }
        let normals: Vec<W6> = active.iter().map(|k| col(k.p, k.n)).collect();
        let y = if active.is_empty() { g } else { nnls(&normals, &neg) };
        // What the contacts leave unbalanced: under a thousandth of the load (a slope of
        // 0.06 deg) is balanced.
        let (fr, tr) = metric.force(&y);
        let fl = ft.length();
        if held || fr.length() < 1e-3 * fl && tr.length() < 1e-3 * fl * radius {
            out.end = End::Held;
            last_active = cts.into_iter().filter(|k| k.gap <= TOUCH).collect();
            break;
        }
        // A step the load drives, as far as the contacts allow.
        let (v, w) = metric.motion(&y);
        let h = if active.is_empty() { h_free } else { h_touch };
        let s = h / (v.length() + w.length() * radius).max(1e-300);
        let y0 = metric.coords(v * s, w * s);
        // Ahead: stop short of it. Touching: do not go nearer. In it: come out (half way a step).
        let allow = |gap: f64| if gap >= SLOP { SLOP - gap } else if gap >= 0.0 { 0.0 } else { -0.5 * gap };
        let rows: Vec<(W6, f64)> = cts.iter().map(|k| (metric.wrench(k.n, (k.p - c).cross(k.n)), allow(k.gap))).collect();
        let y1 = project(y0, &rows);
        let (dv, dw) = metric.motion(&y1);
        let moved = dv.length() + dw.length() * radius;
        // Turning: what it turns about is the contact nearest the axis it turns about.
        if dw.length() * radius > 0.3 * moved && !active.is_empty() {
            let axis = dw.normalized();
            let through = c + dw.cross(dv) / dw.length_sq();
            let off = |p: Vec3| {
                let d = p - through;
                (d - axis * d.dot(axis)).length()
            };
            if let Some(k) = active.iter().min_by(|a, b| off(a.p).total_cmp(&off(b.p))) {
                pivots.push((k.owner, k.p, k.n));
            }
        }
        if moved < 1e-4 {
            still += 1;
            if still > 30 {
                out.end = End::Wedged;
                last_active = cts.into_iter().filter(|k| k.gap <= TOUCH).collect();
                break;
            }
        } else {
            still = 0;
        }
        // Shuffling on the spot (contacts coming and going) is held too.
        if step % 100 == 99 {
            let rt = [[r[0][0], r[1][0], r[2][0]], [r[0][1], r[1][1], r[2][1]], [r[0][2], r[1][2], r[2][2]]];
            if (c - mark.0).length() + angle_of(&mm(&rt, &mark.1)) * radius < 0.05 {
                out.end = End::Wedged;
                last_active = cts.into_iter().filter(|k| k.gap <= TOUCH).collect();
                break;
            }
            mark = (c, r);
        }
        c += dv;
        r = mm(&rot(dw), &r);
        orthonormalize(&mut r);
        travel += moved * 1.01 + 1e-9;
        // Fallen below everything?
        if whi.z + h < flo.z {
            out.end = End::FellOut;
            break;
        }
        let far_now = mesh.positions.iter().map(|p| (c + mv(&r, *p) - (com + *p)).length()).fold(0.0, f64::max);
        if far_now > m.limit {
            out.end = End::TooFar;
            break;
        }
    }
    out.moved = mesh.positions.iter().map(|p| (c + mv(&r, *p) - (com + *p)).length()).fold(0.0, f64::max);
    out.turned = angle_of(&r);
    out.shift = c - com;
    out.center = c;
    out.placed = ploceus_geom::Frame { origin: c - mv(&r, com), x: mv(&r, Vec3::X), y: mv(&r, Vec3::Y), z: mv(&r, Vec3::Z) };
    let link = (diag / 20.0).max(1.0);
    out.rests = patches(&last_active.iter().map(|k| (k.owner, k.p, k.n)).collect::<Vec<_>>(), link, diag / 2.0);
    out.pivot = patches(&pivots, link, diag / 2.0).into_iter().next();
    out.owners = owners;
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A bumpy closed sphere mesh of about `2 n^2` triangles.
    fn bumpy(n: usize) -> Mesh {
        let mut positions = Vec::new();
        for i in 0..=n {
            for j in 0..2 * n {
                let (th, ph) = (std::f64::consts::PI * i as f64 / n as f64, std::f64::consts::PI * j as f64 / n as f64);
                let r = 10.0 + 0.5 * (5.0 * th).sin() * (3.0 * ph).cos();
                positions.push(v3(r * th.sin() * ph.cos(), r * th.sin() * ph.sin(), r * th.cos()));
            }
        }
        let id = |i: usize, j: usize| (i * 2 * n + j % (2 * n)) as u32;
        let mut triangles = Vec::new();
        for i in 0..n {
            for j in 0..2 * n {
                triangles.push([id(i, j), id(i + 1, j), id(i + 1, j + 1)]);
                triangles.push([id(i, j), id(i + 1, j + 1), id(i, j + 1)]);
            }
        }
        let tri_face = vec![ploceus_kernel::FaceId(0); triangles.len()];
        Mesh { positions, triangles, tri_face }
    }

    fn queries(k: usize) -> Vec<Vec3> {
        // A fixed pseudo-random spread of points round and inside the mesh.
        let mut x = 0x2545f4914f6cdd1du64;
        let mut next = || {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            (x >> 11) as f64 / (1u64 << 53) as f64
        };
        (0..k).map(|_| v3(30.0 * next() - 15.0, 30.0 * next() - 15.0, 30.0 * next() - 15.0)).collect()
    }

    #[test]
    fn tri_tree_finds_the_nearest_point_as_brute_force_does() {
        let m = bumpy(24);
        let tree = crate::TriTree::new(&m);
        for p in queries(400) {
            let brute = m.triangles.iter().enumerate().map(|(k, t)| {
                let [a, b, c] = t.map(|i| m.positions[i as usize]);
                let q = crate::closest_on_triangle(p, a, b, c);
                (p.distance(q), k)
            }).min_by(|x, y| x.0.total_cmp(&y.0)).unwrap();
            for limit in [f64::INFINITY, 3.0, 0.5] {
                match tree.nearest_tri(p, limit) {
                    Some((d, q, k)) => {
                        assert!((d - brute.0).abs() < 1e-12 && d < limit, "{p:?}: {d} vs {}", brute.0);
                        assert!((q.distance(p) - d).abs() < 1e-12);
                        let [a, b, c] = m.triangles[k].map(|i| m.positions[i as usize]);
                        assert!((crate::closest_on_triangle(p, a, b, c).distance(p) - d).abs() < 1e-12);
                    }
                    None => assert!(brute.0 >= limit, "{p:?}: missed {} under {limit}", brute.0),
                }
            }
        }
    }

    /// The search as it was (children left first, no triangle boxes): the speed reference,
    /// and the answer the new one must give exactly.
    fn nearest_tri_scan(t: &crate::TriTree, p: Vec3, limit: f64) -> Option<(f64, Vec3, usize)> {
        let mut best: Option<(f64, Vec3, usize)> = None;
        let mut lim = limit;
        let mut stack = vec![0usize];
        while let Some(n) = stack.pop() {
            let (lo, hi, c, cnt) = t.nodes[n];
            let dx = (lo.x - p.x).max(p.x - hi.x).max(0.0);
            let dy = (lo.y - p.y).max(p.y - hi.y).max(0.0);
            let dz = (lo.z - p.z).max(p.z - hi.z).max(0.0);
            if dx * dx + dy * dy + dz * dz >= lim * lim {
                continue;
            }
            if c < 0 {
                let a = (-c - 1) as usize;
                for &k in &t.order[a..a + cnt] {
                    let v = &t.tris[k];
                    let q = crate::closest_on_triangle(p, v[0], v[1], v[2]);
                    let d = p.distance(q);
                    if d < lim {
                        lim = d.max(1e-9);
                        best = Some((d, q, k));
                    }
                }
            } else {
                stack.push(t.right[n]);
                stack.push(c as usize);
            }
        }
        best
    }

    #[test]
    fn tri_tree_gives_the_answer_it_always_gave() {
        let m = bumpy(40);
        let tree = crate::TriTree::new(&m);
        // Points near the surface, on it (mesh vertices and edge middles: ties), and far.
        let mut ps = queries(3000);
        ps.extend(m.positions.iter().copied());
        ps.extend(m.triangles.iter().map(|t| (m.positions[t[0] as usize] + m.positions[t[1] as usize]) * 0.5));
        for p in ps {
            for limit in [f64::INFINITY, 2.0, 0.1, 1e-12] {
                assert_eq!(tree.nearest_tri(p, limit), nearest_tri_scan(&tree, p, limit), "{p:?} within {limit}");
            }
        }
    }

    /// `cargo test --release -p ploceus-eval tri_tree_speed -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn tri_tree_speed() {
        let m = bumpy(150);
        let tree = crate::TriTree::new(&m);
        // As the release search asks: sample points near the other mesh, within a reach.
        let qs: Vec<Vec3> = queries(200_000).into_iter().map(|p| p.normalized() * (8.0 + 4.0 * (p.x.abs() / 15.0))).collect();
        for limit in [2.0, f64::INFINITY] {
            let t = std::time::Instant::now();
            let a: f64 = qs.iter().map(|&p| tree.nearest_tri(p, limit).map_or(0.0, |r| r.0)).sum();
            let new = t.elapsed();
            let t = std::time::Instant::now();
            let b: f64 = qs.iter().map(|&p| nearest_tri_scan(&tree, p, limit).map_or(0.0, |r| r.0)).sum();
            let old = t.elapsed();
            assert_eq!(a, b);
            eprintln!("{} triangles, {} queries within {limit}: {new:?} against {old:?}", m.triangles.len(), qs.len());
        }
    }

    #[test]
    fn nnls_balances_and_projects() {
        // Two opposite unit columns along x: anything along x is balanced.
        let cols = [[1.0, 0.0, 0.0, 0.0, 0.0, 0.0], [-1.0, 0.0, 0.0, 0.0, 0.0, 0.0]];
        let r = nnls(&cols, &[3.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
        assert!(norm6(&r) < 1e-9, "{r:?}");
        // One column along +x: a target with -x and +y parts leaves both... only +y unbalanced.
        let r = nnls(&cols[..1], &[2.0, 1.0, 0.0, 0.0, 0.0, 0.0]);
        assert!((r[1] + 1.0).abs() < 1e-9 && r[0].abs() < 1e-9, "{r:?}");
        let r = nnls(&cols[..1], &[-2.0, 1.0, 0.0, 0.0, 0.0, 0.0]);
        assert!((r[0] - 2.0).abs() < 1e-9 && (r[1] + 1.0).abs() < 1e-9, "{r:?}");
    }

    #[test]
    fn projection_keeps_to_half_spaces() {
        let rows = [([1.0, 0.0, 0.0, 0.0, 0.0, 0.0], 0.5)];
        let y = project([-1.0, 2.0, 0.0, 0.0, 0.0, 0.0], &rows);
        assert!((y[0] - 0.5).abs() < 1e-9 && (y[1] - 2.0).abs() < 1e-9, "{y:?}");
    }

    #[test]
    fn rotations_compose() {
        let r = rot(v3(0.0, 0.0, std::f64::consts::FRAC_PI_2));
        let p = mv(&r, Vec3::X);
        assert!((p - Vec3::Y).length() < 1e-12);
        assert!((angle_of(&r) - std::f64::consts::FRAC_PI_2).abs() < 1e-12);
    }
}
