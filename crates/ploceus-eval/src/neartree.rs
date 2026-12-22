//! Nearest triangle to a point, for asking a small mesh a great many times.
//!
//! `TriTree` halves a mesh by its triangles' middles. A flat face cut into long slivers gives
//! boxes that all cover each other, and a search opens dozens of them. Here such triangles are
//! first cut into shorter pieces (for their boxes only), the pieces are parted where the boxes
//! come out smallest, and four boxes are measured at once. It costs more to build, so it is
//! for the release engine (`rigid`), which asks about every sample at every step.
//!
//! It gives every triangle that is as near as the nearest: which of those `TriTree` would have
//! picked hangs on its order, so a caller to whom that matters asks it (`TriTree::first_met`).

#[cfg(test)]
use crate::TriTree;
use crate::closest_on_triangle;
use ploceus_geom::Vec3;

/// Marks a child that is a triangle, not a node.
const LEAF: u32 = 1 << 31;

/// Four boxes (corners rounded outward) and what is in each.
struct Four {
    lo: [[f32; 4]; 3],
    hi: [[f32; 4]; 3],
    child: [u32; 4],
}

/// A piece of a triangle: its box.
#[derive(Clone, Copy)]
struct Piece {
    lo: [f32; 3],
    hi: [f32; 3],
    tri: u32,
}

pub(crate) struct NearTree {
    nodes: Vec<Four>,
    /// The largest coordinate in the mesh: how far rounding to `f32` can move a box.
    size: f64,
}

/// A triangle found nearest: its distance, its nearest point, and which it is.
pub(crate) type Found = (f64, Vec3, usize);

impl NearTree {
    pub(crate) fn new(tris: &[[Vec3; 3]]) -> NearTree {
        let mut lo = Vec3 { x: f64::INFINITY, y: f64::INFINITY, z: f64::INFINITY };
        let mut hi = -lo;
        for p in tris.iter().flatten() {
            lo = lo.min(*p);
            hi = hi.max(*p);
        }
        let size = if tris.is_empty() { 0.0 } else { [lo.x, lo.y, lo.z, hi.x, hi.y, hi.z].iter().fold(0.0, |a: f64, x| a.max(x.abs())) };
        let short = (hi - lo).length() / 24.0;
        let mut pieces = Vec::with_capacity(tris.len() * 2);
        for (i, t) in tris.iter().enumerate() {
            cut(t.to_vec(), i as u32, short, 0, &mut pieces);
        }
        let mut nodes = Vec::with_capacity(pieces.len());
        if !pieces.is_empty() {
            build(&mut pieces, &mut nodes, 0);
        }
        NearTree { nodes, size }
    }

    /// Fills `out` with the triangles nearest `p` and closer than `limit`: all those within a
    /// few nanometres of the nearest, which is first. `hint`: a triangle likely near (any will
    /// do).
    pub(crate) fn nearest(&self, tris: &[[Vec3; 3]], p: Vec3, limit: f64, hint: usize, out: &mut Vec<Found>) {
        out.clear();
        if self.nodes.is_empty() {
            return;
        }
        meet(tris, p, limit, hint, out);
        // Box distances are worked out in `f32`: what that can be off by is allowed for.
        let off = 1e-6 * (self.size + p.x.abs().max(p.y.abs()).max(p.z.abs())) + 1e-6;
        let within = |out: &[Found]| {
            let b = out.first().map_or(limit, |b| b.0) * (1.0 + 1e-5) + off;
            (b * b * (1.0 + 1e-5)) as f32
        };
        let at = [p.x as f32, p.y as f32, p.z as f32];
        let mut lim = within(out);
        let mut stack = [(0u32, 0.0f32); 128];
        let mut top = 1;
        while top > 0 {
            top -= 1;
            let (n, d2) = stack[top];
            if d2 > lim {
                continue;
            }
            if n & LEAF != 0 {
                let t = (n & !LEAF) as usize;
                if meet(tris, p, limit, t, out) {
                    lim = within(out);
                }
                continue;
            }
            let four = &self.nodes[n as usize];
            let d2 = four.distances(at);
            // Nearest last, to be opened first.
            let from = top;
            for i in 0..4 {
                if d2[i] <= lim {
                    let mut k = top;
                    while k > from && stack[k - 1].1 < d2[i] {
                        stack[k] = stack[k - 1];
                        k -= 1;
                    }
                    stack[k] = (four.child[i], d2[i]);
                    top += 1;
                }
            }
        }
    }
}

/// How much further than the nearest, `d` away, still counts as as near.
pub(crate) fn slack(d: f64) -> f64 {
    d * 1e-9 + 3e-9
}

/// Measures triangle `t` and puts it with those found if it is as near. True if it is nearer
/// than any before.
#[inline]
fn meet(tris: &[[Vec3; 3]], p: Vec3, limit: f64, t: usize, out: &mut Vec<Found>) -> bool {
    // (A triangle cut in pieces is met more than once.)
    if out.iter().any(|x| x.2 == t) {
        return false;
    }
    let v = &tris[t];
    let q = closest_on_triangle(p, v[0], v[1], v[2]);
    let d2 = (p - q).length_sq();
    let best = out.first().map_or(f64::INFINITY, |b| b.0);
    let cap = limit.min(best + slack(best));
    // Early squared-distance reject avoids `sqrt` on ~99% of tested triangles.
    if d2 > cap * cap * (1.0 + 1e-13) {
        return false;
    }
    let d = d2.sqrt();
    if !(d < limit && d <= best + slack(best)) {
        return false;
    }
    if d < best {
        out.retain(|x| x.0 <= d + slack(d));
        out.insert(0, (d, q, t));
        true
    } else {
        out.push((d, q, t));
        false
    }
}

impl Four {
    const EMPTY: Four = Four { lo: [[f32::INFINITY; 4]; 3], hi: [[f32::NEG_INFINITY; 4]; 3], child: [0; 4] };

    fn put(&mut self, i: usize, b: &Piece, child: u32) {
        for k in 0..3 {
            self.lo[k][i] = b.lo[k];
            self.hi[k][i] = b.hi[k];
        }
        self.child[i] = child;
    }

    /// The squared distance of a point to each of the four boxes (4-wide SSE2 on x86_64).
    #[inline(always)]
    fn distances(&self, p: [f32; 3]) -> [f32; 4] {
        #[cfg(target_arch = "x86_64")]
        unsafe {
            use std::arch::x86_64::*;
            let zero = _mm_setzero_ps();
            let px = _mm_set1_ps(p[0]);
            let dx = _mm_max_ps(
                _mm_max_ps(_mm_sub_ps(_mm_loadu_ps(self.lo[0].as_ptr()), px), _mm_sub_ps(px, _mm_loadu_ps(self.hi[0].as_ptr()))),
                zero,
            );
            let py = _mm_set1_ps(p[1]);
            let dy = _mm_max_ps(
                _mm_max_ps(_mm_sub_ps(_mm_loadu_ps(self.lo[1].as_ptr()), py), _mm_sub_ps(py, _mm_loadu_ps(self.hi[1].as_ptr()))),
                zero,
            );
            let pz = _mm_set1_ps(p[2]);
            let dz = _mm_max_ps(
                _mm_max_ps(_mm_sub_ps(_mm_loadu_ps(self.lo[2].as_ptr()), pz), _mm_sub_ps(pz, _mm_loadu_ps(self.hi[2].as_ptr()))),
                zero,
            );
            let sum = _mm_add_ps(_mm_add_ps(_mm_mul_ps(dx, dx), _mm_mul_ps(dy, dy)), _mm_mul_ps(dz, dz));
            let mut out = [0.0f32; 4];
            _mm_storeu_ps(out.as_mut_ptr(), sum);
            out
        }
        #[cfg(not(target_arch = "x86_64"))]
        {
            let mut d2 = [0.0f32; 4];
            for k in 0..3 {
                for i in 0..4 {
                    let d = (self.lo[k][i] - p[k]).max(p[k] - self.hi[k][i]).max(0.0);
                    d2[i] += d * d;
                }
            }
            d2
        }
    }
}

/// Adds the boxes of a triangle's part `poly` to `out`, cut across its longest side until no
/// side of a box is longer than `short`.
fn cut(poly: Vec<Vec3>, tri: u32, short: f64, depth: u32, out: &mut Vec<Piece>) {
    let (mut lo, mut hi) = (poly[0], poly[0]);
    for p in &poly {
        lo = lo.min(*p);
        hi = hi.max(*p);
    }
    let size = hi - lo;
    let k = (0..3).max_by(|&a, &b| size[a].total_cmp(&size[b])).unwrap();
    // A box thin all but one way fits as it is: only one covering what its triangle does not
    // is worth cutting.
    let mut sides = [size.x, size.y, size.z];
    sides.sort_by(f64::total_cmp);
    if depth < 5 && size[k] > short && sides[1] > 0.1 * short {
        let mid = 0.5 * (lo[k] + hi[k]);
        let half = |keep: &dyn Fn(f64) -> bool| {
            let mut side = Vec::with_capacity(poly.len() + 2);
            for (i, &a) in poly.iter().enumerate() {
                let b = poly[(i + 1) % poly.len()];
                if keep(a[k]) {
                    side.push(a);
                }
                if (a[k] < mid && b[k] > mid) || (a[k] > mid && b[k] < mid) {
                    side.push(a + (b - a) * ((mid - a[k]) / (b[k] - a[k])));
                }
            }
            side
        };
        let (a, b) = (half(&|x| x <= mid), half(&|x| x >= mid));
        if a.len() > 2 && b.len() > 2 {
            cut(a, tri, short, depth + 1, out);
            cut(b, tri, short, depth + 1, out);
            return;
        }
    }
    out.push(Piece { lo: [lo.x, lo.y, lo.z].map(|x| (x as f32).next_down()), hi: [hi.x, hi.y, hi.z].map(|x| (x as f32).next_up()), tri });
}

/// The box round some pieces.
fn around(p: &[Piece]) -> Piece {
    let mut b = p[0];
    for x in &p[1..] {
        grow(&mut b, x);
    }
    b
}

fn grow(b: &mut Piece, x: &Piece) {
    for k in 0..3 {
        b.lo[k] = b.lo[k].min(x.lo[k]);
        b.hi[k] = b.hi[k].max(x.hi[k]);
    }
}

/// Parts pieces in two where the boxes come out smallest (their area times what is in them,
/// tried at 7 places along each axis), or in equal halves (`even`, which bounds how deep the
/// tree gets).
fn part(p: &mut [Piece], even: bool) -> usize {
    const BINS: usize = 8;
    let mid = |x: &Piece, k: usize| x.lo[k] + x.hi[k];
    let area = |b: &Piece| {
        let s = [b.hi[0] - b.lo[0], b.hi[1] - b.lo[1], b.hi[2] - b.lo[2]];
        s[0] * s[1] + s[1] * s[2] + s[2] * s[0]
    };
    let mut best: Option<(f32, usize, f32, f32, usize)> = None;
    let mut wide = (0, f32::NEG_INFINITY);
    for k in 0..3 {
        let (lo, hi) = p.iter().fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), x| (lo.min(mid(x, k)), hi.max(mid(x, k))));
        if hi - lo > wide.1 {
            wide = (k, hi - lo);
        }
        if even || p.len() <= 4 || !(hi > lo) {
            continue;
        }
        let scale = BINS as f32 / (hi - lo);
        let mut bins: [(usize, Option<Piece>); BINS] = [(0, None); BINS];
        let add = |b: &mut (usize, Option<Piece>), x: &Piece, n: usize| {
            b.0 += n;
            match &mut b.1 {
                Some(b) => grow(b, x),
                none => *none = Some(*x),
            }
        };
        for x in p.iter() {
            add(&mut bins[(((mid(x, k) - lo) * scale) as usize).min(BINS - 1)], x, 1);
        }
        let mut right = [0.0f32; BINS];
        let mut all = (0, None);
        for i in (1..BINS).rev() {
            if let Some(b) = &bins[i].1 {
                add(&mut all, b, bins[i].0);
            }
            right[i] = all.1.as_ref().map_or(0.0, |b| area(b) * all.0 as f32);
        }
        let mut all = (0, None);
        for i in 1..BINS {
            if let Some(b) = &bins[i - 1].1 {
                add(&mut all, b, bins[i - 1].0);
            }
            if all.0 == 0 || all.0 == p.len() {
                continue;
            }
            let cost = right[i] + all.1.as_ref().map_or(0.0, |b| area(b) * all.0 as f32);
            if best.is_none_or(|b| cost < b.0) {
                best = Some((cost, k, lo, scale, i));
            }
        }
    }
    if let Some((_, k, lo, scale, i)) = best {
        let mut at = 0;
        for j in 0..p.len() {
            if (((mid(&p[j], k) - lo) * scale) as usize).min(BINS - 1) < i {
                p.swap(at, j);
                at += 1;
            }
        }
        return at;
    }
    let half = p.len() / 2;
    p.select_nth_unstable_by(half, |a, b| mid(a, wide.0).total_cmp(&mid(b, wide.0)));
    half
}

/// Adds the node over some pieces, and all below it.
fn build(p: &mut [Piece], nodes: &mut Vec<Four>, depth: u32) -> u32 {
    let at = nodes.len();
    nodes.push(Four::EMPTY);
    let put = |i: usize, p: &mut [Piece], nodes: &mut Vec<Four>| {
        let child = if p.len() == 1 { p[0].tri | LEAF } else { build(p, nodes, depth + 1) };
        nodes[at].put(i, &around(p), child);
    };
    if p.len() <= 4 {
        for i in 0..p.len() {
            put(i, &mut p[i..i + 1], nodes);
        }
        return at as u32;
    }
    let even = depth > 16;
    let half = part(p, even);
    let mut i = 0;
    let (a, b) = p.split_at_mut(half);
    for side in [a, b] {
        if side.len() == 1 {
            put(i, side, nodes);
            i += 1;
        } else {
            let half = part(side, even);
            let (a, b) = side.split_at_mut(half);
            put(i, a, nodes);
            put(i + 1, b, nodes);
            i += 2;
        }
    }
    at as u32
}

#[cfg(test)]
mod tests {
    use super::*;
    use ploceus_geom::v3;

    /// What the release engine counts on: a triangle found alone is the very answer `TriTree`
    /// gives, and of several found `first_met` picks that answer.
    #[test]
    fn it_finds_what_the_plain_tree_finds() {
        // A box with one side in slivers from a corner, and a leaning strip.
        let (mut positions, mut triangles) = (Vec::new(), Vec::new());
        let mut tri = |a: Vec3, b: Vec3, c: Vec3| {
            let n = positions.len() as u32;
            positions.extend([a, b, c]);
            triangles.push([n, n + 1, n + 2]);
        };
        for i in 0..40 {
            let y = |i: usize| i as f64 * 0.75;
            tri(v3(0.0, 0.0, 5.0), v3(50.0, y(i), 5.0), v3(50.0, y(i + 1), 5.0));
            tri(v3(50.0, y(i), 5.0), v3(50.0, y(i), 0.0), v3(50.0, y(i + 1), 5.0));
            tri(v3(i as f64, 0.0, i as f64), v3(i as f64 + 1.0, 0.0, i as f64 + 1.0), v3(i as f64, 30.0, i as f64 * 0.5));
        }
        let tri_face = vec![ploceus_kernel::FaceId(0); triangles.len()];
        let m = ploceus_kernel::Mesh { positions, triangles, tri_face };
        let (plain, tree) = (TriTree::new(&m), NearTree::new(&plain_tris(&m)));
        let (mut out, mut alone) = (Vec::new(), 0);
        for i in 0..4000u64 {
            let r = |k: u64, w: f64| ((i * 4 + k).wrapping_mul(0x9e37_79b9_7f4a_7c15) >> 40) as f64 / (1u64 << 24) as f64 * w - 5.0;
            let mut p = v3(r(0, 65.0), r(1, 45.0), r(2, 50.0));
            if i % 3 == 0 {
                p = v3(p.x.round(), p.y.round(), 5.0);
            }
            for limit in [0.5, 8.0, 40.0] {
                tree.nearest(&plain.tris, p, limit, i as usize % m.triangles.len(), &mut out);
                let want = plain.nearest_tri(p, limit);
                assert_eq!(out.is_empty(), want.is_none(), "{p:?} within {limit}");
                let Some(want) = want else { continue };
                assert_eq!(out[0].0, out.iter().map(|x| x.0).fold(f64::INFINITY, f64::min));
                assert!(out.contains(&want), "{p:?} within {limit}: {want:?} not in {out:?}");
                if out.len() == 1 {
                    alone += 1;
                } else {
                    assert_eq!(plain.first_met(p, limit.min(out[0].0 + slack(out[0].0)), &out), Some(want));
                }
            }
        }
        assert!(alone > 1000, "{alone}");
    }

    fn plain_tris(m: &ploceus_kernel::Mesh) -> Vec<[Vec3; 3]> {
        m.triangles.iter().map(|t| t.map(|i| m.positions[i as usize])).collect()
    }
}
