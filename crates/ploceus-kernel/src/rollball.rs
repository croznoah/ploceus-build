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

use ploceus_geom::math::Math;
use crate::KernelError;
use crate::blend::BlendKind;
use crate::extrude::pcurve_on_plane;
use crate::topo::{Body, EdgeId, FaceId, ShellId, SurfId, Tag, VertexId};
use crate::uvpoly::{FacePoly, face_loops, point_on_face};
use ploceus_geom::nurbs::clamped_knots;
use ploceus_geom::{Curve, Frame, PCurve, SplineCurve, SplineSurface, Surface, Vec2, Vec3, v2};
use std::f64::consts::TAU;
use std::sync::Arc;

/// Contact curves and cross-sections stay this close to the exact blend (mm).
pub const FIT: f64 = 2e-7;

thread_local! {
    static FIT_NOW: std::cell::Cell<f64> = const { std::cell::Cell::new(FIT) };
    /// Let feet on spline faces run past the face's edge (only to explain a failure).
    static PAST: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

thread_local! {
    /// Fillets made curvature-continuous (G2) with the faces they join: see `with_g2`.
    static G2: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Run `f` with fillets made curvature-continuous (G2) where they meet their faces: each
/// cross-section is a quartic from contact to contact, through the same contact points as
/// the ball of that radius and tangent to the faces there like it, but bending at each end
/// exactly as the face it runs into bends across the blend (a flat face: not at all), so
/// the faces run on into the blend with no jump in curvature (no visible line in a
/// reflection). Chamfers are unchanged.
pub fn with_g2<R>(f: impl FnOnce() -> R) -> R {
    let old = G2.with(|c| c.replace(true));
    let r = f();
    G2.with(|c| c.set(old));
    r
}

/// Are fillets being made G2 (inside `with_g2`)?
pub fn g2() -> bool {
    G2.with(|c| c.get())
}

pub(crate) fn fit_tol() -> f64 {
    FIT_NOW.with(|f| f.get())
}

/// Whether `PAST` is set on this thread.
pub(crate) fn is_past() -> bool {
    PAST.with(|p| p.get())
}

/// How blends are made on this thread now (`fit_tol`, `PAST`, `g2`), to hand on to a worker.
#[derive(Clone, Copy)]
pub(crate) struct Flags(f64, bool, bool);

pub(crate) fn flags() -> Flags {
    Flags(fit_tol(), PAST.with(|p| p.get()), g2())
}

pub(crate) fn set_flags(f: Flags) {
    FIT_NOW.with(|c| c.set(f.0));
    PAST.with(|c| c.set(f.1));
    G2.with(|c| c.set(f.2));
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

/// A blend's size. Along a chain of edges: `start` at the chain's end toward -x (or -y or -z:
/// along whichever axis the chain spans most), `end` at the other end, linear in arc length
/// between; a closed loop has no ends and takes one size. Or, with `along`, a size that
/// follows position: `start` where the picked edges reach least far along the direction,
/// `end` where they reach furthest, linear in between, for every edge (closed loops too).
/// Edges that meet agree on the size there, whichever blend they are in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Size {
    pub start: f64,
    pub end: f64,
    /// The direction the size follows, and how far along it the balls (a fillet's centres;
    /// a chamfer's edge points) at the picked edges' extremes reach: the size is `start` at
    /// the first, `end` at the second (see `blend_sized`).
    pub along: Option<(Vec3, f64, f64)>,
}

impl Size {
    pub fn constant(s: f64) -> Size {
        Size { start: s, end: s, along: None }
    }
    /// From `start` at the chain's -x (-y, -z) end to `end` at the other.
    pub fn range(start: f64, end: f64) -> Size {
        Size { start, end, along: None }
    }
    /// From `start` to `end` along `dir` across the picked edges (their reach is filled in
    /// by `blend_sized`).
    pub fn along(start: f64, end: f64, dir: Vec3) -> Size {
        Size { start, end, along: Some((dir.normalized(), f64::NAN, f64::NAN)) }
    }
    /// From `start` at position `lo` along the unit direction of `dir` (`p · dir`) to `end`
    /// at `hi`, whatever edges it is used on (one law shared by several blends: they agree
    /// where they meet).
    pub fn along_span(start: f64, end: f64, dir: Vec3, lo: f64, hi: f64) -> Size {
        Size { start, end, along: Some((dir.normalized(), lo, hi)) }
    }
    pub fn varies(&self) -> bool {
        (self.start - self.end).abs() > 1e-12
    }
    /// Does the size follow position (rather than run along each chain)?
    pub fn by_position(&self) -> bool {
        self.varies() && self.along.is_some()
    }
    pub fn at(&self, f: f64) -> f64 {
        self.start + (self.end - self.start) * f
    }
    /// The size at point `p` (a fillet ball's centre, a chamfer's edge point); `start` if the
    /// size does not follow position.
    pub fn at_point(&self, p: Vec3) -> f64 {
        match self.along {
            Some((d, lo, hi)) if self.varies() && hi > lo => self.at(((p.dot(d) - lo) / (hi - lo)).clamp(0.0, 1.0)),
            _ => self.start,
        }
    }
    /// With `along`: the points of `edges` reaching least and most far along it, (edge,
    /// parameter, how far); every edge through such a point (a corner) is there.
    pub fn extremes(b: &Body, edges: &[EdgeId], d: Vec3) -> Option<[Vec<(EdgeId, f64, f64)>; 2]> {
        let mut all: Vec<(EdgeId, f64, f64)> = Vec::new();
        for &e in edges {
            let ed = &b.edges[e.ix()];
            let mut see = |t: f64| all.push((e, t, ed.curve.eval(t).dot(d)));
            let (t0, t1) = (ed.t0.min(ed.t1), ed.t0.max(ed.t1));
            match &ed.curve {
                Curve::Circle { frame, .. } => {
                    // The circle's extremes along d, where they lie on the arc.
                    let a = frame.y.dot(d).datan2(frame.x.dot(d));
                    for t in [a, a + std::f64::consts::PI] {
                        let t = t + ((t0 - t) / TAU).ceil() * TAU;
                        if t <= t1 {
                            see(t);
                        }
                    }
                }
                Curve::Line { .. } => {}
                _ => {
                    let n = 256;
                    for i in 1..n {
                        see(t0 + (t1 - t0) * i as f64 / n as f64);
                    }
                }
            }
            see(t0);
            see(t1);
        }
        let lo = all.iter().map(|x| x.2).fold(f64::INFINITY, f64::min);
        let hi = all.iter().map(|x| x.2).fold(f64::NEG_INFINITY, f64::max);
        if !lo.is_finite() {
            return None;
        }
        let at = |v: f64| all.iter().copied().filter(|x| (x.2 - v).abs() < 1e-9 * (1.0 + v.abs())).collect::<Vec<_>>();
        Some([at(lo), at(hi)])
    }
}

/// A tool for one chain: subtract it (convex edges) or add it (concave), with the surface
/// pairs that only touch along its contact curves.
#[derive(Clone)]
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

/// Homogeneous control points of a cross-section (3 for an arc, 2 for a line, 5 for a G2
/// fillet's quartic; unused ones zero).
type Row = [[f64; 4]; 5];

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
    /// A fillet size that follows position: the ball's radius is the size at its centre (see
    /// `solve`), so every segment that sees a ball agrees on it; past a hold (see
    /// `chain_tools`), the hold's size.
    law: Option<(Size, Vec<(Vec3, Vec3, f64)>)>,
    /// Where the size's rate jumps (at a hold): kinks for the fit.
    bends: Vec<f64>,
    /// Knot spans of a spline edge a hair long, whose derivative is mostly rounding: with
    /// the tangent carried across them from the span beside.
    hairs: Vec<(f64, f64, Vec3)>,
    /// A segment of no length at a chain's end vertex (this one), where the ball rolls on
    /// the face across a leaning line from the chain's own: see `phantom`.
    vertex: Option<VertexId>,
    /// A G2 fillet (see `with_g2`).
    g2: bool,
    /// The edge's point at `ta` and at `tb` where a crease turns back there (see `turn_at`).
    turns: [Option<Vec3>; 2],
    /// The cross-section's ends are where a ball of the size touches the faces: a fillet's
    /// always; a chamfer's along a chain that fades out (see `fades`), where it is the flat
    /// between those two lines instead of the one at equal setbacks.
    ball: bool,
    /// A piece of an edge whose contact on one side lies across a smooth edge of the edge's
    /// own face there, on the face next to it (see `over_seams`).
    over: Option<Over>,
}

/// What a piece of an edge rolls past on one side (see `over_seams`).
#[derive(Clone)]
struct Over {
    /// Whether it is the left side (`s1`).
    first: bool,
    /// The edge's own face on that side, which the contact has left.
    face: FaceId,
    own: Sup,
    /// The smooth edge of that face the contact has crossed.
    seam: EdgeId,
}

/// Where the crease `c` (half of one that turns back on itself, `Section::branch`) ends at `t` in
/// its turn, the turning point: the middle of the two halves, which rounding leaves a hair apart.
/// The half runs off along the base's generator there as the root of its parameter, infinitely
/// fast: a fit along it takes that root instead (`along`).
fn turn_at(c: &Curve, ta: f64, tb: f64, t: f64) -> Option<Vec3> {
    let Curve::Section(s) = c else { return None };
    let mean = c.eval(ta).distance(c.eval(tb)) / (tb - ta).abs();
    // (Exactly in the turn a section says 1e6 for its infinite speed: over a short stretch of
    // the parameter that is no great multiple of its mean.)
    if s.branch == 0 || !(c.deriv(t).length() > (1e4 * mean).min(9e5)) {
        return None;
    }
    let (p, q) = (s.eval(t), s.with(|o| o.branch = -o.branch).eval(t));
    (p.distance(q) <= 1e-5).then(|| (p + q) * 0.5)
}

impl SegCx {
    /// How far along the segment `t` is: 0 at `ta`, 1 at `tb`, evenly in the parameter but
    /// where it ends in a turn (`turn_at`), there evenly in the root of it.
    fn along(&self, t: f64) -> f64 {
        let x = (t - self.ta) / (self.tb - self.ta);
        match (self.turns[0].is_some(), self.turns[1].is_some()) {
            (false, false) => x,
            (true, false) => x.max(0.0).sqrt(),
            (false, true) => 1.0 - (1.0 - x).max(0.0).sqrt(),
            (true, true) => x.clamp(0.0, 1.0).sqrt().dasin() * std::f64::consts::FRAC_2_PI,
        }
    }

    /// The parameter `g` along the segment: `along` the other way.
    fn at_along(&self, g: f64) -> f64 {
        let x = match (self.turns[0].is_some(), self.turns[1].is_some()) {
            (false, false) => g,
            (true, false) => g * g,
            (false, true) => 1.0 - (1.0 - g) * (1.0 - g),
            (true, true) => (g * std::f64::consts::FRAC_PI_2).dsin().powi(2),
        };
        if g == 1.0 { self.tb } else { self.ta + x * (self.tb - self.ta) }
    }

    fn turning(&self) -> bool {
        self.turns.iter().any(Option::is_some)
    }

    /// The piece of this segment from `ta` to `tb`, of one size `r`; `ends`: whether it starts
    /// where the segment does, and ends where it does. With `over`, rolling on that face on
    /// one side instead of the segment's own (see `over_seams`).
    fn piece(&self, ta: f64, tb: f64, ends: [bool; 2], r: f64, over: Option<(Over, Sup)>) -> SegCx {
        let (mut s1, mut s2) = (self.s1.clone(), self.s2.clone());
        if let Some((o, across)) = &over {
            *(if o.first { &mut s1 } else { &mut s2 }) = across.clone();
        }
        SegCx {
            curve: self.curve.clone(),
            dir: self.dir,
            ta,
            tb,
            s1,
            s2,
            convex: self.convex,
            kind: self.kind,
            size: Box::new(move |_| r),
            law: None,
            bends: Vec::new(),
            hairs: self.hairs.clone(),
            vertex: None,
            g2: self.g2,
            turns: [self.turns[0].filter(|_| ends[0]), self.turns[1].filter(|_| ends[1])],
            over: over.map(|x| x.0),
            ball: self.ball,
        }
    }

    fn tangent(&self, t: f64) -> Vec3 {
        self.d_at(t).normalized() * self.dir
    }

    /// The edge's point at `t`; past the end of a spline edge, on its end tangent (a spline
    /// carried on past its knots wanders off). A closed spline has no end: an edge of it may
    /// lie a turn on from its knots.
    fn q_at(&self, t: f64) -> Vec3 {
        if let Some(p) = [self.ta, self.tb].iter().zip(self.turns).find_map(|(&e, p)| p.filter(|_| e == t)) {
            return p;
        }
        match &self.curve {
            Curve::Spline(sp) if !sp.closed => {
                let (a, b) = sp.domain();
                let e = t.clamp(a, b);
                self.curve.eval(e) + self.d_at(e) * (t - e)
            }
            c => c.eval(t),
        }
    }

    fn d_at(&self, t: f64) -> Vec3 {
        match &self.curve {
            Curve::Spline(sp) => {
                let (a, b) = sp.domain();
                let t = if !sp.closed { t.clamp(a, b) } else if t < a || t > b { a + (t - a).rem_euclid(b - a) } else { t };
                // In a hair-long span: steady across it.
                if let Some(&(_, _, d)) = self.hairs.iter().find(|h| t >= h.0 && t <= h.1) {
                    return d;
                }
                self.curve.deriv(t)
            }
            c => c.deriv(t),
        }
    }

    /// The station at edge parameter `t`, Newton from `guess` (or from the wedge at the edge).
    /// A fillet whose size follows position takes the size at the ball's centre. The same
    /// ball has the same size whichever edge it is solved from, so segments agree where they
    /// meet (past a corner, across a leaning line), and so do blends of the same law on
    /// other edges, without a step.
    fn solve(&self, t: f64, guess: Option<&St>) -> Option<St> {
        let (law, holds) = match &self.law {
            Some((l, h)) if self.kind == BlendKind::Fillet => (*l, h),
            // (From the ball before it, which past a sharp turn of the edge can be too far off to
            // find this one from; else from the edge itself.)
            _ => {
                let r = (self.size)(t);
                return self.solve_r(t, r, guess).or_else(|| guess.and_then(|_| self.solve_r(t, r, None)));
            }
        };
        let size_at = |c: Vec3| holds.iter().find(|h| (c - h.0).dot(h.1) > 0.0).map_or_else(|| law.at_point(c), |h| h.2);
        // The size from the ball's centre, a fixed point found by iterating from
        // the size of the ball guessed from (a station close by), else at the edge. On the
        // way the contacts may stray a little past a face's edge (a size not yet right); the
        // ball found must then touch the faces as the caller asks.
        let strict = !PAST.with(|p| p.get());
        let found = past(|| {
            let mut r = guess.map_or_else(|| (self.size)(t), |g| g.r);
            let mut st = self.solve_r(t, r, guess);
            if st.is_none() && guess.is_some() {
                r = (self.size)(t);
                st = self.solve_r(t, r, None);
            }
            let mut st = st?;
            for _ in 0..40 {
                let r2 = size_at(st.c);
                if (r2 - r).abs() <= 1e-12 * (1.0 + r) {
                    return Some(st);
                }
                r = r2;
                st = self.solve_r(t, r, Some(&st))?;
            }
            None
        })?;
        if strict { self.solve_r(t, found.r, Some(&found)) } else { Some(found) }
    }

    /// As `solve`, for a ball of radius `r`.
    fn solve_r(&self, t: f64, r: f64, guess: Option<&St>) -> Option<St> {
        let q = self.q_at(t);
        let tn = self.tangent(t);
        let (g1, g2) = match guess {
            Some(g) => (g.uv1, g.uv2),
            None => (self.s1.seed(q), self.s2.seed(q)),
        };
        // A chamfer measured along the faces' own directions at the edge (`carry::even`) needs
        // them at the edge's point on each face: not at a foot the search from a contact found
        // far off (round a tube's other side).
        let even = self.kind == BlendKind::Chamfer && crate::carry::even();
        let at_edge = |sp: &Sup, g: Vec2| {
            let near = |uv: &Vec2| !even || sp.at(*uv).distance(q) < r;
            sp.foot(q, g).filter(near).or_else(|| if even { sp.foot(q, sp.seed(q)).filter(near) } else { None }).unwrap_or(g)
        };
        let (q1, q2) = (at_edge(&self.s1, g1), at_edge(&self.s2, g2));
        let (n1, n2) = (self.s1.normal(q1), self.s2.normal(q2));
        let w1 = n1.cross(tn).try_normalized()?;
        let w2 = n2.cross(-tn).try_normalized()?;
        let cos = w1.dot(w2).clamp(-1.0, 1.0);
        let theta = cos.dacos();
        if !(1e-3..std::f64::consts::PI - 1e-6).contains(&theta) {
            return None;
        }
        match self.ball {
            true => {
                let sigma = if self.convex { -1.0 } else { 1.0 };
                let bis = (w1 + w2).normalized();
                let mut c = match guess {
                    Some(g) => g.c + (q - g.q),
                    None => q + bis * (r / (theta / 2.0).dsin()),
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
            false => {
                // The contact on a face: the size from the edge as the chord, or (`carry::even`)
                // along the face's own direction there.
                let on = |sp: &Sup, w: Vec3, seed: Vec2| -> Option<(Vec3, Vec2)> {
                    // (Even: not from a foot found far off, where the face may cross this plane again.)
                    let mut uv = sp.foot(q + w * r, seed).filter(|&uv| !even || sp.at(uv).distance(q) < 2.0 * r).unwrap_or_else(|| sp.seed(q + w * r));
                    for _ in 0..50 {
                        let x = sp.at(uv);
                        let (su, sv) = sp.s.derivs(uv.x, uv.y);
                        let d = x - q;
                        let f = [d.dot(tn), if even { d.dot(w) - r } else { d.dot(d) - r * r }];
                        if f[0].abs() < 1e-12 * (1.0 + r) && f[1].abs() < 1e-12 * (1.0 + r * r) {
                            return (if even { d.length() < 2.0 * r } else { d.dot(w) > 0.0 }).then_some((x, uv));
                        }
                        let (a21, a22) = if even { (su.dot(w), sv.dot(w)) } else { (2.0 * d.dot(su), 2.0 * d.dot(sv)) };
                        let (a11, a12) = (su.dot(tn), sv.dot(tn));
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
        let z = [0.0; 4];
        match self.kind {
            BlendKind::Fillet => {
                let (a, b) = (s.p1 - s.c, s.p2 - s.c);
                let phi = a.normalized().dot(b.normalized()).clamp(-1.0, 1.0).dacos();
                let w = (phi / 2.0).dcos();
                let m = s.c + (a + b).normalized() * (s.r / w);
                if self.g2 {
                    let [p0, p1, p2, p3, p4] = self.g2_section(s, m);
                    return [h(p0, 1.0), h(p1, 1.0), h(p2, 1.0), h(p3, 1.0), h(p4, 1.0)];
                }
                [h(s.p1, 1.0), h(m, w), h(s.p2, 1.0), z, z]
            }
            BlendKind::Chamfer => [h(s.p1, 1.0), h(s.p2, 1.0), z, z, z],
        }
    }

    /// A G2 fillet's cross-section at station `s`: the quartic Bezier from contact p1 to
    /// contact p2 in the ball's plane, tangent to the faces there (its second points on the
    /// arc's tangents, half way to `m`, where they cross), its middle point placed so that
    /// its curvature at each end is the face's own across the blend. For a Bezier of degree
    /// 4 the curvature vector at the start is (3/4) perp(P2 - P0) / |P1 - P0|^2, so P2's
    /// offsets from the two tangent lines are (4/3) a^2 k, k each face's section curvature.
    fn g2_section(&self, s: &St, m: Vec3) -> [Vec3; 5] {
        const LAMBDA: f64 = 0.5;
        // (Shrunk to a point, where the edge fades out.)
        if s.p1 == s.p2 {
            return [s.p1; 5];
        }
        let nrm = (s.p1 - s.c).cross(s.p2 - s.c).normalized();
        let (d1, d2) = (m - s.p1, m - s.p2);
        let (t1, t2) = (d1.normalized(), d2.normalized());
        let (a1, a2) = (LAMBDA * d1.length(), LAMBDA * d2.length());
        let (m1, m2) = (nrm.cross(t1), nrm.cross(t2));
        // The contacts' own (u, v) (a cap's station may carry its seed's).
        let uv_of = |sup: &Sup, uv: Vec2, p: Vec3| {
            if sup.at(uv).distance(p) <= 1e-9 {
                return uv;
            }
            let g = sup.seed(p);
            sup.foot(p, g).unwrap_or(g)
        };
        let k1 = section_curvature(&self.s1.s, uv_of(&self.s1, s.uv1, s.p1), t1, m1);
        let k2 = section_curvature(&self.s2.s, uv_of(&self.s2, s.uv2, s.p2), t2, m2);
        // delta = P2 - m in the plane: delta . m1 = c1, delta . m2 = c2.
        let (c1, c2) = (4.0 / 3.0 * a1 * a1 * k1, 4.0 / 3.0 * a2 * a2 * k2);
        let (tm, mm) = (t1.dot(m2), m1.dot(m2));
        let delta = if tm.abs() > 1e-9 { t1 * ((c2 - c1 * mm) / tm) + m1 * c1 } else { Vec3::ZERO };
        [s.p1, s.p1 + t1 * a1, m + delta, s.p2 + t2 * a2, s.p2]
    }

    fn nv(&self) -> usize {
        match self.kind {
            BlendKind::Fillet if self.g2 => 5,
            BlendKind::Fillet => 3,
            BlendKind::Chamfer => 2,
        }
    }

    /// The point at v in [0, 1] of the cross-section with homogeneous points `h`.
    fn section_point(&self, h: &Row, v: f64) -> Vec3 {
        let u = 1.0 - v;
        let bs: Vec<f64> = match self.kind {
            BlendKind::Fillet if self.g2 => vec![u * u * u * u, 4.0 * v * u * u * u, 6.0 * v * v * u * u, 4.0 * v * v * v * u, v * v * v * v],
            BlendKind::Fillet => vec![u * u, 2.0 * v * u, v * v],
            BlendKind::Chamfer => vec![u, v],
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

/// The curvature, along `m` (in the section's plane, square to `t`), of the section of
/// surface `s` by that plane at (u, v), where `t` is tangent to the surface: Meusnier's
/// theorem from the normal curvature in direction `t`, II(t, t), over m . n.
fn section_curvature(s: &Surface, uv: Vec2, t: Vec3, m: Vec3) -> f64 {
    if crate::blend::flat(s) {
        return 0.0;
    }
    let (su, sv) = s.derivs(uv.x, uv.y);
    let n = su.cross(sv);
    let Some(n) = n.try_normalized() else { return 0.0 };
    // t = alpha su + beta sv (least squares in the tangent plane).
    let (e, f, g) = (su.dot(su), su.dot(sv), sv.dot(sv));
    let det = e * g - f * f;
    if det.abs() < 1e-300 {
        return 0.0;
    }
    let (bu, bv) = (t.dot(su), t.dot(sv));
    let (alpha, beta) = ((g * bu - f * bv) / det, (e * bv - f * bu) / det);
    let (suu, suv, svv) = crate::bulge::second_derivs(s, uv);
    let kn = alpha * alpha * suu.dot(n) + 2.0 * alpha * beta * suv.dot(n) + beta * beta * svv.dot(n);
    let mn = m.dot(n);
    if mn.abs() < 1e-6 { 0.0 } else { kn / mn }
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
    k as f64 + cx.along(t)
}

/// Combine rows: sum of c_i * rows_i.
fn comb(rs: &[(&Row, f64)]) -> Row {
    let mut o = [[0.0; 4]; 5];
    for (r, c) in rs {
        for j in 0..5 {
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
    if cx.turning() {
        return row_derivs_turning(cx, s, lo, hi);
    }
    let span = (hi - lo).abs();
    let speed = cx.d_at(s.t).length().max(1e-12);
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

/// `row_derivs` on a segment that ends in a turn: the steps are taken `along` it, in which it
/// runs evenly there too. (Always toward the middle: past a turn there is nothing.)
fn row_derivs_turning(cx: &SegCx, s: &St, lo: f64, hi: f64) -> Option<(Row, Row)> {
    let g = cx.along(s.t);
    let (a, b) = (cx.along(lo).min(cx.along(hi)), cx.along(lo).max(cx.along(hi)));
    let at = |g: f64| cx.solve(cx.at_along(g), Some(s)).map(|x| cx.row(&x));
    let len = cx.q_at(cx.ta).distance(cx.q_at(cx.tb)).max(1e-6);
    let r0 = cx.row(s);
    // The points near a turn are good to about 1e-10 mm: wider steps than elsewhere, and a
    // fourth-order difference for them.
    let h = (5e-3 / len).min(0.02 * (b - a));
    if g - 2.0 * h >= a && g + 2.0 * h <= b {
        let (m2, m1, p1, p2) = (at(g - 2.0 * h)?, at(g - h)?, at(g + h)?, at(g + 2.0 * h)?);
        let d = 12.0 * h;
        let dd = 12.0 * h * h;
        return Some((
            comb(&[(&m2, 1.0 / d), (&m1, -8.0 / d), (&p1, 8.0 / d), (&p2, -1.0 / d)]),
            comb(&[(&m2, -1.0 / dd), (&m1, 16.0 / dd), (&r0, -30.0 / dd), (&p1, 16.0 / dd), (&p2, -1.0 / dd)]),
        ));
    }
    let e = if g + 4.0 * h <= b { h } else { -h };
    let (r1, r2, r3, r4) = (at(g + e)?, at(g + 2.0 * e)?, at(g + 3.0 * e)?, at(g + 4.0 * e)?);
    let (d, dd) = (12.0 * e, 12.0 * e * e);
    Some((
        comb(&[(&r0, -25.0 / d), (&r1, 48.0 / d), (&r2, -36.0 / d), (&r3, 16.0 / d), (&r4, -3.0 / d)]),
        comb(&[(&r0, 35.0 / dd), (&r1, -104.0 / dd), (&r2, 114.0 / dd), (&r3, -56.0 / dd), (&r4, 11.0 / dd)]),
    ))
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
    if crate::budget::over("fitting a rolling-ball surface") {
        return Err("stopped: out of time".into());
    }
    let mut ts: Vec<f64> = Vec::new();
    // Start from the edge's own subdivision; its knots are kinks.
    let (a, b) = (first.t, last.t);
    let n0 = match cx.curve {
        Curve::Line { .. } => 1,
        _ => cx.curve.sample_params(a.min(b), a.max(b), 2.0 * (cx.size)(a).max(0.1), 0.6).len().clamp(2, 64),
    };
    for i in 1..n0 {
        let f = i as f64 / n0 as f64;
        ts.push(if cx.turning() { cx.at_along(cx.along(a) + (cx.along(b) - cx.along(a)) * f) } else { a + (b - a) * f });
    }
    let mut kinks: Vec<f64> = match &cx.curve {
        Curve::Spline(sp) => {
            // Its knots, and its ends where the stations run on past them (on the tangent).
            let (d0, d1) = sp.domain();
            let mut ks = sp.breaks(a.min(b), a.max(b));
            // (Run on by under 1e-4 mm, the tangent and the curve are the same to 1e-8 mm.)
            let past = |d: f64| 1e-4 / sp.deriv(d).length().max(1e-12);
            ks.extend([d0, d1].into_iter().filter(|&d| d > a.min(b) + past(d) && d < a.max(b) - past(d)));
            // Not a hair from the ends or from each other: a span that short is all rounding.
            let hair = 1e-6 * (b - a).abs();
            ks.sort_by(f64::total_cmp);
            ks.dedup_by(|x, y| (*x - *y).abs() < hair);
            ks.into_iter().filter(|t| (t - a).abs() > hair.max(1e-9) && (t - b).abs() > hair.max(1e-9)).collect()
        }
        _ => Vec::new(),
    };
    let inside = |t: f64| {
        let hair = (1e-9 * (b - a).abs()).max(1e-12);
        t > a.min(b) + hair && t < a.max(b) - hair
    };
    kinks.extend(cx.bends.iter().copied().filter(|&t| inside(t)));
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
    // Where the stations run on past a spline edge's end the edge turns on its tangent: its
    // curvature jumps there, so differences keep to one side.
    let mut walls: Vec<f64> = match &cx.curve {
        Curve::Spline(sp) => {
            let (d0, d1) = sp.domain();
            [d0, d1].into_iter().filter(|&d| kinks.iter().any(|&x| (x - d).abs() <= 1e-9 * (1.0 + d.abs()))).collect()
        }
        _ => Vec::new(),
    };
    walls.extend(cx.bends.iter().copied().filter(|&t| inside(t)));
    let up = hi >= lo;
    // (An end station may lie past the edge's own end: its cross-section goes through the end.)
    let (lo, hi) = if up { (lo.min(a), hi.max(b)) } else { (lo.max(a), hi.min(b)) };
    let near = 1e-9 * (1.0 + lo.abs().max(hi.abs()));
    let before = |t: f64| {
        walls.iter().copied().filter(|&w| if up { w < t - near } else { w > t + near }).fold(lo, |m, w| if up { m.max(w) } else { m.min(w) })
    };
    let after = |t: f64| {
        walls.iter().copied().filter(|&w| if up { w > t + near } else { w < t - near }).fold(hi, |m, w| if up { m.min(w) } else { m.max(w) })
    };
    let derivs = |s: &St| -> Result<[(Row, Row); 2], String> {
        let fail = || format!("no ball fits near {}", show(s.q));
        if is_kink(s.t) {
            Ok([row_derivs(cx, s, before(s.t), s.t).ok_or_else(fail)?, row_derivs(cx, s, s.t, after(s.t)).ok_or_else(fail)?])
        } else {
            let d = row_derivs(cx, s, before(s.t), after(s.t)).ok_or_else(fail)?;
            Ok([d, d])
        }
    };
    let mut ders: Vec<Option<[(Row, Row); 2]>> = vec![None; sts.len()];
    // The end stations are the joints, which the next piece shares: one solved on the next piece's
    // curve is a hair off this one's (the curves' tangents agree to 1e-7, which a radius away is
    // more than the fit's tolerance). No finer spans take that out: it is allowed for there.
    let off = |e: &St, from: &St| cx.solve(e.t, Some(from)).map_or(0.0, |x| x.c.distance(e.c).max(x.p1.distance(e.p1)).max(x.p2.distance(e.p2)).min(5.0 * fit_tol()));
    let ends = (off(&sts[0], &sts[1]), off(&sts[sts.len() - 1], &sts[sts.len() - 2]));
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
            let most = fit_tol() + if i == 0 { ends.0 } else { 0.0 } + if i + 2 == sts.len() { ends.1 } else { 0.0 };
            let mut mid = None;
            for f in [0.5, 0.25, 0.75] {
                let guess = hermite5(&cx.row(s0), d0, &cx.row(s1), d1, h, f);
                let tf = if cx.turning() { cx.at_along(cx.along(s0.t) + (cx.along(s1.t) - cx.along(s0.t)) * f) } else { s0.t + (s1.t - s0.t) * f };
                let sf = cx.solve(tf, Some(s0)).ok_or_else(|| format!("no ball fits at {}", show(cx.curve.eval(tf))))?;
                let truth = cx.row(&sf);
                for v in [0.0, 0.25, 0.5, 0.75, 1.0] {
                    err = err.max(cx.section_point(&guess, v).distance(cx.section_point(&truth, v)));
                }
                if f == 0.5 {
                    mid = Some(sf);
                }
                if err > most {
                    break;
                }
            }
            if err > most {
                insert.push((i + 1, mid.unwrap()));
            }
        }
        if insert.is_empty() {
            let us = sts.iter().map(|s| u_of(cx, k, s.t)).collect();
            let rows = sts.iter().map(|s| cx.row(s)).collect();
            return Ok(Fitted { sts, us, rows, ders: ders.into_iter().map(|d| d.unwrap()).collect() });
        }
        if sts.len() + insert.len() > MAX_STATIONS {
            return Err("the blend surface needs too many cross-sections: the faces beside this edge turn too fast along it for a round this large: make it smaller, leave it sharp or draw it rounder".into());
        }
        for (i, s) in insert.into_iter().rev() {
            sts.insert(i, s);
            ders.insert(i, None);
        }
    }
    Err("a round of this size is at the very limit of what fits there: make it a little smaller".into())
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

/// A curve through `f(t)` (point, derivative) over [a, z], within the fit tolerance.
pub(crate) fn fit_curve(f: &dyn Fn(f64) -> Option<(Vec3, Vec3)>, a: f64, z: f64) -> Option<SplineCurve> {
    fit_fn(&|t, uv| f(t).map(|(p, d)| (p, d, uv)), a, z, v2(0.0, 0.0))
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
    // (A twisted or bent face and its edges are each fitted to `deform::FIT_TOL`.)
    const HAIR: f64 = 5.0 * crate::deform::FIT_TOL;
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
    // The ends are the given points exactly: an edge's point may lie a hair off a spline face,
    // within the edge's own tolerance, and what is missing is spread along the curve (a jump at
    // its end no fit follows).
    let seed = s.project(a);
    let (off_a, off_b) = (a - f(0.0, seed)?.0, b - f(len, s.project(b))?.0);
    if off_a.length() > HAIR || off_b.length() > HAIR {
        return None;
    }
    let to_ends = |x: f64, seed: Vec2| f(x, seed).map(|(p, d, uv)| (p + off_a * (1.0 - x / len) + off_b * (x / len), d + (off_b - off_a) / len, uv));
    let c = fit_fn(&to_ends, 0.0, len, seed)?;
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
// Ends that fade out

/// Under this bend (radians) between an edge's two faces at its end vertex the edge fades out
/// there. (No ball is found at such a vertex, `SegCx::solve_r`: nothing that fades was built as
/// an ordinary end.)
const FADED: f64 = 1e-6;

/// The bend between the faces at a blend's last true cross-section short of an end that fades
/// out: on from there it runs straight to the point (`run_to_point`), a hundredth of a
/// millimetre or so where the faces curve at 5 mm.
const FADE_FROM: f64 = 2e-3;

/// Whether the faces `f` and `g` of an edge lie tangent at `p`, an end of it: the edge fades
/// out there, the bend between its faces closing to nothing (the crease between two rounds
/// that cross, at the flat both run into). The ball's two contacts close on the edge in step
/// with the bend, so a blend along it narrows to the point `p` and has no end face.
pub(crate) fn fades(b: &Body, f: FaceId, g: FaceId, p: Vec3) -> bool {
    let n = |f: FaceId| {
        let sf = b.surface_of(f);
        let uv = sf.project(p);
        (sf.eval(uv.x, uv.y).distance(p) < 1e-6).then(|| sf.normal(uv.x, uv.y) * if b.faces[f.ix()].sense { 1.0 } else { -1.0 })
    };
    matches!((n(f), n(g)), (Some(a), Some(c)) if a.dot(c) > 0.0 && a.cross(c).length() < FADED)
}

/// The end of a blend at `p`, where its edge fades out at `t_end` (`fades`; `t_far` is the
/// segment's other end): the point itself as a cross-section, both contacts on it, and the
/// last true cross-section, short of the end where the faces still bend by `FADE_FROM`.
fn fade_end(cx: &SegCx, t_end: f64, t_far: f64, p: Vec3) -> Option<(St, St)> {
    let at = |f: f64| t_end + (t_far - t_end) * f;
    let normals = |q: Vec3| {
        [&cx.s1, &cx.s2].map(|s| {
            let g = s.seed(q);
            let uv = s.foot(q, g).unwrap_or(g);
            (s.normal(uv), uv)
        })
    };
    let bend = |f: f64| {
        let [(a, _), (c, _)] = normals(cx.q_at(at(f)));
        if a.dot(c) > 0.0 { a.cross(c).length() } else { f64::INFINITY }
    };
    // Out from the end in doubling steps to where the faces bend that much (within the half
    // of the edge at this end), then between the last two steps.
    let step = |k: u32| 1.0 / (1u64 << (41 - k)) as f64;
    let k = (1..=40).find(|&k| bend(step(k)) >= FADE_FROM).filter(|&k| k > 1)?;
    let (mut lo, mut hi) = (step(k - 1), step(k));
    for _ in 0..24 {
        let m = 0.5 * (lo + hi);
        if bend(m) >= FADE_FROM { hi = m } else { lo = m }
    }
    let near = cx.solve(at(hi), None)?;
    let [(n1, u1), (n2, u2)] = normals(p);
    let n = (n1 + n2).try_normalized()?;
    let sigma = if cx.convex { -1.0 } else { 1.0 };
    Some((St { t: t_end, q: p, c: p + n * (sigma * near.r), p1: p, p2: p, uv1: u1, uv2: u2, r: near.r }, near))
}

/// Carries a fitted segment on from its last true cross-section (its first, with `at_start`)
/// to the point `pole` where its edge fades out (`fade_end`): one more span, the
/// cross-sections' own run there, to its second derivative, taken on to the end and bent by
/// the little it misses the point by. (So close to the point the faces are all but tangent,
/// and where the ball touches them is known less well than the vertex itself.) That miss is
/// how far the faces are from tangent at the vertex, and the vertex from where they are: it
/// must be within the kernel's linear tolerance, else nothing is added (`false`).
fn run_to_point(cx: &SegCx, k: usize, f: &mut Fitted, pole: St, at_start: bool) -> bool {
    let i = if at_start { 0 } else { f.sts.len() - 1 };
    let (d, a) = f.ders[i][usize::from(at_start)];
    let u = u_of(cx, k, pole.t);
    let h = u - f.us[i];
    let on = comb(&[(&f.rows[i], 1.0), (&d, h), (&a, 0.5 * h * h)]);
    let row = cx.row(&pole);
    let miss = [0.0, 0.5, 1.0].iter().map(|&v| cx.section_point(&on, v).distance(pole.q)).fold(0.0, f64::max);
    if !(miss <= ploceus_geom::tol::LINEAR) {
        return false;
    }
    let ders = [(comb(&[(&d, 1.0), (&a, h)]), a); 2];
    let at = if at_start { 0 } else { f.sts.len() };
    f.sts.insert(at, pole);
    f.us.insert(at, u);
    f.rows.insert(at, row);
    f.ders.insert(at, ders);
    true
}

// ---------------------------------------------------------------------------------------
// The tool

/// How far round a closed curve is, in its own parameter.
fn turn_of(c: &Curve) -> Option<f64> {
    match c {
        Curve::Circle { .. } => Some(std::f64::consts::TAU),
        Curve::Spline(sp) => {
            let (a, z) = sp.domain();
            (sp.closed || sp.eval(a).distance(sp.eval(z)) < 1e-9).then_some(z - a)
        }
        _ => None,
    }
}

/// Do the ends of an open chain, run on by `ext`, meet round one closed curve that its edges are
/// all pieces of, between the same two faces?
fn closes(b: &Body, segs: &[Seg], ext: [f64; 2]) -> bool {
    let (first, last) = (&segs[0], &segs[segs.len() - 1]);
    let c = &b.edges[first.edge.ix()].curve;
    let Some(period) = turn_of(c) else { return false };
    let one = segs.iter().all(|s| {
        let o = &b.edges[s.edge.ix()].curve;
        let same = |f: FaceId, g: FaceId| f == g || b.surface_of(f).same_domain(b.surface_of(g), 1e-9);
        same(s.left, first.left) && same(s.right, first.right) && turn_of(o).is_some() && (0..4).all(|k| {
            let t = first.ta + period * k as f64 / 4.0;
            o.eval(t).distance(c.eval(t)) < 1e-9
        })
    });
    let way = (last.tb - last.ta).signum();
    if !one || (first.tb - first.ta).signum() != way || ext[0] <= 0.0 || ext[1] <= 0.0 {
        return false;
    }
    let gap = ((first.ta - last.tb) * way).rem_euclid(period);
    let (a, z) = (last.tb, last.tb + way * gap);
    // (One with an end, though it closes, is known only between its ends.)
    if let Curve::Spline(sp) = &b.edges[last.edge.ix()].curve
        && !sp.closed
        && (a.min(z) < sp.domain().0 - 1e-9 || a.max(z) > sp.domain().1 + 1e-9)
    {
        return false;
    }
    c.length(a.min(z), a.max(z)) < 1.1 * (ext[0] + ext[1])
}

/// The tools for a chain (one, or one per part where it cannot run on as one).
/// `ext`: how far (mm) an open chain runs on past its start and its end, where it meets
/// another blend in a mitre; only along straight and round edges (others stop at the corner),
/// and along any edge the caller has `carried` on that far at that end (`carry::carried`), into
/// what covers it there, or up to a face it ends on (`on_to_wall`).
///
/// `holds`: for a size that follows position, where the chain ends in a sharp corner with
/// other blends of the same size: the centre of the ball that touches all three faces there,
/// the direction out of the chain past it, and its size. Balls past it keep that size, so
/// the blends meeting there end alike (see `blend_pass`).
pub fn chain_tools(b: &Body, chain: &Chain, kind: BlendKind, size: Size, feature: &str, ext: [f64; 2], carried: [bool; 2], on_to_wall: [bool; 2], holds: &[(Vec3, Vec3, f64)]) -> Result<Vec<Tool>, KernelError> {
    crate::budget::guard("rolling a ball along a chain of edges")?;
    let mut size = size;
    if size.varies() && !size.by_position() {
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
            size = Size::range(size.end, size.start);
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
    // What is left of an outline that closed on itself before something cut it open, run on at both
    // ends so far that they meet: once round (two ends in each other's way cut nothing cleanly).
    let round = !chain.closed
        && (!size.varies() || size.by_position())
        && (crate::carry::on() || on_to_wall[0] && on_to_wall[1])
        && closes(b, &segs, ext);
    if round {
        let (first, k) = (segs[0].clone(), segs.len() - 1);
        let period = turn_of(&b.edges[first.edge.ix()].curve).unwrap_or(0.0);
        let way = (segs[k].tb - segs[k].ta).signum();
        let gap = ((first.ta - segs[k].tb) * way).rem_euclid(period);
        segs[k].tb += way * gap;
    }
    let chain = &Chain { segs: chain.segs.clone(), closed: chain.closed || round };
    // Ends where the edge fades out (`fades`): the blend narrows to the vertex, and goes no further.
    let mut fade = [false, false];
    if !chain.closed {
        for (k, s) in [(0usize, &segs[0]), (1, &segs[segs.len() - 1])] {
            let c = &b.edges[s.edge.ix()].curve;
            fade[k] = fades(b, s.left, s.right, c.eval(if k == 0 { s.ta } else { s.tb }));
        }
    }
    // (A chamfer along such a chain is the flat between a ball's two contacts: see `SegCx::ball`.)
    let ball = kind == BlendKind::Fillet || fade[0] || fade[1];
    let mut ran_on = [false, false];
    if !chain.closed {
        let m = segs.len();
        for (k, i) in [(0usize, 0usize), (1, m - 1)] {
            if fade[k] {
                continue;
            }
            let s = &mut segs[i];
            let c = &b.edges[s.edge.ix()].curve;
            // (A spline only where it has been carried on that far: see `carry`.)
            let goes_on = match c {
                Curve::Line { .. } | Curve::Circle { .. } => true,
                Curve::Section(_) => crate::carry::on() || carried[k] || on_to_wall[k],
                Curve::Spline(sp) => {
                    let (at, d) = if k == 0 { (s.ta, s.ta - s.tb) } else { (s.tb, s.tb - s.ta) };
                    let (a, z) = sp.domain();
                    let t = at + d.signum() * ext[k] / c.deriv(at).length().max(1e-12);
                    (crate::carry::on() || carried[k] || on_to_wall[k]) && t > a - 1e-9 && t < z + 1e-9
                }
            };
            if ext[k] <= 0.0 || !goes_on {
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
        let (oa, ob) = (orig[k].0.min(orig[k].1), orig[k].0.max(orig[k].1));
        let f = move |t: f64| {
            if !sz.varies() {
                return sz.start;
            }
            if sz.by_position() {
                // A chamfer's size; a fillet's first guess (the ball's centre decides it: see
                // `SegCx::solve`). Past the edge's ends, the size at the end.
                return sz.at_point(c2.eval(t.clamp(oa, ob)));
            }
            // Before the chain's start (where it runs on past a corner): the start size.
            let l = if (t - ta) * sgn < 0.0 { 0.0 } else { c2.length(ta.min(t), ta.max(t)) };
            sz.at(((from + l) / total).clamp(0.0, 1.0))
        };
        before += len;
        let (mut s1, mut s2) = (Sup::new(b, s.left), Sup::new(b, s.right));
        // Run on past a corner: spline faces carried on past their edges, where the ball
        // rolls on (the same surfaces, so the boolean sees the tool's faces on the part's).
        for (end, run) in [(0usize, ext[0]), (1, ext[1])] {
            let last = if end == 0 { k == 0 } else { k + 1 == segs.len() };
            if run > 0.0 && last && !fade[end] {
                let at = b.edges[s.edge.ix()].curve.eval(if end == 0 { orig[k].0 } else { orig[k].1 });
                let reach = run + 4.0 * size.start.max(size.end);
                s1.s = carried_on(&s1.s, at, reach);
                s2.s = carried_on(&s2.s, at, reach);
            }
        }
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
        let hairs = match &curve {
            Curve::Spline(sp) => {
                let (a, b) = sp.domain();
                let spans = sp.spans();
                let hair = |w: &(f64, f64)| w.1 - w.0 < 1e-6 * (b - a);
                (0..spans.len())
                    .filter(|&i| hair(&spans[i]))
                    .map(|i| {
                        let (h0, h1) = spans[i];
                        // The span before's end tangent, else the span after's start, else
                        // the chord.
                        let d = match (i.checked_sub(1).map(|j| spans[j]), spans.get(i + 1)) {
                            (Some(p), _) if !hair(&p) => sp.deriv(h0 - 1e-9 * (p.1 - p.0)),
                            (_, Some(n)) if !hair(n) => sp.deriv(h1 + 1e-9 * (n.1 - n.0)),
                            _ => (sp.eval(h1) - sp.eval(h0)) / (h1 - h0),
                        };
                        (h0, h1, d)
                    })
                    .collect()
            }
            _ => Vec::new(),
        };
        // The stations whose plane holds a hold's ball.
        let bends: Vec<f64> = if size.by_position() {
            holds
                .iter()
                .map(|h| curve.project(h.0))
                .filter(|&t| t > s.ta.min(s.tb) && t < s.ta.max(s.tb) && holds.iter().any(|h| (h.0 - curve.eval(t)).dot(curve.deriv(t)).abs() < 1e-6 * (1.0 + curve.deriv(t).length())))
                .collect()
        } else {
            Vec::new()
        };
        let turns = [s.ta, s.tb].map(|t| turn_at(&curve, s.ta, s.tb, t));
        cxs.push(SegCx { turns, curve, dir, ta: s.ta, tb: s.tb, s1, s2, convex, kind, size: Box::new(f), hairs, vertex: None, law: size.by_position().then(|| (size, holds.to_vec())), bends, g2: g2(), over: None, ball });
    }
    let name = |f: FaceId| b.faces[f.ix()].tag.to_string();
    if cxs.iter().any(|c| c.convex != cxs[0].convex) {
        let s = &segs[0];
        return Err(KernelError::new(format!(
            "a {} along an edge that turns from outside to inside between {} and {} is not built yet",
            kind_name(kind),
            name(s.left),
            name(s.right)
        )).at_stage(crate::FaultOp::of_blend(kind), crate::Stage::BlendTrace, crate::FaultKind::NotBuilt)
        .face(b, s.left, "side")
        .face(b, s.right, "side")
        .hint("round the outside and the inside parts in two features, or leave this edge sharp"));
    }
    // Ends where the ball touches the face across a leaning line: a phantom segment there.
    let (mut segs, mut orig, mut cxs) = (segs, orig, cxs);
    if !chain.closed {
        for end in [false, true] {
            if ran_on[usize::from(end)] || fade[usize::from(end)] {
                continue;
            }
            let k = if end { cxs.len() - 1 } else { 0 };
            if let Some((ps, pcx)) = phantom(b, &segs[k], &cxs[k], end) {
                if end {
                    segs.push(ps);
                    orig.push((0.0, 0.0));
                    cxs.push(pcx);
                } else {
                    segs.insert(0, ps);
                    orig.insert(0, (0.0, 0.0));
                    cxs.insert(0, pcx);
                }
            }
        }
    }
    // Ends where the ball touches a spline face only past the face's own end (one side leans
    // away from the edge there, so its contact, square to the edge, lies beyond it): the face
    // carried on past that end, as a flat or a round one goes on by itself.
    if !chain.closed {
        for end in [false, true] {
            let k = if end { cxs.len() - 1 } else { 0 };
            if ran_on[usize::from(end)] || fade[usize::from(end)] || cxs[k].vertex.is_some() {
                continue;
            }
            let t = if end { cxs[k].tb } else { cxs[k].ta };
            let at = cxs[k].curve.eval(t);
            if cap_station(&cxs[k], t, at, None).is_none() && past(|| cap_station(&cxs[k], t, at, None)).is_some() {
                let reach = 4.0 * size.start.max(size.end);
                cxs[k].s1.s = carried_on(&cxs[k].s1.s, at, reach);
                cxs[k].s2.s = carried_on(&cxs[k].s2.s, at, reach);
            }
        }
    }
    // Where a chamfer's contact crosses from one side face to the next past the vertex or
    // before it: a segment of the edge there against the face across, up to the seam.
    let mut turned: Vec<Option<(St, (St, St))>> = vec![None; segs.len() + 1];
    if !size.varies() {
        let mut j = usize::from(!chain.closed);
        while j < segs.len() {
            let kp = (j + segs.len() - 1) % segs.len();
            // (A ball mostly crosses as one that both segments see.)
            let over = if cxs[j].ball && crossing(b, &segs, &cxs, kp, j).is_some() { None } else { turned_over(b, &segs, &cxs, kp, j) };
            let Some((after, st, ps, pcx, on)) = over else {
                j += 1;
                continue;
            };
            // (Between `kp` and `j`; the seam is at its far end, or at its near one.)
            segs.insert(j, ps);
            orig.insert(j, (0.0, 0.0));
            cxs.insert(j, pcx);
            turned.insert(if after { j + 1 } else { j }, Some((st, on)));
            j += 2;
        }
        turned.truncate(segs.len() + 1);
        if chain.closed {
            // (The segment put in before the first is not left at the end, nor its seam.)
            let m = segs.len();
            turned[m] = turned[0];
        }
    }
    // (Buried where the caller carried the edge on into what covers its end, and the chain ran on.)
    let buried = [carried[0] && ran_on[0], carried[1] && ran_on[1]];
    let e = match build_tool(b, &segs, &orig, ran_on, fade, buried, &cxs, chain.closed, kind, !size.varies(), feature, &turned) {
        // A contact is on the face across a smooth edge of its own.
        Err(e) if !size.varies() && e.fault.entity("across").is_some() => e,
        r => return r.map(|t| vec![t]),
    };
    // In the middle of an edge: cut there into pieces on its own face and pieces across.
    let Some((segs, orig, cxs, turned)) = over_seams(b, &segs, &orig, cxs, &turned, chain.closed) else { return Err(e) };
    build_tool(b, &segs, &orig, ran_on, fade, buried, &cxs, chain.closed, kind, true, feature, &turned).map(|t| vec![t]).map_err(|_| e)
}

/// Is `p` on face `f` (within `tol`)?
pub(crate) fn on_face(b: &Body, f: FaceId, p: Vec3, tol: f64) -> bool {
    let sf = b.surface_of(f);
    point_on_face(sf, &FacePoly::new(&face_loops(b, f), sf), p, tol)
}

/// Where an open chain stops at a vertex past which the edge runs on smoothly, but where
/// the face on one side has given way, across a line leaning away from the edge, to a face
/// tangent to it (a loft's or sweep's side faces, after part of an outline was rounded): the
/// ball at the vertex touches that next face, not the chain's own. A segment of no length
/// at the vertex rolls the ball on the next face along the line square to the vertex's
/// section, until it crosses onto the chain's own face (see `crossing`); its cap is then
/// the section there, as a blend ending on the edge beside would have. Fillets only.
fn phantom(b: &Body, seg: &Seg, cx: &SegCx, end: bool) -> Option<(Seg, SegCx)> {
    if !cx.ball {
        return None;
    }
    let t_end = if end { seg.tb } else { seg.ta };
    let ed = &b.edges[seg.edge.ix()];
    let v = if (seg.tb > seg.ta) == end { ed.end } else { ed.start };
    let vp = b.vertices[v.ix()].point;
    let tol = 1e-6;
    if let Some(st) = cap_station(cx, t_end, vp, None)
        && on_face(b, seg.left, st.p1, tol)
        && on_face(b, seg.right, st.p2, tol)
    {
        return None;
    }
    let tn = cx.tangent(t_end);
    let normal = |f: FaceId| {
        let sf = b.surface_of(f);
        let uv = sf.project(vp);
        sf.normal(uv.x, uv.y) * if b.faces[f.ix()].sense { 1.0 } else { -1.0 }
    };
    // The side whose face gives way: an edge from the vertex between it and a face tangent
    // to it there.
    for first in [true, false] {
        let (f, o) = if first { (seg.left, seg.right) } else { (seg.right, seg.left) };
        let nf = normal(f);
        let next = (0..b.edges.len() as u32).map(EdgeId).find_map(|e| {
            let oe = &b.edges[e.ix()];
            if e == seg.edge || (oe.start != v && oe.end != v) {
                return None;
            }
            let fs = b.edge_faces(e);
            if fs.len() != 2 || !fs.contains(&f) {
                return None;
            }
            let g = *fs.iter().find(|&&g| g != f)?;
            // (Not another piece of the face's own surface: on that the ball is as on the face.)
            let other = || !b.surface_of(g).same_domain(b.surface_of(f), ploceus_geom::tol::LINEAR);
            (g != o && normal(g).dot(nf) > 1.0 - 1e-9 && other()).then_some(g)
        });
        let Some(g) = next else { continue };
        let (left, right) = if first { (g, o) } else { (o, g) };
        let r = cx.solve(t_end, None).map_or_else(|| (cx.size)(t_end), |st| st.r);
        let pcx = SegCx {
            curve: Curve::Line { origin: vp, dir: tn },
            dir: 1.0,
            ta: 0.0,
            tb: 1.0,
            s1: Sup::new(b, left),
            s2: Sup::new(b, right),
            convex: cx.convex,
            kind: cx.kind,
            size: Box::new(move |_| r),
            hairs: Vec::new(),
            vertex: Some(v),
            law: None,
            bends: Vec::new(),
            g2: cx.g2,
            turns: [None, None],
            over: None,
            ball: cx.ball,
        };
        let st = cap_station(&pcx, 0.0, vp, None)?;
        // (On the chain's other face the ball may touch past a face the blend ends on, which
        // cuts the tool there: `blend::cut_off`.)
        let there = |f: FaceId, p: Vec3| on_face(b, f, p, tol) || (f == o && crate::blend::cut_off(b, seg.edge, cx.kind, r, p));
        if !there(left, st.p1) || !there(right, st.p2) {
            return None;
        }
        return Some((Seg { edge: seg.edge, ta: 0.0, tb: 0.0, left, right }, pcx));
    }
    None
}

/// A spline surface carried on about `reach` (mm) past those of its open edges that run
/// through `at` (a chain's end vertex, where the ball rolls on past the face), as far as its
/// end spans allow; other surfaces as they are.
pub(crate) fn carried_on(s: &Surface, at: Vec3, reach: f64) -> Surface {
    let Surface::Spline(sp) = s else { return s.clone() };
    let uv = sp.project(at);
    if sp.eval(uv.x, uv.y).distance(at) > 1e-6 {
        return s.clone();
    }
    let (ua, ub) = sp.domain_u();
    let (va, vb) = sp.domain_v();
    let (_, su, sv) = sp.derivs1(uv.x, uv.y);
    // (The surface can go on a little past the face as it is, one that a deformation or a wrap
    // made does: by what is missing of `reach`, then.)
    let by = |x: f64, e: f64, speed: f64, len: f64| {
        let past = (x - e).abs();
        if speed <= 1e-12 || (past > 1e-7 * len && past * speed >= reach) {
            return 0.0;
        }
        let past = if past <= 1e-7 * len { 0.0 } else { past };
        (reach / speed - past).min(if crate::carry::on() { f64::INFINITY } else { len })
    };
    let (su, sv) = (su.length(), sv.length());
    let mut ext = [by(uv.x, ua, su, ub - ua), by(uv.x, ub, su, ub - ua), by(uv.y, va, sv, vb - va), by(uv.y, vb, sv, vb - va)];
    if ext.iter().all(|&e| e == 0.0) {
        return s.clone();
    }
    if crate::carry::on() {
        // The same surface however far it is asked for (an edge is carried on along it, then
        // the ball rolled on it further out): on each end span's own polynomial as far as
        // that holds, straight on from there.
        let most = sp.carries_on_by();
        let own = [0, 1, 2, 3].map(|i| ext[i].min(most[i]));
        let rest = [0, 1, 2, 3].map(|i| ext[i] - own[i]);
        let Some(x) = SplineSurface::extended(sp, own).map(Arc::new) else {
            return SplineSurface::extended_straight(sp, ext).map_or_else(|| s.clone(), |x| Surface::Spline(Arc::new(x)));
        };
        if rest.iter().all(|&r| r <= 0.0) {
            return Surface::Spline(x);
        }
        return Surface::Spline(SplineSurface::extended_straight(&x, rest).map_or(x, Arc::new));
    }
    for _ in 0..8 {
        if let Some(x) = SplineSurface::extended(sp, ext) {
            return Surface::Spline(Arc::new(x));
        }
        ext = ext.map(|e| e * 0.5);
    }
    s.clone()
}

/// Run `f` with feet on spline faces allowed a little past the face's edge (on the surface
/// carried on): Newton may step past a face's edge on its way to a contact on it.
fn past<T>(f: impl FnOnce() -> T) -> T {
    let was = PAST.with(|p| p.replace(true));
    let r = f();
    PAST.with(|p| p.set(was));
    r
}

/// The parameter of the point of edge `e` nearest `p`, within the edge (a round edge's comes
/// back within one turn from nought: the turn the edge is in).
fn nearest_on(e: &crate::topo::Edge, p: Vec3) -> f64 {
    let mut t = e.curve.project(p);
    if matches!(e.curve, Curve::Circle { .. } | Curve::Section(_)) {
        t += ((0.5 * (e.t0 + e.t1) - t) / TAU).round() * TAU;
    }
    t.clamp(e.t0, e.t1)
}

/// Whether the ball at the vertex between segments `kp` and `k` touches the face that changes
/// there off the seam between its two pieces, each on a surface of its own (on pieces of one
/// surface the ball rolls as on one face: see `on_other_piece`).
fn off_seam(b: &Body, segs: &[Seg], cxs: &[SegCx], kp: usize, k: usize, st: &St) -> bool {
    let (sp, sn) = (&segs[kp], &segs[k]);
    let v = match (cxs[kp].vertex, cxs[k].vertex) {
        (Some(v), _) | (_, Some(v)) => v,
        _ => {
            let ed = &b.edges[sn.edge.ix()];
            if sn.tb > sn.ta { ed.start } else { ed.end }
        }
    };
    [(sp.left, sn.left, st.p1), (sp.right, sn.right, st.p2)].into_iter().any(|(f, g, p)| {
        f != g
            && !b.surface_of(f).same_domain(b.surface_of(g), ploceus_geom::tol::LINEAR)
            && b.edges_at(v).iter().any(|&o| {
                let fs = b.edge_faces(o);
                let e = &b.edges[o.ix()];
                fs.contains(&f) && fs.contains(&g) && e.curve.eval(nearest_on(e, p)).distance(p) > 1e-6
            })
    })
}

/// Where segment `kp` runs on smoothly into segment `k` but the faces on one side change
/// across a line (a seam) that leans away from the edge, the ball crosses that line before
/// or after the vertex: the station where it touches the line itself, which both faces
/// share (they are tangent along it). With the station's parameter on segment `kp`'s edge
/// and on `k`'s (either may lie a little past its edge, carried on): the station as seen
/// from `kp` and from `k`. Fillets only.
fn crossing(b: &Body, segs: &[Seg], cxs: &[SegCx], kp: usize, k: usize) -> Option<(St, St)> {
    if !cxs[k].ball {
        return None;
    }
    let (sp, sn) = (&segs[kp], &segs[k]);
    let first = sp.left != sn.left;
    if first == (sp.right != sn.right) {
        return None;
    }
    let (fp, fnx) = if first { (sp.left, sn.left) } else { (sp.right, sn.right) };
    // The vertex between them (a phantom segment's own).
    let v = match (cxs[kp].vertex, cxs[k].vertex) {
        (Some(v), _) | (_, Some(v)) => v,
        _ => {
            let ed = &b.edges[sn.edge.ix()];
            if sn.tb > sn.ta { ed.start } else { ed.end }
        }
    };
    // The seam from the vertex.
    let seam = b.edges_at(v).iter().copied().find(|&o| {
        let fs = b.edge_faces(o);
        fs.contains(&fp) && fs.contains(&fnx)
    })?;
    let se = &b.edges[seam.ix()];
    let cx = &cxs[k];
    let contact = |st: &St| if first { (st.p1, st.uv1) } else { (st.p2, st.uv2) };
    let sup = if first { &cx.s1 } else { &cx.s2 };
    let vp = b.vertices[v.ix()].point;
    let on_seam = |p: Vec3| {
        let s = nearest_on(se, p);
        (s, se.curve.eval(s))
    };
    // Into face k across the seam: the way edge k leaves the vertex.
    let into = cx.tangent(sn.ta);
    let side = |st: &St| {
        let (p, uv) = contact(st);
        let (s, at) = on_seam(p);
        let w = sup.normal(uv).cross(se.curve.deriv(s)).try_normalized()?;
        let w0 = sup.normal(sup.seed(vp)).cross(se.curve.deriv(if se.start == v { se.t0 } else { se.t1 }));
        Some((p - at).dot(w) * w.dot(w0).signum() * w0.dot(into).signum())
    };
    let inside = |t: f64, g: Option<&St>| cx.solve(t, g).and_then(|st| side(&st).filter(|&d| d > 0.0).map(|_| st));
    // Search from the vertex, as far as a few balls along the edge, for the side change.
    let r = (cx.size)(sn.ta);
    let speed = cx.d_at(sn.ta).length().max(1e-12);
    let dt = (cx.tb - cx.ta).signum() * 0.05 * r / speed;
    let at0 = inside(sn.ta, None);
    let (mut tin, mut tout, mut st_in) = match at0 {
        // Inside already: the crossing is before the vertex.
        Some(st) => {
            let mut prev = st;
            let mut found = None;
            for i in 1..=100 {
                let t = sn.ta - dt * i as f64;
                match inside(t, Some(&prev)) {
                    Some(x) => prev = x,
                    None => {
                        found = Some((prev.t, t, prev));
                        break;
                    }
                }
            }
            found?
        }
        None => {
            let mut found = None;
            let mut prev: Option<St> = None;
            for i in 1..=100 {
                let t = sn.ta + dt * i as f64;
                if let Some(x) = inside(t, prev.as_ref()) {
                    found = Some((t, t - dt, x));
                    break;
                }
                prev = cx.solve(t, prev.as_ref());
            }
            found?
        }
    };
    for _ in 0..80 {
        let t = 0.5 * (tin + tout);
        match inside(t, Some(&st_in)) {
            Some(x) => {
                tin = t;
                st_in = x;
            }
            None => tout = t,
        }
        if (tin - tout).abs() < 1e-14 * (1.0 + tin.abs()) {
            break;
        }
    }
    // Snap the contact onto the seam.
    let (_, at) = on_seam(contact(&st_in).0);
    if at.distance(contact(&st_in).0) > 1e-9 {
        return None;
    }
    let mut x = st_in;
    if first {
        x.p1 = at;
    } else {
        x.p2 = at;
    }
    // The same ball from the segment before: its edge point square to the centre. The
    // offset along the edge falls as the edge runs on: bracket it, then bisect.
    let cpv = &cxs[kp];
    let g = |t: f64| (x.c - cpv.q_at(t)).dot(cpv.d_at(t).normalized());
    let speed = cpv.d_at(sp.tb).length().max(1e-300);
    let up = (cpv.tb - cpv.ta).signum();
    let g0 = g(sp.tb) * up;
    // Toward the centre: forward along the chain when it is ahead.
    let way = if g0 > 0.0 { up } else { -up };
    let mut step = (g0.abs() / speed).max(1e-12 * (1.0 + sp.tb.abs()));
    let (mut near, mut far) = (sp.tb, sp.tb);
    let mut found = g0 == 0.0;
    for _ in 0..60 {
        if found {
            break;
        }
        far = sp.tb + way * step;
        if (g(far) * up > 0.0) != (g0 > 0.0) {
            found = true;
        } else {
            near = far;
            step *= 2.0;
        }
    }
    if !found {
        return None;
    }
    // Bisect: `near` keeps the sign at the vertex.
    for _ in 0..200 {
        let mid = 0.5 * (near + far);
        if (g(mid) * up > 0.0) == (g0 > 0.0) {
            near = mid;
        } else {
            far = mid;
        }
        if (far - near).abs() <= 4.0 * f64::EPSILON * (1.0 + mid.abs()) {
            break;
        }
    }
    let (lo, hi) = (near, far);
    let t = 0.5 * (lo + hi);
    // The ball touches the faces before at the same points, square to them (the faces on
    // the changing side are tangent along the line).
    let on = |sp: &Sup, p: Vec3| -> Option<Vec2> {
        let uv = past(|| sp.foot(p, sp.seed(p)))?;
        (sp.at(uv).distance(p) < 1e-9 && (x.c - p).cross(sp.normal(uv)).length() < 1e-7 * (1.0 + x.r)).then_some(uv)
    };
    let y = St { t, q: cpv.q_at(t), uv1: on(&cpv.s1, x.p1)?, uv2: on(&cpv.s2, x.p2)?, ..x };
    // As the segment's own solve finds it (its neighbours in the fit come from there).
    let y = match past(|| cpv.solve(t, Some(&y))) {
        Some(z) if z.c.distance(y.c) < 1e-7 && z.p1.distance(y.p1) < 1e-7 && z.p2.distance(y.p2) < 1e-7 => z,
        _ => y,
    };
    if (y.c - y.q).dot(cpv.tangent(t)).abs() > 1e-9 * (1.0 + x.r) {
        return None;
    }
    Some((St { q: vp, ..y }, St { q: vp, ..x }))
}

/// Whether the stations `p`, where `cp` ends, and `a`, where `ca` starts, are one but for what is
/// known of the edges there: a marched edge's direction at its end is good to a millionth or
/// so, and a section square to it lands as far off as that is long.
fn as_known(cp: &SegCx, p: &St, ca: &SegCx, a: &St) -> bool {
    let turn = cp.tangent(p.t).distance(ca.tangent(a.t));
    let off = 4.0 * (a.q.distance(p.q) + a.r.max((a.c - a.q).length()) * turn);
    turn < 1e-5 && [(a.c, p.c), (a.p1, p.p1), (a.p2, p.p2)].into_iter().all(|(x, y)| x.distance(y) <= off.min(2.0 * ploceus_geom::tol::LINEAR))
}

/// Where a chamfer runs on smoothly from segment `kp` into `k` but the face on one side changes
/// across a seam that leans away from the edge: its contact there, square to the edge, crosses
/// the seam past the vertex or before it. Between the two the edge is of one face and the
/// contact on the other: a segment of that piece of edge against the face across (as `phantom`,
/// all its topology is at the vertex). Whether it lies after the vertex, the station
/// on the seam, the segment, and that station as the segments either side see it.
fn turned_over(b: &Body, segs: &[Seg], cxs: &[SegCx], kp: usize, k: usize) -> Option<(bool, St, Seg, SegCx, (St, St))> {
    let (sp, sn) = (&segs[kp], &segs[k]);
    let first = sp.left != sn.left;
    if first == (sp.right != sn.right) || cxs[kp].vertex.is_some() || cxs[k].vertex.is_some() {
        return None;
    }
    if let (Some(p), Some(a)) = (cxs[kp].solve(sp.tb, None), cxs[k].solve(sn.ta, None))
        && (a.p1.distance(p.p1) <= fit_tol()
        && a.p2.distance(p.p2) <= fit_tol()
        || as_known(&cxs[kp], &p, &cxs[k], &a))
    {
        // One section from both sides: nothing turns, but where the two faces are patches of
        // one shape, each on a surface of its own (a body of revolution's side in several), and
        // the seam between them leans: the section ends off the seam, on one of them.
        let (f, g) = if first { (sp.left, sn.left) } else { (sp.right, sn.right) };
        let patches = !cxs[k].ball && f != g && off_seam(b, segs, cxs, kp, k, &a);
        if !patches {
            return None;
        }
    }
    let ed = &b.edges[sn.edge.ix()];
    let v = if sn.tb > sn.ta { ed.start } else { ed.end };
    let vp = b.vertices[v.ix()].point;
    let (fp, fnx) = if first { (sp.left, sn.left) } else { (sp.right, sn.right) };
    let seam = b.edges_at(v).iter().copied().find(|&o| {
        let fs = b.edge_faces(o);
        fs.contains(&fp) && fs.contains(&fnx)
    })?;
    let se = &b.edges[seam.ix()];
    let on_seam = |p: Vec3| {
        let s = nearest_on(se, p);
        (s, se.curve.eval(s))
    };
    // Along `k` from the vertex, then back along `kp`: the first whose contact starts off across
    // the seam, up to where it comes onto its own face.
    for after in [true, false] {
        let (own, other, seg) = if after { (&cxs[k], &cxs[kp], sn) } else { (&cxs[kp], &cxs[k], sp) };
        let (t0, far, way) = if after { (own.ta, own.tb, 1.0) } else { (own.tb, own.ta, -1.0) };
        let sup = |c: &SegCx| if first { c.s1.clone() } else { c.s2.clone() };
        let across = sup(other);
        let r = (own.size)(t0);
        let pcx = |ta: f64, tb: f64| SegCx {
            curve: own.curve.clone(),
            dir: own.dir,
            ta,
            tb,
            s1: if first { across.clone() } else { own.s1.clone() },
            s2: if first { own.s2.clone() } else { across.clone() },
            convex: own.convex,
            kind: own.kind,
            size: Box::new(move |_| r),
            hairs: own.hairs.clone(),
            vertex: Some(v),
            law: None,
            bends: Vec::new(),
            g2: own.g2,
            turns: [None, None],
            over: None,
            ball: own.ball,
        };
        let whole = pcx(own.ta, own.tb);
        let contact = |st: &St| if first { st.p1 } else { st.p2 };
        let into = own.tangent(t0) * way;
        let mine = sup(own);
        let w0 = mine.normal(mine.seed(vp)).cross(se.curve.deriv(if se.start == v { se.t0 } else { se.t1 }));
        // How far the contact of the segment across is past the seam, onto this one's face.
        let side = |st: &St| {
            let p = contact(st);
            let (s, at) = on_seam(p);
            let w = across.normal(across.seed(at)).cross(se.curve.deriv(s)).try_normalized()?;
            Some((p - at).dot(w) * w0.dot(into).signum())
        };
        let at = |t: f64, g: Option<&St>| past(|| whole.solve(t, g)).and_then(|st| Some((side(&st)?, st)));
        let Some((d0, st0)) = at(t0, None) else { continue };
        if d0 > 0.0 {
            continue;
        }
        let step = (far - t0).signum() * 0.05 * r / own.d_at(t0).length().max(1e-12);
        let (mut near, mut hit) = (st0, None);
        for i in 1..=100 {
            let t = t0 + step * i as f64;
            if (t - far) * step >= 0.0 {
                break;
            }
            let Some((d, st)) = at(t, Some(&near)) else { break };
            if d > 0.0 {
                hit = Some(t);
                break;
            }
            near = st;
        }
        let Some(mut hi) = hit else { continue };
        for _ in 0..80 {
            let t = 0.5 * (near.t + hi);
            if t == near.t || t == hi {
                break;
            }
            match at(t, Some(&near)) {
                Some((d, st)) if d <= 0.0 => near = st,
                _ => hi = t,
            }
        }
        let (_, p) = on_seam(contact(&near));
        let mut mine = past(|| own.solve(near.t, None))?;
        if p.distance(contact(&near)) > ploceus_geom::tol::LINEAR || p.distance(contact(&mine)) > 2.0 * ploceus_geom::tol::LINEAR {
            continue;
        }
        (near.q, mine.q) = (vp, vp);
        // (An earlier blend's seam is a fitted curve, a hair off its faces: each side is fitted to
        // its own contact, and the corner they share is on the seam.)
        let mut shared = if after { mine } else { near };
        *(if first { &mut shared.p1 } else { &mut shared.p2 }) = p;
        let (ta, tb) = if after { (own.ta, near.t) } else { (near.t, own.tb) };
        let (left, right) = if first { (if after { fp } else { fnx }, seg.right) } else { (seg.left, if after { fp } else { fnx }) };
        let on = if after { (near, mine) } else { (mine, near) };
        return Some((after, shared, Seg { edge: seg.edge, ta, tb, left, right }, pcx(ta, tb), on));
    }
    None
}

/// A contact that is off its face: on the left side or the right, the smooth edge it has
/// crossed, the face it is on.
type Off = (bool, EdgeId, FaceId);

/// A piece of a segment (see `seam_cuts`): its parameters, what its contact is on where that is
/// not its own face, and the station where it starts on a smooth edge (as `turned`).
struct Piece {
    ta: f64,
    tb: f64,
    off: Option<Off>,
    start: Option<(St, (St, St))>,
}

/// The pieces of segment `s` between the stations where its contact on one side crosses a
/// smooth edge of the face it rolls on there (the face next to it is tangent to it along that
/// edge), onto that face or back: one piece where it does not. `from`, `to`: the stations it is
/// fitted between where those are not at its ends (see `turned_over`). None where a contact is
/// off its face any other way, or both are.
fn seam_cuts(b: &Body, s: &Seg, cx: &SegCx, from: Option<St>, to: Option<St>) -> Option<Vec<Piece>> {
    let (ta, tb) = (from.map_or(s.ta, |x| x.t), to.map_or(s.tb, |x| x.t));
    if cx.turning() {
        return Some(vec![Piece { ta, tb, off: None, start: None }]);
    }
    let r = (cx.size)(ta);
    let n = ((cx.curve.length(ta.min(tb), ta.max(tb)) / (0.25 * r)).ceil() as usize).clamp(16, 1000);
    let mut sts: Vec<St> = Vec::with_capacity(n + 1);
    for i in 0..=n {
        let t = if i == n { tb } else { ta + (tb - ta) * i as f64 / n as f64 };
        let st = match (i, from, to) {
            (0, Some(x), _) => x,
            (_, _, Some(x)) if i == n => x,
            _ => past(|| cx.solve(t, sts.last()).or_else(|| cx.solve(t, None)))?,
        };
        sts.push(st);
    }
    let polys = [s.left, s.right].map(|f| {
        let sf = b.surface_of(f);
        (f, sf.clone(), FacePoly::new(&face_loops(b, f), sf))
    });
    let state = |st: &St| -> Option<Option<Off>> {
        let mut found = None;
        for (first, p) in [(true, st.p1), (false, st.p2)] {
            let (fa, sf, poly) = &polys[usize::from(!first)];
            // (On another piece of its face's own surface it rolls as on the face: see `check_fit`.)
            let fb = if first { s.right } else { s.left };
            if point_on_face(sf, poly, p, 1e-6) || just_on(b, *fa, sf, poly, p) || on_other_piece(b, *fa, fb, p) {
                continue;
            }
            // Over which smooth edge of the face, onto which face (the nearest such edge).
            let over = b
                .edges_of_face(*fa)
                .into_iter()
                .filter_map(|e| {
                    let fs = b.edge_faces(e);
                    if fs.len() != 2 || !fs.contains(fa) || fs.contains(&fb) || !crate::blend::edge_is_smooth(b, e) {
                        return None;
                    }
                    let g = if fs[0] == *fa { fs[1] } else { fs[0] };
                    let sg = b.surface_of(g);
                    let pg = FacePoly::new(&face_loops(b, g), sg);
                    let oe = &b.edges[e.ix()];
                    (g != *fa && (point_on_face(sg, &pg, p, 1e-6) || just_on(b, g, sg, &pg, p))).then(|| (oe.curve.eval(nearest_on(oe, p)).distance(p), e, g))
                })
                .min_by(|x, y| x.0.total_cmp(&y.0))?;
            if found.is_some() {
                return None;
            }
            found = Some((first, over.1, over.2));
        }
        Some(found)
    };
    // How far the contact is inside its own face from the smooth edge (the face is on the left
    // of its edges, seen from outside).
    let side = |(first, seam, _): Off, st: &St| -> Option<f64> {
        let (f, sup, p, uv) = if first { (s.left, &cx.s1, st.p1, st.uv1) } else { (s.right, &cx.s2, st.p2, st.uv2) };
        let se = &b.edges[seam.ix()];
        let fwd = b.coedges.iter().find(|c| c.edge == seam && b.loops[c.loop_.ix()].face == f)?.forward;
        let x = nearest_on(se, p);
        let w = sup.normal(uv).cross(se.curve.deriv(x) * if fwd { 1.0 } else { -1.0 }).try_normalized()?;
        Some((p - se.curve.eval(x)).dot(w))
    };
    let mut states: Vec<Option<Off>> = vec![None; n + 1];
    for i in 1..n {
        states[i] = state(&sts[i])?;
    }
    // (The ends lie on their faces' own edges, or a little past them where the next face is
    // not square to the edge: across only where they are past a smooth edge; never where the
    // segment starts on one already.)
    for (i, beside, given) in [(0, 1, from.is_some()), (n, n - 1, to.is_some())] {
        if !given
            && let Some(off) = states[beside].or_else(|| state(&sts[i]).flatten())
            && side(off, &sts[i]).is_some_and(|d| d <= 0.0)
        {
            states[i] = Some(off);
        }
    }
    let mut pieces = vec![Piece { ta, tb, off: states[0], start: None }];
    for i in 0..n {
        let (off, leaving) = match (states[i], states[i + 1]) {
            (x, y) if x == y => continue,
            (None, Some(o)) => (o, true),
            (Some(o), None) => (o, false),
            _ => return None,
        };
        // The last station on the face before the smooth edge.
        let (mut near, mut far) = if leaving { (sts[i], sts[i + 1].t) } else { (sts[i + 1], sts[i].t) };
        if !side(off, &near).is_some_and(|d| d > 0.0) {
            return None;
        }
        for _ in 0..100 {
            let t = 0.5 * (near.t + far);
            if t == near.t || t == far {
                break;
            }
            match past(|| cx.solve(t, Some(&near))).and_then(|st| Some((side(off, &st)?, st))) {
                Some((d, st)) if d > 0.0 => near = st,
                _ => far = t,
            }
        }
        let (first, seam, g) = off;
        let se = &b.edges[seam.ix()];
        let contact = |st: &St| if first { (st.p1, st.uv1) } else { (st.p2, st.uv2) };
        let (at, uv) = contact(&near);
        let p = se.curve.eval(nearest_on(se, at));
        if p.distance(at) > ploceus_geom::tol::LINEAR {
            return None;
        }
        // The same station from the face across, tangent to this one there.
        let (own, across) = (if first { &cx.s1 } else { &cx.s2 }, Sup::new(b, g));
        let seed = across.seed(p);
        if across.normal(seed).dot(own.normal(uv)) < 1.0 - 1e-6 {
            return None;
        }
        let acx = cx.piece(ta, tb, [true, true], r, Some((Over { first, face: if first { s.left } else { s.right }, own: own.clone(), seam }, across)));
        let mut guess = near;
        *(if first { &mut guess.uv1 } else { &mut guess.uv2 }) = seed;
        let other = past(|| acx.solve(near.t, Some(&guess)))?;
        if contact(&other).0.distance(p) > 2.0 * ploceus_geom::tol::LINEAR || other.c.distance(near.c) > 2.0 * ploceus_geom::tol::LINEAR {
            return None;
        }
        let mut shared = near;
        *(if first { &mut shared.p1 } else { &mut shared.p2 }) = p;
        pieces.last_mut().unwrap().tb = near.t;
        pieces.push(Piece { ta: near.t, tb, off: states[i + 1], start: Some((shared, if leaving { (near, other) } else { (other, near) })) });
    }
    // (Not a piece too short to have faces of its own.)
    pieces.iter().all(|p| pieces.len() == 1 || cx.curve.length(p.ta.min(p.tb), p.ta.max(p.tb)) > 1e-4).then_some(pieces)
}

/// The segments, their first parameters, what they roll on and the stations at their joints.
type Cut = (Vec<Seg>, Vec<(f64, f64)>, Vec<SegCx>, Vec<Option<(St, (St, St))>>);

/// Where the contact of a blend leaves the face it rolls on over a smooth edge of that face, in
/// the middle of an edge, and comes back (the rim of a hole drilled beside the line between two
/// patches of a body's side): the edge is cut where the contact is on that smooth edge, into
/// pieces that roll on its own face and pieces that roll on the face across. As `turned_over`,
/// but the joints have no vertex of the part, and a piece across keeps its piece of the edge:
/// see `build_tool_with` for its faces. A run of pieces across may pass a joint of the chain (a
/// closed edge's two halves), and may start or end at one where the smooth edge itself meets
/// the chain, the edge's own face past it being the one across (the smooth edge leans away
/// from the chain there). None where nothing crosses so, or more does than this: two smooth
/// edges one after the other, both sides at once, a chain's end across. For a size that does
/// not vary.
fn over_seams(b: &Body, segs: &[Seg], orig: &[(f64, f64)], cxs: Vec<SegCx>, turned: &[Option<(St, (St, St))>], closed: bool) -> Option<Cut> {
    let m = segs.len();
    let (mut nsegs, mut norig, mut ncxs, mut nturned): Cut = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    // Whether each joint is one made here.
    let mut made: Vec<bool> = Vec::new();
    for (k, cx) in cxs.into_iter().enumerate() {
        let s = &segs[k];
        nturned.push(turned[k]);
        made.push(false);
        let pieces = if cx.vertex.is_some() { Vec::new() } else { seam_cuts(b, s, &cx, turned[k].map(|x| x.1.1), turned[k + 1].map(|x| x.1.0))? };
        if pieces.len() <= 1 && pieces.iter().all(|p| p.off.is_none()) {
            nsegs.push(s.clone());
            norig.push(orig[k]);
            ncxs.push(cx);
            continue;
        }
        let r = (cx.size)(s.ta);
        let n = pieces.len();
        for (i, p) in pieces.into_iter().enumerate() {
            if i > 0 {
                nturned.push(p.start);
                made.push(true);
            }
            let ends = [i == 0, i + 1 == n];
            let (left, right) = match p.off {
                Some((true, _, g)) => (g, s.right),
                Some((false, _, g)) => (s.left, g),
                None => (s.left, s.right),
            };
            nsegs.push(Seg { edge: s.edge, ta: if ends[0] { s.ta } else { p.ta }, tb: if ends[1] { s.tb } else { p.tb }, left, right });
            norig.push((if ends[0] { orig[k].0 } else { p.ta }, if ends[1] { orig[k].1 } else { p.tb }));
            let over = p.off.map(|(first, seam, g)| (Over { first, face: if first { s.left } else { s.right }, own: if first { cx.s1.clone() } else { cx.s2.clone() }, seam }, Sup::new(b, g)));
            ncxs.push(cx.piece(if ends[0] { cx.ta } else { p.ta }, if ends[1] { cx.tb } else { p.tb }, ends, r, over));
        }
    }
    nturned.push(turned[m]);
    made.push(false);
    let n = nsegs.len();
    let over = |k: usize| ncxs[k].over.as_ref();
    if !made.iter().any(|&x| x) || (!closed && (over(0).is_some() || over(n - 1).is_some())) {
        return None;
    }
    // A piece across starts and ends where its contact is on the smooth edge, or runs on across
    // that edge into the next piece, or stops at a vertex the smooth edge starts from, past
    // which the edge's own face is the one across.
    for j in usize::from(!closed)..n {
        let kp = (j + n - 1) % n;
        let across = |k: usize, first: bool| if first { nsegs[k].left } else { nsegs[k].right };
        let fine = match (over(kp), over(j)) {
            (None, None) => true,
            (Some(a), Some(z)) => !made[j] && nturned[j].is_none() && a.first == z.first && a.seam == z.seam && a.face == z.face && across(kp, a.first) == across(j, a.first),
            (Some(o), None) | (None, Some(o)) => {
                made[j] || {
                    let se = &b.edges[o.seam.ix()];
                    let q = ncxs[j].q_at(nsegs[j].ta);
                    nturned[j].is_none()
                        && ncxs[kp].vertex.is_none()
                        && ncxs[j].vertex.is_none()
                        && across(kp, o.first) == across(j, o.first)
                        && [se.t0, se.t1].iter().any(|&x| se.curve.eval(x).distance(q) <= ploceus_geom::tol::LINEAR)
                }
            }
        };
        if !fine {
            return None;
        }
    }
    Some((nsegs, norig, ncxs, nturned))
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
    if !cx.ball {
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

/// Whether `p` is on face `f` after all, where the sampled outline (its chords cut a curved
/// edge short) says it is not: by the outline's own curves, or on one of its edges.
fn just_on(b: &Body, f: FaceId, sf: &Surface, poly: &FacePoly, p: Vec3) -> bool {
    let uv = poly.unwrap_u(sf, sf.project(p));
    if sf.eval(uv.x, uv.y).distance(p) > 1e-6 {
        return false;
    }
    crate::uvpoly::loops_contain(&face_loops(b, f), uv) == Some(true)
        || b.edges_of_face(f).into_iter().any(|e| {
            let e = &b.edges[e.ix()];
            e.curve.eval(nearest_on(e, p)).distance(p) <= 1e-6
        })
}

/// Whether `p`, off face `f`, is on another piece of `f`'s own surface: a face of that surface
/// reached from `f` over smooth edges (not onto `other`, the face across the blended edge).
fn on_other_piece(b: &Body, f: FaceId, other: FaceId, p: Vec3) -> bool {
    let sf = b.surface_of(f);
    let mut seen = vec![f];
    let mut i = 0;
    while i < seen.len() && seen.len() < 16 {
        let at = seen[i];
        i += 1;
        for e in b.edges_of_face(at) {
            let fs = b.edge_faces(e);
            if fs.len() != 2 || !crate::blend::edge_is_smooth(b, e) {
                continue;
            }
            let g = if fs[0] == at { fs[1] } else { fs[0] };
            if g == other || seen.contains(&g) || !b.surface_of(g).same_domain(sf, ploceus_geom::tol::LINEAR) {
                continue;
            }
            let sg = b.surface_of(g);
            let poly = FacePoly::new(&face_loops(b, g), sg);
            if point_on_face(sg, &poly, p, 1e-6) || just_on(b, g, sg, &poly, p) {
                return true;
            }
            seen.push(g);
        }
    }
    false
}

/// The radius of the tightest bend of an edge between two of its parameters, and where that is: of
/// those that turn towards one of the faces beside it, as the blend's own edge there does inside
/// them. (Round the outside of a notch a ball of any size rolls.)
fn tightest(cx: &SegCx, ta: f64, tb: f64) -> Option<(f64, Vec3)> {
    const N: usize = 2000;
    let c = &cx.curve;
    let least = |ta: f64, tb: f64, n: usize| {
        let at = |k: usize| ta + (tb - ta) * k as f64 / n as f64;
        // The circle through three points in a row, at each of the points between.
        let mut bends: Vec<(f64, Vec3, Vec3, f64)> = (1..n)
            .filter_map(|k| {
                let (a, m, b) = (c.eval(at(k - 1)), c.eval(at(k)), c.eval(at(k + 1)));
                let area = (m - a).cross(b - a).length();
                (area > 1e-12 * a.distance(b)).then(|| (0.5 * m.distance(a) * b.distance(m) * a.distance(b) / area, m, (a + b) * 0.5 - m, at(k)))
            })
            .collect();
        bends.sort_by(|x, y| x.0.total_cmp(&y.0));
        bends.into_iter().find_map(|(r, m, to, t)| {
            let (to, tn) = (to.try_normalized()?, cx.tangent(t));
            let [n1, n2] = [&cx.s1, &cx.s2].map(|s| {
                let g = s.seed(m);
                s.normal(s.foot(m, g).unwrap_or(g))
            });
            let into = to.dot(n1.cross(tn)).max(to.dot(n2.cross(-tn)));
            (into > 0.5).then_some((r, m, t))
        })
    };
    let (_, _, t) = least(ta, tb, N)?;
    // (Points that far apart cut the bend short: again, close to it. Not much closer together, or
    // how well a traced edge is known shows as a bend.)
    let near = 2.0 * (tb - ta) / N as f64;
    let within = |t: f64| t.clamp(ta.min(tb), ta.max(tb));
    least(within(t - near), within(t + near), 40).map(|(r, p, _)| (r, p))
}

/// Does the cross-section fit on its faces? Its contact points must lie on them (with `pieces`
/// on the very face; without, on any piece of its surface: see `on_other_piece`). `buried`: the
/// chain's ends that run on into what covers the edge there (`carry::sunk`).
fn check_fit(b: &Body, segs: &[Seg], orig: &[(f64, f64)], fits: &[Fitted], kind: BlendKind, buried: [bool; 2], pieces: Option<&std::cell::Cell<bool>>) -> Result<(), KernelError> {
    let chain: Vec<EdgeId> = segs.iter().map(|s| s.edge).collect();
    for (j, ((s, f), &(oa, ob))) in segs.iter().zip(fits).zip(orig).enumerate() {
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
        // Where the edge bends tighter than the size the blend's own edge runs backwards: the
        // blend would fold over itself there.
        for w in f.sts.windows(2) {
            let along = w[1].q - w[0].q;
            if w[0].t.min(w[1].t) < lo || w[0].t.max(w[1].t) > hi || along.length() < 1e-6 {
                continue;
            }
            for (x, y) in [(w[0].p1, w[1].p1), (w[0].p2, w[1].p2)] {
                if (y - x).dot(along) < -1e-9 * along.length() {
                    return Err(KernelError::new(format!(
                        "a {} of {} mm does not fit on the edge between {} and {}: the edge bends tighter than that near {}",
                        kind_name(kind),
                        short(w[0].r),
                        b.faces[s.left.ix()].tag,
                        b.faces[s.right.ix()].tag,
                        show(w[0].q)
                    )).at_stage(crate::FaultOp::of_blend(kind), crate::Stage::BlendTrace, crate::FaultKind::TooTight)
                    .face(b, s.left, "one")
                    .face(b, s.right, "other")
                    .num("size", w[0].r)
                    .place(w[0].q)
                    .hint(format!("use a smaller {}, or widen the bend", kind_name(kind))));
                }
            }
        }
        let widest = f.sts.iter().map(|x| x.p1.distance(x.q).max(x.p2.distance(x.q))).fold(0.0, f64::max);
        let ends = [b.edges[s.edge.ix()].start, b.edges[s.edge.ix()].end].map(|v| (b.vertices[v.ix()].point, crate::blend::tapers(b, s.edge, v, widest)));
        // A chain end buried in what covers the edge there: how far from it each face is cut short.
        let sunk = [(buried[0] && j == 0, oa), (buried[1] && j + 1 == segs.len(), ob)].map(|(there, t)| {
            let ed = &b.edges[s.edge.ix()];
            let v = if (t - ed.t0).abs() < (t - ed.t1).abs() { ed.start } else { ed.end };
            let far = |g: FaceId| if there { crate::carry::sinks_along(b, s.edge, v, g, widest, &chain) } else { None };
            (b.vertices[v.ix()].point, [far(s.left), far(s.right)])
        });
        for (i, st) in f.sts.iter().enumerate() {
            // The ends may sit on the face's edge, a little past it where the next face is
            // not square to the edge: only check inside.
            // Past a corner the chain runs on into the next blend: nothing to check there.
            if i == 0 || i == n - 1 || st.t <= lo || st.t >= hi {
                continue;
            }
            for (k, p) in [st.p1, st.p2].into_iter().enumerate() {
                let (sf, poly) = &polys[k];
                if !point_on_face(sf, poly, p, 1e-6) && !just_on(b, if k == 0 { s.left } else { s.right }, sf, poly, p) {
                    let (fa, fb) = if k == 0 { (s.left, s.right) } else { (s.right, s.left) };
                    // Past a smooth edge of the face onto the face it runs on into (a ball's
                    // two halves): the blend would have to roll across it, which it does not
                    // yet; a smaller size only helps if it keeps clear of that edge.
                    let across = b.edges_of_face(fa).into_iter().find_map(|e| {
                        let fs = b.edge_faces(e);
                        if fs.len() != 2 || !fs.contains(&fa) || fs.contains(&fb) || !crate::blend::edge_is_smooth(b, e) {
                            return None;
                        }
                        let g = if fs[0] == fa { fs[1] } else { fs[0] };
                        on_face(b, g, p, 1e-6).then_some(g)
                    });
                    // Onto another piece of the face's own surface (a closed face cut along its
                    // seam, a round in two halves): the ball rolls on as on one face, and the
                    // tool's face there lies on both pieces. (Taken so only where the blend is
                    // not built otherwise: `pieces` is told of it, see `build_tool`.)
                    if on_other_piece(b, fa, fb, p) {
                        match pieces {
                            None => continue,
                            Some(seen) => seen.set(true),
                        }
                    }
                    if let Some(g) = across {
                        let (ta, tg) = (b.faces[fa.ix()].tag.to_string(), b.faces[g.ix()].tag.to_string());
                        let seam = if ta == tg { format!("the smooth edge between the pieces of {ta}") } else { format!("the smooth edge between {ta} and {tg}") };
                        return Err(KernelError::new(format!(
                            "a {} along the edge between {} and {} is not built yet where it would roll across {seam}, near {}",
                            kind_name(kind),
                            b.faces[fa.ix()].tag,
                            b.faces[fb.ix()].tag,
                            show(p)
                        )).at_stage(crate::FaultOp::of_blend(kind), crate::Stage::BlendTrace, crate::FaultKind::NotBuilt)
                        .face(b, fa, "rolls on")
                        .face(b, fb, "other")
                        .face(b, g, "across")
                        .place(p)
                        .hint("a smaller size does not help where the crease itself crosses that edge; leave this edge sharp, or blend a shape whose face the crease stays on (a cylinder standing out of the body blends round its foot)"));
                    }
                    // Under what covers the edge's end, where the blend is buried with it.
                    if sunk.iter().any(|(v, far)| far[k].is_some_and(|far| v.distance(st.q) < far)) && crate::blend_end::inside(b, p) {
                        continue;
                    }
                    // (Nor where that face only rises from the end, beside the one the blend ends on.)
                    if crate::blend::runs_out() || ends.iter().any(|(v, x)| x.is_some_and(|(f, far)| f == fa && v.distance(st.q) < far)) || crate::blend::cut_off(b, s.edge, kind, st.r, p) {
                        continue;
                    }
                    return Err(KernelError::new(format!(
                        "a {} of {} mm does not fit on the edge between {} and {}: it would reach past the edge of {} near {}",
                        kind_name(kind),
                        short(st.r),
                        b.faces[fa.ix()].tag,
                        b.faces[fb.ix()].tag,
                        b.faces[fa.ix()].tag,
                        show(p)
                    )).at_stage(crate::FaultOp::of_blend(kind), crate::Stage::BlendTrace, crate::FaultKind::ReachesPast)
                    .face(b, fa, "narrow")
                    .face(b, fb, "other")
                    .num("size", st.r)
                    .place(p)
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
                        Some(Surface::Cone { frame: Frame::new(o + ax * h1, ax, x), radius: r1, half_angle: ((r2 - r1) / (h2 - h1)).datan() })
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
            let mut ang = l.y.datan2(l.x);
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
            let phi = a.normalized().dot(b.normalized()).clamp(-1.0, 1.0).dacos();
            Some((Curve::Circle { frame: Frame::new(st.c, z, a), radius: st.r }, 0.0, phi))
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn build_tool(b: &Body, segs: &[Seg], orig: &[(f64, f64)], ran_on: [bool; 2], fade: [bool; 2], buried: [bool; 2], cxs: &[SegCx], closed: bool, kind: BlendKind, constant: bool, feature: &str, turned: &[Option<(St, (St, St))>]) -> Result<Tool, KernelError> {
    // Whether a contact left its face for another piece of the face's own surface.
    let piece = std::cell::Cell::new(false);
    // Straight stretches exact beside fitted ones; or, where the two do not meet to the last digit,
    // the whole chain fitted.
    let with = |seams: bool, strict: bool| {
        let made = |mixed: bool| build_tool_with(b, segs, orig, ran_on, fade, buried, cxs, closed, kind, constant, feature, turned, seams, strict.then_some(&piece), mixed);
        made(true).or_else(|e| if e.is(crate::FaultKind::Other) { made(false) } else { Err(e) })
    };
    let e = match with(false, true) {
        Err(e) => e,
        r => return r,
    };
    // Where the ball leaves a face over a smooth edge that leans away from the vertex: joined
    // where it crosses that edge instead. Onto another piece of the face's own surface it
    // rolls on as on one face (a face narrower than the blend, a round cut in two along the
    // way), there and where only that was in the way.
    let again = if cxs[0].ball {
        with(true, false)
    } else if piece.get() {
        with(false, false)
    } else {
        return Err(e);
    };
    // (Where the pieces were in the way, what stops it now is why it is not built.)
    again.map_err(|x| if piece.get() { x } else { e })
}

#[allow(clippy::too_many_arguments)]
fn build_tool_with(b: &Body, segs: &[Seg], orig: &[(f64, f64)], ran_on: [bool; 2], fade: [bool; 2], buried: [bool; 2], cxs: &[SegCx], closed: bool, kind: BlendKind, constant: bool, feature: &str, turned: &[Option<(St, (St, St))>], seams: bool, pieces: Option<&std::cell::Cell<bool>>, mixed: bool) -> Result<Tool, KernelError> {
    let m = segs.len();
    let name = |f: FaceId| b.faces[f.ix()].tag.to_string();
    // (Which size would fit: no ball rolls round a bend tighter than itself.)
    let bend = |k: usize| {
        let s = &segs[k];
        let size = (cxs[k].size)(0.5 * (s.ta + s.tb));
        let (r, p) = tightest(&cxs[k], s.ta, s.tb).filter(|x| x.0 < size)?;
        let said = format!(
            "a {} of {} mm does not fit on the edge between {} and {}: the edge bends to a radius of {} mm at {}",
            kind_name(kind),
            short(size),
            name(s.left),
            name(s.right),
            short(r),
            show(p)
        );
        let e = KernelError::new(said)
            .at_stage(crate::FaultOp::of_blend(kind), crate::Stage::BlendTrace, crate::FaultKind::TooTight)
            .face(b, s.left, "one")
            .face(b, s.right, "other")
            .num("size", size)
            .num("largest", r)
            .place(p)
            .hint(format!("use a {} of just under {} mm, or widen the bend", kind_name(kind), short(r)));
        Some(e)
    };
    let nofit = |k: usize, why: String| {
        if (why.starts_with("no ball fits") || why.contains("too many cross-sections"))
            && let Some(e) = bend(k)
        {
            return e;
        }
        let s = &segs[k];
        let size = (cxs[k].size)(0.5 * (s.ta + s.tb));
        KernelError::new(format!("a {} of {} mm does not fit on the edge between {} and {}: {why}", kind_name(kind), short(size), name(s.left), name(s.right)))
            .at_stage(crate::FaultOp::of_blend(kind), crate::Stage::BlendTrace, crate::FaultKind::Other)
            .num("size", size)
            .hint(format!("use a smaller {}", kind_name(kind)))
    };
    // What the pieces before joint j and after it are across a smooth edge of (see `over_seams`).
    let over_at = |j: usize| {
        let before = if closed || j > 0 { cxs[(j + m - 1) % m].over.as_ref() } else { None };
        let after = if closed || j < m { cxs[j % m].over.as_ref() } else { None };
        (before, after)
    };
    // Joint stations: shared by the segments either side. `jt[j]`: where the ball crosses
    // the line between two faces away from the joint's vertex, the station as the segment
    // before and the segment after see it (on their edges' parameters).
    let mut joints: Vec<St> = Vec::new();
    let mut jt: Vec<Option<(St, St)>> = vec![None; m + 1];
    // Where the two are the same but for how well the edges' own directions are known there.
    let mut ends: Vec<Option<(St, St)>> = vec![None; m + 1];
    // The last true station short of the chain's start and of its end, where the edge fades out
    // there (`fade_end`): the joint is then the vertex itself.
    let mut faded: [Option<St>; 2] = [None, None];
    // The vertex at joint j (a chain's end, or where two segments meet), and its point.
    let vertex_at = |j: usize| -> VertexId {
        let k = j.min(m - 1);
        if let Some(v) = cxs[k].vertex {
            return v;
        }
        if j > 0 && j < m && let Some(v) = cxs[j - 1].vertex {
            return v;
        }
        let s = &segs[k];
        let ed = &b.edges[s.edge.ix()];
        if (s.tb > s.ta) == (j == m || (j > k)) { ed.end } else { ed.start }
    };
    // A chain's end: the edge's parameter there, and the point (past the vertex where it runs
    // on). Where it stops at the edge's own vertex, that is where the vertex is along the
    // curve: an edge's range may end a hair past its vertex (one a boolean marched does), and
    // the faces the cap lies on, with the edges the tool takes from them, meet at the vertex.
    let end_at = |j: usize| -> (f64, Vec3) {
        let k = j.min(m - 1);
        let t = if j == 0 { segs[0].ta } else { segs[k].tb };
        if let Some(v) = cxs[k].vertex {
            return (t, b.vertices[v.ix()].point);
        }
        let ed = &b.edges[segs[k].edge.ix()];
        let p = ed.curve.eval(t);
        let v = if t == ed.t0 { ed.start } else { ed.end };
        if ran_on[usize::from(j != 0)] || ed.start == ed.end || (t != ed.t0 && t != ed.t1) || cxs[k].turns[usize::from(j != 0)].is_some() {
            return (t, p);
        }
        let vx = &b.vertices[v.ix()];
        let d = ed.curve.deriv(t);
        if d.dot(d) < 1e-300 || vx.point.distance(p) > ed.tol.max(vx.tol) {
            return (t, p);
        }
        // (On the curve still: the vertex may lie beside it, off the faces. And only past what
        // the tool takes for the part's own edge as it is, below.)
        let dt = (vx.point - p).dot(d) / d.dot(d);
        if dt.abs() * d.length() < 1e-9 {
            return (t, p);
        }
        (t + dt, ed.curve.eval(t + dt))
    };
    for j in 0..=m {
        if closed && j == m {
            joints.push(joints[0]);
            jt[m] = jt[0];
            ends[m] = ends[0];
            continue;
        }
        let interior = closed || (j > 0 && j < m);
        if let Some((st, on)) = turned[j] {
            jt[j] = Some(on);
            joints.push(st);
            continue;
        }
        // An end where the edge fades out: the vertex itself, the blend shrunk to a point.
        if !interior && fade[usize::from(j == m)] {
            let (k, t, far) = if j == 0 { (0, segs[0].ta, segs[0].tb) } else { (m - 1, segs[m - 1].tb, segs[m - 1].ta) };
            if let Some((point, near)) = fade_end(&cxs[k], t, far, end_at(j).1) {
                faded[usize::from(j == m)] = Some(near);
                joints.push(point);
                continue;
            }
        }
        let st = if !interior && j == 0 {
            let (t, p) = end_at(0);
            cap_station(&cxs[0], t, p, None)
        } else if !interior {
            // (From the ball at the other end; or afresh, where that is far off along a curve.)
            let (t, p) = end_at(m);
            let from = if m == 1 { faded[0].as_ref().or(joints.last()) } else { joints.last() };
            cap_station(&cxs[m - 1], t, p, from).or_else(|| cap_station(&cxs[m - 1], t, p, None))
        } else {
            let k = j % m; // start of segment k
            let kp = (k + m - 1) % m;
            let a = cxs[k].solve(segs[k].ta, None);
            let p = cxs[kp].solve(segs[kp].tb, None);
            // (The way a fitted edge runs at its end is known to a few times the fit.)
            let near = if seams { 5.0 * fit_tol() } else { fit_tol() };
            // (Where a crease turns back it is two halves whose heights at the turn are a
            // root of nearly nothing, so their ends come out a hair apart, and the balls
            // with them.)
            let near = match (&a, &p) {
                (Some(a), Some(p)) if a.q.distance(p.q) <= ploceus_geom::tol::LINEAR => near.max(4.0 * a.q.distance(p.q)),
                _ => near,
            };
            let same = |a: &St, p: &St| a.c.distance(p.c) <= near && a.p1.distance(p.p1) <= near && a.p2.distance(p.p2) <= near;
            match (a, p) {
                (Some(a), Some(p)) if same(&a, &p) || as_known(&cxs[kp], &p, &cxs[k], &a) => {
                    // Between two pieces of one smooth surface the ball is the same on both,
                    // but where their seam leans away from the edge it touches it elsewhere.
                    let off = seams && off_seam(b, segs, cxs, kp, k, &a);
                    let cr = if off { crossing(b, segs, cxs, kp, k) } else { None };
                    if let Some((before, after)) = cr {
                        jt[j] = Some((before, after));
                        Some(after)
                    } else {
                        if !same(&a, &p) {
                            ends[j] = Some((p, a));
                        }
                        Some(a)
                    }
                }
                (a, p) => {
                    // The faces on one side change across a line that leans away from the
                    // edge: the ball crosses it before or after the vertex.
                    if let Some((before, after)) = crossing(b, segs, cxs, kp, k) {
                        jt[j] = Some((before, after));
                        Some(after)
                    } else if let (Some(a), Some(_)) = (a, p) {
                        return Err(KernelError::new(format!(
                            "a {} running on smoothly from the edge between {} and {} to the edge between {} and {} is not built yet: the faces curve differently where they meet, near {}",
                            kind_name(kind),
                            name(segs[kp].left),
                            name(segs[kp].right),
                            name(segs[k].left),
                            name(segs[k].right),
                            show(a.q)
                        )).at_stage(crate::FaultOp::of_blend(kind), crate::Stage::BlendTrace, crate::FaultKind::NotBuilt)
                        .face(b, segs[kp].left, "side")
                        .face(b, segs[kp].right, "side")
                        .face(b, segs[k].left, "side")
                        .face(b, segs[k].right, "side")
                        .place(a.q)
                        .hint(if kind == BlendKind::Chamfer {
                            "a fillet runs on across here; or chamfer these edges in separate features, or leave one of them sharp"
                        } else {
                            "round these edges in separate fillets, or leave one of them sharp"
                        }));
                    } else {
                        None
                    }
                }
            }
        };
        let Some(st) = st else {
            let k = j.min(m - 1);
            let t = if j < m { segs[j].ta } else { segs[m - 1].tb };
            let at = cxs[k].q_at(t);
            // A ball that touches a spline face only past its edge: it would touch the next
            // face over instead, before the edge itself turns the corner.
            if past(|| cxs[k].solve(t, None)).is_some() {
                return Err(KernelError::new(format!(
                    "a {} along the edge between {} and {} is not built yet: near {} the {} would touch the face next to one of these before the edge reaches it (the line between those faces leans away from the edge)",
                    kind_name(kind),
                    name(segs[k].left),
                    name(segs[k].right),
                    show(at),
                    if kind == BlendKind::Fillet { "ball" } else { "chamfer" }
                )).at_stage(crate::FaultOp::of_blend(kind), crate::Stage::BlendTrace, crate::FaultKind::LeansAway)
                .face(b, segs[k].left, "side")
                .face(b, segs[k].right, "side")
                .place(at)
                .hint("round the whole outline in one fillet rather than part of it; for a loft through three or more outlines use `ruled: true`; or leave these edges sharp"));
            }
            return Err(nofit(k, format!("no ball of that size touches both faces near {}", show(at))).place(at));
        };
        joints.push(st);
    }
    let jx = |j: usize| if closed { j % m } else { j };
    // Exact surfaces where a stretch has them, between joints at its own edge's ends; else fitted
    // splines. (One round corner that no torus fits, where a sloping top meets it, leaves the
    // straight sides beside it cylinders.)
    struct ExactSeg {
        surf: Surface,
        c1: (Curve, f64, f64),
        c2: (Curve, f64, f64),
    }
    let mut exact: Vec<Option<ExactSeg>> = if constant && !cxs.iter().any(|c| c.g2) {
        (0..m)
            .map(|k| {
                // (Along a straight edge the ball may cross to the next face anywhere: the same
                // cylinder up to there.)
                let whole = matches!(cxs[k].curve, Curve::Line { .. }) || [k, k + 1, jx(k + 1)].iter().all(|&j| jt[j].is_none());
                if !whole || k == 0 && faded[0].is_some() || k == m - 1 && faded[1].is_some() {
                    return None;
                }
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
            .collect()
    } else {
        (0..m).map(|_| None).collect()
    };
    if (0..=m).any(|j| joint_curve(&joints[j], kind).is_none()) || (!mixed || cxs.iter().any(|c| c.vertex.is_some())) && exact.iter().any(|x| x.is_none()) {
        exact.iter_mut().for_each(|x| *x = None);
    }
    // Beside a fitted stretch, only where both see their joint alike: else its cross-section, the
    // fitted one's, is not quite on the exact surface.
    if exact.iter().any(|x| x.is_none()) {
        for k in 0..m {
            if [k, k + 1, jx(k + 1)].iter().any(|&j| ends[j].is_some()) {
                exact[k] = None;
            }
        }
    }
    let exact = exact;
    // Fit each segment between its joints (an exact blend only needs stations to check).
    let mut fits = Vec::new();
    for k in 0..m {
        let (a, z) = (joints[k], joints[k + 1]);
        // A joint's t is in its own segment's parameter; at a shared vertex re-express it.
        let a = if let Some((_, x)) = jt[k].or(ends[k]) { x } else { St { t: if k == 0 && !closed { a.t } else { segs[k].ta }, ..a } };
        let z = if let Some((x, _)) = jt[k + 1].or(ends[k + 1]) { x } else { St { t: if k == m - 1 && !closed { z.t } else { segs[k].tb }, ..z } };
        // (Up to the last true station short of an end that fades out.)
        let (from, to) = (faded[0].filter(|_| k == 0), faded[1].filter(|_| k == m - 1));
        let (a, z) = (from.unwrap_or(a), to.unwrap_or(z));
        // Differences stay on the edge, or between the crossings where the ball crosses
        // from face to face away from the vertices.
        let lo = if jt[k].is_some() || from.is_some() { a.t } else { segs[k].ta };
        let hi = if jt[k + 1].is_some() || to.is_some() { z.t } else { segs[k].tb };
        let f = if exact[k].is_some() {
            stations(&cxs[k], a, z).map_err(|w| nofit(k, w))?
        } else if jt[k].is_some() || jt[k + 1].is_some() {
            // Contacts run up to the line between two faces, on it at the ends.
            past(|| fit(&cxs[k], k, a, z, lo, hi)).map_err(|w| nofit(k, w))?
        } else {
            fit(&cxs[k], k, a, z, lo, hi).map_err(|w| nofit(k, w))?
        };
        let mut f = f;
        for (at_start, on) in [(true, from.is_some()), (false, to.is_some())] {
            let point = joints[if at_start { 0 } else { m }];
            if on && !run_to_point(&cxs[k], k, &mut f, point, at_start) {
                return Err(nofit(k, format!("no ball of that size touches both faces near {}", show(point.q))).place(point.q));
            }
        }
        fits.push(f);
    }
    check_fit(b, segs, orig, &fits, kind, buried, pieces).map_err(|e| {
        let most = |e: &KernelError| e.fault.number("largest").unwrap_or(f64::INFINITY);
        let tight = if e.is(crate::FaultKind::TooTight) { (0..m).filter_map(bend).min_by(|x, y| most(x).total_cmp(&most(y))) } else { None };
        tight.unwrap_or(e)
    })?;
    let surfs: Vec<Option<Arc<SplineSurface>>> = (0..m).map(|k| exact[k].is_none().then(|| Arc::new(surface(&cxs[k], &fits[k])))).collect();
    let bsurfs: Vec<Surface> = exact.iter().zip(&surfs).map(|(e, s)| match (e, s) {
        (Some(e), _) => e.surf.clone(),
        (None, Some(s)) => Surface::Spline(s.clone()),
        (None, None) => unreachable!("one or the other"),
    }).collect();

    // Topology.
    let mut t = Body::default();
    let shell: ShellId = t.add_shell();
    let nj = if closed { m } else { m + 1 };
    // A phantom segment's two joints share its vertex.
    let mut qv: Vec<VertexId> = Vec::new();
    for j in 0..nj {
        let same = j > 0 && cxs[j - 1].vertex.is_some() && joints[j].q.distance(joints[j - 1].q) < ploceus_geom::tol::LINEAR;
        qv.push(if same { qv[j - 1] } else { t.add_vertex(joints[j].q) });
    }
    // An end shrunk to a point (where the edge fades out): one vertex for the edge and both
    // contacts, and no cross-section, joint lines or cap there.
    let point = |j: usize| !closed && ((j == 0 && faded[0].is_some()) || (j == m && faded[1].is_some()));
    let av: Vec<VertexId> = (0..nj).map(|j| if point(j) { qv[j] } else { t.add_vertex(joints[j].p1) }).collect();
    let bv: Vec<VertexId> = (0..nj).map(|j| if point(j) { qv[j] } else { t.add_vertex(joints[j].p2) }).collect();
    // Cross-section edges at each joint: exact, or on the blend surface after it (or before,
    // at the end).
    let mut arcs: Vec<Option<(EdgeId, Curve, f64, f64)>> = Vec::new();
    for j in 0..nj {
        if point(j) {
            arcs.push(None);
            continue;
        }
        // The fitted stretch from here on, or up to here.
        let before = if j > 0 { Some(j - 1) } else if closed { Some(m - 1) } else { None };
        let fitted = [(Some(j).filter(|&j| j < m), true), (before, false)].into_iter().find_map(|(k, first)| {
            let k = k?;
            let us = &fits[k].us;
            Some(surfs[k].as_ref()?.iso(true, if first { us[0] } else { *us.last()? }))
        });
        let (c, c0, c1) = match fitted {
            None => joint_curve(&joints[j], kind).expect("checked above"),
            Some(c) => (Curve::Spline(Arc::new(c)), 0.0, 1.0),
        };
        let e = t.add_edge(c.clone(), c0, c1, av[j], bv[j]);
        arcs.push(Some((e, c, c0, c1)));
    }
    // Joint lines on each support: from the edge to the contact point.
    let mut l1s = Vec::new();
    let mut l2s = Vec::new();
    for j in 0..nj {
        if point(j) {
            l1s.push(None);
            l2s.push(None);
            continue;
        }
        let st = &joints[j];
        let cap = !closed && (j == 0 || j == m);
        let k = j.min(m - 1);
        let plane_n = if cap {
            match cxs[k].ball {
                true => (st.p1 - st.c).cross(st.p2 - st.c).normalized(),
                false => cxs[k].tangent(if j == 0 { segs[0].ta } else { segs[m - 1].tb }),
            }
        } else {
            Vec3::ZERO
        };
        // At a chain's end (not run on), the part's own edge from the end vertex along the
        // support, where the joint line lies on it: reuse it, so the tool's edge is the
        // part's edge exactly.
        let (ob, oa) = over_at(j);
        let end_vertex = if (cap && !ran_on[usize::from(j == m)]) || (jt[j].is_some() && ob.is_none() && oa.is_none()) {
            // Where the ball crosses between faces: the line between them, from the vertex.
            Some(vertex_at(j))
        } else {
            None
        };
        // The chain's own edges at the vertex are not joint lines.
        let chain_edges: Vec<EdgeId> = (0..m).filter(|&i| cxs[i].vertex.is_none()).map(|i| segs[i].edge).collect();
        let own = |face: FaceId, other: FaceId, p: Vec3| -> Option<(Curve, f64, f64)> {
            let v = end_vertex?;
            b.edges_at(v).iter().find_map(|&o| {
                let oe = &b.edges[o.ix()];
                if chain_edges.contains(&o) {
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
                None => section_curve(&sup.s, st.q, p, n).ok_or_else(|| nofit(k, format!("the faces curve too sharply near {}", show(st.q))).place(st.q))?,
            };
            let e = if c0 < c1 { t.add_edge(c.clone(), c0, c1, qv[j], vx) } else { t.add_edge(c.clone(), c1, c0, vx, qv[j]) };
            Ok((e, c, c0.min(c1), c0.max(c1)))
        };
        let s1 = if j < m { &cxs[j].s1 } else { &cxs[m - 1].s1 };
        let s2 = if j < m { &cxs[j].s2 } else { &cxs[m - 1].s2 };
        // Where the contact crosses a smooth edge (see `over_seams`) the line is on the edge's
        // own face, up to that edge (to the contact as that face has it: the smooth edge's own
        // curve may lie a hair off the face); between two pieces both across it there is none.
        let on = |first: bool, sup, p: Vec3| {
            let contact = |x: St| if first { x.p1 } else { x.p2 };
            match (ob.filter(|o| o.first == first), oa.filter(|o| o.first == first), turned[j]) {
                (Some(_), Some(_), _) => None,
                (Some(o), None, Some((_, (_, own)))) | (None, Some(o), Some((_, (own, _)))) => Some((&o.own, contact(own))),
                _ => Some((sup, p)),
            }
        };
        l1s.push(on(true, s1, st.p1).map(|(sup, p)| mk(sup, p, av[j], segs[k].left, segs[k].right)).transpose()?);
        l2s.push(on(false, s2, st.p2).map(|(sup, p)| mk(sup, p, bv[j], segs[k].right, segs[k].left)).transpose()?);
    }
    let no_line = || KernelError::new("a blend's tool has no line across it at a joint (kernel bug)");
    // Per segment: the edge piece, the contact curves, and the three faces.
    let mut touching = Vec::new();
    let convex = cxs[0].convex;
    // Each segment's piece of the edge and its contact curves.
    let mut drawn: Vec<(Option<EdgeId>, [(EdgeId, Curve, f64, f64); 2])> = Vec::new();
    for k in 0..m {
        let s = &segs[k];
        let cx = &cxs[k];
        let ed = &b.edges[s.edge.ix()];
        let (j0, j1) = (k, jx(k + 1));
        let (lo, hi) = (s.ta.min(s.tb), s.ta.max(s.tb));
        let (vlo, vhi) = if s.tb > s.ta { (qv[j0], qv[j1]) } else { (qv[j1], qv[j0]) };
        // A phantom segment has no edge.
        let e = cx.vertex.is_none().then(|| t.add_edge(ed.curve.clone(), lo, hi, vlo, vhi));
        let bsurf = bsurfs[k].clone();
        let bid = t.add_surface(bsurf.clone());
        let (c1r, c2r) = match (&exact[k], &surfs[k]) {
            (Some(ex), _) => (ex.c1.clone(), ex.c2.clone()),
            (None, Some(sf)) => {
                let (u0, u1) = (fits[k].us[0], *fits[k].us.last().unwrap());
                ((Curve::Spline(Arc::new(sf.iso(false, 0.0))), u0, u1), (Curve::Spline(Arc::new(sf.iso(false, 1.0))), u0, u1))
            }
            (None, None) => unreachable!("one or the other"),
        };
        let (c1, c2) = (c1r.0.clone(), c2r.0.clone());
        let ce1 = t.add_edge(c1.clone(), c1r.1, c1r.2, av[j0], av[j1]);
        let ce2 = t.add_edge(c2.clone(), c2r.1, c2r.2, bv[j0], bv[j1]);
        drawn.push((e, [(ce1, c1.clone(), c1r.1, c1r.2), (ce2, c2.clone(), c2r.1, c2r.2)]));
        let cycle = match (&exact[k], &arcs[j0], &arcs[j1]) {
            (None, arc0, arc1) => {
                // The spline's own iso-parameter lines (none where it shrinks to a point).
                let (u0, u1) = (c1r.1, c1r.2);
                let iso_pc = |o: Vec2, d: Vec2| PCurve::Line { origin: o, dir: d };
                let mut cycle = vec![(ce1, iso_pc(v2(0.0, 0.0), v2(1.0, 0.0)))];
                cycle.extend(arc1.as_ref().map(|a| (a.0, iso_pc(v2(u1, 0.0), v2(0.0, 1.0)))));
                cycle.push((ce2, iso_pc(v2(0.0, 1.0), v2(1.0, 0.0))));
                cycle.extend(arc0.as_ref().map(|a| (a.0, iso_pc(v2(u0, 0.0), v2(0.0, 1.0)))));
                cycle
            }
            (Some(_), Some(arc0), Some(arc1)) => {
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
            _ => unreachable!("an exact blend has every cross-section"),
        };
        // Blend face: outward away from the edge (toward a fillet's ball).
        let bsense = match &arcs[j0] {
            Some(arc0) => {
                let pm = arc0.1.eval(0.5 * (arc0.2 + arc0.3));
                let uvm = cycle[cycle.len() - 1].1.eval(0.5 * (arc0.2 + arc0.3));
                bsurf.normal(uvm.x, uvm.y).dot(pm - joints[k].q) > 0.0
            }
            // (Shrunk to a point there: toward the ball itself, at a station along it.)
            None => {
                let i = fits[k].sts.len() / 2;
                let (u, st) = (fits[k].us[i], &fits[k].sts[i]);
                bsurf.normal(u, 0.5).dot(st.c - bsurf.eval(u, 0.5)) > 0.0
            }
        };
        add_face_cycle(&mut t, shell, bid, bsense, Tag::new(feature, "face"), cycle)?;
        // Support faces.
        for (cr, sup, fid, ce, cc, ls, role) in [(&c1r, &cx.s1, s.left, ce1, &c1, &l1s, "tool1"), (&c2r, &cx.s2, s.right, ce2, &c2, &l2s, "tool2")] {
            if cx.over.as_ref().is_some_and(|o| o.first == (role == "tool1")) {
                // Across a smooth edge: its faces on this side are made below, with the pieces
                // beside it that are across the same edge.
                touching.push((bsurf.clone(), sup.s.clone()));
                continue;
            }
            let sid = t.add_surface(sup.s.clone());
            let sense = if convex { sup.sign > 0.0 } else { sup.sign < 0.0 };
            let Some(e) = e else {
                // A phantom: the joint lines from the vertex and the contact curve.
                let (la, ca, a0, a1) = ls[j0].as_ref().ok_or_else(no_line)?;
                let (lb, cb, b0, b1) = ls[j1].as_ref().ok_or_else(no_line)?;
                // (All of it on one turn of a round face: beside its seam each alone may come out a
                // turn off, and the face inside out.)
                let mid = sup.s.project(cc.eval(0.5 * (cr.1 + cr.2)));
                let near = |c: &Curve, a: f64, z: f64| {
                    let mut uv = sup.s.project(c.eval(0.5 * (a + z)));
                    if sup.s.u_period().is_some() {
                        uv.x += ((mid.x - uv.x) / TAU).round() * TAU;
                    }
                    if sup.s.v_period().is_some() {
                        uv.y += ((mid.y - uv.y) / TAU).round() * TAU;
                    }
                    uv
                };
                let cpc = pc_on(cc, cr.1, cr.2, &sup.s, mid)?;
                let pa = pc_on(ca, *a0, *a1, &sup.s, near(ca, *a0, *a1))?;
                let pb = pc_on(cb, *b0, *b1, &sup.s, near(cb, *b0, *b1))?;
                add_face_cycle(&mut t, shell, sid, sense, Tag::new(feature, role), vec![(*lb, pb), (ce, cpc), (*la, pa)])?;
                touching.push((bsurf.clone(), sup.s.clone()));
                continue;
            };
            let bpc = body_pcurve(b, s.edge, fid).ok_or_else(|| KernelError::new("a blend's edge has no pcurve (kernel bug)"))?;
            // (Within the edge itself: where the tool runs on past its end, the part's pcurve
            // may be anywhere, a turn of the face off.)
            let hint = |tt: f64| bpc.eval(tt.clamp(orig[k].0.min(orig[k].1), orig[k].0.max(orig[k].1)));
            let tm = 0.5 * (s.ta + s.tb);
            let cpc = pc_on(cc, cr.1, cr.2, &sup.s, hint(tm))?;
            // Run on past the edge's end: the part's pcurve need not carry on with it.
            let runs = (s.ta - orig[k].0).abs() > 1e-12 || (s.tb - orig[k].1).abs() > 1e-12;
            let epc = if runs && (!matches!(sup.s, Surface::Plane { .. }) || matches!(ed.curve, Curve::Spline(_))) { pc_on(&ed.curve, lo, hi, &sup.s, hint(0.5 * (orig[k].0 + orig[k].1)))? } else { bpc.clone() };
            // The edge, the joint line at its end, the contact curve, the joint line at its start
            // (no joint line where the blend shrinks to a point: edge and contact curve meet there).
            let mut cycle = vec![(e, epc)];
            if !point(j1) {
                let (lb, cb, b0, b1) = ls[j1].as_ref().ok_or_else(no_line)?;
                cycle.push((*lb, pc_on(cb, *b0, *b1, &sup.s, hint(s.tb))?));
            }
            cycle.push((ce, cpc));
            if !point(j0) {
                let (la, ca, a0, a1) = ls[j0].as_ref().ok_or_else(no_line)?;
                cycle.push((*la, pc_on(ca, *a0, *a1, &sup.s, hint(s.ta))?));
            }
            add_face_cycle(&mut t, shell, sid, sense, Tag::new(feature, role), cycle)?;
            touching.push((bsurf.clone(), sup.s.clone()));
        }
        // The tool's face on one support meets the part's face on the other only along the
        // edge itself, which both have: where that would be marched, skip it.
        if matches!(crate::intersect::surfaces(&cx.s1.s, &cx.s2.s), crate::intersect::Ssi::Unsupported(_)) {
            touching.push((cx.s1.s.clone(), cx.s2.s.clone()));
        }
    }
    // A run of pieces whose contact on one side is across a smooth edge of the edge's own face
    // there (see `over_seams`): one face on the edge's own face, from the edge up to the smooth
    // edge, and one on the face across, between the smooth edge and the contact. The run ends
    // where the contact is on the smooth edge, or at the vertex the smooth edge starts from.
    for k0 in 0..m {
        let Some(o) = &cxs[k0].over else { continue };
        if (closed || k0 > 0) && cxs[(k0 + m - 1) % m].over.is_some() {
            continue;
        }
        let mut ks = vec![k0];
        while ks.len() < m && (closed || ks[ks.len() - 1] + 1 < m) && cxs[(ks[ks.len() - 1] + 1) % m].over.is_some() {
            ks.push((ks[ks.len() - 1] + 1) % m);
        }
        let (j0, j1) = (k0, jx(ks[ks.len() - 1] + 1));
        let side = usize::from(!o.first);
        let (xv, ls, role) = if o.first { (&av, &l1s, "tool1") } else { (&bv, &l2s, "tool2") };
        let se = &b.edges[o.seam.ix()];
        let open = || KernelError::new("a blend's tool does not close where its contact crosses a smooth edge (kernel bug)");
        // The run's end on the smooth edge at joint j, and the line across the tool there.
        let end = |j: usize| -> Result<(f64, VertexId, &(EdgeId, Curve, f64, f64)), KernelError> {
            let line = ls[j].as_ref().ok_or_else(no_line)?;
            if turned[j].is_some() {
                return Ok((nearest_on(se, if o.first { joints[j].p1 } else { joints[j].p2 }), xv[j], line));
            }
            let x = if se.curve.eval(se.t0).distance(joints[j].q) <= se.curve.eval(se.t1).distance(joints[j].q) { se.t0 } else { se.t1 };
            (se.curve.eval(x).distance(joints[j].q) <= ploceus_geom::tol::LINEAR).then_some((x, qv[j], line)).ok_or_else(open)
        };
        let ((x0, v0, la), (x1, v1, lb)) = (end(j0)?, end(j1)?);
        let (cross0, cross1) = (turned[j0].is_some(), turned[j1].is_some());
        // (The piece of the smooth edge beside the run, not the rest of it: no longer than a
        // few times the way back round the face across.)
        let round: f64 = ks.iter().map(|&k| &drawn[k].1[side]).map(|(_, c, c0, c1)| c.length(*c0, *c1)).sum::<f64>()
            + [(la, cross0), (lb, cross1)].iter().filter(|x| !x.1).map(|((_, c, c0, c1), _)| c.length(*c0, *c1)).sum::<f64>();
        if (x0 - x1).abs() < 1e-12 || se.curve.length(x0.min(x1), x0.max(x1)) > 4.0 * round {
            return Err(open());
        }
        let sm = if x0 < x1 { t.add_edge(se.curve.clone(), x0, x1, v0, v1) } else { t.add_edge(se.curve.clone(), x1, x0, v1, v0) };
        let pc_of = |e: EdgeId, f: FaceId| body_pcurve(b, e, f).ok_or_else(|| KernelError::new("a blend's edge has no pcurve (kernel bug)"));
        let sense = |sup: &Sup| if convex { sup.sign > 0.0 } else { sup.sign < 0.0 };
        let (across, g) = if o.first { (&cxs[k0].s1, segs[k0].left) } else { (&cxs[k0].s2, segs[k0].right) };
        let (spc, gpc) = (pc_of(o.seam, o.face)?, pc_of(o.seam, g)?);
        // The lines at the run's ends bound the edge's own face where the contact crosses
        // there, the face across where the run stops at a vertex.
        let line = |(l, c, c0, c1): &(EdgeId, Curve, f64, f64), sup: &Sup, near: Vec2| Ok::<_, KernelError>((*l, pc_on(c, *c0, *c1, &sup.s, near)?));
        let mut own = Vec::new();
        if cross0 {
            own.push(line(la, &o.own, spc.eval(x0))?);
        }
        own.push((sm, spc.clone()));
        if cross1 {
            own.push(line(lb, &o.own, spc.eval(x1))?);
        }
        let mut over = vec![(sm, gpc.clone())];
        if !cross1 {
            over.push(line(lb, across, gpc.eval(x1))?);
        }
        for &k in ks.iter().rev() {
            own.push((drawn[k].0.ok_or_else(no_line)?, pc_of(segs[k].edge, o.face)?));
            let (ce, cc, c0, c1) = &drawn[k].1[side];
            over.push((*ce, pc_on(cc, *c0, *c1, &across.s, gpc.eval(0.5 * (x0 + x1)))?));
        }
        if !cross0 {
            over.push(line(la, across, gpc.eval(x0))?);
        }
        let sid = t.add_surface(o.own.s.clone());
        add_face_cycle(&mut t, shell, sid, sense(&o.own), Tag::new(feature, role), own)?;
        let sid = t.add_surface(across.s.clone());
        add_face_cycle(&mut t, shell, sid, sense(across), Tag::new(feature, role), over)?;
        // (The two faces are tangent along the smooth edge, which the part has.)
        touching.push((o.own.s.clone(), across.s.clone()));
    }
    // Where the ball crosses from one face to the next, the blends either side touch both
    // faces there (tangent to each other along the line between them), and so do the faces.
    for j in 0..=m {
        if jt[j].is_none() || (closed && j == m) {
            continue;
        }
        let k = j % m;
        let kp = (k + m - 1) % m;
        let (a, z) = if segs[kp].left != segs[k].left { (&cxs[kp].s1.s, &cxs[k].s1.s) } else { (&cxs[kp].s2.s, &cxs[k].s2.s) };
        touching.push((bsurfs[kp].clone(), z.clone()));
        touching.push((bsurfs[k].clone(), a.clone()));
        touching.push((a.clone(), z.clone()));
    }
    // Where the chain passes a vertex at which the face on one side gives way to the next
    // across a smooth edge, the two are tangent along that edge, which the part has: the
    // tool's face on one meets the part's face on the other only there, and a march of two
    // faces that touch finds scraps beside the edge.
    for j in 0..=m {
        if jt[j].is_some() || (closed && j == m) || (!closed && (j == 0 || j == m)) {
            continue;
        }
        let k = j % m;
        let kp = (k + m - 1) % m;
        if [k, kp].iter().any(|&i| cxs[i].vertex.is_some() || cxs[i].over.is_some()) {
            continue;
        }
        let v = vertex_at(j);
        for (fa, fz, a, z) in [(segs[kp].left, segs[k].left, &cxs[kp].s1.s, &cxs[k].s1.s), (segs[kp].right, segs[k].right, &cxs[kp].s2.s, &cxs[k].s2.s)] {
            let smooth = || {
                b.edges_at(v).iter().any(|&o| {
                    let fs = b.edge_faces(o);
                    fs.len() == 2 && fs.contains(&fa) && fs.contains(&fz) && crate::blend::edge_is_smooth(b, o)
                })
            };
            if fa != fz && smooth() && matches!(crate::intersect::surfaces(a, z), crate::intersect::Ssi::Unsupported(_)) {
                touching.push((a.clone(), z.clone()));
            }
        }
    }
    // Caps where an open chain ends: on the face it runs into, if the cap lies on it.
    if !closed {
        for (j, end) in [(0usize, false), (m, true)] {
            let st = &joints[j];
            let k = if end { m - 1 } else { 0 };
            let s = &segs[k];
            let v = vertex_at(j);
            // (Shrunk to a point, where the edge fades out: no cap.)
            let Some((arc_e, arc_c, r0, r1)) = arcs[j].clone() else { continue };
            let (l1, c1, a1, z1) = l1s[j].as_ref().ok_or_else(no_line)?;
            let (l2, c2, a2, z2) = l2s[j].as_ref().ok_or_else(no_line)?;
            let out = cxs[k].tangent(if end { s.tb } else { s.ta }) * if end { 1.0 } else { -1.0 };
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
                let n = match cxs[k].ball {
                    true => (st.p1 - st.c).cross(st.p2 - st.c).normalized(),
                    false => out,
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
    for &e in b.edges_at(v) {
        for f in b.edge_faces(e) {
            if !out.contains(&f) {
                out.push(f);
            }
        }
    }
    out
}

/// Add a face bounded by one loop of edges given in cyclic order (either way round): the
/// directions follow from the shared vertices, the winding from the face's sense.
pub(crate) fn add_face_cycle(t: &mut Body, shell: ShellId, surf: SurfId, sense: bool, tag: Tag, cycle: Vec<(EdgeId, PCurve)>) -> Result<FaceId, KernelError> {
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
