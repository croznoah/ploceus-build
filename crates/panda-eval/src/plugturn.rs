//! A rigid plug turning a corner (W0558). A cable leaving a design through a passage closed
//! all round has to be threaded through it, plug first: the plug on its other end must pass.
//! W0554 tests the passage's cross-section with a plug-sized ball, which goes round any corner;
//! a real plug is a rigid body about 25 mm long and jams where a narrow passage turns.
//!
//! The plug is swept as a rigid segment through the space a plug's cross-section fits (the
//! same grid and the same "free for a plug" cells as the cable search): a breadth-first search
//! over its poses (where its back end is, which of 26 directions it points), moving a cell at
//! a time or turning up to 45 degrees about its back, its middle or its front, the pose half
//! way through the turn free too. It gets out when its middle reaches the edge of the design.
//! For a thin segment in an L-shaped corridor of width w (both legs) the longest that turns
//! is 2·√2·w; the search finds the same within its grid (2 mm).

use panda_geom::Vec3;
use std::collections::{BinaryHeap, HashMap, HashSet};

/// The plug on a cable's other end, treated as rigid: its length, mm (a USB-A or barrel plug
/// with its moulding; the strain relief behind it bends).
pub(crate) const RIGID: f64 = 25.0;
/// Poses followed at most before giving up without a verdict.
const MAX_POSES: usize = 250_000;

/// Where a rigid plug stops: the corner it cannot turn, and how far along the passage it got.
pub(crate) struct Stuck {
    pub at: Vec3,
    pub along: f64,
}

/// What the sweep found.
pub(crate) enum Turn {
    /// It gets out (or there was no pose to start from).
    Through,
    Stuck(Stuck),
    /// It tried this many poses without finding the way out or running out of poses.
    Unsure(usize),
}

/// The 26 directions to a cell's neighbours, as unit vectors.
fn dirs() -> Vec<Vec3> {
    let mut v = Vec::new();
    for x in -1i32..=1 {
        for y in -1i32..=1 {
            for z in -1i32..=1 {
                if x != 0 || y != 0 || z != 0 {
                    v.push(Vec3 { x: x as f64, y: y as f64, z: z as f64 }.normalized());
                }
            }
        }
    }
    v
}

/// The space the plug moves in: `free(p)` when a plug's cross-section fits round `p` (beside
/// or above the design: nothing is there), and `out(p)` once `p` is out of the design.
pub(crate) struct Space<'a> {
    pub free: &'a mut dyn FnMut(Vec3) -> bool,
    pub out: &'a dyn Fn(Vec3) -> bool,
}

/// Poses are placed on a lattice this fine, mm, and the plug sampled this often along its length.
const STEP: f64 = 1.0;

/// Can a rigid plug `len` long get from the start of `path` (the cable's way out, as points a
/// plug's cross-section fits round) out of the design? None when it can (or when there is no
/// pose to start from, or the search ran long: no verdict); where it stops when it cannot.
pub(crate) fn rigid(path: &[Vec3], sp: &mut Space, len: f64) -> Turn {
    if path.len() < 2 {
        return Turn::Through;
    }
    let ds = dirs();
    let m = (len / STEP).ceil() as usize;
    let o0 = path[0];
    let at = |c: [i64; 3]| o0 + Vec3 { x: c[0] as f64, y: c[1] as f64, z: c[2] as f64 } * STEP;
    let cell_of = |p: Vec3| {
        let d = (p - o0) * (1.0 / STEP);
        [d.x.round() as i64, d.y.round() as i64, d.z.round() as i64]
    };
    let mut cache: HashMap<[i64; 3], bool> = HashMap::new();
    // A pose: back end at `c`, pointing along `d`; free along its whole length.
    let mut rod_free = |c: [i64; 3], d: Vec3, sp: &mut Space| -> bool {
        let o = at(c);
        (0..=m).all(|i| {
            let p = o + d * (len * i as f64 / m as f64);
            let key = [(p.x * 4.0).round() as i64, (p.y * 4.0).round() as i64, (p.z * 4.0).round() as i64];
            *cache.entry(key).or_insert_with(|| (sp.out)(p) || (sp.free)(p))
        })
    };
    let mut seen: HashSet<([i64; 3], usize)> = HashSet::new();
    // Poses furthest along the passage first (it finds the way out quickly when there is one;
    // when there is none it has to try every pose it can reach anyway).
    let mut q: BinaryHeap<(usize, std::cmp::Reverse<usize>, [i64; 3], usize)> = BinaryHeap::new();
    let mut order = 0usize;
    // How far along the path a pose reaches: the path point nearest its front or back.
    let progress = |p: Vec3| path.iter().enumerate().filter(|(_, x)| x.distance(p) <= 1.5).map(|(i, _)| i).max();
    let reach = |c: [i64; 3], k: usize| progress(at(c)).max(progress(at(c) + ds[k] * len)).unwrap_or(0);
    for &p in path.iter().take(3) {
        let c = cell_of(p);
        for k in 0..ds.len() {
            if rod_free(c, ds[k], sp) && seen.insert((c, k)) {
                order += 1;
                q.push((reach(c, k), std::cmp::Reverse(order), c, k));
            }
        }
    }
    if q.is_empty() {
        return Turn::Through;
    }
    let mut best = 0usize;
    // Directions within 46 degrees of each other: a turn of one step.
    let near: Vec<Vec<usize>> = (0..ds.len()).map(|a| (0..ds.len()).filter(|&b| b != a && ds[a].dot(ds[b]) > 46f64.to_radians().cos()).collect()).collect();
    let steps: [[i64; 3]; 6] = [[1, 0, 0], [-1, 0, 0], [0, 1, 0], [0, -1, 0], [0, 0, 1], [0, 0, -1]];
    while let Some((r, _, c, k)) = q.pop() {
        let d = ds[k];
        let o = at(c);
        if (sp.out)(o + d * (len / 2.0)) {
            return Turn::Through;
        }
        best = best.max(r);
        if seen.len() > MAX_POSES {
            return Turn::Unsure(seen.len());
        }
        let mut next: Vec<([i64; 3], usize, Option<([i64; 3], Vec3)>)> = Vec::new();
        for s in &steps {
            next.push(([c[0] + s[0], c[1] + s[1], c[2] + s[2]], k, None));
        }
        for &k2 in &near[k] {
            let d2 = ds[k2];
            let half = (d + d2).normalized();
            // About its back, its middle, its front: the back end where the turn leaves it.
            for pivot in [0.0, 0.5, 1.0] {
                let p = o + d * (len * pivot);
                next.push((cell_of(p - d2 * (len * pivot)), k2, Some((cell_of(p - half * (len * pivot)), half))));
            }
        }
        for (c2, k2, via) in next {
            if seen.contains(&(c2, k2)) {
                continue;
            }
            if let Some((bh, half)) = via
                && !rod_free(bh, half, sp)
            {
                continue;
            }
            if rod_free(c2, ds[k2], sp) {
                seen.insert((c2, k2));
                order += 1;
                q.push((reach(c2, k2), std::cmp::Reverse(order), c2, k2));
            }
        }
    }
    // Stuck: just past the furthest it got along the passage.
    let i = (best + 1).min(path.len() - 1);
    let along = path[..=i].windows(2).map(|w| (w[0] - w[1]).length()).sum();
    Turn::Stuck(Stuck { at: path[i], along })
}
