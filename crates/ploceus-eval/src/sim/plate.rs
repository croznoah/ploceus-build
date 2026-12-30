//! Flat parts of one thickness loaded across it or in its own plane (a trellis, a fan of ribs,
//! a bracket plate, a lid held by a tab): plate elements on the part's outline, in
//! milliseconds, so a 2.5D part answers in the reduced tier whatever its outline (branching,
//! holes, held along any of its edges). A tetrahedral mesh of such a part needs elements no
//! larger than its thickness all over its area, which is what made FEA of a 360 mm, 6 mm thick
//! fan run past the build's budget; a plate model meshes only the outline.
//!
//! The part must be a prism: every face lies in one of two parallel planes (its two flat sides)
//! or runs straight across between them (its edges, holes, rounded corners), and it must be
//! at least ten times as long as thick. Supports on its edge faces (round ones too: screw
//! holes) clamp that run of edge; on a flat side, the area under them. Forces across it (at
//! points, spread over faces, pressures, its own weight) bend it: Morley elements (deflection at
//! the corners, slope across each edge's middle, constant moments in each), stress 6M/t² on the
//! faces. Forces in its own plane stretch and bend it in that plane: plane stress on quadratic
//! triangles on the same nodes; one acting on a face, off the mid-plane, also bends it across
//! by its moment. The two are independent in a flat plate (linear, small deflection) and their
//! stresses add on each face, as von Mises of the in-plane stresses. The outline is triangulated
//! to elements about half the thickness across and solved directly (a banded Cholesky factor,
//! the same answer on any machine). Within two thicknesses of a point load the stress grows
//! without limit as the elements shrink, and at the ends of a clamped edge a perfectly rigid
//! clamp makes a spike a real mount spreads: both are set aside from the peak (said in the
//! notes).

use ploceus_geom::math::Math;
use super::{Answer, Probe, SimMat, fmt_pt, g};
use crate::loads::{LoadCase, LoadKind};
use ploceus_geom::Vec3;
use ploceus_kernel::Mesh;
use spade::{ConstrainedDelaunayTriangulation, Point2, Triangulation};
use std::collections::HashMap;

/// The plate model's outline mesh and deflections, for `deflection(part, at: …)`.
#[derive(Clone, Debug)]
pub(crate) struct Field {
    pub origin: Vec3,
    pub u: Vec3,
    pub v: Vec3,
    pub pts: Vec<(f64, f64)>,
    pub tris: Vec<[usize; 3]>,
    pub w: Vec<f64>,
    /// In-plane displacement at the corners (along `u`, `v`), when it is loaded in its plane.
    pub uv: Vec<(f64, f64)>,
}

impl Field {
    /// Deflection across the plate at `p` (linear between the corner values), when `p` is over it.
    pub fn at(&self, p: Vec3) -> Option<f64> {
        let q = ((p - self.origin).dot(self.u), (p - self.origin).dot(self.v));
        let mut best: Option<(f64, f64)> = None;
        for t in &self.tris {
            let (a, b, c) = (self.pts[t[0]], self.pts[t[1]], self.pts[t[2]]);
            let d = (b.1 - c.1) * (a.0 - c.0) + (c.0 - b.0) * (a.1 - c.1);
            if d.abs() < 1e-300 {
                continue;
            }
            let l1 = ((b.1 - c.1) * (q.0 - c.0) + (c.0 - b.0) * (q.1 - c.1)) / d;
            let l2 = ((c.1 - a.1) * (q.0 - c.0) + (a.0 - c.0) * (q.1 - c.1)) / d;
            let l3 = 1.0 - l1 - l2;
            let out = (-l1).max(-l2).max(-l3).max(0.0);
            if best.is_none_or(|bb| out < bb.0) {
                let lerp = |f: &dyn Fn(usize) -> f64| l1 * f(t[0]) + l2 * f(t[1]) + l3 * f(t[2]);
                let w = lerp(&|i| self.w[i]);
                let (du, dv) = if self.uv.is_empty() { (0.0, 0.0) } else { (lerp(&|i| self.uv[i].0), lerp(&|i| self.uv[i].1)) };
                best = Some((out, (w * w + du * du + dv * dv).sqrt()));
            }
        }
        best.filter(|b| b.0 < 0.05).map(|b| b.1)
    }
}

/// The plate's geometry: its normal, two in-plane axes, the mid-plane and the thickness, and
/// the outline's boundary segments (in the plane's axes).
struct Prism {
    n: Vec3,
    u: Vec3,
    v: Vec3,
    /// A point on the mid-plane.
    origin: Vec3,
    t: f64,
    segs: Vec<((f64, f64), (f64, f64))>,
    area: f64,
}

fn prism(mesh: &Mesh) -> Result<Prism, String> {
    let tri = |t: &[u32; 3]| [mesh.positions[t[0] as usize], mesh.positions[t[1] as usize], mesh.positions[t[2] as usize]];
    // The thickness direction: the normal of the largest flat area.
    let mut groups: Vec<(Vec3, f64)> = Vec::new();
    for t in &mesh.triangles {
        let p = tri(t);
        let c = (p[1] - p[0]).cross(p[2] - p[0]);
        let a = c.length() * 0.5;
        if a <= 1e-12 {
            continue;
        }
        let nn = c.normalized();
        match groups.iter_mut().find(|(m, _)| m.dot(nn).abs() > 0.9999) {
            Some(gr) => gr.1 += a,
            None => groups.push((nn, a)),
        }
    }
    let n = groups.iter().max_by(|a, b| a.1.total_cmp(&b.1)).map(|g| g.0).ok_or("no faces")?;
    let n = if n.x + n.y + n.z < 0.0 { -n } else { n };
    let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
    for p in &mesh.positions {
        lo = lo.min(p.dot(n));
        hi = hi.max(p.dot(n));
    }
    let t = hi - lo;
    if !(t > 1e-6) {
        return Err("it has no thickness".into());
    }
    let tol = 1e-4 * t + 1e-7;
    let (mut a_top, mut a_bot) = (0.0, 0.0);
    // Boundary of the top side, by welded vertex positions.
    let key = |p: Vec3| ((p.x * 1e6).round() as i64, (p.y * 1e6).round() as i64, (p.z * 1e6).round() as i64);
    let mut edges: HashMap<((i64, i64, i64), (i64, i64, i64)), (i32, Vec3, Vec3)> = HashMap::new();
    for t3 in &mesh.triangles {
        let p = tri(t3);
        let c = (p[1] - p[0]).cross(p[2] - p[0]);
        let a = c.length() * 0.5;
        if a <= 1e-12 {
            continue;
        }
        let m = c.normalized().dot(n);
        let h: Vec<f64> = p.iter().map(|q| q.dot(n)).collect();
        if m.abs() > 0.9999 {
            let top = h.iter().all(|x| (x - hi).abs() <= tol);
            let bot = h.iter().all(|x| (x - lo).abs() <= tol);
            if top && m > 0.0 {
                a_top += a;
                for k in 0..3 {
                    let (pa, pb) = (p[k], p[(k + 1) % 3]);
                    let (ka, kb) = (key(pa), key(pb));
                    let (kk, s) = if ka < kb { ((ka, kb), 1) } else { ((kb, ka), -1) };
                    let e = edges.entry(kk).or_insert((0, pa, pb));
                    e.0 += s;
                }
            } else if bot && m < 0.0 {
                a_bot += a;
            } else {
                return Err("it has flat faces between its two sides (a step or a boss): not one thickness".into());
            }
        } else if m.abs() > 0.02 {
            return Err("its edges are not square to its sides (a chamfer, a fillet along a side or a slope): not a flat plate of one thickness".into());
        }
    }
    if (a_top - a_bot).abs() > 0.01 * a_top.max(a_bot) || a_top <= 0.0 {
        return Err("its two sides differ (a pocket, a boss or a hole that does not go through): not one thickness".into());
    }
    let u = n.any_perpendicular().normalized();
    let v = n.cross(u);
    let origin = n * (0.5 * (lo + hi));
    let mut segs = Vec::new();
    let mut ext = (f64::INFINITY, f64::NEG_INFINITY, f64::INFINITY, f64::NEG_INFINITY);
    let mut keys: Vec<_> = edges.into_iter().filter(|(_, e)| e.0 != 0).collect();
    keys.sort_by(|a, b| a.0.cmp(&b.0));
    for (_, (_, pa, pb)) in keys {
        let q = |p: Vec3| ((p - origin).dot(u), (p - origin).dot(v));
        let (a, b) = (q(pa), q(pb));
        for c in [a, b] {
            ext = (ext.0.min(c.0), ext.1.max(c.0), ext.2.min(c.1), ext.3.max(c.1));
        }
        segs.push((a, b));
    }
    let span = (ext.1 - ext.0).max(ext.3 - ext.2);
    if span < 10.0 * t {
        return Err(format!("it is {} mm across and {} mm thick: under 10 times its thickness, too thick for a plate model", g(span), g(t)));
    }
    Ok(Prism { n, u, v, origin, t, segs, area: a_top })
}

/// Morley element: maps its 6 values (deflection at the corners, slope along each edge's
/// global normal at its middle) to the polynomial's coefficients, in coordinates about the
/// centroid scaled by `l`.
struct Elem {
    v: [usize; 3],
    e: [usize; 3],
    c: (f64, f64),
    l: f64,
    /// Inverse of the dof matrix: coefficients = ginv · dofs.
    ginv: [[f64; 6]; 6],
    area: f64,
}

impl Elem {
    fn mono(&self, p: (f64, f64)) -> [f64; 6] {
        let (x, y) = ((p.0 - self.c.0) / self.l, (p.1 - self.c.1) / self.l);
        [1.0, x, y, x * x, x * y, y * y]
    }
    /// The element's shape functions at `p`.
    fn shape(&self, p: (f64, f64)) -> [f64; 6] {
        let m = self.mono(p);
        let mut out = [0.0; 6];
        for (j, o) in out.iter_mut().enumerate() {
            *o = (0..6).map(|i| m[i] * self.ginv[i][j]).sum();
        }
        out
    }
    /// Curvatures (w_xx, w_yy, 2 w_xy) per dof.
    fn b(&self) -> [[f64; 6]; 3] {
        let s = 2.0 / (self.l * self.l);
        let mut b = [[0.0; 6]; 3];
        for j in 0..6 {
            b[0][j] = s * self.ginv[3][j];
            b[1][j] = s * self.ginv[5][j];
            b[2][j] = s * self.ginv[4][j];
        }
        b
    }
}

fn invert6(mut a: [[f64; 6]; 6]) -> Option<[[f64; 6]; 6]> {
    let mut inv = [[0.0; 6]; 6];
    for (i, r) in inv.iter_mut().enumerate() {
        r[i] = 1.0;
    }
    for c in 0..6 {
        let p = (c..6).max_by(|&i, &j| a[i][c].abs().total_cmp(&a[j][c].abs()))?;
        if a[p][c].abs() < 1e-12 {
            return None;
        }
        a.swap(c, p);
        inv.swap(c, p);
        let d = a[c][c];
        for k in 0..6 {
            a[c][k] /= d;
            inv[c][k] /= d;
        }
        for r in 0..6 {
            if r != c {
                let f = a[r][c];
                if f != 0.0 {
                    for k in 0..6 {
                        a[r][k] -= f * a[c][k];
                        inv[r][k] -= f * inv[c][k];
                    }
                }
            }
        }
    }
    Some(inv)
}

/// A symmetric positive definite system in skyline (variable band) storage, rows numbered by
/// reverse Cuthill-McKee, factored by Cholesky.
struct Skyline {
    first: Vec<usize>,
    start: Vec<usize>,
    a: Vec<f64>,
}

impl Skyline {
    fn new(first: Vec<usize>) -> Skyline {
        let mut start = Vec::with_capacity(first.len() + 1);
        let mut s = 0;
        for (i, &f) in first.iter().enumerate() {
            start.push(s);
            s += i - f + 1;
        }
        start.push(s);
        Skyline { first, start, a: vec![0.0; s] }
    }
    fn add(&mut self, i: usize, j: usize, x: f64) {
        let (i, j) = if i >= j { (i, j) } else { (j, i) };
        let k = self.start[i] + (j - self.first[i]);
        self.a[k] += x;
    }
    /// Factor in place; None when a pivot vanishes (the supports leave it free to move).
    fn factor(&mut self) -> Option<()> {
        let n = self.first.len();
        let diag0: Vec<f64> = (0..n).map(|i| self.a[self.start[i] + i - self.first[i]]).collect();
        for i in 0..n {
            let (fi, si) = (self.first[i], self.start[i]);
            for j in fi..i {
                let (fj, sj) = (self.first[j], self.start[j]);
                let k0 = fi.max(fj);
                let mut s = self.a[si + j - fi];
                for k in k0..j {
                    s -= self.a[si + k - fi] * self.a[sj + k - fj];
                }
                self.a[si + j - fi] = s / self.a[sj + j - fj];
            }
            let mut d = self.a[si + i - fi];
            for k in fi..i {
                let x = self.a[si + k - fi];
                d -= x * x;
            }
            if !(d > 1e-10 * diag0[i].abs()) {
                return None;
            }
            self.a[si + i - fi] = d.sqrt();
        }
        Some(())
    }
    fn solve(&self, b: &mut [f64]) {
        let n = b.len();
        for i in 0..n {
            let (fi, si) = (self.first[i], self.start[i]);
            let mut s = b[i];
            for k in fi..i {
                s -= self.a[si + k - fi] * b[k];
            }
            b[i] = s / self.a[si + i - fi];
        }
        for i in (0..n).rev() {
            let (fi, si) = (self.first[i], self.start[i]);
            b[i] /= self.a[si + i - fi];
            let x = b[i];
            for k in fi..i {
                b[k] -= self.a[si + k - fi] * x;
            }
        }
    }
}

/// A quadratic (6-node) triangle's geometry: corner coordinates, area, and the gradients of its
/// area coordinates.
struct Lst {
    p: [(f64, f64); 3],
    area: f64,
    /// d L_i / dx, d L_i / dy.
    dl: [(f64, f64); 3],
}

fn lst_geom(el: &Elem, pts: &[(f64, f64)]) -> Lst {
    let p = [pts[el.v[0]], pts[el.v[1]], pts[el.v[2]]];
    let a2 = (p[1].0 - p[0].0) * (p[2].1 - p[0].1) - (p[1].1 - p[0].1) * (p[2].0 - p[0].0);
    let mut dl = [(0.0, 0.0); 3];
    for i in 0..3 {
        let (j, k) = ((i + 1) % 3, (i + 2) % 3);
        dl[i] = ((p[j].1 - p[k].1) / a2, (p[k].0 - p[j].0) / a2);
    }
    Lst { p, area: 0.5 * a2, dl }
}

/// Area coordinates of `q` in the triangle.
fn lst_l(g3: &Lst, q: (f64, f64)) -> (f64, f64, f64) {
    let l = |i: usize| {
        let (j, k) = ((i + 1) % 3, (i + 2) % 3);
        let (a, b) = (g3.p[j], g3.p[k]);
        0.5 * ((a.0 - q.0) * (b.1 - q.1) - (a.1 - q.1) * (b.0 - q.0)) / g3.area
    };
    (l(0), l(1), l(2))
}

/// Shape functions at `q`, in the element's dof order: corners 0..3, then the middles of the
/// edges opposite each corner.
fn lst_shape(g3: &Lst, q: (f64, f64)) -> [f64; 6] {
    let (a, b, c) = lst_l(g3, q);
    let l = [a, b, c];
    let mut n = [0.0; 6];
    for i in 0..3 {
        n[i] = l[i] * (2.0 * l[i] - 1.0);
        n[3 + i] = 4.0 * l[(i + 1) % 3] * l[(i + 2) % 3];
    }
    n
}

/// Shape-function gradients at area coordinates `l`, in the element's dof order.
fn lst_grad(g3: &Lst, l: [f64; 3]) -> [(f64, f64); 6] {
    let mut d = [(0.0, 0.0); 6];
    for i in 0..3 {
        let s = 4.0 * l[i] - 1.0;
        d[i] = (s * g3.dl[i].0, s * g3.dl[i].1);
        let (j, k) = ((i + 1) % 3, (i + 2) % 3);
        d[3 + i] = (4.0 * (l[j] * g3.dl[k].0 + l[k] * g3.dl[j].0), 4.0 * (l[j] * g3.dl[k].1 + l[k] * g3.dl[j].1));
    }
    d
}

/// Plane stress in an isotropic sheet.
struct PlaneStress {
    e: f64,
    nu: f64,
}

impl PlaneStress {
    fn d(&self) -> [[f64; 3]; 3] {
        let c = self.e / (1.0 - self.nu * self.nu);
        [[c, c * self.nu, 0.0], [c * self.nu, c, 0.0], [0.0, 0.0, c * (1.0 - self.nu) / 2.0]]
    }
    /// Strain (exx, eyy, gxy) per dof (12: u, v of each node) at area coordinates `l`.
    fn b(g3: &Lst, l: [f64; 3]) -> [[f64; 12]; 3] {
        let d = lst_grad(g3, l);
        let mut b = [[0.0; 12]; 3];
        for a in 0..6 {
            b[0][2 * a] = d[a].0;
            b[1][2 * a + 1] = d[a].1;
            b[2][2 * a] = d[a].1;
            b[2][2 * a + 1] = d[a].0;
        }
        b
    }
    /// Element stiffness for thickness `t` (three-point rule: exact for this element).
    fn stiffness(&self, g3: &Lst, t: f64) -> [[f64; 12]; 12] {
        let dm = self.d();
        let mut k = [[0.0; 12]; 12];
        for gp in [[2.0 / 3.0, 1.0 / 6.0, 1.0 / 6.0], [1.0 / 6.0, 2.0 / 3.0, 1.0 / 6.0], [1.0 / 6.0, 1.0 / 6.0, 2.0 / 3.0]] {
            let b = Self::b(g3, gp);
            let w = t * g3.area.abs() / 3.0;
            let mut db = [[0.0; 12]; 3];
            for p in 0..3 {
                for j in 0..12 {
                    db[p][j] = (0..3).map(|q| dm[p][q] * b[q][j]).sum();
                }
            }
            for i in 0..12 {
                for j in 0..12 {
                    k[i][j] += w * (0..3).map(|p| b[p][i] * db[p][j]).sum::<f64>();
                }
            }
        }
        k
    }
    /// Stress (sx, sy, txy) at area coordinates `l` from the nodes' displacements.
    fn stress(&self, g3: &Lst, l: (f64, f64, f64), un: &[(f64, f64); 6]) -> [f64; 3] {
        let b = Self::b(g3, [l.0, l.1, l.2]);
        let mut e = [0.0; 3];
        for (p, ep) in e.iter_mut().enumerate() {
            *ep = (0..6).map(|a| b[p][2 * a] * un[a].0 + b[p][2 * a + 1] * un[a].1).sum();
        }
        let dm = self.d();
        [0, 1, 2].map(|p| (0..3).map(|q| dm[p][q] * e[q]).sum())
    }
}

/// Reverse Cuthill-McKee order of a graph given as sorted neighbour lists.
fn rcm(adj: &[Vec<usize>]) -> Vec<usize> {
    let n = adj.len();
    let mut order = Vec::with_capacity(n);
    let mut seen = vec![false; n];
    let bfs = |s: usize, seen: &mut Vec<bool>, out: &mut Vec<usize>| -> usize {
        let base = out.len();
        out.push(s);
        seen[s] = true;
        let mut h = base;
        while h < out.len() {
            let x = out[h];
            h += 1;
            let mut nb: Vec<usize> = adj[x].iter().copied().filter(|&y| !seen[y]).collect();
            nb.sort_by_key(|&y| (adj[y].len(), y));
            for y in nb {
                if !seen[y] {
                    seen[y] = true;
                    out.push(y);
                }
            }
        }
        *out.last().unwrap()
    };
    for s0 in 0..n {
        if seen[s0] {
            continue;
        }
        // A far node of this component as the start (two sweeps).
        let mut tmp_seen = seen.clone();
        let mut tmp = Vec::new();
        let far = bfs(s0, &mut tmp_seen, &mut tmp);
        let mut tmp_seen = seen.clone();
        let mut tmp = Vec::new();
        let far = bfs(far, &mut tmp_seen, &mut tmp);
        bfs(far, &mut seen, &mut order);
    }
    order.reverse();
    order
}

fn seg_dist(p: (f64, f64), a: (f64, f64), b: (f64, f64)) -> f64 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let l2 = dx * dx + dy * dy;
    let t = if l2 > 0.0 { (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / l2).clamp(0.0, 1.0) } else { 0.0 };
    ((p.0 - a.0 - t * dx).powi(2) + (p.1 - a.1 - t * dy).powi(2)).sqrt()
}

fn in_tri(p: (f64, f64), a: (f64, f64), b: (f64, f64), c: (f64, f64)) -> bool {
    let s = |p: (f64, f64), q: (f64, f64), r: (f64, f64)| (q.0 - p.0) * (r.1 - p.1) - (q.1 - p.1) * (r.0 - p.0);
    let (d1, d2, d3) = (s(a, b, p), s(b, c, p), s(c, a, p));
    let neg = d1 < -1e-12 || d2 < -1e-12 || d3 < -1e-12;
    let pos = d1 > 1e-12 || d2 > 1e-12 || d3 > 1e-12;
    !(neg && pos)
}

/// The most elements the outline is cut into (the solve stays in tens of milliseconds).
const MAX_TRIS: usize = 6000;

/// The most work the direct solve may take (multiply-adds of the banded factor, about a tenth
/// of a second): a compact outline (a wide plate) has a wide band, and is cut coarser until it
/// fits. A count, so the mesh is the same on any machine.
const MAX_FACTOR_WORK: f64 = 1.5e8;

/// The plate answer for part `pm` in `case`, or why it is not a flat plate loaded across it.
pub(crate) fn solve(pm: &crate::PartModel, mesh: &Mesh, case: &LoadCase, mat: &SimMat) -> Result<Answer, String> {
    solve_at(pm, mesh, case, mat, 1.0)
}

fn solve_at(pm: &crate::PartModel, mesh: &Mesh, case: &LoadCase, mat: &SimMat, coarser: f64) -> Result<Answer, String> {
    for l in case.loads.iter().filter(|l| l.part == pm.name) {
        if l.kind == LoadKind::Torque {
            return Err(format!("`{}` twists it (a torque): the plate model takes forces", l.text));
        }
    }
    let pf = super::beam::forces(&pm.name, case)?;
    let weight = case.gravity.as_ref().filter(|g| g.parts.iter().any(|p| p.0 == pm.name)).map(|g| g.accel);
    if pf.is_empty() && weight.is_none() {
        return Err("nothing loads it in this case".into());
    }
    let pr = prism(mesh)?;
    let Prism { n, u, v, origin, t, ref segs, area } = pr;
    mat.even_across(n)?;
    // Printed with infill between its faces: as stiff in bending and in its plane, and as heavy,
    // as this much of the solid plate.
    let faced = super::mat::wall_of(&mat.core, n, t);
    // Forces across it bend it (plate bending); forces in its own plane stretch and bend it in
    // that plane (plane stress). The two do not interact in a flat plate (linear, small
    // deflection), so each is solved when there is any of it and their stresses add on the faces.
    let (mut across, mut inplane, mut total) = (0.0f64, 0.0f64, 0.0f64);
    for p in &pf {
        across += p.f.dot(n).abs();
        inplane += (p.f - n * p.f.dot(n)).length();
        total += p.f.length();
    }
    if let Some(a) = weight {
        let m = mat.density() * faced.2 * area * t;
        across += (a * m).dot(n).abs();
        inplane += (a * m - n * (a * m).dot(n)).length();
        total += (a * m).length();
    }
    // A force in its plane acting off the mid-plane (on a face) also bends it across: its
    // moment about the mid-plane.
    let mid = origin.dot(n);
    let ecc = |p: &super::beam::PF| p.at.dot(n) - mid;
    let off: f64 = pf.iter().map(|p| ecc(p).abs() * (p.f - n * p.f.dot(n)).length()).sum();
    let bend = across > 1e-6 * total || off > 1e-6 * total * t;
    let memb = inplane > 1e-6 * total;
    if !bend && !memb {
        return Err("nothing loads it in this case".into());
    }
    // Limbs about as wide as thick are bars, not plates: bent across they twist far more easily than
    // a plate does. (In its own plane nothing twists.)
    let round: f64 = segs.iter().map(|(a, b): &((f64, f64), (f64, f64))| (a.0 - b.0).dhypot(a.1 - b.1)).sum();
    let wide = 2.0 * area / round.max(1e-9);
    if bend && wide < 2.5 * t {
        return Err(format!("its limbs are about {} mm wide and {} mm thick: bars rather than a plate", g(wide), g(t)));
    }
    let q2 = |p: Vec3| ((p - origin).dot(u), (p - origin).dot(v));
    // Outline mesh: the boundary as constraints, refined to elements about half the thickness.
    let mut h = 0.5 * t;
    let min_h = (area / (0.43 * MAX_TRIS as f64)).sqrt();
    h = h.max(min_h) * coarser;
    let mut cdt: ConstrainedDelaunayTriangulation<Point2<f64>> = ConstrainedDelaunayTriangulation::new();
    for (a, b) in segs {
        if (a.0 - b.0).abs() + (a.1 - b.1).abs() < 1e-9 {
            continue;
        }
        let (Ok(ha), Ok(hb)) = (cdt.insert(Point2::new(a.0, a.1)), cdt.insert(Point2::new(b.0, b.1))) else { return Err("its outline could not be meshed".into()) };
        if ha != hb && cdt.can_add_constraint(ha, hb) {
            cdt.add_constraint(ha, hb);
        }
    }
    let params = spade::RefinementParameters::<f64>::new()
        .exclude_outer_faces(true)
        .with_max_allowed_area(0.433 * h * h)
        .with_angle_limit(spade::AngleLimit::from_deg(25.0))
        .with_max_additional_vertices(4 * MAX_TRIS);
    let res = cdt.refine(params);
    let outer: std::collections::HashSet<_> = res.excluded_faces.iter().copied().collect();
    let pts: Vec<(f64, f64)> = cdt.vertices().map(|vh| (vh.position().x, vh.position().y)).collect();
    let mut tris: Vec<[usize; 3]> = Vec::new();
    for f in cdt.inner_faces() {
        if outer.contains(&f.fix()) {
            continue;
        }
        let vs = f.vertices();
        let ix = [vs[0].fix().index(), vs[1].fix().index(), vs[2].fix().index()];
        let (a, b, c) = (pts[ix[0]], pts[ix[1]], pts[ix[2]]);
        let ar = 0.5 * ((b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0));
        if ar.abs() < 1e-12 {
            continue;
        }
        tris.push(if ar > 0.0 { ix } else { [ix[0], ix[2], ix[1]] });
    }
    let mesh_area: f64 = tris.iter().map(|t| 0.5 * ((pts[t[1]].0 - pts[t[0]].0) * (pts[t[2]].1 - pts[t[0]].1) - (pts[t[1]].1 - pts[t[0]].1) * (pts[t[2]].0 - pts[t[0]].0))).sum();
    if tris.is_empty() || (mesh_area - area).abs() > 0.01 * area {
        return Err("its outline could not be meshed as one region".into());
    }
    // Edges: global numbering and normals (from the lower vertex index to the higher, turned
    // a quarter turn clockwise).
    let mut edge_id: HashMap<(usize, usize), usize> = HashMap::new();
    let mut edge_v: Vec<(usize, usize)> = Vec::new();
    let mut edge_count: Vec<u32> = Vec::new();
    let mut elems: Vec<Elem> = Vec::with_capacity(tris.len());
    for tv in &tris {
        let mut e = [0usize; 3];
        for k in 0..3 {
            let (a, b) = (tv[(k + 1) % 3], tv[(k + 2) % 3]);
            let kk = (a.min(b), a.max(b));
            let id = *edge_id.entry(kk).or_insert_with(|| {
                edge_v.push(kk);
                edge_count.push(0);
                edge_v.len() - 1
            });
            edge_count[id] += 1;
            e[k] = id;
        }
        let (a, b, c) = (pts[tv[0]], pts[tv[1]], pts[tv[2]]);
        let ar = 0.5 * ((b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0));
        let cen = ((a.0 + b.0 + c.0) / 3.0, (a.1 + b.1 + c.1) / 3.0);
        let l = ar.abs().sqrt().max(1e-9);
        let mut el = Elem { v: *tv, e, c: cen, l, ginv: [[0.0; 6]; 6], area: ar };
        let mut gm = [[0.0; 6]; 6];
        for k in 0..3 {
            gm[k] = el.mono(pts[tv[k]]);
        }
        for k in 0..3 {
            let (ia, ib) = edge_v[e[k]];
            let (pa, pb) = (pts[ia], pts[ib]);
            let (tx, ty) = (pb.0 - pa.0, pb.1 - pa.1);
            let tl = (tx * tx + ty * ty).sqrt();
            let (nx, ny) = (ty / tl, -tx / tl);
            let m = ((pa.0 + pb.0) / 2.0, (pa.1 + pb.1) / 2.0);
            let (x, y) = ((m.0 - cen.0) / l, (m.1 - cen.1) / l);
            gm[3 + k] = [0.0, nx / l, ny / l, 2.0 * x * nx / l, (y * nx + x * ny) / l, 2.0 * y * ny / l];
        }
        el.ginv = invert6(gm).ok_or("a plate element came out degenerate")?;
        elems.push(el);
    }
    let nv = pts.len();
    let ndof = nv + edge_v.len();
    // Held: boundary edges on a held face (an edge face) or under one (a flat side).
    let boundary: Vec<usize> = (0..edge_v.len()).filter(|&i| edge_count[i] == 1).collect();
    // Each boundary edge's outline segment (the part's own facet, before the mesh cut it). A
    // segment is held when its ends lie on a held face and its middle does to within a chord's
    // sag: a round face (a screw hole, a rounded end) is faceted one way in the part's mesh and
    // another in the held face's, and a coarse chord's middle sits inside the round by up to a
    // few hundredths of its length, while its ends are on it.
    let seg_of: Vec<usize> = boundary
        .iter()
        .map(|&bi| {
            let (a, b) = edge_v[bi];
            let m = ((pts[a].0 + pts[b].0) / 2.0, (pts[a].1 + pts[b].1) / 2.0);
            (0..segs.len()).min_by(|&i, &j| seg_dist(m, segs[i].0, segs[i].1).total_cmp(&seg_dist(m, segs[j].0, segs[j].1))).unwrap_or(0)
        })
        .collect();
    let mut fixed = vec![false; ndof];
    let mut held_v = vec![false; nv];
    let mut held_e = vec![false; edge_v.len()];
    let mut any_held = false;
    let mut held_names: Vec<String> = Vec::new();
    for s in case.supports.iter().filter(|s| s.part == pm.name) {
        let mut wall: Vec<((f64, f64), (f64, f64))> = Vec::new();
        let mut cap: Vec<[(f64, f64); 3]> = Vec::new();
        for (tr, nn) in s.faces.triangles.iter().zip(&s.faces.normals) {
            let q = [q2(tr[0]), q2(tr[1]), q2(tr[2])];
            if nn.dot(n).abs() > 0.99 {
                cap.push(q);
            } else {
                // A face across the thickness projects to a line: its longest edge.
                let ls = [(q[0], q[1]), (q[1], q[2]), (q[2], q[0])];
                let len = |s: &((f64, f64), (f64, f64))| (s.0.0 - s.1.0).dhypot(s.0.1 - s.1.1);
                wall.extend(ls.iter().max_by(|a, b| len(a).total_cmp(&len(b))).copied());
            }
        }
        let mut held_here = false;
        let on = |p: (f64, f64), tol: f64| wall.iter().any(|(x, y)| seg_dist(p, *x, *y) <= tol);
        let seg_held: Vec<bool> = segs
            .iter()
            .map(|(a, b)| {
                let len = (a.0 - b.0).dhypot(a.1 - b.1);
                let base = 1e-3 * t + 1e-6;
                on(*a, base.max(0.02 * len)) && on(*b, base.max(0.02 * len)) && on(((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0), base.max(0.08 * len))
            })
            .collect();
        for (bk, &bi) in boundary.iter().enumerate() {
            let (a, b) = edge_v[bi];
            if seg_held[seg_of[bk]] {
                held_e[bi] = true;
                held_v[a] = true;
                held_v[b] = true;
                held_here = true;
            }
        }
        if !cap.is_empty() {
            for (i, p) in pts.iter().enumerate() {
                if cap.iter().any(|c| in_tri(*p, c[0], c[1], c[2])) {
                    held_v[i] = true;
                    held_here = true;
                }
            }
            for (k, &(a, b)) in edge_v.iter().enumerate() {
                if held_v[a] && held_v[b] {
                    let m = ((pts[a].0 + pts[b].0) / 2.0, (pts[a].1 + pts[b].1) / 2.0);
                    if cap.iter().any(|c| in_tri(m, c[0], c[1], c[2])) {
                        held_e[k] = true;
                    }
                }
            }
        }
        if held_here {
            any_held = true;
            held_names.push(format!("`{}`", s.what));
        }
    }
    if !any_held {
        return Err("its supports are not on its edges or its flat sides".into());
    }
    for i in 0..nv {
        fixed[i] = held_v[i];
    }
    for k in 0..edge_v.len() {
        fixed[nv + k] = held_e[k];
    }
    // Free dofs, ordered to keep the band narrow.
    let free: Vec<usize> = (0..ndof).filter(|&d| !fixed[d]).collect();
    if free.is_empty() {
        return Err("it is held all over: nothing bends".into());
    }
    let mut fid = vec![usize::MAX; ndof];
    for (k, &d) in free.iter().enumerate() {
        fid[d] = k;
    }
    let dofs_of = |el: &Elem| [el.v[0], el.v[1], el.v[2], nv + el.e[0], nv + el.e[1], nv + el.e[2]];
    let mut adj: Vec<Vec<usize>> = vec![Vec::new(); free.len()];
    for el in &elems {
        let ds = dofs_of(el);
        for &a in &ds {
            for &b in &ds {
                if a != b && fid[a] != usize::MAX && fid[b] != usize::MAX {
                    adj[fid[a]].push(fid[b]);
                }
            }
        }
    }
    for a in &mut adj {
        a.sort_unstable();
        a.dedup();
    }
    let order = rcm(&adj);
    let mut pos = vec![0usize; free.len()];
    for (k, &x) in order.iter().enumerate() {
        pos[x] = k;
    }
    let nf = free.len();
    let mut first: Vec<usize> = (0..nf).collect();
    for (x, nb) in adj.iter().enumerate() {
        for &y in nb {
            let (a, b) = (pos[x], pos[y]);
            if b < a {
                first[a] = first[a].min(b);
            }
        }
    }
    let bend_work: f64 = first.iter().enumerate().map(|(i, f)| ((i - f) as f64).powi(2)).sum::<f64>() / 2.0;
    // In-plane: the same nodes (corners and edge middles), two displacements each, so a band
    // twice as wide over twice the rows (about 8 times the work), allowed twice the work.
    let (work, allowed) = match (bend, memb) {
        (true, false) => (bend_work, MAX_FACTOR_WORK),
        (false, true) => (8.0 * bend_work, 2.0 * MAX_FACTOR_WORK),
        _ => (9.0 * bend_work, 2.0 * MAX_FACTOR_WORK),
    };
    if work > allowed && coarser < 8.0 {
        return solve_at(pm, mesh, case, mat, coarser * (work / allowed).dpowf(0.25).clamp(1.2, 2.0));
    }
    let first_m: Vec<usize> = if memb { first.iter().flat_map(|&f| [2 * f, 2 * f]).collect() } else { Vec::new() };
    let mut k = Skyline::new(if bend { first } else { vec![0; 0] });
    // Material: bending stiffness in the plate's plane.
    let e_mod = mat.e_along(u).min(mat.e_along(v));
    let nu = mat.m.poisson;
    let dd = e_mod * t.powi(3) / (12.0 * (1.0 - nu * nu));
    // How much of each element is the solid walls round the outline, and with them what it bends,
    // stretches and weighs of the solid plate.
    let made: Vec<(f64, f64, f64)> = match &mat.core {
        None => vec![(1.0, 1.0, 1.0); elems.len()],
        Some(core) => {
            let out: Vec<_> = segs.iter().map(|&(a, b)| {
                let (d, l) = ((b.0 - a.0, b.1 - a.1), ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt().max(1e-12));
                let w = u * (d.1 / l) - v * (d.0 / l);
                (a, b, core.wall([w.x, w.y, w.z]))
            }).collect();
            let most = core.sides.max(core.flats);
            elems.iter().map(|el| {
                let vs = el.v.map(|i| pts[i]);
                let r = vs.iter().map(|p| ((p.0 - el.c.0).powi(2) + (p.1 - el.c.1).powi(2)).sqrt()).fold(0.0, f64::max);
                let near: Vec<_> = out.iter().filter(|(a, b, _)| seg_dist(el.c, *a, *b) < r + most).collect();
                let mut wall = 0.0;
                // The middles of the 16 triangles it cuts into.
                for i in 0..4 {
                    for j in 0..4 - i {
                        for turned in 0..=usize::from(i + j < 3) {
                            let third = (1 + turned) as f64 / 3.0;
                            let (p, q) = ((i as f64 + third) / 4.0, (j as f64 + third) / 4.0);
                            let s = 1.0 - p - q;
                            let at = (s * vs[0].0 + p * vs[1].0 + q * vs[2].0, s * vs[0].1 + p * vs[1].1 + q * vs[2].1);
                            wall += f64::from(near.iter().any(|(a, b, w)| seg_dist(at, *a, *b) < *w)) / 16.0;
                        }
                    }
                }
                let of = |x: f64| wall + (1.0 - wall) * x;
                (of(faced.0), of(faced.1), of(faced.2))
            }).collect()
        }
    };
    let dmat = [[dd, dd * nu, 0.0], [dd * nu, dd, 0.0], [0.0, 0.0, dd * (1.0 - nu) / 2.0]];
    let row = |d: usize| if fid[d] == usize::MAX { None } else { Some(pos[fid[d]]) };
    for (el, made) in elems.iter().zip(&made).filter(|_| bend) {
        let b = el.b();
        let ds = dofs_of(el);
        for i in 0..6 {
            let Some(ri) = row(ds[i]) else { continue };
            for j in 0..=i {
                let Some(rj) = row(ds[j]) else { continue };
                let mut s = 0.0;
                for p in 0..3 {
                    for q in 0..3 {
                        s += b[p][i] * dmat[p][q] * b[q][j];
                    }
                }
                let x = made.0 * s * el.area.abs();
                k.add(ri, rj, x);
            }
        }
    }
    // The element a point lies in (or the nearest, within a thickness of the outline), by a
    // grid of the elements' boxes.
    let (glo, cell) = {
        let (mut x0, mut y0) = (f64::INFINITY, f64::INFINITY);
        for p in &pts {
            x0 = x0.min(p.0);
            y0 = y0.min(p.1);
        }
        ((x0 - t, y0 - t), (2.0 * h).max(t))
    };
    let cell_of = |p: (f64, f64)| (((p.0 - glo.0) / cell).floor() as i64, ((p.1 - glo.1) / cell).floor() as i64);
    let mut grid: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
    for (i, el) in elems.iter().enumerate() {
        let vs = [pts[el.v[0]], pts[el.v[1]], pts[el.v[2]]];
        let lo = cell_of((vs.iter().map(|p| p.0).fold(f64::INFINITY, f64::min) - t, vs.iter().map(|p| p.1).fold(f64::INFINITY, f64::min) - t));
        let hi = cell_of((vs.iter().map(|p| p.0).fold(f64::NEG_INFINITY, f64::max) + t, vs.iter().map(|p| p.1).fold(f64::NEG_INFINITY, f64::max) + t));
        for gx in lo.0..=hi.0 {
            for gy in lo.1..=hi.1 {
                grid.entry((gx, gy)).or_default().push(i);
            }
        }
    }
    let find = |p: (f64, f64)| -> Option<usize> {
        let mut best: Option<(f64, usize)> = None;
        for &i in grid.get(&cell_of(p)).map(|v| v.as_slice()).unwrap_or(&[]) {
            let el = &elems[i];
            let (a, b, c) = (pts[el.v[0]], pts[el.v[1]], pts[el.v[2]]);
            if in_tri(p, a, b, c) {
                return Some(i);
            }
            let d = seg_dist(p, a, b).min(seg_dist(p, b, c)).min(seg_dist(p, c, a));
            if best.is_none_or(|bb| d < bb.0) {
                best = Some((d, i));
            }
        }
        best.filter(|b| b.0 <= t).map(|b| b.1)
    };
    let apply = |p: (f64, f64), fz: f64, f: &mut Vec<f64>| -> bool {
        let Some(ei) = find(p) else { return false };
        let el = &elems[ei];
        let sh = el.shape(p);
        for (j, d) in dofs_of(el).into_iter().enumerate() {
            if let Some(r) = row(d) {
                f[r] += fz * sh[j];
            }
        }
        true
    };
    // A force (fu, fv) in its plane at height z0 above the mid-plane: a point there moves
    // -z0 ∇w in the plane, so its work is -z0 (fu, fv) · ∇w.
    let apply_couple = |p: (f64, f64), z0: f64, fu: f64, fv: f64, f: &mut Vec<f64>| {
        let Some(ei) = find(p) else { return };
        let el = &elems[ei];
        let (x, y) = ((p.0 - el.c.0) / el.l, (p.1 - el.c.1) / el.l);
        let dx = [0.0, 1.0, 0.0, 2.0 * x, y, 0.0];
        let dy = [0.0, 0.0, 1.0, 0.0, x, 2.0 * y];
        for (j, d) in dofs_of(el).into_iter().enumerate() {
            if let Some(r) = row(d) {
                let gx: f64 = (0..6).map(|i| dx[i] * el.ginv[i][j]).sum::<f64>() / el.l;
                let gy: f64 = (0..6).map(|i| dy[i] * el.ginv[i][j]).sum::<f64>() / el.l;
                f[r] -= z0 * (fu * gx + fv * gy);
            }
        }
    };
    for p in &pf {
        if find(q2(p.at)).is_none() {
            return Err(format!("a load acts at {}, off the plate's outline", fmt_pt(p.at)));
        }
    }
    let mut x = vec![0.0; ndof];
    if bend {
        let mut f = vec![0.0; nf];
        for p in &pf {
            apply(q2(p.at), p.f.dot(n), &mut f);
            if ecc(p).abs() > 1e-9 {
                apply_couple(q2(p.at), ecc(p), p.f.dot(u), p.f.dot(v), &mut f);
            }
        }
        if let Some(a) = weight {
            let rho = mat.density();
            for (el, made) in elems.iter().zip(&made) {
                let fz = (a * (made.2 * rho * t * el.area.abs())).dot(n);
                apply(el.c, fz, &mut f);
            }
        }
        if k.factor().is_none() {
            return Err("its supports leave it free to tip across its thickness (held along one straight line only at a point or two)".into());
        }
        k.solve(&mut f);
        for (d, &kf) in fid.iter().enumerate() {
            if kf != usize::MAX {
                x[d] = f[pos[kf]];
            }
        }
    }
    // In its plane: plane stress on quadratic triangles (6 nodes: the corners and the edge
    // middles, the same nodes as the bending dofs), solved the same way. `um[2 node + c]`.
    let mut um = vec![0.0; 2 * ndof];
    let plane = PlaneStress { e: e_mod, nu };
    if memb {
        let mut km = Skyline::new(first_m);
        let mut fm = vec![0.0; 2 * nf];
        let mrow = |d: usize, c: usize| if fid[d] == usize::MAX { None } else { Some(2 * pos[fid[d]] + c) };
        for (el, made) in elems.iter().zip(&made) {
            let ke = PlaneStress { e: made.1 * e_mod, nu }.stiffness(&lst_geom(el, &pts), t);
            let ds = dofs_of(el);
            for i in 0..12 {
                let Some(ri) = mrow(ds[i / 2], i % 2) else { continue };
                for j in 0..12 {
                    let Some(rj) = mrow(ds[j / 2], j % 2) else { continue };
                    if rj <= ri {
                        km.add(ri, rj, ke[i][j]);
                    }
                }
            }
        }
        let put = |p: (f64, f64), fu: f64, fv: f64, fm: &mut Vec<f64>| {
            let Some(ei) = find(p) else { return };
            let el = &elems[ei];
            let sh = lst_shape(&lst_geom(el, &pts), p);
            for (j, d) in dofs_of(el).into_iter().enumerate() {
                if let Some(r) = mrow(d, 0) {
                    fm[r] += fu * sh[j];
                    fm[r + 1] += fv * sh[j];
                }
            }
        };
        for p in &pf {
            put(q2(p.at), p.f.dot(u), p.f.dot(v), &mut fm);
        }
        if let Some(a) = weight {
            // A uniform load on a quadratic triangle goes to its edge middles, a third each.
            let rho = mat.density();
            for (el, made) in elems.iter().zip(&made) {
                let w = a * (made.2 * rho * t * el.area.abs());
                for k3 in 0..3 {
                    if let Some(r) = mrow(nv + el.e[k3], 0) {
                        fm[r] += w.dot(u) / 3.0;
                        fm[r + 1] += w.dot(v) / 3.0;
                    }
                }
            }
        }
        if km.factor().is_none() {
            return Err("its supports leave it free to slide or turn in its own plane (held at one point only)".into());
        }
        km.solve(&mut fm);
        for (d, &kf) in fid.iter().enumerate() {
            if kf != usize::MAX {
                um[2 * d] = fm[2 * pos[kf]];
                um[2 * d + 1] = fm[2 * pos[kf] + 1];
            }
        }
    }
    // Stresses per element: 6 M / t² on the faces.
    let point_loads: Vec<(f64, f64)> = case.loads.iter().filter(|l| l.part == pm.name && l.kind == LoadKind::Force && !l.spread).map(|l| q2(l.point)).collect();
    let free_edge_end: Vec<(f64, f64)> = {
        // Ends of clamped runs: a held boundary vertex on a boundary edge that is not held.
        let mut out = Vec::new();
        for &bi in &boundary {
            if held_e[bi] {
                continue;
            }
            let (a, b) = edge_v[bi];
            for c in [a, b] {
                if held_v[c] {
                    out.push(pts[c]);
                }
            }
        }
        out
    };
    let near_load = 2.0 * t.max(h);
    let near_clamp = t.max(1.5 * h);
    // Sharp inside corners of the outline (it turns back on itself by more than 25 degrees at
    // one point, material on the left of each run): the plate's stress there has no finite
    // value and grows as the elements shrink, as FEA's does at a sharp inside edge.
    let inside: Vec<(f64, f64)> = {
        let key = |p: (f64, f64)| ((p.0 * 1e5).round() as i64, (p.1 * 1e5).round() as i64);
        let from: HashMap<(i64, i64), (f64, f64)> = segs.iter().map(|(a, b)| (key(*a), (b.0 - a.0, b.1 - a.1))).collect();
        let mut out = Vec::new();
        for (a, b) in segs.iter() {
            let d1 = (b.0 - a.0, b.1 - a.1);
            let Some(d2) = from.get(&key(*b)) else { continue };
            let turn = (d1.0 * d2.1 - d1.1 * d2.0).datan2(d1.0 * d2.0 + d1.1 * d2.1);
            if turn < -25f64.to_radians() {
                out.push(*b);
            }
        }
        out.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
        out
    };
    let near_inside = 2.0 * h;
    let mut peak_inside: Option<(f64, usize)> = None;
    let mut peak: Option<(f64, usize, Vec3)> = None;
    let mut peak_load: Option<(f64, usize)> = None;
    let mut peak_clamp: Option<(f64, usize)> = None;
    for (i, el) in elems.iter().enumerate() {
        let b = el.b();
        let ds = dofs_of(el);
        let mut kap = [0.0; 3];
        for p in 0..3 {
            kap[p] = (0..6).map(|j| b[p][j] * x[ds[j]]).sum();
        }
        let m: Vec<f64> = (0..3).map(|p| (0..3).map(|q| dmat[p][q] * kap[q]).sum()).collect();
        // (Its faces are solid.)
        let s = 6.0 / (t * t);
        let (bx, by, bxy) = (s * m[0], s * m[1], s * m[2]);
        // The faces' stress: the bending stress on each face plus the in-plane stress (largest at
        // the element's corners or middle).
        let mut top = (0.0f64, (bx, by, bxy));
        let samples: Vec<[f64; 3]> = if memb {
            let gm = lst_geom(el, &pts);
            [(1.0, 0.0, 0.0), (0.0, 1.0, 0.0), (0.0, 0.0, 1.0), (1.0 / 3.0, 1.0 / 3.0, 1.0 / 3.0)].iter().map(|l| plane.stress(&gm, *l, &ds.map(|d| (um[2 * d], um[2 * d + 1])))).collect()
        } else {
            vec![[0.0; 3]]
        };
        for sm in &samples {
            for side in [1.0, -1.0] {
                let (a, b, c) = (sm[0] + side * bx, sm[1] + side * by, sm[2] + side * bxy);
                let q = (a * a + b * b - a * b + 3.0 * c * c).sqrt();
                if q > top.0 {
                    top = (q, (a, b, c));
                }
            }
        }
        let (vm, (sx, sy, txy)) = top;
        let c = el.c;
        let dist_to = |ps: &[(f64, f64)]| ps.iter().map(|p| ((p.0 - c.0).powi(2) + (p.1 - c.1).powi(2)).sqrt()).fold(f64::INFINITY, f64::min);
        if dist_to(&point_loads) < near_load {
            if peak_load.is_none_or(|p| vm > p.0) {
                peak_load = Some((vm, i));
            }
            continue;
        }
        if dist_to(&free_edge_end) < near_clamp {
            if peak_clamp.is_none_or(|p| vm > p.0) {
                peak_clamp = Some((vm, i));
            }
            continue;
        }
        if dist_to(&inside) < near_inside {
            if peak_inside.is_none_or(|p| vm > p.0) {
                peak_inside = Some((vm, i));
            }
            continue;
        }
        if peak.is_none_or(|p| vm > p.0) {
            let th = 0.5 * (2.0 * txy).datan2(sx - sy);
            let (s1, s2) = (0.5 * (sx + sy) + ((0.5 * (sx - sy)).powi(2) + txy * txy).sqrt(), 0.5 * (sx + sy) - ((0.5 * (sx - sy)).powi(2) + txy * txy).sqrt());
            let th = if s1.abs() >= s2.abs() { th } else { th + std::f64::consts::FRAC_PI_2 };
            peak = Some((vm, i, u * th.dcos() + v * th.dsin()));
        }
    }
    let at3 = |p: (f64, f64)| origin + u * p.0 + v * p.1;
    let mut notes = Vec::new();
    // Nothing away from the loads and clamp ends: the largest of those is the figure.
    let (vm, pe, dir) = match peak {
        Some(p) => p,
        None => {
            let (v0, i) = peak_inside.or(peak_clamp).or(peak_load).ok_or("no plate elements away from its loads")?;
            (v0, i, u)
        }
    };
    if let Some((vl, il)) = peak_load
        && vl > vm
    {
        notes.push(format!(
            "under the point load at {} the plate model's stress ({} MPa) is set by its element size, not by the part (a point load bends a plate without limit right under it); judged {} mm and more from it. To judge the stress where it bears, spread the load over the face or pad it rests on",
            fmt_pt(at3(elems[il].c)),
            g(vl),
            g(near_load)
        ));
    }
    // A sharp inside corner well over the rest: round it (the figure is away from it); else
    // it is the peak.
    let (mut vm, mut pe, mut dir) = (vm, pe, dir);
    if let Some((vi, ii)) = peak_inside {
        if vi > 1.15 * vm {
            notes.push(format!(
                "warning: at a sharp inside corner of its outline near {} the stress has no finite value (the plate model shows {} MPa, and it rises as the elements shrink): round that corner; the figures here are from {} mm and more away from it",
                fmt_pt(at3(inside.iter().copied().min_by(|a, b| (a.0 - elems[ii].c.0).dhypot(a.1 - elems[ii].c.1).total_cmp(&(b.0 - elems[ii].c.0).dhypot(b.1 - elems[ii].c.1))).unwrap_or(elems[ii].c))),
                g(vi),
                g((near_inside * 10.0).round() / 10.0)
            ));
        } else if vi > vm {
            (vm, pe, dir) = (vi, ii, dir);
        }
    }
    if let Some((vc, ic)) = peak_clamp
        && vc > 1.15 * vm
    {
        notes.push(format!(
            "at the end of a held edge near {} a perfectly rigid clamp makes a spike ({} MPa) a real mount spreads out; judged {} mm and more from the ends of held edges",
            fmt_pt(at3(elems[ic].c)),
            g(vc),
            g(near_clamp)
        ));
    }
    // Each corner's movement: across it, and in its plane.
    let disp = |i: usize| n * x[i] + u * um[2 * i] + v * um[2 * i + 1];
    let (mut dmax, mut dv) = (0.0f64, 0usize);
    for i in 0..nv {
        if disp(i).length() > dmax {
            dmax = disp(i).length();
            dv = i;
        }
    }
    let wmax = x[..nv].iter().fold(0.0f64, |a, w| a.max(w.abs()));
    if wmax > 0.5 * t {
        notes.push(format!("deflection {} mm is over half its {} mm thickness: linear theory is off (it stiffens as it bends, a membrane), so the figures are a sign, not a size", g(wmax), g(t)));
    }
    let yld = mat.yield_along(dir);
    let field = Field { origin, u, v, pts: pts.clone(), tris: tris.clone(), w: x[..nv].to_vec(), uv: if memb { (0..nv).map(|i| (um[2 * i], um[2 * i + 1])).collect() } else { Vec::new() } };
    let tier = format!("reduced: flat plate {} mm thick, {} plate elements on its outline", g(t), crate::digest::thousands(elems.len() as f64));
    let hs = g((h * 10.0).round() / 10.0);
    let assumptions = vec![
        match (bend, memb) {
            (true, false) => format!("Kirchhoff plate bending (Morley elements about {hs} mm across), one thickness {} mm across {}", g(t), super::mat::side_name(n)),
            (false, true) => format!("plane stress in its plane (quadratic triangles about {hs} mm across), one thickness {} mm across {}", g(t), super::mat::side_name(n)),
            _ => format!("Kirchhoff plate bending for the forces across it plus plane stress for those in its plane, added on its faces (elements about {hs} mm across), one thickness {} mm across {}", g(t), super::mat::side_name(n)),
        },
        format!("E {} MPa in its plane ({})", g(e_mod), mat.m.name),
        format!("clamped along {}", held_names.join(", ")),
        match (bend, memb) {
            (true, false) => "linear elastic, small deflection; forces across it only (none in its plane)".into(),
            (false, true) => "linear elastic, small deflection; forces in its plane only (a thin part loaded on edge can also buckle sideways, which this does not model)".into(),
            _ => "linear elastic, small deflection (a thin part loaded on edge can also buckle sideways, which this does not model)".into(),
        },
    ];
    Ok(Answer {
        tier,
        off: (Some(0.0), Some(0.0)),
        lasts: None,
        lasts_off: None,
        buckling_off: Some(0.0),
        leans: Default::default(),
        fea: false,
        max_defl: dmax,
        defl_at: at3(pts[dv]),
        defl_dir: disp(dv).try_normalized().unwrap_or(n),
        stress: vm,
        stress_at: at3(elems[pe].c),
        stress_dir: dir,
        layer_tension: None,
        weakest: None,
        safety: if vm > 0.0 { yld / vm } else { f64::INFINITY },
        safety_why: format!("against {} yield {} MPa in its plane{}", mat.m.name, g(yld), mat.way_note(dir)),
        assumptions,
        notes,
        probe: Probe::Plate(Box::new(field)),
        buckling: None,
        corners: Vec::new(),
    })
}
