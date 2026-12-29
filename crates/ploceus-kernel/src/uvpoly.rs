//! Faces as polygons in their (u, v) space, for inside tests and interior points.
//! Pcurves are sampled finely; this is only used to *locate* points, never to build geometry.

use ploceus_geom::math::Math;
use crate::topo::{Body, FaceId};
use ploceus_geom::{Fingerprint, PCurve, Surface, Vec2, Vec3, v2};
use spade::{ConstrainedDelaunayTriangulation, Point2, Triangulation};
use std::collections::HashMap;
use std::f64::consts::TAU;
use std::hash::{BuildHasher, Hasher, RandomState};
use std::sync::{Arc, LazyLock, Mutex, OnceLock};

/// A loop of oriented pcurve pieces: (pcurve, t_from, t_to).
pub type UvLoop = Vec<(PCurve, f64, f64)>;

pub fn sample_loop(l: &UvLoop) -> Vec<Vec2> {
    sample_loop_fine(l, 1)
}

/// `sample_loop` with `fine` times as many points along each curve.
fn sample_loop_fine(l: &UvLoop, fine: usize) -> Vec<Vec2> {
    let one = |(pc, a, b): &(PCurve, f64, f64)| {
        let n = match pc {
            PCurve::Line { .. } => 1,
            PCurve::Circle { .. } => ((b - a).abs() / (TAU / 48.0)).ceil().max(2.0) as usize * fine,
            PCurve::OnSurface { .. } => ((b - a).abs() / (TAU / 96.0)).ceil().max(8.0) as usize * fine,
        };
        samples(pc, *a, *b, n)
    };
    // Keep the projection chain of each curve intact. Independent curves
    // of a spline loop can start together.
    let mut out = Vec::new();
    let mut append = |p: Arc<[Vec2]>| out.extend_from_slice(&p[..p.len() - 1]);
    if l.len() > 1 && l.iter().any(|p| matches!(p.0, PCurve::OnSurface { surf: Surface::Spline(_), .. })) {
        crate::par::map(l, one).into_iter().for_each(append);
    } else {
        for p in l {
            append(one(p));
        }
    }
    out
}

/// Points of a pcurve at n + 1 even steps from `a` to `b`, in order: each projection onto a
/// spline face starts from the last. Every operation on a body asks for the same ones again
/// (its faces' polygons, boxes and inside tests), and each is a projection, so those of
/// projected pcurves are kept by the pcurve's content, as `memo` keeps face integrals.
fn samples(pc: &PCurve, a: f64, b: f64, n: usize) -> Arc<[Vec2]> {
    let make = || -> Arc<[Vec2]> {
        let mut last: Option<Vec2> = None;
        (0..=n)
            .map(|k| {
                let t = a + (b - a) * k as f64 / n as f64;
                let uv = last.map_or_else(|| pc.eval(t), |near| pc.eval_near(t, near));
                last = Some(uv);
                uv
            })
            .collect()
    };
    if !matches!(pc, PCurve::OnSurface { .. }) || crate::pair_cache::is_cold() {
        return make();
    }
    static TABLE: LazyLock<Mutex<HashMap<crate::memo::FaceKey, Arc<[Vec2]>>>> = LazyLock::new(|| Mutex::new(HashMap::new()));
    let key = crate::memo::key_of(|h| {
        pc.fingerprint(h);
        a.fingerprint(h);
        b.fingerprint(h);
        n.fingerprint(h);
    });
    if let Some(v) = TABLE.lock().ok().and_then(|t| t.get(&key).cloned()) {
        return v;
    }
    let v = make();
    if let Ok(mut t) = TABLE.lock() {
        if t.len() >= 8192 {
            t.clear();
        }
        t.insert(key, v.clone());
    }
    v
}

pub fn face_loops(b: &Body, f: FaceId) -> Vec<UvLoop> {
    let loops: Vec<UvLoop> = b.faces[f.ix()]
        .loops
        .iter()
        .map(|&l| {
            b.loops[l.ix()]
                .coedges
                .iter()
                .map(|&c| {
                    let (t0, t1) = b.coedge_range(c);
                    (b.coedges[c.ix()].pcurve.clone(), t0, t1)
                })
                .collect()
        })
        .collect();
    close_singular_gaps(loops, b.surface_of(f))
}

/// Whether the surface's (u, v) collapse at a point: a whole row maps to one point (a cone's
/// apex; where the sections of a round wider than the corner it runs round all meet).
pub fn collapses(s: &Surface, uv: Vec2) -> bool {
    let (su, sv) = s.derivs(uv.x, uv.y);
    let (a, b) = (su.length(), sv.length());
    // (A fitted surface's row is a point only as nearly as it is fitted.)
    a < 1e-9 || b < 1e-9 || matches!(s, Surface::Spline(_)) && a.min(b) < 1e-5f64.min(1e-5 * a.max(b))
}

/// A loop that reaches a singular point of its surface (a cone's apex, where a whole row of
/// (u, v) is one 3D point) is open in (u, v) there: it runs on from the point's other (u, v).
/// For inside tests and polygons the gap is closed with the straight row between them, as a
/// line piece with t over [0, 1]. Gaps elsewhere (a whole turn round a periodic surface) stay.
pub fn close_singular_gaps(loops: Vec<UvLoop>, s: &Surface) -> Vec<UvLoop> {
    loops
        .into_iter()
        .map(|l| {
            let n = l.len();
            let mut out = Vec::with_capacity(n + 1);
            for k in 0..n {
                let (pc, _, t1) = &l[k];
                out.push(l[k].clone());
                let end = pc.eval(*t1);
                let (pn, s0, _) = &l[(k + 1) % n];
                let start = pn.eval(*s0);
                let gap = start - end;
                if gap.length() > 1e-9 {
                    if collapses(s, end) {
                        out.push((PCurve::Line { origin: end, dir: gap }, 0.0, 1.0));
                    }
                }
            }
            out
        })
        .collect()
}

/// Polygons of a face's loops plus its u window (for periodic surfaces).
#[derive(Clone, Debug)]
pub struct FacePoly {
    pub polys: Vec<Vec<Vec2>>,
    pub umin: f64,
    pub umax: f64,
    pub vmin: f64,
    pub vmax: f64,
    pub scale: (f64, f64),
    /// The loops themselves where they hold an arc and no sampled curve: the polygon's chords
    /// sag inside a big arc (0.2% of its radius), more than a small step off the edge, so
    /// `point_on_face` decides such faces exactly.
    pub exact: Option<Vec<UvLoop>>,
    /// Boxes round runs of the polygons' sides, for `boundary_distance`.
    runs: OnceLock<Vec<Run>>,
}

/// Up to `RUN` sides of one polygon in a row, from side `from`, and their box in scaled (u, v).
#[derive(Clone, Copy, Debug)]
struct Run {
    lo: Vec2,
    hi: Vec2,
    poly: u32,
    from: u32,
}
const RUN: usize = 12;

/// The crossings of a face's polygons with one line of constant v (see `FacePoly::row`).
pub(crate) struct Row {
    pub v: f64,
    at: Vec<f64>,
}

impl Row {
    /// What `FacePoly::contains` answers for (u, v).
    pub fn contains(&self, u: f64) -> bool {
        self.at.iter().filter(|&&x| x > u).count() % 2 == 1
    }
}

impl FacePoly {
    pub fn new(loops: &[UvLoop], s: &Surface) -> FacePoly {
        Self::new_fine(loops, s, 1)
    }

    /// As `new`, with `fine` times as many points along each curve: where a face is narrower
    /// than its polygon's chords sag (a thin strip along a big arc), the coarse polygon's
    /// triangles may all lie off the true face.
    pub fn new_fine(loops: &[UvLoop], s: &Surface, fine: usize) -> FacePoly {
        let polys: Vec<Vec<Vec2>> = loops.iter().map(|l| sample_loop_fine(l, fine)).collect();
        let (mut umin, mut umax) = (f64::INFINITY, f64::NEG_INFINITY);
        let (mut vmin, mut vmax) = (f64::INFINITY, f64::NEG_INFINITY);
        for p in polys.iter().flatten() {
            umin = umin.min(p.x);
            umax = umax.max(p.x);
            vmin = vmin.min(p.y);
            vmax = vmax.max(p.y);
        }
        FacePoly {
            polys,
            umin,
            umax,
            vmin,
            vmax,
            scale: s.metric_scale(),
            runs: OnceLock::new(),
            exact: {
                let pcs = || loops.iter().flatten().map(|x| &x.0);
                (pcs().any(|pc| matches!(pc, PCurve::Circle { .. })) && !pcs().any(|pc| matches!(pc, PCurve::OnSurface { .. }))).then(|| loops.to_vec())
            },
        }
    }

    /// Bring projected (u, v) (periodic ones in [0, 2pi)) into this face's window.
    pub fn unwrap_u(&self, s: &Surface, mut uv: Vec2) -> Vec2 {
        if s.u_period().is_some() {
            let mid = (self.umin + self.umax) / 2.0;
            uv.x += ((mid - uv.x) / TAU).round() * TAU;
        }
        if s.v_period().is_some() {
            let mid = (self.vmin + self.vmax) / 2.0;
            uv.y += ((mid - uv.y) / TAU).round() * TAU;
        }
        // A face whose seam winds round with a twist reaches over more than a turn: the turn that
        // is on it, or else nearest to it.
        let wide = |on: bool, lo: f64, hi: f64| on && hi - lo > TAU + 1e-6;
        let (wu, wv) = (wide(s.u_period().is_some(), self.umin, self.umax), wide(s.v_period().is_some(), self.vmin, self.vmax));
        if (wu || wv) && !self.contains(uv) {
            let turns = |w: bool, at: f64, lo: f64, hi: f64| if w { (((lo - at) / TAU).floor() as i32, ((hi - at) / TAU).ceil() as i32) } else { (0, 0) };
            let (us, vs) = (turns(wu, uv.x, self.umin, self.umax), turns(wv, uv.y, self.vmin, self.vmax));
            let mut near = (f64::INFINITY, uv);
            for i in us.0..=us.1 {
                for j in vs.0..=vs.1 {
                    let at = v2(uv.x + i as f64 * TAU, uv.y + j as f64 * TAU);
                    if self.contains(at) {
                        return at;
                    }
                    let d = self.boundary_distance(at);
                    if d < near.0 {
                        near = (d, at);
                    }
                }
            }
            return near.1;
        }
        uv
    }

    /// Even–odd containment.
    pub fn contains(&self, p: Vec2) -> bool {
        let mut odd = false;
        for poly in &self.polys {
            let n = poly.len();
            for k in 0..n {
                let (a, c) = (poly[k], poly[(k + 1) % n]);
                if (a.y > p.y) != (c.y > p.y) {
                    let x = a.x + (p.y - a.y) / (c.y - a.y) * (c.x - a.x);
                    if x > p.x {
                        odd = !odd;
                    }
                }
            }
        }
        odd
    }

    /// Where the boundary crosses the line at this v, to test many points on it.
    pub(crate) fn row(&self, v: f64) -> Row {
        let mut at = Vec::new();
        for poly in &self.polys {
            let n = poly.len();
            for k in 0..n {
                let (a, c) = (poly[k], poly[(k + 1) % n]);
                if (a.y > v) != (c.y > v) {
                    at.push(a.x + (v - a.y) / (c.y - a.y) * (c.x - a.x));
                }
            }
        }
        Row { v, at }
    }

    /// Distance to the boundary in metric-scaled uv (≈ mm).
    pub fn boundary_distance(&self, p: Vec2) -> f64 {
        let (su, sv) = self.scale;
        let sc = |q: Vec2| v2(q.x * su, q.y * sv);
        let ps = sc(p);
        let runs = self.runs.get_or_init(|| {
            let mut out = Vec::new();
            for (pi, poly) in self.polys.iter().enumerate() {
                let n = poly.len();
                for from in (0..n).step_by(RUN) {
                    let (mut lo, mut hi) = (v2(f64::INFINITY, f64::INFINITY), v2(f64::NEG_INFINITY, f64::NEG_INFINITY));
                    for k in from..=(from + RUN).min(n) {
                        let q = sc(poly[k % n]);
                        lo = v2(lo.x.min(q.x), lo.y.min(q.y));
                        hi = v2(hi.x.max(q.x), hi.y.max(q.y));
                    }
                    out.push(Run { lo, hi, poly: pi as u32, from: from as u32 });
                }
            }
            out
        });
        let far = |r: &Run| v2((r.lo.x - ps.x).max(ps.x - r.hi.x).max(0.0), (r.lo.y - ps.y).max(ps.y - r.hi.y).max(0.0)).length();
        let within = |r: &Run, best: f64| {
            let poly = &self.polys[r.poly as usize];
            let n = poly.len();
            (r.from as usize..(r.from as usize + RUN).min(n)).fold(best, |d, k| d.min(seg_dist(ps, sc(poly[k]), sc(poly[(k + 1) % n]))))
        };
        // The nearest box first: most others then lie farther than what it holds. (The
        // margin covers round-off: the answer is the same as over every side.)
        let Some(first) = (0..runs.len()).min_by(|&a, &b| far(&runs[a]).total_cmp(&far(&runs[b]))) else { return f64::INFINITY };
        let mut best = within(&runs[first], f64::INFINITY);
        for (k, r) in runs.iter().enumerate() {
            if k != first && far(r) * (1.0 - 1e-12) <= best {
                best = within(r, best);
            }
        }
        best
    }

    /// A point well inside the region, found without triangulating it: the middle of a wide
    /// stretch of a few lines across it, the one farthest from the boundary.
    pub fn deep_point(&self) -> Option<Vec2> {
        let (su, sv) = self.scale;
        let mut mids: Vec<(f64, Vec2)> = Vec::new();
        let mut xs: Vec<f64> = Vec::new();
        for along_u in [true, false] {
            // (x along the line, y across it)
            let get = |p: Vec2| if along_u { (p.x, p.y) } else { (p.y, p.x) };
            let (lo, hi, sc) = if along_u { (self.vmin, self.vmax, su) } else { (self.umin, self.umax, sv) };
            // (Off the round fractions, where symmetric outlines have their corners.)
            for k in [0.5137, 0.2871, 0.7219, 0.1193, 0.8831] {
                let y = lo + (hi - lo) * k;
                xs.clear();
                for poly in &self.polys {
                    for i in 0..poly.len() {
                        let ((ax, ay), (cx, cy)) = (get(poly[i]), get(poly[(i + 1) % poly.len()]));
                        if (ay > y) != (cy > y) {
                            xs.push(ax + (y - ay) / (cy - ay) * (cx - ax));
                        }
                    }
                }
                xs.sort_by(f64::total_cmp);
                for w in xs.chunks_exact(2) {
                    let m = 0.5 * (w[0] + w[1]);
                    mids.push(((w[1] - w[0]) * sc, if along_u { v2(m, y) } else { v2(y, m) }));
                }
            }
        }
        mids.sort_by(|a, b| b.0.total_cmp(&a.0));
        mids.truncate(6);
        mids.into_iter().map(|(_, p)| (self.boundary_distance(p), p)).max_by(|a, b| a.0.total_cmp(&b.0)).map(|x| x.1)
    }
}

fn seg_dist(p: Vec2, a: Vec2, b: Vec2) -> f64 {
    let d = b - a;
    let l2 = d.dot(d);
    let t = if l2 > 0.0 {
        ((p - a).dot(d) / l2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    p.distance(a + d * t)
}

/// Is a 3D point on this face (within `tol` of the surface and inside its loops)?
pub fn point_on_face(s: &Surface, fp: &FacePoly, p: Vec3, tol: f64) -> bool {
    let uv = fp.unwrap_u(s, s.project(p));
    if s.eval(uv.x, uv.y).distance(p) > tol {
        return false;
    }
    if let Some(loops) = &fp.exact
        && let Some(inside) = loops_contain(loops, uv)
    {
        return inside || fp.boundary_distance(uv) <= tol;
    }
    fp.contains(uv) || fp.boundary_distance(uv) <= tol
}

/// Exact even–odd containment against pcurve loops (no sampling). Probe rays that pass
/// through a vertex or touch a curve tangentially are retried in another direction;
/// `None` if every direction was degenerate.
pub fn loops_contain(loops: &[UvLoop], p: Vec2) -> Option<bool> {
    loops_contain_cached(loops, &contain_cache(loops), p)
}

thread_local! {
    /// Outlines taken for the chords they are walked by (`by_chords`).
    static CHORDS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// While `f` runs, a point is inside an outline by the chords it is walked by, not by the curve
/// they stand for: a second go for where two copies of one curve lie a hair apart, and by the
/// exact one no point between them is clear of both.
pub(crate) fn by_chords<R>(f: impl FnOnce() -> R) -> R {
    let was = CHORDS.with(|c| c.replace(true));
    let r = f();
    CHORDS.with(|c| c.set(was));
    r
}

pub(crate) fn chords() -> bool {
    CHORDS.with(std::cell::Cell::get)
}

pub(crate) fn set_chords(on: bool) {
    CHORDS.with(|c| c.set(on));
}

/// The polylines `loops_contain` walks along curves without a closed form, per loop and
/// pcurve, each made when a test first needs it: worth keeping for a face tested many times
/// (each point is a projection onto the surface).
#[derive(Debug, Default)]
pub struct UvCache(Vec<Vec<OnceLock<Walk>>>);

/// One curve's polyline, with the box of every `CHUNK` segments: a probe ray steps over the
/// stretches it does not come near.
#[derive(Debug)]
struct Walk {
    pts: Arc<[Vec2]>,
    /// Centre and half size.
    boxes: Vec<(Vec2, Vec2)>,
    whole: (Vec2, Vec2),
}

const CONTAIN_N: usize = 256;
const CHUNK: usize = 16;

impl Walk {
    fn new(pc: &PCurve, lo: f64, hi: f64) -> Walk {
        let pts = samples(pc, lo, hi, CONTAIN_N);
        let boxes = (0..CONTAIN_N / CHUNK)
            .map(|c| {
                let part = &pts[c * CHUNK..=(c + 1) * CHUNK];
                let (l, h) = part.iter().fold((part[0], part[0]), |(l, h), p| (v2(l.x.min(p.x), l.y.min(p.y)), v2(h.x.max(p.x), h.y.max(p.y))));
                ((l + h) * 0.5, (h - l) * 0.5)
            })
            .collect();
        let (l, h) = pts.iter().fold((pts[0], pts[0]), |(l, h), p| (v2(l.x.min(p.x), l.y.min(p.y)), v2(h.x.max(p.x), h.y.max(p.y))));
        Walk { pts, boxes, whole: ((l + h) * 0.5, (h - l) * 0.5) }
    }

    /// Could the ray from `p` along `d` meet (or graze an end of) a segment of chunk `c`?
    fn near((m, h): (Vec2, Vec2), p: Vec2, d: Vec2) -> bool {
        let w = m - p;
        let (across, along) = (d.x.abs() * h.y + d.y.abs() * h.x, d.x.abs() * h.x + d.y.abs() * h.y);
        let slack = 1e-6 * (h.x + h.y) + 1e-12 * (m.x.abs() + m.y.abs() + p.x.abs() + p.y.abs());
        // (Not `<=`: a point that is not a number must be walked, as without the boxes.)
        !(d.cross(w).abs() > across + slack || d.dot(w) < -(along + slack))
    }

    /// Does `p` lie between the polyline and the curve it stands for, where a test against the
    /// polyline gives the wrong side? (On an edge 17 mm round the chords keep up to 2e-4 mm
    /// inside it: more than the short stretches two solids can meet along there.)
    fn beside(&self, pc: &PCurve, lo: f64, hi: f64, p: Vec2) -> bool {
        const FINE: usize = 16;
        let n = self.pts.len() - 1;
        let bend = |i: usize| {
            if i == 0 || i >= n {
                return Vec2::ZERO;
            }
            let b = self.pts[i - 1] + self.pts[i + 1] - self.pts[i] * 2.0;
            v2(b.x.abs(), b.y.abs())
        };
        let mut odd = false;
        for (c, (m, h)) in self.boxes.iter().enumerate() {
            if (p.x - m.x).abs() > 1.25 * h.x || (p.y - m.y).abs() > 1.25 * h.y {
                continue;
            }
            for i in c * CHUNK..(c + 1) * CHUNK {
                // The curve keeps an eighth of its bend from the chord: look at twice that.
                let (a, b) = (self.pts[i], self.pts[i + 1]);
                let (ba, bb) = (bend(i), bend(i + 1));
                let off = v2(ba.x.max(bb.x), ba.y.max(bb.y)) * 0.25;
                let e = b - a;
                if p.x < a.x.min(b.x) - off.x
                    || p.x > a.x.max(b.x) + off.x
                    || p.y < a.y.min(b.y) - off.y
                    || p.y > a.y.max(b.y) + off.y
                    || e.cross(p - a).abs() > e.x.abs() * off.y + e.y.abs() * off.x
                {
                    continue;
                }
                let step = (hi - lo) / n as f64;
                let (mut q, mut last) = (b, a);
                for k in 0..=FINE {
                    let r = if k == 0 { a } else if k == FINE { b } else { pc.eval_near(lo + step * (i as f64 + k as f64 / FINE as f64), last) };
                    last = r;
                    if (q.y > p.y) != (r.y > p.y) && p.x < q.x + (p.y - q.y) / (r.y - q.y) * (r.x - q.x) {
                        odd = !odd;
                    }
                    q = r;
                }
            }
        }
        odd
    }
}

pub fn contain_cache(loops: &[UvLoop]) -> UvCache {
    UvCache(loops.iter().map(|l| l.iter().map(|_| OnceLock::new()).collect()).collect())
}

pub fn loops_contain_cached(loops: &[UvLoop], cache: &UvCache, p: Vec2) -> Option<bool> {
    const DIRS: [f64; 6] = [0.3713, 1.9187, 2.7241, 4.0453, 5.4977, 3.3301];
    'dir: for &th in &DIRS {
        let d = v2(th.dcos(), th.dsin());
        let mut odd = false;
        for (li, l) in loops.iter().enumerate() {
            for (pi, (pc, a, b)) in l.iter().enumerate() {
                let (a, b) = (*a, *b);
                let (lo, hi) = if a < b { (a, b) } else { (b, a) };
                let eps = 1e-9 * (hi - lo).max(1e-9);
                match *pc {
                    PCurve::Line { origin, dir } => {
                        let den = dir.cross(d);
                        let w = p - origin;
                        if den.abs() < 1e-14 * dir.length() {
                            if w.cross(d).abs() < 1e-12 {
                                continue 'dir;
                            }
                            continue;
                        }
                        let t = w.cross(d) / den;
                        let s = w.cross(dir) / den;
                        if t < lo - eps || t > hi + eps || s <= 0.0 {
                            continue;
                        }
                        if (t - lo).abs() <= eps || (t - hi).abs() <= eps {
                            continue 'dir;
                        }
                        odd = !odd;
                    }
                    PCurve::OnSurface { .. } => {
                        // A fine polyline; crossings near its ends or at a joint are retried.
                        let walk = cache.0[li][pi].get_or_init(|| Walk::new(pc, lo, hi));
                        // Most of the trims of a perforated face are nowhere near this ray.
                        odd ^= !chords() && walk.beside(pc, lo, hi, p);
                        if !Walk::near(walk.whole, p, d) {
                            continue;
                        }
                        for c in 0..walk.boxes.len() {
                            if !Walk::near(walk.boxes[c], p, d) {
                                continue;
                            }
                            for q in walk.pts[c * CHUNK..=(c + 1) * CHUNK].windows(2) {
                                let (prev, cur) = (q[0], q[1]);
                                let e = cur - prev;
                                let den = e.cross(d);
                                if den.abs() > 1e-300 {
                                    let w = p - prev;
                                    let f = w.cross(d) / den; // position along the segment
                                    let s = w.cross(e) / den; // along the ray
                                    if s > 0.0 && (-1e-9..=1.0 + 1e-9).contains(&f) {
                                        if f.abs() <= 1e-9 || (f - 1.0).abs() <= 1e-9 {
                                            continue 'dir;
                                        }
                                        odd = !odd;
                                    }
                                }
                            }
                        }
                    }
                    PCurve::Circle { center, ax, ay } => {
                        let (ca, cb, cc) = (ax.cross(d), ay.cross(d), (center - p).cross(d));
                        let m = (ca * ca + cb * cb).sqrt();
                        if m < 1e-300 {
                            continue;
                        }
                        if (cc.abs() - m).abs() < 1e-12 * m {
                            continue 'dir; // tangent
                        }
                        for r in crate::intersect::trig_roots(ca, cb, cc) {
                            for k in -2..=2 {
                                let t = r + k as f64 * TAU;
                                if t < lo - eps || t > hi + eps {
                                    continue;
                                }
                                if (t - lo).abs() <= eps || (t - hi).abs() <= eps {
                                    continue 'dir;
                                }
                                if (pc.eval(t) - p).dot(d) > 0.0 {
                                    odd = !odd;
                                }
                            }
                        }
                    }
                }
            }
        }
        return Some(odd);
    }
    None
}

impl FacePoly {
    /// Points well inside the region, best first: centroids of the largest triangles of its
    /// triangulation. Callers verify them exactly.
    pub fn interior_candidates(&self, n: usize) -> Vec<Vec2> {
        // A boolean classifies every piece of every face, most of them as they were in the
        // last boolean: the answer depends only on the polygons (and n), so it is kept by
        // their 128-bit fingerprint, as `memo` keeps face integrals.
        if crate::pair_cache::is_cold() {
            return self.interior_candidates_made(n);
        }
        static KEYS: LazyLock<(RandomState, RandomState)> = LazyLock::new(|| (RandomState::new(), RandomState::new()));
        static TABLE: LazyLock<Mutex<HashMap<(u64, u64), Vec<Vec2>>>> = LazyLock::new(|| Mutex::new(HashMap::new()));
        let (mut h0, mut h1) = (KEYS.0.build_hasher(), KEYS.1.build_hasher());
        let mut put = |x: u64| {
            h0.write_u64(x);
            h1.write_u64(x);
        };
        put(n as u64);
        put(self.scale.0.to_bits());
        put(self.scale.1.to_bits());
        for poly in &self.polys {
            put(poly.len() as u64);
            for p in poly {
                put(p.x.to_bits());
                put(p.y.to_bits());
            }
        }
        let key = (h0.finish(), h1.finish());
        if let Some(v) = TABLE.lock().ok().and_then(|t| t.get(&key).cloned()) {
            return v;
        }
        let v = self.interior_candidates_made(n);
        if let Ok(mut t) = TABLE.lock() {
            if t.len() >= 50_000 {
                t.clear();
            }
            t.insert(key, v.clone());
        }
        v
    }

    fn interior_candidates_made(&self, n: usize) -> Vec<Vec2> {
        let (su, sv) = self.scale;
        let mut cdt: ConstrainedDelaunayTriangulation<Point2<f64>> =
            ConstrainedDelaunayTriangulation::new();
        for poly in &self.polys {
            let ps = corners(poly.iter().map(|p| v2(flush(p.x * su), flush(p.y * sv))).collect());
            // Points put in along a curve turn over more and more of the triangles before them
            // (half a second for 5,000): a long outline goes in scattered, coarse to fine.
            let mut at: Vec<_> = vec![None; ps.len()];
            for i in scattered(ps.len()) {
                at[i] = cdt.insert(Point2::new(ps[i].x, ps[i].y)).ok();
            }
            let hs: Vec<_> = at.into_iter().flatten().collect();
            for k in 0..hs.len() {
                let (a, b) = (hs[k], hs[(k + 1) % hs.len()]);
                if a != b && cdt.can_add_constraint(a, b) {
                    cdt.add_constraint(a, b);
                }
            }
        }
        let mut tris: Vec<(f64, Vec2)> = cdt
            .inner_faces()
            .map(|f| {
                let [a, b, c] = f.vertices().map(|v| v.position());
                let area = ((b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x)).abs() / 2.0;
                (
                    area,
                    v2((a.x + b.x + c.x) / 3.0 / su, (a.y + b.y + c.y) / 3.0 / sv),
                )
            })
            .collect();
        // Largest first (a stable sort, so equal areas keep their order), then the first n
        // inside: each inside test walks the whole outline, so only as many as needed.
        tris.sort_by(|a, b| b.0.total_cmp(&a.0));
        tris.into_iter().filter(|(_, c)| self.contains(*c)).take(n).map(|t| t.1).collect()
    }
}

/// 0..n, each once: in order for a short outline, else every 2^k-th, then those halfway
/// between, and so on.
fn scattered(n: usize) -> Vec<usize> {
    if n < 500 {
        return (0..n).collect();
    }
    let mut step = n.next_power_of_two();
    let mut out = vec![0];
    while step > 1 {
        let half = step / 2;
        out.extend((half..n).step_by(step));
        step = half;
    }
    out
}

/// The outline without the points along its straight runs (closer than 1e-12 mm to the line
/// between their neighbours): a spline drawn straight is sampled as densely as a curved one,
/// and the triangulator takes quadratic time over thousands of points in a line (a strip
/// 1e-5 mm wide between two of them ran for minutes).
fn corners(poly: Vec<Vec2>) -> Vec<Vec2> {
    let mut out: Vec<Vec2> = Vec::with_capacity(poly.len());
    // Whether `b` lies on the way from `a` to `c`.
    let between = |a: Vec2, b: Vec2, c: Vec2| {
        let (d, e) = (c - a, b - a);
        let l = d.length();
        l > 0.0 && e.dot(d) > 0.0 && e.dot(d) < l * l && (d.x * e.y - d.y * e.x).abs() < 1e-12 * l
    };
    for (k, &p) in poly.iter().enumerate() {
        if let Some(&a) = out.last()
            && let Some(&c) = poly.get(k + 1)
            && between(a, p, c)
        {
            continue;
        }
        out.push(p);
    }
    out
}

/// Coordinates so tiny they are almost denormal (a seam at u = 1e-48) are refused by the
/// triangulator, which would drop the point and break the outline: flush them to zero.
fn flush(x: f64) -> f64 {
    if x.abs() < 1e-30 { 0.0 } else { x }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_outline_goes_in_scattered_each_point_once() {
        for n in [0, 1, 499, 500, 777, 1024, 1025] {
            let mut s = scattered(n);
            s.sort_unstable();
            assert_eq!(s, (0..n).collect::<Vec<_>>());
        }
    }

    /// A round outline kept as a curve on its face: a point between it and the chords it is
    /// walked by is on the side of the curve.
    #[test]
    fn a_point_is_inside_by_the_curve_not_by_its_chords() {
        use ploceus_geom::Curve;
        let surf = Surface::Plane { frame: ploceus_geom::Frame::WORLD };
        let curve = Curve::Circle { frame: ploceus_geom::Frame::WORLD, radius: 10.0 };
        let round = PCurve::OnSurface { curve, surf, t_c: 0.0, uv_c: v2(10.0, 0.0), slope: 0.0, vslope: 0.0, track: None };
        let loops = vec![vec![(round, 0.0, TAU)]];
        let cache = contain_cache(&loops);
        // (The chords' middles lie 7.5e-4 inside the circle, their ends on it.)
        for k in 0..CONTAIN_N {
            for part in [0.13, 0.5, 0.77] {
                let t = TAU * (k as f64 + part) / CONTAIN_N as f64;
                let at = |r: f64| loops_contain_cached(&loops, &cache, v2(r * t.dcos(), r * t.dsin()));
                assert_eq!((at(9.99999), at(9.9998), at(10.00001), at(10.01)), (Some(true), Some(true), Some(false), Some(false)), "{k} {part}");
            }
        }
    }

    /// A strip 1e-5 mm wide, its long sides sampled 10,000 times each: an answer at once, on
    /// the strip's middle line, not minutes of triangulating points in a line.
    #[test]
    fn a_densely_sampled_sliver_has_a_middle() {
        const N: usize = 10_000;
        let side = |y: f64, back: bool| (0..N).map(move |k| v2(if back { 1.0 - k as f64 / N as f64 } else { k as f64 / N as f64 }, y));
        let poly: Vec<Vec2> = side(0.3, false).chain([v2(1.0, 0.3)]).chain(side(0.3 + 1e-6, true)).chain([v2(0.0, 0.3 + 1e-6)]).collect();
        assert!(corners(poly.clone()).len() <= 6, "{}", corners(poly.clone()).len());
        let f = FacePoly { polys: vec![poly], umin: 0.0, umax: 1.0, vmin: 0.3, vmax: 0.3 + 1e-6, scale: (20.0, 10.0), exact: None, runs: OnceLock::new() };
        let c = f.interior_candidates(8);
        assert!(!c.is_empty() && c.iter().all(|p| p.y > 0.3 && p.y < 0.3 + 1e-6), "{c:?}");
    }
}
