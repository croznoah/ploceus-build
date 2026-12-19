//! General blends: a ball rolled along any edge between any two faces (or, for a chamfer, a
//! straight cut at equal setbacks), as a spline surface fitted through exact cross-sections.
//!
//! At each station (the plane square to the edge at one of its points) the ball's centre is
//! where the two faces' surfaces, each offset by the radius, meet: Newton on the two signed
//! distances, which are closed-form for analytic surfaces and a projection onto a spline.
//! The ball touches the faces at the feet of those distances; the arc between them, centred
//! on the ball, is the blend's cross-section there, an exact rational quadratic (a chamfer's
//! is the straight line between the points at the setback). Stations are added until the
//! cubic Hermite blend between them stays within `FIT` of the true cross-section at every
//! span's middle, so the contact curves lie on the faces within `FIT`.
//!
//! The tool is the region between the edge and the blend: a face on each support (on the
//! support's own surface, so the boolean sees it coincide with the part's face), the blend
//! face, and caps where a chain of edges ends (on the face the chain runs into when the cap
//! lies on it, else flat). A chain of edges meeting smoothly is one tool, its blend faces
//! sharing the cross-sections where they meet; a closed edge is split in two halves.

use crate::KernelError;
use crate::blend::BlendKind;
use crate::extrude::pcurve_on_plane;
use crate::topo::{Body, EdgeId, FaceId, ShellId, SurfId, Tag, VertexId};
use crate::uvpoly::{FacePoly, face_loops, point_on_face};
use panda_geom::nurbs::clamped_knots;
use panda_geom::{Curve, Frame, PCurve, SplineCurve, SplineSurface, Surface, Vec2, Vec3, v2};
use std::f64::consts::TAU;
use std::sync::Arc;

/// Contact curves and cross-sections stay this close to the exact blend (mm).
pub const FIT: f64 = 2e-7;

thread_local! {
    static FIT_NOW: std::cell::Cell<f64> = const { std::cell::Cell::new(FIT) };
    /// Let feet on spline faces run past the face's edge (only to explain a failure).
    static PAST: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn fit_tol() -> f64 {
    FIT_NOW.with(|f| f.get())
}

/// Run `f` with blends fitted to `tol` instead of `FIT` (to watch a blend converge). At most
/// 2e-6: contact curves must lie on their faces well within the kernel's edge tolerance.
pub fn with_fit<R>(tol: f64, f: impl FnOnce() -> R) -> R {
    let old = FIT_NOW.with(|c| c.replace(tol.min(2e-6)));
    let r = f();
    FIT_NOW.with(|c| c.set(old));
    r
}
/// Most stations along one edge.
const MAX_STATIONS: usize = 4000;

/// One edge's part of a chain: its parameter runs from `ta` to `tb` in the chain's direction
/// (decreasing when the chain runs against the edge). `left` is the face on the left seen
/// from outside, looking along the chain.
#[derive(Clone, Debug)]
pub struct Seg {
    pub edge: EdgeId,
    pub ta: f64,
    pub tb: f64,
    pub left: FaceId,
    pub right: FaceId,
}

#[derive(Clone, Debug)]
pub struct Chain {
    pub segs: Vec<Seg>,
    pub closed: bool,
}

/// A blend's size along a chain of edges: `start` at the chain's end toward -x (or -y or -z:
/// along whichever axis the chain spans most), `end` at the other end, linear in arc length
/// between. A closed loop has no ends and takes one size.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Size {
    pub start: f64,
    pub end: f64,
}

impl Size {
    pub fn constant(s: f64) -> Size {
        Size { start: s, end: s }
    }
    pub fn varies(&self) -> bool {
        (self.start - self.end).abs() > 1e-12
    }
    pub fn at(&self, f: f64) -> f64 {
        self.start + (self.end - self.start) * f
    }
}

/// A tool for one chain: subtract it (convex edges) or add it (concave), with the surface
/// pairs that only touch along its contact curves.
pub struct Tool {
    pub body: Body,
    pub convex: bool,
    pub touching: Vec<(Surface, Surface)>,
}

// ---------------------------------------------------------------------------------------
// Chains

/// The selected edges as chains: runs of edges meeting end to end with one tangent (two
/// selected edges at the joint and no third), each oriented so that its faces keep sides.
pub fn chains(b: &Body, edges: &[EdgeId]) -> Vec<Chain> {
    let tangent_at = |e: EdgeId, start: bool| {
        let ed = &b.edges[e.ix()];
        let d = ed.curve.deriv(if start { ed.t0 } else { ed.t1 }).normalized();
        if start { d } else { -d } // pointing away from the vertex, into the edge
    };
    let at_vertex = |v: VertexId| -> Vec<EdgeId> { edges.iter().copied().filter(|&e| b.edges[e.ix()].start == v || b.edges[e.ix()].end == v).collect() };
    // The edge carrying on smoothly from `e` through `v`.
    let next = |e: EdgeId, v: VertexId| -> Option<EdgeId> {
        let ed = &b.edges[e.ix()];
        if ed.start == ed.end {
            return None;
        }
        let here = at_vertex(v);
        if here.len() != 2 {
            return None;
        }
        let o = *here.iter().find(|&&o| o != e)?;
        let od = &b.edges[o.ix()];
        if od.start == od.end {
            return None;
        }
        let te = tangent_at(e, ed.start == v);
        let to = tangent_at(o, od.start == v);
        (te.dot(to) < -1.0 + 1e-9).then_some(o)
    };
    let seg = |e: EdgeId, forward: bool| -> Option<Seg> {
        let ed = &b.edges[e.ix()];
        let (ta, tb) = if forward { (ed.t0, ed.t1) } else { (ed.t1, ed.t0) };
        let mut left = None;
        let mut right = None;
        for c in &b.coedges {
            if c.edge != e {
                continue;
            }
            let f = b.loops[c.loop_.ix()].face;
            if c.forward == forward { left = Some(f) } else { right = Some(f) }
        }
        Some(Seg { edge: e, ta, tb, left: left?, right: right? })
    };
    let mut used: Vec<EdgeId> = Vec::new();
    let mut out = Vec::new();
    // Open chains first (from an end with no smooth neighbour), then closed loops.
    for pass in 0..2 {
        for &e0 in edges {
            if used.contains(&e0) {
                continue;
            }
            let ed = &b.edges[e0.ix()];
            let (free_start, free_end) = (next(e0, ed.start).is_none(), next(e0, ed.end).is_none());
            if pass == 0 && !free_start && !free_end {
                continue;
            }
            // Run away from the free end.
            let forward = pass == 1 || free_start;
            let mut segs = Vec::new();
            let (mut e, mut fwd) = (e0, forward);
            let mut closed = false;
            loop {
                used.push(e);
                let Some(s) = seg(e, fwd) else { break };
                segs.push(s);
                let ed = &b.edges[e.ix()];
                if ed.start == ed.end {
                    closed = true; // one closed edge
                    break;
                }
                let v = if fwd { ed.end } else { ed.start };
                match next(e, v) {
                    Some(o) if o == e0 => {
                        closed = true;
                        break;
                    }
                    Some(o) if !used.contains(&o) => {
                        fwd = b.edges[o.ix()].start == v;
                        e = o;
                    }
                    _ => break,
                }
            }
            if !segs.is_empty() {
                out.push(Chain { segs, closed });
            }
        }
    }
    out
}

// ---------------------------------------------------------------------------------------
// Stations

/// A face a blend rolls on: its surface and which way its outside is.
#[derive(Clone)]
struct Sup {
    s: Surface,
    sign: f64,
}

impl Sup {
    fn new(b: &Body, f: FaceId) -> Sup {
        Sup { s: b.surface_of(f).clone(), sign: if b.faces[f.ix()].sense { 1.0 } else { -1.0 } }
    }
    fn normal(&self, uv: Vec2) -> Vec3 {
        self.s.normal(uv.x, uv.y) * self.sign
    }
    fn at(&self, uv: Vec2) -> Vec3 {
        self.s.eval(uv.x, uv.y)
    }
    /// The foot of the normal from `x` near `seed`, if there is one (not off a spline's edge).
    fn foot(&self, x: Vec3, seed: Vec2) -> Option<Vec2> {
        let check = |uv: Vec2| {
            let p = self.s.eval(uv.x, uv.y);
            let n = self.s.normal(uv.x, uv.y);
            let d = x - p;
            ((d - n * d.dot(n)).length() <= 1e-8 * (1.0 + d.length())).then_some(uv)
        };
        match &self.s {
            Surface::Spline(sp) => {
                let past = if PAST.with(|p| p.get()) { 0.25 } else { 0.0 };
                let (u, v) = sp.newton_project_past(x, seed.x, seed.y, past);
                check(v2(u, v)).or_else(|| {
                    let g = sp.project(x);
                    let (u, v) = sp.newton_project_past(x, g.x, g.y, past);
                    check(v2(u, v))
                })
            }
            s => {
                let mut uv = s.project(x);
                if s.u_period().is_some() {
                    uv.x += ((seed.x - uv.x) / TAU).round() * TAU;
                }
                if s.v_period().is_some() {
                    uv.y += ((seed.y - uv.y) / TAU).round() * TAU;
                }
                check(uv)
            }
        }
    }
    fn seed(&self, x: Vec3) -> Vec2 {
        self.s.project(x)
    }
}

/// The blend's cross-section at one station.
#[derive(Clone, Copy, Debug)]
struct St {
    t: f64,
    /// The edge's point (the chain's end vertex at a cap).
    q: Vec3,
    /// Ball centre (a chamfer: the middle of its line).
    c: Vec3,
    p1: Vec3,
    p2: Vec3,
    uv1: Vec2,
    uv2: Vec2,
    r: f64,
}

/// Homogeneous control points of a cross-section (3 for an arc, 2 for a line).
type Row = [[f64; 4]; 3];

/// What one segment of a chain rolls on.
struct SegCx {
    curve: Curve,
    /// +1 when the chain runs with the edge's parameter.
    dir: f64,
    ta: f64,
    tb: f64,
    s1: Sup,
    s2: Sup,
    convex: bool,
    kind: BlendKind,
    /// Size at edge parameter t.
    size: Box<dyn Fn(f64) -> f64>,
}

impl SegCx {
    fn tangent(&self, t: f64) -> Vec3 {
        self.curve.deriv(t).normalized() * self.dir
    }

    /// The station at edge parameter `t`, Newton from `guess` (or from the wedge at the edge).
    fn solve(&self, t: f64, guess: Option<&St>) -> Option<St> {
        let q = self.curve.eval(t);
        let tn = self.tangent(t);
        let r = (self.size)(t);
        let (g1, g2) = match guess {
            Some(g) => (g.uv1, g.uv2),
            None => (self.s1.seed(q), self.s2.seed(q)),
        };
        let q1 = self.s1.foot(q, g1).unwrap_or(g1);
        let q2 = self.s2.foot(q, g2).unwrap_or(g2);
        let (n1, n2) = (self.s1.normal(q1), self.s2.normal(q2));
        let w1 = n1.cross(tn).try_normalized()?;
        let w2 = n2.cross(-tn).try_normalized()?;
        let cos = w1.dot(w2).clamp(-1.0, 1.0);
        let theta = cos.acos();
        if !(1e-3..std::f64::consts::PI - 1e-6).contains(&theta) {
            return None;
        }
        match self.kind {
            BlendKind::Fillet => {
                let sigma = if self.convex { -1.0 } else { 1.0 };
                let bis = (w1 + w2).normalized();
                let mut c = match guess {
                    Some(g) => g.c + (q - g.q),
                    None => q + bis * (r / (theta / 2.0).sin()),
                };
                c = c - tn * (c - q).dot(tn);
                let e1 = tn.any_perpendicular().normalized();
                let e2 = tn.cross(e1);
                let (mut u1, mut u2) = (q1, q2);
                for it in 0..50 {
                    let a = self.s1.foot(c, u1)?;
                    let b = self.s2.foot(c, u2)?;
                    u1 = a;
                    u2 = b;
                    let (x1, x2) = (self.s1.at(a), self.s2.at(b));
                    let (m1, m2) = (self.s1.normal(a), self.s2.normal(b));
                    let f = [(c - x1).dot(m1) - sigma * r, (c - x2).dot(m2) - sigma * r];
                    if f[0].abs().max(f[1].abs()) < 1e-12 * (1.0 + r) && it > 0 {
                        // The ball must touch each face on the face's side of the edge.
                        if (x1 - q).dot(w1) < 0.0 || (x2 - q).dot(w2) < 0.0 {
                            return None;
                        }
                        return Some(St { t, q, c, p1: x1, p2: x2, uv1: a, uv2: b, r });
                    }
                    let (a11, a12, a21, a22) = (m1.dot(e1), m1.dot(e2), m2.dot(e1), m2.dot(e2));
                    let det = a11 * a22 - a12 * a21;
                    if det.abs() < 1e-12 {
                        return None;
                    }
                    let mut da = (-f[0] * a22 + f[1] * a12) / det;
                    let mut db = (-f[1] * a11 + f[0] * a21) / det;
                    let step = (da * da + db * db).sqrt();
                    if step > r {
                        da *= r / step;
                        db *= r / step;
                    }
                    c = c + e1 * da + e2 * db;
                }
                None
            }
            BlendKind::Chamfer => {
                let on = |sp: &Sup, w: Vec3, seed: Vec2| -> Option<(Vec3, Vec2)> {
                    let mut uv = sp.foot(q + w * r, seed).unwrap_or_else(|| sp.seed(q + w * r));
                    for _ in 0..50 {
                        let x = sp.at(uv);
                        let (su, sv) = sp.s.derivs(uv.x, uv.y);
                        let d = x - q;
                        let f = [d.dot(tn), d.dot(d) - r * r];
                        if f[0].abs() < 1e-12 * (1.0 + r) && f[1].abs() < 1e-12 * (1.0 + r * r) {
                            return ((x - q).dot(w) > 0.0).then_some((x, uv));
                        }
                        let (a11, a12, a21, a22) = (su.dot(tn), sv.dot(tn), 2.0 * d.dot(su), 2.0 * d.dot(sv));
                        let det = a11 * a22 - a12 * a21;
                        if det.abs() < 1e-300 {
                            return None;
                        }
                        let du = (-f[0] * a22 + f[1] * a12) / det;
                        let dv = (-f[1] * a11 + f[0] * a21) / det;
                        uv = v2(uv.x + du, uv.y + dv);
                    }
                    None
                };
                let (p1, u1) = on(&self.s1, w1, guess.map_or(q1, |g| g.uv1))?;
                let (p2, u2) = on(&self.s2, w2, guess.map_or(q2, |g| g.uv2))?;
                Some(St { t, q, c: (p1 + p2) * 0.5, p1, p2, uv1: u1, uv2: u2, r })
            }
        }
    }

    fn row(&self, s: &St) -> Row {
        let h = |p: Vec3, w: f64| [p.x * w, p.y * w, p.z * w, w];
        match self.kind {
            BlendKind::Fillet => {
                let (a, b) = (s.p1 - s.c, s.p2 - s.c);
                let phi = a.normalized().dot(b.normalized()).clamp(-1.0, 1.0).acos();
                let w = (phi / 2.0).cos();
                let m = s.c + (a + b).normalized() * (s.r / w);
                [h(s.p1, 1.0), h(m, w), h(s.p2, 1.0)]
            }
            BlendKind::Chamfer => [h(s.p1, 1.0), h(s.p2, 1.0), [0.0; 4]],
        }
    }

    fn nv(&self) -> usize {
        match self.kind {
            BlendKind::Fillet => 3,
            BlendKind::Chamfer => 2,
        }
    }

    /// The point at v in [0, 1] of the cross-section with homogeneous points `h`.
    fn section_point(&self, h: &Row, v: f64) -> Vec3 {
        let bs: Vec<f64> = match self.kind {
            BlendKind::Fillet => vec![(1.0 - v) * (1.0 - v), 2.0 * v * (1.0 - v), v * v],
            BlendKind::Chamfer => vec![1.0 - v, v],
        };
        let mut a = [0.0; 4];
        for (j, bj) in bs.iter().enumerate() {
            for k in 0..4 {
                a[k] += bj * h[j][k];
            }
        }
        Vec3 { x: a[0] / a[3], y: a[1] / a[3], z: a[2] / a[3] }
    }
}

/// The fitted blend of one segment: stations at increasing u, rows, and their first and
/// second u-derivatives seen from the span before and the span after (different only at a
/// kink: a knot of the edge, or a contact point crossing a spline face's knot line).
struct Fitted {
    sts: Vec<St>,
    us: Vec<f64>,
    rows: Vec<Row>,
    ders: Vec<[(Row, Row); 2]>,
}

/// u along a segment k of a chain: k at `ta`, k + 1 at `tb`.
fn u_of(cx: &SegCx, k: usize, t: f64) -> f64 {
    k as f64 + (t - cx.ta) / (cx.tb - cx.ta)
}

/// Combine rows: sum of c_i * rows_i.
fn comb(rs: &[(&Row, f64)]) -> Row {
    let mut o = [[0.0; 4]; 3];
    for (r, c) in rs {
        for j in 0..3 {
            for k in 0..4 {
                o[j][k] += c * r[j][k];
            }
        }
    }
    o
}

/// Rows' first and second derivatives in u at station `s`, by differences along the edge
/// inside [lo, hi] (edge parameters): central where both sides are inside, one-sided (second
/// order) at the ends. The second derivative takes a wider step (0.01 mm), so the stations'
/// round-off (about 1e-14 mm) stays small against the step squared.
fn row_derivs(cx: &SegCx, s: &St, lo: f64, hi: f64) -> Option<(Row, Row)> {
    let span = (hi - lo).abs();
    let speed = cx.curve.deriv(s.t).length().max(1e-12);
    let dtdu = cx.tb - cx.ta;
    let at = |t: f64| cx.solve(t, Some(s)).map(|x| cx.row(&x));
    let r0 = cx.row(s);
    let sgn = if hi >= lo { 1.0 } else { -1.0 };
    let (a, b) = (lo.min(hi), lo.max(hi));
    let fits = |t: f64| t >= a - 1e-12 && t <= b + 1e-12;
    let deriv = |d: f64, second: bool| -> Option<Row> {
        let dd = d * sgn;
        if fits(s.t - dd) && fits(s.t + dd) {
            let (rp, rm) = (at(s.t + dd)?, at(s.t - dd)?);
            return Some(if second {
                comb(&[(&rp, 1.0 / (dd * dd)), (&r0, -2.0 / (dd * dd)), (&rm, 1.0 / (dd * dd))])
            } else {
                comb(&[(&rp, 0.5 / dd), (&rm, -0.5 / dd)])
            });
        }
        // Toward the inside.
        let e = if fits(s.t + 3.0 * dd) { dd } else { -dd };
        let (r1, r2) = (at(s.t + e)?, at(s.t + 2.0 * e)?);
        Some(if second {
            let r3 = at(s.t + 3.0 * e)?;
            comb(&[(&r0, 2.0 / (e * e)), (&r1, -5.0 / (e * e)), (&r2, 4.0 / (e * e)), (&r3, -1.0 / (e * e))])
        } else {
            comb(&[(&r0, -1.5 / e), (&r1, 2.0 / e), (&r2, -0.5 / e)])
        })
    };
    let d1 = deriv((1e-3 / speed).min(0.01 * span), false)?;
    let d2 = deriv((1e-2 / speed).min(0.05 * span), true)?;
    Some((comb(&[(&d1, dtdu)]), comb(&[(&d2, dtdu * dtdu)])))
}

/// The quintic Hermite between two rows (values, first and second derivatives) at s in
/// [0, 1] of a span h long.
fn hermite5(r0: &Row, (d0, a0): &(Row, Row), r1: &Row, (d1, a1): &(Row, Row), h: f64, s: f64) -> Row {
    let (s2, s3) = (s * s, s * s * s);
    let (s4, s5) = (s3 * s, s3 * s2);
    let h0 = 1.0 - 10.0 * s3 + 15.0 * s4 - 6.0 * s5;
    let h1 = s - 6.0 * s3 + 8.0 * s4 - 3.0 * s5;
    let h2 = 0.5 * (s2 - 3.0 * s3 + 3.0 * s4 - s5);
    let h3 = 0.5 * (s3 - 2.0 * s4 + s5);
    let h4 = -4.0 * s3 + 7.0 * s4 - 3.0 * s5;
    let h5 = 10.0 * s3 - 15.0 * s4 + 6.0 * s5;
    comb(&[(r0, h0), (d0, h1 * h), (a0, h2 * h * h), (a1, h3 * h * h), (d1, h4 * h), (r1, h5)])
}

/// Where between stations `s0` and `s1` a contact point crosses a knot line of a spline
/// face: the station there.
fn knot_crossing(cx: &SegCx, s0: &St, s1: &St) -> Option<St> {
    for (sup, side) in [(&cx.s1, 0), (&cx.s2, 1)] {
        let Surface::Spline(sp) = &sup.s else { continue };
        let uv = |s: &St| if side == 0 { s.uv1 } else { s.uv2 };
        let (a, z) = (uv(s0), uv(s1));
        for (along_u, x0, x1) in [(true, a.x, z.x), (false, a.y, z.y)] {
            let ks = sp.breaks(along_u, x0.min(x1), x0.max(x1));
            let Some(&k) = ks.iter().find(|&&k| (k - x0).abs() > 1e-12 && (k - x1).abs() > 1e-12) else { continue };
            let side_of = |s: &St| {
                let w = uv(s);
                (if along_u { w.x } else { w.y }) - k
            };
            let (mut lo, mut hi) = (*s0, *s1);
            for _ in 0..60 {
                let tm = 0.5 * (lo.t + hi.t);
                let m = cx.solve(tm, Some(&lo))?;
                if (side_of(&m) > 0.0) == (side_of(&lo) > 0.0) {
                    lo = m;
                } else {
                    hi = m;
                }
                if (hi.t - lo.t).abs() < 1e-13 * (1.0 + hi.t.abs()) {
                    break;
                }
            }
            return Some(lo);
        }
    }
    None
}

/// Stations from `first` to `last`, as finely as the edge curves (for checking an exact blend).
fn stations(cx: &SegCx, first: St, last: St) -> Result<Fitted, String> {
    let (a, b) = (first.t, last.t);
    let n = cx.curve.sample_params(a.min(b), a.max(b), 0.5 * (cx.size)(a).max(0.1), 0.2).len().clamp(2, 256);
    let mut sts = vec![first];
    for i in 1..n {
        let t = a + (b - a) * i as f64 / n as f64;
        let prev = *sts.last().unwrap();
        sts.push(cx.solve(t, Some(&prev)).ok_or_else(|| format!("no ball fits at {}", show(cx.curve.eval(t))))?);
    }
    sts.push(last);
    Ok(Fitted { sts, us: Vec::new(), rows: Vec::new(), ders: Vec::new() })
}

/// Fit segment k between stations `first` and `last` (already solved), adding stations
/// until the blend is within the fit tolerance at a quarter, half and three quarters of
/// every span. `lo`, `hi`: the parameter range differences may sample.
fn fit(cx: &SegCx, k: usize, first: St, last: St, lo: f64, hi: f64) -> Result<Fitted, String> {
    let mut ts: Vec<f64> = Vec::new();
    // Start from the edge's own subdivision; its knots are kinks.
    let (a, b) = (first.t, last.t);
    let n0 = match cx.curve {
        Curve::Line { .. } => 1,
        _ => cx.curve.sample_params(a.min(b), a.max(b), 2.0 * (cx.size)(a).max(0.1), 0.6).len().clamp(2, 64),
    };
    for i in 1..n0 {
        ts.push(a + (b - a) * i as f64 / n0 as f64);
    }
    let mut kinks: Vec<f64> = match &cx.curve {
        Curve::Spline(sp) => sp.breaks(a.min(b), a.max(b)).into_iter().filter(|t| (t - a).abs() > 1e-9 && (t - b).abs() > 1e-9).collect(),
        _ => Vec::new(),
    };
    ts.extend(kinks.iter().copied());
    ts.sort_by(f64::total_cmp);
    if b < a {
        ts.reverse();
    }
    ts.dedup_by(|x, y| (*x - *y).abs() < 1e-9 * (b - a).abs());
    let mut sts = vec![first];
    for &t in &ts {
        let prev = *sts.last().unwrap();
        let s = cx.solve(t, Some(&prev)).ok_or_else(|| format!("no ball fits at {}", show(cx.curve.eval(t))))?;
        sts.push(s);
    }
    sts.push(last);
    // Contact points crossing a spline face's knot lines: kinks too.
    let mut i = 0;
    while i + 1 < sts.len() {
        if let Some(x) = knot_crossing(cx, &sts[i], &sts[i + 1]) {
            if (x.t - sts[i].t).abs() > 1e-9 && (x.t - sts[i + 1].t).abs() > 1e-9 {
                kinks.push(x.t);
                sts.insert(i + 1, x);
                continue;
            }
        }
        i += 1;
    }
    let is_kink = |t: f64| kinks.iter().any(|&x| (x - t).abs() <= 1e-9 * (1.0 + t.abs()));
    // Derivatives from both sides (one-sided at a kink, toward each span).
    let derivs = |s: &St| -> Result<[(Row, Row); 2], String> {
        let fail = || format!("no ball fits near {}", show(s.q));
        if is_kink(s.t) {
            Ok([row_derivs(cx, s, lo, s.t).ok_or_else(fail)?, row_derivs(cx, s, s.t, hi).ok_or_else(fail)?])
        } else {
            let d = row_derivs(cx, s, lo, hi).ok_or_else(fail)?;
            Ok([d, d])
        }
    };
    let mut ders: Vec<Option<[(Row, Row); 2]>> = vec![None; sts.len()];
    for _round in 0..40 {
        for i in 0..sts.len() {
            if ders[i].is_none() {
                ders[i] = Some(derivs(&sts[i])?);
            }
        }
        let mut insert: Vec<(usize, St)> = Vec::new();
        for i in 0..sts.len() - 1 {
            let (s0, s1) = (&sts[i], &sts[i + 1]);
            let h = u_of(cx, k, s1.t) - u_of(cx, k, s0.t);
            let (d0, d1) = (&ders[i].as_ref().unwrap()[1], &ders[i + 1].as_ref().unwrap()[0]);
            let mut err: f64 = 0.0;
            let mut mid = None;
            for f in [0.5, 0.25, 0.75] {
                let guess = hermite5(&cx.row(s0), d0, &cx.row(s1), d1, h, f);
                let tf = s0.t + (s1.t - s0.t) * f;
                let sf = cx.solve(tf, Some(s0)).ok_or_else(|| format!("no ball fits at {}", show(cx.curve.eval(tf))))?;
                let truth = cx.row(&sf);
                for v in [0.0, 0.25, 0.5, 0.75, 1.0] {
                    err = err.max(cx.section_point(&guess, v).distance(cx.section_point(&truth, v)));
                }
                if f == 0.5 {
                    mid = Some(sf);
                }
                if err > fit_tol() {
                    break;
                }
            }
            if err > fit_tol() {
                insert.push((i + 1, mid.unwrap()));
            }
        }
        if insert.is_empty() {
            let us = sts.iter().map(|s| u_of(cx, k, s.t)).collect();
            let rows = sts.iter().map(|s| cx.row(s)).collect();
            return Ok(Fitted { sts, us, rows, ders: ders.into_iter().map(|d| d.unwrap()).collect() });
        }
        if sts.len() + insert.len() > MAX_STATIONS {
            return Err("the blend surface needs too many cross-sections".into());
        }
        for (i, s) in insert.into_iter().rev() {
            sts.insert(i, s);
            ders.insert(i, None);
        }
    }
    Err("the blend surface did not converge".into())
}

/// The spline surface through a fitted segment: quintic Hermite in u (each span a degree-5
/// Bezier piece), the cross-section in v.
fn surface(cx: &SegCx, f: &Fitted) -> SplineSurface {
    let n = f.sts.len();
    let nv = cx.nv();
    let mut rowsu: Vec<Row> = vec![f.rows[0]];
    let mut interior = Vec::new();
    for i in 0..n - 1 {
        let h = f.us[i + 1] - f.us[i];
        let (p0, p1) = (&f.rows[i], &f.rows[i + 1]);
        let ((d0, a0), (d1, a1)) = (&f.ders[i][1], &f.ders[i + 1][0]);
        rowsu.push(comb(&[(p0, 1.0), (d0, h / 5.0)]));
        rowsu.push(comb(&[(p0, 1.0), (d0, 2.0 * h / 5.0), (a0, h * h / 20.0)]));
        rowsu.push(comb(&[(p1, 1.0), (d1, -2.0 * h / 5.0), (a1, h * h / 20.0)]));
        rowsu.push(comb(&[(p1, 1.0), (d1, -h / 5.0)]));
        rowsu.push(*p1);
        if i + 1 < n - 1 {
            interior.extend([f.us[i + 1]; 5]);
        }
    }
    let mut ctrl: Vec<Vec3> = Vec::new();
    let mut w: Vec<f64> = Vec::new();
    for r in &rowsu {
        for h in r.iter().take(nv) {
            ctrl.push(Vec3 { x: h[0] / h[3], y: h[1] / h[3], z: h[2] / h[3] });
            w.push(h[3]);
        }
    }
    let ku = clamped_knots(5, f.us[0], f.us[n - 1], &interior);
    let kv = clamped_knots(nv - 1, 0.0, 1.0, &[]);
    SplineSurface::new(5, nv - 1, ku, kv, rowsu.len(), nv, ctrl, w, false, false, fit_tol())
}

// ---------------------------------------------------------------------------------------
// Curves on surfaces

/// A cubic Hermite spline through `f(s)` (point, derivative, uv seed) over [s0, s1], split
/// until every piece's middle is within a quarter of the fit tolerance.
fn fit_fn(f: &dyn Fn(f64, Vec2) -> Option<(Vec3, Vec3, Vec2)>, s0: f64, s1: f64, seed: Vec2) -> Option<SplineCurve> {
    let mut ss: Vec<f64> = (0..=4).map(|i| s0 + (s1 - s0) * i as f64 / 4.0).collect();
    let mut pts: Vec<(Vec3, Vec3, Vec2)> = Vec::new();
    let mut sd = seed;
    for &s in &ss {
        let p = f(s, sd)?;
        sd = p.2;
        pts.push(p);
    }
    for _ in 0..30 {
        let mut ins = Vec::new();
        for i in 0..ss.len() - 1 {
            let h = ss[i + 1] - ss[i];
            let (p0, d0, u0) = pts[i];
            let (p1, d1, _) = pts[i + 1];
            let m = (p0 + p1) * 0.5 + (d0 - d1) * (h / 8.0);
            let sm = 0.5 * (ss[i] + ss[i + 1]);
            let t = f(sm, u0)?;
            if t.0.distance(m) > fit_tol() / 4.0 {
                ins.push((i + 1, sm, t));
            }
        }
        if ins.is_empty() {
            let ps: Vec<Vec3> = pts.iter().map(|p| p.0).collect();
            let ds: Vec<Vec3> = pts.iter().map(|p| p.1).collect();
            return Some(SplineCurve::hermite(&ss, &ps, &ds, false, fit_tol()));
        }
        if ss.len() > 4000 {
            return None;
        }
        for (i, s, p) in ins.into_iter().rev() {
            ss.insert(i, s);
            pts.insert(i, p);
        }
    }
    None
}

/// The curve on `s` from `a` to `b` (both on it) in the plane through them with normal `n`,
/// and its parameters at a and b (in either order). Exact where the plane's section of the
/// surface has a closed form (it may run along an edge the part already has, which the
/// boolean must recognise as the same curve), else fitted.
fn section_curve(s: &Surface, a: Vec3, b: Vec3, n: Vec3) -> Option<(Curve, f64, f64)> {
    if crate::blend::flat(s) {
        return Some((Curve::line_through(a, b), 0.0, a.distance(b)));
    }
    let len = a.distance(b);
    let dir = (b - a) / len;
    let n = (n - dir * n.dot(dir)).try_normalized()?;
    if !matches!(s, Surface::Spline(_)) {
        let plane = Surface::Plane { frame: Frame::from_normal(a, n) };
        if let crate::intersect::Ssi::Curves(cs) = crate::intersect::surfaces(&plane, s) {
            for c in cs {
                let (ta, mut tb) = (c.project(a), c.project(b));
                if c.eval(ta).distance(a) > 1e-7 || c.eval(tb).distance(b) > 1e-7 {
                    continue;
                }
                if c.is_periodic() {
                    // The short way round.
                    tb = ta + (tb - ta + std::f64::consts::PI).rem_euclid(TAU) - std::f64::consts::PI;
                }
                // The piece between stays near the chord (not the far branch of a section).
                let m = c.eval(0.5 * (ta + tb));
                if m.distance(a) > 2.0 * len || m.distance(b) > 2.0 * len || (ta - tb).abs() < 1e-12 {
                    continue;
                }
                return Some((c, ta, tb));
            }
        }
    }
    let f = |x: f64, seed: Vec2| -> Option<(Vec3, Vec3, Vec2)> {
        let mut uv = match s {
            Surface::Spline(sp) => {
                let (u, v) = sp.newton_project(a + dir * x, seed.x, seed.y);
                v2(u, v)
            }
            _ => {
                let mut uv = s.project(a + dir * x);
                if s.u_period().is_some() {
                    uv.x += ((seed.x - uv.x) / TAU).round() * TAU;
                }
                if s.v_period().is_some() {
                    uv.y += ((seed.y - uv.y) / TAU).round() * TAU;
                }
                uv
            }
        };
        for it in 0..60 {
            let p = s.eval(uv.x, uv.y);
            let (su, sv) = s.derivs(uv.x, uv.y);
            let g = [(p - a).dot(n), (p - a).dot(dir) - x];
            if g[0].abs() < 1e-13 * (1.0 + len) && g[1].abs() < 1e-13 * (1.0 + len) && it > 0 {
                let nn = su.cross(sv);
                let tg = n.cross(nn);
                let k = tg.dot(dir);
                if k.abs() < 1e-9 * tg.length() {
                    return None;
                }
                return Some((p, tg / k, uv));
            }
            let (a11, a12, a21, a22) = (su.dot(n), sv.dot(n), su.dot(dir), sv.dot(dir));
            let det = a11 * a22 - a12 * a21;
            if det.abs() < 1e-300 {
                return None;
            }
            uv = v2(uv.x + (-g[0] * a22 + g[1] * a12) / det, uv.y + (-g[1] * a11 + g[0] * a21) / det);
        }
        None
    };
    let c = fit_fn(&f, 0.0, len, s.project(a))?;
    // Its ends exactly at a and b.
    if c.eval(0.0).distance(a) > 1e-9 || c.eval(len).distance(b) > 1e-9 {
        return None;
    }
    Some((Curve::Spline(Arc::new(c)), 0.0, len))
}

/// A pcurve for a tool edge on surface `s`, in the period nearest `hint`.
fn pc_on(c: &Curve, t0: f64, t1: f64, s: &Surface, hint: Vec2) -> Result<PCurve, KernelError> {
    let tm = 0.5 * (t0 + t1);
    let pc = match s {
        Surface::Plane { frame } => Some(pcurve_on_plane(c, frame)),
        _ if matches!(c, Curve::Spline(_)) || matches!(s, Surface::Spline(_)) => crate::march::pcurve_projected_in(c, s, tm, hint, Some((t0, t1))),
        _ => crate::intersect::pcurve_for(c, s, tm, hint),
    };
    pc.ok_or_else(|| KernelError::new(format!("a blend's tool edge does not lie on its {} (kernel bug)", s.kind())))
}

// ---------------------------------------------------------------------------------------
// The tool

/// The tools for a chain (one, or one per part where it cannot run on as one).
/// `ext`: how far (mm) an open chain runs on past its start and its end, where it meets
/// another blend in a mitre; only along straight and round edges (others stop at the corner).
pub fn chain_tools(b: &Body, chain: &Chain, kind: BlendKind, size: Size, feature: &str, ext: [f64; 2]) -> Result<Vec<Tool>, KernelError> {
    let mut size = size;
    if size.varies() {
        let s0 = &chain.segs[0];
        if chain.closed {
            return Err(KernelError::new(format!(
                "a {} from {} to {} mm needs a start and an end, but the edges between {} and {} close in a loop",
                kind_name(kind),
                short(size.start),
                short(size.end),
                b.faces[s0.left.ix()].tag,
                b.faces[s0.right.ix()].tag
            ))
            .hint(format!("give one size, or pick part of the loop (say `edges(along: x)`) for the {} to vary along", kind_name(kind))));
        }
        // `start` at the end toward -x (or -y, -z): along whichever axis the chain spans most.
        let sl = chain.segs.last().unwrap();
        let p0 = b.edges[s0.edge.ix()].curve.eval(s0.ta);
        let p1 = b.edges[sl.edge.ix()].curve.eval(sl.tb);
        let d = p1 - p0;
        let along = [d.x, d.y, d.z].into_iter().max_by(|a, c| a.abs().total_cmp(&c.abs())).unwrap_or(0.0);
        if along < 0.0 {
            size = Size { start: size.end, end: size.start };
        }
    }
    // A closed edge on its own: two halves.
    let mut segs = chain.segs.clone();
    if chain.closed && segs.len() == 1 {
        let s = segs[0].clone();
        let m = 0.5 * (s.ta + s.tb);
        segs = vec![Seg { tb: m, ..s.clone() }, Seg { ta: m, ..s }];
    }
    let orig: Vec<(f64, f64)> = segs.iter().map(|s| (s.ta, s.tb)).collect();
    let mut ran_on = [false, false];
    if !chain.closed {
        let m = segs.len();
        for (k, i) in [(0usize, 0usize), (1, m - 1)] {
            let s = &mut segs[i];
            let c = &b.edges[s.edge.ix()].curve;
            if ext[k] <= 0.0 || !matches!(c, Curve::Line { .. } | Curve::Circle { .. }) {
                continue;
            }
            let dir = if s.tb > s.ta { 1.0 } else { -1.0 };
            let at = if k == 0 { s.ta } else { s.tb };
            let mut dt = ext[k] / c.deriv(at).length().max(1e-12);
            if let Curve::Circle { .. } = c {
                // Not round past the other end of the edge.
                dt = dt.min(0.45 * (std::f64::consts::TAU - (s.tb - s.ta).abs()));
            }
            if k == 0 {
                s.ta -= dir * dt;
            } else {
                s.tb += dir * dt;
            }
            ran_on[k] = true;
        }
    }
    let lengths: Vec<f64> = segs.iter().map(|s| b.edges[s.edge.ix()].curve.length(s.ta.min(s.tb), s.ta.max(s.tb))).collect();
    let total: f64 = lengths.iter().sum();
    let mut before = 0.0;
    let mut cxs = Vec::new();
    for (k, s) in segs.iter().enumerate() {
        let ed = &b.edges[s.edge.ix()];
        let (curve, ta) = (ed.curve.clone(), orig[k].0);
        let sgn = if s.tb > s.ta { 1.0 } else { -1.0 };
        let (from, len) = (before, lengths[k]);
        let sz = size;
        let c2 = curve.clone();
        let f = move |t: f64| {
            if !sz.varies() {
                return sz.start;
            }
            // Before the chain's start (where it runs on past a corner): the start size.
            let l = if (t - ta) * sgn < 0.0 { 0.0 } else { c2.length(ta.min(t), ta.max(t)) };
            sz.at(((from + l) / total).clamp(0.0, 1.0))
        };
        before += len;
        let (s1, s2) = (Sup::new(b, s.left), Sup::new(b, s.right));
        // Convex: the material lies between the faces (their inward directions point away
        // from the outside of either).
        let tm = 0.5 * (s.ta + s.tb);
        let q = curve.eval(tm);
        let dir = if s.tb > s.ta { 1.0 } else { -1.0 };
        let tn = curve.deriv(tm).normalized() * dir;
        let (u1, u2) = (s1.seed(q), s2.seed(q));
        let (n1, n2) = (s1.normal(u1), s2.normal(u2));
        let (w1, w2) = (n1.cross(tn), n2.cross(-tn));
        let convex = (w1 + w2).dot(n1) < 0.0;
        cxs.push(SegCx { curve, dir, ta: s.ta, tb: s.tb, s1, s2, convex, kind, size: Box::new(f) });
    }
    let name = |f: FaceId| b.faces[f.ix()].tag.to_string();
    if cxs.iter().any(|c| c.convex != cxs[0].convex) {
        let s = &segs[0];
        return Err(KernelError::new(format!(
            "a {} along an edge that turns from outside to inside between {} and {} is not built yet",
            kind_name(kind),
            name(s.left),
            name(s.right)
        ))
        .hint("round the outside and the inside parts in two features, or leave this edge sharp"));
    }
    build_tool(b, &segs, &orig, ran_on, &cxs, chain.closed, kind, !size.varies(), feature).map(|t| vec![t])
}

fn kind_name(k: BlendKind) -> &'static str {
    match k {
        BlendKind::Fillet => "fillet",
        BlendKind::Chamfer => "chamfer",
    }
}

fn show(p: Vec3) -> String {
    let c = |x: f64| if x.abs() < 5e-4 { 0.0 } else { x };
    format!("({:.2}, {:.2}, {:.2})", c(p.x), c(p.y), c(p.z))
}

/// At a chain's end vertex `v`: the station whose cross-section's plane passes through `v`
/// (a fillet's arc is square to the ball's path, which need not be square to the edge).
fn cap_station(cx: &SegCx, t_end: f64, v: Vec3, guess: Option<&St>) -> Option<St> {
    let st = cx.solve(t_end, guess)?;
    if cx.kind == BlendKind::Chamfer {
        return Some(St { q: v, ..st });
    }
    let g = |s: &St| {
        let n = (s.p1 - s.c).cross(s.p2 - s.c).normalized();
        (v - s.c).dot(n)
    };
    let tol = 1e-11 * (1.0 + st.r);
    let mut a = (t_end, g(&st), st);
    if a.1.abs() < tol {
        return Some(St { q: v, ..st });
    }
    let d = 1e-3 * (cx.tb - cx.ta);
    let s1 = cx.solve(t_end - d, Some(&st))?;
    let mut b = (t_end - d, g(&s1), s1);
    for _ in 0..40 {
        if (b.1 - a.1).abs() < 1e-300 {
            return None;
        }
        let t = b.0 - b.1 * (b.0 - a.0) / (b.1 - a.1);
        let s = cx.solve(t, Some(&b.2))?;
        a = b;
        b = (t, g(&s), s);
        if b.1.abs() < tol {
            return Some(St { q: v, ..b.2 });
        }
    }
    None
}

/// Does the cross-section fit on its faces? Its contact points must lie on them.
fn check_fit(b: &Body, segs: &[Seg], orig: &[(f64, f64)], fits: &[Fitted], kind: BlendKind) -> Result<(), KernelError> {
    for ((s, f), &(oa, ob)) in segs.iter().zip(fits).zip(orig) {
        let (lo, hi) = (oa.min(ob), oa.max(ob));
        let polys: Vec<(Surface, FacePoly)> = [s.left, s.right]
            .iter()
            .map(|&fid| {
                let sf = b.surface_of(fid).clone();
                let p = FacePoly::new(&face_loops(b, fid), &sf);
                (sf, p)
            })
            .collect();
        let n = f.sts.len();
        for (i, st) in f.sts.iter().enumerate() {
            // The ends may sit on the face's edge, a little past it where the next face is
            // not square to the edge: only check inside.
            // Past a corner the chain runs on into the next blend: nothing to check there.
            if i == 0 || i == n - 1 || st.t <= lo || st.t >= hi {
                continue;
            }
            for (k, p) in [st.p1, st.p2].into_iter().enumerate() {
                let (sf, poly) = &polys[k];
                if !point_on_face(sf, poly, p, 1e-6) {
                    let (fa, fb) = if k == 0 { (s.left, s.right) } else { (s.right, s.left) };
                    return Err(KernelError::new(format!(
                        "a {} of {} mm does not fit on the edge between {} and {}: it would reach past the edge of {} near {}",
                        kind_name(kind),
                        short(st.r),
                        b.faces[fa.ix()].tag,
                        b.faces[fb.ix()].tag,
                        b.faces[fa.ix()].tag,
                        show(p)
                    ))
                    .hint(format!("use a smaller {}", kind_name(kind))));
                }
            }
        }
    }
    Ok(())
}

fn short(x: f64) -> String {
    let s = format!("{x:.2}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// The coedge pcurve of edge `e` on face `f`.
fn body_pcurve(b: &Body, e: EdgeId, f: FaceId) -> Option<PCurve> {
    b.coedges.iter().find(|c| c.edge == e && b.loops[c.loop_.ix()].face == f).map(|c| c.pcurve.clone())
}

/// The blend of a segment as an exact surface, where the ball's path is a straight line or
/// a circle: a straight edge between faces that stay the same along it (planes, cylinders
/// along it) gives a cylinder (fillet) or plane (chamfer); a round edge between faces of
/// revolution about its axis (planes across it, coaxial cylinders, cones, spheres, tori)
/// gives a torus or sphere (fillet) or a cone, cylinder or plane (chamfer). Constant sizes only.
fn exact_surface(cx: &SegCx, a: &St, kind: BlendKind) -> Option<Surface> {
    const ANG: f64 = 1e-12;
    let par = |x: Vec3, y: Vec3| x.cross(y).length() < ANG;
    match &cx.curve {
        &Curve::Line { dir, .. } => {
            let along = |sp: &Sup| match &sp.s {
                Surface::Plane { frame } => frame.z.dot(dir).abs() < ANG,
                Surface::Cylinder { frame, .. } => par(frame.z, dir),
                _ => false,
            };
            if !along(&cx.s1) || !along(&cx.s2) {
                return None;
            }
            Some(match kind {
                BlendKind::Fillet => Surface::Cylinder { frame: Frame::new(a.c, dir, a.p1 - a.c), radius: a.r },
                BlendKind::Chamfer => Surface::Plane { frame: Frame::new(a.p1, dir.cross(a.p2 - a.p1).try_normalized()?, dir) },
            })
        }
        &Curve::Circle { frame: cf, .. } => {
            let (o, ax) = (cf.origin, cf.z);
            let on_axis = |p: Vec3| {
                let d = p - o;
                (d - ax * d.dot(ax)).length() < 1e-9
            };
            let about = |sp: &Sup| match &sp.s {
                Surface::Plane { frame } => par(frame.z, ax),
                Surface::Cylinder { frame, .. } | Surface::Cone { frame, .. } | Surface::Torus { frame, .. } => par(frame.z, ax) && on_axis(frame.origin),
                Surface::Sphere { frame, .. } => on_axis(frame.origin),
                Surface::Spline(_) => false,
            };
            if !about(&cx.s1) || !about(&cx.s2) {
                return None;
            }
            let radial = |p: Vec3| {
                let d = p - o;
                let h = d.dot(ax);
                ((d - ax * h).length(), h, (d - ax * h).try_normalized())
            };
            match kind {
                BlendKind::Fillet => {
                    let (rc, hc, xc) = radial(a.c);
                    if rc < 1e-9 {
                        return Some(Surface::Sphere { frame: Frame::new(o + ax * hc, ax, ax.any_perpendicular()), radius: a.r });
                    }
                    // A spindle torus (its tube through the axis) is left to the spline.
                    if rc <= a.r + 1e-9 {
                        return None;
                    }
                    Some(Surface::Torus { frame: Frame::new(o + ax * hc, ax, xc?), major: rc, minor: a.r })
                }
                BlendKind::Chamfer => {
                    let ((r1, h1, x1), (r2, h2, _)) = (radial(a.p1), radial(a.p2));
                    let x = x1.unwrap_or_else(|| ax.any_perpendicular());
                    if (h1 - h2).abs() < 1e-12 {
                        Some(Surface::Plane { frame: Frame::new(o + ax * h1, ax, x) })
                    } else if (r1 - r2).abs() < 1e-12 {
                        Some(Surface::Cylinder { frame: Frame::new(o + ax * h1, ax, x), radius: r1 })
                    } else {
                        Some(Surface::Cone { frame: Frame::new(o + ax * h1, ax, x), radius: r1, half_angle: ((r2 - r1) / (h2 - h1)).atan() })
                    }
                }
            }
        }
        _ => None,
    }
}

/// The curve from `a` to `b` round `axis` (through `o`), turning the way `dir` points at a:
/// a circle (or a line where the two are the same distance along a translation) and its
/// parameter range.
fn sweep_curve(a: Vec3, b: Vec3, dir: Vec3, round: Option<(Vec3, Vec3)>) -> Option<(Curve, f64, f64)> {
    match round {
        None => Some((Curve::line_through(a, b), 0.0, a.distance(b))),
        Some((o, ax)) => {
            let d = a - o;
            let h = d.dot(ax);
            let centre = o + ax * h;
            let x = (a - centre).try_normalized()?;
            let radius = (a - centre).length();
            // z so that y = z x x runs the way of `dir`.
            let mut z = ax;
            if z.cross(x).dot(dir) < 0.0 {
                z = -z;
            }
            let frame = Frame::new(centre, z, x);
            let l = frame.to_local(b);
            let mut ang = l.y.atan2(l.x);
            if ang <= 1e-12 {
                ang += TAU;
            }
            Some((Curve::Circle { frame, radius }, 0.0, ang))
        }
    }
}

/// A joint's cross-section: the arc round the ball's centre from p1 to p2 (a fillet), or
/// the straight cut (a chamfer).
fn joint_curve(st: &St, kind: BlendKind) -> Option<(Curve, f64, f64)> {
    match kind {
        BlendKind::Chamfer => Some((Curve::line_through(st.p1, st.p2), 0.0, st.p1.distance(st.p2))),
        BlendKind::Fillet => {
            let (a, b) = (st.p1 - st.c, st.p2 - st.c);
            let z = a.cross(b).try_normalized()?;
            let phi = a.normalized().dot(b.normalized()).clamp(-1.0, 1.0).acos();
            Some((Curve::Circle { frame: Frame::new(st.c, z, a), radius: st.r }, 0.0, phi))
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn build_tool(b: &Body, segs: &[Seg], orig: &[(f64, f64)], ran_on: [bool; 2], cxs: &[SegCx], closed: bool, kind: BlendKind, constant: bool, feature: &str) -> Result<Tool, KernelError> {
    let m = segs.len();
    let name = |f: FaceId| b.faces[f.ix()].tag.to_string();
    let nofit = |k: usize, why: String| {
        let s = &segs[k];
        KernelError::new(format!("a {} of {} mm does not fit on the edge between {} and {}: {why}", kind_name(kind), short((cxs[k].size)(0.5 * (s.ta + s.tb))), name(s.left), name(s.right)))
            .hint(format!("use a smaller {}", kind_name(kind)))
    };
    // Joint stations: shared by the segments either side.
    let mut joints: Vec<St> = Vec::new();
    for j in 0..=m {
        if closed && j == m {
            joints.push(joints[0]);
            continue;
        }
        let st = if j == 0 && !closed {
            let ed = &b.edges[segs[0].edge.ix()];
            let v = ed.curve.eval(segs[0].ta);
            cap_station(&cxs[0], segs[0].ta, v, None)
        } else if j == m {
            let ed = &b.edges[segs[m - 1].edge.ix()];
            let v = ed.curve.eval(segs[m - 1].tb);
            cap_station(&cxs[m - 1], segs[m - 1].tb, v, joints.last())
        } else {
            let k = j; // start of segment k
            let a = cxs[k].solve(segs[k].ta, None);
            // The station must be the same from the segment before.
            if let (Some(a), Some(p)) = (a, cxs[(k + m - 1) % m].solve(segs[(k + m - 1) % m].tb, None))
                && (a.c.distance(p.c) > fit_tol() || a.p1.distance(p.p1) > fit_tol() || a.p2.distance(p.p2) > fit_tol())
            {
                return Err(KernelError::new(format!(
                    "a {} running on smoothly from the edge between {} and {} to the edge between {} and {} is not built yet: the faces curve differently where they meet, near {}",
                    kind_name(kind),
                    name(segs[(k + m - 1) % m].left),
                    name(segs[(k + m - 1) % m].right),
                    name(segs[k].left),
                    name(segs[k].right),
                    show(a.q)
                ))
                .hint("round these edges in separate fillets, or leave one of them sharp"));
            }
            a
        };
        let Some(st) = st else {
            let k = j.min(m - 1);
            let t = if j < m { segs[j].ta } else { segs[m - 1].tb };
            let at = b.edges[segs[k].edge.ix()].curve.eval(t);
            // A ball that touches a spline face only past its edge: it would touch the next
            // face over instead, before the edge itself turns the corner.
            let past = {
                PAST.with(|p| p.set(true));
                let r = cxs[k].solve(t, None);
                PAST.with(|p| p.set(false));
                r
            };
            if past.is_some() {
                return Err(KernelError::new(format!(
                    "a {} along the edge between {} and {} is not built yet: near {} the {} would touch the face next to one of these before the edge reaches it (the line between those faces leans away from the edge)",
                    kind_name(kind),
                    name(segs[k].left),
                    name(segs[k].right),
                    show(at),
                    if kind == BlendKind::Fillet { "ball" } else { "chamfer" }
                ))
                .hint("leave these edges sharp, or pick only edges whose faces meet them square (like the top of an extrusion)"));
            }
            return Err(nofit(k, format!("no ball of that size touches both faces near {}", show(at))));
        };
        if closed && j == 0 {
            // Also the end of the last segment.
            if let Some(p) = cxs[m - 1].solve(segs[m - 1].tb, None)
                && (st.c.distance(p.c) > fit_tol() || st.p1.distance(p.p1) > fit_tol() || st.p2.distance(p.p2) > fit_tol())
            {
                return Err(KernelError::new(format!(
                    "a {} running on smoothly between {} and {} where two edges meet is not built yet: the faces curve differently there, near {}",
                    kind_name(kind),
                    name(segs[0].left),
                    name(segs[0].right),
                    show(st.q)
                ))
                .hint("round these edges in separate fillets, or leave one of them sharp"));
            }
        }
        joints.push(st);
    }
    // Exact surfaces where the whole chain has them; else fitted splines.
    struct ExactSeg {
        surf: Surface,
        c1: (Curve, f64, f64),
        c2: (Curve, f64, f64),
    }
    let exact: Option<Vec<ExactSeg>> = if constant {
        (0..m)
            .map(|k| {
                let cx = &cxs[k];
                let surf = exact_surface(cx, &joints[k], kind)?;
                let round = match cx.curve {
                    Curve::Circle { frame, .. } => Some((frame.origin, frame.z)),
                    _ => None,
                };
                let dir = cx.tangent(segs[k].ta);
                let c1 = sweep_curve(joints[k].p1, joints[k + 1].p1, dir, round)?;
                let c2 = sweep_curve(joints[k].p2, joints[k + 1].p2, dir, round)?;
                Some(ExactSeg { surf, c1, c2 })
            })
            .collect::<Option<Vec<_>>>()
            .filter(|_| (0..=m).all(|j| joint_curve(&joints[j], kind).is_some()))
    } else {
        None
    };
    // Fit each segment between its joints (an exact blend only needs stations to check).
    let mut fits = Vec::new();
    for k in 0..m {
        let (a, z) = (joints[k], joints[k + 1]);
        // A joint's t is in its own segment's parameter; at a shared vertex re-express it.
        let a = St { t: if k == 0 && !closed { a.t } else { segs[k].ta }, ..a };
        let z = St { t: if k == m - 1 && !closed { z.t } else { segs[k].tb }, ..z };
        let f = if exact.is_some() {
            stations(&cxs[k], a, z).map_err(|w| nofit(k, w))?
        } else {
            fit(&cxs[k], k, a, z, segs[k].ta, segs[k].tb).map_err(|w| nofit(k, w))?
        };
        fits.push(f);
    }
    check_fit(b, segs, orig, &fits, kind)?;
    let surfs: Vec<Arc<SplineSurface>> = if exact.is_some() { Vec::new() } else { fits.iter().zip(cxs).map(|(f, cx)| Arc::new(surface(cx, f))).collect() };
    let bsurfs: Vec<Surface> = match &exact {
        Some(ex) => ex.iter().map(|e| e.surf.clone()).collect(),
        None => surfs.iter().map(|sf| Surface::Spline(sf.clone())).collect(),
    };

    // Topology.
    let mut t = Body::default();
    let shell: ShellId = t.add_shell();
    let nj = if closed { m } else { m + 1 };
    let jx = |j: usize| if closed { j % m } else { j };
    let qv: Vec<VertexId> = (0..nj).map(|j| t.add_vertex(joints[j].q)).collect();
    let av: Vec<VertexId> = (0..nj).map(|j| t.add_vertex(joints[j].p1)).collect();
    let bv: Vec<VertexId> = (0..nj).map(|j| t.add_vertex(joints[j].p2)).collect();
    // Cross-section edges at each joint: exact, or on the blend surface after it (or before,
    // at the end).
    let mut arcs: Vec<(EdgeId, Curve, f64, f64)> = Vec::new();
    for j in 0..nj {
        let (c, c0, c1) = if exact.is_some() {
            joint_curve(&joints[j], kind).expect("checked above")
        } else {
            let (sk, u) = if j < m { (j, fits[j].us[0]) } else { (m - 1, *fits[m - 1].us.last().unwrap()) };
            (Curve::Spline(Arc::new(surfs[sk].iso(true, u))), 0.0, 1.0)
        };
        let e = t.add_edge(c.clone(), c0, c1, av[j], bv[j]);
        arcs.push((e, c, c0, c1));
    }
    // Joint lines on each support: from the edge to the contact point.
    let mut l1s = Vec::new();
    let mut l2s = Vec::new();
    for j in 0..nj {
        let st = &joints[j];
        let cap = !closed && (j == 0 || j == m);
        let k = j.min(m - 1);
        let plane_n = if cap {
            match kind {
                BlendKind::Fillet => (st.p1 - st.c).cross(st.p2 - st.c).normalized(),
                BlendKind::Chamfer => cxs[k].tangent(if j == 0 { segs[0].ta } else { segs[m - 1].tb }),
            }
        } else {
            Vec3::ZERO
        };
        // At a chain's end (not run on), the part's own edge from the end vertex along the
        // support, where the joint line lies on it: reuse it, so the tool's edge is the
        // part's edge exactly.
        let end_vertex = if cap && !ran_on[usize::from(j == m)] {
            let s = &segs[k];
            let ed = &b.edges[s.edge.ix()];
            Some(if (s.tb > s.ta) == (j == m) { ed.end } else { ed.start })
        } else {
            None
        };
        let own = |face: FaceId, other: FaceId, p: Vec3| -> Option<(Curve, f64, f64)> {
            let v = end_vertex?;
            (0..b.edges.len() as u32).map(EdgeId).find_map(|o| {
                let oe = &b.edges[o.ix()];
                if (oe.start != v && oe.end != v) || o == segs[k].edge {
                    return None;
                }
                let fs = b.edge_faces(o);
                if !fs.contains(&face) || fs.contains(&other) {
                    return None;
                }
                let tq = if oe.start == v { oe.t0 } else { oe.t1 };
                // A circle's parameter comes back in one turn: the turn within the edge.
                let mut tp = oe.curve.project(p);
                if let Curve::Circle { .. } = oe.curve {
                    tp += ((tq - tp) / TAU).round() * TAU;
                    for k in [-1.0, 1.0] {
                        if !(oe.t0 - 1e-9..=oe.t1 + 1e-9).contains(&tp) && (oe.t0 - 1e-9..=oe.t1 + 1e-9).contains(&(tp + k * TAU)) {
                            tp += k * TAU;
                        }
                    }
                }
                if !(oe.t0 - 1e-9..=oe.t1 + 1e-9).contains(&tp) {
                    return None;
                }
                let tp = tp.clamp(oe.t0, oe.t1);
                (oe.curve.eval(tp).distance(p) < 1e-9 && (tp - tq).abs() > 1e-12).then(|| (oe.curve.clone(), tq, tp))
            })
        };
        let mut mk = |sup: &Sup, p: Vec3, vx: VertexId, face: FaceId, other: FaceId| -> Result<(EdgeId, Curve, f64, f64), KernelError> {
            let n = if cap {
                plane_n
            } else {
                let nq = sup.normal(sup.seed(st.q));
                (p - st.q).cross(nq)
            };
            let found = own(face, other, p);
            let (c, c0, c1) = match found {
                Some(x) => x,
                None => section_curve(&sup.s, st.q, p, n).ok_or_else(|| nofit(k, format!("the faces curve too sharply near {}", show(st.q))))?,
            };
            let e = if c0 < c1 { t.add_edge(c.clone(), c0, c1, qv[j], vx) } else { t.add_edge(c.clone(), c1, c0, vx, qv[j]) };
            Ok((e, c, c0.min(c1), c0.max(c1)))
        };
        let s1 = if j < m { &cxs[j].s1 } else { &cxs[m - 1].s1 };
        let s2 = if j < m { &cxs[j].s2 } else { &cxs[m - 1].s2 };
        l1s.push(mk(s1, st.p1, av[j], segs[k].left, segs[k].right)?);
        l2s.push(mk(s2, st.p2, bv[j], segs[k].right, segs[k].left)?);
    }
    // Per segment: the edge piece, the contact curves, and the three faces.
    let mut touching = Vec::new();
    let convex = cxs[0].convex;
    for k in 0..m {
        let s = &segs[k];
        let cx = &cxs[k];
        let ed = &b.edges[s.edge.ix()];
        let (j0, j1) = (k, jx(k + 1));
        let (lo, hi) = (s.ta.min(s.tb), s.ta.max(s.tb));
        let (vlo, vhi) = if s.tb > s.ta { (qv[j0], qv[j1]) } else { (qv[j1], qv[j0]) };
        let e = t.add_edge(ed.curve.clone(), lo, hi, vlo, vhi);
        let bsurf = bsurfs[k].clone();
        let bid = t.add_surface(bsurf.clone());
        let (c1r, c2r) = match &exact {
            Some(ex) => (ex[k].c1.clone(), ex[k].c2.clone()),
            None => {
                let (u0, u1) = (fits[k].us[0], *fits[k].us.last().unwrap());
                ((Curve::Spline(Arc::new(surfs[k].iso(false, 0.0))), u0, u1), (Curve::Spline(Arc::new(surfs[k].iso(false, 1.0))), u0, u1))
            }
        };
        let (c1, c2) = (c1r.0.clone(), c2r.0.clone());
        let ce1 = t.add_edge(c1.clone(), c1r.1, c1r.2, av[j0], av[j1]);
        let ce2 = t.add_edge(c2.clone(), c2r.1, c2r.2, bv[j0], bv[j1]);
        let (arc0, arc1) = (&arcs[j0], &arcs[j1]);
        let cycle = match &exact {
            None => {
                // The spline's own iso-parameter lines.
                let (u0, u1) = (c1r.1, c1r.2);
                let iso_pc = |o: Vec2, d: Vec2| PCurve::Line { origin: o, dir: d };
                vec![
                    (ce1, iso_pc(v2(0.0, 0.0), v2(1.0, 0.0))),
                    (arc1.0, iso_pc(v2(u1, 0.0), v2(0.0, 1.0))),
                    (ce2, iso_pc(v2(0.0, 1.0), v2(1.0, 0.0))),
                    (arc0.0, iso_pc(v2(u0, 0.0), v2(0.0, 1.0))),
                ]
            }
            Some(_) => {
                // Periodic parameters chained from one curve to the next, so the loop closes.
                let near = |uv: Vec2, to: Vec2| {
                    let mut w = uv;
                    if bsurf.u_period().is_some() {
                        w.x += ((to.x - w.x) / TAU).round() * TAU;
                    }
                    if bsurf.v_period().is_some() {
                        w.y += ((to.y - w.y) / TAU).round() * TAU;
                    }
                    w
                };
                let mid = |c: &Curve, a: f64, z: f64| c.eval(0.5 * (a + z));
                let p1 = pc_on(&c1, c1r.1, c1r.2, &bsurf, bsurf.project(mid(&c1, c1r.1, c1r.2)))?;
                let (s1, e1) = (p1.eval(c1r.1), p1.eval(c1r.2));
                let pa0 = pc_on(&arc0.1, arc0.2, arc0.3, &bsurf, near(bsurf.project(mid(&arc0.1, arc0.2, arc0.3)), s1))?;
                let pa1 = pc_on(&arc1.1, arc1.2, arc1.3, &bsurf, near(bsurf.project(mid(&arc1.1, arc1.2, arc1.3)), e1))?;
                let m1 = p1.eval(0.5 * (c1r.1 + c1r.2));
                let p2 = pc_on(&c2, c2r.1, c2r.2, &bsurf, near(bsurf.project(mid(&c2, c2r.1, c2r.2)), v2(m1.x, pa0.eval(arc0.3).y)))?;
                vec![(ce1, p1), (arc1.0, pa1), (ce2, p2), (arc0.0, pa0)]
            }
        };
        // Blend face: outward away from the edge (toward a fillet's ball).
        let pm = arc0.1.eval(0.5 * (arc0.2 + arc0.3));
        let uvm = cycle[3].1.eval(0.5 * (arc0.2 + arc0.3));
        let bsense = bsurf.normal(uvm.x, uvm.y).dot(pm - joints[k].q) > 0.0;
        add_face_cycle(&mut t, shell, bid, bsense, Tag::new(feature, "face"), cycle)?;
        // Support faces.
        for (cr, sup, fid, ce, cc, ls, role) in [(&c1r, &cx.s1, s.left, ce1, &c1, &l1s, "tool1"), (&c2r, &cx.s2, s.right, ce2, &c2, &l2s, "tool2")] {
            let bpc = body_pcurve(b, s.edge, fid).ok_or_else(|| KernelError::new("a blend's edge has no pcurve (kernel bug)"))?;
            let hint = |tt: f64| bpc.eval(tt);
            let tm = 0.5 * (s.ta + s.tb);
            let sid = t.add_surface(sup.s.clone());
            let sense = if convex { sup.sign > 0.0 } else { sup.sign < 0.0 };
            let cpc = pc_on(cc, cr.1, cr.2, &sup.s, hint(tm))?;
            let (la, ca, a0, a1) = &ls[j0];
            let (lb, cb, b0, b1) = &ls[j1];
            let pa = pc_on(ca, *a0, *a1, &sup.s, hint(s.ta))?;
            let pb = pc_on(cb, *b0, *b1, &sup.s, hint(s.tb))?;
            add_face_cycle(&mut t, shell, sid, sense, Tag::new(feature, role), vec![(e, bpc.clone()), (*lb, pb), (ce, cpc), (*la, pa)])?;
            touching.push((bsurf.clone(), sup.s.clone()));
        }
        // The tool's face on one support meets the part's face on the other only along the
        // edge itself, which both have: where that would be marched, skip it.
        if matches!(crate::intersect::surfaces(&cx.s1.s, &cx.s2.s), crate::intersect::Ssi::Unsupported(_)) {
            touching.push((cx.s1.s.clone(), cx.s2.s.clone()));
        }
    }
    // Caps where an open chain ends: on the face it runs into, if the cap lies on it.
    if !closed {
        for (j, end) in [(0usize, false), (m, true)] {
            let st = &joints[j];
            let k = if end { m - 1 } else { 0 };
            let s = &segs[k];
            let ed = &b.edges[s.edge.ix()];
            let v = if (s.tb > s.ta) == end { ed.end } else { ed.start };
            let out = cxs[k].tangent(if end { s.tb } else { s.ta }) * if end { 1.0 } else { -1.0 };
            let (l1, c1, a1, z1) = &l1s[j];
            let (l2, c2, a2, z2) = &l2s[j];
            let (arc_e, arc_c, r0, r1) = arcs[j].clone();
            // Ends too: a spline face may stop short of the cap.
            let samples: Vec<Vec3> = [0.0, 0.25, 0.5, 0.75, 1.0].iter().flat_map(|f| [arc_c.eval(r0 + (r1 - r0) * f), c1.eval(a1 + (z1 - a1) * f), c2.eval(a2 + (z2 - a2) * f)]).collect();
            let mut cap: Option<Surface> = None;
            for f in if ran_on[usize::from(end)] { Vec::new() } else { faces_at(b, v) } {
                if f == s.left || f == s.right {
                    continue;
                }
                let sf = b.surface_of(f);
                if samples.iter().all(|&p| {
                    let uv = sf.project(p);
                    sf.eval(uv.x, uv.y).distance(p) < 1e-9
                }) {
                    // The blend meets this face along the cap's arc, which the boolean gets
                    // from the cap face itself.
                    touching.push((bsurfs[k].clone(), sf.clone()));
                    cap = Some(sf.clone());
                    break;
                }
            }
            let cap = cap.unwrap_or_else(|| {
                let n = match kind {
                    BlendKind::Fillet => (st.p1 - st.c).cross(st.p2 - st.c).normalized(),
                    BlendKind::Chamfer => out,
                };
                Surface::Plane { frame: Frame::from_normal(st.q, n) }
            });
            let pm = arc_c.eval(0.5 * (r0 + r1));
            let uvm = cap.project(pm);
            let sense = cap.normal(uvm.x, uvm.y).dot(out) > 0.0;
            let sid = t.add_surface(cap.clone());
            let pa = pc_on(&arc_c, r0, r1, &cap, uvm)?;
            let p1 = pc_on(c1, *a1, *z1, &cap, uvm)?;
            let p2 = pc_on(c2, *a2, *z2, &cap, uvm)?;
            add_face_cycle(&mut t, shell, sid, sense, Tag::new(feature, if end { "end" } else { "start" }), vec![(*l1, p1), (arc_e, pa), (*l2, p2)])?;
        }
    }
    let rep = crate::check::check(&t);
    if !rep.is_valid() {
        return Err(KernelError::new(format!("could not build the {} tool: {} (kernel bug)", kind_name(kind), rep.problems.join("; "))));
    }
    Ok(Tool { body: t, convex, touching })
}

/// Faces round vertex `v`.
fn faces_at(b: &Body, v: VertexId) -> Vec<FaceId> {
    let mut out = Vec::new();
    for (i, e) in b.edges.iter().enumerate() {
        if e.start == v || e.end == v {
            for f in b.edge_faces(EdgeId(i as u32)) {
                if !out.contains(&f) {
                    out.push(f);
                }
            }
        }
    }
    out
}

/// Add a face bounded by one loop of edges given in cyclic order (either way round): the
/// directions follow from the shared vertices, the winding from the face's sense.
fn add_face_cycle(t: &mut Body, shell: ShellId, surf: SurfId, sense: bool, tag: Tag, cycle: Vec<(EdgeId, PCurve)>) -> Result<FaceId, KernelError> {
    let n = cycle.len();
    let ends = |t: &Body, e: EdgeId| (t.edges[e.ix()].start, t.edges[e.ix()].end);
    let (s0, e0) = ends(t, cycle[0].0);
    let (s1, e1) = ends(t, cycle[1 % n].0);
    let fwd0 = n == 1 || e0 == s1 || e0 == e1;
    let mut cur = if fwd0 { e0 } else { s0 };
    let mut uses = vec![(cycle[0].0, fwd0, cycle[0].1.clone())];
    for (e, pc) in cycle.iter().skip(1) {
        let (s, z) = ends(t, *e);
        let fwd = s == cur;
        if !fwd && z != cur {
            return Err(KernelError::new("a blend tool's face does not close (kernel bug)"));
        }
        cur = if fwd { z } else { s };
        uses.push((*e, fwd, pc.clone()));
    }
    let f = t.add_face(shell, surf, sense, tag, vec![uses]);
    let l = t.faces[f.ix()].loops[0];
    let a = crate::check::loop_uv_area(t, l);
    if (a > 0.0) != sense {
        let cs = &mut t.loops[l.ix()].coedges;
        cs.reverse();
        let cs = cs.clone();
        for c in cs {
            t.coedges[c.ix()].forward = !t.coedges[c.ix()].forward;
        }
    }
    Ok(f)
}
