//! Two meshes at many poses: at which do they meet? (The steps of a joint's range.)
//!
//! [`meets`] gives at every pose what `checks::meshes_may_overlap_posed` gives there, and looks
//! first at the motion as a whole. Nearly every pair of parts moves about or along one line, seen
//! from either of the two: a shaft in its bore, a wheel over its base, a drawer in its frame. Then
//!
//! - turning (and advancing) about a line leaves each point's distance from it as it is, so two
//!   triangles whose distances from the line (and places along it) never coincide cannot meet at
//!   any step;
//! - sliding along a line sweeps each triangle through the box it passes over.
//!
//! The triangles that are left are the only ones that can cross, and only they are looked at pose
//! by pose. Most often there are none: one look answers for the whole range.

use ploceus_geom::math::Math;
use crate::checks::{Bvh, Xf, inside_of};
use ploceus_geom::{Frame, Vec3, v3};

/// How the first mesh moves, seen from the second.
enum Way {
    /// About (and along) the line through `at` along `axis`: by `along` (least and most) from
    /// where it is at the first pose. `off`: how far the poses are from exactly that. `lead`: what
    /// it climbs per turn, when that is even.
    Turn { at: Vec3, axis: Vec3, along: (f64, f64), off: f64, lead: Option<f64> },
    /// Straight, by these offsets (their box).
    Slide { lo: Vec3, hi: Vec3 },
}

/// The rigid motion `x`, then `y`.
fn then(x: &Xf, y: &Xf) -> Xf {
    Xf { o: y.point(x.o), x: y.dir(x.x), y: y.dir(x.y), z: y.dir(x.z) }
}

/// The one line all of `to` (the first mesh's coordinates to the second's) move about, if there
/// is one. `reach`: the first mesh's box.
fn way(to: &[Xf], back0: &Xf, reach: (Vec3, Vec3)) -> Option<Way> {
    // From where it is at the first pose to where it is at each.
    let moved: Vec<Xf> = to.iter().map(|t| then(back0, t)).collect();
    // The turn's axis times its sine, and one less its cosine.
    let turn = |m: &Xf| v3(m.y.z - m.z.y, m.z.x - m.x.z, m.x.y - m.y.x) * 0.5;
    let (k, w) = moved.iter().map(turn).enumerate().max_by(|a, b| a.1.length_sq().total_cmp(&b.1.length_sq()))?;
    let corners = |f: &mut dyn FnMut(Vec3)| {
        for c in 0..8 {
            f(to[0].point(v3(if c & 1 == 0 { reach.0.x } else { reach.1.x }, if c & 2 == 0 { reach.0.y } else { reach.1.y }, if c & 4 == 0 { reach.0.z } else { reach.1.z })));
        }
    };
    if w.length() < 1e-5 {
        // No turn worth the name (or a half turn, exactly): a slide, if every corner moves alike.
        let (mut lo, mut hi) = (Vec3::ZERO, Vec3::ZERO);
        for m in &moved {
            corners(&mut |p| {
                let d = m.point(p) - p;
                lo = lo.min(d);
                hi = hi.max(d);
            });
        }
        let straight = moved.iter().all(|m| (m.x - Vec3::X).length() + (m.y - Vec3::Y).length() + (m.z - Vec3::Z).length() < 1e-9);
        return straight.then_some(Way::Slide { lo, hi });
    }
    let (m, s) = (&moved[k], w.length());
    let axis = w / s;
    let cos = (m.x.x + m.y.y + m.z.z - 1.0) * 0.5;
    let less = if cos >= 0.0 { s * s / (1.0 + cos) } else { 1.0 - cos };
    let t = m.o - axis * axis.dot(m.o);
    let at = (t + axis.cross(t) * (s / less)) * 0.5;
    // Every pose keeps the line on itself, all along the mesh.
    let (mut h0, mut h1) = (f64::INFINITY, f64::NEG_INFINITY);
    corners(&mut |p| {
        let h = (p - at).dot(axis);
        h0 = h0.min(h);
        h1 = h1.max(h);
    });
    let (mut along, mut off) = ((0.0f64, 0.0f64), 0.0f64);
    for m in &moved {
        let by = (m.point(at) - at).dot(axis);
        for h in [h0, h1] {
            let p = at + axis * h;
            off = off.max((m.point(p) - p - axis * by).length());
        }
        along = (along.0.min(by), along.1.max(by));
    }
    // A screw: as far along as it has turned, and any number of whole turns.
    let mut lead = None;
    if along.1 - along.0 > 1e-3 {
        let angle = |m: &Xf| turn(m).dot(axis).datan2((m.x.x + m.y.y + m.z.z - 1.0) * 0.5) / std::f64::consts::TAU;
        let by = |m: &Xf| (m.point(at) - at).dot(axis);
        // From two poses close enough together that less than half a turn lies between them.
        let first = moved.windows(2).find_map(|w| {
            let t = (angle(&w[1]) - angle(&w[0])).rem_euclid(1.0);
            let t = if t > 0.5 { t - 1.0 } else { t };
            (t.abs() > 1e-4).then(|| (by(&w[1]) - by(&w[0])) / t)
        });
        // (Found from a short stretch, then from all of it.)
        lead = first.filter(|l| l.abs() > 0.05).and_then(|l| {
            let far = moved.iter().max_by(|a, b| by(a).abs().total_cmp(&by(b).abs()))?;
            let turns = angle(far) + (by(far) / l - angle(far)).round();
            let l = by(far) / turns;
            let even = l.is_finite() && moved.iter().all(|m| {
                let miss = by(m) - l * angle(m);
                (miss - l * (miss / l).round()).abs() < 1e-7
            });
            even.then_some(l)
        });
    }
    (off < 1e-6).then_some(Way::Turn { at, axis, along, off, lead })
}

/// Least and most distance from the line; least and most place along it; and the same along it
/// less what a thread of the motion's lead climbs to there (a full turn of the numbers when the
/// motion climbs none).
type Ring = [f64; 6];

/// Rings are kept to this many millimetres, outward: what is alike round the line is then the same.
const GRAIN: f64 = 1e-5;

/// The line a mesh turns about, and how far it climbs on the way.
struct Line {
    at: Vec3,
    axis: Vec3,
    x: Vec3,
    y: Vec3,
    /// Per turn, when it climbs evenly.
    lead: Option<f64>,
    pad: f64,
}

/// A triangle, or a piece of one: its corners across the line and along it.
#[derive(Clone, Copy)]
struct Piece {
    p: [Vec3; 3],
    tri: u32,
}

impl Line {
    fn pieces(&self, m: &ploceus_kernel::Mesh, to: Option<&Xf>) -> Vec<Piece> {
        let flat: Vec<Vec3> = m
            .positions
            .iter()
            .map(|&p| {
                let d = to.map_or(p, |t| t.point(p)) - self.at;
                v3(d.dot(self.x), d.dot(self.y), d.dot(self.axis))
            })
            .collect();
        m.triangles.iter().enumerate().map(|(i, t)| Piece { p: t.map(|k| flat[k as usize]), tri: i as u32 }).collect()
    }

    /// The ring a piece passes through as it goes round, moved `along` besides.
    fn ring(&self, piece: &Piece, along: (f64, f64)) -> Ring {
        let p = &piece.p;
        let out = |a: f64| (a / GRAIN).floor() * GRAIN;
        let far = p.iter().map(|q| q.x * q.x + q.y * q.y).fold(0.0, f64::max).sqrt();
        // Nearest: on a side, or nothing when the line goes through the triangle.
        let mut near = f64::INFINITY;
        let (mut left, mut right, mut area) = (false, false, 0.0f64);
        for k in 0..3 {
            let (a, b) = (p[k], p[(k + 1) % 3]);
            let (dx, dy) = (b.x - a.x, b.y - a.y);
            let l = dx * dx + dy * dy;
            let s = if l > 0.0 { (-(a.x * dx + a.y * dy) / l).clamp(0.0, 1.0) } else { 0.0 };
            let (qx, qy) = (a.x + dx * s, a.y + dy * s);
            near = near.min(qx * qx + qy * qy);
            let side = a.x * b.y - a.y * b.x;
            left |= side > 0.0;
            right |= side < 0.0;
            area += side;
        }
        // (One seen edge on is as near as its nearest side.)
        let near = if (left && right) || area.abs() < 1e-9 { near.sqrt() } else { 0.0 };
        let lo = p[0].z.min(p[1].z).min(p[2].z);
        let hi = p[0].z.max(p[1].z).max(p[2].z);
        let pad = self.pad;
        let (mut t0, mut t1) = (0.0, f64::INFINITY);
        if let Some(lead) = self.lead
            && near > 1e-6
        {
            let half = |a: f64| if a > std::f64::consts::PI { a - std::f64::consts::TAU } else if a < -std::f64::consts::PI { a + std::f64::consts::TAU } else { a };
            let a = p.map(|q| q.y.datan2(q.x));
            let (d1, d2) = (half(a[1] - a[0]), half(a[2] - a[0]));
            let (d0, d3) = (d1.min(d2).min(0.0), d1.max(d2).max(0.0));
            let k = lead / std::f64::consts::TAU;
            let (c0, c1) = (k * (a[0] + d0), k * (a[0] + d3));
            let (l, h) = (lo - c0.max(c1) - pad, hi - c0.min(c1) + pad);
            let whole = lead.abs();
            if d3 - d0 < 3.0 && h - l < whole {
                t0 = out(l.rem_euclid(whole));
                t1 = -out(-(t0 + (h - l) + GRAIN));
            }
        }
        [out(near - pad), -out(-far - pad), out(lo + along.0 - pad), -out(-hi - along.1 - pad), t0, t1]
    }
}

/// How large a piece's ring is.
fn width(r: &Ring) -> f64 {
    (r[1] - r[0]).max(r[3] - r[2])
}

fn touch(a: &Ring, b: &Ring) -> bool {
    a[0] <= b[1] && b[0] <= a[1] && a[2] <= b[3] && b[2] <= a[3] && a[4] <= b[5] && b[4] <= a[5]
}

fn hull(a: &Ring, b: &Ring) -> Ring {
    [a[0].min(b[0]), a[1].max(b[1]), a[2].min(b[2]), a[3].max(b[3]), a[4].min(b[4]), a[5].max(b[5])]
}

const NOTHING: Ring = [f64::INFINITY, f64::NEG_INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::INFINITY, f64::NEG_INFINITY];

/// Rings in a tree (its halves at `2k + 1` and `2k + 2`), for whether any touches a given one.
struct Rings {
    items: Vec<Ring>,
    nodes: Vec<Ring>,
}

impl Rings {
    fn new(mut items: Vec<Ring>) -> Rings {
        let mut nodes = Vec::new();
        if !items.is_empty() {
            let n = items.len();
            Self::part(&mut items, 0, n, 0, &mut nodes);
        }
        Rings { items, nodes }
    }
    fn part(items: &mut [Ring], from: usize, to: usize, k: usize, nodes: &mut Vec<Ring>) {
        if nodes.len() <= k {
            nodes.resize(k + 1, NOTHING);
        }
        let b = items[from..to].iter().fold(NOTHING, |b, r| hull(&b, r));
        nodes[k] = b;
        if to - from <= 4 {
            return;
        }
        let size = |c: usize| if b[c + 1].is_finite() { b[c + 1] - b[c] } else { 0.0 };
        let c = [0, 2, 4].into_iter().max_by(|&x, &y| size(x).total_cmp(&size(y))).expect("three");
        let half = (from + to) / 2;
        items[from..to].select_nth_unstable_by(half - from, |a, b| (a[c] + a[c + 1]).total_cmp(&(b[c] + b[c + 1])));
        Self::part(items, from, half, 2 * k + 1, nodes);
        Self::part(items, half, to, 2 * k + 2, nodes);
    }
    /// `lead`: a turn of the thread's climb, by which the last two numbers go round.
    fn any(&self, r: &Ring, lead: f64) -> bool {
        if self.items.is_empty() {
            return false;
        }
        let at = |by: f64| self.look(&[r[0], r[1], r[2], r[3], r[4] + by, r[5] + by], 0, self.items.len(), 0);
        at(0.0) || (lead > 0.0 && r[5].is_finite() && (at(-lead) || at(lead)))
    }
    fn look(&self, r: &Ring, from: usize, to: usize, k: usize) -> bool {
        if !touch(&self.nodes[k], r) {
            return false;
        }
        if to - from <= 4 {
            return self.items[from..to].iter().any(|i| touch(i, r));
        }
        let half = (from + to) / 2;
        self.look(r, from, half, 2 * k + 1) || self.look(r, half, to, 2 * k + 2)
    }
}

/// Rings with most repeats left out, and which of them each piece's is.
fn once(all: &[Ring], within: &Ring) -> (Vec<Ring>, Vec<u32>) {
    const SLOTS: usize = 1 << 12;
    let mut seen = vec![u32::MAX; SLOTS];
    let mut out: Vec<Ring> = Vec::new();
    let which = all
        .iter()
        .map(|r| {
            if !touch(&[r[0], r[1], r[2], r[3], 0.0, f64::INFINITY], within) {
                return u32::MAX;
            }
            let h = r.iter().fold(0u64, |h, x| (h ^ x.to_bits()).wrapping_mul(0x9e37_79b9_7f4a_7c15).rotate_left(29));
            let slot = &mut seen[(h >> 40) as usize % SLOTS];
            if *slot == u32::MAX || out[*slot as usize] != *r {
                *slot = out.len() as u32;
                out.push(*r);
            }
            *slot
        })
        .collect();
    (out, which)
}

/// The pieces of each mesh whose rings touch one of the other's.
fn mates(ra: &[Ring], rb: &[Ring], lead: f64) -> (Vec<bool>, Vec<bool>) {
    let all = |r: &[Ring]| {
        let b = r.iter().fold(NOTHING, |b, r| hull(&b, r));
        [b[0], b[1], b[2], b[3], 0.0, f64::INFINITY]
    };
    let (ua, wa) = once(ra, &all(rb));
    let (ub, wb) = once(rb, &all(ra));
    let (ta, tb) = (Rings::new(ua.clone()), Rings::new(ub.clone()));
    let (ma, mb): (Vec<bool>, Vec<bool>) = (ua.iter().map(|r| tb.any(r, lead)).collect(), ub.iter().map(|r| ta.any(r, lead)).collect());
    let of = |m: &[bool], w: &[u32]| w.iter().map(|&i| i != u32::MAX && m[i as usize]).collect();
    (of(&ma, &wa), of(&mb, &wb))
}

/// Pieces no larger than this (mm) are not cut further to tell two meshes apart.
const FINEST: f64 = 0.03;

/// The triangles of each mesh that may cross one of the other's as the first goes round `line`.
/// A long triangle's ring covers far more than the triangle passes through: those that touch are
/// cut in two, over and over, and only what still touches is kept.
fn ring_mates(line: &Line, a: &Bvh, to: &Xf, along: (f64, f64), b: &Bvh) -> (Vec<bool>, Vec<bool>) {
    let (na, nb) = (a.m.triangles.len(), b.m.triangles.len());
    let (mut pa, mut pb) = (line.pieces(&a.m, Some(to)), line.pieces(&b.m, None));
    let lead = line.lead.map_or(0.0, f64::abs);
    let (mut ra, mut rb): (Vec<Ring>, Vec<Ring>) = (pa.iter().map(|p| line.ring(p, along)).collect(), pb.iter().map(|p| line.ring(p, (0.0, 0.0))).collect());
    let most = 30_000 + (na + nb) / 2;
    let mut size = f64::INFINITY;
    // Triangles left before, and how often cutting has cleared few of them.
    let (mut before, mut idle) = (usize::MAX, 0);
    loop {
        let (ka, kb) = mates(&ra, &rb, lead);
        for (p, r, k) in [(&mut pa, &mut ra, ka), (&mut pb, &mut rb, kb)] {
            let mut i = k.iter();
            p.retain(|_| *i.next().expect("a flag each"));
            let mut i = k.iter();
            r.retain(|_| *i.next().expect("a flag each"));
        }
        let widest = ra.iter().chain(&rb).map(width).fold(0.0, f64::max);
        if pa.is_empty() || pb.is_empty() || widest <= FINEST || pa.len() + pb.len() > most {
            break;
        }
        let whole = |p: &[Piece]| p.iter().map(|q| q.tri).collect::<std::collections::HashSet<_>>().len();
        let now = whole(&pa) + whole(&pb);
        idle = if now as f64 > before as f64 * 0.85 { idle + 1 } else { 0 };
        if idle == 2 {
            break;
        }
        before = now;
        size = (size.min(widest) * 0.5).max(FINEST);
        for (p, r, along) in [(&mut pa, &mut ra, along), (&mut pb, &mut rb, (0.0, 0.0))] {
            for i in 0..p.len() {
                if width(&r[i]) <= size {
                    continue;
                }
                let q = p[i];
                let long = |k: usize| (q.p[k] - q.p[(k + 1) % 3]).length_sq();
                let k = (0..3).max_by(|&x, &y| long(x).total_cmp(&long(y))).expect("three sides");
                let mid = (q.p[k] + q.p[(k + 1) % 3]) * 0.5;
                let (mut x, mut y) = (q, q);
                x.p[(k + 1) % 3] = mid;
                y.p[k] = mid;
                p[i] = x;
                r[i] = line.ring(&x, along);
                p.push(y);
                r.push(line.ring(&y, along));
            }
        }
    }
    let of = |p: &[Piece], n: usize| {
        let mut k = vec![false; n];
        p.iter().for_each(|q| k[q.tri as usize] = true);
        k
    };
    if pb.is_empty() || pa.is_empty() {
        return (vec![false; na], vec![false; nb]);
    }
    (of(&pa, na), of(&pb, nb))
}

/// The triangles of `src` that, moved by `to` and then anywhere from `lo` to `hi`, pass through
/// the box of one of `dst`'s.
fn slide_mates(src: &Bvh, dst: &Bvh, to: &Xf, lo: Vec3, hi: Vec3) -> Vec<bool> {
    let pad = v3(1e-6, 1e-6, 1e-6);
    let mut out = vec![false; src.m.triangles.len()];
    src.each_leaf(
        |a, b| {
            let (a, b) = to.aabb(a, b);
            dst.any_box(a + lo - pad, b + hi + pad)
        },
        |t| {
            let p = src.m.triangles[t].map(|i| to.point(src.m.positions[i as usize]));
            out[t] = dst.any_box(p[0].min(p[1]).min(p[2]) + lo - pad, p[0].max(p[1]).max(p[2]) + hi + pad);
        },
    );
    out
}

/// The mesh of the triangles kept, in a tree of its own.
fn only(t: &Bvh, keep: &[bool]) -> Bvh {
    let (mut triangles, mut tri_face) = (Vec::new(), Vec::new());
    for (i, _) in keep.iter().enumerate().filter(|k| *k.1) {
        triangles.push(t.m.triangles[i]);
        tri_face.push(t.m.tri_face[i]);
    }
    Bvh::new(ploceus_kernel::Mesh { positions: t.m.positions.clone(), triangles, tri_face })
}

/// What of the two meshes can cross at some pose. `None`: nothing of them.
enum Left {
    All,
    Some(Box<(Bvh, Bvh)>),
    Nothing,
}

fn left(ta: &Bvh, tb: &Bvh, to: &[Xf], back: &[Xf]) -> Left {
    let (ka, kb) = match way(to, &back[0], ta.bounds()) {
        None => return Left::All,
        Some(Way::Turn { at, axis, along, off, lead }) => {
            let x = axis.any_perpendicular().normalized();
            ring_mates(&Line { at, axis, x, y: axis.cross(x), lead, pad: 1e-6 + 4.0 * off }, ta, &to[0], along, tb)
        }
        Some(Way::Slide { lo, hi }) => {
            // Seen from the first mesh, the second moves the other way.
            let (mut l, mut h) = (Vec3::ZERO, Vec3::ZERO);
            for c in 0..8 {
                let d = -back[0].dir(v3(if c & 1 == 0 { lo.x } else { hi.x }, if c & 2 == 0 { lo.y } else { hi.y }, if c & 4 == 0 { lo.z } else { hi.z }));
                (l, h) = (l.min(d), h.max(d));
            }
            (slide_mates(ta, tb, &to[0], lo, hi), slide_mates(tb, ta, &back[0], l, h))
        }
    };
    let n = |k: &[bool]| k.iter().filter(|k| **k).count();
    let (na, nb) = (n(&ka), n(&kb));
    if na == 0 || nb == 0 {
        Left::Nothing
    } else if 10 * (na + nb) > 8 * (ka.len() + kb.len()) {
        Left::All
    } else {
        Left::Some(Box::new((only(ta, &ka), only(tb, &kb))))
    }
}

/// Whether the two meshes may share space at each of `n` poses: `meshes_may_overlap_posed` at each.
pub(crate) fn meets(ta: &Bvh, tb: &Bvh, n: usize, pose: impl Fn(usize) -> (Frame, Frame)) -> Vec<bool> {
    if ta.m.triangles.is_empty() || tb.m.triangles.is_empty() {
        return vec![false; n];
    }
    let poses: Vec<(Frame, Frame)> = (0..n).map(pose).collect();
    let to: Vec<Xf> = poses.iter().map(|(a, b)| Xf::between(a, b)).collect();
    let back: Vec<Xf> = poses.iter().map(|(a, b)| Xf::between(b, a)).collect();
    let near: Vec<usize> = (0..n).filter(|&k| to[k].boxes_meet(ta, tb)).collect();
    let mut out = vec![false; n];
    if near.is_empty() {
        return out;
    }
    // (A look at the whole motion costs about what two poses do.)
    let left = if near.len() > 3 { left(ta, tb, &to, &back) } else { Left::All };
    let (a, b) = match &left {
        Left::All => (ta, tb),
        Left::Some(x) => (&x.0, &x.1),
        Left::Nothing => {
            near.iter().for_each(|&k| out[k] = inside_of(ta, tb, &to[k]) || inside_of(tb, ta, &back[k]));
            return out;
        }
    };
    // A few runs of poses, for the threads to share.
    let runs: Vec<&[usize]> = near.chunks(near.len().div_ceil(2 * ploceus_kernel::par::threads()).max(8)).collect();
    let met = ploceus_kernel::par::map(&runs, |ks| {
        let of = |x: &[Xf]| ks.iter().map(|&k| x[k]).collect::<Vec<Xf>>();
        let mut hit = vec![false; ks.len()];
        crate::checks::Crossing { a, b, to: &of(&to), back: &of(&back), hit: &mut hit, pad: 0.0 }.run();
        for (hit, &k) in hit.iter_mut().zip(*ks) {
            *hit = *hit || inside_of(ta, tb, &to[k]) || inside_of(tb, ta, &back[k]);
        }
        hit
    });
    for (&k, m) in near.iter().zip(met.into_iter().flatten()) {
        out[k] = m;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use ploceus_kernel::MeshParams;

    fn rotated(v: Vec3, axis: Vec3, by: f64) -> Vec3 {
        use ploceus_geom::math::Math;
        v * by.dcos() + axis.cross(v) * by.dsin() + axis * (axis.dot(v) * (1.0 - by.dcos()))
    }

    /// Looking at a motion as a whole must find what looking at each of its poses finds.
    #[test]
    fn whole_motions_give_what_each_pose_gives() {
        let m = crate::evaluate(
            "design t \"\"\npart wheel material PLA {\n  g = gear(teeth: 14, module: 2, h: 8)\n  bore = cut hole(d: 6) on g.top through\n}\n\
             part pin material PLA {\n  b = cylinder(d: 5.8, h: 30)\n}\npart plate material PLA {\n  b = box(60, 40, 6)\n  h = cut hole(d: 12) on b.top at {x: 10, y: 5} through\n}\n\
             part bolt material PLA {\n  b = hex_bolt(M8, 25)\n}\npart ball material PLA {\n  b = sphere(d: 14)\n}\n",
        );
        let trees: Vec<Bvh> = m.parts.iter().filter_map(|p| p.body.as_ref()).map(|b| Bvh::new(ploceus_kernel::tessellate(b, &MeshParams { chord_tol: 0.05, max_angle: 0.3 }))).collect();
        assert!(trees.len() >= 4, "{:?}", m.diags);
        let mut seed = 11u64;
        let mut next = || {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (seed >> 11) as f64 / (1u64 << 53) as f64
        };
        let (mut some, mut none) = (0, 0);
        for round in 0..400 {
            let (a, b) = (&trees[(next() * trees.len() as f64) as usize], &trees[(next() * trees.len() as f64) as usize]);
            let mut any = |by: f64| v3((next() - 0.5) * by, (next() - 0.5) * by, (next() - 0.5) * by);
            // About a slanted line or z, turning, climbing, sliding, or wandering; both may move.
            let axis = if round % 3 == 0 { any(1.0).normalized() } else { Vec3::Z };
            let (at, off, way) = (any(20.0), any(if round % 2 == 0 { 70.0 } else { 20.0 }), any(40.0));
            let whole = any(1.0);
            let turned = |f: &Frame, by: f64| Frame { origin: at + rotated(f.origin - at, axis, by), x: rotated(f.x, axis, by), y: rotated(f.y, axis, by), z: rotated(f.z, axis, by) };
            let start = Frame { origin: off, ..Frame::WORLD };
            let pose = |k: usize| {
                let t = k as f64 / 23.0;
                let mut f = match round % 5 {
                    0 | 1 => turned(&start, 6.0 * t),
                    2 => { let mut f = turned(&start, 9.0 * t); f.origin += axis * (12.0 * t); f }
                    3 => Frame { origin: off + way * t, ..start },
                    _ => { let mut f = turned(&start, 3.0 * t); f.origin += way * (t * t); f }
                };
                let mut still = Frame::WORLD;
                if round % 4 == 3 {
                    // Both carried along by something else.
                    (f.origin, still.origin) = (f.origin + whole * k as f64, still.origin + whole * k as f64);
                }
                (f, still)
            };
            let found = meets(a, b, 24, pose);
            for (k, &found) in found.iter().enumerate() {
                let (pa, pb) = pose(k);
                assert_eq!(found, crate::checks::meshes_may_overlap_posed(a, &pa, b, &pb), "round {round}, pose {k}");
                if found { some += 1 } else { none += 1 }
            }
        }
        assert!(some > 1000 && none > 1000, "{some} {none}");
    }
}
