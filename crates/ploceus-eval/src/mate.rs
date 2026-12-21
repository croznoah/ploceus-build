//! Mates: parts placed by their relation to other parts, not by hand.
//!
//! ```text
//! assembly {
//!   mate lid.rim to base.rim          // faces touch, facing each other
//!   pcb on box.posts.top              // the part's underside on those faces
//!   align pcb.mount to box.pilots     // axes of holes, pins and bosses on each other
//!   align lid.side(+x) to box.side(+x)  // faces named: flush (same way, same plane)
//! }
//! ```
//! The part named first moves (`lid`, `pcb`); what it is mated to stays. All the lines that
//! move one part are solved together as one rigid placement (6 numbers) by least squares
//! with minimum-norm steps, so motion the lines leave free stays as built. What stays free is
//! reported (slides along x and y, turns about z); a face contact (`mate`, `on`) with its plane
//! still free is centred on the face it is mated to. Lines that cannot all hold are found by
//! leaving each out in turn: the later one is refused (E0711), saying how far off it is.
//!
//! Mates are solved where the `assembly` block is (every part above it is built); a part
//! defined after the block is placed once the file is read. Parts placed by mates can be
//! mated to in turn (a lid on a box placed on a base): they are solved in that order.

use crate::value::{FaceSel, PartRef, Value, split_copy};
use crate::{Ev, Fail, Model};
use ploceus_geom::{Frame, Surface, Vec3, v3};
use ploceus_kernel::{FaceId, face_area_centroid};
use ploceus_lang::ast::{Clause, Expr, ExprKind, File, Item, Statement};
use ploceus_lang::units::trim;
use ploceus_lang::{Diag, Span};

// ---------------------------------------------------------------------------------------------
// Small linear algebra: 3x3 rotations, the 6x6 normal equations and their eigenvectors.

pub(crate) type M3 = [[f64; 3]; 3];
pub(crate) const I3: M3 = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

pub(crate) fn mv(m: &M3, v: Vec3) -> Vec3 {
    v3(m[0][0] * v.x + m[0][1] * v.y + m[0][2] * v.z, m[1][0] * v.x + m[1][1] * v.y + m[1][2] * v.z, m[2][0] * v.x + m[2][1] * v.y + m[2][2] * v.z)
}
pub(crate) fn mtv(m: &M3, v: Vec3) -> Vec3 {
    v3(m[0][0] * v.x + m[1][0] * v.y + m[2][0] * v.z, m[0][1] * v.x + m[1][1] * v.y + m[2][1] * v.z, m[0][2] * v.x + m[1][2] * v.y + m[2][2] * v.z)
}
pub(crate) fn mm(a: &M3, b: &M3) -> M3 {
    let mut o = [[0.0; 3]; 3];
    for i in 0..3 {
        for j in 0..3 {
            o[i][j] = (0..3).map(|k| a[i][k] * b[k][j]).sum();
        }
    }
    o
}
/// Rotation by the vector `w` (axis times angle, radians).
pub(crate) fn rot(w: Vec3) -> M3 {
    let th = w.length();
    if th < 1e-15 {
        return I3;
    }
    let k = w / th;
    let (s, c) = th.sin_cos();
    let col = |e: Vec3| e * c + k.cross(e) * s + k * (k.dot(e) * (1.0 - c));
    let (x, y, z) = (col(Vec3::X), col(Vec3::Y), col(Vec3::Z));
    [[x.x, y.x, z.x], [x.y, y.y, z.y], [x.z, y.z, z.z]]
}
/// The angle of a rotation, radians.
pub(crate) fn angle_of(m: &M3) -> f64 {
    ((m[0][0] + m[1][1] + m[2][2] - 1.0) / 2.0).clamp(-1.0, 1.0).acos()
}
/// The shortest rotation taking unit `a` to unit `b` (a half turn about a perpendicular, picked
/// from the world axes, when they are opposite).
pub(crate) fn rot_between(a: Vec3, b: Vec3) -> M3 {
    let c = a.cross(b);
    let d = a.dot(b).clamp(-1.0, 1.0);
    if c.length() < 1e-9 {
        if d > 0.0 {
            return I3;
        }
        let p = [Vec3::X, Vec3::Y, Vec3::Z].into_iter().map(|e| e - a * e.dot(a)).fold(Vec3::ZERO, |best, e| if e.length() > best.length() { e } else { best });
        return rot(p.normalized() * std::f64::consts::PI);
    }
    rot(c.normalized() * c.length().atan2(d))
}
fn orthonormalize(m: &mut M3) {
    let col = |m: &M3, j: usize| v3(m[0][j], m[1][j], m[2][j]);
    let x = col(m, 0).normalized();
    let y = (col(m, 1) - x * x.dot(col(m, 1))).normalized();
    let z = x.cross(y);
    for (j, c) in [x, y, z].into_iter().enumerate() {
        m[0][j] = c.x;
        m[1][j] = c.y;
        m[2][j] = c.z;
    }
}

/// Solve the symmetric positive system `a x = b` (n ≤ 6) by Cholesky with a small ridge.
fn solve_sym(a: &[[f64; 6]; 6], b: &[f64; 6], n: usize) -> [f64; 6] {
    let mut l = [[0.0; 6]; 6];
    let scale = (0..n).map(|i| a[i][i].abs()).fold(0.0, f64::max).max(1e-30);
    for i in 0..n {
        for j in 0..=i {
            let mut s = a[i][j];
            if i == j {
                s += 1e-10 * scale;
            }
            for k in 0..j {
                s -= l[i][k] * l[j][k];
            }
            if i == j {
                l[i][i] = s.max(1e-300).sqrt();
            } else {
                l[i][j] = s / l[j][j];
            }
        }
    }
    let mut y = [0.0; 6];
    for i in 0..n {
        let mut s = b[i];
        for k in 0..i {
            s -= l[i][k] * y[k];
        }
        y[i] = s / l[i][i];
    }
    let mut x = [0.0; 6];
    for i in (0..n).rev() {
        let mut s = y[i];
        for k in i + 1..n {
            s -= l[k][i] * x[k];
        }
        x[i] = s / l[i][i];
    }
    x
}

/// Eigenvalues and eigenvectors (columns) of a symmetric 6x6 matrix, by Jacobi rotations.
fn eigen6(a: &[[f64; 6]; 6]) -> ([f64; 6], [[f64; 6]; 6]) {
    let mut a = *a;
    let mut v = [[0.0; 6]; 6];
    for (i, row) in v.iter_mut().enumerate() {
        row[i] = 1.0;
    }
    for _ in 0..100 {
        let off: f64 = (0..6).flat_map(|i| (0..6).filter(move |&j| j != i).map(move |j| (i, j))).map(|(i, j)| a[i][j] * a[i][j]).sum();
        if off < 1e-28 {
            break;
        }
        for p in 0..6 {
            for q in p + 1..6 {
                if a[p][q].abs() < 1e-300 {
                    continue;
                }
                let th = (a[q][q] - a[p][p]) / (2.0 * a[p][q]);
                let t = th.signum() / (th.abs() + (th * th + 1.0).sqrt());
                let t = if th == 0.0 { 1.0 } else { t };
                let c = 1.0 / (t * t + 1.0).sqrt();
                let s = t * c;
                for k in 0..6 {
                    let (akp, akq) = (a[k][p], a[k][q]);
                    a[k][p] = c * akp - s * akq;
                    a[k][q] = s * akp + c * akq;
                }
                for k in 0..6 {
                    let (apk, aqk) = (a[p][k], a[q][k]);
                    a[p][k] = c * apk - s * aqk;
                    a[q][k] = s * apk + c * aqk;
                }
                for row in v.iter_mut() {
                    let (vkp, vkq) = (row[p], row[q]);
                    row[p] = c * vkp - s * vkq;
                    row[q] = s * vkp + c * vkq;
                }
            }
        }
    }
    let mut w = [0.0; 6];
    for (i, x) in w.iter_mut().enumerate() {
        *x = a[i][i];
    }
    (w, v)
}

// ---------------------------------------------------------------------------------------------
// Poses and the constraints between a moving part and what it is mated to.

/// A rigid placement of the moving part: a point x as built goes to r (x - c) + c + t.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Pose {
    pub r: M3,
    pub t: Vec3,
    pub c: Vec3,
}

impl Pose {
    pub(crate) fn at(c: Vec3) -> Pose {
        Pose { r: I3, t: Vec3::ZERO, c }
    }
    pub(crate) fn point(&self, x: Vec3) -> Vec3 {
        mv(&self.r, x - self.c) + self.c + self.t
    }
    pub(crate) fn dir(&self, d: Vec3) -> Vec3 {
        mv(&self.r, d)
    }
    /// The same pose nudged by a small motion: turn `w` about the moved centre, then move `v`.
    fn nudged(&self, x: &[f64; 6], len: f64) -> Pose {
        let w = v3(x[0], x[1], x[2]) / len;
        let mut r = mm(&rot(w), &self.r);
        orthonormalize(&mut r);
        Pose { r, t: self.t + v3(x[3], x[4], x[5]), c: self.c }
    }
    /// As a frame taking the part's built coordinates to where it goes.
    pub(crate) fn frame(&self) -> Frame {
        let col = |j: usize| v3(self.r[0][j], self.r[1][j], self.r[2][j]);
        Frame { origin: self.c + self.t - mv(&self.r, self.c), x: col(0), y: col(1), z: col(2) }
    }
}

/// A flat face (or several in one plane): a point on it, its outward normal, area, centroid.
#[derive(Clone, Debug)]
struct Plane {
    p: Vec3,
    n: Vec3,
    area: f64,
    centroid: Vec3,
    name: String,
}

/// An axis: a point on it and its direction (a hole, a pin, a boss: the frame it was placed by).
#[derive(Clone, Copy, Debug)]
struct Axis {
    p: Vec3,
    d: Vec3,
}

#[derive(Clone, Debug)]
enum Rel {
    /// Faces touch, facing each other (`mate`, `on`); `soft`: centre it on the face when the
    /// plane is otherwise free.
    Touch { a: Plane, b: Plane },
    /// Faces in one plane facing the same way (`align` of faces).
    Flush { a: Plane, b: Plane },
    /// Axes on axes, matched one to one (`align` of holes, pins, bosses): (sign of direction).
    Axes { a: Vec<Axis>, b: Vec<Axis>, pairs: Vec<(usize, usize, f64)> },
}

struct Line {
    rel: Rel,
    span: Span,
    /// As written, for the digest: "`pcb.board.bottom` on `box.posts.top`".
    text: String,
    /// The line's source text (`align pcb.mount to box.pilots`).
    src: String,
}

/// The residuals of a line at a pose (distances in mm; directions scaled by `len`).
fn residuals(l: &Line, p: &Pose, len: f64, out: &mut Vec<f64>) {
    match &l.rel {
        Rel::Touch { a, b } | Rel::Flush { a, b } => {
            let s = if matches!(l.rel, Rel::Touch { .. }) { 1.0 } else { -1.0 };
            let n = p.dir(a.n) + b.n * s;
            out.extend([n.x * len, n.y * len, n.z * len]);
            out.push((p.point(a.p) - b.p).dot(b.n));
        }
        Rel::Axes { a, b, pairs } => {
            for &(i, j, s) in pairs {
                let (aa, bb) = (a[i], b[j]);
                let d = p.dir(aa.d) - bb.d * s;
                out.extend([d.x * len, d.y * len, d.z * len]);
                let q = p.point(aa.p) - bb.p;
                let perp = q - bb.d * q.dot(bb.d);
                out.extend([perp.x, perp.y, perp.z]);
            }
        }
    }
}

/// How far off a line is at a pose: mm off, and degrees out.
fn miss(l: &Line, p: &Pose) -> (f64, f64) {
    match &l.rel {
        Rel::Touch { a, b } | Rel::Flush { a, b } => {
            let s = if matches!(l.rel, Rel::Touch { .. }) { -1.0 } else { 1.0 };
            let ang = p.dir(a.n).dot(b.n * s).clamp(-1.0, 1.0).acos().to_degrees();
            ((p.point(a.p) - b.p).dot(b.n).abs(), ang)
        }
        Rel::Axes { a, b, pairs } => {
            let mut off: f64 = 0.0;
            let mut ang: f64 = 0.0;
            for &(i, j, s) in pairs {
                let q = p.point(a[i].p) - b[j].p;
                off = off.max((q - b[j].d * q.dot(b[j].d)).length());
                ang = ang.max(p.dir(a[i].d).dot(b[j].d * s).clamp(-1.0, 1.0).acos().to_degrees());
            }
            (off, ang)
        }
    }
}

/// The soft goal of a contact: its centroid over the other's, within the plane.
fn centring(l: &Line, p: &Pose, out: &mut Vec<f64>) {
    if let Rel::Touch { a, b } = &l.rel {
        let q = p.point(a.centroid) - b.centroid;
        let perp = q - b.n * q.dot(b.n);
        out.extend([perp.x, perp.y, perp.z]);
    }
}

fn jacobian(f: &dyn Fn(&Pose) -> Vec<f64>, p: &Pose, len: f64) -> (Vec<f64>, Vec<[f64; 6]>) {
    let r0 = f(p);
    let h = 1e-6;
    let mut cols: Vec<Vec<f64>> = Vec::with_capacity(6);
    for k in 0..6 {
        let mut x = [0.0; 6];
        x[k] = h;
        let rp = f(&p.nudged(&x, len));
        x[k] = -h;
        let rm = f(&p.nudged(&x, len));
        cols.push(rp.iter().zip(&rm).map(|(a, b)| (a - b) / (2.0 * h)).collect());
    }
    let rows: Vec<[f64; 6]> = (0..r0.len()).map(|i| std::array::from_fn(|k| cols[k][i])).collect();
    (r0, rows)
}

fn normal_eq(rows: &[[f64; 6]], r: &[f64]) -> ([[f64; 6]; 6], [f64; 6]) {
    let mut a = [[0.0; 6]; 6];
    let mut b = [0.0; 6];
    for (row, ri) in rows.iter().zip(r) {
        for i in 0..6 {
            b[i] -= row[i] * ri;
            for j in 0..6 {
                a[i][j] += row[i] * row[j];
            }
        }
    }
    (a, b)
}

fn norm(r: &[f64]) -> f64 {
    r.iter().map(|x| x * x).sum::<f64>().sqrt()
}

/// Gauss-Newton with minimum-norm steps: motion the residuals do not ask for is not made.
fn gauss_newton(f: &dyn Fn(&Pose) -> Vec<f64>, mut p: Pose, len: f64) -> Pose {
    for _ in 0..60 {
        let (r, rows) = jacobian(f, &p, len);
        let e0 = norm(&r);
        if e0 < 1e-10 {
            break;
        }
        let (a, b) = normal_eq(&rows, &r);
        let dx = solve_sym(&a, &b, 6);
        // Halve the step until it helps.
        let mut step = 1.0;
        let mut moved = false;
        for _ in 0..12 {
            let x: [f64; 6] = std::array::from_fn(|k| dx[k] * step);
            let q = p.nudged(&x, len);
            if norm(&f(&q)) < e0 {
                p = q;
                moved = true;
                break;
            }
            step *= 0.5;
        }
        if !moved || dx.iter().map(|x| x * x).sum::<f64>().sqrt() * step < 1e-12 {
            break;
        }
    }
    p
}

/// Free motions left at a pose: the null space of the residuals' Jacobian (columns of 6).
fn free_motions(f: &dyn Fn(&Pose) -> Vec<f64>, p: &Pose, len: f64) -> Vec<[f64; 6]> {
    let (_, rows) = jacobian(f, p, len);
    let (a, _) = normal_eq(&rows, &vec![0.0; rows.len()]);
    let (w, v) = eigen6(&a);
    let top = w.iter().cloned().fold(0.0, f64::max).max(1.0);
    (0..6).filter(|&k| w[k] < 1e-7 * top).map(|k| std::array::from_fn(|i| v[i][k])).collect()
}

/// The pure slides within the free motions `free` (combinations with no turn), orthonormal.
/// Centring a part on a face only ever slides it: a turn left free is kept as built.
fn slides_within(free: &[[f64; 6]]) -> Vec<[f64; 6]> {
    let k = free.len();
    if k == 0 {
        return Vec::new();
    }
    // Null space of the turning parts: W^T W (k x k), padded to 6 with ones.
    let mut a = [[0.0; 6]; 6];
    for (i, row) in a.iter_mut().enumerate() {
        for (j, x) in row.iter_mut().enumerate() {
            *x = if i < k && j < k { (0..3).map(|r| free[i][r] * free[j][r]).sum() } else if i == j { 1.0 } else { 0.0 };
        }
    }
    let (w, v) = eigen6(&a);
    let mut out: Vec<[f64; 6]> = Vec::new();
    for c in 0..6 {
        if w[c] > 1e-9 || (k..6).any(|i| v[i][c].abs() > 1e-6) {
            continue;
        }
        let mut x: [f64; 6] = std::array::from_fn(|i| (0..k).map(|j| v[j][c] * free[j][i]).sum());
        for r in 0..3 {
            x[r] = 0.0;
        }
        for o in &out {
            let d: f64 = (0..6).map(|i| x[i] * o[i]).sum();
            for i in 0..6 {
                x[i] -= d * o[i];
            }
        }
        let l = (0..6).map(|i| x[i] * x[i]).sum::<f64>().sqrt();
        if l > 1e-6 {
            out.push(std::array::from_fn(|i| x[i] / l));
        }
    }
    out
}

/// Within the free motions `n`, move to meet the soft goals as well as may be.
fn soften(hard: &dyn Fn(&Pose) -> Vec<f64>, soft: &dyn Fn(&Pose) -> Vec<f64>, mut p: Pose, n: &[[f64; 6]], len: f64) -> Pose {
    let k = n.len();
    if k == 0 {
        return p;
    }
    for _ in 0..20 {
        let (r, rows) = jacobian(soft, &p, len);
        if norm(&r) < 1e-9 {
            break;
        }
        // Jacobian in the free coordinates.
        let jr: Vec<[f64; 6]> = rows.iter().map(|row| std::array::from_fn(|c| if c < k { (0..6).map(|i| row[i] * n[c][i]).sum() } else { 0.0 })).collect();
        let (mut a, b) = normal_eq(&jr, &r);
        for (i, row) in a.iter_mut().enumerate().skip(k) {
            row[i] = 1.0;
        }
        let y = solve_sym(&a, &b, 6);
        let x: [f64; 6] = std::array::from_fn(|i| (0..k).map(|c| n[c][i] * y[c]).sum());
        let q = gauss_newton(hard, p.nudged(&x, len), len);
        if norm(&soft(&q)) >= norm(&r) - 1e-12 {
            break;
        }
        p = q;
    }
    p
}

// ---------------------------------------------------------------------------------------------
// Reading the lines.

/// Whether an assembly line places a part (a mate) rather than moving it (a joint).
pub(crate) fn is_mate(st: &Statement) -> bool {
    const JOINT: &[&str] = &["hinge", "slide", "ball", "screw", "gear", "belt", "cam", "with", "follows"];
    if st.clauses.iter().any(|c| JOINT.contains(&c.kw.name.as_str())) {
        return false;
    }
    if (st.subject.name == "mate" || st.subject.name == "align") && st.clauses.first().is_some_and(|c| c.kw.name == st.subject.name) {
        return true;
    }
    // `pcb on box.posts.top` (a face); `cradle … on yoke` names a joint's parent part.
    st.clauses.iter().any(|c| c.kw.name == "align" || c.kw.name == "mate" || (c.kw.name == "on" && c.value.as_ref().is_some_and(|e| matches!(e.kind, ExprKind::Field { .. }))))
}

/// A named thing on a part: the part, and the feature and faces named (`lid.rim`,
/// `box.posts.top`), or the whole part.
#[derive(Clone, Debug)]
struct Ref {
    part: usize,
    feature: Option<String>,
    roles: Option<Vec<String>>,
    shown: String,
}

fn err(msg: impl Into<String>, span: Span) -> Diag {
    Diag::error("E0710", msg, span)
}

fn read_ref(ev: &Ev, e: &Expr) -> Result<Ref, Diag> {
    let shown = crate::expr::check_text(e);
    // A part's name alone.
    if let ExprKind::Name(n) = &e.kind
        && let Some(&i) = ev.part_index.get(n)
    {
        if i >= ev.parts.len() {
            return Err(err(format!("`{n}` is defined below this line: mates read parts built above them"), e.span));
        }
        return Ok(Ref { part: i, feature: None, roles: None, shown });
    }
    let v = ev.eval(e, None, false).map_err(|f| match f {
        Fail::D(d) => d,
        Fail::Cascade(c) => err(format!("`{shown}` depends on `{c}`, which failed"), e.span),
    })?;
    match v {
        Value::Part(i) => Ok(Ref { part: i, feature: None, roles: None, shown }),
        Value::Feature(PartRef::Other(i), f) => Ok(Ref { part: i, feature: Some(f), roles: None, shown }),
        Value::Faces(PartRef::Other(i), f, roles) => Ok(Ref { part: i, feature: Some(f), roles: Some(roles), shown }),
        other => Err(err(format!("a mate names a part's feature or faces (`lid.rim`, `box.posts.top`), got {}", other.describe()), e.span)),
    }
}

/// The flat faces a reference names, grouped by plane (several in one plane are one plane).
fn planes(ev: &Ev, r: &Ref) -> Vec<Plane> {
    let pm = &ev.parts[r.part];
    let Some(b) = &pm.body else { return Vec::new() };
    let sel = r.feature.as_ref().map(|f| FaceSel::of(f, r.roles.clone()));
    let mut out: Vec<Plane> = Vec::new();
    for (i, f) in b.faces.iter().enumerate() {
        if let Some(s) = &sel
            && !s.has(&f.tag)
            && !f.merged.iter().any(|t| s.has(t))
        {
            continue;
        }
        let Surface::Plane { frame } = b.surface_of(FaceId(i as u32)) else { continue };
        let n = if f.sense { frame.z } else { -frame.z };
        let (area, c) = face_area_centroid(b, FaceId(i as u32));
        let area = area.abs();
        if area < 1e-9 {
            continue;
        }
        let tag = if sel.as_ref().is_some_and(|s| !s.has(&f.tag)) { f.merged.iter().find(|t| sel.as_ref().unwrap().has(t)).unwrap_or(&f.tag) } else { &f.tag };
        let name = format!("{}.{}.{}", pm.name, tag.feature, tag.role);
        match out.iter_mut().find(|q| q.n.dot(n) > 1.0 - 1e-6 && (c - q.p).dot(n).abs() < 1e-4) {
            Some(q) => {
                q.centroid = (q.centroid * q.area + c * area) / (q.area + area);
                q.area += area;
                if !q.name.split(", ").any(|x| x == name) && q.name.matches(", ").count() < 1 {
                    q.name = format!("{}, {name}", q.name);
                }
            }
            None => out.push(Plane { p: c, n, area, centroid: c, name }),
        }
    }
    out
}

/// The flat faces of the feature a reference names, as they are written (`lid.plate.top`,
/// `lid.plate.side(+x)`), for a fix line when the face named is not one of them.
fn flat_face_names(ev: &Ev, r: &Ref) -> Vec<String> {
    let pm = &ev.parts[r.part];
    let (Some(b), Some(f)) = (&pm.body, &r.feature) else { return Vec::new() };
    let sel = FaceSel::of(f, None);
    let mut out: Vec<String> = Vec::new();
    for (i, face) in b.faces.iter().enumerate() {
        if !sel.has(&face.tag) || !matches!(b.surface_of(FaceId(i as u32)), Surface::Plane { .. }) {
            continue;
        }
        let name = format!("{}.{}.{}", pm.name, face.tag.feature, face.tag.role);
        if !out.contains(&name) {
            out.push(name);
        }
    }
    out.truncate(8);
    out
}

/// The axes a reference names: each copy of the feature, by the frame it was placed with.
fn axes(ev: &Ev, r: &Ref) -> Vec<Axis> {
    let Some(f) = &r.feature else { return Vec::new() };
    let (base, copy) = split_copy(f);
    let Some(fi) = ev.parts[r.part].feats.iter().find(|x| x.name == base) else { return Vec::new() };
    fi.copies(copy).map(|i| Axis { p: i.frame.origin, d: i.frame.z }).collect()
}

/// The moving part's own face to stand `on` a plane facing `n`: its flat face facing most
/// nearly the other way, lowest along `n`; or, with none, the point lowest along `n`.
fn underside(ev: &Ev, part: usize, n: Vec3) -> Option<Plane> {
    let r = Ref { part, feature: None, roles: None, shown: ev.parts[part].name.clone() };
    let mut best: Option<Plane> = None;
    for q in planes(ev, &r) {
        if q.n.dot(n) < -1.0 + 1e-6 && best.as_ref().is_none_or(|b| q.p.dot(n) < b.p.dot(n) - 1e-6 || ((q.p.dot(n) - b.p.dot(n)).abs() <= 1e-6 && q.area > b.area)) {
            best = Some(q);
        }
    }
    if best.is_some() {
        return best;
    }
    let b = ev.parts[part].body.as_ref()?;
    let m = ploceus_kernel::tessellate(b, &ploceus_kernel::MeshParams { chord_tol: 0.02, max_angle: 0.25 });
    let low = m.positions.iter().copied().min_by(|a, b| a.dot(n).total_cmp(&b.dot(n)))?;
    let c = ev.parts[part].mass_props().map_or(low, |mp| mp.centroid);
    Some(Plane { p: low, n: -n, area: 0.0, centroid: c - n * (c - low).dot(n), name: format!("{}'s lowest point", ev.parts[part].name) })
}

/// The pair of planes, one from each side, that touch. Preferred, in order: facing the way
/// asked as built (opposite for a contact, the same way for flush); the other face facing up
/// (parts rest on things); for a contact, the other face in front of this one (the part is on
/// that side already); the larger pair.
fn touching(a: &[Plane], b: &[Plane], flush: bool) -> Option<(Plane, Plane)> {
    let s = if flush { 1.0 } else { -1.0 };
    let mut best: Option<([i32; 3], f64, usize, usize)> = None;
    for (i, pa) in a.iter().enumerate() {
        for (j, pb) in b.iter().enumerate() {
            let facing = pa.n.dot(pb.n) * s > 1.0 - 1e-6;
            let front = !flush && (pb.centroid - pa.centroid).dot(pa.n) > 1e-6;
            let up = pb.n.z > 0.5;
            let tier = [facing as i32, up as i32, front as i32];
            let area = pa.area.min(pb.area);
            if best.as_ref().is_none_or(|(t, ar, _, _)| tier > *t || (tier == *t && area > ar + 1e-9)) {
                best = Some((tier, area, i, j));
            }
        }
    }
    best.map(|(_, _, i, j)| (a[i].clone(), b[j].clone()))
}

fn face_word(n: Vec3) -> String {
    for (s, d) in [("+x", Vec3::X), ("-x", -Vec3::X), ("+y", Vec3::Y), ("-y", -Vec3::Y), ("+z", Vec3::Z), ("-z", -Vec3::Z)] {
        if n.dot(d) > 1.0 - 1e-6 {
            return s.to_string();
        }
    }
    format!("({}, {}, {})", trim(r2(n.x)), trim(r2(n.y)), trim(r2(n.z)))
}

pub(crate) fn r2(x: f64) -> f64 {
    let v = (x * 100.0).round() / 100.0;
    if v == 0.0 { 0.0 } else { v }
}

struct Pending {
    mover: usize,
    lines: Vec<(Clause, Option<Clause>, Span, String)>,
    targets: Vec<usize>,
}

/// The mate lines of the assembly blocks in `file`, grouped by the part they move.
fn pending(ev: &mut Ev, file: &File, (src, base): (&str, u32)) -> Vec<Pending> {
    let mut out: Vec<Pending> = Vec::new();
    for item in &file.items {
        let Item::Assembly { lines, .. } = item else { continue };
        for st in lines.iter().filter(|s| is_mate(s)) {
            let text = |sp: Span| src.get(sp.start.saturating_sub(base) as usize..sp.end.saturating_sub(base) as usize).map(str::to_string);
            let full = text(st.span).unwrap_or_else(|| st.subject.name.clone());
            let mut i = 0;
            let cl = &st.clauses;
            let mut groups: Vec<(Clause, Option<Clause>)> = Vec::new();
            // `pcb on box.posts.top` (the subject moves); `mate a to b` / `align a to b`.
            while i < cl.len() {
                let c = &cl[i];
                match c.kw.name.as_str() {
                    "on" => {
                        groups.push((c.clone(), None));
                        i += 1;
                    }
                    "mate" | "align" => {
                        let to = cl.get(i + 1).filter(|t| t.kw.name == "to").cloned();
                        if to.is_none() {
                            ev.diags.push(err(format!("`{}` needs what it goes to: `{} a.face to b.face`", c.kw.name, c.kw.name), c.kw.span).fix(format!("`{} lid.rim to base.rim`", c.kw.name)));
                            i += 1;
                            continue;
                        }
                        groups.push((c.clone(), to));
                        i += 2;
                    }
                    other => {
                        ev.diags.push(
                            err(format!("`{other}` does not belong in a mate line"), c.kw.span)
                                .fix("a mate line is `mate lid.rim to base.rim`, `pcb on box.posts.top` or `align pcb.mount to box.pilots`"),
                        );
                        i += 1;
                    }
                }
            }
            for (c, to) in groups {
                // The part that moves: the subject of `on`, or the part of `mate`'s/`align`'s first thing.
                let mover_name = if c.kw.name == "on" {
                    Some(st.subject.name.clone())
                } else {
                    c.value.as_ref().and_then(|e| first_name(e))
                };
                let Some(mover_name) = mover_name else {
                    ev.diags.push(err("name the part that moves first: `mate lid.rim to base.rim`", c.kw.span));
                    continue;
                };
                let Some(&mover) = ev.part_index.get(&mover_name) else {
                    let names: Vec<&str> = ev.part_index.keys().map(|s| s.as_str()).collect();
                    let mut d = err(format!("no part `{mover_name}` to place"), st.span);
                    if let Some(s) = ploceus_lang::diag::suggest(&mover_name, names.iter().copied()) {
                        d = d.fix(format!("did you mean `{s}`?"));
                    }
                    ev.diags.push(d);
                    continue;
                };
                let target_expr = if c.kw.name == "on" { c.value.as_ref() } else { to.as_ref().and_then(|t| t.value.as_ref()) };
                let target = target_expr.and_then(first_name).and_then(|n| ev.part_index.get(&n).copied());
                let Some(target) = target else {
                    ev.diags.push(err("a mate needs a face or feature of another part to go to: `pcb on box.posts.top`", target_expr.map_or(c.kw.span, |e| e.span)));
                    continue;
                };
                if target == mover {
                    ev.diags.push(err(format!("`{mover_name}` is mated to itself: the second thing must be on another part"), st.span));
                    continue;
                }
                let line_src = if groups_len_one(cl) { full.clone() } else { line_text(src, base, &c, to.as_ref()).unwrap_or_else(|| full.clone()) };
                match out.iter_mut().find(|p| p.mover == mover) {
                    Some(p) => {
                        p.lines.push((c.clone(), to, st.span, line_src));
                        if !p.targets.contains(&target) {
                            p.targets.push(target);
                        }
                    }
                    None => out.push(Pending { mover, lines: vec![(c.clone(), to, st.span, line_src)], targets: vec![target] }),
                }
            }
        }
    }
    out
}

fn groups_len_one(cl: &[Clause]) -> bool {
    cl.len() <= 2
}

fn line_text(src: &str, base: u32, c: &Clause, to: Option<&Clause>) -> Option<String> {
    let end = to.and_then(|t| t.value.as_ref()).map(|e| e.span.end).or(c.value.as_ref().map(|e| e.span.end))?;
    src.get(c.kw.span.start.saturating_sub(base) as usize..end.saturating_sub(base) as usize).map(str::to_string)
}

/// The part a reference starts with: `lid` in `lid.rim`, `box` in `box.posts.top`.
fn first_name(e: &Expr) -> Option<String> {
    match &e.kind {
        ExprKind::Name(n) => Some(n.clone()),
        ExprKind::Field { base, .. } => first_name(base),
        ExprKind::Index { base, .. } => first_name(base),
        ExprKind::Call { callee, .. } => match &callee.kind {
            ExprKind::Field { base, .. } => first_name(base),
            _ => None,
        },
        _ => None,
    }
}

/// Mates waiting for parts below the assembly block (solved once the file is read).
#[derive(Default)]
pub(crate) struct Deferred {
    waiting: Vec<Pending>,
}

/// Solve and apply the mates of the assembly blocks of `file` whose parts are built. Those
/// naming parts not built yet wait in `later`.
pub(crate) fn place(ev: &mut Ev, file: &File, src: (&str, u32), model: &mut Model, later: &mut Deferred) {
    let mut todo = pending(ev, file, src);
    todo.append(&mut later.waiting);
    run(ev, todo, model, later);
}

/// Solve what waited for parts below the block.
pub(crate) fn finish(ev: &mut Ev, model: &mut Model, later: &mut Deferred) {
    let todo = std::mem::take(&mut later.waiting);
    if todo.is_empty() {
        return;
    }
    let mut none = Deferred::default();
    run(ev, todo, model, &mut none);
    for p in none.waiting {
        if let Some((_, _, span, _)) = p.lines.first() {
            ev.diags.push(err(format!("`{}` is mated to a part that was not built", ev.parts.get(p.mover).map_or("?", |q| q.name.as_str())), *span));
        }
    }
}

fn run(ev: &mut Ev, mut todo: Vec<Pending>, model: &mut Model, later: &mut Deferred) {
    let built = |ev: &Ev, i: usize| i < ev.parts.len();
    // Parts placed by these lines: one placed by another waits until that one is placed.
    loop {
        let movers: Vec<usize> = todo.iter().map(|p| p.mover).collect();
        let Some(k) = todo.iter().position(|p| built(ev, p.mover) && p.targets.iter().all(|&t| built(ev, t) && !movers.iter().any(|&m| m == t && m != p.mover))) else { break };
        let p = todo.remove(k);
        solve_part(ev, p, model);
    }
    // What is left waits for parts not built yet, or places parts in a ring.
    let mut ring: Vec<Pending> = Vec::new();
    for p in todo {
        if !built(ev, p.mover) || p.targets.iter().any(|&t| !built(ev, t)) {
            later.waiting.push(p);
        } else {
            ring.push(p);
        }
    }
    if !ring.is_empty() {
        let names: Vec<String> = ring.iter().map(|p| format!("`{}`", ev.parts[p.mover].name)).collect();
        for p in &ring {
            let span = p.lines.first().map_or(Span::default(), |l| l.2);
            ev.diags.push(
                Diag::error("E0712", format!("{} are each placed by mates to the other: one of them must stay where it is built", names.join(" and ")), span)
                    .fix("mate the parts in one direction: the part named first moves, what it is mated to stays (`mate lid.rim to box.rim` moves the lid)"),
            );
        }
    }
}

/// Read one part's lines into constraints, solve its placement and move it.
fn solve_part(ev: &mut Ev, p: Pending, model: &mut Model) {
    let mover = p.mover;
    if ev.parts[mover].body.is_none() {
        return;
    }
    let name = ev.parts[mover].name.clone();
    let mut lines: Vec<Line> = Vec::new();
    for (c, to, span, src) in &p.lines {
        match read_line(ev, mover, c, to.as_ref(), *span, src) {
            Ok(l) => lines.push(l),
            Err(d) => ev.diags.push(d),
        }
    }
    if lines.is_empty() {
        return;
    }
    let body = ev.parts[mover].body.as_ref().unwrap();
    let (lo, hi) = body.bounds().unwrap_or((Vec3::ZERO, Vec3::ZERO));
    let len = ((hi - lo).length() / 2.0).max(1.0);
    let centre = ev.parts[mover].mass_props().map_or((lo + hi) / 2.0, |m| m.centroid);
    // Solve, leaving out the lines that cannot hold with the ones before them.
    let mut used: Vec<usize> = (0..lines.len()).collect();
    let mut pose = solve(&mut lines, &used, centre, len);
    let ok = |lines: &[Line], used: &[usize], pose: &Pose| used.iter().all(|&i| {
        let (d, a) = miss(&lines[i], pose);
        d < 0.01 && a < 0.01
    });
    let mut refused: Vec<(usize, f64, f64, Vec<usize>)> = Vec::new();
    while !ok(&lines, &used, &pose) && used.len() > 1 {
        // The latest line whose leaving out lets the rest hold.
        let mut found = None;
        for &k in used.iter().rev() {
            let rest: Vec<usize> = used.iter().copied().filter(|&i| i != k).collect();
            let q = solve(&mut lines, &rest, centre, len);
            if ok(&lines, &rest, &q) {
                found = Some((k, rest, q));
                break;
            }
        }
        let Some((k, rest, q)) = found else { break };
        let (d, a) = miss(&lines[k], &q);
        refused.push((k, d, a, rest.clone()));
        used = rest;
        pose = q;
    }
    for (k, d, a, rest) in &refused {
        let others: Vec<String> = rest.iter().map(|&i| format!("`{}`", lines[i].src)).collect();
        let off = if *a >= 0.01 && *d >= 0.01 {
            format!("{} mm off and {} degrees out", trim(r2(*d)), trim(r2(*a)))
        } else if *a >= 0.01 {
            format!("{} degrees out", trim(r2(*a)))
        } else {
            format!("{} mm off", trim(r2(*d)))
        };
        ev.diags.push(
            Diag::error(
                "E0711",
                format!("`{}` cannot hold together with {} for `{name}`: where those put `{name}`, this one is {off}, so it was not applied", lines[*k].src, others.join(" and ")),
                lines[*k].span,
            )
            .path(name.clone())
            .fix(format!("make the faces or holes line up where the other lines put `{name}` (move or resize them by {off}), or drop one of the lines")),
        );
    }
    if !ok(&lines, &used, &pose) {
        let (d, a) = used.iter().map(|&i| miss(&lines[i], &pose)).fold((0.0f64, 0.0f64), |x, y| (x.0.max(y.0), x.1.max(y.1)));
        let span = used.first().map_or(Span::default(), |&i| lines[i].span);
        ev.diags.push(Diag::error("E0711", format!("the mates of `{name}` cannot be met: the closest placement is still {} mm off and {} degrees out", trim(r2(d)), trim(r2(a))), span).path(name.clone()).fix("check that the faces and holes named can meet at all (holes the same distance apart, faces that can face each other)"));
        return;
    }
    // What is left free, and the soft goals that settle it (centred on the face it touches).
    let hard = |q: &Pose| {
        let mut r = Vec::new();
        for &i in &used {
            residuals(&lines[i], q, len, &mut r);
        }
        r
    };
    let free = free_motions(&hard, &pose, len);
    let mut free_text = describe_free(&free, &pose, len);
    let touches = used.iter().any(|&i| matches!(lines[i].rel, Rel::Touch { .. }));
    let mut settled = String::new();
    let slides = slides_within(&free);
    if !free.is_empty() && touches {
        let soft = |q: &Pose| {
            let mut r = Vec::new();
            for &i in &used {
                centring(&lines[i], q, &mut r);
            }
            r
        };
        let before = pose;
        pose = soften(&hard, &soft, pose, &slides, len);
        // Where a free turn's axis runs is said at the pose the part ends at.
        free_text = describe_free(&free_motions(&hard, &pose, len), &pose, len);
        let names: Vec<String> = used.iter().filter_map(|&i| if let Rel::Touch { b, .. } = &lines[i].rel { Some(format!("`{}`", b.name)) } else { None }).collect();
        let moved = (pose.t - before.t).length() > 1e-6;
        let spins = free_text.contains("turns");
        settled = format!(
            ": {} on {}{}",
            if moved || !free_text.contains("slides") { "centred" } else { "already centred" },
            names.join(" and "),
            if spins { ", the turn kept as built" } else { "" }
        );
        if !free_text.contains("slides") {
            settled = ": the turn kept as built".into();
        }
    } else if !free.is_empty() {
        settled = ": kept where it was built along it".into();
    }
    let frame = pose.frame();
    let turned = angle_of(&pose.r).to_degrees();
    let shift = frame.origin;
    let moved = (pose.t).length() > 1e-9 || turned > 1e-6;
    if moved {
        ev.parts[mover].place(&frame);
        let tag = format!("mate {frame:?}");
        if let Some(k) = ev.final_keys.get_mut(mover) {
            *k = k.map(|k| crate::cache::mix(k, &[], tag.as_bytes()));
        }
    }
    let how: Vec<String> = used.iter().map(|&i| lines[i].text.clone()).collect();
    let motion = if !moved {
        "already there as built".to_string()
    } else {
        let d = pose.point(centre) - centre;
        let mut s = format!("moved ({}, {}, {}) mm", trim(r2(d.x)), trim(r2(d.y)), trim(r2(d.z)));
        if turned > 1e-6 {
            let w = rot_axis(&pose.r);
            s += &format!(", turned {} degrees about {}", trim(r2(turned)), face_word(w));
        }
        let _ = shift;
        s
    };
    let located = if free.is_empty() { "fully located".to_string() } else { format!("still free: {free_text}{settled}. Add a line that fixes it (`align {name}.<holes> to <part>.<holes>`, or a second face) if that matters") };
    model.notes.push(crate::Note::new("N0310", format!("mate: `{name}` placed by {} line{}: {}; {motion}; {located}", used.len(), if used.len() == 1 { "" } else { "s" }, how.join("; "))));
}

/// The axis of a rotation matrix.
fn rot_axis(r: &M3) -> Vec3 {
    let w = v3(r[2][1] - r[1][2], r[0][2] - r[2][0], r[1][0] - r[0][1]);
    if w.length() > 1e-9 {
        return w.normalized();
    }
    // A half turn: the column of r + I with the largest length.
    let cols = [v3(r[0][0] + 1.0, r[1][0], r[2][0]), v3(r[0][1], r[1][1] + 1.0, r[2][1]), v3(r[0][2], r[1][2], r[2][2] + 1.0)];
    cols.into_iter().fold(Vec3::ZERO, |b, c| if c.length() > b.length() { c } else { b }).normalized()
}

/// Free motions in words: "slides along x and y, turns about +z through (0, 0, 12)".
fn describe_free(free: &[[f64; 6]], pose: &Pose, len: f64) -> String {
    if free.is_empty() {
        return String::new();
    }
    // Split into pure slides and turns: project the turning parts out.
    let mut turns: Vec<Vec3> = Vec::new();
    let mut slides: Vec<Vec3> = Vec::new();
    // The turning parts span the turn space; slides are what remains with no turn.
    let ws: Vec<Vec3> = free.iter().map(|x| v3(x[0], x[1], x[2])).collect();
    for w in &ws {
        let mut w = *w;
        for t in &turns {
            w = w - *t * w.dot(*t);
        }
        if w.length() > 1e-6 {
            turns.push(w.normalized());
        }
    }
    let nturn = turns.len();
    let nslide = free.len() - nturn;
    // Slides: free vectors combined to cancel their turns (least squares over the free set).
    if nslide > 0 {
        let k = free.len();
        for e in [Vec3::X, Vec3::Y, Vec3::Z] {
            // Is the pure slide along e in the free space?
            let mut target = [0.0; 6];
            target[3] = e.x;
            target[4] = e.y;
            target[5] = e.z;
            let proj: [f64; 6] = std::array::from_fn(|i| (0..k).map(|c| free[c][i] * (0..6).map(|j| free[c][j] * target[j]).sum::<f64>()).sum());
            if (0..6).map(|i| (proj[i] - target[i]).powi(2)).sum::<f64>() < 1e-8 {
                slides.push(e);
            }
        }
        if slides.len() < nslide {
            // Slides along a slanted direction: the translation parts of vectors with no turn.
            for x in free {
                let v = v3(x[3], x[4], x[5]);
                if v3(x[0], x[1], x[2]).length() < 1e-6 && !slides.iter().any(|s| s.dot(v.normalized()).abs() > 1.0 - 1e-6) {
                    slides.push(v.normalized());
                }
            }
        }
    }
    let mut parts: Vec<String> = Vec::new();
    match nslide {
        0 => {}
        3 => parts.push("slides any way".into()),
        _ => {
            let names: Vec<String> = slides.iter().take(nslide).map(|s| face_word(*s).trim_start_matches('+').trim_start_matches('-').to_string()).collect();
            if names.len() == nslide {
                parts.push(format!("slides along {}", names.join(" and ")));
            } else {
                parts.push(format!("slides {nslide} ways"));
            }
        }
    }
    if nturn > 0 {
        if nturn == 1 {
            // Where the turn's axis runs: the point that does not move under it.
            let x = free.iter().find(|x| v3(x[0], x[1], x[2]).length() > 1e-6).unwrap();
            let w = v3(x[0], x[1], x[2]) / len;
            let v = v3(x[3], x[4], x[5]);
            let c = pose.point(pose.c);
            let p = c + w.cross(v) / w.length_sq();
            let dir = w.normalized();
            // Shown through a tidy point: where the axis is nearest the origin.
            let p = p - dir * p.dot(dir);
            parts.push(format!("turns about {} through ({}, {}, {})", face_word(dir), trim(r2(p.x)), trim(r2(p.y)), trim(r2(p.z))));
        } else {
            parts.push(format!("turns {nturn} ways"));
        }
    }
    parts.join(", ")
}

/// Solve the lines `used`, from the best of a few starting turns. Matches of axes are made
/// as it goes (each axis to the nearest free one).
fn solve(lines: &mut [Line], used: &[usize], centre: Vec3, len: f64) -> Pose {
    // Starting turns: as built; turned so the first face pair faces as asked; and those
    // turned a quarter at a time about the face's normal (for sets of holes).
    let mut starts: Vec<M3> = vec![I3];
    let mut about: Option<Vec3> = None;
    for &i in used {
        match &lines[i].rel {
            Rel::Touch { a, b } => {
                starts.push(rot_between(a.n, -b.n));
                about.get_or_insert(b.n);
            }
            Rel::Flush { a, b } => {
                starts.push(rot_between(a.n, b.n));
                about.get_or_insert(b.n);
            }
            Rel::Axes { a, b, .. } => {
                if let (Some(x), Some(y)) = (a.first(), b.first()) {
                    starts.push(rot_between(x.d, y.d));
                    starts.push(rot_between(x.d, -y.d));
                    about.get_or_insert(y.d);
                }
            }
        }
    }
    let has_sets = used.iter().any(|&i| matches!(&lines[i].rel, Rel::Axes { a, .. } if a.len() > 1));
    if let Some(n) = about
        && has_sets
    {
        let base = starts.clone();
        for r0 in base {
            for q in 1..4 {
                starts.push(mm(&rot(n * (std::f64::consts::FRAC_PI_2 * q as f64)), &r0));
            }
        }
    }
    let mut best: Option<(f64, f64, f64, Pose, Vec<Vec<(usize, usize, f64)>>)> = None;
    for r0 in starts {
        let mut pose = Pose { r: r0, t: Vec3::ZERO, c: centre };
        // Match axes, solve, and match again until the matches stay.
        let mut pairs_all: Vec<Vec<(usize, usize, f64)>> = Vec::new();
        for _round in 0..6 {
            let mut changed = false;
            pairs_all.clear();
            for &i in used {
                if let Rel::Axes { a, b, pairs } = &mut lines[i].rel {
                    let np = match_axes(a, b, &pose);
                    if np.iter().map(|x| (x.0, x.1)).ne(pairs.iter().map(|x| (x.0, x.1))) {
                        changed = true;
                    }
                    *pairs = np;
                    pairs_all.push(pairs.clone());
                }
            }
            let f = |q: &Pose| {
                let mut r = Vec::new();
                for &i in used {
                    residuals(&lines[i], q, len, &mut r);
                }
                r
            };
            pose = gauss_newton(&f, pose, len);
            if !changed && _round > 0 {
                break;
            }
        }
        let f = |q: &Pose| {
            let mut r = Vec::new();
            for &i in used {
                residuals(&lines[i], q, len, &mut r);
            }
            r
        };
        let e = norm(&f(&pose));
        let ang = angle_of(&pose.r);
        let shift = pose.t.length();
        let better = match &best {
            None => true,
            Some((be, ba, bs, _, _)) => {
                if (e - be).abs() > 1e-6 {
                    e < *be
                } else if (ang - ba).abs() > 1e-6 {
                    ang < *ba
                } else {
                    shift < *bs - 1e-9
                }
            }
        };
        if better {
            best = Some((e, ang, shift, pose, pairs_all.clone()));
        }
    }
    let (_, _, _, pose, pairs_all) = best.unwrap();
    // Keep the matches of the pose chosen.
    let mut k = 0;
    for &i in used {
        if let Rel::Axes { pairs, .. } = &mut lines[i].rel {
            if let Some(p) = pairs_all.get(k) {
                *pairs = p.clone();
            }
            k += 1;
        }
    }
    pose
}

/// Each axis of `a` (moved by `pose`) matched to the nearest free axis of `b`, with the
/// direction it is nearer to (same or opposite).
fn match_axes(a: &[Axis], b: &[Axis], pose: &Pose) -> Vec<(usize, usize, f64)> {
    let mut cand: Vec<(f64, usize, usize, f64)> = Vec::new();
    for (i, x) in a.iter().enumerate() {
        let (p, d) = (pose.point(x.p), pose.dir(x.d));
        for (j, y) in b.iter().enumerate() {
            let q = p - y.p;
            let off = (q - y.d * q.dot(y.d)).length();
            let s = if d.dot(y.d) >= 0.0 { 1.0 } else { -1.0 };
            let ang = (d - y.d * s).length();
            cand.push((off + ang * 10.0, i, j, s));
        }
    }
    cand.sort_by(|x, y| x.0.total_cmp(&y.0));
    let (mut ua, mut ub) = (vec![false; a.len()], vec![false; b.len()]);
    let mut out = Vec::new();
    for (_, i, j, s) in cand {
        if !ua[i] && !ub[j] {
            ua[i] = true;
            ub[j] = true;
            out.push((i, j, s));
        }
    }
    out.sort_by(|x, y| (x.0, x.1).cmp(&(y.0, y.1)));
    out
}

/// One line, read into a constraint on the moving part (geometry as the parts are now).
fn read_line(ev: &Ev, mover: usize, c: &Clause, to: Option<&Clause>, span: Span, src: &str) -> Result<Line, Diag> {
    let mname = ev.parts[mover].name.clone();
    fn value(cl: &Clause) -> Result<&Expr, Diag> {
        cl.value.as_ref().ok_or_else(|| err(format!("`{}` needs a face or feature", cl.kw.name), cl.kw.span))
    }
    match c.kw.name.as_str() {
        "on" => {
            let e = value(c)?;
            let r = read_ref(ev, e)?;
            let ps = planes(ev, &r);
            // The largest group of the faces named (several post tops in one plane are one).
            let b = ps.into_iter().max_by(|x, y| x.area.total_cmp(&y.area)).ok_or_else(|| err(format!("`{}` has no flat face to stand `{mname}` on", r.shown), e.span).fix("name a flat face: `box.posts.top`, `shelf.body.top`"))?;
            let a = underside(ev, mover, b.n).ok_or_else(|| err(format!("`{mname}` did not build"), span))?;
            let text = format!("`{}` (facing {}) on `{}` (facing {})", a.name, face_word(a.n), b.name, face_word(b.n));
            Ok(Line { rel: Rel::Touch { a, b }, span, text, src: src.to_string() })
        }
        "mate" | "align" => {
            let (ea, eb) = (value(c)?, value(to.unwrap())?);
            let (ra, rb) = (read_ref(ev, ea)?, read_ref(ev, eb)?);
            if ra.part != mover {
                return Err(err(format!("`{}` is not on `{mname}`", ra.shown), ea.span));
            }
            let faces_named = ra.roles.is_some() || rb.roles.is_some();
            let wants_axes = c.kw.name == "align" && !faces_named;
            if !wants_axes {
                let (pa, pb) = (planes(ev, &ra), planes(ev, &rb));
                let flush = c.kw.name == "align";
                if let Some((a, b)) = touching(&pa, &pb, flush) {
                    let text = if flush {
                        format!("`{}` flush with `{}` (facing {})", a.name, b.name, face_word(b.n))
                    } else {
                        format!("`{}` (facing {}) against `{}` (facing {})", a.name, face_word(a.n), b.name, face_word(b.n))
                    };
                    return Ok(Line { rel: if flush { Rel::Flush { a, b } } else { Rel::Touch { a, b } }, span, text, src: src.to_string() });
                }
                if faces_named || c.kw.name == "align" {
                    let (which, r) = if pa.is_empty() { (&ra.shown, &ra) } else { (&rb.shown, &rb) };
                    // A face name the feature does not have (`front`): say which flat faces it has.
                    let flat = flat_face_names(ev, r);
                    let fix = if flat.is_empty() {
                        "name flat faces (`lid.rim.bottom`), or use `align` for holes and pins".to_string()
                    } else {
                        format!("its flat faces are {}", flat.iter().map(|f| format!("`{f}`")).collect::<Vec<_>>().join(", "))
                    };
                    return Err(err(format!("`{which}` has no flat face to {} with", c.kw.name), if pa.is_empty() { ea.span } else { eb.span }).fix(fix));
                }
            }
            let (aa, ab) = (axes(ev, &ra), axes(ev, &rb));
            if aa.is_empty() || ab.is_empty() {
                let which = if aa.is_empty() { &ra.shown } else { &rb.shown };
                return Err(err(format!("`{which}` has no axis or flat face to {} with", c.kw.name), span).fix("name a hole, pin or boss feature (`pcb.mount`), or a flat face"));
            }
            if aa.len() > ab.len() {
                return Err(err(format!("`{}` has {} copies but `{}` only {}: each needs one to go on", ra.shown, aa.len(), rb.shown, ab.len()), span).fix(format!("align the same number of holes on each side, or pick copies (`{}[1]`)", ra.shown)));
            }
            let count = |n: usize| if n == 1 { String::new() } else { format!(" x{n}") };
            let text = format!("`{}`{} on the axes of `{}`{}", ra.shown, count(aa.len()), rb.shown, count(ab.len()));
            Ok(Line { rel: Rel::Axes { a: aa, b: ab, pairs: Vec::new() }, span, text, src: src.to_string() })
        }
        _ => Err(err("not a mate", span)),
    }
}
