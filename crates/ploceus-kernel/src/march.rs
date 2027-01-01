//! General surface/surface intersection by marching, and the numeric fallbacks spline
//! geometry needs (curve/curve meetings, ray/spline surface, projected pcurves).
//!
//! Used only where no closed form exists (`intersect::surfaces` says Unsupported): tori
//! meeting off a common axis, a torus against a sphere, anything against a spline surface.
//!
//! 1. Seeds: where the faces' boundary edges cross the other surface (every piece of
//!    intersection that leaves a face crosses its boundary there), plus sign changes of the
//!    other surface's (signed) distance along a grid over each face's (u, v) window, for
//!    loops lying inside both faces; and, for loops smaller than its cells, the way down from
//!    each point of the grid nearer the other surface than all round it.
//! 2. Each seed is refined onto both surfaces by Newton in (u_a, v_a, u_b, v_b) and traced
//!    both ways along t = n_a x n_b, the step set by the curve's turning, each new point
//!    corrected onto both surfaces in the plane square to the step, until the trace leaves
//!    the faces' common box, closes on itself, or meets a tangency (n_a parallel to n_b).
//! 3. The points (with their exact tangents) make a chain of cubic Hermite pieces over arc
//!    length, checked at every piece's middle against the true intersection and split until
//!    within `FIT_TOL`; the worst deviation is stored on the curve.

use ploceus_geom::math::Math;
use ploceus_geom::{Curve, PCurve, SplineCurve, SplineSurface, Surface, Vec2, Vec3, tol, v2, v3};
use std::f64::consts::TAU;
use std::sync::Arc;

/// Fitted intersection curves stay this close to the exact intersection (mm).
pub const FIT_TOL: f64 = 2e-8;

/// Surfaces whose normals are this close to parallel (the sine between them) touch, as far
/// as placing a point of both goes: across their intersection it is off by their own error
/// over the sine.
const TOUCHING: f64 = 1e-3;

/// One face's part in an intersection: its surface, its (u, v) window (unwrapped, as its
/// pcurves have it), its 3D box, and its boundary edges (curve, t0, t1).
pub struct FaceDomain<'a> {
    pub surf: &'a Surface,
    pub uv_lo: Vec2,
    pub uv_hi: Vec2,
    pub lo: Vec3,
    pub hi: Vec3,
    pub edges: &'a [(Curve, f64, f64)],
}

#[derive(Clone, Copy, Debug)]
struct Pt {
    a: Vec2,
    b: Vec2,
    p: Vec3,
    t: Vec3,
}

/// The point, the partials and the natural normal (unnormalised) at (u, v).
fn frame_at(s: &Surface, uv: Vec2) -> (Vec3, Vec3, Vec3, Vec3) {
    let (p, su, sv) = s.eval_derivs(uv.x, uv.y);
    (p, su, sv, su.cross(sv))
}

/// A signed distance-like function that is zero exactly on the surface: the implicit
/// equation for analytic surfaces, the signed distance to the closest point on a spline.
fn side(s: &Surface, p: Vec3) -> f64 {
    match s {
        Surface::Spline(sp) => sp.side(p),
        _ => s.implicit(p).map_or(0.0, |x| x.0),
    }
}

/// The unit tangent of the intersection at a point on both, or None where the surfaces
/// touch (normals parallel).
fn tangent(na: Vec3, nb: Vec3) -> Option<Vec3> {
    let (a, b) = (na.try_normalized()?, nb.try_normalized()?);
    let t = a.cross(b);
    (t.length() > 1e-7).then(|| t.normalized())
}

/// `solve_dense` for a few unknowns, without its vectors.
fn solve<const N: usize>(mut a: [[f64; N]; N], mut b: [f64; N]) -> [f64; N] {
    for c in 0..N {
        let piv = (c..N).max_by(|&i, &j| a[i][c].abs().total_cmp(&a[j][c].abs())).unwrap();
        a.swap(c, piv);
        b.swap(c, piv);
        let d = a[c][c];
        if d.abs() < 1e-300 {
            continue;
        }
        for r in c + 1..N {
            let f = a[r][c] / d;
            if f == 0.0 {
                continue;
            }
            for k in c..N {
                a[r][k] -= f * a[c][k];
            }
            b[r] -= f * b[c];
        }
    }
    let mut x = [0.0; N];
    for r in (0..N).rev() {
        let mut s = b[r];
        for k in r + 1..N {
            s -= a[r][k] * x[k];
        }
        x[r] = if a[r][r].abs() > 1e-300 { s / a[r][r] } else { 0.0 };
    }
    x
}

/// Newton onto both surfaces, in the plane through `q` with normal `n`.
fn correct(sa: &Surface, sb: &Surface, mut a: Vec2, mut b: Vec2, q: Vec3, n: Vec3) -> Option<(Vec2, Vec2, Vec3)> {
    let scale = 1.0 + q.length();
    for it in 0..14 {
        let (pa, sua, sva, _) = frame_at(sa, a);
        let (pb, sub, svb, _) = frame_at(sb, b);
        let f = [pa.x - pb.x, pa.y - pb.y, pa.z - pb.z, n.dot(pa - q)];
        let err = (pa - pb).length();
        if err < 1e-13 * scale && f[3].abs() < 1e-11 * scale && it > 0 {
            return Some((a, b, (pa + pb) * 0.5));
        }
        let rows = [
            [sua.x, sva.x, -sub.x, -svb.x],
            [sua.y, sva.y, -sub.y, -svb.y],
            [sua.z, sva.z, -sub.z, -svb.z],
            [n.dot(sua), n.dot(sva), 0.0, 0.0],
        ];
        let x = solve(rows, f.map(|v| -v));
        if x.iter().any(|v| !v.is_finite()) {
            return None;
        }
        // Keep each step modest: a wild step means the start was too far.
        let lim = 0.5;
        let (da, db) = (v2(x[0], x[1]), v2(x[2], x[3]));
        if da.length() > lim * (1.0 + a.length()) || db.length() > lim * (1.0 + b.length()) {
            return None;
        }
        a = a + da;
        b = b + db;
    }
    let (pa, pb) = (sa.eval(a.x, a.y), sb.eval(b.x, b.y));
    ((pa - pb).length() < 1e-10 * scale && n.dot(pa - q).abs() < 1e-8 * scale).then(|| (a, b, (pa + pb) * 0.5))
}

/// Least-squares (du, dv) with S_u du + S_v dv = d.
fn uv_step(su: Vec3, sv: Vec3, d: Vec3) -> Vec2 {
    let (a, b, c) = (su.dot(su), su.dot(sv), sv.dot(sv));
    let (r1, r2) = (su.dot(d), sv.dot(d));
    let det = a * c - b * b;
    if det.abs() < 1e-300 {
        return v2(0.0, 0.0);
    }
    v2((c * r1 - b * r2) / det, (a * r2 - b * r1) / det)
}

/// The (u, v) halfway between two nearby points, wrapping periodic parameters.
fn mid_uv(s: &Surface, a: Vec2, b: Vec2) -> Vec2 {
    let half = |x: f64, y: f64, per: Option<f64>| match per {
        Some(p) => x + ((y - x) - ((y - x) / p).round() * p) * 0.5,
        None => (x + y) * 0.5,
    };
    v2(half(a.x, b.x, s.u_period()), half(a.y, b.y, s.v_period()))
}

/// Is (u, v) inside the surface's own domain (open spline directions are bounded)?
fn in_domain(s: &Surface, uv: Vec2) -> bool {
    match s {
        Surface::Spline(sp) => {
            let ((a, b), (c, d)) = (sp.domain_u(), sp.domain_v());
            let e = 1e-9;
            (sp.closed_u || (uv.x >= a - e * (b - a) && uv.x <= b + e * (b - a))) && (sp.closed_v || (uv.y >= c - e * (d - c) && uv.y <= d + e * (d - c)))
        }
        _ => true,
    }
}

fn clamp_domain(s: &Surface, uv: Vec2) -> Vec2 {
    match s {
        Surface::Spline(sp) => {
            let ((a, b), (c, d)) = (sp.domain_u(), sp.domain_v());
            v2(if sp.closed_u { uv.x } else { uv.x.clamp(a, b) }, if sp.closed_v { uv.y } else { uv.y.clamp(c, d) })
        }
        _ => uv,
    }
}

struct Ctx<'a> {
    sa: &'a Surface,
    sb: &'a Surface,
    lo: Vec3,
    hi: Vec3,
    hmax: f64,
}

impl Ctx<'_> {
    fn inside(&self, p: Vec3) -> bool {
        p.x >= self.lo.x && p.y >= self.lo.y && p.z >= self.lo.z && p.x <= self.hi.x && p.y <= self.hi.y && p.z <= self.hi.z
    }

    /// The sine of the angle between the surfaces at a point of both.
    fn sine(&self, p: &Pt) -> f64 {
        let (_, _, _, na) = frame_at(self.sa, p.a);
        let (_, _, _, nb) = frame_at(self.sb, p.b);
        match (na.try_normalized(), nb.try_normalized()) {
            (Some(a), Some(b)) => a.cross(b).length(),
            _ => 0.0,
        }
    }

    /// A seed: refine a point near both surfaces (with its parameters on each).
    fn seed(&self, a: Vec2, b: Vec2, x: Vec3) -> Option<Pt> {
        let (_, _, _, na) = frame_at(self.sa, a);
        let (_, _, _, nb) = frame_at(self.sb, b);
        // The plane through x across the intersection's direction (if the normals give one).
        let t0 = tangent(na, nb)?;
        let (a, b, p) = correct(self.sa, self.sb, a, b, x, t0)?;
        if !in_domain(self.sa, a) || !in_domain(self.sb, b) {
            return None;
        }
        let (_, _, _, na) = frame_at(self.sa, a);
        let (_, _, _, nb) = frame_at(self.sb, b);
        let t = tangent(na, nb)?;
        Some(Pt { a, b, p, t })
    }

    /// One step of length about `h` from `s` in direction `dir` (+1 / -1 along the tangent).
    fn step(&self, s: &Pt, h: f64, dir: f64) -> Option<Pt> {
        let d = s.t * (h * dir);
        let (_, sua, sva, _) = frame_at(self.sa, s.a);
        let (_, sub, svb, _) = frame_at(self.sb, s.b);
        let q = s.p + d;
        let (a, b, p) = correct(self.sa, self.sb, s.a + uv_step(sua, sva, d), s.b + uv_step(sub, svb, d), q, s.t)?;
        let (_, _, _, na) = frame_at(self.sa, a);
        let (_, _, _, nb) = frame_at(self.sb, b);
        let t = tangent(na, nb)?;
        // Same branch: moved about h, forwards, turning a little.
        let moved = p - s.p;
        if moved.dot(s.t) * dir <= 0.5 * h || moved.length() > 1.5 * h || t.dot(s.t) < 0.9 {
            return None;
        }
        Some(Pt { a, b, p, t })
    }

    /// Trace from `s0` one way. Returns the points (excluding s0) and whether the trace came
    /// back to s0 (a closed loop).
    fn trace(&self, s0: &Pt, dir: f64) -> (Vec<Pt>, bool) {
        let mut out: Vec<Pt> = Vec::new();
        let mut cur = *s0;
        let mut h = self.hmax.min(0.05 * (self.hi - self.lo).length()).max(1e-4);
        let mut travelled = 0.0;
        for _ in 0..200_000 {
            if crate::budget::over("marching an intersection curve") {
                break;
            }
            let mut next = None;
            let mut tries = 0;
            while tries < 40 {
                if let Some(n) = self.step(&cur, h, dir) {
                    // Turning limit and fitting limit from the curvature over the step.
                    let ang = cur.t.dot(n.t).clamp(-1.0, 1.0).dacos();
                    if ang > 0.12 && h > 1e-6 {
                        h *= 0.5;
                        tries += 1;
                        continue;
                    }
                    next = Some((n, ang));
                    break;
                }
                h *= 0.5;
                tries += 1;
                if h < 1e-9 {
                    break;
                }
            }
            let Some((n, ang)) = next else { return (out, false) };
            let len = n.p.distance(cur.p);
            travelled += len;
            // Closing on the seed: the seed lies just ahead, within this step.
            if travelled > 3.0 * len && out.len() > 2 {
                let back = s0.p - cur.p;
                if back.length() <= 1.05 * len && back.dot(cur.t) * dir > 0.0 && s0.t.dot(cur.t) > 0.9 {
                    return (out, true);
                }
            }
            let inside = self.inside(n.p) && in_domain(self.sa, n.a) && in_domain(self.sb, n.b);
            if !inside && !(in_domain(self.sa, n.a) && in_domain(self.sb, n.b)) {
                // Off a spline's own edge: step only as far as the edge (bisecting the step
                // length), so the curve reaches it.
                let (mut lo, mut hi) = (0.0, h);
                let mut last = None;
                for _ in 0..48 {
                    let m = 0.5 * (lo + hi);
                    match self.step(&cur, m, dir) {
                        Some(q) if in_domain(self.sa, q.a) && in_domain(self.sb, q.b) => {
                            lo = m;
                            last = Some(q);
                        }
                        _ => hi = m,
                    }
                    if hi - lo < 1e-10 {
                        break;
                    }
                }
                if let Some(q) = last
                    && q.p.distance(cur.p) > 1e-9
                {
                    out.push(q);
                }
                return (out, false);
            }
            out.push(n);
            if !inside {
                return (out, false);
            }
            cur = n;
            // Next step: grow, limited by the turning rate and by the fit tolerance
            // (a cubic through points h apart on a curve of radius R deviates ~h^4 / 384 R^3).
            let kappa = (ang / len.max(1e-12)).max(1e-9);
            let by_fit = (384.0 * FIT_TOL * 0.5 / (kappa * kappa * kappa)).dpowf(0.25);
            let by_turn = 0.08 / kappa;
            h = (h * 1.6).min(by_fit).min(by_turn).min(self.hmax).max(1e-5);
        }
        (out, false)
    }
}

/// Arc-length parameters of a chain of points with unit tangents: each chord stretched to
/// the circular arc with the same end tangents.
fn arc_params(pts: &[Vec3], ts: &[Vec3]) -> Vec<f64> {
    let mut out = vec![0.0];
    for k in 1..pts.len() {
        let c = pts[k].distance(pts[k - 1]);
        let th = ts[k].dot(ts[k - 1]).clamp(-1.0, 1.0).dacos();
        let l = if th > 1e-8 { c * (th / 2.0) / (th / 2.0).dsin() } else { c };
        out.push(out[k - 1] + l);
    }
    out
}

/// Fit a chain of points on the intersection, inserting exact points where the cubic
/// strays more than FIT_TOL. Returns the curve.
fn fit(ctx: &Ctx, mut pts: Vec<Pt>, closed: bool) -> Option<Curve> {
    if pts.len() < 2 {
        return None;
    }
    let mut worst = 0.0;
    for _pass in 0..8 {
        let ps: Vec<Vec3> = pts.iter().map(|p| p.p).collect();
        let ts: Vec<Vec3> = pts.iter().map(|p| p.t).collect();
        let params = arc_params(&ps, &ts);
        let curve = SplineCurve::hermite(&params, &ps, &ts, closed, FIT_TOL);
        // Check each piece at its middle (and quarter points on long ones).
        let (d0, _) = curve.domain();
        let map = if closed { TAU / params[params.len() - 1] } else { 1.0 };
        let mut insert: Vec<(usize, Pt)> = Vec::new();
        worst = 0.0f64;
        for k in 0..pts.len() - 1 {
            let tm = d0 + (params[k] + params[k + 1]) / 2.0 * map;
            let m = curve.eval(tm);
            let dir = curve.deriv(tm).try_normalized().unwrap_or(pts[k].t);
            // Midway in (u, v), across a seam the short way (a closed loop's last step
            // comes back to its seed's parameters, a period away round a winding loop).
            let (a0, b0) = (mid_uv(ctx.sa, pts[k].a, pts[k + 1].a), mid_uv(ctx.sb, pts[k].b, pts[k + 1].b));
            let Some((a, b, q)) = correct(ctx.sa, ctx.sb, a0, b0, m, dir).or_else(|| correct(ctx.sa, ctx.sb, ctx.sa.project(m), ctx.sb.project(m), m, dir)) else {
                if std::env::var_os("PLOCEUS_MARCH_DEBUG").is_some() {
                    eprintln!("  fit: no check at {m:?}");
                }
                continue;
            };
            let (_, _, _, na) = frame_at(ctx.sa, a);
            let (_, _, _, nb) = frame_at(ctx.sb, b);
            // Where the surfaces touch, the point found is no better placed across the curve
            // than the curve's own: it is the surfaces the curve has to stay on there.
            let e = match (na.try_normalized(), nb.try_normalized()) {
                (Some(ua), Some(ub)) if ua.cross(ub).length() < TOUCHING => (q - m).dot(ua).abs().max((q - m).dot(ub).abs()),
                _ => q.distance(m),
            };
            worst = worst.max(e);
            if e > FIT_TOL {
                if let Some(t) = tangent(na, nb) {
                    let t = if t.dot(pts[k].t) < 0.0 { -t } else { t };
                    insert.push((k + 1, Pt { a, b, p: q, t }));
                }
            }
        }
        if insert.is_empty() {
            if std::env::var_os("PLOCEUS_MARCH_DEBUG").is_some() {
                eprintln!("  fit: {} points, worst {worst:e}", pts.len());
            }
            let c = SplineCurve::hermite(&params, &ps, &ts, closed, worst.max(1e-12));
            return Some(Curve::Spline(Arc::new(c)));
        }
        // Each new point goes in before point k (k rising, one each): one pass, not a shift
        // of the whole run per point (a long trace refined in many places spent most of its
        // time moving memory).
        let mut merged = Vec::with_capacity(pts.len() + insert.len());
        let mut extra = insert.into_iter().peekable();
        for (i, p) in pts.into_iter().enumerate() {
            while let Some((_, q)) = extra.next_if(|(k, _)| *k == i) {
                merged.push(q);
            }
            merged.push(p);
        }
        merged.extend(extra.map(|(_, q)| q));
        pts = merged;
    }
    let ps: Vec<Vec3> = pts.iter().map(|p| p.p).collect();
    let ts: Vec<Vec3> = pts.iter().map(|p| p.t).collect();
    let params = arc_params(&ps, &ts);
    Some(Curve::Spline(Arc::new(SplineCurve::hermite(&params, &ps, &ts, closed, worst.max(FIT_TOL)))))
}

/// An open trace's ends moved onto the exact boundary points next to them. A trace stops
/// where it leaves a face, found by bisecting its step; where the curve meets that edge at
/// a grazing angle (a cylinder tangent to a loft's top edge) the point is badly placed
/// along the edge (1e-4 mm off for a distance of 1e-9 to both surfaces), while the
/// crossing of an edge with the other surface (a seed found along that edge), or of an
/// edge of one face with an edge of the other, at the same place is exact.
///
/// Where the surfaces touch at the end (two rounds running out on one face, each tangent to
/// it along its own edge: they are tangent to each other where those edges cross, and the
/// crease between them ends there), the trace's last steps are not placed at all: across
/// the curve a point is off by the surfaces' own error over the sine between them, which
/// goes to nothing. The crossing of the two edges is the end, and the steps that close to
/// it are left out: the curve runs to it from the last one well placed.
fn snap_ends(ctx: &Ctx, fa: &FaceDomain, fb: &FaceDomain, pts: &mut Vec<Pt>, boundary: &[Pt], near: f64) {
    for last in [false, true] {
        let n = pts.len();
        let k = if last { n - 1 } else { 0 };
        let p = pts[k].p;
        let mut cands: Vec<Pt> = boundary.iter().filter(|b| b.p.distance(p) < near).copied().collect();
        // Edges of each face passing near the end, and where an edge of one meets one of the other.
        let close = |f: &FaceDomain| -> Vec<(Curve, f64, f64)> {
            f.edges
                .iter()
                .filter(|(c, t0, t1)| {
                    let t = c.project(p);
                    let (lo, hi) = (t0.min(*t1), t0.max(*t1));
                    (c.is_periodic() || (t >= lo - 1e-9 && t <= hi + 1e-9)) && c.eval(t).distance(p) < near
                })
                .cloned()
                .collect()
        };
        let (ea, eb) = (close(fa), close(fb));
        let bx = (p - v3(near, near, near), p + v3(near, near, near));
        let mut met: Vec<Pt> = Vec::new();
        for (c1, a0, a1) in &ea {
            for (c2, b0, b1) in &eb {
                for (s1, s2) in crate::intersect::curves_near(c1, c2, &bx) {
                    let q = c1.eval(s1);
                    let within = |c: &Curve, t: f64, t0: f64, t1: f64| c.is_periodic() || (t >= t0.min(t1) - 1e-9 && t <= t0.max(t1) + 1e-9);
                    if q.distance(p) < near && q.distance(c2.eval(s2)) < 1e-7 && within(c1, s1, *a0, *a1) && within(c2, s2, *b0, *b1) {
                        let unwrap = |s: &Surface, uv: Vec2, hint: Vec2| {
                            let w = |x: f64, h: f64, per: Option<f64>| per.map_or(x, |pp| x + ((h - x) / pp).round() * pp);
                            v2(w(uv.x, hint.x, s.u_period()), w(uv.y, hint.y, s.v_period()))
                        };
                        let a = unwrap(ctx.sa, ctx.sa.project(q), pts[k].a);
                        let b = unwrap(ctx.sb, ctx.sb.project(q), pts[k].b);
                        met.push(Pt { a, b, p: q, t: pts[k].t });
                    }
                }
            }
        }
        let nearest = |c: &[Pt]| c.iter().copied().min_by(|x, y| x.p.distance(p).total_cmp(&y.p.distance(p)));
        if ctx.sine(&pts[k]) < TOUCHING
            && let Some(b) = nearest(&met)
        {
            // The steps left out: those within the reach of what moved the end (a curve
            // that misses the point by m bends away from it over a few m).
            let reach = 8.0 * b.p.distance(p);
            let far = |q: &Pt| q.p.distance(b.p) > reach && q.p.distance(p) > reach;
            let kept = if last { (0..n - 1).rev().find(|&j| far(&pts[j])) } else { (1..n).find(|&j| far(&pts[j])) };
            if let Some(j) = kept {
                // Along the trace, from the last step kept to the end or back from it.
                let along = if last { b.p - pts[j].p } else { pts[j].p - b.p };
                if let Some(c) = along.try_normalized()
                    && c.dot(pts[j].t) > 0.9
                {
                    // (The end's own direction is no more to be had than its place: the
                    // arc's that leaves the kept step along its direction.)
                    let t = (c * (2.0 * c.dot(pts[j].t)) - pts[j].t).normalized();
                    if last {
                        pts.truncate(j + 1);
                        pts.push(Pt { t, ..b });
                    } else {
                        pts.drain(..j);
                        pts.insert(0, Pt { t, ..b });
                    }
                    continue;
                }
            }
        }
        cands.extend(met);
        if let Some(b) = nearest(&cands) {
            // Not past the neighbour: the snapped end keeps the trace's order.
            let other = pts[if k == 0 { 1 } else { n - 2 }].p;
            if b.p.distance(other) > 0.5 * p.distance(other) {
                let t = if b.t.dot(pts[k].t) < 0.0 { -b.t } else { b.t };
                pts[k] = Pt { t, ..b };
            }
        }
    }
}

/// Is the curve over [t0, t1] certain to lie outside the box marched in?
fn apart(c: &Curve, t0: f64, t1: f64, ctx: &Ctx) -> bool {
    let chord = |g: f64| {
        let (p, q) = (c.eval(t0), c.eval(t1));
        Some((p.min(q) - v3(g, g, g), p.max(q) + v3(g, g, g)))
    };
    let held = match c {
        Curve::Line { .. } => chord(0.0),
        // (An arc leaves its chord by no more than r (dt / 2)^2 / 2.)
        &Curve::Circle { radius, .. } => chord(radius * (t1 - t0).powi(2) / 8.0),
        Curve::Spline(s) => s.hull_box_over(t0, t1),
        Curve::Section(_) => None,
    };
    let Some((lo, hi)) = held else { return false };
    let e = 1e-9 * (1.0 + ctx.lo.length() + ctx.hi.length());
    lo.x > ctx.hi.x + e || lo.y > ctx.hi.y + e || lo.z > ctx.hi.z + e || hi.x < ctx.lo.x - e || hi.y < ctx.lo.y - e || hi.z < ctx.lo.z - e
}

/// Points of the curves traced so far, for skipping seeds already on one.
fn near_traced(traced: &[Vec<Vec3>], p: Vec3, tol: f64) -> bool {
    traced.iter().any(|poly| {
        poly.windows(2).any(|w| {
            let d = w[1] - w[0];
            let l2 = d.dot(d);
            let t = if l2 > 0.0 { ((p - w[0]).dot(d) / l2).clamp(0.0, 1.0) } else { 0.0 };
            (w[0] + d * t).distance(p) < tol
        })
    })
}

/// Where `f` changes sign between `s0` and `s1` (where it is `ends`), found by halving; or
/// `None` where it does not, or where `idle` finds the crossing of no use. `idle` is asked once
/// the stretch is short, and says no where it is still too long or not sure (its last argument:
/// whether it is asked for the last time).
fn crossing((s0, s1): (f64, f64), ends: (f64, f64), f: &dyn Fn(f64) -> f64, idle: &dyn Fn(f64, f64, bool) -> bool) -> Option<f64> {
    let (fa, fb) = ends;
    if !(fa.is_finite() && fb.is_finite()) {
        return None;
    }
    if fa == 0.0 {
        return Some(s0);
    }
    if (fa < 0.0) == (fb < 0.0) || fb == 0.0 {
        return None;
    }
    const LAST: usize = 24;
    let (mut lo, mut hi) = (s0, s1);
    for k in 1..=60 {
        let m = 0.5 * (lo + hi);
        // (No number left between them: the rest of the halvings change nothing.)
        if m == lo || m == hi {
            break;
        }
        if (f(m) < 0.0) == (fa < 0.0) { lo = m } else { hi = m }
        if (12..=LAST).contains(&k) && k % 4 == 0 && idle(lo, hi, k == LAST) {
            return None;
        }
    }
    Some(0.5 * (lo + hi))
}

/// Past the edge of `other` the side a point is on changes with no crossing there: the
/// surfaces are apart. Such a change of side between two points a hair apart (`p` and `q`)
/// seldom leads Newton to a place where they do meet; `seed` tells, from either point and
/// from halfway.
fn no_seed(other: &Surface, p: Vec3, q: Vec3, seed: &dyn Fn(f64) -> Option<Pt>, lo: f64, hi: f64) -> bool {
    gap(other, p).min(gap(other, q)) > 100.0 * p.distance(q) && [lo, 0.5 * (lo + hi), hi].iter().all(|&s| seed(s).is_none())
}

/// The point of a surface nearest to `p`, for a test that 1e-12 of its domain cannot sway.
fn project_nearly(s: &Surface, p: Vec3) -> Vec2 {
    match s {
        Surface::Spline(sp) => sp.project_nearly(p),
        _ => s.project(p),
    }
}

/// About how far `p` is from the surface.
fn gap(s: &Surface, p: Vec3) -> f64 {
    match s {
        Surface::Spline(sp) => {
            let uv = sp.project_nearly(p);
            sp.eval(uv.x, uv.y).distance(p)
        }
        _ => s.implicit(p).map_or(f64::INFINITY, |(g, d)| g.abs() / d.length().max(1e-300)),
    }
}

/// The intersection curves of two faces' surfaces inside the faces' common box. Curves may
/// run past the faces; the boolean trims them to the faces.
pub fn intersect_faces(fa: &FaceDomain, fb: &FaceDomain) -> Result<Vec<Curve>, String> {
    // The faces' boxes come from samples, so a doubly curved face may bulge a little past
    // its box: trace well beyond it (the boolean trims the curves to the faces anyway).
    let pad = 1e-4 + 0.05 * ((fa.hi - fa.lo).length().min((fb.hi - fb.lo).length()));
    let lo = fa.lo.max(fb.lo) - v3(pad, pad, pad);
    let hi = fa.hi.min(fb.hi) + v3(pad, pad, pad);
    if lo.x > hi.x || lo.y > hi.y || lo.z > hi.z {
        return Ok(Vec::new());
    }
    let diag = (hi - lo).length();
    let ctx = Ctx { sa: fa.surf, sb: fb.surf, lo, hi, hmax: (diag / 8.0).max(1e-3) };
    let mut seeds: Vec<Pt> = Vec::new();
    let in_box = |p: Vec3| ctx.inside(p);
    // Boundary edges of each face against the other surface.
    for (me, other, mine_is_a) in [(fa, fb, true), (fb, fa, false)] {
        for (c, t0, t1) in me.edges {
            let n = c.sample_params(*t0, *t1, 0.05 * diag.max(1e-3), 0.15).len().max(2) * 4;
            let xs: Vec<f64> = (0..=n).map(|k| t0 + (t1 - t0) * k as f64 / n as f64).collect();
            let f = |t: f64| side(other.surf, c.eval(t));
            // Only crossings in the box count: a stretch all outside it needs no looking at.
            let near: Vec<bool> = xs.windows(2).map(|w| !apart(c, w[0], w[1], &ctx)).collect();
            let vals: Vec<f64> = (0..=n).map(|k| if (k > 0 && near[k - 1]) || (k < n && near[k]) { f(xs[k]) } else { f64::NAN }).collect();
            let seed = |t: f64, project: &dyn Fn(&Surface, Vec3) -> Vec2| {
                let x = c.eval(t);
                if !in_box(x) {
                    return None;
                }
                let (ua, ub) = (project(me.surf, x), project(other.surf, x));
                let (a, b) = if mine_is_a { (ua, ub) } else { (ub, ua) };
                ctx.seed(a, b, x)
            };
            let idle = |t0: f64, t1: f64, last: bool| last && no_seed(other.surf, c.eval(t0), c.eval(t1), &|t| seed(t, &project_nearly), t0, t1);
            for k in (0..n).filter(|&k| near[k]) {
                let root = crossing((xs[k], xs[k + 1]), (vals[k], vals[k + 1]), &f, &idle);
                seeds.extend(root.and_then(|t| seed(t, &|s, x| s.project(x))));
            }
        }
    }
    // Where curves cross the faces' boundaries, found exactly (a sign change along an
    // edge): a trace ending next to one ends there.
    let boundary: Vec<Pt> = seeds.clone();
    // Trace, skipping seeds on curves already traced.
    let mut traced: Vec<Vec<Vec3>> = Vec::new();
    // The curve in `out` each traced polyline became, if it fitted.
    let mut curve_of: Vec<Option<usize>> = Vec::new();
    let mut out = Vec::new();
    let skip_tol = 1e-4 * (1.0 + diag);
    let dbg = std::env::var_os("PLOCEUS_MARCH_DEBUG").is_some();
    if dbg {
        eprintln!("march: {} seeds on the boundaries", seeds.len());
    }
    let mut take = |s: Pt, traced: &mut Vec<Vec<Vec3>>| {
        if !ctx.inside(s.p) || near_traced(traced, s.p, skip_tol) {
            return;
        }
        let (fwd, closed) = ctx.trace(&s, 1.0);
        if dbg {
            eprintln!("  seed {:?} uv b {:?}: fwd {} closed {closed}", s.p, s.b, fwd.len());
        }
        let pts: Vec<Pt> = if closed {
            std::iter::once(s).chain(fwd).chain(std::iter::once(s)).collect()
        } else {
            let (back, _) = ctx.trace(&s, -1.0);
            // Tangents are all the natural n_a x n_b, whichever way the trace ran.
            let mut v: Vec<Pt> = back.into_iter().rev().collect();
            v.push(s);
            v.extend(fwd);
            v
        };
        if pts.len() < 2 {
            return;
        }
        let mut pts = pts;
        if !closed {
            snap_ends(&ctx, fa, fb, &mut pts, &boundary, skip_tol);
        }
        let raw: Vec<Vec3> = pts.iter().map(|p| p.p).collect();
        // A trace that stopped short of the faces' edge leaves the rest of its curve to a
        // later seed, which traces the whole curve again: keep the longer of the two.
        let len = |ps: &[Vec3]| ps.windows(2).map(|w| w[0].distance(w[1])).sum::<f64>();
        let again = (0..traced.len()).find(|&j| {
            let near = raw.iter().filter(|&&p| near_traced(std::slice::from_ref(&traced[j]), p, skip_tol)).count();
            2 * near >= raw.len()
        });
        if let Some(j) = again
            && len(&raw) <= len(&traced[j]) + skip_tol
        {
            return;
        }
        match fit(&ctx, pts, closed) {
            Some(c) => {
                // Later seeds are tested against the fitted curve, sampled finely: chords of
                // the marching steps sag too far from it.
                let dense = if let Curve::Spline(sp) = &c {
                    let mut dense = Vec::new();
                    for (a, b) in sp.spans() {
                        for k in 0..8 {
                            dense.push(sp.eval(a + (b - a) * k as f64 / 8.0));
                        }
                    }
                    dense.push(sp.eval(sp.domain().1));
                    dense
                } else {
                    raw
                };
                match again {
                    Some(j) => {
                        traced[j] = dense;
                        if let Some(k) = curve_of[j] {
                            out[k] = c;
                        } else {
                            curve_of[j] = Some(out.len());
                            out.push(c);
                        }
                    }
                    None => {
                        traced.push(dense);
                        curve_of.push(Some(out.len()));
                        out.push(c);
                    }
                }
            }
            None => {
                if again.is_none() {
                    traced.push(raw);
                    curve_of.push(None);
                }
            }
        }
    };
    for s in seeds {
        take(s, &mut traced);
    }
    // Grids over each face's (u, v) window, for loops inside both faces. Their seeds are traced
    // as they are found, so most need not be placed: they lie on a curve traced already.
    for (me, other, mine_is_a) in [(fa, fb, true), (fb, fa, false)] {
        const N: usize = 24;
        let at = |i: usize, j: usize| {
            v2(me.uv_lo.x + (me.uv_hi.x - me.uv_lo.x) * i as f64 / N as f64, me.uv_lo.y + (me.uv_hi.y - me.uv_lo.y) * j as f64 / N as f64)
        };
        // Sampling the other surface can entail a full spline projection.
        // Only the sign grid is independent: seeds still trace in scan order.
        let row = |&i: &usize| -> [f64; N + 1] {
            std::array::from_fn(|j| {
                let uv = clamp_domain(me.surf, at(i, j));
                let p = me.surf.eval(uv.x, uv.y);
                if in_box(p) { side(other.surf, p) } else { f64::NAN }
            })
        };
        let rows: [usize; N + 1] = std::array::from_fn(|i| i);
        let val = if matches!(other.surf, Surface::Spline(_)) {
            crate::par::map(&rows, row)
        } else {
            rows.iter().map(row).collect()
        };
        for i in 0..=N {
            for j in 0..=N {
                for (di, dj) in [(1usize, 0usize), (0, 1)] {
                    let (i2, j2) = (i + di, j + dj);
                    if i2 > N || j2 > N {
                        continue;
                    }
                    let (va, vb) = (val[i][j], val[i2][j2]);
                    if !(va.is_finite() && vb.is_finite()) || (va < 0.0) == (vb < 0.0) {
                        continue;
                    }
                    let (pa, pb) = (at(i, j), at(i2, j2));
                    let g = |s: f64| {
                        let uv = clamp_domain(me.surf, pa + (pb - pa) * s);
                        side(other.surf, me.surf.eval(uv.x, uv.y))
                    };
                    let on_me = |s: f64| {
                        let uv = clamp_domain(me.surf, pa + (pb - pa) * s);
                        (uv, me.surf.eval(uv.x, uv.y))
                    };
                    let seed = |uv: Vec2, x: Vec3, ub: Vec2| {
                        let (a, b) = if mine_is_a { (uv, ub) } else { (ub, uv) };
                        ctx.seed(a, b, x)
                    };
                    let about = |s: f64| {
                        let (uv, x) = on_me(s);
                        seed(uv, x, project_nearly(other.surf, x))
                    };
                    let idle = |s0: f64, s1: f64, last: bool| {
                        let (p, q) = (on_me(s0).1, on_me(s1).1);
                        let step = p.distance(q);
                        if step <= 0.01 * skip_tol && near_traced(&traced, p, 0.9 * skip_tol) && gap(other.surf, p).max(gap(other.surf, q)) <= 3.0 * step {
                            return true;
                        }
                        last && no_seed(other.surf, p, q, &about, s0, s1)
                    };
                    if let Some(s) = crossing((0.0, 1.0), (va, vb), &g, &idle) {
                        let (uv, x) = on_me(s);
                        if let Some(sd) = seed(uv, x, other.surf.project(x)) {
                            take(sd, &mut traced);
                        }
                    }
                }
            }
        }
        // A loop smaller than the grid's cells (two rings that lean into each other along
        // 1.4 mm) shows in no sign. Somewhere inside it one face goes deepest into the other:
        // from each grid point nearer the other surface than all round it, down to there.
        for i in 0..=N {
            for j in 0..=N {
                let v = val[i][j];
                if !v.is_finite() {
                    continue;
                }
                let around = || (i.saturating_sub(1)..=(i + 1).min(N)).flat_map(|k| (j.saturating_sub(1)..=(j + 1).min(N)).map(move |l| (k, l))).filter(|&kl| kl != (i, j)).map(|(k, l)| val[k][l]);
                if around().any(|w| w.is_finite() && ((w < 0.0) != (v < 0.0) || w.abs() < v.abs())) {
                    continue;
                }
                let on_me = |uv: Vec2| {
                    let uv = clamp_domain(me.surf, uv);
                    (uv, me.surf.eval(uv.x, uv.y))
                };
                let (from, p) = (at(i, j), on_me(at(i, j)).1);
                let cell = v2((me.uv_hi.x - me.uv_lo.x) / N as f64, (me.uv_hi.y - me.uv_lo.y) / N as f64);
                let reach = [v2(cell.x, 0.0), v2(-cell.x, 0.0), v2(0.0, cell.y), v2(0.0, -cell.y)].map(|d| on_me(from + d).1.distance(p)).into_iter().fold(0.0, f64::max);
                // (Faces that lie on each other are near all over, and cross nowhere.)
                let near = gap(other.surf, p);
                if near > 0.5 * reach || near < tol::LINEAR {
                    continue;
                }
                let within = |x: f64, lo: f64, hi: f64| x >= lo.min(hi) && x <= lo.max(hi);
                let down = |uv: Vec2| side(other.surf, on_me(uv).1) * v.signum();
                let (mut best, mut low, mut step) = (from, v.abs(), 0.5);
                // (Only through it by more than fitted faces that touch are apart: a fillet's own
                // two, 3e-5 mm, crossed all along.)
                let through = |uv: Vec2, d: f64| d < 0.0 && gap(other.surf, on_me(uv).1) >= 1e-3;
                while step > 1e-3 && !through(best, low) {
                    let next = [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0), (1.0, 1.0), (-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0)]
                        .map(|(x, y)| best + v2(x * step * cell.x, y * step * cell.y))
                        .into_iter()
                        .filter(|q| (q.x - from.x).abs() <= 1.01 * cell.x.abs() && (q.y - from.y).abs() <= 1.01 * cell.y.abs())
                        // (Past the face's window it is no loop inside it: what leaves the face
                        // is found on its boundary.)
                        .filter(|q| within(q.x, me.uv_lo.x, me.uv_hi.x) && within(q.y, me.uv_lo.y, me.uv_hi.y))
                        .map(|q| (q, down(q)))
                        .min_by(|a, b| a.1.total_cmp(&b.1));
                    match next {
                        Some((q, d)) if d < low => (best, low) = (q, d),
                        _ => step *= 0.5,
                    }
                }
                if !through(best, low) {
                    continue;
                }
                let line = |s: f64| from + (best - from) * s;
                if let Some(s) = crossing((0.0, 1.0), (v, low * v.signum()), &|s| down(line(s)) * v.signum(), &|_, _, _| false) {
                    let (uv, x) = on_me(line(s));
                    let ub = other.surf.project(x);
                    let (a, b) = if mine_is_a { (uv, ub) } else { (ub, uv) };
                    if let Some(sd) = ctx.seed(a, b, x) {
                        take(sd, &mut traced);
                    }
                }
            }
        }
    }
    Ok(out)
}

/// The curve in which two faces' surfaces meet through `p`, a point of both, followed each
/// way until it leaves the faces' common box. None where they touch at `p` without crossing.
pub fn follow(fa: &FaceDomain, fb: &FaceDomain, p: Vec3) -> Option<Curve> {
    let pad = 1e-3 + 0.05 * ((fa.hi - fa.lo).length().min((fb.hi - fb.lo).length()));
    let lo = fa.lo.max(fb.lo) - v3(pad, pad, pad);
    let hi = fa.hi.min(fb.hi) + v3(pad, pad, pad);
    let ctx = Ctx { sa: fa.surf, sb: fb.surf, lo, hi, hmax: ((hi - lo).length() / 8.0).max(1e-3) };
    let s = ctx.seed(fa.surf.project(p), fb.surf.project(p), p)?;
    let (fwd, closed) = ctx.trace(&s, 1.0);
    let pts: Vec<Pt> = if closed {
        std::iter::once(s).chain(fwd).chain(std::iter::once(s)).collect()
    } else {
        ctx.trace(&s, -1.0).0.into_iter().rev().chain(std::iter::once(s)).chain(fwd).collect()
    };
    fit(&ctx, pts, closed)
}

/// The curves in which two faces' surfaces meet that run out from `p`, a point of both: the one
/// `follow` finds through it; or where the surfaces touch there, as the walls of a plate and of
/// its mirror image do where their outline turns back, each branch of the crossing on its own.
pub fn follow_all(fa: &FaceDomain, fb: &FaceDomain, p: Vec3) -> Vec<Curve> {
    // The ring the branches are looked for on, and how near the point they are traced (mm).
    const RING: f64 = 0.02;
    const NEAR: f64 = 1e-3;
    const N: usize = 72;
    let (_, _, _, na) = frame_at(fa.surf, fa.surf.project(p));
    let (_, _, _, nb) = frame_at(fb.surf, fb.surf.project(p));
    let (Some(na), Some(nb)) = (na.try_normalized(), nb.try_normalized()) else { return Vec::new() };
    if na.cross(nb).length() > TOUCHING {
        return follow(fa, fb, p).into_iter().collect();
    }
    let e1 = na.any_perpendicular().normalized();
    let e2 = na.cross(e1);
    // The point of `a` beside `o`, and how far off `b` it lies.
    let beside = |o: Vec3, x: f64, y: f64| {
        let uv = fa.surf.project(o + e1 * x + e2 * y);
        let q = fa.surf.eval(uv.x, uv.y);
        (uv, q, side(fb.surf, q))
    };
    // The place itself: where the one's distance from the other is level. (An end of a trace
    // that came in along one branch is known to a few 1e-6 mm only.)
    let mut at = p;
    for _ in 0..4 {
        let h = 0.5 * RING;
        let g = |i: f64, j: f64| beside(at, i * h, j * h).2;
        let (c, l, r, d, u) = (g(0.0, 0.0), g(-1.0, 0.0), g(1.0, 0.0), g(0.0, -1.0), g(0.0, 1.0));
        let (gx, gy) = (0.5 * (r - l), 0.5 * (u - d));
        let (xx, yy, xy) = (l + r - 2.0 * c, d + u - 2.0 * c, 0.25 * (g(1.0, 1.0) + g(-1.0, -1.0) - g(1.0, -1.0) - g(-1.0, 1.0)));
        let det = xx * yy - xy * xy;
        // (A pass between two rises: elsewhere they touch without crossing.)
        if !(det < 0.0) {
            return Vec::new();
        }
        let (dx, dy) = ((xy * gy - yy * gx) / det * h, (xy * gx - xx * gy) / det * h);
        let to = beside(at, dx, dy).1;
        if to.distance(p) > 0.9 * ploceus_geom::tol::LINEAR.max(1e-5) {
            at = p;
            break;
        }
        at = to;
    }
    let pad = 1e-3 + 0.05 * ((fa.hi - fa.lo).length().min((fb.hi - fb.lo).length()));
    let lo = fa.lo.max(fb.lo) - v3(pad, pad, pad);
    let hi = fa.hi.min(fb.hi) + v3(pad, pad, pad);
    let ctx = Ctx { sa: fa.surf, sb: fb.surf, lo, hi, hmax: ((hi - lo).length() / 8.0).max(1e-3) };
    let slow = Ctx { sa: fa.surf, sb: fb.surf, lo, hi, hmax: 0.1 * RING };
    let on_ring = |w: f64| beside(at, RING * w.dcos(), RING * w.dsin());
    let angle = |i: usize| std::f64::consts::TAU * (i as f64 + 0.37) / N as f64;
    let ring: Vec<f64> = (0..=N).map(|i| on_ring(angle(i)).2).collect();
    let mut out = Vec::new();
    for i in 0..N {
        if (ring[i] > 0.0) == (ring[i + 1] > 0.0) {
            continue;
        }
        let (mut w0, mut w1) = (angle(i), angle(i + 1));
        for _ in 0..50 {
            let w = 0.5 * (w0 + w1);
            if (on_ring(w).2 > 0.0) == (ring[i] > 0.0) { w0 = w } else { w1 = w }
        }
        let (uv, q, _) = on_ring(0.5 * (w0 + w1));
        let Some(s) = ctx.seed(uv, fb.surf.project(q), q) else { continue };
        let inward = if s.t.dot(at - s.p) > 0.0 { 1.0 } else { -1.0 };
        // Back to the point as far as the steps are well placed, and out the other way.
        let mut back: Vec<Pt> = Vec::new();
        let mut was = s.p.distance(at);
        for q in slow.trace(&s, inward).0 {
            let d = q.p.distance(at);
            if d < NEAR || d > was {
                break;
            }
            was = d;
            back.push(q);
        }
        let last = *back.last().unwrap_or(&s);
        let Some(way) = ((at - last.p) * inward).try_normalized() else { continue };
        if way.dot(last.t) < 0.99 {
            continue;
        }
        let end = Pt { a: fa.surf.project(at), b: fb.surf.project(at), p: at, t: (way * (2.0 * way.dot(last.t)) - last.t).normalized() };
        let mut pts: Vec<Pt> = std::iter::once(end).chain(back.into_iter().rev()).chain(std::iter::once(s)).chain(ctx.trace(&s, -inward).0).collect();
        if inward > 0.0 {
            pts.reverse();
        }
        out.extend(fit(&ctx, pts, false));
    }
    out
}

// ---------------------------------------------------------------------------------------
// Curve/curve meetings with a spline on one side.

/// Where two curves meet (at least one a spline), as (t on a, t on b).
pub fn curve_meets(a: &Curve, b: &Curve) -> Vec<(f64, f64)> {
    curve_meets_near(a, b, None)
}

/// `curve_meets`, for a caller that keeps only meetings inside the box `near`.
pub fn curve_meets_near(a: &Curve, b: &Curve, near: Option<&(Vec3, Vec3)>) -> Vec<(f64, f64)> {
    match (a, b) {
        (Curve::Spline(sa), Curve::Spline(sb)) => spline_spline(sa, sb),
        (Curve::Spline(sa), _) => spline_other(sa, b, near),
        (_, Curve::Spline(sb)) => spline_other(sb, a, near).into_iter().map(|(s, t)| (t, s)).collect(),
        _ => match near {
            Some(n) => crate::intersect::curves_near(a, b, n),
            None => crate::intersect::curves(a, b),
        },
    }
}

/// Distance from p to a non-spline curve (closed form for lines and circles; for a section,
/// the larger distance to its two surfaces, which is zero exactly on it).
fn dist_to(c: &Curve, p: Vec3) -> f64 {
    match c {
        &Curve::Line { origin, dir } => (p - origin).cross(dir).length(),
        &Curve::Circle { frame, radius } => {
            let l = frame.to_local(p);
            let rho = (l.x * l.x + l.y * l.y).sqrt();
            ((rho - radius).powi(2) + l.z * l.z).sqrt()
        }
        Curve::Section(s) => {
            use crate::intersect::SectionExt;
            let sd = |s: &Surface| s.implicit(p).map(|(g, gr)| g.abs() / gr.length().max(1e-12));
            match (sd(&s.base_surface()), sd(&s.other)) {
                (Some(x), Some(y)) => x.max(y),
                _ => c.eval(c.project(p)).distance(p),
            }
        }
        Curve::Spline(s) => s.eval(s.project(p)).distance(p),
    }
}

/// From `t`, the place on `c` beside `p`, to the nearest one. A section is projected onto by the
/// angle round its base alone: where the other surface runs nearly along the base (a groove at
/// half a degree to the slope it is cut in), 6e-9 mm round it is 2e-6 mm along the section.
fn nearest_from(c: &Curve, mut t: f64, p: Vec3) -> f64 {
    if !matches!(c, Curve::Section(_)) {
        return t;
    }
    let mut off = c.eval(t).distance(p);
    for _ in 0..4 {
        let d = c.deriv(t);
        let next = t + (p - c.eval(t)).dot(d) / d.length_sq().max(1e-300);
        let now = c.eval(next).distance(p);
        if !(now < off) {
            break;
        }
        (t, off) = (next, now);
    }
    t
}

fn spline_other(s: &SplineCurve, other: &Curve, near: Option<&(Vec3, Vec3)>) -> Vec<(f64, f64)> {
    let (d0, d1) = s.domain();
    let mut ts = Vec::new();
    for (a, b) in s.spans() {
        for j in 0..6 {
            ts.push(a + (b - a) * j as f64 / 6.0);
        }
    }
    ts.push(d1);
    let n = ts.len();
    let pts: Vec<Vec3> = ts.iter().map(|&t| s.eval(t)).collect();
    let ds: Vec<f64> = pts.iter().map(|&p| dist_to(other, p)).collect();
    let dist = |t: f64| dist_to(other, s.eval(t));
    let mut out: Vec<(f64, f64)> = Vec::new();
    let thr = 1e-6;
    for k in 0..n {
        let prev = if k > 0 { ds[k - 1] } else if s.closed { ds[n - 2] } else { f64::INFINITY };
        let next = if k + 1 < n { ds[k + 1] } else if s.closed { ds[1] } else { f64::INFINITY };
        let cur = ds[k];
        if !(cur <= prev && cur <= next) {
            continue;
        }
        let (ka, kb) = (k.saturating_sub(1), (k + 1).min(n - 1));
        let reach = pts[k].distance(pts[ka]) + pts[k].distance(pts[kb]);
        if cur > 2.0 * reach + 1e-6 {
            continue;
        }
        // The search stays between the neighbouring samples (round the wrap on a closed
        // curve): its find is in their box, grown by twice the chords. Outside the box the
        // caller looks in, it is not wanted.
        if let Some(nb) = near {
            let (pa, pb) = (if k == 0 && s.closed { pts[n - 2] } else { pts[ka] }, if k == n - 1 && s.closed { pts[1] } else { pts[kb] });
            let g = 2.0 * (pts[k].distance(pa) + pts[k].distance(pb)) + 1e-6;
            let (lo, hi) = (pa.min(pb).min(pts[k]) - v3(g, g, g), pa.max(pb).max(pts[k]) + v3(g, g, g));
            if lo.x > nb.1.x || nb.0.x > hi.x || lo.y > nb.1.y || nb.0.y > hi.y || lo.z > nb.1.z || nb.0.z > hi.z {
                continue;
            }
        }
        let (mut x0, mut x1) = (ts[ka], ts[kb]);
        if k == 0 && s.closed {
            x0 = ts[n - 2] - (d1 - d0);
        }
        if k == n - 1 && s.closed {
            x1 = d1 + (ts[1] - d0);
        }
        for _ in 0..80 {
            let m1 = x0 + (x1 - x0) * 0.382;
            let m2 = x0 + (x1 - x0) * 0.618;
            if dist(m1) < dist(m2) {
                x1 = m2;
            } else {
                x0 = m1;
            }
        }
        let mut m = (x0 + x1) / 2.0;
        if dist(m) > thr {
            continue;
        }
        if s.closed {
            m = m.rem_euclid(TAU);
        } else {
            m = m.clamp(d0, d1);
            // A curve that leaves the other at its end touching it to high order (a G2
            // blend's section leaving a flat face) is within round-off of it for a while:
            // the meeting is the end itself.
            for end in [d0, d1] {
                if dist(end) <= 1e-12 && s.eval(end).distance(s.eval(m)) < 1e-3 {
                    m = end;
                }
            }
        }
        let p = s.eval(m);
        let t_other = nearest_from(other, other.project(p), p);
        if other.eval(t_other).distance(p) > 1e-6 {
            continue;
        }
        if !out.iter().any(|o| (o.0 - m).abs() < 1e-7) {
            out.push((m, t_other));
        }
    }
    out
}

/// Sine of the least angle between curves for a crossing to be looked for chord by chord.
const ACROSS: f64 = 0.03;

fn spline_spline(a: &SplineCurve, b: &SplineCurve) -> Vec<(f64, f64)> {
    let boxes = |s: &SplineCurve| -> Vec<(f64, f64, Vec3, Vec3)> {
        s.spans()
            .into_iter()
            .map(|(t0, t1)| {
                let mut lo = s.eval(t0);
                let mut hi = lo;
                let mut prev = lo;
                let mut chord: f64 = 0.0;
                for j in 1..=4 {
                    let p = s.eval(t0 + (t1 - t0) * j as f64 / 4.0);
                    lo = lo.min(p);
                    hi = hi.max(p);
                    chord = chord.max(p.distance(prev));
                    prev = p;
                }
                let g = 0.3 * chord + 1e-6;
                (t0, t1, lo - v3(g, g, g), hi + v3(g, g, g))
            })
            .collect()
    };
    let (ba, bb) = (boxes(a), boxes(b));
    // Each span as a run of chords, with how far the curve bulges off each (computed lazily
    // only for spans whose box overlaps a span of the other curve, sharing adjacent endpoints).
    const CHORDS: usize = 8;
    let span_chords = |s: &SplineCurve, t0: f64, t1: f64| -> Vec<(Vec3, Vec3, f64)> {
        let dt = (t1 - t0) / (2 * CHORDS) as f64;
        let mut p = s.eval(t0);
        let mut v = Vec::with_capacity(CHORDS);
        for k in 0..CHORDS {
            let m = s.eval(t0 + dt * (2 * k + 1) as f64);
            let q = s.eval(t0 + dt * (2 * k + 2) as f64);
            v.push((p, q, m.distance((p + q) * 0.5)));
            p = q;
        }
        v
    };
    let mut ra: Vec<Option<Vec<(Vec3, Vec3, f64)>>> = vec![None; ba.len()];
    let mut rb: Vec<Option<Vec<(Vec3, Vec3, f64)>>> = vec![None; bb.len()];
    let mut out: Vec<(f64, f64)> = Vec::new();
    let mut out_pts: Vec<(Vec3, Vec3)> = Vec::new();
    for (ia, &(a0, a1, alo, ahi)) in ba.iter().enumerate() {
        for (ib, &(b0, b1, blo, bhi)) in bb.iter().enumerate() {
            if alo.x > bhi.x || blo.x > ahi.x || alo.y > bhi.y || blo.y > ahi.y || alo.z > bhi.z || blo.z > ahi.z {
                continue;
            }
            // From the spans' middles, then from wherever a chord of one passes a chord of the
            // other: one start finds at most one meeting, and may run off to another part of
            // the curves. (Only chords well across each other: where the curves run along each
            // other every chord passes one, and they meet at no one point.)
            let mut starts = vec![((a0 + a1) / 2.0, (b0 + b1) / 2.0, false)];
            let ca = ra[ia].get_or_insert_with(|| span_chords(a, a0, a1));
            let cb = rb[ib].get_or_insert_with(|| span_chords(b, b0, b1));
            for (i, &(p, p1, sag)) in ca.iter().enumerate() {
                for (j, &(q, q1, sbg)) in cb.iter().enumerate() {
                    let (d, e, w) = (p1 - p, q1 - q, p - q);
                    let (dd, ee, de) = (d.dot(d), e.dot(e), d.dot(e));
                    let den = dd * ee - de * de;
                    if den <= ACROSS * ACROSS * dd * ee {
                        continue;
                    }
                    let (u, v) = ((de * w.dot(e) - ee * w.dot(d)) / den, (dd * w.dot(e) - de * w.dot(d)) / den);
                    let near = |x: f64| (-0.2..=1.2).contains(&x);
                    if near(u) && near(v) && (w + d * u - e * v).length() <= 2.0 * (sag + sbg) + 1e-6 {
                        starts.push((a0 + (a1 - a0) * (i as f64 + u) / CHORDS as f64, b0 + (b1 - b0) * (j as f64 + v) / CHORDS as f64, true));
                    }
                }
            }
            for (s, t, across) in starts {
                if across && !out_pts.is_empty() {
                    let (pa_s, pb_t) = (a.eval(s), b.eval(t));
                    if out_pts.iter().any(|&(oa, ob)| (oa - pa_s).length_sq() < 1e-12 && (ob - pb_t).length_sq() < 1e-12) {
                        continue;
                    }
                }
                let (mut s, mut t) = (s, t);
                // Newton on min |A(s) - B(t)|^2.
                let mut ok = false;
                for _ in 0..40 {
                    let [pa, da, dda] = a.derivs(s);
                    let [pb, db, ddb] = b.derivs(t);
                    let r = pa - pb;
                    let g = [r.dot(da), -r.dot(db)];
                    let h11 = da.dot(da) + r.dot(dda);
                    let h12 = -da.dot(db);
                    let h22 = db.dot(db) - r.dot(ddb);
                    let det = h11 * h22 - h12 * h12;
                    if det.abs() < 1e-300 {
                        break;
                    }
                    let ds = (-g[0] * h22 + g[1] * h12) / det;
                    let dt = (-g[1] * h11 + g[0] * h12) / det;
                    let lim_a = (a1 - a0).max(1e-9);
                    let lim_b = (b1 - b0).max(1e-9);
                    s += ds.clamp(-lim_a, lim_a);
                    t += dt.clamp(-lim_b, lim_b);
                    if ds.abs() < 1e-14 * (1.0 + s.abs()) && dt.abs() < 1e-14 * (1.0 + t.abs()) {
                        ok = true;
                        break;
                    }
                }
                let _ = ok;
                let (da0, da1) = a.domain();
                let (db0, db1) = b.domain();
                // Curves that touch tangentially: the distance is flat to fourth order there and
                // Newton crawls, stopping where the gap is under the threshold but well short of
                // the touch. Minimise the gap along `a` (inside its domain) instead, the foot on
                // `b` followed locally.
                let (pa, da) = (a.eval(s), a.deriv(s));
                let (pb, db) = (b.eval(t), b.deriv(t));
                if pa.distance(pb) < 1e-5 && da.cross(db).length() < 1e-3 * da.length() * db.length() {
                    let w = a1 - a0;
                    let (mut x0, mut x1) = (s - 0.25 * w, s + 0.25 * w);
                    if !a.closed {
                        x0 = x0.max(da0);
                        x1 = x1.min(da1);
                    }
                    let foot = |p: Vec3, mut tt: f64| {
                        const STEPS: usize = 8;
                        let mut before = [f64::NAN; 2];
                        for it in 0..STEPS {
                            // Settled, or going to and fro between two values: the rest of
                            // the steps are known.
                            if tt == before[0] || (tt == before[1] && (STEPS - it) % 2 == 0) {
                                break;
                            }
                            before = [tt, before[0]];
                            let [q, d1, d2] = b.derivs(tt);
                            let r = q - p;
                            let den = d1.dot(d1) + r.dot(d2);
                            if den.abs() < 1e-300 {
                                break;
                            }
                            tt -= r.dot(d1) / den;
                            if !b.closed {
                                tt = tt.clamp(db0, db1);
                            }
                        }
                        tt
                    };
                    let gap = |x: f64, seed: f64| {
                        let p = a.eval(x);
                        let tt = foot(p, seed);
                        (b.eval(tt).distance(p), tt)
                    };
                    const G: f64 = 0.618_033_988_749_894_9;
                    let (mut lo, mut hi) = (x0.min(x1), x0.max(x1));
                    let mut c = hi - G * (hi - lo);
                    let mut d = lo + G * (hi - lo);
                    let (mut fc, mut tc) = gap(c, t);
                    let (mut fd, mut td) = gap(d, tc);
                    for _ in 0..60 {
                        if hi - lo <= 1e-13 * (1.0 + lo.abs()) || fc.min(fd) <= 1e-14 {
                            break;
                        }
                        if fc < fd {
                            hi = d;
                            d = c;
                            fd = fc;
                            td = tc;
                            c = hi - G * (hi - lo);
                            (fc, tc) = gap(c, td);
                        } else {
                            lo = c;
                            c = d;
                            fc = fd;
                            tc = td;
                            d = lo + G * (hi - lo);
                            (fd, td) = gap(d, tc);
                        }
                    }
                    let m = 0.5 * (lo + hi);
                    let (g, tt) = gap(m, 0.5 * (tc + td));
                    if g <= pa.distance(pb) {
                        s = m;
                        t = tt;
                    }
                }
                let ina = a.closed || (s >= da0 - 1e-9 && s <= da1 + 1e-9);
                let inb = b.closed || (t >= db0 - 1e-9 && t <= db1 + 1e-9);
                if !(ina && inb) {
                    continue;
                }
                if a.eval(s).distance(b.eval(t)) > 1e-6 {
                    continue;
                }
                if across {
                    let (da, db) = (a.deriv(s), b.deriv(t));
                    if da.cross(db).length() < ACROSS * da.length() * db.length() {
                        continue;
                    }
                }
                let s = if a.closed { s.rem_euclid(TAU) } else { s.clamp(da0, da1) };
                let t = if b.closed { t.rem_euclid(TAU) } else { t.clamp(db0, db1) };
                let (s, t) = touch_end(a, b, s, t);
                if !out.iter().any(|o| (o.0 - s).abs() < 1e-7) {
                    out.push((s, t));
                    out_pts.push((a.eval(s), b.eval(t)));
                }
            }
        }
    }
    out
}

/// A meeting of two splines found a short way from where one of them ends on the other,
/// with the curves within round-off of each other all the way between: the end itself.
/// Two curves leaving a common point touching to third order or more (the crease where two
/// G2 blends meet, beside a blend's own edge, at the corner of a box whose third edge stays
/// sharp) agree to well under the kernel's tolerance for a few hundredths of a millimetre,
/// and a meeting is found anywhere along that.
fn touch_end(a: &SplineCurve, b: &SplineCurve, s: f64, t: f64) -> (f64, f64) {
    const REACH: f64 = 0.1;
    const ON: f64 = 1e-6;
    let p = a.eval(s);
    let along = |x: &SplineCurve, y: &SplineCurve, from: f64, to: f64| {
        [0.25, 0.5, 0.75].iter().all(|&f| {
            let q = x.eval(from + (to - from) * f);
            y.eval(y.project(q)).distance(q) < ON
        })
    };
    if !a.closed {
        let (d0, d1) = a.domain();
        for end in [d0, d1] {
            let pe = a.eval(end);
            let te = b.project(pe);
            if (end - s).abs() > 1e-12 && pe.distance(p) < REACH && b.eval(te).distance(pe) < 1e-9 && along(a, b, s, end) {
                return (end, te);
            }
        }
    }
    if !b.closed {
        let (d0, d1) = b.domain();
        for end in [d0, d1] {
            let pe = b.eval(end);
            let se = a.project(pe);
            if (end - t).abs() > 1e-12 && pe.distance(p) < REACH && a.eval(se).distance(pe) < 1e-9 && along(b, a, t, end) {
                return (se, end);
            }
        }
    }
    (s, t)
}

// ---------------------------------------------------------------------------------------
// Rays against spline surfaces.

/// Ray parameters s where o + d s meets a spline surface: grid cells whose (padded) box the
/// ray passes through, each polished by Newton on S(u, v) = o + d s.
pub fn ray_spline(sp: &SplineSurface, o: Vec3, d: Vec3) -> Vec<f64> {
    let mut out: Vec<f64> = Vec::new();
    let ((ua, ub), (va, vb)) = (sp.domain_u(), sp.domain_v());
    for (i, j) in sp.cells_met(|lo, hi| ray_hits_box(o, d, lo, hi)) {
        let c = [sp.grid_point(i, j), sp.grid_point(i + 1, j + 1)];
        let (um, vm) = ((c[0].0 + c[1].0) / 2.0, (c[0].1 + c[1].1) / 2.0);
        // Newton from the cell's middle and its quarter points: a cell can hold two roots
        // (a ray in and out through a curved corner of a loft) and Newton from the middle
        // can run off to a root in another cell.
        let (du, dv) = ((c[1].0 - c[0].0).abs(), (c[1].1 - c[0].1).abs());
        for (fu, fv) in [(0.0, 0.0), (-0.25, -0.25), (0.25, -0.25), (-0.25, 0.25), (0.25, 0.25)] {
            let (mut u, mut v) = (um + fu * du, vm + fv * dv);
            let start = sp.eval(u, v);
            let mut s = (start - o).dot(d) / d.dot(d);
            let mut conv = false;
            for _ in 0..30 {
                let dd = sp.derivs(u, v);
                let f = dd[0][0] - (o + d * s);
                if f.length() < 1e-12 * (1.0 + o.length()) {
                    conv = true;
                    break;
                }
                let rows = [
                    [dd[1][0].x, dd[0][1].x, -d.x],
                    [dd[1][0].y, dd[0][1].y, -d.y],
                    [dd[1][0].z, dd[0][1].z, -d.z],
                ];
                let x = solve(rows, [-f.x, -f.y, -f.z]);
                if x.iter().any(|v| !v.is_finite()) {
                    break;
                }
                u += x[0].clamp(-(ub - ua), ub - ua);
                v += x[1].clamp(-(vb - va), vb - va);
                s += x[2];
            }
            if !conv {
                continue;
            }
            let inu = sp.closed_u || (u >= ua - 1e-10 && u <= ub + 1e-10);
            let inv = sp.closed_v || (v >= va - 1e-10 && v <= vb + 1e-10);
            if inu && inv && !out.iter().any(|&x| (x - s).abs() < 1e-9 * (1.0 + s.abs())) {
                out.push(s);
            }
        }
    }
    out.sort_by(f64::total_cmp);
    out
}

fn ray_hits_box(o: Vec3, d: Vec3, lo: Vec3, hi: Vec3) -> bool {
    let (mut t0, mut t1) = (f64::NEG_INFINITY, f64::INFINITY);
    for k in 0..3 {
        let (ok, dk, l, h) = (o[k], d[k], lo[k], hi[k]);
        if dk.abs() < 1e-300 {
            if ok < l || ok > h {
                return false;
            }
            continue;
        }
        let (a, b) = ((l - ok) / dk, (h - ok) / dk);
        let (a, b) = if a < b { (a, b) } else { (b, a) };
        t0 = t0.max(a);
        t1 = t1.min(b);
        if t0 > t1 {
            return false;
        }
    }
    true
}

// ---------------------------------------------------------------------------------------
// Projected pcurves.

/// A pcurve by projection, for curves without an exact form on the surface (splines, or
/// anything on a spline surface): None if the curve does not lie on the surface. Periodic
/// parameters unwrap round a linear model fitted over the curve's whole domain, so a closed
/// curve going round a cylinder or a helix winding along one keeps its (u, v) continuous.
pub fn pcurve_projected(c: &Curve, s: &Surface, t_hint: f64, hint: Vec2) -> Option<PCurve> {
    pcurve_projected_in(c, s, t_hint, hint, None)
}

/// As `pcurve_projected`, for the part of the curve over `range` only: the parameter
/// lines it unwraps along are fitted there, so they follow a long curve's local course.
pub fn pcurve_projected_in(c: &Curve, s: &Surface, t_hint: f64, hint: Vec2, range: Option<(f64, f64)>) -> Option<PCurve> {
    let tolr = tol::LINEAR.max(match c {
        Curve::Spline(sp) => 2.0 * sp.tol,
        _ => 0.0,
    }) + match s {
        Surface::Spline(sp) => 2.0 * sp.tol,
        _ => 0.0,
    };
    let project_near = |p: Vec3, h: Vec2| match s {
        Surface::Spline(sp) => {
            let uv = s.project(p);
            if s.eval(uv.x, uv.y).distance(p) <= tolr {
                uv
            } else {
                let (u, v) = sp.newton_project_past(p, h.x, h.y, 0.25);
                v2(u, v)
            }
        }
        _ => s.project(p),
    };
    let on = |t: f64| {
        let p = c.eval(t);
        let uv = project_near(p, hint);
        s.eval(uv.x, uv.y).distance(p) <= tolr
    };
    if !on(t_hint) {
        return None;
    }
    // The curve's domain: a spline's own, a circle's turn, else a little round the hint.
    let whole = match c {
        Curve::Spline(sp) => sp.domain(),
        Curve::Circle { .. } | Curve::Section(_) => (0.0, TAU),
        Curve::Line { .. } => (t_hint - 1.0, t_hint + 1.0),
    };
    let (d0, d1) = range.map_or(whole, |(a, b)| (a.min(b), a.max(b)));
    let local = range.is_some() && (d1 - d0) < (whole.1 - whole.0) * (1.0 - 1e-9);
    let periodic = (s.u_period().is_some(), s.v_period().is_some());
    // Only a parameter that comes round again: one that is a length (along a tube) goes as far
    // as it goes, and a step of 42 mm is not one of -1.9.
    let whole_turns = |d: f64, periodic: bool| if periodic { (d / TAU).round() * TAU } else { 0.0 };
    let (mut su, mut sv) = (0.0, 0.0);
    let mut track: Option<Vec<Vec2>> = None;
    if periodic.0 || periodic.1 {
        // Unwrap along samples and fit a line through (t, u) and (t, v).
        let n = match c {
            Curve::Spline(sp) => ((sp.spans().len() as f64 * 4.0 * (d1 - d0) / (whole.1 - whole.0)).ceil() as usize).clamp(32, 4096),
            _ => 128,
        };
        let mut prev = s.project(c.eval(d0));
        let (mut acc_u, mut acc_v) = (prev.x, prev.y);
        let (mut st, mut stt, mut su_, mut stu, mut sv_, mut stv) = (0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
        let mut samples = Vec::with_capacity(n + 1);
        for k in 0..=n {
            let t = d0 + (d1 - d0) * k as f64 / n as f64;
            let uv = s.project(c.eval(t));
            if k > 0 {
                let du = uv.x - prev.x;
                let dv = uv.y - prev.y;
                acc_u += du - whole_turns(du, periodic.0);
                acc_v += dv - whole_turns(dv, periodic.1);
            }
            prev = uv;
            samples.push(v2(acc_u, acc_v));
            st += t;
            stt += t * t;
            su_ += acc_u;
            stu += t * acc_u;
            sv_ += acc_v;
            stv += t * acc_v;
        }
        let m = (n + 1) as f64;
        let den = m * stt - st * st;
        if den.abs() > 1e-300 {
            if periodic.0 {
                su = (m * stu - st * su_) / den;
            }
            if periodic.1 {
                sv = (m * stv - st * sv_) / den;
            }
        }
        // A closed curve winds a whole number of times: snap.
        if c.is_periodic() && !local {
            su = (su * (d1 - d0) / TAU).round() * TAU / (d1 - d0);
            sv = (sv * (d1 - d0) / TAU).round() * TAU / (d1 - d0);
        }
        // Over a range, keep the unwrapped samples themselves: a long piece can wander from
        // any straight model by more than half a period.
        if range.is_some() {
            track = Some(samples);
        }
    }
    let mut uv = project_near(c.eval(t_hint), hint);
    if periodic.0 {
        uv.x += ((hint.x - uv.x) / TAU).round() * TAU;
    }
    if periodic.1 {
        uv.y += ((hint.y - uv.y) / TAU).round() * TAU;
    }
    let track = track.map(|mut pts| {
        // In the same window as the hint.
        let tr = ploceus_geom::Track { t0: d0, t1: d1, uv: pts.clone() };
        let at = tr.at(t_hint);
        let shift = v2(whole_turns(uv.x - at.x, periodic.0), whole_turns(uv.y - at.y, periodic.1));
        for p in &mut pts {
            *p = *p + shift;
        }
        std::sync::Arc::new(ploceus_geom::Track { t0: d0, t1: d1, uv: pts })
    });
    Some(PCurve::OnSurface { curve: c.clone(), surf: s.clone(), t_c: t_hint, uv_c: uv, slope: su, vslope: sv, track })
}

#[cfg(test)]
mod tests {
    use ploceus_geom::math::Math;
    use super::*;

    /// The track of an edge along a long tube goes the length of it: the distance along is no
    /// angle, to be taken less whole turns (the edge was sent 700 mm off, and a face that
    /// followed it there measured 0.4% small).
    #[test]
    fn a_track_along_a_tube_is_as_long_as_the_tube() {
        let f = ploceus_geom::Frame::from_normal(v3(13.7, -5.1, 2.9), v3(0.31, -0.57, 0.76));
        let s = Surface::Spline(ploceus_geom::SplineSurface::revolution(&f, 1, vec![0.0, 0.0, 1300.0, 1300.0], &[(6.0, 0.0), (9.0, 1300.0)], &[], false).into());
        let c = Curve::Spline(ploceus_geom::SplineCurve::new(1, vec![0.0, 0.0, 1300.0, 1300.0], vec![s.eval(1.0, 0.0), s.eval(1.0, 1300.0)], Vec::new(), false, 0.0).into());
        let pc = pcurve_projected_in(&c, &s, 650.0, v2(1.0, 650.0), Some((0.0, 1300.0))).unwrap();
        let PCurve::OnSurface { track: Some(track), .. } = &pc else { panic!("no track: {pc:?}") };
        for t in [0.0, 100.0, 650.0, 1300.0] {
            assert!((track.at(t) - v2(1.0, t)).length() < 1e-6, "at {t}: {:?}", track.at(t));
        }
    }

    /// `solve` is `solve_dense`, to the bit.
    #[test]
    fn small_systems_solve_alike() {
        for k in 0..200 {
            let f = |i: usize| ((k * 31 + i * 17) as f64 * 0.618).dsin() * if (k + i) % 7 == 0 { 0.0 } else { 3.0 };
            let a: [[f64; 4]; 4] = std::array::from_fn(|i| std::array::from_fn(|j| f(4 * i + j)));
            let b = std::array::from_fn(|i| f(16 + i));
            let x = ploceus_geom::nurbs::solve_dense(a.iter().map(|r| r.to_vec()).collect(), b.to_vec());
            assert!(solve(a, b).iter().zip(&x).all(|(p, q)| p.to_bits() == q.to_bits()));
        }
    }

    /// A long oval crossed by another whose few spans each cross it more than once: every
    /// crossing is found, whichever curve is asked about first.
    #[test]
    fn two_splines_meet_at_every_crossing() {
        let ring = |rx: f64, ry: f64, n: usize, at: f64| {
            let k = std::f64::consts::TAU / n as f64;
            let turn = |i: usize| (at + k * (i % n) as f64).dsin_cos();
            let pts: Vec<Vec3> = (0..=n).map(turn).map(|(s, c)| v3(rx * c, ry * s, 0.0)).collect();
            let ders: Vec<Vec3> = (0..=n).map(turn).map(|(s, c)| v3(-rx * s, ry * c, 0.0)).collect();
            let ts: Vec<f64> = (0..=n).map(|i| k * i as f64).collect();
            SplineCurve::hermite(&ts, &pts, &ders, true, 0.0)
        };
        for (n, m) in [(4, 4), (3, 5), (4, 40), (7, 3)] {
            for at in [0.0, 0.3, 0.77] {
                let (a, b) = (ring(10.0, 2.0, n, 0.0), ring(3.0, 6.0, m, at));
                assert_eq!(spline_spline(&a, &b).len(), 4, "{n} and {m} spans, turned {at}");
                assert_eq!(spline_spline(&b, &a).len(), 4, "{m} and {n} spans, turned {at}");
            }
        }
    }
}
