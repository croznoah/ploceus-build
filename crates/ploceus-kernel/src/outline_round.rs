//! The rounded band of a fillet round the whole outline of a flat face whose side walls stand
//! square to it: the fillet's counterpart of the drafted band `outline_bevel` builds for a
//! chamfer (a gear's top or bottom outline, any prism's).
//!
//! A ball of radius r rolling along the outline touches the face and a wall. At depth z below
//! the face the section of what is left is the outline with every side moved square to itself
//! into the material by d = r - sqrt(r^2 - (r - z)^2); neighbouring moved sides are run on or
//! cut back to where they meet, at outside and inside corners alike (each side's round is the
//! region its own ball sweeps; where two sides meet at a sharp corner that is not rounded the
//! two rounds meet in a crease). With psi from 0 at the face to pi/2 at the wall,
//! z = r (1 - cos psi) and d = r (1 - sin psi).
//!
//! Each side's face is exact where it can be: a cylinder along a straight side, a torus about
//! a round side's own axis. Elsewhere (spline sides, and round sides tighter than twice the
//! radius, where the torus would pass through its axis) it is the canal surface swept by the
//! ball: per point of the side a quarter circle, rational quadratic in v through the side moved
//! r on the face, the outline's own corner and the side at depth r, its rows fitted along the
//! side to `FIT_TOL`. The crease where two sides meet follows the meeting point of the moved
//! sides (`draft::corner`) down the round: an exact conic where it is one, else fitted.
//!
//! A side shorter than its neighbours' moves allow (a narrow tooth tip) rounds away part way
//! up: its two creases end at one point, and a crease between its neighbours runs on from
//! there to the face (an offset curve's edge event). Where the moved outline crosses itself
//! instead (a gap narrower than twice the radius) the fillet is refused as too big.
//!
//! A spline side that bends tighter than the radius (a lever's tip) is split where it bends
//! tightest (`tight_points`). The rounds of its two halves run on smoothly into each other up to
//! the move that brings the bend to a point, and from there meet in a crease along the points
//! as far from the one half as from the other (`Meet::fold`).
//!
//! The same band with a straight section (`Band::flat`) is a chamfer's, for the outlines whose
//! sides round away or fold on the way in, which the drafted band cannot follow: planes along
//! straight sides, cones about round ones, ruled strips elsewhere. Its "psi" runs from 0 at the
//! face to 1 at the wall, z = r psi and d = r (1 - psi).

use ploceus_geom::math::Math;
use crate::KernelError;
use crate::draft::{conic, corner_rate, off};
use crate::extrude::{ExtrudeNames, pcurve_on_plane};
use crate::intersect::pcurve_for;
use crate::profile::{Profile, ProfileLoop, Seg};
use crate::sweep::FIT_TOL;
use crate::topo::{Body, EdgeId, ShellId, Tag, VertexId};
use ploceus_geom::{Curve, Frame, PCurve, SplineCurve, SplineSurface, Surface, Vec2, Vec3, v2, v3};
use std::f64::consts::{FRAC_PI_2, FRAC_PI_4, PI, SQRT_2, TAU};
use std::cell::RefCell;
use std::sync::Arc;

/// Where `prev` (near its end) and `cur` (near its start), both moved `d` left, meet, by
/// Newton from the fractions `g`; a smooth joint is the joint moved. None where it does not
/// converge.
fn corner_from(prev: &Seg, cur: &Seg, d: f64, g: (f64, f64)) -> Option<(f64, f64)> {
    let (t_in, t_out) = (off(prev, 1.0, 0.0).1.normalized(), off(cur, 0.0, 0.0).1.normalized());
    if crate::draft::smooth_joint(t_in, t_out) {
        return Some((1.0, 0.0));
    }
    newton_meet(prev, cur, d, g)
}

fn newton_meet(prev: &Seg, cur: &Seg, d: f64, (mut a, mut b): (f64, f64)) -> Option<(f64, f64)> {
    for _ in 0..60 {
        let (pa, da, ..) = off(prev, a, d);
        let (pb, db, ..) = off(cur, b, d);
        let f = pa - pb;
        if f.length() < 1e-13 * (1.0 + pa.length()) {
            return Some((a, b));
        }
        let det = da.cross(db * -1.0);
        if det.abs() < 1e-300 {
            return None;
        }
        let rhs = f * -1.0;
        let (x, y) = (rhs.cross(db * -1.0) / det, da.cross(rhs) / det);
        let k = (0.25 / x.abs().max(y.abs())).min(1.0);
        a += x * k;
        b += y * k;
    }
    None
}

/// `draft::off`, with a spline's bending at its very ends taken from just inside them: a
/// side cut from a longer spline may start a hair's breadth before one of its knots, in a
/// piece too short for its bending to mean anything.
fn off_end(seg: &Seg, s: f64, d: f64) -> (Vec2, Vec2, Vec2, Vec2) {
    const IN: f64 = 1e-9;
    if matches!(seg, Seg::Spline { .. }) && (0.0..=1.0).contains(&s) && !(IN..=1.0 - IN).contains(&s) {
        let (p, c1, n, _) = off(seg, s, 0.0);
        let (.., dn) = off(seg, s.clamp(IN, 1.0 - IN), 0.0);
        return (p + n * d, c1 + dn * d, n, dn);
    }
    off(seg, s, d)
}

/// Cubic pieces through `pts` at `params`, each leaving with `dr` and arriving with `dl`
/// (a piece joins the next only in position where the two differ).
fn hermite_c0(params: &[f64], pts: &[Vec3], dl: &[Vec3], dr: &[Vec3]) -> SplineCurve {
    let n = pts.len();
    let mut ctrl = Vec::with_capacity(3 * n);
    let mut knots = vec![params[0]; 4];
    ctrl.push(pts[0]);
    for i in 0..n - 1 {
        let h = params[i + 1] - params[i];
        ctrl.push(pts[i] + dr[i] * (h / 3.0));
        ctrl.push(pts[i + 1] - dl[i + 1] * (h / 3.0));
        ctrl.push(pts[i + 1]);
        let m = if i + 1 == n - 1 { 4 } else { 3 };
        knots.extend(std::iter::repeat_n(params[i + 1], m));
    }
    SplineCurve::new(3, knots, ctrl, Vec::new(), false, FIT_TOL)
}

/// A point where two polylines that are not neighbours in the loop cross, if any.
fn crossing(lines: &[Vec<Vec2>]) -> Option<Vec2> {
    let n = lines.len();
    let boxes: Vec<(Vec2, Vec2)> = lines.iter().map(|p| p.iter().fold((v2(f64::INFINITY, f64::INFINITY), v2(f64::NEG_INFINITY, f64::NEG_INFINITY)), |(lo, hi), q| (v2(lo.x.min(q.x), lo.y.min(q.y)), v2(hi.x.max(q.x), hi.y.max(q.y))))).collect();
    let cross = |a0: Vec2, a1: Vec2, b0: Vec2, b1: Vec2| (a1 - a0).cross(b0 - a0) * (a1 - a0).cross(b1 - a0) < 0.0 && (b1 - b0).cross(a0 - b0) * (b1 - b0).cross(a1 - b0) < 0.0;
    for i in 0..n {
        for j in i + 2..n {
            if i == 0 && j == n - 1 {
                continue;
            }
            let (a, b) = (boxes[i], boxes[j]);
            if a.1.x < b.0.x || b.1.x < a.0.x || a.1.y < b.0.y || b.1.y < a.0.y {
                continue;
            }
            for w in lines[i].windows(2) {
                for x in lines[j].windows(2) {
                    if cross(w[0], w[1], x[0], x[1]) {
                        return Some(w[0]);
                    }
                }
            }
        }
    }
    None
}

/// Is `p` inside the closed polyline?
fn encloses(line: &[Vec2], p: Vec2) -> bool {
    line.windows(2).filter(|w| (w[0].y > p.y) != (w[1].y > p.y) && p.x < w[0].x + (p.y - w[0].y) / (w[1].y - w[0].y) * (w[1].x - w[0].x)).count() % 2 == 1
}

/// A point where two polylines cross or come nearer than `gap`, if any.
fn too_close(p: &[Vec2], q: &[Vec2], gap: f64) -> Option<Vec2> {
    let to_seg = |x: Vec2, a: Vec2, b: Vec2| {
        let l2 = (b - a).dot(b - a);
        let t = if l2 > 0.0 { ((x - a).dot(b - a) / l2).clamp(0.0, 1.0) } else { 0.0 };
        (a + (b - a) * t).distance(x)
    };
    for w in p.windows(2) {
        for x in q.windows(2) {
            if w[0].x.min(w[1].x) > x[0].x.max(x[1].x) + gap || x[0].x.min(x[1].x) > w[0].x.max(w[1].x) + gap || w[0].y.min(w[1].y) > x[0].y.max(x[1].y) + gap || x[0].y.min(x[1].y) > w[0].y.max(w[1].y) + gap {
                continue;
            }
            let crosses = (w[1] - w[0]).cross(x[0] - w[0]) * (w[1] - w[0]).cross(x[1] - w[0]) < 0.0 && (x[1] - x[0]).cross(w[0] - x[0]) * (x[1] - x[0]).cross(w[1] - x[0]) < 0.0;
            if crosses || to_seg(w[0], x[0], x[1]).min(to_seg(w[1], x[0], x[1])).min(to_seg(x[0], w[0], w[1])).min(to_seg(x[1], w[0], w[1])) < gap {
                return Some(w[0]);
            }
        }
    }
    None
}

/// The move at which `seg` folds back at fraction `s`: its radius there, where it bends towards
/// the material (left); infinite elsewhere.
fn folds_at(seg: &Seg, s: f64) -> f64 {
    let (_, c1, _, dn) = off_end(seg, s, 0.0);
    let shrink = -dn.dot(c1) / c1.dot(c1);
    if shrink > 0.0 { 1.0 / shrink } else { f64::INFINITY }
}

/// The fractions inside a spline side at which it bends tightest towards the material (to the
/// left of travel, or to the right), where that is tighter than `r`.
pub(crate) fn tight_points(seg: &Seg, r: f64, to_left: bool) -> Vec<f64> {
    let rev;
    let seg = if to_left {
        seg
    } else {
        rev = seg.reversed();
        &rev
    };
    let Seg::Spline { curve, t0, t1, .. } = seg else { return Vec::new() };
    let mut nodes: Vec<f64> = curve.breaks(*t0, *t1).iter().map(|k| (k - t0) / (t1 - t0)).filter(|&x| x > 1e-9 && x < 1.0 - 1e-9).collect();
    nodes.extend([0.0, 1.0]);
    nodes.sort_by(f64::total_cmp);
    let mut ss: Vec<f64> = nodes.windows(2).flat_map(|w| (0..12).map(move |k| w[0] + (w[1] - w[0]) * k as f64 / 12.0)).collect();
    ss.push(1.0);
    let at: Vec<f64> = ss.iter().map(|&s| folds_at(seg, s)).collect();
    let mut out: Vec<f64> = Vec::new();
    for k in 1..ss.len() - 1 {
        if !(at[k] < at[k - 1] && at[k] <= at[k + 1]) || at[k] > 1.5 * r {
            continue;
        }
        // The least by golden section (a knot, where the bending turns sharply, included).
        let (mut lo, mut hi) = (ss[k - 1], ss[k + 1]);
        const G: f64 = 0.618_033_988_749_894_9;
        for _ in 0..80 {
            let (x, y) = (hi - G * (hi - lo), lo + G * (hi - lo));
            if folds_at(seg, x) < folds_at(seg, y) { hi = y } else { lo = x }
        }
        let mut s = 0.5 * (lo + hi);
        for &n in &nodes {
            if (n - s).abs() < 1e-6 {
                s = n;
            }
        }
        if s > 1e-6 && s < 1.0 - 1e-6 && folds_at(seg, s) < r * (1.0 - 1e-6) {
            out.push(if to_left { s } else { 1.0 - s });
        }
    }
    out.sort_by(f64::total_cmp);
    out
}

fn left(d: Vec2) -> Vec2 {
    v2(-d.y, d.x)
}

/// The band from the face (`frame`'s z = 0, z pointing into the part) down to depth `r`:
/// `profile` is the walls' section at depth r. Its face at z = 0 is tagged `names.bottom`,
/// the one at depth r `names.top`, each side's round with its segment's role.
/// With `flat` it is a chamfer's band, r wide on the face and on the walls.
pub(crate) fn round_band(frame: &Frame, profile: &Profile, r: f64, flat: bool, names: &ExtrudeNames) -> Result<Body, KernelError> {
    crate::budget::guard(if flat { "bevelling an outline" } else { "rounding an outline" })?;
    let profile = profile.clone().normalized();
    let mut b = Body::default();
    let shell = b.add_shell();
    let bottom_surf = b.add_surface(Surface::Plane { frame: *frame });
    let top_frame = frame.offset(v3(0.0, 0.0, r));
    let top_surf = b.add_surface(Surface::Plane { frame: top_frame });
    let mut bottom_loops = Vec::new();
    let mut top_loops = Vec::new();
    let band = Band { f: frame, r, flat };
    let what = band.what();
    for lp in std::iter::once(&profile.outer).chain(&profile.holes) {
        let ring = band.ring(&mut b, shell, lp, names)?;
        bottom_loops.push(ring.iter().rev().filter_map(|x| x.0.map(|e| (e, !x.2, pcurve_on_plane(&b.edges[e.ix()].curve, frame)))).collect::<Vec<_>>());
        top_loops.push(ring.iter().map(|x| (x.1, x.2, pcurve_on_plane(&b.edges[x.1.ix()].curve, &top_frame))).collect());
    }
    // The rounds of two outlines (a slot beside the rim, two holes) must leave some of the face
    // between them.
    let lines: Vec<Vec<Vec2>> = bottom_loops
        .iter()
        .map(|l| {
            let mut pts: Vec<Vec2> = Vec::new();
            for (e, fwd, pc) in l {
                let ed = &b.edges[e.ix()];
                let n = if matches!(ed.curve, Curve::Line { .. }) { 1 } else { 32 };
                pts.extend((0..n).map(|k| if *fwd { k } else { n - k }).map(|k| pc.eval(ed.t0 + (ed.t1 - ed.t0) * k as f64 / n as f64)));
            }
            pts.extend(pts.first().copied());
            pts
        })
        .collect();
    for i in 0..lines.len() {
        for j in 0..i {
            // (Moved right past each other, they lie clear again, the wrong way about: a hole's
            // line belongs inside the outer one, which comes first, and outside another hole's.)
            let passed = |a: &[Vec2], b: &[Vec2], inside: bool| (!a.is_empty() && encloses(b, a[0]) != inside).then(|| a[0]);
            let swapped = if j == 0 { passed(&lines[i], &lines[0], true) } else { passed(&lines[i], &lines[j], false).or_else(|| passed(&lines[j], &lines[i], false)) };
            if let Some(q) = swapped.or_else(|| too_close(&lines[i], &lines[j], 1e-5)) {
                let q = band.at(q, 0.0);
                return Err(KernelError::new(format!("a {what} of {r} mm does not fit round these outlines: it leaves nothing of the face between two of them near ({:.2}, {:.2}, {:.2})", q.x, q.y, q.z))
                    .place(q)
                    .kind(crate::FaultKind::OutlineTooSmall)
                    .hint("use a smaller radius"));
            }
        }
    }
    b.add_face(shell, bottom_surf, false, Tag::new(names.feature, names.bottom), bottom_loops);
    b.add_face(shell, top_surf, true, Tag::new(names.feature, names.top), top_loops);
    Ok(b)
}

/// What an opening `hole` widens to within `r` of the face, as a solid of its own: `hole` at depth
/// `r` (tagged `names.top`), `r` wider all round on the face (`names.bottom`), the round between.
pub(crate) fn funnel(frame: &Frame, hole: crate::ProfileLoop, r: f64, flat: bool, names: &ExtrudeNames) -> Result<Body, KernelError> {
    crate::budget::guard(if flat { "bevelling an outline" } else { "rounding an outline" })?;
    // (Inside a wide square, so that it is taken as a hole.)
    let wide = hole.segs.iter().flat_map(|g| g.sample(16)).map(|p| p.x.abs().max(p.y.abs())).fold(r, f64::max) * 4.0;
    let profile = Profile { outer: Profile::rect(wide, wide).outer, holes: vec![hole] }.normalized();
    let mut b = Body::default();
    let shell = b.add_shell();
    let top_frame = frame.offset(v3(0.0, 0.0, r));
    let (bottom, top) = (b.add_surface(Surface::Plane { frame: *frame }), b.add_surface(Surface::Plane { frame: top_frame }));
    let ring = Band { f: frame, r, flat }.ring(&mut b, shell, &profile.holes[0], names)?;
    let low = ring.iter().rev().filter_map(|x| x.0.map(|e| (e, !x.2, pcurve_on_plane(&b.edges[e.ix()].curve, frame)))).collect::<Vec<_>>();
    let high = ring.iter().map(|x| (x.1, x.2, pcurve_on_plane(&b.edges[x.1.ix()].curve, &top_frame))).collect::<Vec<_>>();
    // (The rounds as the band's, whose material is on their other side: all turned over after.)
    b.add_face(shell, bottom, true, Tag::new(names.feature, names.bottom), vec![low]);
    b.add_face(shell, top, false, Tag::new(names.feature, names.top), vec![high]);
    Ok(crate::text::reversed(&b))
}

/// The parameter across a canal surface at angle psi from the face.
fn quarter_v(psi: f64) -> f64 {
    let (mut lo, mut hi) = (0.0, 1.0);
    for _ in 0..52 {
        let v: f64 = 0.5 * (lo + hi);
        let m = SQRT_2 * v * (1.0 - v);
        if (v * v + m).datan2((1.0 - v) * (1.0 - v) + m) < psi { lo = v } else { hi = v }
    }
    0.5 * (lo + hi)
}

struct Band<'a> {
    f: &'a Frame,
    r: f64,
    /// A chamfer's: straight across.
    flat: bool,
}

/// The meeting point of two sides moved `d` into the material, followed from the solutions
/// already found: Newton from the nearest, stepping there where it does not converge.
struct Meet<'s> {
    prev: &'s Seg,
    cur: &'s Seg,
    solved: RefCell<Vec<(f64, f64, f64)>>,
    /// Where the sides run on smoothly into each other in a bend that folds within the round:
    /// the move from which on their rounds meet in a crease.
    fold: Option<f64>,
}

impl<'s> Meet<'s> {
    fn new(prev: &'s Seg, cur: &'s Seg, d: f64, a: f64, b: f64) -> Self {
        let (t_in, t_out) = (off(prev, 1.0, 0.0).1.normalized(), off(cur, 0.0, 0.0).1.normalized());
        let smooth = d == 0.0 && crate::draft::smooth_joint(t_in, t_out);
        // (An arc folds all along at once: it rounds away as a side.)
        let of = |s: &Seg, x: f64| if matches!(s, Seg::Spline { .. }) { folds_at(s, x) } else { f64::INFINITY };
        let fold = Some(of(prev, 1.0).min(of(cur, 0.0))).filter(|f| smooth && f.is_finite());
        Meet { prev, cur, solved: RefCell::new(vec![(d, a, b)]), fold }
    }

    /// Past `fold`: the point `d` from both sides (the fractions of its feet on them).
    fn folded(&self, d: f64) -> Result<(f64, f64, Vec2), KernelError> {
        let f = self.fold.expect("folds");
        let joint = (1.0, 0.0, off(self.cur, 0.0, d).0);
        // Barely past it the crease is on the joint's own normal, to well under rounding.
        if d - f < 1e-6 * f {
            return Ok(joint);
        }
        let good = |g: (f64, f64)| g.0 < 1.0 && g.1 > 0.0 && g.0 > -1.0 && g.1 < 2.0;
        let near = self.solved.borrow().iter().copied().filter(|x| x.0 > f && x.2 > 0.0).min_by(|x, y| (x.0 - d).abs().total_cmp(&(y.0 - d).abs()));
        if let Some(n) = near
            && (n.0 - d).abs() < 0.25 * (n.0 - f).min(d - f)
            && let Some(g) = newton_meet(self.prev, self.cur, d, (n.1, n.2))
            && good(g)
            && g.1 > 0.3 * n.2
        {
            self.solved.borrow_mut().push((d, g.0, g.1));
            return Ok((g.0, g.1, off(self.cur, g.1, d).0));
        }
        // The nearest point of `prev` to p: its fraction and how far.
        let foot = |p: Vec2| -> (f64, f64) {
            let dist = |s: f64| off(self.prev, s, 0.0).0.distance(p);
            const N: usize = 96;
            // (Closer together towards the joint.)
            let at = |k: usize| 1.0 - 2.0 * (k as f64 / N as f64).powi(3);
            let k = (0..=N).min_by(|&x, &y| dist(at(x)).total_cmp(&dist(at(y)))).expect("samples");
            let (mut lo, mut hi) = (at((k + 1).min(N)), at(k.saturating_sub(1)));
            const G: f64 = 0.618_033_988_749_894_9;
            for _ in 0..50 {
                let (x, y) = (hi - G * (hi - lo), lo + G * (hi - lo));
                if dist(x) < dist(y) { hi = y } else { lo = x }
            }
            let s = 0.5 * (lo + hi);
            (s, dist(s))
        };
        // Moved d, `cur` starts out nearer than d to `prev`; the crease is where it no longer is.
        let gap = |b: f64| foot(off(self.cur, b, d).0).1 - d;
        let mut lo = None;
        let mut hi = None;
        for k in 0..=68 {
            let b = 2f64.dpowf(-16.0 + 0.25 * k as f64);
            let g = gap(b);
            if g < -1e-12 * (1.0 + d) {
                lo = Some(b);
            } else if lo.is_some() {
                hi = Some(b);
                break;
            } else if g > 1e-10 * (1.0 + d) {
                // It leaves the joint by less than this can tell.
                return Ok(joint);
            }
        }
        let Some(mut lo) = lo else { return Ok(joint) };
        let mut hi = hi.ok_or_else(|| KernelError::new("the crease in a bend tighter than the round could not be followed"))?;
        for _ in 0..40 {
            let m = 0.5 * (lo + hi);
            if gap(m) < 0.0 { lo = m } else { hi = m }
        }
        let b = 0.5 * (lo + hi);
        let g = (foot(off(self.cur, b, d).0).0, b);
        let g = newton_meet(self.prev, self.cur, d, g).filter(|x| good(*x) && (x.1 - b).abs() < 0.1 * b).unwrap_or(g);
        self.solved.borrow_mut().push((d, g.0, g.1));
        Ok((g.0, g.1, off(self.cur, g.1, d).0))
    }

    /// The fractions along `prev` and `cur` where the two meet moved `d`, and the point.
    fn at(&self, d: f64) -> Result<(f64, f64, Vec2), KernelError> {
        if let Some(f) = self.fold {
            return if d <= f { Ok((1.0, 0.0, off(self.cur, 0.0, d).0)) } else { self.folded(d) };
        }
        let near = self.solved.borrow().iter().copied().min_by(|x, y| (x.0 - d).abs().total_cmp(&(y.0 - d).abs())).expect("one solution");
        for m in [1usize, 8, 64] {
            let mut g = Some((near.1, near.2));
            for k in 1..=m {
                let dk = near.0 + (d - near.0) * k as f64 / m as f64;
                g = g.and_then(|g| corner_from(self.prev, self.cur, dk, g));
            }
            if let Some(g) = g {
                self.solved.borrow_mut().push((d, g.0, g.1));
                return Ok((g.0, g.1, off(self.cur, g.1, d).0));
            }
        }
        Err(KernelError::new("the corner where two rounds meet could not be followed"))
    }
}

/// Where two sides' rounds meet, over the moves `lo..hi` (from the wall towards the face):
/// sides `a` (before) and `b` (after), from vertex `v_lo` to `v_hi`.
struct Crease<'s> {
    a: usize,
    b: usize,
    m: Meet<'s>,
    lo: f64,
    hi: f64,
    v_lo: VertexId,
    v_hi: Option<VertexId>,
    edge: Option<EdgeId>,
}

impl Band<'_> {
    fn what(&self) -> &'static str {
        if self.flat { "chamfer" } else { "fillet" }
    }
    fn d(&self, psi: f64) -> f64 {
        self.r * (1.0 - if self.flat { psi } else { psi.dsin() })
    }
    fn z(&self, psi: f64) -> f64 {
        self.r * if self.flat { psi } else { 1.0 - psi.dcos() }
    }
    /// How fast the move and the depth change with psi.
    fn rates(&self, psi: f64) -> (f64, f64) {
        if self.flat { (-self.r, self.r) } else { (-self.r * psi.dcos(), self.r * psi.dsin()) }
    }
    /// psi where the sides are moved `d`.
    fn psi(&self, d: f64) -> f64 {
        let x = (1.0 - d / self.r).clamp(-1.0, 1.0);
        if self.flat { x } else { x.dasin() }
    }
    /// psi at the wall.
    fn psi_wall(&self) -> f64 {
        if self.flat { 1.0 } else { FRAC_PI_2 }
    }
    /// A crease's parameter at psi, and back: tan(psi / 2) round a ball, else psi.
    fn param(&self, psi: f64) -> f64 {
        if self.flat { psi } else { (psi / 2.0).dtan() }
    }
    fn psi_at(&self, t: f64) -> f64 {
        if self.flat { t } else { 2.0 * t.datan() }
    }
    /// The parameter across a spline side's surface at psi.
    fn across(&self, psi: f64) -> f64 {
        if self.flat { psi } else { quarter_v(psi) }
    }
    fn at(&self, p: Vec2, z: f64) -> Vec3 {
        self.f.to_world(v3(p.x, p.y, z))
    }
    fn dir(&self, p: Vec2, z: f64) -> Vec3 {
        self.f.dir_to_world(v3(p.x, p.y, z))
    }

    /// The crease `c` as an edge, from its face end (psi small) to its wall end.
    fn crease_edge(&self, b: &mut Body, c: &Crease) -> Result<EdgeId, KernelError> {
        let (prev, cur, m) = (c.m.prev, c.m.cur, &c.m);
        let (va, vz) = (c.v_hi.expect("closed crease"), c.v_lo);
        let point = |psi: f64| -> Result<(Vec3, Vec3), KernelError> {
            let d = self.d(psi);
            let (sp, sc, pt) = m.at(d)?;
            // (In a bend: as far from the one side as from the other.)
            let rate = if m.fold.is_some() {
                let (na, nb) = (off(prev, sp, 0.0).2, off(cur, sc, 0.0).2);
                (na + nb) * (1.0 / (1.0 + na.dot(nb)))
            } else {
                corner_rate(prev, cur, sp, sc, d)
            } * self.rates(psi).0;
            Ok((self.at(pt, self.z(psi)), self.dir(rate, self.rates(psi).1)))
        };
        let (pa, pz) = (self.psi(c.hi), self.psi(c.lo));
        let (p, q) = (b.vertices[va.ix()].point, b.vertices[vz.ix()].point);
        let scale = p.length().max(q.length()).max(1.0);
        let shifted = |x: f64| point(pa + x);
        let bent = m.fold.filter(|&f| f > c.lo && f < c.hi);
        // Between straight sides a chamfer's crease is straight.
        if self.flat && matches!((prev, cur), (Seg::Line { .. }, Seg::Line { .. })) {
            let len = p.distance(q);
            return Ok(b.add_edge(Curve::Line { origin: p, dir: (q - p) * (1.0 / len) }, 0.0, len, va, vz));
        }
        if bent.is_none()
            && let Some(cv) = conic(&shifted, pz - pa, scale)?
        {
            return Ok(b.add_edge(Curve::Spline(Arc::new(cv)), 0.0, 1.0, va, vz));
        }
        // The path in t = tan(psi / 2), where the depth and the move are rational quadratics
        // (z (1 + t^2) = 2 r t^2, d (1 + t^2) = r (1 - t)^2): fitted as a rational cubic with
        // weight 1 + t^2, its numerator cubic pieces through the path times the weight, each
        // halved until within tolerance. (Between straight sides the corner moves with d along
        // a line, and the path is exactly the conic found above.)
        let hom = |t: f64| -> Result<([f64; 4], [f64; 4]), KernelError> {
            let (pt, dp) = point(self.psi_at(t))?;
            if self.flat {
                return Ok(([pt.x, pt.y, pt.z, 1.0], [dp.x, dp.y, dp.z, 0.0]));
            }
            let dp = dp * (2.0 / (1.0 + t * t));
            let w = 1.0 + t * t;
            let (x, dx) = (pt * w, dp * w + pt * (2.0 * t));
            Ok(([x.x, x.y, x.z, w], [dx.x, dx.y, dx.z, 2.0 * t]))
        };
        let pt_of = |h: [f64; 4]| v3(h[0] / h[3], h[1] / h[3], h[2] / h[3]);
        let bez = |a: &(f64, [f64; 4], [f64; 4]), z: &(f64, [f64; 4], [f64; 4]), f: f64| {
            let w = z.0 - a.0;
            let g = 1.0 - f;
            let mut o = [0.0; 4];
            for k in 0..4 {
                let (p0, p1, p2, p3) = (a.1[k], a.1[k] + a.2[k] * (w / 3.0), z.1[k] - z.2[k] * (w / 3.0), z.1[k]);
                o[k] = p0 * (g * g * g) + p1 * (3.0 * g * g * f) + p2 * (3.0 * g * f * f) + p3 * (f * f * f);
            }
            pt_of(o)
        };
        let node = |t: f64, at: Option<Vec3>| -> Result<(f64, [f64; 4], [f64; 4]), KernelError> {
            let (mut x, dx) = hom(t)?;
            // The ends exactly on the vertices.
            if let Some(v) = at {
                (x[0], x[1], x[2]) = (v.x * x[3], v.y * x[3], v.z * x[3]);
            }
            Ok((t, x, dx))
        };
        let (ta, tz) = (self.param(pa), self.param(pz));
        let mut done = vec![node(ta, Some(p))?];
        let mut todo = vec![node(tz, Some(q))?];
        if let Some(f) = bent {
            todo.push(node(self.param(self.psi(f)), None)?);
        }
        while let Some(z) = todo.last().copied() {
            let a = *done.last().expect("a start");
            let mut err: f64 = 0.0;
            for f in [0.25, 0.5, 0.75] {
                let t = a.0 + (z.0 - a.0) * f;
                err = err.max(bez(&a, &z, f).distance(point(self.psi_at(t))?.0));
            }
            if err < 0.25 * FIT_TOL {
                done.push(z);
                todo.pop();
            } else if z.0 - a.0 < (tz - ta) / 4096.0 {
                return Err(KernelError::new("the crease where two rounds meet could not be fitted"));
            } else {
                todo.push(node(0.5 * (a.0 + z.0), None)?);
            }
        }
        // Cubic Bezier pieces joined at their ends (knots of multiplicity 3).
        let mut ctrl: Vec<[f64; 4]> = vec![done[0].1];
        let mut knots = vec![ta; 4];
        for (k, w) in done.windows(2).enumerate() {
            let hh = w[1].0 - w[0].0;
            let (mut p1, mut p2) = ([0.0; 4], [0.0; 4]);
            for x in 0..4 {
                p1[x] = w[0].1[x] + w[0].2[x] * (hh / 3.0);
                p2[x] = w[1].1[x] - w[1].2[x] * (hh / 3.0);
            }
            ctrl.extend([p1, p2, w[1].1]);
            knots.extend(std::iter::repeat_n(w[1].0, if k + 2 == done.len() { 4 } else { 3 }));
        }
        let cv = SplineCurve::new(3, knots, ctrl.iter().map(|h| pt_of(*h)).collect(), ctrl.iter().map(|h| h[3]).collect(), false, FIT_TOL);
        Ok(b.add_edge(Curve::Spline(Arc::new(cv)), ta, tz, va, vz))
    }

    /// The creases of one loop, from the walls (d = 0) to the face (d = r). Where a side
    /// shrinks away to nothing on the way (a narrow tooth tip, a short arc of the flank), its
    /// neighbours meet beyond it: the creases on its two sides end at a point, and one between
    /// the neighbours runs on from there (an offset curve's edge event). Returns the creases
    /// and the sides left at the face, in order.
    fn creases<'s>(&self, b: &mut Body, segs: &'s [Seg]) -> Result<(Vec<Crease<'s>>, Vec<usize>, Vec<usize>), KernelError> {
        let n = segs.len();
        let r = self.r;
        let too_big = |why: &str| KernelError::new(format!("a {} of {r} mm does not fit round this outline: {why}", self.what())).kind(crate::FaultKind::OutlineTooSmall).hint(format!("use a smaller {}", self.what()));
        let vt: Vec<VertexId> = (0..n).map(|i| b.add_vertex(self.at(segs[i].start(), r))).collect();
        let mut cr: Vec<Crease<'s>> = (0..n)
            .map(|i| {
                let p = (i + n - 1) % n;
                Crease { a: p, b: i, m: Meet::new(&segs[p], &segs[i], 0.0, 1.0, 0.0), lo: 0.0, hi: r, v_lo: vt[i], v_hi: None, edge: None }
            })
            .collect();
        let mut active: Vec<usize> = (0..n).collect();
        // The crease on each side's left (start).
        let mut left: Vec<usize> = (0..n).collect();
        // Side i's length (as a fraction, or none left of an arc) between its neighbours'
        // creases, moved d.
        let len = |cr: &[Crease], left: &[usize], i: usize, j: usize, d: f64| -> Result<f64, KernelError> {
            if let Seg::Arc { r: ra, sweep, .. } = &segs[i]
                && ra - sweep.signum() * d <= 1e-9
            {
                return Ok(-1.0);
            }
            Ok(cr[left[j]].m.at(d)?.0 - cr[left[i]].m.at(d)?.1)
        };
        let mut d_cur = 0.0;
        while n >= 3 {
            let na = active.len();
            if na < 3 {
                return Err(too_big("it closes up to nothing"));
            }
            // The first side to round away. (Past where a neighbour rounds away, a side's
            // creases may not be followed: only an error before every side's event stops it.)
            let mut best: Option<(f64, usize)> = None;
            let mut stuck: Option<f64> = None;
            for k in 0..na {
                let (i, j) = (active[k], active[(k + 1) % na]);
                // Nothing left of it where another has just rounded away (a notch in a straight
                // side: its two walls go together).
                if d_cur > 0.0 && len(&cr, &left, i, j, d_cur).is_ok_and(|l| l * segs[i].length() <= 1e-9) {
                    best = Some((d_cur, i));
                    break;
                }
                let mut prev_d = d_cur;
                for q in 1..=8 {
                    if best.is_some_and(|(bd, _)| prev_d >= bd) {
                        break;
                    }
                    let d = d_cur + (r - d_cur) * q as f64 / 8.0;
                    let l = match len(&cr, &left, i, j, d) {
                        Ok(l) => l,
                        Err(_) => {
                            stuck = Some(stuck.map_or(d, |x: f64| x.min(d)));
                            break;
                        }
                    };
                    if l <= 0.0 {
                        let (mut lo, mut hi) = (prev_d, d);
                        for _ in 0..60 {
                            let mid = 0.5 * (lo + hi);
                            if len(&cr, &left, i, j, mid).is_ok_and(|l| l <= 0.0) {
                                hi = mid;
                            } else {
                                lo = mid;
                            }
                        }
                        if best.is_none_or(|(bd, _)| hi < bd) {
                            best = Some((hi, i));
                        }
                        break;
                    }
                    prev_d = d;
                }
            }
            if let Some(x) = stuck
                && best.is_none_or(|(bd, _)| x < bd)
            {
                // Lost where the moved outline crosses itself on the way (a gap between teeth
                // narrower than twice the radius): too big, as a smaller one that crosses is.
                for q in 1..=16 {
                    self.uncrossed(segs, &cr, &active, &left, d_cur + (x - d_cur) * q as f64 / 16.0)?;
                }
                // Two neighbours that no longer meet: what is left between them there (a neck,
                // where an outline comes near itself) has closed.
                let lost = (0..na).map(|k| left[active[k]]).find(|&c| cr[c].m.at(x).is_err());
                let q = lost.map(|c| self.at(segs[cr[c].b].start(), 0.0));
                let mut e = too_big(&match q {
                    Some(q) => format!("near ({:.2}, {:.2}, {:.2}) nothing is left between its two sides, a detail narrower than twice that", q.x, q.y, q.z),
                    None => "nothing is left of it at a detail narrower than twice that".into(),
                });
                if let Some(q) = q {
                    e = e.place(q).num("gap", 0.0);
                }
                return Err(e);
            }
            let Some((ds, i)) = best else { break };
            let ds = if ds > r * (1.0 - 1e-9) { r } else { ds };
            // (Checked between events: at one, sides meet at a point.)
            if ds - d_cur > 1e-6 * r {
                self.uncrossed(segs, &cr, &active, &left, 0.5 * (d_cur + ds))?;
            }
            let k = active.iter().position(|&x| x == i).expect("active");
            let (p, j) = (active[(k + na - 1) % na], active[(k + 1) % na]);
            let (lc, rc) = (left[i], left[j]);
            let (sa, _, x) = cr[lc].m.at(ds)?;
            let (_, sb, _) = cr[rc].m.at(ds)?;
            // (Where another rounded away at the same move, they end at the one point.)
            let v = [lc, rc].into_iter().find(|&c| ds > 0.0 && cr[c].lo == ds).map_or_else(|| b.add_vertex(self.at(x, self.z(self.psi(ds)))), |c| cr[c].v_lo);
            for c in [lc, rc] {
                cr[c].hi = ds;
                cr[c].v_hi = Some(v);
            }
            let (sa, sb) = corner_from(&segs[p], &segs[j], ds, (sa, sb)).ok_or_else(|| too_big("where a side rounds away, its neighbours' rounds could not be followed"))?;
            let at_face = ds >= r;
            cr.push(Crease { a: p, b: j, m: Meet::new(&segs[p], &segs[j], ds, sa, sb), lo: ds, hi: r, v_lo: v, v_hi: at_face.then_some(v), edge: None });
            left[j] = cr.len() - 1;
            active.remove(k);
            d_cur = ds;
        }
        // The corners on the face.
        for k in 0..active.len() {
            let c = left[active[k]];
            if cr[c].v_hi.is_none() {
                let (_, _, x) = cr[c].m.at(r)?;
                cr[c].v_hi = Some(b.add_vertex(self.at(x, 0.0)));
            }
        }
        if active.len() < 3 && n >= 3 || active.iter().any(|&i| len(&cr, &left, i, active[(active.iter().position(|&x| x == i).unwrap() + 1) % active.len()], r).is_ok_and(|l| l <= 0.0) && n > 1) {
            return Err(too_big("it closes up to nothing"));
        }
        // The outline on the face must not cross itself (a gap or a detail narrower than twice
        // the radius); nor before each side rounds away (checked above).
        if d_cur < r {
            self.uncrossed(segs, &cr, &active, &left, 0.5 * (d_cur + r))?;
            self.uncrossed(segs, &cr, &active, &left, r)?;
        }
        for c in &mut cr {
            if c.hi > c.lo {
                c.edge = Some(self.crease_edge(b, c)?);
            }
        }
        Ok((cr, active, left))
    }

    /// Refused where the outline of the sides `active` moved `d` crosses itself.
    fn uncrossed(&self, segs: &[Seg], cr: &[Crease], active: &[usize], left: &[usize], d: f64) -> Result<(), KernelError> {
        let lines: Vec<Vec<Vec2>> = (0..active.len())
            .filter_map(|k| {
                let (i, j) = (active[k], active[(k + 1) % active.len()]);
                let s0 = cr[left[i]].m.at(d).ok()?.1;
                let s1 = cr[left[j]].m.at(d).ok()?.0;
                Some((0..=8).map(|q| off(&segs[i], s0 + (s1 - s0) * q as f64 / 8.0, d).0).collect())
            })
            .collect();
        match crossing(&lines) {
            Some(x) => {
                let p = self.at(x, 0.0);
                Err(KernelError::new(format!(
                    "a {} of {} mm does not fit round this outline: moved in by the round it crosses itself near ({:.2}, {:.2}, {:.2}), where a side bends tighter than the radius or a gap or detail is narrower than twice it",
                    self.what(), self.r, p.x, p.y, p.z
                )).place(p).kind(crate::FaultKind::OutlineTooSmall)
                .hint("use a smaller radius"))
            }
            None => Ok(()),
        }
    }

    /// Side faces of one loop. Returns per side (edge on the face, if the side reaches it;
    /// edge at depth r; forward).
    fn ring(&self, b: &mut Body, shell: ShellId, lp: &ProfileLoop, names: &ExtrudeNames) -> Result<Vec<(Option<EdgeId>, EdgeId, bool)>, KernelError> {
        let segs = &lp.segs;
        let n = segs.len();
        let r = self.r;
        if n == 1 && matches!(&segs[0], Seg::Spline { curve, .. } if curve.closed) {
            return Err(KernelError::new("a closed spline outline is not rounded this way"));
        }
        let (cr, active, left_of) = self.creases(b, segs)?;
        let full = n == 1;
        let mut out = Vec::with_capacity(n);
        for (i, seg) in segs.iter().enumerate() {
            // This side's creases: on its right from the face down, on its left from the wall up.
            let mut right: Vec<&Crease> = cr.iter().filter(|c| c.a == i && c.edge.is_some()).collect();
            right.sort_by(|x, y| y.hi.total_cmp(&x.hi));
            let mut lft: Vec<&Crease> = cr.iter().filter(|c| c.b == i && c.edge.is_some()).collect();
            lft.sort_by(|x, y| x.lo.total_cmp(&y.lo));
            // Where along the side a crease is (moved d).
            // (On its right a crease is the end of side a, on its left the start of side b.)
            let s_on = |c: &Crease, d: f64, on_right: bool| -> Result<f64, KernelError> { c.m.at(d).map(|x| if on_right { x.0 } else { x.1 }) };
            let (st0, st1) = (cr[i].m.at(0.0)?.1, cr[(i + 1) % n].m.at(0.0)?.0);
            let face_s = match active.iter().position(|&x| x == i) {
                Some(k) => {
                    let (lc, rc) = (left_of[i], left_of[active[(k + 1) % active.len()]]);
                    Some((cr[lc].m.at(r)?.1, cr[rc].m.at(r)?.0, cr[lc].v_hi.expect("closed"), cr[rc].v_hi.expect("closed")))
                }
                None => None,
            };
            // The fractions the face spans.
            let (mut lo, mut hi) = (st0.min(st1), st0.max(st1));
            if let Some((s0, s1, ..)) = face_s {
                (lo, hi) = (lo.min(s0), hi.max(s1));
            }
            for (c, on_right) in right.iter().map(|c| (c, true)).chain(lft.iter().map(|c| (c, false))) {
                for q in 0..=4 {
                    let s = s_on(c, c.lo + (c.hi - c.lo) * q as f64 / 4.0, on_right)?;
                    (lo, hi) = (lo.min(s), hi.max(s));
                }
            }
            let (vti, vtj) = (cr[i].v_lo, cr[(i + 1) % n].v_lo);
            let role = seg.role().to_string();
            // Per side: its surface, its edges along it (forward or not), and where a crease
            // at fraction s and angle psi is on it, to unwrap its pcurve next to.
            let (surf, bottom, top, fwd, hint): (Surface, Option<EdgeId>, EdgeId, bool, Box<dyn Fn(f64, f64, Vec3) -> Vec2>) = 'side: { match seg {
                Seg::Line { a, b: bb, .. } => {
                    let t = (*bb - *a).normalized();
                    let nl = left(t);
                    let (zd, nd, ed) = (self.dir(t, 0.0), self.dir(nl, 0.0), self.f.z);
                    let line = |b: &mut Body, va: VertexId, vz: VertexId| {
                        let (pa, pz) = (b.vertices[va.ix()].point, b.vertices[vz.ix()].point);
                        b.add_edge(Curve::Line { origin: pa, dir: zd }, 0.0, pa.distance(pz), va, vz)
                    };
                    let bottom = face_s.map(|(.., va, vz)| line(b, va, vz));
                    let top = line(b, vti, vtj);
                    if self.flat {
                        // Leaning halfway between the wall (-nd) and the face (-ed).
                        let z = (nd + ed).normalized() * -1.0;
                        let surf = Surface::Plane { frame: Frame { origin: self.at(*a, r), x: zd, y: z.cross(zd), z } };
                        let s2 = surf.clone();
                        break 'side (surf, bottom, top, true, Box::new(move |_: f64, _: f64, p: Vec3| s2.project(p)) as Box<dyn Fn(f64, f64, Vec3) -> Vec2>);
                    }
                    let o = self.at(*a + nl * r, r);
                    // The quarter round from the wall (-nd) to the face (-ed) at u from 0.05
                    // to 0.05 + pi/2 (short integrals from the seam).
                    let (bis, uc) = ((nd + ed).normalized() * -1.0, FRAC_PI_4 + 0.05);
                    let x = bis * uc.dcos() - zd.cross(bis) * uc.dsin();
                    let cf = Frame { origin: o, x, y: zd.cross(x), z: zd };
                    let surf = Surface::Cylinder { frame: cf, radius: r };
                    let s2 = surf.clone();
                    let hint = move |_: f64, _: f64, p: Vec3| {
                        let mut uv = s2.project(p);
                        uv.x += ((uc - uv.x) / TAU).round() * TAU;
                        uv
                    };
                    (surf, bottom, top, true, Box::new(hint) as Box<dyn Fn(f64, f64, Vec3) -> Vec2>)
                }
                Seg::Arc { c, r: ra, a0, sweep, .. } if ra - sweep.signum() * r > 1e-3 * r => {
                    let sg = sweep.signum();
                    let major = ra - sg * r;
                    // About the arc's axis, z towards the face; the seam just before the face's
                    // least u (short integrals from it), or behind the arc where the face goes
                    // most of the way round.
                    let zt = -self.f.z;
                    let c0 = match 0.05 + (sweep * (hi - 0.5)).max(sweep * (lo - 0.5)) {
                        c if c + sweep.abs() * (hi - lo) < TAU - 0.1 => c,
                        _ => PI,
                    };
                    let xang = if full { *a0 } else { a0 + sweep / 2.0 + c0 };
                    let x = self.dir(v2(xang.dcos(), xang.dsin()), 0.0);
                    let tf = Frame { origin: self.at(*c, r), x, y: zt.cross(x), z: zt };
                    let surf = if self.flat { Surface::Cone { frame: tf, radius: *ra, half_angle: -sg * FRAC_PI_4 } } else { Surface::Torus { frame: tf, major, minor: r } };
                    // The angle about zt at a fraction along the arc (turning against the
                    // outline's own angles, zt being the face's outward normal).
                    let (sw, full_) = (*sweep, full);
                    let u_at = move |s: f64| {
                        if full_ {
                            if sw < 0.0 { -sw * s } else { TAU - sw * s }
                        } else {
                            c0 - sw * (s - 0.5)
                        }
                    };
                    let fwd = *sweep < 0.0;
                    let circle = |b: &mut Body, z: f64, rad: f64, s0: f64, s1: f64, va: VertexId, vz: VertexId| {
                        let (u0, u1) = (u_at(s0), u_at(s1));
                        let ((u0, u1), (vs, ve)) = if fwd { ((u0, u1), (va, vz)) } else { ((u1, u0), (vz, va)) };
                        b.add_edge(Curve::Circle { frame: Frame { origin: self.at(*c, z), ..tf }, radius: rad }, u0, u1, vs, ve)
                    };
                    let bottom = face_s.map(|(s0, s1, va, vz)| circle(b, 0.0, major, s0, s1, va, vz));
                    let top = circle(b, r, *ra, st0, st1, vti, vtj);
                    let flat = self.flat;
                    let hint = move |s: f64, psi: f64, _: Vec3| v2(u_at(s), if flat { r * (1.0 - psi) } else if sg > 0.0 { FRAC_PI_2 - psi } else { FRAC_PI_2 + psi });
                    (surf, bottom, top, fwd, Box::new(hint) as Box<dyn Fn(f64, f64, Vec3) -> Vec2>)
                }
                _ => {
                    if full {
                        return Err(KernelError::new("a whole circle tighter than twice the radius is not rounded this way").kind(crate::FaultKind::TooTight));
                    }
                    // As far in as the face reaches (a side that rounds away goes no further).
                    let d_top = right.iter().chain(&lft).map(|c| c.hi).fold(if face_s.is_some() { r } else { 0.0 }, f64::max);
                    // How far in the face reaches at a fraction along the side: less beside a
                    // crease in a bend, which leaves out what would fold.
                    let mut folds: Vec<Vec<(f64, f64)>> = Vec::new();
                    for (c, on_right) in right.iter().map(|c| (c, true)).chain(lft.iter().map(|c| (c, false))) {
                        if let Some(f) = c.m.fold.filter(|&f| f < c.hi) {
                            folds.push((0..=48).map(|k| f + (c.hi - f) * (k as f64 / 48.0).powi(2)).map(|d| s_on(c, d, on_right).map(|s| (s, d))).collect::<Result<_, _>>()?);
                        }
                    }
                    let reach = |s: f64| folds.iter().flat_map(|p| p.windows(2)).filter(|w| (w[0].0.min(w[1].0)..=w[0].0.max(w[1].0)).contains(&s)).fold(d_top, |d, w| d.min(w[0].1));
                    let sp = self.canal(seg, lo, hi, &reach)?;
                    let surf = Surface::Spline(Arc::new(sp.clone()));
                    let bottom = face_s.map(|(s0, s1, va, vz)| b.add_edge(Curve::Spline(Arc::new(sp.iso(false, 0.0))), s0, s1, va, vz));
                    let top = b.add_edge(Curve::Spline(Arc::new(sp.iso(false, 1.0))), st0, st1, vti, vtj);
                    let hint = |s: f64, _: f64, _: Vec3| v2(s, 0.5);
                    (surf, bottom, top, true, Box::new(hint) as Box<dyn Fn(f64, f64, Vec3) -> Vec2>)
                }
            } };
            let sid = b.add_surface(surf.clone());
            let fail = || KernelError::new("a round's edge does not lie on its face");
            let pc = |b: &Body, e: EdgeId, h: Vec2| -> Result<PCurve, KernelError> {
                let ed = &b.edges[e.ix()];
                pcurve_for(&ed.curve, &surf, 0.5 * (ed.t0 + ed.t1), h).ok_or_else(fail)
            };
            let mid = |b: &Body, e: EdgeId| {
                let ed = &b.edges[e.ix()];
                ed.curve.eval(0.5 * (ed.t0 + ed.t1))
            };
            let edge_hint = |b: &Body, e: EdgeId, s: f64, psi: f64| -> Vec2 {
                match &surf {
                    Surface::Spline(_) => v2(s, if psi < 0.1 { 0.0 } else { 1.0 }),
                    Surface::Torus { .. } | Surface::Cone { .. } => {
                        let ed = &b.edges[e.ix()];
                        v2(0.5 * (ed.t0 + ed.t1), hint(s, psi, mid(b, e)).y)
                    }
                    _ => hint(s, psi, mid(b, e)),
                }
            };
            let pcb = match bottom {
                Some(e) if matches!(surf, Surface::Spline(_)) => Some((e, PCurve::Line { origin: v2(0.0, 0.0), dir: v2(1.0, 0.0) })),
                Some(e) => Some((e, pc(b, e, edge_hint(b, e, 0.5 * (lo + hi), 0.0))?)),
                None => None,
            };
            let pct = match &surf {
                Surface::Spline(_) => PCurve::Line { origin: v2(0.0, 1.0), dir: v2(1.0, 0.0) },
                _ => pc(b, top, edge_hint(b, top, 0.5 * (st0 + st1), self.psi_wall()))?,
            };
            let crease_pc = |b: &Body, c: &Crease, on_right: bool| -> Result<PCurve, KernelError> {
                let e = c.edge.expect("an edge");
                let dm = 0.5 * (c.lo + c.hi);
                // Where the crease leaves a bend the surface comes to a point: its place on the
                // face is given all along, not searched for.
                if let (Surface::Spline(_), Some(f)) = (&surf, c.m.fold)
                    && f < c.hi
                {
                    let ed = &b.edges[e.ix()];
                    const N: usize = 256;
                    let uv = (0..=N)
                        .map(|k| {
                            let psi = self.psi_at(ed.t0 + (ed.t1 - ed.t0) * k as f64 / N as f64);
                            Ok(v2(s_on(c, self.d(psi).clamp(c.lo, c.hi), on_right)?, self.across(psi)))
                        })
                        .collect::<Result<Vec<_>, KernelError>>()?;
                    let track = ploceus_geom::Track { t0: ed.t0, t1: ed.t1, uv };
                    let t_c = 0.5 * (ed.t0 + ed.t1);
                    return Ok(PCurve::OnSurface { curve: ed.curve.clone(), surf: surf.clone(), t_c, uv_c: track.at(t_c), slope: 0.0, vslope: 0.0, track: Some(Arc::new(track)) });
                }
                pc(b, e, hint(s_on(c, dm, on_right)?, self.psi(dm), mid(b, e)))
            };
            // Outward is from the ball's centre: the cylinder's and torus's own normal; the
            // canal's is checked.
            let sense = match &surf {
                Surface::Spline(sp) => {
                    let u = 0.5 * (st0 + st1);
                    let (p, su, sv) = sp.derivs1(u, 0.5);
                    let centre = self.at(off(seg, u, r).0, r);
                    su.cross(sv).dot(p - centre) > 0.0
                }
                // (A cone's is away from its axis.)
                Surface::Cone { .. } => matches!(seg, Seg::Arc { sweep, .. } if *sweep > 0.0),
                _ => true,
            };
            let mut lp_edges: Vec<(EdgeId, bool, PCurve)> = Vec::new();
            if let Some((e, p)) = pcb {
                lp_edges.push((e, fwd, p));
            }
            for c in &right {
                lp_edges.push((c.edge.expect("an edge"), true, crease_pc(b, c, true)?));
            }
            lp_edges.push((top, !fwd, pct));
            for c in &lft {
                lp_edges.push((c.edge.expect("an edge"), false, crease_pc(b, c, false)?));
            }
            b.add_face(shell, sid, sense, Tag::new(names.feature, &role), vec![lp_edges]);
            out.push((bottom, top, fwd));
        }
        Ok(out)
    }

    /// The canal surface the ball sweeps along `seg` over the fractions `lo..hi` along it:
    /// u is the fraction, v from 0 on the face to 1 on the wall, each v line an exact quarter
    /// circle (rational quadratic) through the side moved r on the face, the outline's own
    /// corner and the side at depth r. Its rows are cubic pieces in u, halved until within
    /// tolerance.
    fn canal(&self, seg: &Seg, lo: f64, hi: f64, reach: &dyn Fn(f64) -> f64) -> Result<SplineSurface, KernelError> {
        let r = self.r;
        let mut nodes = vec![lo, hi, 0.0, 1.0];
        if let Seg::Spline { curve, t0, t1, .. } = seg {
            for k in curve.breaks(*t0, *t1) {
                nodes.push((k - t0) / (t1 - t0));
            }
        }
        nodes.retain(|&s| s >= lo && s <= hi);
        nodes.sort_by(f64::total_cmp);
        nodes.dedup_by(|a, b| (*a - *b).abs() < 1e-12);
        // A piece of the spline shorter than 1e-5 mm at either end (left where it was cut)
        // is taken as straight on from the rest: it may bend sharply, but within 1e-9 mm of
        // a straight line, and only where the corner leaves nothing of the round but its
        // edge on the wall.
        let (mut ca, mut cb) = (f64::NEG_INFINITY, f64::INFINITY);
        if let Seg::Spline { curve, t0, t1, .. } = seg {
            (ca, cb) = (0.0, 1.0);
            let ks: Vec<f64> = curve.breaks(*t0, *t1).iter().map(|k| (k - t0) / (t1 - t0)).collect();
            let len = |a: f64, b: f64| (0..8).map(|k| off(seg, a + (b - a) * k as f64 / 8.0, 0.0).0.distance(off(seg, a + (b - a) * (k + 1) as f64 / 8.0, 0.0).0)).sum::<f64>();
            if std::env::var_os("PLOCEUS_DEBUG_ROUND").is_some() {
                eprintln!("    t {t0}..{t1} ks {:?} knots {:?}", &ks[..ks.len().min(4)], &curve.knots[..curve.knots.len().min(8)]);
            }
            if let Some(&k) = ks.first()
                && len(0.0, k) < 1e-5
            {
                ca = k;
            }
            if let Some(&k) = ks.last()
                && len(k, 1.0) < 1e-5
                && k > ca
            {
                cb = k;
            }
        }
        let off = |seg: &Seg, s: f64, d: f64| -> (Vec2, Vec2, Vec2, Vec2) {
            let e = if s < ca { ca } else if s > cb { cb } else { return off_end(seg, s, d) };
            let (p, c1, n, _) = off_end(seg, e, 0.0);
            (p + c1 * (s - e) + n * d, c1, n, v2(0.0, 0.0))
        };
        // The side moved as far as the face reaches must stay regular (not fold back where it
        // bends tighter than that). (Its rows run on to the side moved r, which may fold:
        // that part is not on the face.)
        for w in nodes.windows(2) {
            for k in 0..=16 {
                let s = w[0] + (w[1] - w[0]) * k as f64 / 16.0;
                let (_, dp, ..) = off(seg, s, reach(s).min(r) * (1.0 - 1e-9));
                if dp.dot(off(seg, s, 0.0).1) <= 0.0 {
                    if std::env::var_os("PLOCEUS_DEBUG_ROUND").is_some() {
                        eprintln!("    fold at s {s} in {lo}..{hi}: {:?} {:?}", dp, off(seg, s, 0.0));
                    }
                    return Err(KernelError::new(format!("a {} of {r} mm does not fit round this outline: a side bends tighter than that", self.what())).kind(crate::FaultKind::OutlineTooSmall).hint("use a smaller radius"));
                }
            }
        }
        // Rows: v = 0 the side moved r on the face, v = 1/2 (weight cos 45) the side on the
        // face, v = 1 the side at depth r. The side moved runs on in its direction across a
        // knot of the spline but changes speed there (its bending jumps): the pieces meet
        // with the derivatives from either side.
        let row = |s: f64, k: usize, side: f64| {
            let (d, z) = [(r, 0.0), (0.0, 0.0), (0.0, r)][k];
            let (p, ..) = off(seg, s, d);
            let (_, dp, ..) = off(seg, s + side * 1e-10, d);
            (self.at(p, z), self.dir(dp, 0.0))
        };
        // Each piece is the cubic through its ends with the rows' own derivatives there, so
        // pieces are halved one by one where they are not yet within tolerance (a uniform
        // halving would multiply the pieces everywhere for one tight bend).
        let piece_err = |a: f64, z: f64, a_node: bool, z_node: bool| {
            let h = z - a;
            let mut err: f64 = 0.0;
            for k in 0..3 {
                let (p0, d0) = (row(a, k, 0.0).0, row(a, k, if a_node { 1.0 } else { 0.0 }).1);
                let (p3, d3) = (row(z, k, 0.0).0, row(z, k, if z_node { -1.0 } else { 0.0 }).1);
                let (p1, p2) = (p0 + d0 * (h / 3.0), p3 - d3 * (h / 3.0));
                for f in [0.25, 0.5, 0.75] {
                    let g = 1.0 - f;
                    let b = p0 * (g * g * g) + p1 * (3.0 * g * g * f) + p2 * (3.0 * g * f * f) + p3 * (f * f * f);
                    err = err.max(b.distance(row(a + h * f, k, 0.0).0));
                }
            }
            err
        };
        let mut ss = vec![nodes[0]];
        let mut at_node = vec![true];
        for w in nodes.windows(2) {
            let mut todo = vec![w[1], 0.5 * (w[0] + w[1])];
            while let Some(&z) = todo.last() {
                let a = *ss.last().expect("a start");
                let (a_node, z_node) = (*at_node.last().expect("a start"), z == w[1]);
                if piece_err(a, z, a_node, z_node) < 0.25 * FIT_TOL {
                    ss.push(z);
                    at_node.push(z_node);
                    todo.pop();
                } else if z - a < (w[1] - w[0]) / 16384.0 && piece_err(a, z, a_node, z_node) < FIT_TOL * r.clamp(1.0, 5.0) {
                    // (A hair of a side cut from a longer curve: what is left there is rounding.)
                    ss.push(z);
                    at_node.push(z_node);
                    todo.pop();
                } else if z - a < (w[1] - w[0]) / 16384.0 || ss.len() > 1 << 14 {
                    return Err(KernelError::new("the round along a spline side could not be fitted"));
                } else {
                    todo.push(0.5 * (a + z));
                }
            }
        }
        if std::env::var_os("PLOCEUS_DEBUG_ROUND").is_some() {
            eprintln!("    canal {} pieces over {} nodes", ss.len() - 1, nodes.len());
        }
        let fit = |k: usize| {
            let pts: Vec<Vec3> = ss.iter().map(|&s| row(s, k, 0.0).0).collect();
            let dl: Vec<Vec3> = ss.iter().zip(&at_node).map(|(&s, &n)| row(s, k, if n { -1.0 } else { 0.0 }).1).collect();
            let dr: Vec<Vec3> = ss.iter().zip(&at_node).map(|(&s, &n)| row(s, k, if n { 1.0 } else { 0.0 }).1).collect();
            hermite_c0(&ss, &pts, &dl, &dr)
        };
        let rows = [fit(0), fit(1), fit(2)];
        if self.flat {
            let nu = rows[0].ctrl.len();
            let ctrl: Vec<Vec3> = (0..nu).flat_map(|i| [rows[0].ctrl[i], rows[2].ctrl[i]]).collect();
            return Ok(SplineSurface::new(3, 1, rows[0].knots.clone(), vec![0.0, 0.0, 1.0, 1.0], nu, 2, ctrl, vec![1.0; 2 * nu], false, false, FIT_TOL));
        }
        let nu = rows[0].ctrl.len();
        let w = 0.5 * SQRT_2;
        let mut ctrl = Vec::with_capacity(3 * nu);
        let mut weights = Vec::with_capacity(3 * nu);
        for i in 0..nu {
            for (q, c) in rows.iter().enumerate() {
                ctrl.push(c.ctrl[i]);
                weights.push(if q == 1 { w } else { 1.0 });
            }
        }
        Ok(SplineSurface::new(3, 2, rows[0].knots.clone(), vec![0.0, 0.0, 0.0, 1.0, 1.0, 1.0], nu, 3, ctrl, weights, false, false, FIT_TOL))
    }
}
