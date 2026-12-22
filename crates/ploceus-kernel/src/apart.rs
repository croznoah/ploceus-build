//! Proof that two faces do not meet, before any search for where they do.
//!
//! Marching looks for the intersection of two curved faces from thousands of samples, and
//! then has to make sure it missed nothing. Most pairs a boolean asks about do not meet at
//! all: a shell's inside runs a wall's thickness from its outside, a round passes near the
//! next. That can be proved quickly. A piece of a spline, a cylinder, a sphere or a torus is
//! a (rational) Bézier patch, which lies in the convex hull of its control points; two
//! patches whose hulls lie either side of a plane are apart. Patches that are not are halved
//! and tried again. Faces that do meet soon come down to pieces with a common point, and are
//! left to the marching.

use ploceus_geom::math::Math;
use crate::march::FaceDomain;
use ploceus_geom::nurbs::find_span;
use ploceus_geom::{Curve, Frame, SplineSurface, Surface, Vec2, Vec3, v2, v3};
use std::f64::consts::{FRAC_PI_2, PI, TAU};

/// Faces count as apart when at least this far from each other everywhere (mm): well past
/// what a tolerant edge or a fitted surface may be off by.
const GAP: f64 = 0.01;
/// Pairs of pieces looked at before giving up.
const MOST: usize = 6000;

/// A control point times its weight, and the weight.
type Pw = [f64; 4];

/// A piece of a surface: a block of a spline's spans, or one Bézier patch.
struct Piece {
    kind: Kind,
    /// Points whose convex hull holds the piece.
    hull: Vec<Vec3>,
    lo: Vec3,
    hi: Vec3,
    /// A direction the piece is thin in, and how far it reaches along it.
    thin: Option<(Vec3, f64, f64)>,
    halves: Option<(usize, usize)>,
}

enum Kind {
    /// Spans i.0..i.1 by j.0..j.1 of the grid `of`.
    Block { of: usize, i: (usize, usize), j: (usize, usize) },
    /// Degrees (p, q) and control points, row by row.
    Patch { p: usize, q: usize, pts: Vec<Pw> },
    /// Part of a flat face: a convex polygon, its corners in turn.
    Flat,
}

/// A face's surface over its (u, v) window, cut into pieces as far as was needed.
struct Pieces<'a> {
    spline: Option<&'a SplineSurface>,
    grids: Vec<(Vec<Stretch>, Vec<Stretch>)>,
    all: Vec<Piece>,
    roots: Vec<usize>,
}

/// The part of a spline's knot span (by its number) that is in the window.
type Stretch = (usize, f64, f64);

/// Are the two faces certain to be `GAP` or more apart? (False: they may meet.)
pub(crate) fn apart(a: &FaceDomain, b: &FaceDomain) -> bool {
    apart_within(a, b, MOST)
}

/// [`apart`], looking at no more than `most` pairs of pieces.
pub(crate) fn apart_within(a: &FaceDomain, b: &FaceDomain, most: usize) -> bool {
    let (Some(mut a), Some(mut b)) = (Pieces::new(a), Pieces::new(b)) else { return false };
    let mut todo: Vec<(usize, usize)> = a.roots.iter().flat_map(|&i| b.roots.iter().map(move |&j| (i, j))).collect();
    let mut looked = 0;
    while let Some((i, j)) = todo.pop() {
        let (x, y) = (&a.all[i], &b.all[j]);
        if separate(x, y) {
            continue;
        }
        looked += 1;
        if looked > most {
            return false;
        }
        let (dx, dy) = ((x.hi - x.lo).length(), (y.hi - y.lo).length());
        // Pieces this small and still not separated: the faces come this near.
        if dx.max(dy) < 2.0 * GAP {
            return false;
        }
        let two = if dx >= dy {
            let Some((c, d)) = a.halves(i) else { return false };
            [(c, j), (d, j)]
        } else {
            let Some((c, d)) = b.halves(j) else { return false };
            [(i, c), (i, d)]
        };
        // The nearer pair first: where the faces meet, that is soon found.
        let far = |&(i, j): &(usize, usize)| (a.all[i].lo + a.all[i].hi).distance(b.all[j].lo + b.all[j].hi);
        if far(&two[0]) < far(&two[1]) {
            todo.extend([two[1], two[0]]);
        } else {
            todo.extend(two);
        }
    }
    true
}

/// Does a plane keep the hulls `GAP` apart: one square to an axis, or to the direction
/// either piece is thin in?
fn separate(x: &Piece, y: &Piece) -> bool {
    let off = (x.lo - y.hi).max(y.lo - x.hi);
    if off.x.max(off.y).max(off.z) > GAP {
        return true;
    }
    let beside = |p: &Piece, q: &Piece| {
        let Some((n, lo, hi)) = p.thin else { return false };
        let (l, h) = reach(&q.hull, n);
        l > hi + GAP || h < lo - GAP
    };
    beside(x, y) || beside(y, x)
}

fn reach(pts: &[Vec3], n: Vec3) -> (f64, f64) {
    pts.iter().map(|p| p.dot(n)).fold((f64::INFINITY, f64::NEG_INFINITY), |(l, h), d| (l.min(d), h.max(d)))
}

impl Piece {
    /// `corners`: the piece's corners in the hull, in turn round it.
    fn new(kind: Kind, hull: Vec<Vec3>, corners: [usize; 4]) -> Option<Piece> {
        let (mut lo, mut hi) = (hull[0], hull[0]);
        for p in &hull {
            // (A point that is no number would slip through `min` and `max`.)
            if !(p.x + p.y + p.z).is_finite() {
                return None;
            }
            lo = lo.min(*p);
            hi = hi.max(*p);
        }
        // Big blocks are bent anyway: boxes will do until they are smaller.
        let thin = (hull.len() <= 64)
            .then(|| (hull[corners[2]] - hull[corners[0]]).cross(hull[corners[3]] - hull[corners[1]]).try_normalized())
            .flatten()
            .map(|n| {
                let (l, h) = reach(&hull, n);
                (n, l, h)
            });
        Some(Piece { kind, hull, lo, hi, thin, halves: None })
    }

    fn flat(corners: Vec<Vec3>) -> Option<Piece> {
        let n = corners.len();
        if n < 3 {
            return None;
        }
        Piece::new(Kind::Flat, corners, [0, n / 4, n / 2, 3 * n / 4])
    }

    fn patch(p: usize, q: usize, pts: Vec<Pw>) -> Option<Piece> {
        if pts.iter().any(|c| !(c[3] > 1e-9)) {
            return None;
        }
        let hull = pts.iter().map(|c| v3(c[0], c[1], c[2]) / c[3]).collect();
        Piece::new(Kind::Patch { p, q, pts }, hull, [0, p * (q + 1), (p + 1) * (q + 1) - 1, q])
    }
}

impl<'a> Pieces<'a> {
    fn new(f: &FaceDomain<'a>) -> Option<Pieces<'a>> {
        // (The window is that of points along the boundary's curves, which may bulge a
        // little past it between them.)
        let pad = (f.uv_hi - f.uv_lo) * 0.02;
        let (lo, hi) = (f.uv_lo - pad, f.uv_hi + pad);
        if !(lo.x.is_finite() && lo.y.is_finite() && hi.x.is_finite() && hi.y.is_finite() && lo.x <= hi.x && lo.y <= hi.y) {
            return None;
        }
        let (u, v) = ((lo.x, hi.x), (lo.y, hi.y));
        let mut out = Pieces { spline: None, grids: Vec::new(), all: Vec::new(), roots: Vec::new() };
        match *f.surf {
            Surface::Plane { frame } if let Some(p) = outline(&frame, f.edges) => out.root(Piece::flat(p)?),
            Surface::Plane { .. } => {
                let at = |u: f64, v: f64| {
                    let p = f.surf.eval(u, v);
                    [p.x, p.y, p.z, 1.0]
                };
                out.root(Piece::patch(1, 1, vec![at(u.0, v.0), at(u.0, v.1), at(u.1, v.0), at(u.1, v.1)])?);
            }
            Surface::Cylinder { frame, radius } => out.turned(&frame, u, &[(radius, v.0, 1.0), (radius, v.1, 1.0)])?,
            Surface::Cone { frame, radius, half_angle } => {
                let t = half_angle.dtan();
                out.turned(&frame, u, &[(radius + v.0 * t, v.0, 1.0), (radius + v.1 * t, v.1, 1.0)])?;
            }
            Surface::Sphere { frame, radius } => {
                for arc in arcs(v.0.max(-FRAC_PI_2), v.1.min(FRAC_PI_2)) {
                    out.turned(&frame, u, &arc.map(|(c, s, w)| (radius * c, radius * s, w)))?;
                }
            }
            Surface::Torus { frame, major, minor } => {
                for arc in arcs(v.0, v.1) {
                    out.turned(&frame, u, &arc.map(|(c, s, w)| (major + minor * c, minor * s, w)))?;
                }
            }
            Surface::Spline(ref s) => {
                if s.weights.iter().any(|w| !(*w > 1e-9)) {
                    return None;
                }
                // The window's parts in the surface's own domain, round its seams.
                out.spline = Some(s);
                for u in parts(u, s.domain_u(), s.closed_u) {
                    for v in parts(v, s.domain_v(), s.closed_v) {
                        let (us, vs) = (stretches(s.du, &s.ku, s.nu, u), stretches(s.dv, &s.kv, s.nv, v));
                        let (i, j, of) = ((0, us.len()), (0, vs.len()), out.grids.len());
                        out.grids.push((us, vs));
                        let block = out.block(of, i, j)?;
                        out.root(block);
                    }
                }
            }
        }
        (!out.roots.is_empty()).then_some(out)
    }

    fn root(&mut self, p: Piece) {
        self.roots.push(self.all.len());
        self.all.push(p);
    }

    /// The surface a line or an arc in the (radius, height) half-plane sweeps about the frame's
    /// axis over the angles `u`; the profile by its control points and weights.
    fn turned(&mut self, fr: &Frame, u: (f64, f64), profile: &[(f64, f64, f64)]) -> Option<()> {
        for arc in arcs(u.0, u.1) {
            let mut pts = Vec::with_capacity(3 * profile.len());
            for (c, s, w) in arc {
                for &(r, z, wp) in profile {
                    let (p, w) = (fr.origin + (fr.x * c + fr.y * s) * r + fr.z * z, w * wp);
                    pts.push([p.x * w, p.y * w, p.z * w, w]);
                }
            }
            self.root(Piece::patch(2, profile.len() - 1, pts)?);
        }
        Some(())
    }
}

impl Pieces<'_> {
    /// A block of spans, held by the control points they use.
    fn block(&self, of: usize, i: (usize, usize), j: (usize, usize)) -> Option<Piece> {
        let s = self.spline?;
        let (us, vs) = &self.grids[of];
        let (rows, cols) = (us[i.0].0 - s.du..=us[i.1 - 1].0, vs[j.0].0 - s.dv..=vs[j.1 - 1].0);
        let (n, m) = (rows.clone().count(), cols.clone().count());
        let hull = rows.flat_map(|r| s.ctrl[r * s.nv + cols.start()..=r * s.nv + cols.end()].iter().copied()).collect();
        Piece::new(Kind::Block { of, i, j }, hull, [0, (n - 1) * m, n * m - 1, m - 1])
    }

    /// The two halves of piece `k`, made when first asked for.
    fn halves(&mut self, k: usize) -> Option<(usize, usize)> {
        if let Some(h) = self.all[k].halves {
            return Some(h);
        }
        let (one, two) = match &self.all[k].kind {
            &Kind::Block { of, i, j } if i.1 - i.0 > 1 || j.1 - j.0 > 1 => {
                if i.1 - i.0 >= j.1 - j.0 {
                    let m = (i.0 + i.1) / 2;
                    (self.block(of, (i.0, m), j)?, self.block(of, (m, i.1), j)?)
                } else {
                    let m = (j.0 + j.1) / 2;
                    (self.block(of, i, (j.0, m))?, self.block(of, i, (m, j.1))?)
                }
            }
            &Kind::Block { of, i, j } => {
                let s = self.spline?;
                let (p, q) = (s.du, s.dv);
                halved(p, q, &bezier(s, self.grids[of].0[i.0], self.grids[of].1[j.0]))?
            }
            Kind::Patch { p, q, pts } => halved(*p, *q, pts)?,
            Kind::Flat => {
                let x = &self.all[k];
                // Across its longest way.
                let far = |a: Vec3| x.hull.iter().copied().max_by(|p, q| p.distance(a).total_cmp(&q.distance(a)));
                let a = far(x.hull[0])?;
                let b = far(a)?;
                let (n, m) = (b - a, (a + b) * 0.5);
                (Piece::flat(cut(&x.hull, m, n))?, Piece::flat(cut(&x.hull, m, -n))?)
            }
        };
        let at = self.all.len();
        self.all.extend([one, two]);
        self.all[k].halves = Some((at, at + 1));
        Some((at, at + 1))
    }
}

/// A convex polygon that holds a flat face: round the control points of its edges. A face's
/// box in its plane can reach well past it (the cap of a round's tool is three-cornered).
/// `None` where an edge has no control points.
fn outline(fr: &Frame, edges: &[(Curve, f64, f64)]) -> Option<Vec<Vec3>> {
    let mut pts: Vec<Vec3> = Vec::new();
    for (c, t0, t1) in edges {
        match c {
            Curve::Line { .. } => pts.extend([c.eval(*t0), c.eval(*t1)]),
            Curve::Circle { frame, radius } => {
                pts.extend(arcs(*t0, *t1).iter().flatten().map(|&(c, s, w)| frame.origin + (frame.x * c + frame.y * s) * (*radius / w)));
            }
            Curve::Spline(s) if s.weights.iter().all(|w| *w > 1e-9) => pts.extend(s.ctrl.iter().copied()),
            _ => return None,
        }
    }
    // Their convex hull, by its lower and upper chains. (Adding zero makes a -0 a 0: sorted
    // before it, it would put points of one x out of order, and lose a corner.)
    let mut flat: Vec<Vec2> = pts.iter().map(|&p| fr.to_local(p)).map(|p| v2(p.x + 0.0, p.y + 0.0)).collect();
    if flat.iter().any(|p| !(p.x + p.y).is_finite()) {
        return None;
    }
    flat.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
    let mut hull: Vec<Vec2> = Vec::new();
    for upper in [false, true] {
        let from = hull.len();
        for k in 0..flat.len() {
            let p = flat[if upper { flat.len() - 1 - k } else { k }];
            while hull.len() >= from + 2 && (hull[hull.len() - 1] - hull[hull.len() - 2]).cross(p - hull[hull.len() - 1]) <= 0.0 {
                hull.pop();
            }
            hull.push(p);
        }
        hull.pop();
    }
    (hull.len() >= 3).then(|| hull.iter().map(|p| fr.origin + fr.x * p.x + fr.y * p.y).collect())
}

/// The part of a convex polygon on the side of `m` that `n` points away from.
fn cut(poly: &[Vec3], m: Vec3, n: Vec3) -> Vec<Vec3> {
    let mut out = Vec::with_capacity(poly.len() + 1);
    for (k, &a) in poly.iter().enumerate() {
        let b = poly[(k + 1) % poly.len()];
        let (da, db) = ((a - m).dot(n), (b - m).dot(n));
        if da <= 0.0 {
            out.push(a);
        }
        if (da < 0.0 && db > 0.0) || (da > 0.0 && db < 0.0) {
            out.push(a + (b - a) * (da / (da - db)));
        }
    }
    out
}

/// The parts of [a, b] in a direction's domain: those inside it, or where the direction closes
/// on itself, the whole of it carried round.
fn parts((a, b): (f64, f64), (lo, hi): (f64, f64), closed: bool) -> Vec<(f64, f64)> {
    if !closed {
        // (A window wholly past the domain is read at its edge.)
        return vec![(a.clamp(lo, hi), b.clamp(lo, hi))];
    }
    let per = hi - lo;
    if b - a >= per {
        return vec![(lo, hi)];
    }
    let from = lo + (a - lo).rem_euclid(per);
    let to = from + (b - a);
    if to <= hi { vec![(from, to)] } else { vec![(from, hi), (lo, to - per)] }
}

/// The knot spans [a, b] runs over, and the part of each (one at least).
fn stretches(p: usize, knots: &[f64], n: usize, (a, b): (f64, f64)) -> Vec<Stretch> {
    let (first, last) = (find_span(p, knots, n, a), find_span(p, knots, n, b));
    let all: Vec<Stretch> = (first..=last).map(|i| (i, a.max(knots[i]), b.min(knots[i + 1]))).filter(|s| s.1 < s.2).collect();
    if all.is_empty() { vec![(first, a, a)] } else { all }
}

/// The Bézier control points of a spline over a part of one span each way.
fn bezier(s: &SplineSurface, (iu, a, b): Stretch, (iv, c, d): Stretch) -> Vec<Pw> {
    let (p, q) = (s.du, s.dv);
    // Each row of control points along v, then the results along u.
    let mut rows: Vec<Vec<Pw>> = Vec::with_capacity(p + 1);
    for r in iu - p..=iu {
        let row: Vec<Pw> = (iv - q..=iv)
            .map(|j| {
                let k = r * s.nv + j;
                let w = s.weights.get(k).copied().unwrap_or(1.0);
                let c = s.ctrl[k];
                [c.x * w, c.y * w, c.z * w, w]
            })
            .collect();
        rows.push((0..=q).map(|k| blossom(q, &s.kv, iv, &row, c, d, k)).collect());
    }
    let cols: Vec<Vec<Pw>> = (0..=q).map(|j| rows.iter().map(|r| r[j]).collect()).collect();
    (0..=p).flat_map(|k| cols.iter().map(move |col| (k, col))).map(|(k, col)| blossom(p, &s.ku, iu, col, a, b, k)).collect()
}

/// Bézier control point `k` over [a, b] of the B-spline piece on span `i` with control points
/// `c`: its polar form at `b` taken k times and `a` for the rest.
fn blossom(p: usize, knots: &[f64], i: usize, c: &[Pw], a: f64, b: f64, k: usize) -> Pw {
    let mut d: Vec<Pw> = c.to_vec();
    for r in 1..=p {
        let t = if r <= k { b } else { a };
        for j in (r..=p).rev() {
            let (k0, k1) = (knots[i + j - p], knots[i + j + 1 - r]);
            let s = (t - k0) / (k1 - k0);
            d[j] = between(&d[j - 1], &d[j], s);
        }
    }
    d[p]
}

fn between(a: &Pw, b: &Pw, s: f64) -> Pw {
    std::array::from_fn(|k| a[k] + (b[k] - a[k]) * s)
}

/// A patch cut across its longer way, by de Casteljau's steps.
fn halved(p: usize, q: usize, pts: &[Pw]) -> Option<(Piece, Piece)> {
    let at = |i: usize, j: usize| {
        let c = pts[i * (q + 1) + j];
        v3(c[0], c[1], c[2]) / c[3]
    };
    let along_u = (1..=p).map(|i| at(i, 0).distance(at(i - 1, 0)).max(at(i, q).distance(at(i - 1, q)))).sum::<f64>();
    let along_v = (1..=q).map(|j| at(0, j).distance(at(0, j - 1)).max(at(p, j).distance(at(p, j - 1)))).sum::<f64>();
    let (mut one, mut two) = (pts.to_vec(), pts.to_vec());
    // Lines of `n + 1` points, `step` apart, from each of `starts`.
    let (n, step, starts): (usize, usize, Vec<usize>) = if along_u >= along_v { (p, q + 1, (0..=q).collect()) } else { (q, 1, (0..=p).map(|i| i * (q + 1)).collect()) };
    for s in starts {
        let mut line: Vec<Pw> = (0..=n).map(|k| pts[s + k * step]).collect();
        for k in 0..=n {
            one[s + k * step] = line[0];
            two[s + (n - k) * step] = line[n - k];
            for m in 0..n - k {
                line[m] = between(&line[m], &line[m + 1], 0.5);
            }
        }
    }
    Some((Piece::patch(p, q, one)?, Piece::patch(p, q, two)?))
}

/// The unit circle from angle `a` to `b` in arcs of a quarter turn at most, each as three
/// control points and weights (a full turn at most: more is the same points again).
fn arcs(a: f64, b: f64) -> Vec<[(f64, f64, f64); 3]> {
    let b = b.min(a + TAU);
    let n = ((b - a) / FRAC_PI_2).ceil().max(1.0) as usize;
    (0..n)
        .map(|k| {
            let at = |s: f64| a + (b - a) * (k as f64 + s) / n as f64;
            let half = 0.5 * (b - a) / n as f64;
            debug_assert!(half < PI / 3.0);
            let w = half.dcos();
            let (s0, c0) = at(0.0).dsin_cos();
            let (sm, cm) = at(0.5).dsin_cos();
            let (s1, c1) = at(1.0).dsin_cos();
            [(c0, s0, 1.0), (cm / w, sm / w, w), (c1, s1, 1.0)]
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use ploceus_geom::math::Math;
    use super::*;

    fn wavy(z: f64, closed: bool) -> Surface {
        let (nu, nv) = (9, 7);
        let knots = |n: usize| -> Vec<f64> { (0..n + 4).map(|k| (k as f64 - 3.0).clamp(0.0, n as f64 - 3.0)).collect() };
        let ctrl = (0..nu).flat_map(|i| (0..nv).map(move |j| v3(10.0 * i as f64, 10.0 * j as f64, z + 4.0 * ((i * 7 + j * 3) as f64).dsin()))).collect();
        let weights = (0..nu * nv).map(|k| 1.0 + 0.5 * (k as f64).dcos()).collect();
        Surface::Spline(std::sync::Arc::new(SplineSurface::new(3, 3, knots(nu), knots(nv), nu, nv, ctrl, weights, closed, false, 1e-6)))
    }

    fn face(surf: &Surface, u: (f64, f64), v: (f64, f64)) -> FaceDomain<'_> {
        FaceDomain { surf, uv_lo: v2(u.0, v.0), uv_hi: v2(u.1, v.1), lo: Vec3::ZERO, hi: Vec3::ZERO, edges: &[] }
    }

    /// Every piece's hull holds the surface over the window, however far it is cut.
    #[test]
    fn pieces_hold_the_surface() {
        let f = Frame::new(v3(1.0, 2.0, 3.0), v3(0.3, 0.2, 1.0), Vec3::X);
        let windows = [
            (Surface::Plane { frame: f }, (-3.0, 4.0), (0.0, 9.0)),
            (Surface::Cylinder { frame: f, radius: 7.0 }, (1.0, 6.5), (-2.0, 5.0)),
            (Surface::Cone { frame: f, radius: 7.0, half_angle: 0.4 }, (5.0, 8.0), (-2.0, 5.0)),
            (Surface::Sphere { frame: f, radius: 7.0 }, (0.0, 3.0), (-1.2, 1.5)),
            (Surface::Torus { frame: f, major: 9.0, minor: 2.0 }, (2.0, 7.0), (1.0, 6.0)),
            (wavy(0.0, false), (0.7, 5.2), (0.0, 3.9)),
        ];
        for (s, u, v) in &windows {
            let mut p = Pieces::new(&face(s, *u, *v)).unwrap();
            let mut k = 0;
            while k < p.all.len() && p.all.len() < 400 {
                p.halves(k).unwrap();
                k += 1;
            }
            for i in 0..=20 {
                for j in 0..=20 {
                    let q = s.eval(u.0 + (u.1 - u.0) * i as f64 / 20.0, v.0 + (v.1 - v.0) * j as f64 / 20.0);
                    let holds = |x: &Piece| {
                        let past = (x.lo - q).max(q - x.hi);
                        past.x.max(past.y).max(past.z) < 1e-9 && x.thin.is_none_or(|(n, l, h)| (l - 1e-9..=h + 1e-9).contains(&q.dot(n)))
                    };
                    assert!(p.all.iter().filter(|x| x.halves.is_none()).any(holds), "{} at {i} {j}", s.kind());
                }
            }
        }
    }

    #[test]
    fn apart_only_when_apart() {
        let (u, v) = ((0.0, 6.0), (0.0, 4.0));
        let (low, high, near) = (wavy(0.0, false), wavy(1.0, false), wavy(0.005, false));
        assert!(apart(&face(&low, u, v), &face(&high, u, v)));
        assert!(!apart(&face(&low, u, v), &face(&near, u, v)));
        // Side by side, sharing the edge between them.
        assert!(!apart(&face(&low, (0.0, 3.0), v), &face(&low, (3.0, 6.0), v)));
        let ball = |x: f64, r: f64| Surface::Sphere { frame: Frame::WORLD.offset(v3(x, 0.0, 0.0)), radius: r };
        let whole = ((0.0, TAU), (-FRAC_PI_2, FRAC_PI_2));
        assert!(apart(&face(&ball(0.0, 5.0), whole.0, whole.1), &face(&ball(0.5, 4.0), whole.0, whole.1)));
        assert!(!apart(&face(&ball(0.0, 5.0), whole.0, whole.1), &face(&ball(1.0, 4.0), whole.0, whole.1)));
        let plane = |z: f64| Surface::Plane { frame: Frame::WORLD.offset(v3(0.0, 0.0, z)) };
        let around = ((-20.0, 20.0), (-20.0, 20.0));
        assert!(apart(&face(&ball(0.0, 5.0), whole.0, whole.1), &face(&plane(5.1), around.0, around.1)));
        assert!(!apart(&face(&ball(0.0, 5.0), whole.0, whole.1), &face(&plane(4.9), around.0, around.1)));
    }
}
