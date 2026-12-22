//! Every pair of triangles of one mesh that pass through each other, for a mesh with few or
//! none (every sound one).
//!
//! The triangles are put in order along a space-filling curve, so ones near each other in
//! space are near in the list; blocks of eight have a box, and pairs of neighbours up from
//! there. Walking that tree against itself meets each pair of near blocks once, where a
//! search from the root for each triangle meets it twice and walks down again every time.
//! Boxes on the way are in single precision, rounded outward; what is left is decided by
//! the same test in double precision as ever (`validate::tri_cross`).

use crate::mesh::Mesh;
use crate::validate::{Crossing, Flat, tri_cross};
use ploceus_geom::Vec3;
use std::sync::atomic::{AtomicUsize, Ordering};

/// Triangles to a block.
const W: usize = 8;

/// Boxes of eight triangles, side by side to be tested at once: [low x, y, z, high x, y, z].
type Block = [[f32; W]; 6];

#[derive(Clone, Copy)]
struct Box32([f32; 3], [f32; 3]);

impl Box32 {
    const NONE: Box32 = Box32([f32::INFINITY; 3], [f32::NEG_INFINITY; 3]);

    /// The box in single precision, a step outward so it holds the exact one.
    fn around(lo: Vec3, hi: Vec3) -> Box32 {
        let low = |x: f64| (x as f32).next_down();
        let up = |x: f64| (x as f32).next_up();
        Box32([low(lo.x), low(lo.y), low(lo.z)], [up(hi.x), up(hi.y), up(hi.z)])
    }
    fn with(self, o: Box32) -> Box32 {
        Box32(std::array::from_fn(|k| self.0[k].min(o.0[k])), std::array::from_fn(|k| self.1[k].max(o.1[k])))
    }
    #[inline]
    fn meets(&self, o: &Box32) -> bool {
        (0..3).fold(true, |m, k| m & (self.0[k] <= o.1[k]) & (o.0[k] <= self.1[k]))
    }
}

struct Tree<'a> {
    m: &'a Mesh,
    eps: f64,
    /// The triangles in tree order: which, its corners, its plane, its box.
    ids: Vec<u32>,
    flats: Vec<Flat>,
    boxes: Vec<Box32>,
    blocks: Vec<Block>,
    /// Boxes of the blocks, then of pairs of those, and so on up to one.
    levels: Vec<Vec<Box32>>,
}

/// The pairs of triangles that share no corner and pass through each other by more than
/// `eps`, in no set order; None when there are more than `most`.
pub(crate) fn crossing_pairs(m: &Mesh, eps: f64, most: usize) -> Option<Vec<Crossing>> {
    let tree = Tree::new(m, eps);
    let Some(top) = tree.levels.len().checked_sub(1) else { return Some(Vec::new()) };
    // Pairs of nodes a few levels down, shared out among the threads.
    let mut work = vec![(0u32, 0u32)];
    let mut level = top;
    while level > 0 && work.len() < 256 {
        let mut next = Vec::with_capacity(3 * work.len());
        for &(a, b) in &work {
            tree.below(level, a, b, |c, d| next.push((c, d)));
        }
        work = next;
        level -= 1;
    }
    let found = AtomicUsize::new(0);
    let parts = crate::par::map(&work, |&(a, b)| {
        let mut out = Vec::new();
        tree.walk(level, a, b, &found, most, &mut out);
        out
    });
    (found.into_inner() <= most).then(|| parts.into_iter().flatten().collect())
}

impl Tree<'_> {
    fn new(m: &Mesh, eps: f64) -> Tree<'_> {
        let corners = |t: usize| m.triangles[t].map(|i| m.positions[i as usize]);
        // A crossing deeper than `eps` runs along more than `eps` of each triangle, with a
        // corner more than `eps` to either side: that takes an area of `eps²`, which many
        // triangles along a thin round do not have. (Half that here, well clear of round-off.)
        let least = eps * eps;
        let mut keyed: Vec<(u64, u32)> = Vec::with_capacity(m.triangles.len());
        let (mut lo, mut hi) = (ploceus_geom::v3(f64::INFINITY, f64::INFINITY, f64::INFINITY), ploceus_geom::v3(f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY));
        for p in &m.positions {
            lo = lo.min(*p);
            hi = hi.max(*p);
        }
        let ext = hi - lo;
        let scale = 1_048_575.0 / ext.x.max(ext.y).max(ext.z).max(1e-300);
        for t in 0..m.triangles.len() {
            let [a, b, c] = corners(t);
            if (b - a).cross(c - a).length() <= least {
                continue;
            }
            let mid = (a.min(b).min(c) + a.max(b).max(c)) * 0.5 - lo;
            let cell = |x: f64| spread((x * scale) as u64);
            keyed.push((cell(mid.x) | cell(mid.y) << 1 | cell(mid.z) << 2, t as u32));
        }
        keyed.sort_unstable();
        let ids: Vec<u32> = keyed.iter().map(|k| k.1).collect();
        let flats: Vec<Flat> = ids.iter().map(|&t| Flat::new(corners(t as usize))).collect();
        let boxes: Vec<Box32> = flats.iter().map(|f| f.bounds()).map(|(lo, hi)| Box32::around(lo, hi)).collect();
        let blocks: Vec<Block> = boxes
            .chunks(W)
            .map(|bs| {
                let at = |k: usize| bs.get(k).unwrap_or(&Box32::NONE);
                std::array::from_fn(|s| std::array::from_fn(|k| if s < 3 { at(k).0[s] } else { at(k).1[s - 3] }))
            })
            .collect();
        let mut levels: Vec<Vec<Box32>> = Vec::new();
        if !boxes.is_empty() {
            levels.push(boxes.chunks(W).map(|bs| bs.iter().fold(Box32::NONE, |a, b| a.with(*b))).collect());
            while levels.last().is_some_and(|l| l.len() > 1) {
                let up = levels[levels.len() - 1].chunks(2).map(|p| p.iter().fold(Box32::NONE, |a, b| a.with(*b))).collect();
                levels.push(up);
            }
        }
        Tree { m, eps, ids, flats, boxes, blocks, levels }
    }

    /// The pairs of nodes one level below nodes `a` and `b` of `level` whose boxes meet (a
    /// node with itself gives each half with itself and the two together).
    #[inline]
    fn below(&self, level: usize, a: u32, b: u32, mut then: impl FnMut(u32, u32)) {
        let l = &self.levels[level - 1];
        let n = l.len() as u32;
        for c in 2 * a..(2 * a + 2).min(n) {
            for d in (2 * b).max(c)..(2 * b + 2).min(n) {
                if c == d || l[c as usize].meets(&l[d as usize]) {
                    then(c, d);
                }
            }
        }
    }

    fn walk(&self, level: usize, a: u32, b: u32, found: &AtomicUsize, most: usize, out: &mut Vec<Crossing>) {
        if level > 0 {
            self.below(level, a, b, |c, d| self.walk(level - 1, c, d, found, most, out));
            return;
        }
        if found.load(Ordering::Relaxed) > most {
            return;
        }
        let (first, block) = (a as usize * W, &self.blocks[b as usize]);
        let whole = &self.levels[0][b as usize];
        for i in first..(first + W).min(self.boxes.len()) {
            let bx = &self.boxes[i];
            if !bx.meets(whole) {
                continue;
            }
            let mut meet = [true; W];
            for k in 0..3 {
                for (j, m) in meet.iter_mut().enumerate() {
                    *m &= (block[k][j] <= bx.1[k]) & (bx.0[k] <= block[k + 3][j]);
                }
            }
            for (j, _) in meet.iter().enumerate().filter(|x| *x.1) {
                let j = b as usize * W + j;
                // (A block with itself: each pair once.)
                if (a == b && j <= i) || j >= self.ids.len() {
                    continue;
                }
                let (i, j) = if self.ids[i] < self.ids[j] { (i, j) } else { (j, i) };
                let (s, t) = (self.ids[i] as usize, self.ids[j] as usize);
                if self.m.triangles[s].iter().any(|v| self.m.triangles[t].contains(v)) {
                    continue;
                }
                let (p, q) = (&self.flats[i], &self.flats[j]);
                if !p.boxes_meet(q) {
                    continue;
                }
                if let Some((at, depth)) = tri_cross(p, q, self.eps) {
                    found.fetch_add(1, Ordering::Relaxed);
                    out.push(Crossing { a: s, b: t, at, depth });
                }
            }
        }
    }
}

/// The low 21 bits of `x`, two empty bits after each: three of these make a place on the curve.
fn spread(x: u64) -> u64 {
    let x = x & 0x1f_ffff;
    let x = (x | x << 32) & 0x001f_0000_0000_ffff;
    let x = (x | x << 16) & 0x001f_0000_ff00_00ff;
    let x = (x | x << 8) & 0x100f_00f0_0f00_f00f;
    let x = (x | x << 4) & 0x10c3_0c30_c30c_30c3;
    (x | x << 2) & 0x1249_2492_4924_9249
}

#[cfg(test)]
mod tests {
    use ploceus_geom::math::Math;
    use super::*;
    use crate::topo::FaceId;
    use crate::validate::many_crossings;
    use ploceus_geom::v3;

    /// Loose triangles of all sizes, slivers and flat ones among them: the tree finds every
    /// crossing a search from each triangle does, with the same numbers.
    #[test]
    fn finds_what_a_search_from_each_triangle_finds() {
        let mut x = 12345u64;
        let mut next = move || {
            x = x.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (x >> 40) as f64 / (1u64 << 24) as f64 - 0.5
        };
        for (n, size) in [(3, 30.0), (300, 6.0), (2000, 2.0), (2000, 0.02)] {
            let (mut positions, mut triangles) = (Vec::new(), Vec::new());
            for t in 0..n {
                let at = v3(next(), next(), next()) * 20.0;
                let long = size * 10f64.dpowf(2.0 * next());
                let thin = if t % 5 == 0 { 1e-3 } else { 1.0 };
                let (a, b) = (v3(next(), next(), next()) * long, v3(next(), next(), if t % 7 == 0 { 0.0 } else { next() }) * long);
                let k = positions.len() as u32;
                positions.extend([at, at + a, at + a + b * thin]);
                triangles.push([k, k + 1, k + 2]);
            }
            let m = Mesh { positions, tri_face: vec![FaceId(0); triangles.len()], triangles };
            for eps in [1e-6, 1e-2] {
                let order = |mut v: Vec<Crossing>| {
                    v.sort_by_key(|x| (x.a, x.b));
                    v.into_iter().map(|x| (x.a, x.b, x.at, x.depth)).collect::<Vec<_>>()
                };
                let found = order(crossing_pairs(&m, eps, usize::MAX).unwrap());
                assert_eq!(found, order(many_crossings(&m, eps, usize::MAX / 8)), "{n} triangles of {size}");
                if !found.is_empty() {
                    assert!(crossing_pairs(&m, eps, found.len() - 1).is_none());
                }
            }
        }
    }
}
