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

use ploceus_geom::math::Math;
use crate::neartree::slack;
use crate::kept::Key;
use crate::nnls::{W6, dot6, nnls, norm6};
use ploceus_geom::{Vec3, v3};
use ploceus_kernel::{Body, Mesh, MeshParams};
use std::collections::HashMap;

/// Within this of a surface (mm) a point touches it.
const TOUCH: f64 = 0.08;
/// Steps stop this far short of a surface ahead (mm).
const SLOP: f64 = 0.02;
const MAX_STEPS: usize = 4000;

type M3 = [[f64; 3]; 3];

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
    let (s, c) = t.dsin_cos();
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
    ((m[0][0] + m[1][1] + m[2][2] - 1.0) / 2.0).clamp(-1.0, 1.0).dacos()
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

/// How far out the weight of a solid lies from its middle: six equal weights this far either way along each
/// have its inertia.
pub(crate) fn spread(m: &Mesh) -> [Vec3; 3] {
    let (vol, i) = mesh_inertia(m);
    if vol <= 0.0 {
        return [Vec3::ZERO; 3];
    }
    let mid = m.triangles.iter().fold(Vec3::ZERO, |s, t| { let [a, b, d] = t.map(|i| m.positions[i as usize]); s + (a + b + d) * (a.dot(b.cross(d)) / 24.0) }) / vol;
    let (c, half) = (mid.to_array(), 0.5 * (i[0][0] + i[1][1] + i[2][2]));
    let about: M3 = std::array::from_fn(|r| std::array::from_fn(|s| 3.0 * ((if r == s { half } else { 0.0 } - i[r][s]) / vol - c[r] * c[s])));
    let l = chol3(&about);
    std::array::from_fn(|k| v3(l[0][k], l[1][k], l[2][k]))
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

#[derive(Clone)]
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
#[derive(Clone)]
pub(crate) struct Patch {
    pub owners: Vec<usize>,
    pub at: Vec3,
    pub lo: Vec3,
    pub hi: Vec3,
    pub count: usize,
}

/// The patch each contact is in, by the first contact of that patch. Grown one patch at a
/// time from the contacts in none yet: a big part rests on tens of thousands, most of them in
/// one patch, and comparing every two would take minutes.
fn grouped(pts: &[(usize, Vec3, Vec3)], link: f64, wide: f64) -> Vec<usize> {
    let mut group = vec![usize::MAX; pts.len()];
    let mut left: Vec<usize> = (0..pts.len()).collect();
    let mut reached = Vec::new();
    while !left.is_empty() {
        let first = left.remove(0);
        group[first] = first;
        reached.push(first);
        while let Some(i) = reached.pop() {
            left.retain(|&j| {
                let d = pts[i].1.distance(pts[j].1);
                let joins = d < link || d < wide && pts[i].0 == pts[j].0 && pts[i].2.dot(pts[j].2) > 0.95;
                if joins {
                    group[j] = first;
                    reached.push(j);
                }
                !joins
            });
        }
    }
    group
}

/// Contacts as patches, the biggest first: points within `link` of each other, or on the same
/// owner facing the same way within `wide` (one flat face resting on another).
fn patches(pts: &[(usize, Vec3, Vec3)], link: f64, wide: f64) -> Vec<Patch> {
    let group = grouped(pts, link, wide);
    let mut out: Vec<(usize, Vec<(usize, usize)>, Vec3, usize, Vec3, Vec3)> = Vec::new();
    for (i, &r) in group.iter().enumerate() {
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

/// A point on a mesh's edges and the triangle it came from.
struct Sample {
    p: Vec3,
    tri: usize,
    /// The normals of the faces it lies on (several at a vertex or an edge): a list in
    /// `Samples::normals`.
    normals: u32,
}

/// Points spread over a mesh's edges.
struct Samples {
    list: Vec<Sample>,
    /// Lists of normals: each, and the place of the next of its list.
    normals: Vec<(Vec3, u32)>,
}

/// The end of a list, or an empty one.
const END: u32 = u32::MAX;

/// Adds `n` to the list at `head`, unless one like it is there.
fn push_normal(normals: &mut Vec<(Vec3, u32)>, head: &mut u32, n: Vec3) {
    let (mut at, mut last) = (*head, END);
    while at != END {
        let (x, next) = normals[at as usize];
        if x.dot(n) > 0.999 {
            return;
        }
        (last, at) = (at, next);
    }
    let new = normals.len() as u32;
    normals.push((n, END));
    if last == END { *head = new } else { normals[last as usize].1 = new }
}

/// Points along every edge of a mesh (and its vertices), about `step` apart.
fn samples(m: &Mesh, tri_normals: &[Vec3], step: f64) -> Samples {
    struct Edge {
        ends: (u32, u32),
        tri: usize,
        normals: u32,
        /// The next edge from the same lower vertex.
        next: u32,
    }
    let mut normals = Vec::new();
    let mut at_vertex = vec![END; m.positions.len()];
    // Edges in the order they are met, found again by their lower vertex.
    let mut edges: Vec<Edge> = Vec::new();
    let mut from = vec![END; m.positions.len()];
    for (ti, t) in m.triangles.iter().enumerate() {
        for k in 0..3 {
            push_normal(&mut normals, &mut at_vertex[t[k] as usize], tri_normals[ti]);
            let ends = (t[k].min(t[(k + 1) % 3]), t[k].max(t[(k + 1) % 3]));
            let mut e = from[ends.0 as usize];
            while e != END && edges[e as usize].ends != ends {
                e = edges[e as usize].next;
            }
            if e == END {
                e = edges.len() as u32;
                edges.push(Edge { ends, tri: ti, normals: END, next: from[ends.0 as usize] });
                from[ends.0 as usize] = e;
            }
            push_normal(&mut normals, &mut edges[e as usize].normals, tri_normals[ti]);
        }
    }
    let mut list: Vec<Sample> = Vec::new();
    let mut done = vec![false; m.positions.len()];
    for (ti, t) in m.triangles.iter().enumerate() {
        for &v in t {
            if !done[v as usize] {
                done[v as usize] = true;
                list.push(Sample { p: m.positions[v as usize], tri: ti, normals: at_vertex[v as usize] });
            }
        }
    }
    for e in &edges {
        let (p, q) = (m.positions[e.ends.0 as usize], m.positions[e.ends.1 as usize]);
        let n = (p.distance(q) / step).floor() as usize;
        for s in 1..=n {
            list.push(Sample { p: p + (q - p) * (s as f64 / (n + 1) as f64), tri: e.tri, normals: e.normals });
        }
    }
    Samples { list, normals }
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

impl Samples {
    /// Whether the other surface, `to` away from a sample, is in front of one of the faces the
    /// sample lies on (not off to the side, in the plane of the face it slides along).
    fn facing(&self, sample: &Sample, to: Vec3) -> bool {
        let mut at = sample.normals;
        while at != END {
            let (n, next) = self.normals[at as usize];
            if n.dot(to) > 0.2 {
                return true;
            }
            at = next;
        }
        false
    }
}

/// How far a sample was from the other side (or a distance it was no nearer than) when last
/// measured, and where it was then.
#[derive(Clone, Copy)]
struct Seen {
    d: f64,
    at: Vec3,
    /// The travel then (see `release_now`).
    travel: f64,
    /// The triangle it was nearest to (`END`: none yet).
    tri: u32,
}

impl Seen {
    const NEVER: Seen = Seen { d: f64::NEG_INFINITY, at: Vec3::ZERO, travel: 0.0, tri: END };
    /// Still further than `reach` after the part has travelled to `travel`.
    fn beyond(&self, travel: f64, reach: f64) -> bool {
        self.d - (travel - self.travel) > reach
    }
    /// Still further than `reach` at `p`: it cannot have come nearer by more than it moved. (A
    /// part shaking into place travels far and goes nowhere.)
    fn beyond_at(&self, p: Vec3, reach: f64) -> bool {
        self.d - (p - self.at).length() > reach + 1e-9
    }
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

/// Hashes grid cells: small whole numbers nobody chooses to collide, looked up at every contact
/// of every step.
#[derive(Default)]
struct CellHasher(u64);

impl std::hash::Hasher for CellHasher {
    fn finish(&self) -> u64 {
        self.0 ^ self.0 >> 32
    }
    fn write(&mut self, bytes: &[u8]) {
        for b in bytes {
            self.write_i64(*b as i64);
        }
    }
    fn write_i64(&mut self, x: i64) {
        self.0 = (self.0.rotate_left(23) ^ x as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    }
}

type CellMap<K, V> = HashMap<K, V, std::hash::BuildHasherDefault<CellHasher>>;

/// A mesh asked for its nearest triangle at every sample and step.
struct Surface {
    plain: std::sync::Arc<crate::KeptTree>,
    /// Made once more has been asked than it has triangles: making it costs about a question a
    /// triangle, and a part held where it is asks few.
    fast: bool,
    asked: usize,
}

/// How far a surface is from a point, the triangle nearest it (`END`: none), and where within
/// reach.
type Nearest = (f64, u32, Option<(Vec3, usize)>);

impl Surface {
    fn new(m: &Mesh) -> Surface {
        Surface { plain: crate::tree_of(m), fast: false, asked: 0 }
    }

    /// Of each of the points: how far the surface is (`far`: at least that), and where it is
    /// within `reach`: the nearest point and its triangle, as `TriTree::nearest_tri` gives
    /// them. Each with the triangle last nearest it.
    fn nearest(&mut self, points: &[(usize, Vec3, u32)], reach: f64, far: f64) -> Vec<Nearest> {
        const RUN: usize = 48;
        self.asked += points.len();
        self.fast |= self.asked > (self.plain.tris.len() / 8).max(64);
        let of = |points: &[(usize, Vec3, u32)]| -> Vec<Nearest> {
            // Samples follow edges, so the next one's triangle is mostly close by.
            let (mut last, mut found) = (0, Vec::new());
            points.iter().map(|&(_, p, near)| self.one(p, reach, far, if near == END { last } else { near as usize }, &mut last, &mut found)).collect()
        };
        if points.len() < 2 * RUN {
            return of(points);
        }
        if self.fast {
            self.plain.near();
        }
        let runs: Vec<&[(usize, Vec3, u32)]> = points.chunks(RUN.max(points.len().div_ceil(4 * ploceus_kernel::par::threads()))).collect();
        ploceus_kernel::par::map(&runs, |r| of(r)).concat()
    }
    fn one(&self, p: Vec3, reach: f64, far: f64, hint: usize, last: &mut usize, found: &mut Vec<crate::neartree::Found>) -> Nearest {
        if !self.fast {
            let Some((d, q, t)) = self.plain.nearest_tri_hint(p, far, hint) else { return (far, END, None) };
            *last = t;
            return (d, t as u32, (d <= reach).then_some((q, t)));
        }
        self.plain.near().nearest(&self.plain.tris, p, far, hint, found);
        let Some(&(d, q, t)) = found.first() else { return (far, END, None) };
        *last = t;
        let near = t as u32;
        // (Any within a few nanometres of the nearest are found with it.)
        let least = d - 1e-8;
        if least > reach {
            return (least, near, None);
        }
        // Several as near (an edge's two sides): the one the plain tree meets first.
        let (d, q, t) = if found.len() == 1 { (d, q, t) } else { self.plain.first_met(p, far.min(d + slack(d)), found).unwrap_or((d, q, t)) };
        (least, near, (d <= reach).then_some((q, t)))
    }
}

/// Releases already followed, indexed by base key and the swept bounding box actually reached
/// so editing a fixed part outside the moving part's swept volume still hits the cache exactly.
struct SweptEntry {
    base_key: (u64, u64),
    limit: f64,
    swept_lo: Vec3,
    swept_hi: Vec3,
    min_whi_z: f64,
    h_free: f64,
    flo_z: f64,
    relevant: Vec<(String, (u64, u64))>,
    outcome: Outcome,
}

static SWEPT_RELEASED: std::sync::LazyLock<std::sync::Mutex<std::collections::VecDeque<SweptEntry>>> =
    std::sync::LazyLock::new(|| std::sync::Mutex::new(std::collections::VecDeque::new()));

struct SweptInfo {
    swept_lo: Vec3,
    swept_hi: Vec3,
    min_whi_z: f64,
    h_free: f64,
    flo_z: f64,
}

/// `release` with a mesh of the moving part already made.
pub(crate) fn release_mesh(mesh: Mesh, mass_g: f64, com: Vec3, fixed: &[Fixed], m: &Motion) -> Outcome {
    let made: Vec<Option<Mesh>> = fixed.iter().map(|f| f.mesh.is_none().then(|| mesh_of(f.body))).collect();
    let all_meshes: Vec<&Mesh> = fixed.iter().zip(&made).map(|(f, own)| f.mesh.or(own.as_ref()).expect("given or made")).collect();
    // Pre-filter fixed parts by `m.within` (a fixed part whose box does not meet `m.within`
    // contributes zero triangles to `world`), and compute each active fixed part's box.
    let mut active_idx: Vec<usize> = Vec::with_capacity(fixed.len());
    let mut active_boxes: Vec<Option<(Vec3, Vec3)>> = Vec::with_capacity(fixed.len());
    for (idx, fm) in all_meshes.iter().enumerate() {
        let bx = crate::mesh_box(fm);
        if let Some((wlo, whi)) = m.within {
            let Some((lo, hi)) = bx else { continue };
            if hi.x < wlo.x || lo.x > whi.x || hi.y < wlo.y || lo.y > whi.y || hi.z < wlo.z || lo.z > whi.z {
                continue;
            }
        }
        active_idx.push(idx);
        active_boxes.push(bx);
    }
    let active_fixed: Vec<&Fixed> = active_idx.iter().map(|&i| &fixed[i]).collect();
    let active_meshes: Vec<&Mesh> = active_idx.iter().map(|&i| all_meshes[i]).collect();

    let use_cache = crate::cache::on() && !ploceus_kernel::pair_cache::is_cold();
    let mut base = Key::new(1);
    base.mesh(&mesh.positions, &mesh.triangles);
    base.num(mass_g);
    base.point(com);
    base.num(m.friction);
    base.word(m.loads.len() as u64);
    for (f, p) in &m.loads {
        base.point(*f);
        base.point(*p);
    }
    base.word(m.within.is_some() as u64);
    if let Some((lo, hi)) = m.within {
        base.point(lo);
        base.point(hi);
    }
    let base_key = base.bits();

    let fixed_key = |f: &Fixed, fm: &Mesh| -> (u64, u64) {
        let mut k = Key::new(2);
        k.text(f.name);
        k.mesh(&fm.positions, &fm.triangles);
        fm.tri_face.iter().for_each(|t| k.word(t.ix() as u64));
        k.word(f.body.faces.len() as u64);
        f.body.faces.iter().for_each(|x| k.text(&x.tag.feature));
        k.bits()
    };

    let cur_flo_z = active_boxes.iter().flatten().map(|(lo, _)| lo.z).fold(f64::INFINITY, f64::min);
    let boxes_meet = |a: (Vec3, Vec3), b: (Vec3, Vec3)| {
        a.0.x <= b.1.x && a.1.x >= b.0.x && a.0.y <= b.1.y && a.1.y >= b.0.y && a.0.z <= b.1.z && a.1.z >= b.0.z
    };

    let mut fixed_keys: Vec<Option<(u64, u64)>> = vec![None; active_fixed.len()];
    if use_cache && let Ok(mut table) = SWEPT_RELEASED.lock() {
        let hit_pos = table.iter().position(|e| {
            if e.base_key != base_key {
                return false;
            }
            let limit_ok = (e.outcome.end != End::TooFar && m.limit >= e.outcome.moved)
                || m.limit.to_bits() == e.limit.to_bits();
            if !limit_ok {
                return false;
            }
            let floor_ok = e.flo_z.to_bits() == cur_flo_z.to_bits()
                || (e.outcome.end != End::FellOut && e.min_whi_z > cur_flo_z + e.h_free);
            if !floor_ok {
                return false;
            }
            let swept = (e.swept_lo, e.swept_hi);
            let mut matched = 0usize;
            for (k, bx) in active_boxes.iter().enumerate() {
                let Some(bx) = *bx else { continue };
                if !boxes_meet(bx, swept) {
                    continue;
                }
                if matched >= e.relevant.len() || e.relevant[matched].0 != active_fixed[k].name {
                    return false;
                }
                let fk = *fixed_keys[k].get_or_insert_with(|| fixed_key(active_fixed[k], active_meshes[k]));
                if e.relevant[matched].1 != fk {
                    return false;
                }
                matched += 1;
            }
            matched == e.relevant.len()
        });
        if let Some(pos) = hit_pos {
            let entry = table.remove(pos).unwrap();
            let out = entry.outcome.clone();
            table.push_back(entry);
            return out;
        }
    }

    let (out, info) = release_now(mesh, mass_g, com, &active_fixed, &active_meshes, m);
    if use_cache && !ploceus_kernel::budget::spent() && let Ok(mut table) = SWEPT_RELEASED.lock() {
        let swept = (info.swept_lo, info.swept_hi);
        let mut relevant = Vec::new();
        for (k, bx) in active_boxes.iter().enumerate() {
            let Some(bx) = *bx else { continue };
            if boxes_meet(bx, swept) {
                let fk = *fixed_keys[k].get_or_insert_with(|| fixed_key(active_fixed[k], active_meshes[k]));
                relevant.push((active_fixed[k].name.to_string(), fk));
            }
        }
        if table.len() >= 256 {
            table.pop_front();
        }
        table.push_back(SweptEntry {
            base_key,
            limit: m.limit,
            swept_lo: info.swept_lo,
            swept_hi: info.swept_hi,
            min_whi_z: info.min_whi_z,
            h_free: info.h_free,
            flo_z: info.flo_z,
            relevant,
            outcome: out.clone(),
        });
    }
    out
}

fn release_now(mut mesh: Mesh, mass_g: f64, com: Vec3, fixed: &[&Fixed], meshes: &[&Mesh], m: &Motion) -> (Outcome, SweptInfo) {
    // The moving part, about its centre of mass.
    for p in mesh.positions.iter_mut() {
        *p -= com;
    }
    let (vol, inertia) = mesh_inertia(&mesh);
    let vol = vol.abs().max(1e-9);
    let (lo, hi) = crate::mesh_box(&mesh).unwrap_or((Vec3::ZERO, Vec3::ZERO));
    let diag = (hi - lo).length().max(1.0);
    let radius = mesh.positions.iter().map(|p| p.length()).fold(0.0, f64::max).max(0.5);
    // (At most 300 along a part's length: 2 mm apart on a part of some metres would be hundreds
    // of thousands of points. Its corners are always among them.)
    let spacing = (diag / 30.0).clamp(0.3, (diag / 300.0).max(2.0));

    // The fixed parts, as one mesh, each triangle's owner known.
    let mut owners: Vec<Owner> = Vec::new();
    let mut owner_of: HashMap<(usize, String), usize> = HashMap::new();
    let mut world = Mesh { positions: Vec::new(), triangles: Vec::new(), tri_face: Vec::new() };
    let mut tri_owner: Vec<usize> = Vec::new();
    for (fi, (f, fm)) in fixed.iter().zip(meshes).enumerate() {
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
    let made = |m: &Mesh| {
        let normals = tri_normals(m);
        let (samples, surface) = ploceus_kernel::par::both(|| samples(m, &normals, spacing), || Surface::new(m));
        (surface, normals, samples)
    };
    let ((mut mov_surface, mov_normals, mov_samples), (mut fix_surface, fix_normals, fix_samples)) = ploceus_kernel::par::both(|| made(&mesh), || made(&world));
    let (flo, fhi) = crate::mesh_box(&world).unwrap_or((v3(0.0, 0.0, f64::NEG_INFINITY), v3(0.0, 0.0, f64::NEG_INFINITY)));
    // Fixed samples in a grid, to find those near the moving part.
    let h_free = (diag / 3.0).clamp(1.0, 6.0);
    let h_touch = (diag / 50.0).clamp(0.1, 0.5);
    let reach = h_free + TOUCH;
    let cell = (2.0 * reach).max(diag / 3.0);
    let key = |p: Vec3| ((p.x / cell).floor() as i64, (p.y / cell).floor() as i64, (p.z / cell).floor() as i64);
    let mut grid: CellMap<(i64, i64, i64), usize> = CellMap::default();
    let mut cells: Vec<Vec<u32>> = Vec::new();
    // Samples follow edges: the next is mostly in the same cell.
    let mut last = None;
    for (i, sm) in fix_samples.list.iter().enumerate() {
        let k = key(sm.p);
        let at = match last {
            Some((l, at)) if l == k => at,
            _ => *grid.entry(k).or_insert_with(|| {
                cells.push(Vec::new());
                cells.len() - 1
            }),
        };
        last = Some((k, at));
        cells[at].push(i as u32);
    }

    // Weight and loads, in newtons, at points of the part (relative to its centre of mass).
    let weight = mass_g / 1000.0 * ploceus_lang::units::G;
    let mut forces: Vec<(Vec3, Vec3)> = vec![(v3(0.0, 0.0, -weight), Vec3::ZERO)];
    forces.extend(m.loads.iter().map(|(f, p)| (*f, *p - com)));

    let (mut c, mut r) = (com, IDENT);
    // How far any point of the part has gone, step by step, at most: a sample is no nearer the
    // other side than it was, less what was travelled since.
    let mut travel = 0.0f64;
    let mut mov_seen = vec![Seen::NEVER; mov_samples.list.len()];
    let mut ask: Vec<(usize, Vec3, u32)> = Vec::new();
    let mut fix_seen = vec![Seen::NEVER; fix_samples.list.len()];
    let far = 2.0 * reach;

    let mut out = Outcome { end: End::Steps, moved: 0.0, turned: 0.0, shift: Vec3::ZERO, center: com, rests: Vec::new(), path: Vec::new(), pivot: None, overlap: None, owners: Vec::new(), steps: 0, placed: ploceus_geom::Frame::WORLD };
    let mut pivots: Vec<(usize, Vec3, Vec3)> = Vec::new();
    let mut still = 0;
    let mut mark = (c, r);
    let mut last_active: Vec<Contact> = Vec::new();
    let mut seen: CellMap<(i64, i64, i64, i64, i64, i64), usize> = CellMap::default();
    let swept_pad = far + 1.0;
    let mut swept_lo = v3(f64::INFINITY, f64::INFINITY, f64::INFINITY);
    let mut swept_hi = v3(f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
    let mut min_whi_z = f64::INFINITY;
    for step in 0..MAX_STEPS {
        out.steps = step;
        // Contacts.
        let mut cts: Vec<Contact> = Vec::new();
        seen.clear();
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
        ask.clear();
        for (i, (sm, seen)) in mov_samples.list.iter().zip(&mut mov_seen).enumerate() {
            if seen.beyond(travel, reach) {
                continue;
            }
            let p = c + mv(&r, sm.p);
            if seen.beyond_at(p, reach) {
                continue;
            }
            if p.x < blo.x || p.y < blo.y || p.z < blo.z || p.x > bhi.x || p.y > bhi.y || p.z > bhi.z {
                *seen = Seen { d: reach + (p - p.max(blo).min(bhi)).length(), at: p, travel, ..*seen };
                continue;
            }
            ask.push((i, p, seen.tri));
        }
        for (&(i, p, was), (d, tri, found)) in ask.iter().zip(fix_surface.nearest(&ask, reach, far)) {
            mov_seen[i] = Seen { d, at: p, travel, tri: if tri == END { was } else { tri } };
            let sm = &mov_samples.list[i];
            let Some((q, t)) = found else { continue };
            let nt = fix_normals[t];
            let Some((gap, n)) = side(p - q, p.distance(q), nt) else { continue };
            if gap > 1e-6 && !mov_samples.facing(sm, mtv(&r, -n)) {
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
        swept_lo = swept_lo.min(wlo - v3(swept_pad, swept_pad, swept_pad));
        swept_hi = swept_hi.max(whi + v3(swept_pad, swept_pad, swept_pad));
        if whi.z < min_whi_z {
            min_whi_z = whi.z;
        }
        let (k0, k1) = (key(wlo - v3(reach, reach, reach)), key(whi + v3(reach, reach, reach)));
        ask.clear();
        if (k1.0 - k0.0 + 1) * (k1.1 - k0.1 + 1) * (k1.2 - k0.2 + 1) <= 1_000_000 {
            for gx in k0.0..=k1.0 {
                for gy in k0.1..=k1.1 {
                    for gz in k0.2..=k1.2 {
                        let Some(&list) = grid.get(&(gx, gy, gz)) else { continue };
                        for &i in &cells[list] {
                            let i = i as usize;
                            let seen = &fix_seen[i];
                            if seen.beyond(travel, reach) {
                                continue;
                            }
                            let sm = &fix_samples.list[i];
                            let fl = mtv(&r, sm.p - c);
                            if seen.beyond_at(fl, reach) {
                                continue;
                            }
                            ask.push((i, fl, seen.tri));
                        }
                    }
                }
            }
        }
        for (&(i, fl, was), (d, tri, found)) in ask.iter().zip(mov_surface.nearest(&ask, reach, far)) {
            fix_seen[i] = Seen { d, at: fl, travel, tri: if tri == END { was } else { tri } };
            let sm = &fix_samples.list[i];
            let Some((ql, t)) = found else { continue };
            let nl = mov_normals[t];
            let Some((gap, nloc)) = side(fl - ql, fl.distance(ql), nl) else { continue };
            if gap > 1e-6 && !fix_samples.facing(sm, -mv(&r, nloc)) {
                continue;
            }
            add(Contact { p: c + mv(&r, ql), n: -mv(&r, nloc), gap, owner: tri_owner[sm.tri] }, &mut cts);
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
        let normals: Vec<W6> = active.iter().map(|k| col(k.p, k.n)).collect();
        let y = if active.is_empty() { g } else { nnls(&normals, &neg) };
        // What the contacts leave unbalanced: under a thousandth of the load (a slope of
        // 0.06 deg) is balanced.
        let (fr, tr) = metric.force(&y);
        let fl = ft.length();
        let mut held = fr.length() < 1e-3 * fl && tr.length() < 1e-3 * fl * radius;
        // Friction is asked only where the normals alone do not hold it (eight times the
        // columns).
        if !held && !active.is_empty() && m.friction > 0.0 {
            let mut gens = Vec::with_capacity(active.len() * 8);
            for k in &active {
                let t1 = k.n.any_perpendicular().normalized();
                let t2 = k.n.cross(t1);
                for j in 0..8 {
                    let a = j as f64 * std::f64::consts::FRAC_PI_4;
                    gens.push(col(k.p, k.n + (t1 * a.dcos() + t2 * a.dsin()) * m.friction));
                }
            }
            held = norm6(&nnls(&gens, &neg)) < 1e-6 * gn;
        }
        if held {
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
    let info = SweptInfo {
        swept_lo,
        swept_hi,
        min_whi_z,
        h_free,
        flo_z: flo.z,
    };
    (out, info)
}

#[cfg(test)]
mod tests {
    use ploceus_geom::math::Math;
    use super::*;

    /// Patches grown one at a time are the ones comparing every two contacts finds.
    #[test]
    fn patches_are_as_pair_by_pair() {
        let mut seed = 7u64;
        let mut rnd = |n: f64| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed % 10_000) as f64 / 10_000.0 * n
        };
        for (link, wide) in [(1.0, 4.0), (3.0, 3.0), (0.2, 12.0)] {
            let pts: Vec<(usize, Vec3, Vec3)> = (0..300).map(|_| (rnd(4.0) as usize, v3(rnd(40.0), rnd(40.0), rnd(2.0)), if rnd(1.0) < 0.5 { Vec3::Z } else { Vec3::X })).collect();
            let mut want: Vec<usize> = (0..pts.len()).collect();
            loop {
                let mut changed = false;
                for i in 0..pts.len() {
                    for j in 0..pts.len() {
                        let d = pts[i].1.distance(pts[j].1);
                        if (d < link || d < wide && pts[i].0 == pts[j].0 && pts[i].2.dot(pts[j].2) > 0.95) && want[i] < want[j] {
                            want[j] = want[i];
                            changed = true;
                        }
                    }
                }
                if !changed {
                    break;
                }
            }
            assert_eq!(grouped(&pts, link, wide), want);
        }
    }

    /// A bumpy closed sphere mesh of about `2 n^2` triangles.
    fn bumpy(n: usize) -> Mesh {
        let mut positions = Vec::new();
        for i in 0..=n {
            for j in 0..2 * n {
                let (th, ph) = (std::f64::consts::PI * i as f64 / n as f64, std::f64::consts::PI * j as f64 / n as f64);
                let r = 10.0 + 0.5 * (5.0 * th).dsin() * (3.0 * ph).dcos();
                positions.push(v3(r * th.dsin() * ph.dcos(), r * th.dsin() * ph.dsin(), r * th.dcos()));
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
            let nd = &t.nodes[n];
            let dx = (nd.lo.x - p.x).max(p.x - nd.hi.x).max(0.0);
            let dy = (nd.lo.y - p.y).max(p.y - nd.hi.y).max(0.0);
            let dz = (nd.lo.z - p.z).max(p.z - nd.hi.z).max(0.0);
            if dx * dx + dy * dy + dz * dz >= lim * lim {
                continue;
            }
            if nd.a < 0 {
                let a = (-nd.a - 1) as usize;
                for &k in &t.order[a..a + nd.b as usize] {
                    let v = &t.tris[k];
                    let q = crate::closest_on_triangle(p, v[0], v[1], v[2]);
                    let d = p.distance(q);
                    if d < lim {
                        lim = d.max(1e-9);
                        best = Some((d, q, k));
                    }
                }
            } else {
                stack.push(nd.b as usize);
                stack.push(nd.a as usize);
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
