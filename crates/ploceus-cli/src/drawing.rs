//! `ploceus drawing`: 2D engineering drawings of parts, as SVG (and optionally PNG).
//!
//! Each part gets one sheet: front, top and right views in third-angle projection, a small
//! isometric view, a border and a title block (design, part, material, mass, scale, units,
//! date, sheet). With several parts each gets its own file, `out-<part>.svg`.
//!
//! Lines come from the exact B-rep, not the mesh: edges are sampled from their curves, and
//! the outlines of round faces (silhouettes) are traced where the surface normal is square
//! to the view (marching squares over the face's (u, v) window, each crossing solved on the
//! exact normal, clipped to the face's loops). Each piece is solid where nothing is in front
//! of it and dashed where the part hides it: every sample is tested against the tessellated
//! body (looking towards the viewer, with a small tolerance) and the switch points are found
//! by bisection. Edges where two faces meet smoothly (a flat side running into a rounded
//! corner) are drawn only where they are on the outline. Holes are found from the faces
//! (concave cylinders and cones on one axis: bore, countersink, counterbore; through or
//! blind by casting along the axis), called out with leaders in the view that sees them as
//! circles, and their centres dimensioned from the part's lower-left corner (ordinates).

use ploceus_geom::math::Math;
use ploceus_eval::{Model, PartModel};
use ploceus_geom::{Surface, Vec2, Vec3, v2, v3};
use ploceus_kernel::topo::CoedgeId;
use ploceus_kernel::uvpoly::{FacePoly, face_loops, point_on_face};
use ploceus_kernel::{Body, EdgeId, FaceId, Mesh, MeshParams};
use std::collections::HashMap;
use std::f64::consts::TAU;
use std::process::ExitCode;

// ---------------------------------------------------------------- views

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ViewKind {
    Front,
    Top,
    Right,
    Iso,
}

impl ViewKind {
    /// (right, up, towards the viewer). Third angle: the top view is drawn above the front
    /// view, the right view to its right.
    pub fn basis(self) -> (Vec3, Vec3, Vec3) {
        match self {
            ViewKind::Front => (Vec3::X, Vec3::Z, -Vec3::Y),
            ViewKind::Top => (Vec3::X, Vec3::Y, Vec3::Z),
            ViewKind::Right => (Vec3::Y, Vec3::Z, Vec3::X),
            ViewKind::Iso => {
                let t = v3(1.0, -1.0, 1.0).normalized();
                let r = v3(1.0, 1.0, 0.0).normalized();
                (r, t.cross(r), t)
            }
        }
    }
    fn label(self) -> &'static str {
        match self {
            ViewKind::Front => "FRONT",
            ViewKind::Top => "TOP",
            ViewKind::Right => "RIGHT",
            ViewKind::Iso => "ISOMETRIC",
        }
    }
}

/// A view's lines in its own 2D coordinates (mm, x right, y up).
pub struct Proj {
    pub visible: Vec<Vec<Vec2>>,
    pub hidden: Vec<Vec<Vec2>>,
    /// Visible edges where faces meet smoothly (rims of fillets), for pictorial views.
    pub tangent: Vec<Vec<Vec2>>,
}

/// A body with what the views need precomputed.
pub struct Prep<'a> {
    pub body: &'a Body,
    polys: Vec<FacePoly>,
    mesh: Mesh,
    pub lo: Vec3,
    pub hi: Vec3,
    diag: f64,
    edge_faces: Vec<Vec<usize>>,
    smooth: Vec<bool>,
}

impl<'a> Prep<'a> {
    pub fn new(body: &'a Body) -> Prep<'a> {
        let polys = (0..body.faces.len())
            .map(|i| {
                let f = FaceId(i as u32);
                FacePoly::new(&face_loops(body, f), body.surface_of(f))
            })
            .collect();
        let mesh = ploceus_kernel::tessellate(body, &MeshParams::default());
        let (lo, hi) = body.bounds().unwrap_or_default();
        let diag = (hi - lo).length().max(1e-3);
        let mut edge_faces = vec![Vec::new(); body.edges.len()];
        for (i, c) in body.coedges.iter().enumerate() {
            edge_faces[c.edge.ix()].push(body.face_of_coedge(CoedgeId(i as u32)).ix());
        }
        let smooth = (0..body.edges.len()).map(|e| ploceus_kernel::edge_is_smooth(body, EdgeId(e as u32))).collect();
        Prep { body, polys, mesh, lo, hi, diag, edge_faces, smooth }
    }

    fn surface(&self, f: usize) -> Surface {
        self.body.surface_of(FaceId(f as u32)).clone()
    }

    fn on_face(&self, f: usize, p: Vec3, tol: f64) -> bool {
        point_on_face(&self.surface(f), &self.polys[f], p, tol)
    }

    fn uv_inside(&self, f: usize, uv: Vec2) -> bool {
        let p = &self.polys[f];
        p.contains(uv) || p.boundary_distance(uv) <= 1e-5
    }

    fn normal_at(&self, f: usize, p: Vec3) -> Vec3 {
        let uv = self.surface(f).project(p);
        self.body.face_normal(FaceId(f as u32), uv.x, uv.y)
    }

    fn sample_edge(&self, e: usize, step: f64) -> Vec<Vec3> {
        let ed = &self.body.edges[e];
        let len = ed.curve.length(ed.t0, ed.t1);
        let n = ed.curve.segments_for(ed.t1 - ed.t0, 0.002, 0.05).max((len / step).ceil() as usize).clamp(1, 6000);
        (0..=n).map(|k| ed.curve.eval(ed.t0 + (ed.t1 - ed.t0) * k as f64 / n as f64)).collect()
    }

    /// Where a round face turns away from the viewer (`d` points at the viewer): 3D polylines.
    fn silhouettes(&self, f: usize, d: Vec3) -> Vec<Vec<Vec3>> {
        let s = self.surface(f);
        let linear_v = match s {
            Surface::Plane { .. } => return Vec::new(),
            Surface::Cylinder { frame, .. } => {
                if frame.z.dot(d).abs() > 1.0 - 1e-9 {
                    return Vec::new();
                }
                true
            }
            Surface::Cone { .. } => true,
            _ => false,
        };
        let poly = &self.polys[f];
        let (u0, u1, v0, v1) = (poly.umin, poly.umax, poly.vmin, poly.vmax);
        if !(u1 > u0 && v1 > v0) {
            return Vec::new();
        }
        let nu = (((u1 - u0) / TAU * 144.0).ceil() as usize).clamp(6, 400);
        let nv = if linear_v { (((v1 - v0) / (self.diag / 200.0)).ceil() as usize).clamp(2, 300) } else { (((v1 - v0) / TAU * 144.0).ceil() as usize).clamp(6, 300) };
        let g = |uv: Vec2| s.normal(uv.x, uv.y).dot(d);
        let at = |i: usize, j: usize| v2(u0 + (u1 - u0) * i as f64 / nu as f64, v0 + (v1 - v0) * j as f64 / nv as f64);
        let vals: Vec<f64> = (0..=nv).flat_map(|j| (0..=nu).map(move |i| (i, j))).map(|(i, j)| g(at(i, j))).collect();
        if vals.iter().all(|x| x.abs() < 1e-12) {
            return Vec::new();
        }
        let pos = |i: usize, j: usize| vals[j * (nu + 1) + i] > 0.0;
        let mut memo: HashMap<(usize, usize, u8), Vec2> = HashMap::new();
        let mut cross = |i: usize, j: usize, dir: u8| -> Vec2 {
            *memo.entry((i, j, dir)).or_insert_with(|| {
                let a = at(i, j);
                let b = if dir == 0 { at(i + 1, j) } else { at(i, j + 1) };
                let sa = g(a) > 0.0;
                let (mut lo, mut hi) = (0.0, 1.0);
                for _ in 0..40 {
                    let m = (lo + hi) / 2.0;
                    if (g(a + (b - a) * m) > 0.0) == sa {
                        lo = m;
                    } else {
                        hi = m;
                    }
                }
                a + (b - a) * ((lo + hi) / 2.0)
            })
        };
        let mut segs: Vec<(Vec2, Vec2)> = Vec::new();
        for j in 0..nv {
            for i in 0..nu {
                let c = [pos(i, j), pos(i + 1, j), pos(i + 1, j + 1), pos(i, j + 1)];
                let ek = [(i, j, 0u8), (i + 1, j, 1u8), (i, j + 1, 0u8), (i, j, 1u8)];
                let has = [c[0] != c[1], c[1] != c[2], c[2] != c[3], c[3] != c[0]];
                let idx: Vec<usize> = (0..4).filter(|&k| has[k]).collect();
                let mut seg = |a: usize, b: usize| {
                    let (p, q) = (cross(ek[a].0, ek[a].1, ek[a].2), cross(ek[b].0, ek[b].1, ek[b].2));
                    segs.push((p, q));
                };
                match idx.len() {
                    2 => seg(idx[0], idx[1]),
                    4 => {
                        let centre = g((at(i, j) + at(i + 1, j + 1)) * 0.5) > 0.0;
                        if centre == c[0] {
                            seg(0, 1);
                            seg(2, 3);
                        } else {
                            seg(3, 0);
                            seg(1, 2);
                        }
                    }
                    _ => {}
                }
            }
        }
        // Keep what is on the face, cutting pieces that leave it where they leave.
        let mut out3: Vec<(Vec3, Vec3)> = Vec::new();
        for (a, b) in segs {
            let (ia, ib) = (self.uv_inside(f, a), self.uv_inside(f, b));
            let (a, b) = match (ia, ib) {
                (true, true) => (a, b),
                (false, false) => continue,
                _ => {
                    let (inn, out) = if ia { (a, b) } else { (b, a) };
                    let (mut lo, mut hi) = (0.0, 1.0);
                    for _ in 0..24 {
                        let m = (lo + hi) / 2.0;
                        if self.uv_inside(f, inn + (out - inn) * m) {
                            lo = m;
                        } else {
                            hi = m;
                        }
                    }
                    (inn, inn + (out - inn) * lo)
                }
            };
            let (pa, pb) = (s.eval(a.x, a.y), s.eval(b.x, b.y));
            if pa.distance(pb) > 1e-9 {
                out3.push((pa, pb));
            }
        }
        chain(out3)
    }
}

/// Join segments that share end points into polylines.
fn chain(segs: Vec<(Vec3, Vec3)>) -> Vec<Vec<Vec3>> {
    let key = |p: Vec3| ((p.x * 1e6).round() as i64, (p.y * 1e6).round() as i64, (p.z * 1e6).round() as i64);
    let mut at: HashMap<(i64, i64, i64), Vec<usize>> = HashMap::new();
    for (i, (a, b)) in segs.iter().enumerate() {
        at.entry(key(*a)).or_default().push(i);
        at.entry(key(*b)).or_default().push(i);
    }
    let mut used = vec![false; segs.len()];
    let mut out = Vec::new();
    for i in 0..segs.len() {
        if used[i] {
            continue;
        }
        used[i] = true;
        let mut pl = std::collections::VecDeque::from(vec![segs[i].0, segs[i].1]);
        for forward in [true, false] {
            loop {
                let end = if forward { *pl.back().unwrap() } else { *pl.front().unwrap() };
                let Some(&next) = at.get(&key(end)).and_then(|v| v.iter().find(|&&k| !used[k])) else { break };
                used[next] = true;
                let (a, b) = segs[next];
                let other = if key(a) == key(end) { b } else { a };
                if forward {
                    pl.push_back(other);
                } else {
                    pl.push_front(other);
                }
            }
        }
        out.push(pl.into_iter().collect());
    }
    out
}

/// The tessellated body seen along a view, binned on a grid in the view plane: is anything
/// in front of a point?
struct Occ {
    tris: Vec<[Vec3; 3]>,
    lo: Vec2,
    cell: f64,
    n: usize,
    cells: Vec<Vec<u32>>,
}

impl Occ {
    fn new(mesh: &Mesh, basis: (Vec3, Vec3, Vec3)) -> Occ {
        let (r, u, t) = basis;
        let pts: Vec<Vec3> = mesh.positions.iter().map(|p| v3(p.dot(r), p.dot(u), p.dot(t))).collect();
        let (mut lo, mut hi) = (v2(f64::INFINITY, f64::INFINITY), v2(f64::NEG_INFINITY, f64::NEG_INFINITY));
        for p in &pts {
            lo = v2(lo.x.min(p.x), lo.y.min(p.y));
            hi = v2(hi.x.max(p.x), hi.y.max(p.y));
        }
        let n = 160;
        let cell = ((hi.x - lo.x).max(hi.y - lo.y) / n as f64).max(1e-6) * 1.0001;
        let mut occ = Occ { tris: Vec::new(), lo, cell, n, cells: vec![Vec::new(); n * n] };
        for t in &mesh.triangles {
            let [a, b, c] = t.map(|i| pts[i as usize]);
            let area = (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x);
            if area.abs() < 1e-12 {
                continue;
            }
            let k = occ.tris.len() as u32;
            occ.tris.push([a, b, c]);
            let (i0, j0) = occ.cell_of(v2(a.x.min(b.x).min(c.x), a.y.min(b.y).min(c.y)));
            let (i1, j1) = occ.cell_of(v2(a.x.max(b.x).max(c.x), a.y.max(b.y).max(c.y)));
            for j in j0..=j1 {
                for i in i0..=i1 {
                    occ.cells[j * n + i].push(k);
                }
            }
        }
        occ
    }
    fn cell_of(&self, p: Vec2) -> (usize, usize) {
        let f = |x: f64| ((x / self.cell).floor().max(0.0) as usize).min(self.n - 1);
        (f(p.x - self.lo.x), f(p.y - self.lo.y))
    }
    /// Is q hidden? A point exactly on the line where two faces in front of it meet (in
    /// the view) is inside neither triangle, so it is also hidden if the points just either
    /// side of it (across x or across y) both are.
    fn hidden_robust(&self, q: Vec3, eps: f64, jit: f64) -> bool {
        self.hidden(q, eps)
            || (self.hidden(q + v3(jit, 0.0, 0.0), eps) && self.hidden(q - v3(jit, 0.0, 0.0), eps))
            || (self.hidden(q + v3(0.0, jit, 0.0), eps) && self.hidden(q - v3(0.0, jit, 0.0), eps))
    }
    /// Is something more than `eps` in front of q (view coordinates, z towards the viewer)?
    fn hidden(&self, q: Vec3, eps: f64) -> bool {
        if q.x < self.lo.x || q.y < self.lo.y {
            return false;
        }
        let (i, j) = self.cell_of(v2(q.x, q.y));
        for &k in &self.cells[j * self.n + i] {
            let [a, b, c] = self.tris[k as usize];
            let d = (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x);
            let w0 = ((b.x - q.x) * (c.y - q.y) - (b.y - q.y) * (c.x - q.x)) / d;
            let w1 = ((c.x - q.x) * (a.y - q.y) - (c.y - q.y) * (a.x - q.x)) / d;
            let w2 = 1.0 - w0 - w1;
            if w0 > 1e-7 && w1 > 1e-7 && w2 > 1e-7 && w0 * a.z + w1 * b.z + w2 * c.z > q.z + eps {
                return true;
            }
        }
        false
    }
}

/// Split a polyline into runs of equal state (0: not drawn, 1: visible, 2: hidden); the
/// switch points are found by bisection between the samples.
fn split_runs(pts: &[Vec3], state: &dyn Fn(Vec3) -> u8) -> Vec<(u8, Vec<Vec3>)> {
    let n = pts.len().saturating_sub(1);
    if n == 0 {
        return Vec::new();
    }
    let mids: Vec<Vec3> = (0..n).map(|i| pts[i].lerp(pts[i + 1], 0.5)).collect();
    let st: Vec<u8> = mids.iter().map(|&m| state(m)).collect();
    let mut runs = Vec::new();
    let mut cur = vec![pts[0]];
    for i in 0..n {
        if i + 1 < n && st[i + 1] != st[i] {
            // The switch is on the path mids[i] -> pts[i+1] -> mids[i+1].
            let path = |s: f64| if s < 0.5 { mids[i].lerp(pts[i + 1], s * 2.0) } else { pts[i + 1].lerp(mids[i + 1], s * 2.0 - 1.0) };
            let (mut lo, mut hi) = (0.0, 1.0);
            for _ in 0..14 {
                let m = (lo + hi) / 2.0;
                if state(path(m)) == st[i] {
                    lo = m;
                } else {
                    hi = m;
                }
            }
            let s = (lo + hi) / 2.0;
            let b = path(s);
            if s >= 0.5 {
                cur.push(pts[i + 1]);
                cur.push(b);
                runs.push((st[i], std::mem::replace(&mut cur, vec![b])));
            } else {
                cur.push(b);
                runs.push((st[i], std::mem::replace(&mut cur, vec![b, pts[i + 1]])));
            }
        } else {
            cur.push(pts[i + 1]);
        }
    }
    runs.push((st[n - 1], cur));
    // A closed curve: join the last run to the first.
    if runs.len() > 1 && pts[0].distance(pts[n]) < 1e-9 && runs[0].0 == runs[runs.len() - 1].0 {
        let first = runs.remove(0);
        runs.last_mut().unwrap().1.extend(first.1.into_iter().skip(1));
    }
    runs
}

fn densify(pl: &[Vec3], step: f64) -> Vec<Vec3> {
    let mut out = vec![pl[0]];
    for w in pl.windows(2) {
        let k = ((w[0].distance(w[1]) / step).ceil() as usize).clamp(1, 1000);
        for j in 1..=k {
            out.push(w[0].lerp(w[1], j as f64 / k as f64));
        }
    }
    out
}

fn len2(pl: &[Vec2]) -> f64 {
    pl.windows(2).map(|w| w[0].distance(w[1])).sum()
}

/// Segments already drawn, on a grid, to drop lines drawn twice (a back edge behind a front
/// edge, a hole's rim on the outline).
struct Cover {
    cell: f64,
    tol: f64,
    map: HashMap<(i64, i64), Vec<(Vec2, Vec2)>>,
}

impl Cover {
    fn add(&mut self, pl: &[Vec2]) {
        for w in pl.windows(2) {
            let (a, b) = (w[0], w[1]);
            let c = |x: f64| (x / self.cell).floor() as i64;
            for i in c(a.x.min(b.x) - self.tol)..=c(a.x.max(b.x) + self.tol) {
                for j in c(a.y.min(b.y) - self.tol)..=c(a.y.max(b.y) + self.tol) {
                    self.map.entry((i, j)).or_default().push((a, b));
                }
            }
        }
    }
    fn covered(&self, p: Vec2) -> bool {
        let c = |x: f64| (x / self.cell).floor() as i64;
        self.map.get(&(c(p.x), c(p.y))).is_some_and(|v| v.iter().any(|&(a, b)| seg_dist(p, a, b) <= self.tol))
    }
    /// The parts of `pl` not drawn yet (added to the cover). A line that turns straight back on
    /// itself (a circle seen edge-on) is taken a stretch at a time, so it is drawn once.
    fn take(&mut self, pl: &[Vec2], step: f64) -> Vec<Vec<Vec2>> {
        let mut out = Vec::new();
        let (mut from, mut last) = (0, v2(0.0, 0.0));
        for i in 0..pl.len() - 1 {
            let d = pl[i + 1] - pl[i];
            let l = d.length();
            if l < 1e-9 {
                continue;
            }
            let d = d * (1.0 / l);
            if d.dot(last) < -1.0 + 1e-9 {
                out.extend(self.take_stretch(&pl[from..=i], step));
                from = i;
            }
            last = d;
        }
        out.extend(self.take_stretch(&pl[from..], step));
        out
    }
    fn take_stretch(&mut self, pl: &[Vec2], step: f64) -> Vec<Vec<Vec2>> {
        let mut pts = vec![pl[0]];
        for w in pl.windows(2) {
            let k = ((w[0].distance(w[1]) / step).ceil() as usize).clamp(1, 2000);
            for j in 1..=k {
                pts.push(w[0] + (w[1] - w[0]) * (j as f64 / k as f64));
            }
        }
        let mut out = Vec::new();
        let mut cur: Vec<Vec2> = Vec::new();
        for w in pts.windows(2) {
            let mid = (w[0] + w[1]) * 0.5;
            if self.covered(mid) && self.covered(w[0]) || self.covered(mid) && self.covered(w[1]) {
                if cur.len() > 1 {
                    out.push(std::mem::take(&mut cur));
                }
                cur.clear();
            } else {
                if cur.is_empty() {
                    cur.push(w[0]);
                }
                cur.push(w[1]);
            }
        }
        if cur.len() > 1 {
            out.push(cur);
        }
        out.retain(|r| len2(r) > 3.0 * self.tol);
        for r in &out {
            self.add(r);
        }
        out
    }
}

fn seg_dist(p: Vec2, a: Vec2, b: Vec2) -> f64 {
    let d = b - a;
    let l2 = d.dot(d);
    let t = if l2 > 0.0 { ((p - a).dot(d) / l2).clamp(0.0, 1.0) } else { 0.0 };
    p.distance(a + d * t)
}

/// Douglas–Peucker: drop points within `tol` of the line through their neighbours.
fn simplify(pl: &[Vec2], tol: f64) -> Vec<Vec2> {
    if pl.len() < 3 {
        return pl.to_vec();
    }
    let mut keep = vec![false; pl.len()];
    keep[0] = true;
    keep[pl.len() - 1] = true;
    let mut stack = vec![(0, pl.len() - 1)];
    while let Some((a, b)) = stack.pop() {
        let (mut best, mut bi) = (0.0, 0);
        for i in a + 1..b {
            let d = seg_dist(pl[i], pl[a], pl[b]);
            if d > best {
                best = d;
                bi = i;
            }
        }
        if best > tol {
            keep[bi] = true;
            stack.push((a, bi));
            stack.push((bi, b));
        }
    }
    pl.iter().zip(keep).filter(|(_, k)| *k).map(|(p, _)| *p).collect()
}

/// The part's lines in one view: visible, and (if asked) hidden. Orthographic views leave
/// out edges where faces meet smoothly except on the outline (as drawings do); the
/// isometric view draws them thin, or a filleted rim facing the viewer would vanish.
pub fn project(prep: &Prep, view: ViewKind, with_hidden: bool) -> Proj {
    let with_tangent = view == ViewKind::Iso;
    let basis = view.basis();
    let (r, u, t) = basis;
    let to3 = |p: Vec3| v3(p.dot(r), p.dot(u), p.dot(t));
    let occ = Occ::new(&prep.mesh, basis);
    let eps = 0.02 + 2e-4 * prep.diag;
    let step = prep.diag / 400.0;
    let jit = 2e-4 * prep.diag;
    let classify = |p: Vec3| if occ.hidden_robust(to3(p), eps, jit) { 2u8 } else { 1u8 };
    let mut curves: Vec<(u8, Vec<Vec3>)> = Vec::new();
    for e in 0..prep.body.edges.len() {
        let pts = prep.sample_edge(e, step);
        if prep.smooth[e] {
            // Smooth edges are drawn only where they are on the outline.
            let Some(&f) = prep.edge_faces[e].first() else { continue };
            let st = |p: Vec3| {
                if prep.normal_at(f, p).dot(t).abs() < 0.02 {
                    classify(p)
                } else if with_tangent && classify(p) == 1 {
                    3
                } else {
                    0
                }
            };
            curves.extend(split_runs(&pts, &st));
        } else {
            curves.extend(split_runs(&pts, &classify));
        }
    }
    for f in 0..prep.body.faces.len() {
        for pl in prep.silhouettes(f, t) {
            let pl = densify(&pl, step);
            curves.extend(split_runs(&pl, &classify));
        }
    }
    let to2 = |pl: &[Vec3]| pl.iter().map(|p| v2(p.dot(r), p.dot(u))).collect::<Vec<Vec2>>();
    let mut vis: Vec<Vec<Vec2>> = curves.iter().filter(|c| c.0 == 1).map(|c| to2(&c.1)).collect();
    let mut hid: Vec<Vec<Vec2>> = if with_hidden { curves.iter().filter(|c| c.0 == 2).map(|c| to2(&c.1)).collect() } else { Vec::new() };
    vis.sort_by(|a, b| len2(b).total_cmp(&len2(a)));
    hid.sort_by(|a, b| len2(b).total_cmp(&len2(a)));
    let tol = 1e-4 * prep.diag + 1e-4;
    let mut cover = Cover { cell: prep.diag / 64.0, tol, map: HashMap::new() };
    let simp = (1e-4 * prep.diag).min(0.005);
    let visible: Vec<Vec<Vec2>> = vis.iter().flat_map(|pl| cover.take(pl, step)).map(|pl| simplify(&pl, simp)).collect();
    let hidden: Vec<Vec<Vec2>> = hid.iter().flat_map(|pl| cover.take(pl, step)).map(|pl| simplify(&pl, simp)).collect();
    let mut tan: Vec<Vec<Vec2>> = curves.iter().filter(|c| c.0 == 3).map(|c| to2(&c.1)).collect();
    tan.sort_by(|a, b| len2(b).total_cmp(&len2(a)));
    let tangent: Vec<Vec<Vec2>> = tan.iter().flat_map(|pl| cover.take(pl, step)).map(|pl| simplify(&pl, simp)).collect();
    Proj { visible, hidden, tangent }
}

// ---------------------------------------------------------------- holes and round features

/// Faces on one cylinder/cone axis that touch along it: a hole (bore, countersink,
/// counterbore) or a boss, shaft or turned diameter.
#[derive(Clone, Debug)]
pub struct Round {
    /// The axis: a point on it and its direction (sign fixed so the first non-zero component
    /// is positive); `h0..h1` is the extent along it.
    pub o: Vec3,
    pub dir: Vec3,
    pub h0: f64,
    pub h1: f64,
    pub r_max: f64,
    pub concave: bool,
    /// Fraction of the way round the faces go.
    pub coverage: f64,
    /// Bore diameter (holes: the smallest cylinder; bosses: the largest).
    pub dia: Option<f64>,
    /// Countersink: diameter at the face and included angle (degrees).
    pub csk: Option<(f64, f64)>,
    /// Counterbore: diameter and depth.
    pub cbore: Option<(f64, f64)>,
    /// Is the hole open at its h0 end, at its h1 end?
    pub open: (bool, bool),
    /// From the features that made it: "M3 CLEARANCE", "FLAT 4.7".
    pub notes: Vec<String>,
    /// Its cylinders, one per radius and stretch: radius, h0, h1, fraction of the way round.
    pub cyls: Vec<(f64, f64, f64, f64)>,
    /// Heights where its faces start and end (the steps of a turned part).
    pub breaks: Vec<f64>,
    cbore_h: (f64, f64),
}

impl Round {
    pub fn is_hole(&self) -> bool {
        self.concave && self.dia.is_some() && self.coverage >= 0.55 && (self.open.0 || self.open.1)
    }
    pub fn through(&self) -> bool {
        self.open.0 && self.open.1
    }
    fn centre(&self) -> Vec3 {
        self.o + self.dir * ((self.h0 + self.h1) / 2.0)
    }
    /// Diameters that go all the way round (a turned part's steps): diameter, h0, h1.
    pub fn steps(&self) -> Vec<(f64, f64, f64)> {
        self.cyls.iter().filter(|c| c.3 >= 0.55).map(|c| (2.0 * c.0, c.1, c.2)).collect()
    }
    /// A turned shape: more than one diameter on one axis, outside.
    pub fn turned(&self) -> bool {
        let mut d: Vec<f64> = self.steps().iter().map(|s| s.0).collect();
        d.sort_by(|a, b| a.total_cmp(b));
        d.dedup_by(|a, b| (*a - *b).abs() < 1e-3);
        !self.concave && d.len() >= 2
    }
    /// The callout text, without the count.
    pub fn callout(&self) -> Vec<String> {
        let mut lines = Vec::new();
        let d = self.dia.unwrap_or(2.0 * self.r_max);
        if !self.concave {
            lines.push(format!("Ø{}", num(d)));
            return lines;
        }
        lines.push(if self.through() { format!("Ø{} THRU", num(d)) } else { format!("Ø{} x {} DEEP", num(d), num(self.h1 - self.h0)) });
        if let Some((cd, a)) = self.csk {
            lines.push(format!("CSK Ø{} x {}°", num(cd), num(a.round())));
        }
        if let Some((cd, depth)) = self.cbore {
            lines.push(format!("CBORE Ø{} x {} DEEP", num(cd), num(depth)));
        }
        for n in &self.notes {
            lines.push(n.clone());
        }
        lines
    }
}

fn canonical(d: Vec3) -> Vec3 {
    let d = d.normalized();
    let first = if d.x.abs() > 1e-9 { d.x } else if d.y.abs() > 1e-9 { d.y } else { d.z };
    if first < 0.0 { -d } else { d }
}

struct FaceRec {
    f: usize,
    hlo: f64,
    hhi: f64,
    rlo: f64,
    rhi: f64,
    cone: bool,
    bits: u128,
}

/// Find holes and round features from the faces.
pub fn rounds(prep: &Prep, part: Option<&PartModel>) -> Vec<Round> {
    let b = prep.body;
    let mut groups: Vec<(Vec3, Vec3, bool, Vec<FaceRec>)> = Vec::new();
    for f in 0..b.faces.len() {
        let Some(rp) = ploceus_kernel::round_place(b, &[FaceId(f as u32)]) else { continue };
        let fr = rp.axis;
        let dir = canonical(fr.z);
        let sign = fr.z.dot(dir);
        let base = fr.origin.dot(dir);
        let o = fr.origin - dir * base;
        let (mut hlo, mut hhi, mut rlo, mut rhi) = (base + sign * rp.h0, base + sign * rp.h1, rp.radius_at(rp.h0), rp.radius_at(rp.h1));
        if hlo > hhi {
            std::mem::swap(&mut hlo, &mut hhi);
            std::mem::swap(&mut rlo, &mut rhi);
        }
        let refx = dir.any_perpendicular().normalized();
        let refy = dir.cross(refx);
        let hm = (rp.h0 + rp.h1) / 2.0;
        let (c, rm) = (fr.origin + fr.z * hm, rp.radius_at(hm));
        let mut bits = 0u128;
        for k in 0..72 {
            let a = (k as f64 + 0.5) * TAU / 72.0;
            let p = c + (refx * a.dcos() + refy * a.dsin()) * rm;
            if prep.on_face(f, p, 1e-5 + 1e-6 * rm) {
                bits |= 1 << k;
            }
        }
        let rec = FaceRec { f, hlo, hhi, rlo, rhi, cone: rp.slope.abs() > 1e-9, bits };
        match groups.iter_mut().find(|g| g.0.dot(dir) > 1.0 - 1e-9 && g.1.distance(o) < 1e-4 && g.2 == rp.convex) {
            Some(g) => g.3.push(rec),
            None => groups.push((dir, o, rp.convex, vec![rec])),
        }
    }
    let mut out = Vec::new();
    for (dir, o, convex, mut recs) in groups {
        recs.sort_by(|a, b| a.hlo.total_cmp(&b.hlo));
        let mut clusters: Vec<Vec<FaceRec>> = Vec::new();
        for r in recs {
            match clusters.last_mut() {
                Some(c) if r.hlo <= c.iter().map(|x| x.hhi).fold(f64::NEG_INFINITY, f64::max) + 1e-4 => c.push(r),
                _ => clusters.push(vec![r]),
            }
        }
        for c in clusters {
            let h0 = c.iter().map(|r| r.hlo).fold(f64::INFINITY, f64::min);
            let h1 = c.iter().map(|r| r.hhi).fold(f64::NEG_INFINITY, f64::max);
            // One entry per radius and stretch: how far round each goes, on its own.
            let mut cyls: Vec<(f64, f64, f64, u128)> = Vec::new();
            for r in c.iter().filter(|r| !r.cone) {
                match cyls.iter_mut().find(|x| (x.0 - r.rlo).abs() < 1e-4 && r.hlo <= x.2 + 1e-4 && r.hhi >= x.1 - 1e-4) {
                    Some(x) => {
                        x.1 = x.1.min(r.hlo);
                        x.2 = x.2.max(r.hhi);
                        x.3 |= r.bits;
                    }
                    None => cyls.push((r.rlo, r.hlo, r.hhi, r.bits)),
                }
            }
            let cov = |bits: u128| bits.count_ones() as f64 / 72.0;
            let cones: Vec<(f64, f64)> = c.iter().filter(|r| r.cone).map(|r| (r.rlo.max(r.rhi), cov(r.bits))).collect();
            let coverage = cyls.iter().map(|x| cov(x.3)).chain(cones.iter().map(|x| x.1)).fold(0.0, f64::max);
            let r_max = cyls.iter().map(|x| (x.0, cov(x.3))).chain(cones.iter().copied()).filter(|x| x.1 >= 0.45).map(|x| x.0).fold(0.0, f64::max);
            let r_max = if r_max > 0.0 { r_max } else { c.iter().map(|r| r.rlo.max(r.rhi)).fold(0.0, f64::max) };
            let mut breaks: Vec<f64> = c.iter().flat_map(|r| [r.hlo, r.hhi]).collect();
            breaks.sort_by(|a, b| a.total_cmp(b));
            breaks.dedup_by(|a, b| (*a - *b).abs() < 1e-3);
            let mut round = Round {
                o,
                dir,
                h0,
                h1,
                r_max,
                concave: !convex,
                coverage,
                dia: None,
                csk: None,
                cbore: None,
                open: (false, false),
                notes: Vec::new(),
                cyls: cyls.iter().map(|x| (x.0, x.1, x.2, cov(x.3))).collect(),
                breaks,
                cbore_h: (0.0, 0.0),
            };
            let full: Vec<&(f64, f64, f64, u128)> = cyls.iter().filter(|x| cov(x.3) >= 0.55).collect();
            if convex {
                if let Some(x) = full.iter().max_by(|a, b| a.0.total_cmp(&b.0)) {
                    round.dia = Some(2.0 * x.0);
                    round.coverage = cov(x.3);
                }
            } else if let Some(bore) = full.iter().min_by(|a, b| a.0.total_cmp(&b.0)) {
                let rb = bore.0;
                round.dia = Some(2.0 * rb);
                round.coverage = cov(bore.3);
                for r in c.iter().filter(|r| r.cone) {
                    let (small, big) = (r.rlo.min(r.rhi), r.rlo.max(r.rhi));
                    // A screw head's seat: wider than the bore, but not a funnel.
                    if (small - rb).abs() < 0.02 && big > rb + 0.05 && big < 2.6 * rb {
                        let angle = 2.0 * ((big - small) / (r.hhi - r.hlo)).datan().to_degrees();
                        round.csk = Some((2.0 * big, angle));
                    }
                }
                if let Some(cb) = cyls.iter().filter(|x| x.0 > rb + 0.05 && x.0 < 2.6 * rb && cov(x.3) >= 0.45).max_by(|a, b| a.0.total_cmp(&b.0)) {
                    round.cbore = Some((2.0 * cb.0, cb.2 - cb.1));
                    round.cbore_h = (cb.1, cb.2);
                }
                // Open or closed at each end: look along the axis from the middle of the bore.
                let hm = (bore.1 + bore.2) / 2.0;
                let p = o + dir * hm;
                let up = ploceus_kernel::ray_hits(b, p, dir);
                let down = ploceus_kernel::ray_hits(b, p, -dir);
                round.open = (down.first().is_none_or(|h| h.0 > hm - h0 + 1e-3), up.first().is_none_or(|h| h.0 > h1 - hm + 1e-3));
                // Notes from the feature that cut it.
                if let Some(part) = part {
                    let mut feats: Vec<&str> = c.iter().map(|r| b.faces[r.f].tag.feature.as_str()).collect();
                    feats.dedup();
                    for fname in feats {
                        let Some(fr) = part.features.iter().find(|x| x.name == fname) else { continue };
                        round.notes.extend(feature_notes(&fr.summary));
                    }
                    round.notes.dedup();
                }
            }
            out.push(round);
        }
    }
    // A wider bore with a post standing in it is a ring groove, not a counterbore.
    for i in 0..out.len() {
        let Some((cd, _)) = out[i].cbore else { continue };
        let rb = out[i].dia.unwrap_or(0.0) / 2.0;
        let (a, z) = out[i].cbore_h;
        let post = out.iter().any(|q| {
            !q.concave && q.dir.dot(out[i].dir) > 1.0 - 1e-9 && q.o.distance(out[i].o) < 1e-4 && q.cyls.iter().any(|c| c.0 > rb && c.0 < cd / 2.0 && c.1 < z - 1e-4 && c.2 > a + 1e-4)
        });
        if post {
            out[i].cbore = None;
        }
    }
    out
}

/// "hole d1.6 (M2 tap) on posts.top x4" -> ["(M2 TAP)"]; "hole d6.2 flat 4.7 (…)" -> ["FLAT 4.7"].
fn feature_notes(summary: &str) -> Vec<String> {
    let mut out = Vec::new();
    if !summary.starts_with("hole") {
        return out;
    }
    if let Some(i) = summary.find(" flat ") {
        let n: String = summary[i + 6..].chars().take_while(|c| c.is_ascii_digit() || *c == '.').collect();
        if !n.is_empty() {
            out.push(format!("FLAT {n} ACROSS"));
        }
    }
    if let Some(i) = summary.find("(M")
        && let Some(j) = summary[i..].find(')')
    {
        let inner = &summary[i + 1..i + j];
        let inner = inner.split(", d").next().unwrap_or(inner);
        let inner = match inner.find(" d") {
            Some(k) if inner[k + 2..].starts_with(|c: char| c.is_ascii_digit()) => &inner[..k],
            _ => inner,
        };
        out.push(format!("({})", inner.to_uppercase()));
    }
    out
}

// ---------------------------------------------------------------- the sheet

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pen {
    Visible,
    Hidden,
    Centre,
    Thin,
    Frame,
    Iso,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Anchor {
    Start,
    Middle,
    End,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextKind {
    /// A dimension value (overall size or hole position).
    Dim,
    /// A hole or diameter callout.
    Callout,
    /// Title block, labels, notes.
    Label,
}

#[derive(Clone, Debug)]
pub enum Item {
    Line { pts: Vec<(f64, f64)>, pen: Pen },
    Arrow { tip: (f64, f64), dir: (f64, f64) },
    Text { x: f64, y: f64, s: String, size: f64, anchor: Anchor, vertical: bool, bold: bool, kind: TextKind },
}

/// A drawing sheet in paper millimetres, y down.
pub struct Doc {
    pub w: f64,
    pub h: f64,
    pub items: Vec<Item>,
    /// "2:1" etc.
    pub scale: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sheet {
    A4,
    A3,
}

impl Sheet {
    fn size(self) -> (f64, f64) {
        match self {
            Sheet::A4 => (297.0, 210.0),
            Sheet::A3 => (420.0, 297.0),
        }
    }
    fn name(self) -> &'static str {
        match self {
            Sheet::A4 => "A4",
            Sheet::A3 => "A3",
        }
    }
}

pub struct Options {
    pub sheet: Sheet,
    pub date: String,
    /// Page number and count, for "SHEET 1 / 2".
    pub page: (usize, usize),
}

#[derive(Clone, Copy, Debug)]
struct Rect {
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
}

impl Rect {
    fn hits(&self, o: &Rect) -> bool {
        self.x0 < o.x1 && o.x0 < self.x1 && self.y0 < o.y1 && o.y0 < self.y1
    }
    fn grow(&self, m: f64) -> Rect {
        Rect { x0: self.x0 - m, y0: self.y0 - m, x1: self.x1 + m, y1: self.y1 + m }
    }
    fn inside(&self, o: &Rect) -> bool {
        self.x0 >= o.x0 && self.y0 >= o.y0 && self.x1 <= o.x1 && self.y1 <= o.y1
    }
    fn contains(&self, p: (f64, f64)) -> bool {
        p.0 > self.x0 && p.0 < self.x1 && p.1 > self.y0 && p.1 < self.y1
    }
}

const DIM: f64 = 3.0; // dimension text height, mm
const CHAR_W: f64 = 0.6; // average glyph advance, in text heights

fn text_w(s: &str, size: f64) -> f64 {
    s.chars().count() as f64 * size * CHAR_W
}

struct Builder {
    items: Vec<Item>,
    /// Text and dimension lines already placed (callouts keep clear of them).
    taken: Vec<Rect>,
    /// Where the views and their ordinate bands are (callout text keeps clear; leaders may cross).
    views: Vec<Rect>,
    region: Rect,
}

impl Builder {
    fn line(&mut self, pts: Vec<(f64, f64)>, pen: Pen) {
        if pts.len() > 1 {
            self.items.push(Item::Line { pts, pen });
        }
    }
    fn arrow(&mut self, tip: (f64, f64), dir: (f64, f64)) {
        self.items.push(Item::Arrow { tip, dir });
    }
    fn text_rect(x: f64, y: f64, s: &str, size: f64, anchor: Anchor, vertical: bool) -> Rect {
        let w = text_w(s, size);
        let a = match anchor {
            Anchor::Start => 0.0,
            Anchor::Middle => 0.5,
            Anchor::End => 1.0,
        };
        if vertical {
            // Rotated -90: runs up the page from y, glyphs to the left of x.
            Rect { x0: x - size * 0.8, y0: y - w * (1.0 - a), x1: x + size * 0.2, y1: y + w * a }
        } else {
            Rect { x0: x - w * a, y0: y - size * 0.8, x1: x + w * (1.0 - a), y1: y + size * 0.2 }
        }
    }
    #[allow(clippy::too_many_arguments)]
    fn text(&mut self, x: f64, y: f64, s: &str, size: f64, anchor: Anchor, vertical: bool, kind: TextKind) {
        let r = Builder::text_rect(x, y, s, size, anchor, vertical);
        self.taken.push(r);
        self.items.push(Item::Text { x, y, s: s.to_string(), size, anchor, vertical, bold: false, kind });
    }
    fn label(&mut self, x: f64, y: f64, s: &str, size: f64, anchor: Anchor, bold: bool) {
        self.items.push(Item::Text { x, y, s: s.to_string(), size, anchor, vertical: false, bold, kind: TextKind::Label });
    }

    /// Horizontal dimension between xa and xb (paper), measured at y_from, drawn at y_dim.
    /// With `y_from == y_dim` the dimension is drawn across the part, without extension lines.
    fn hdim(&mut self, xa: f64, xb: f64, y_from: f64, y_dim: f64, label: &str) {
        let sg = (y_dim - y_from).signum();
        if y_from != y_dim {
            for x in [xa, xb] {
                self.line(vec![(x, y_from + sg * 1.0), (x, y_dim + sg * 1.5)], Pen::Thin);
            }
        }
        let tw = text_w(label, DIM);
        if xb - xa > 7.0 {
            self.line(vec![(xa, y_dim), (xb, y_dim)], Pen::Thin);
            self.arrow((xa, y_dim), (-1.0, 0.0));
            self.arrow((xb, y_dim), (1.0, 0.0));
        } else {
            self.line(vec![(xa - 5.0, y_dim), (xb + 5.0, y_dim)], Pen::Thin);
            self.arrow((xa, y_dim), (1.0, 0.0));
            self.arrow((xb, y_dim), (-1.0, 0.0));
        }
        if tw + 2.0 < xb - xa {
            self.text((xa + xb) / 2.0, y_dim - 0.8, label, DIM, Anchor::Middle, false, TextKind::Dim);
        } else {
            self.text(xb + 5.8, y_dim + DIM * 0.35, label, DIM, Anchor::Start, false, TextKind::Dim);
        }
        self.taken.push(Rect { x0: xa.min(xb) - 1.0, y0: y_dim - 0.6, x1: xa.max(xb) + 1.0, y1: y_dim + 0.6 });
    }

    /// Vertical dimension between ya and yb (paper, ya < yb), measured at x_from, drawn at x_dim.
    fn vdim(&mut self, ya: f64, yb: f64, x_from: f64, x_dim: f64, label: &str) {
        let sg = (x_dim - x_from).signum();
        if x_from != x_dim {
            for y in [ya, yb] {
                self.line(vec![(x_from + sg * 1.0, y), (x_dim + sg * 1.5, y)], Pen::Thin);
            }
        }
        let tw = text_w(label, DIM);
        if yb - ya > 7.0 {
            self.line(vec![(x_dim, ya), (x_dim, yb)], Pen::Thin);
            self.arrow((x_dim, ya), (0.0, -1.0));
            self.arrow((x_dim, yb), (0.0, 1.0));
        } else {
            self.line(vec![(x_dim, ya - 5.0), (x_dim, yb + 5.0)], Pen::Thin);
            self.arrow((x_dim, ya), (0.0, 1.0));
            self.arrow((x_dim, yb), (0.0, -1.0));
        }
        if tw + 2.0 < yb - ya {
            self.text(x_dim - 0.8, (ya + yb) / 2.0, label, DIM, Anchor::Middle, true, TextKind::Dim);
        } else {
            self.text(x_dim - 0.8, ya - 5.8, label, DIM, Anchor::Start, true, TextKind::Dim);
        }
        self.taken.push(Rect { x0: x_dim - 0.6, y0: ya - 1.0, x1: x_dim + 0.6, y1: yb + 1.0 });
    }

    /// A leader from a circle (centre c, radius rp on paper) to a block of text placed where
    /// it is clear of other text and of the views. False if there is no room.
    fn callout(&mut self, c: (f64, f64), rp: f64, lines: &[String], away: (f64, f64)) -> bool {
        let size = DIM;
        let lh = size * 1.3;
        let bw = lines.iter().map(|l| text_w(l, size)).fold(0.0, f64::max);
        let bh = lines.len() as f64 * lh;
        let mut cands: Vec<(f64, (f64, f64), f64)> = Vec::new();
        for k in 0..16 {
            let a = k as f64 * TAU / 16.0;
            let d = (a.dcos(), -a.dsin());
            let dot = d.0 * away.0 + d.1 * away.1;
            for step in 0..22 {
                let l = 5.0 + step as f64 * 4.0;
                let mut cost = l + 14.0 * (1.0 - dot);
                if d.0.abs() < 0.3 {
                    cost += 10.0;
                }
                cands.push((cost, d, l));
            }
        }
        cands.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (_, d, l) in cands {
            let s = (c.0 + d.0 * rp, c.1 + d.1 * rp);
            let e = (c.0 + d.0 * (rp + l), c.1 + d.1 * (rp + l));
            let right = d.0 >= -1e-9;
            let sh = if right { (e.0 + 3.0, e.1) } else { (e.0 - 3.0, e.1) };
            let tx = if right { sh.0 + 0.8 } else { sh.0 - 0.8 - bw };
            let (anchor, ax) = if right { (Anchor::Start, tx) } else { (Anchor::End, tx + bw) };
            let rect = Rect { x0: tx, y0: e.1 - bh / 2.0, x1: tx + bw, y1: e.1 + bh / 2.0 };
            if !rect.inside(&self.region) || self.taken.iter().any(|t| t.hits(&rect.grow(0.8))) || self.views.iter().any(|v| v.hits(&rect.grow(1.0))) {
                continue;
            }
            if self.views.iter().any(|v| v.grow(0.5).contains(e)) {
                continue;
            }
            // The leader must not run through other text.
            let n = ((l / 0.4).ceil() as usize).max(2);
            let crosses = (0..=n).any(|i| {
                let t = i as f64 / n as f64;
                let p = (s.0 + (e.0 - s.0) * t, s.1 + (e.1 - s.1) * t);
                self.taken.iter().any(|r| r.contains(p))
            });
            if crosses {
                continue;
            }
            self.line(vec![s, e, sh], Pen::Thin);
            self.arrow(s, (-d.0, -d.1));
            for (i, line) in lines.iter().enumerate() {
                let y = rect.y0 + i as f64 * lh + size * 0.95;
                self.items.push(Item::Text { x: ax, y, s: line.clone(), size, anchor, vertical: false, bold: false, kind: TextKind::Callout });
            }
            self.taken.push(rect);
            // The leader, so later text keeps off it.
            for i in 0..=n {
                let t = i as f64 / n as f64;
                let p = (s.0 + (e.0 - s.0) * t, s.1 + (e.1 - s.1) * t);
                self.taken.push(Rect { x0: p.0 - 0.4, y0: p.1 - 0.4, x1: p.0 + 0.4, y1: p.1 + 0.4 });
            }
            self.taken.push(Rect { x0: e.0.min(sh.0), y0: e.1 - 0.4, x1: e.0.max(sh.0), y1: e.1 + 0.4 });
            return true;
        }
        false
    }
}

/// Spread labels wanted at `want` (sorted) so they are at least `gap` apart, moving each as
/// little as possible.
fn spread(want: &[f64], gap: f64) -> Vec<f64> {
    // Blocks of labels that touch: (first index, count, position of the first).
    let mut blocks: Vec<(usize, usize, f64)> = Vec::new();
    for (i, &w) in want.iter().enumerate() {
        blocks.push((i, 1, w));
        while blocks.len() > 1 {
            let (b, a) = (blocks[blocks.len() - 1], blocks[blocks.len() - 2]);
            if a.2 + a.1 as f64 * gap <= b.2 {
                break;
            }
            blocks.pop();
            blocks.pop();
            let (first, count) = (a.0, a.1 + b.1);
            let mean = (first..first + count).map(|k| want[k] - (k - first) as f64 * gap).sum::<f64>() / count as f64;
            blocks.push((first, count, mean));
        }
    }
    let mut out = vec![0.0; want.len()];
    for (first, count, p) in blocks {
        for k in 0..count {
            out[first + k] = p + k as f64 * gap;
        }
    }
    out
}

const SCALES: [(f64, &str); 13] = [
    (10.0, "10:1"),
    (5.0, "5:1"),
    (2.0, "2:1"),
    (1.0, "1:1"),
    (0.5, "1:2"),
    (0.2, "1:5"),
    (0.1, "1:10"),
    (0.05, "1:20"),
    (0.02, "1:50"),
    (0.01, "1:100"),
    (0.005, "1:200"),
    (0.002, "1:500"),
    (0.001, "1:1000"),
];

fn pick_scale(max: f64) -> (f64, &'static str) {
    SCALES.iter().copied().find(|s| s.0 <= max + 1e-9).unwrap_or(SCALES[SCALES.len() - 1])
}

pub fn num(x: f64) -> String {
    let r = (x * 100.0).round() / 100.0;
    let s = format!("{r:.2}");
    let s = s.trim_end_matches('0').trim_end_matches('.').to_string();
    if s == "-0" { "0".into() } else { s }
}

fn mass_text(g: f64) -> String {
    if g >= 1000.0 {
        format!("{:.3} kg", g / 1000.0)
    } else if g >= 100.0 {
        format!("{:.0} g", g)
    } else if g >= 10.0 {
        format!("{:.1} g", g)
    } else {
        format!("{:.2} g", g)
    }
}

/// One ortho view placed on the sheet.
struct Placed {
    kind: ViewKind,
    proj: Proj,
    /// Model extents in the view's own 2D coordinates.
    h0: f64,
    h1: f64,
    v0: f64,
    v1: f64,
    /// Paper position of (h0, v1): the view's top-left corner.
    x0: f64,
    y0: f64,
    s: f64,
}

impl Placed {
    fn p(&self, h: f64, v: f64) -> (f64, f64) {
        (self.x0 + self.s * (h - self.h0), self.y0 + self.s * (self.v1 - v))
    }
    fn rect(&self) -> Rect {
        Rect { x0: self.x0, y0: self.y0, x1: self.x0 + self.s * (self.h1 - self.h0), y1: self.y0 + self.s * (self.v1 - self.v0) }
    }
}

/// Bands of room each view needs around it for its dimensions (paper mm): left, right, top, bottom.
struct Bands {
    l: f64,
    r: f64,
    t: f64,
    b: f64,
}

/// The drawing of one part.
pub fn drawing(model: &Model, part: &PartModel, opts: &Options) -> Option<Doc> {
    let body = part.body.as_ref()?;
    let prep = Prep::new(body);
    let (lo, hi) = (prep.lo, prep.hi);
    let size = hi - lo;
    let rounds = rounds(&prep, Some(part));
    let (sw, sh) = opts.sheet.size();
    let frame = Rect { x0: 10.0, y0: 10.0, x1: sw - 10.0, y1: sh - 10.0 };
    let tb_h = 28.0;
    let tb_w = 170.0;
    let region = Rect { x0: frame.x0 + 3.0, y0: frame.y0 + 3.0, x1: frame.x1 - 3.0, y1: frame.y1 - tb_h - 3.0 };

    let kinds = [ViewKind::Front, ViewKind::Top, ViewKind::Right];
    // Holes and their positions, per view (the view that sees them as circles).
    let sees = |k: ViewKind, r: &Round| k.basis().2.dot(r.dir).abs() > 1.0 - 1e-6;
    let extents = |k: ViewKind| {
        let (r, u, _) = k.basis();
        let corners = [lo, hi, v3(lo.x, lo.y, hi.z), v3(lo.x, hi.y, lo.z), v3(hi.x, lo.y, lo.z), v3(hi.x, hi.y, lo.z), v3(hi.x, lo.y, hi.z), v3(lo.x, hi.y, hi.z)];
        let hs = corners.iter().map(|c| c.dot(r));
        let vs = corners.iter().map(|c| c.dot(u));
        (hs.clone().fold(f64::INFINITY, f64::min), hs.fold(f64::NEG_INFINITY, f64::max), vs.clone().fold(f64::INFINITY, f64::min), vs.fold(f64::NEG_INFINITY, f64::max))
    };
    // Turned parts (several diameters on the main axis): diameters across the view that
    // shows the axis, and the steps' heights as ordinates there.
    let along = |rd: &Round| (size.x * rd.dir.x).abs() + (size.y * rd.dir.y).abs() + (size.z * rd.dir.z).abs();
    let turned: Vec<(usize, ViewKind)> = rounds
        .iter()
        .enumerate()
        .filter(|(_, rd)| rd.turned() && rd.h1 - rd.h0 >= 0.5 * along(rd))
        .filter_map(|(i, rd)| kinds.iter().find(|k| k.basis().2.dot(rd.dir).abs() < 1e-6).map(|&k| (i, k)))
        .collect();
    // Ordinate positions of hole centres (relative to the view's lower-left), per view.
    let ordinates = |k: ViewKind| -> (Vec<f64>, Vec<f64>) {
        let (r, u, _) = k.basis();
        let (h0, _, v0, _) = extents(k);
        let mut hs = vec![0.0];
        let mut vs = vec![0.0];
        for rd in rounds.iter().filter(|rd| rd.is_hole() && sees(k, rd)) {
            let c = rd.centre();
            hs.push(c.dot(r) - h0);
            vs.push(c.dot(u) - v0);
        }
        for &(i, tk) in &turned {
            if tk != k {
                continue;
            }
            let rd = &rounds[i];
            for &hb in &rd.breaks {
                let q = rd.o + rd.dir * hb;
                if rd.dir.dot(r).abs() > 0.5 {
                    hs.push(q.dot(r) - h0);
                } else {
                    vs.push(q.dot(u) - v0);
                }
            }
        }
        let dedup = |mut x: Vec<f64>| {
            x.sort_by(|a, b| a.total_cmp(b));
            x.dedup_by(|a, b| (*a - *b).abs() < 0.005);
            x
        };
        let (hs, vs) = (dedup(hs), dedup(vs));
        let keep = |x: Vec<f64>| if x.len() < 2 { Vec::new() } else { x };
        (keep(hs), keep(vs))
    };
    let bands: Vec<Bands> = kinds
        .iter()
        .map(|&k| {
            let (hs, vs) = ordinates(k);
            let wmax = |x: &[f64]| x.iter().map(|v| text_w(&num(*v), DIM)).fold(0.0, f64::max);
            Bands { l: 13.0, r: if vs.is_empty() { 4.0 } else { 8.0 + wmax(&vs) }, t: if hs.is_empty() { 4.0 } else { 8.0 + wmax(&hs) }, b: 18.0 }
        })
        .collect();
    let (bf, bt, br) = (&bands[0], &bands[1], &bands[2]);
    let (w, d, h) = (size.x.max(1e-3), size.y.max(1e-3), size.z.max(1e-3));
    let gap = 4.0;
    let c0l = bf.l.max(bt.l);
    let c0r = bf.r.max(bt.r);
    let r1t = bf.t.max(br.t);
    let r1b = bf.b.max(br.b);
    let fixed_w = c0l + c0r + br.l + br.r + gap;
    let fixed_h = bt.t + bt.b + r1t + r1b + gap;
    let aw = region.x1 - region.x0;
    let ah = region.y1 - region.y0;
    let smax = ((aw - fixed_w) / (w + d)).min((ah - fixed_h) / (d + h)).max(1e-4);
    let (s, scale_txt) = pick_scale(smax);
    let total_w = fixed_w + s * (w + d);
    let total_h = fixed_h + s * (d + h);
    let sx = region.x0 + ((aw - total_w) / 2.0).max(0.0) * 0.6;
    let sy = region.y0 + ((ah - total_h) / 2.0).max(0.0);
    let x_c0 = sx + c0l;
    let x_c1 = x_c0 + s * w + c0r + gap + br.l;
    let y_r0 = sy + bt.t;
    let y_r1 = y_r0 + s * d + bt.b + gap + r1t;
    let mut placed: Vec<Placed> = Vec::new();
    for (k, (x0, y0)) in kinds.iter().zip([(x_c0, y_r1), (x_c0, y_r0), (x_c1, y_r1)]) {
        let (h0, h1, v0, v1) = extents(*k);
        placed.push(Placed { kind: *k, proj: project(&prep, *k, true), h0, h1, v0, v1, x0, y0, s });
    }

    let mut b = Builder { items: Vec::new(), taken: Vec::new(), views: placed.iter().map(|p| p.rect()).collect(), region };

    // Border and title block.
    b.line(vec![(frame.x0, frame.y0), (frame.x1, frame.y0), (frame.x1, frame.y1), (frame.x0, frame.y1), (frame.x0, frame.y0)], Pen::Frame);
    let tb = Rect { x0: frame.x1 - tb_w, y0: frame.y1 - tb_h, x1: frame.x1, y1: frame.y1 };
    title_block(&mut b, tb, model, part, opts, scale_txt);
    b.taken.push(tb);

    // Views: hidden lines, centre lines, visible lines.
    let ppl = |p: &Placed, pl: &[Vec2]| pl.iter().map(|q| p.p(q.x, q.y)).collect::<Vec<_>>();
    for p in &placed {
        for pl in &p.proj.hidden {
            let pts = ppl(p, pl);
            b.line(pts, Pen::Hidden);
        }
    }
    for p in &placed {
        centre_lines(&mut b, p, &rounds);
    }
    for p in &placed {
        for pl in &p.proj.visible {
            let pts = ppl(p, pl);
            b.line(pts, Pen::Visible);
        }
    }

    // Overall dimensions and hole positions.
    for (p, bd) in placed.iter().zip(&bands) {
        let r = p.rect();
        b.hdim(r.x0, r.x1, r.y1, r.y1 + 8.0, &num(p.h1 - p.h0));
        b.vdim(r.y0, r.y1, r.x0, r.x0 - 8.0, &num(p.v1 - p.v0));
        b.label((r.x0 + r.x1) / 2.0, r.y1 + 15.5, p.kind.label(), 2.5, Anchor::Middle, false);
        let (hs, vs) = ordinates(p.kind);
        let wmax = |x: &[f64]| x.iter().map(|v| text_w(&num(*v), DIM)).fold(0.0, f64::max);
        if !hs.is_empty() {
            b.views.push(Rect { x0: r.x0 - 2.0, y0: r.y0 - 7.0 - wmax(&hs), x1: r.x1 + 2.0, y1: r.y0 });
        }
        if !vs.is_empty() {
            b.views.push(Rect { x0: r.x1, y0: r.y0 - 2.0, x1: r.x1 + 7.0 + wmax(&vs), y1: r.y1 + 2.0 });
        }
        if !hs.is_empty() {
            let want: Vec<f64> = hs.iter().map(|x| r.x0 + x * p.s).collect();
            let at = spread(&want, DIM + 1.2);
            for ((x, xt), v) in want.iter().zip(&at).zip(&hs) {
                b.line(vec![(*x, r.y0 - 1.0), (*x, r.y0 - 3.0), (*xt, r.y0 - 5.0)], Pen::Thin);
                b.text(xt + DIM * 0.35, r.y0 - 6.0, &num(*v), DIM, Anchor::Start, true, TextKind::Dim);
            }
            let _ = bd;
        }
        if !vs.is_empty() {
            // Up the page is +v: spread in -y.
            let want: Vec<f64> = vs.iter().map(|v| -(r.y1 - v * p.s)).collect();
            let at = spread(&want, DIM + 1.2);
            for ((y, yt), v) in want.iter().zip(&at).zip(&vs) {
                let (y, yt) = (-y, -yt);
                b.line(vec![(r.x1 + 1.0, y), (r.x1 + 3.0, y), (r.x1 + 5.0, yt)], Pen::Thin);
                b.text(r.x1 + 6.0, yt + DIM * 0.35, &num(*v), DIM, Anchor::Start, false, TextKind::Dim);
            }
        }
    }

    for &(i, k) in &turned {
        let rd = &rounds[i];
        let p = placed.iter().find(|p| p.kind == k).unwrap();
        let (r, u, _) = k.basis();
        let up_page = rd.dir.dot(u).abs() > 0.5;
        let across = if up_page { r } else { u };
        for (dia, a, z) in rd.steps() {
            if (z - a) * p.s < DIM + 3.0 {
                continue;
            }
            let c = rd.o + rd.dir * ((a + z) / 2.0);
            let (p1, p2) = (c - across * (dia / 2.0), c + across * (dia / 2.0));
            let (q1, q2) = (p.p(p1.dot(r), p1.dot(u)), p.p(p2.dot(r), p2.dot(u)));
            let label = format!("Ø{}", num(dia));
            if up_page {
                b.hdim(q1.0.min(q2.0), q1.0.max(q2.0), q1.1, q1.1, &label);
            } else {
                b.vdim(q1.1.min(q2.1), q1.1.max(q2.1), q1.0, q1.0, &label);
            }
        }
    }

    // Isometric view, top right.
    let iso_cell = Rect { x0: x_c1 - br.l + 2.0, y0: region.y0, x1: region.x1, y1: y_r1 - r1t - 2.0 };
    let iso = project(&prep, ViewKind::Iso, false);
    let (ir, iu, _) = ViewKind::Iso.basis();
    let (mut ih0, mut ih1, mut iv0, mut iv1) = (f64::INFINITY, f64::NEG_INFINITY, f64::INFINITY, f64::NEG_INFINITY);
    for q in &prep.mesh.positions {
        let (hq, vq) = (q.dot(ir), q.dot(iu));
        ih0 = ih0.min(hq);
        ih1 = ih1.max(hq);
        iv0 = iv0.min(vq);
        iv1 = iv1.max(vq);
    }
    let cw = iso_cell.x1 - iso_cell.x0 - 6.0;
    let ch = iso_cell.y1 - iso_cell.y0 - 10.0;
    if cw > 10.0 && ch > 10.0 {
        let (si, si_txt) = pick_scale(s.min(cw / (ih1 - ih0).max(1e-3)).min(ch / (iv1 - iv0).max(1e-3)));
        let cx = (iso_cell.x0 + iso_cell.x1) / 2.0;
        let cy = (iso_cell.y0 + iso_cell.y1 - 6.0) / 2.0;
        let (mh, mv) = ((ih0 + ih1) / 2.0, (iv0 + iv1) / 2.0);
        for pl in &iso.tangent {
            let pts = pl.iter().map(|q| (cx + si * (q.x - mh), cy - si * (q.y - mv))).collect();
            b.line(pts, Pen::Thin);
        }
        for pl in &iso.visible {
            let pts = pl.iter().map(|q| (cx + si * (q.x - mh), cy - si * (q.y - mv))).collect();
            b.line(pts, Pen::Iso);
        }
        let label = if si_txt == scale_txt { "ISOMETRIC".to_string() } else { format!("ISOMETRIC ({si_txt})") };
        let ly = cy + si * (iv1 - iv0) / 2.0 + 5.0;
        b.label(cx, ly, &label, 2.5, Anchor::Middle, false);
        b.views.push(Rect { x0: cx - si * (ih1 - ih0) / 2.0, y0: cy - si * (iv1 - iv0) / 2.0, x1: cx + si * (ih1 - ih0) / 2.0, y1: ly + 1.0 });
    }

    // Hole and diameter callouts, in the view that sees them as circles.
    let mut notes: Vec<String> = Vec::new();
    for p in &placed {
        let (r, u, _) = p.kind.basis();
        let vr = p.rect();
        let vc = ((vr.x0 + vr.x1) / 2.0, (vr.y0 + vr.y1) / 2.0);
        let mut groups: Vec<(Vec<String>, Vec<&Round>)> = Vec::new();
        for (i, rd) in rounds.iter().enumerate().filter(|(_, rd)| sees(p.kind, rd)) {
            let callable = rd.is_hole() || (!rd.concave && rd.dia.is_some() && rd.coverage >= 0.55 && !turned.iter().any(|t| t.0 == i));
            if !callable {
                continue;
            }
            let key = rd.callout();
            match groups.iter_mut().find(|g| g.0 == key) {
                Some(g) => g.1.push(rd),
                None => groups.push((key, vec![rd])),
            }
        }
        // Holes first, then bosses; bigger first.
        groups.sort_by(|a, b| b.1[0].concave.cmp(&a.1[0].concave).then(b.1[0].r_max.total_cmp(&a.1[0].r_max)));
        for (key, members) in groups {
            let mut lines = key.clone();
            if members.len() > 1 {
                lines[0] = format!("{}x {}", members.len(), lines[0]);
            }
            // Members farthest out first, so the leader is short.
            let mut reps: Vec<((f64, f64), f64)> = members
                .iter()
                .map(|rd| {
                    let c = rd.centre();
                    let pc = p.p(c.dot(r), c.dot(u));
                    let rp = p.s * rd.dia.unwrap_or(2.0 * rd.r_max) / 2.0;
                    let rp = if rd.concave { rd.csk.map_or(rp, |c| p.s * c.0 / 2.0).max(rd.cbore.map_or(rp, |c| p.s * c.0 / 2.0)) } else { rp };
                    (pc, rp)
                })
                .collect();
            let key_of = |q: &((f64, f64), f64)| (q.0.0 - vc.0).dhypot(q.0.1 - vc.1) + 0.01 * ((q.0.0 - vc.0) - (q.0.1 - vc.1));
            reps.sort_by(|a, b| key_of(b).total_cmp(&key_of(a)));
            let placed_ok = reps.iter().any(|&(pc, rp)| {
                // Outwards from the view's middle, leaning up the page.
                let (dx, dy) = (pc.0 - vc.0, pc.1 - vc.1 - 0.25 * (vr.x1 - vr.x0).max(vr.y1 - vr.y0));
                let l = dx.dhypot(dy);
                let away = if l > 1e-6 { (dx / l, dy / l) } else { (0.7071, -0.7071) };
                b.callout(pc, rp, &lines, away)
            });
            if !placed_ok {
                notes.push(format!("{} ({} VIEW)", lines.join(" "), p.kind.label()));
            }
        }
    }

    // Notes, bottom left.
    let mut all_notes = vec!["DIMENSIONS IN MILLIMETRES".to_string(), "HOLE POSITIONS FROM THE LOWER LEFT CORNER OF EACH VIEW".to_string()];
    all_notes.extend(notes);
    let nx = frame.x0 + 3.0;
    let mut ny = frame.y1 - tb_h + 4.0;
    b.label(nx, ny, "NOTES", 2.5, Anchor::Start, true);
    for (i, n) in all_notes.iter().enumerate() {
        ny += 3.4;
        let size = 2.2f64.min((tb.x0 - nx - 4.0) / (n.chars().count() as f64 * CHAR_W + 2.0));
        b.label(nx, ny, &format!("{}. {}", i + 1, n), size, Anchor::Start, false);
    }

    Some(Doc { w: sw, h: sh, items: b.items, scale: scale_txt.to_string() })
}

fn centre_lines(b: &mut Builder, p: &Placed, rounds: &[Round]) {
    let (r, u, t) = p.kind.basis();
    let ext = 2.5;
    let mut marks: Vec<((f64, f64), f64)> = Vec::new();
    let mut axes: Vec<((f64, f64), (f64, f64))> = Vec::new();
    for rd in rounds {
        let c = rd.centre();
        if rd.dir.dot(t).abs() > 1.0 - 1e-6 {
            if rd.coverage < 0.45 {
                continue;
            }
            let pc = p.p(c.dot(r), c.dot(u));
            let rp = rd.r_max * p.s;
            match marks.iter_mut().find(|m| (m.0.0 - pc.0).dhypot(m.0.1 - pc.1) < 1e-3) {
                Some(m) => m.1 = m.1.max(rp),
                None => marks.push((pc, rp)),
            }
        } else if rd.dir.dot(t).abs() < 1e-6 && rd.coverage >= 0.6 {
            let a = rd.o + rd.dir * rd.h0;
            let z = rd.o + rd.dir * rd.h1;
            let (pa, pz) = (p.p(a.dot(r), a.dot(u)), p.p(z.dot(r), z.dot(u)));
            let len = (pz.0 - pa.0).dhypot(pz.1 - pa.1);
            if len < 1e-6 {
                continue;
            }
            let dd = ((pz.0 - pa.0) / len, (pz.1 - pa.1) / len);
            axes.push(((pa.0 - dd.0 * ext, pa.1 - dd.1 * ext), (pz.0 + dd.0 * ext, pz.1 + dd.1 * ext)));
        }
    }
    for (c, rp) in marks {
        let l = rp + ext;
        b.line(vec![(c.0 - l, c.1), (c.0 + l, c.1)], Pen::Centre);
        b.line(vec![(c.0, c.1 - l), (c.0, c.1 + l)], Pen::Centre);
    }
    // Coaxial pieces: one line over their union.
    let mut merged: Vec<((f64, f64), (f64, f64))> = Vec::new();
    for (a, z) in axes {
        let found = merged.iter_mut().find(|m| {
            let d = ((m.1.0 - m.0.0), (m.1.1 - m.0.1));
            let l = d.0.dhypot(d.1);
            let cross = |q: (f64, f64)| ((q.0 - m.0.0) * d.1 - (q.1 - m.0.1) * d.0).abs() / l;
            cross(a) < 1e-3 && cross(z) < 1e-3
        });
        match found {
            Some(m) => {
                let d = (m.1.0 - m.0.0, m.1.1 - m.0.1);
                let pr = |q: (f64, f64)| (q.0 - m.0.0) * d.0 + (q.1 - m.0.1) * d.1;
                let ts = [0.0, pr(m.1), pr(a), pr(z)];
                let (lo, hi) = (ts.iter().copied().fold(f64::INFINITY, f64::min), ts.iter().copied().fold(f64::NEG_INFINITY, f64::max));
                let l2 = d.0 * d.0 + d.1 * d.1;
                let o = m.0;
                *m = ((o.0 + d.0 * lo / l2, o.1 + d.1 * lo / l2), (o.0 + d.0 * hi / l2, o.1 + d.1 * hi / l2));
            }
            None => merged.push((a, z)),
        }
    }
    for (a, z) in merged {
        b.line(vec![a, z], Pen::Centre);
    }
}

fn title_block(b: &mut Builder, tb: Rect, model: &Model, part: &PartModel, opts: &Options, scale: &str) {
    let rows = [tb.y0, tb.y0 + 10.0, tb.y0 + 19.0, tb.y1];
    let mut grid = |pts: Vec<(f64, f64)>| b.items.push(Item::Line { pts, pen: Pen::Frame });
    grid(vec![(tb.x0, tb.y0), (tb.x1, tb.y0)]);
    grid(vec![(tb.x0, tb.y0), (tb.x0, tb.y1)]);
    for &y in &rows[1..3] {
        b.items.push(Item::Line { pts: vec![(tb.x0, y), (tb.x1, y)], pen: Pen::Thin });
    }
    let w = tb.x1 - tb.x0;
    let cell = |b: &mut Builder, x0: f64, x1: f64, y0: f64, y1: f64, label: &str, value: &str, size: f64| {
        if x0 > tb.x0 {
            b.items.push(Item::Line { pts: vec![(x0, y0), (x0, y1)], pen: Pen::Thin });
        }
        b.label(x0 + 1.2, y0 + 2.4, label, 1.8, Anchor::Start, false);
        let fit = size.min((x1 - x0 - 2.4) / (value.chars().count().max(1) as f64 * CHAR_W));
        b.label(x0 + 1.2, y1 - 1.6, value, fit, Anchor::Start, true);
    };
    let (dname, dtitle) = match &model.design {
        Some((n, t)) => (n.clone(), t.clone().unwrap_or_else(|| n.clone())),
        None => ("design".to_string(), "Ploceus design".to_string()),
    };
    cell(b, tb.x0, tb.x1 - 40.0, rows[0], rows[1], "TITLE", &dtitle, 4.2);
    cell(b, tb.x1 - 40.0, tb.x1, rows[0], rows[1], "DRAWING", &dname, 3.0);
    let material = match ploceus_eval::material::mass_of(part) {
        Some((_, m)) => m.to_string(),
        None => part.material.clone().map_or("-".to_string(), |m| format!("{m} (unknown density)")),
    };
    let mass = ploceus_eval::material::mass_of(part).map_or("-".to_string(), |(g, _)| mass_text(g));
    let pname = if part.reference { format!("{} (REFERENCE)", part.name) } else { part.name.clone() };
    cell(b, tb.x0, tb.x0 + 0.42 * w, rows[1], rows[2], "PART", &pname, 3.2);
    cell(b, tb.x0 + 0.42 * w, tb.x0 + 0.76 * w, rows[1], rows[2], "MATERIAL", &material, 3.0);
    cell(b, tb.x0 + 0.76 * w, tb.x1, rows[1], rows[2], "MASS", &mass, 3.0);
    let xs = [tb.x0, tb.x0 + 0.17 * w, tb.x0 + 0.32 * w, tb.x0 + 0.55 * w, tb.x0 + 0.76 * w, tb.x1];
    cell(b, xs[0], xs[1], rows[2], rows[3], "SCALE", scale, 3.0);
    cell(b, xs[1], xs[2], rows[2], rows[3], "UNITS", "mm", 3.0);
    cell(b, xs[2], xs[3], rows[2], rows[3], "DATE", &opts.date, 3.0);
    cell(b, xs[3], xs[4], rows[2], rows[3], "SHEET", &format!("{} {}/{}", opts.sheet.name(), opts.page.0, opts.page.1), 3.0);
    b.items.push(Item::Line { pts: vec![(xs[4], rows[2]), (xs[4], rows[3])], pen: Pen::Thin });
    // Third-angle projection symbol: the side of a truncated cone, then its end (small end towards it).
    let (cx, cy) = (xs[4] + 13.0, (rows[2] + rows[3]) / 2.0 + 1.4);
    let (big, small, len) = (2.6, 1.5, 5.5);
    let x0 = cx - 8.0;
    b.items.push(Item::Line { pts: vec![(x0, cy - big), (x0 + len, cy - small), (x0 + len, cy + small), (x0, cy + big), (x0, cy - big)], pen: Pen::Thin });
    let ccx = x0 + len + 6.0;
    for r in [big, small] {
        let pts = (0..=48).map(|k| {
            let a = k as f64 * TAU / 48.0;
            (ccx + r * a.dcos(), cy + r * a.dsin())
        });
        b.items.push(Item::Line { pts: pts.collect(), pen: Pen::Thin });
    }
    b.label(xs[4] + 1.2, rows[2] + 2.4, "3RD ANGLE", 1.8, Anchor::Start, false);
}

// ---------------------------------------------------------------- output

fn pen_style(p: Pen) -> (f64, &'static str) {
    match p {
        Pen::Visible => (0.5, ""),
        Pen::Hidden => (0.25, "2 1"),
        Pen::Centre => (0.18, "6 1 1 1"),
        Pen::Thin => (0.18, ""),
        Pen::Frame => (0.7, ""),
        Pen::Iso => (0.35, ""),
    }
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

const FIGTREE_400: &[u8] = include_bytes!("../assets/fonts/Figtree-400.ttf");
const FIGTREE_700: &[u8] = include_bytes!("../assets/fonts/Figtree-700.ttf");

fn base64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for c in data.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for k in 0..4 {
            out.push(if k <= c.len() { T[(n >> (18 - 6 * k) & 63) as usize] as char } else { '=' });
        }
    }
    out
}

pub fn to_svg(doc: &Doc) -> String {
    let mut o = String::new();
    o += &format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w}mm\" height=\"{h}mm\" viewBox=\"0 0 {w} {h}\">\n<rect width=\"{w}\" height=\"{h}\" fill=\"white\"/>\n",
        w = doc.w,
        h = doc.h
    );
    // Figtree is embedded, so the sheet looks the same wherever it is opened (SIL OFL 1.1,
    // see assets/fonts/OFL.txt).
    o += "<defs><style>\n";
    for (weight, ttf) in [(400, FIGTREE_400), (700, FIGTREE_700)] {
        o += &format!("@font-face {{ font-family: \"Figtree\"; font-weight: {weight}; src: url(data:font/ttf;base64,{}) format(\"truetype\"); }}\n", base64(ttf));
    }
    o += "</style></defs>\n";
    o += "<g fill=\"none\" stroke=\"black\" stroke-linecap=\"round\" stroke-linejoin=\"round\">\n";
    for it in &doc.items {
        if let Item::Line { pts, pen } = it {
            let (w, dash) = pen_style(*pen);
            let p: Vec<String> = pts.iter().map(|(x, y)| format!("{x:.3},{y:.3}")).collect();
            let dash = if dash.is_empty() { String::new() } else { format!(" stroke-dasharray=\"{dash}\" stroke-linecap=\"butt\"") };
            o += &format!("<polyline points=\"{}\" stroke-width=\"{w}\"{dash}/>\n", p.join(" "));
        }
    }
    o += "</g>\n<g fill=\"black\" stroke=\"none\">\n";
    for it in &doc.items {
        if let Item::Arrow { tip, dir } = it {
            let [a, b, c] = arrow_pts(*tip, *dir);
            o += &format!("<polygon points=\"{:.3},{:.3} {:.3},{:.3} {:.3},{:.3}\"/>\n", a.0, a.1, b.0, b.1, c.0, c.1);
        }
    }
    // A white halo behind text keeps it readable where it crosses a line.
    o += "</g>\n<g font-family=\"Figtree, DejaVu Sans, Arial, Helvetica, sans-serif\" fill=\"black\" stroke=\"white\" stroke-width=\"0.7\" stroke-linejoin=\"round\" paint-order=\"stroke\">\n";
    for it in &doc.items {
        if let Item::Text { x, y, s, size, anchor, vertical, bold, kind } = it {
            // The class says what the text is, for tools that read the drawing back.
            let class = match kind {
                TextKind::Dim => "dim",
                TextKind::Callout => "callout",
                TextKind::Label => "label",
            };
            let a = match anchor {
                Anchor::Start => "start",
                Anchor::Middle => "middle",
                Anchor::End => "end",
            };
            let rot = if *vertical { format!(" transform=\"rotate(-90 {x:.3} {y:.3})\"") } else { String::new() };
            let bold = if *bold { " font-weight=\"bold\"" } else { "" };
            o += &format!("<text class=\"{class}\" x=\"{x:.3}\" y=\"{y:.3}\" font-size=\"{size:.2}\" text-anchor=\"{a}\"{bold}{rot}>{}</text>\n", esc(s));
        }
    }
    o += "</g>\n</svg>\n";
    o
}

fn arrow_pts(tip: (f64, f64), dir: (f64, f64)) -> [(f64, f64); 3] {
    let (l, hw) = (2.5, 0.6);
    let base = (tip.0 - dir.0 * l, tip.1 - dir.1 * l);
    let perp = (-dir.1, dir.0);
    [tip, (base.0 + perp.0 * hw, base.1 + perp.1 * hw), (base.0 - perp.0 * hw, base.1 - perp.1 * hw)]
}

/// Rasterise a sheet (`k` pixels per mm) with the preview renderer's font and PNG writer.
pub fn to_png(doc: &Doc, k: f64) -> Vec<u8> {
    let fonts = (crate::font::Font::parse(FIGTREE_400).expect("Figtree regular"), crate::font::Font::parse(FIGTREE_700).expect("Figtree bold"));
    let (w, h) = ((doc.w * k).round() as usize, (doc.h * k).round() as usize);
    let mut img = crate::view::Image { w, h, rgb: vec![[1.0; 3]; w * h] };
    let ink = [0.0f32; 3];
    let put = |img: &mut crate::view::Image, x: i64, y: i64| {
        if x >= 0 && y >= 0 && (x as usize) < img.w && (y as usize) < img.h {
            img.rgb[y as usize * img.w + x as usize] = ink;
        }
    };
    for it in &doc.items {
        match it {
            Item::Line { pts, pen } => {
                let (lw, dash) = pen_style(*pen);
                let pat: Vec<f64> = dash.split_whitespace().filter_map(|x| x.parse().ok()).collect();
                let period: f64 = pat.iter().sum();
                let r = (lw * k / 2.0).max(0.5);
                let mut along = 0.0;
                for s in pts.windows(2) {
                    let (a, b) = (s[0], s[1]);
                    let len = (b.0 - a.0).dhypot(b.1 - a.1);
                    let n = ((len * k * 2.0).ceil() as usize).max(1);
                    for i in 0..=n {
                        let t = i as f64 / n as f64;
                        let pos = along + len * t;
                        if period > 0.0 {
                            let mut m = pos % period;
                            let mut on = true;
                            for seg in &pat {
                                if m < *seg {
                                    break;
                                }
                                m -= seg;
                                on = !on;
                            }
                            if !on {
                                continue;
                            }
                        }
                        let (x, y) = ((a.0 + (b.0 - a.0) * t) * k, (a.1 + (b.1 - a.1) * t) * k);
                        let ri = r.ceil() as i64;
                        for dy in -ri..=ri {
                            for dx in -ri..=ri {
                                if ((dx * dx + dy * dy) as f64) <= r * r + 0.25 {
                                    put(&mut img, x.round() as i64 + dx, y.round() as i64 + dy);
                                }
                            }
                        }
                    }
                    along += len;
                }
            }
            Item::Arrow { tip, dir } => {
                let p = arrow_pts(*tip, *dir).map(|(x, y)| (x * k, y * k));
                let (x0, x1) = (p.iter().map(|q| q.0).fold(f64::INFINITY, f64::min), p.iter().map(|q| q.0).fold(f64::NEG_INFINITY, f64::max));
                let (y0, y1) = (p.iter().map(|q| q.1).fold(f64::INFINITY, f64::min), p.iter().map(|q| q.1).fold(f64::NEG_INFINITY, f64::max));
                let side = |a: (f64, f64), b: (f64, f64), q: (f64, f64)| (b.0 - a.0) * (q.1 - a.1) - (b.1 - a.1) * (q.0 - a.0);
                for y in y0.floor() as i64..=y1.ceil() as i64 {
                    for x in x0.floor() as i64..=x1.ceil() as i64 {
                        let q = (x as f64, y as f64);
                        let (s0, s1, s2) = (side(p[0], p[1], q), side(p[1], p[2], q), side(p[2], p[0], q));
                        if (s0 >= 0.0 && s1 >= 0.0 && s2 >= 0.0) || (s0 <= 0.0 && s1 <= 0.0 && s2 <= 0.0) {
                            put(&mut img, x, y);
                        }
                    }
                }
            }
            Item::Text { x, y, s, size, anchor, vertical, bold, .. } => {
                let f = if *bold { &fonts.1 } else { &fonts.0 };
                text_png(&mut img, f, s, *size * k, (x * k, y * k), *anchor, *vertical, 0.35 * k);
            }
        }
    }
    img.to_png()
}

/// Draws a line of Figtree text: `px` is the em size in pixels, `at` the anchor point on the
/// baseline; vertical text reads upwards (as SVG `rotate(-90)`). A white halo of `halo` pixels
/// goes round the letters first, as the SVG's white stroke does.
#[allow(clippy::too_many_arguments)]
fn text_png(img: &mut crate::view::Image, f: &crate::font::Font, s: &str, px: f64, at: (f64, f64), anchor: Anchor, vertical: bool, halo: f64) {
    use crate::font::{Raster, fill_contour, layout};
    let sc = px / f.units_per_em();
    let (glyphs, width) = layout(f, s);
    let off = match anchor {
        Anchor::Start => 0.0,
        Anchor::Middle => width / 2.0,
        Anchor::End => width,
    };
    let place = |u: f64, v: f64| if vertical { (at.0 + v, at.1 - u) } else { (at.0 + u, at.1 + v) };
    // Pixel box: the line's extent (ascender to descender) plus the halo.
    let m = halo.ceil() + 2.0;
    let corners = [place(-off * sc, -1.1 * px), place((width - off) * sc, -1.1 * px), place(-off * sc, 0.35 * px), place((width - off) * sc, 0.35 * px)];
    let x0 = (corners.iter().map(|c| c.0).fold(f64::INFINITY, f64::min) - m).floor();
    let y0 = (corners.iter().map(|c| c.1).fold(f64::INFINITY, f64::min) - m).floor();
    let x1 = (corners.iter().map(|c| c.0).fold(f64::NEG_INFINITY, f64::max) + m).ceil();
    let y1 = (corners.iter().map(|c| c.1).fold(f64::NEG_INFINITY, f64::max) + m).ceil();
    let (w, h) = ((x1 - x0) as usize, (y1 - y0) as usize);
    if w == 0 || h == 0 || w * h > 50_000_000 {
        return;
    }
    let mut r = Raster::new(w, h);
    for (g, pen) in glyphs {
        for c in f.contours(g) {
            fill_contour(&mut r, &c, &|gx, gy| {
                let (qx, qy) = place((pen + gx - off) * sc, -gy * sc);
                (qx - x0, qy - y0)
            });
        }
    }
    let cov = r.coverage();
    // Halo: the coverage spread over a disc of radius `halo`.
    let ri = halo.ceil() as i64;
    let disc: Vec<(i64, i64)> = (-ri..=ri).flat_map(|dy| (-ri..=ri).map(move |dx| (dx, dy))).filter(|(dx, dy)| ((dx * dx + dy * dy) as f64) <= halo * halo).collect();
    for py in 0..h {
        for pxl in 0..w {
            let (ix, iy) = (x0 as i64 + pxl as i64, y0 as i64 + py as i64);
            if ix < 0 || iy < 0 || ix as usize >= img.w || iy as usize >= img.h {
                continue;
            }
            let mut white = 0.0f32;
            for (dx, dy) in &disc {
                let (qx, qy) = (pxl as i64 + dx, py as i64 + dy);
                if qx >= 0 && qy >= 0 && (qx as usize) < w && (qy as usize) < h {
                    white = white.max(cov[qy as usize * w + qx as usize]);
                    if white >= 1.0 {
                        break;
                    }
                }
            }
            let ink = cov[py * w + pxl];
            let c = &mut img.rgb[iy as usize * img.w + ix as usize];
            for ch in c.iter_mut() {
                *ch = (*ch * (1.0 - white) + white) * (1.0 - ink);
            }
        }
    }
}

/// Today's date as YYYY-MM-DD (UTC).
fn today() -> String {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs()) as i64;
    let z = secs.div_euclid(86400) + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    format!("{y:04}-{m:02}-{d:02}")
}

/// `ploceus drawing <file.weave> <out.svg> [--part name] [--sheet A4|A3] [--png]`
pub fn run(args: &[String], src: &str, path: &str, name: &str) -> ExitCode {
    let usage = "usage: ploceus drawing <file.weave> <out.svg> [--part name] [--sheet A4|A3] [--png]";
    let Some(out) = args.get(2).filter(|a| !a.starts_with("--")) else {
        eprintln!("{usage}");
        return ExitCode::from(2);
    };
    let opt = |flag: &str| args.iter().position(|a| a == flag).and_then(|i| args.get(i + 1)).cloned();
    let sheet = match opt("--sheet").as_deref().map(|s| s.to_ascii_uppercase()) {
        None => Sheet::A4,
        Some(s) if s == "A4" => Sheet::A4,
        Some(s) if s == "A3" => Sheet::A3,
        Some(_) => {
            eprintln!("--sheet is A4 or A3");
            return ExitCode::from(2);
        }
    };
    let png = args.iter().any(|a| a == "--png");
    let model = ploceus_eval::evaluate_in(src, std::path::Path::new(path).parent());
    if model.errors() > 0 {
        print!("{}", ploceus_eval::digest(&model, src, name));
    }
    let only = opt("--part");
    // Reference parts stand for bought things: drawn only when asked for by name.
    let parts: Vec<&PartModel> = model.parts.iter().filter(|p| p.body.is_some()).filter(|p| match &only { Some(o) => *o == p.name, None => !p.reference }).collect();
    if parts.is_empty() {
        eprintln!("{}", if only.is_some() { "no such part (or it did not build)" } else { "nothing to draw" });
        return ExitCode::FAILURE;
    }
    let stem = out.strip_suffix(".svg").unwrap_or(out);
    let date = today();
    for (i, p) in parts.iter().enumerate() {
        let file = if parts.len() == 1 { format!("{stem}.svg") } else { format!("{stem}-{}.svg", p.name) };
        let Some(doc) = drawing(&model, p, &Options { sheet, date: date.clone(), page: (i + 1, parts.len()) }) else { continue };
        if let Err(e) = std::fs::write(&file, to_svg(&doc)) {
            eprintln!("cannot write {file}: {e}");
            return ExitCode::from(2);
        }
        let mass = ploceus_eval::material::mass_of(p).map_or("mass unknown (material not in the table)".to_string(), |(g, m)| format!("{} {m}", mass_text(g)));
        println!("wrote {file} (part {}, {} {}, {mass})", p.name, sheet.name(), doc.scale);
        if png {
            let pf = format!("{}.png", file.strip_suffix(".svg").unwrap_or(&file));
            if let Err(e) = std::fs::write(&pf, to_png(&doc, 7.0)) {
                eprintln!("cannot write {pf}: {e}");
                return ExitCode::from(2);
            }
            println!("wrote {pf}");
        }
    }
    ExitCode::SUCCESS
}


#[cfg(test)]
mod tests {
    use super::*;

    fn part(src: &str) -> (Model, usize) {
        let m = ploceus_eval::evaluate(src);
        assert_eq!(m.errors(), 0, "{}", ploceus_eval::digest(&m, src, "t.weave"));
        (m, 0)
    }

    fn straight(pl: &[Vec2]) -> bool {
        pl.len() == 2
    }

    #[test]
    fn box_with_a_through_hole() {
        let (m, i) = part("part plate material PLA {\n  b = box(40, 20, h: 10)\n  h = cut hole(d: 4) on b.top through\n}\n");
        let body = m.parts[i].body.as_ref().unwrap();
        let prep = Prep::new(body);
        for view in [ViewKind::Front, ViewKind::Right] {
            let p = project(&prep, view, true);
            assert_eq!(p.visible.len(), 4, "{view:?} visible: {:?}", p.visible);
            assert!(p.visible.iter().all(|pl| straight(pl)));
            // The hole's outline seen from the side: two dashed uprights at ±2, full height.
            assert_eq!(p.hidden.len(), 2, "{view:?} hidden: {:?}", p.hidden);
            let mut xs: Vec<f64> = p.hidden.iter().map(|pl| pl[0].x).collect();
            xs.sort_by(|a, b| a.total_cmp(b));
            assert!((xs[0] + 2.0).abs() < 1e-3 && (xs[1] - 2.0).abs() < 1e-3, "{xs:?}");
            for pl in &p.hidden {
                assert!((pl[0].x - pl[pl.len() - 1].x).abs() < 1e-6);
                assert!(((pl[0].y - pl[pl.len() - 1].y).abs() - 10.0).abs() < 1e-3, "{pl:?}");
            }
        }
        // From the top: the outline and the hole, nothing hidden (its far rim is right behind).
        let p = project(&prep, ViewKind::Top, true);
        assert_eq!(p.visible.len(), 5);
        assert!(p.hidden.is_empty(), "{:?}", p.hidden);

        let rounds = rounds(&prep, Some(&m.parts[i]));
        assert_eq!(rounds.len(), 1);
        assert!(rounds[0].is_hole() && rounds[0].through());
        assert_eq!(rounds[0].callout(), vec!["Ø4 THRU".to_string()]);

        let doc = drawing(&m, &m.parts[i], &Options { sheet: Sheet::A4, date: "2026-01-01".into(), page: (1, 1) }).unwrap();
        let texts = |k: TextKind| doc.items.iter().filter_map(|it| match it { Item::Text { s, kind, .. } if *kind == k => Some(s.clone()), _ => None }).collect::<Vec<_>>();
        let dims = texts(TextKind::Dim);
        // Overall size in each view (front 40 x 10, top 40 x 20, right 20 x 10) and the hole's
        // position in the top view from its lower-left corner (0, 20 across; 0, 10 up).
        let mut want = vec!["40", "10", "40", "20", "20", "10", "0", "20", "0", "10"];
        let mut got: Vec<&str> = dims.iter().map(|s| s.as_str()).collect();
        want.sort();
        got.sort();
        assert_eq!(got, want);
        assert_eq!(texts(TextKind::Callout), vec!["Ø4 THRU".to_string()]);
        let labels = texts(TextKind::Label);
        assert!(labels.contains(&"PLA".to_string()) && labels.iter().any(|l| l.ends_with(" g")), "{labels:?}");
        let svg = to_svg(&doc);
        assert!(svg.starts_with("<?xml") && svg.trim_end().ends_with("</svg>"));
        assert!(svg.contains("stroke-dasharray=\"2 1\""));
        assert!(svg.contains("stroke-dasharray=\"6 1 1 1\""));
    }

    #[test]
    fn a_cylinder_seen_from_the_side_has_its_outline() {
        let (m, i) = part("part rod {\n  r = cylinder(d: 10, h: 20)\n}\n");
        let prep = Prep::new(m.parts[i].body.as_ref().unwrap());
        let p = project(&prep, ViewKind::Front, true);
        // Top and bottom edges, and the two silhouette lines at x = ±5.
        assert_eq!(p.visible.len(), 4, "{:?}", p.visible);
        let uprights: Vec<f64> = p.visible.iter().filter(|pl| pl.iter().all(|q| (q.x - pl[0].x).abs() < 1e-6)).map(|pl| pl[0].x).collect();
        assert_eq!(uprights.len(), 2);
        assert!(uprights.iter().all(|x| (x.abs() - 5.0).abs() < 1e-6), "{uprights:?}");
        assert!(p.hidden.is_empty());
        // A single diameter: called out in the top view.
        let r = rounds(&prep, None);
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].callout(), vec!["Ø10".to_string()]);
    }

    #[test]
    fn countersinks_counterbores_and_blind_holes() {
        let (m, i) = part(
            "part p {\n  b = box(60, 30, h: 10)\n  c = cut hole(M3 countersunk) on b.top at {x: -20, y: 0} through\n  d = cut hole(M3 counterbore) on b.top at {x: 0, y: 0} through\n  e = cut hole(M3 tap, depth: 6) on b.top at {x: 20, y: 0}\n}\n",
        );
        let prep = Prep::new(m.parts[i].body.as_ref().unwrap());
        let mut r = rounds(&prep, Some(&m.parts[i]));
        r.sort_by(|a, b| a.o.x.total_cmp(&b.o.x));
        let c = r[0].callout();
        assert!(c[0] == "Ø3.4 THRU" && c[1].starts_with("CSK Ø") && c[1].ends_with("x 90°"), "{c:?}");
        let d = r[1].callout();
        assert!(d[0] == "Ø3.4 THRU" && d[1].starts_with("CBORE Ø6.5 x 3.3 DEEP"), "{d:?}");
        let e = r[2].callout();
        assert!(e[0] == "Ø2.5 x 6 DEEP" && e.contains(&"(M3 TAP)".to_string()), "{e:?}");
    }

    #[test]
    fn spread_keeps_labels_apart() {
        let at = spread(&[0.0, 1.0, 2.0, 10.0], 3.0);
        assert!(at.windows(2).all(|w| w[1] - w[0] >= 3.0 - 1e-9), "{at:?}");
        assert!((at[3] - 10.0).abs() < 1e-9);
        assert_eq!(pick_scale(1.7).1, "1:1");
        assert_eq!(pick_scale(2.5).1, "2:1");
        assert_eq!(pick_scale(0.3).1, "1:5");
    }
}
