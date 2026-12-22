//! A rigid plug turning a corner (W0558). A cable leaving a design through a passage closed
//! all round has to be threaded through it, plug first: the plug on its other end must pass.
//! W0554 tests the passage's cross-section with a plug-sized ball, which goes round any corner;
//! a real plug is a rigid body about 25 mm long and jams where a narrow passage turns.
//!
//! The plug is swept as a rigid segment through the space a plug's cross-section fits (the
//! same "free for a plug" test as the cable search, on a 1 mm lattice): a best-first search
//! over its poses (where its back end is, which of 26 directions it points), the poses whose
//! front is furthest along the cable's path first, moving a cell at a time or turning up to 45
//! degrees about its back, its middle or its front, the pose half way through the turn free
//! too. It gets out when its middle reaches the edge of the design. For a thin segment in an
//! L-shaped corridor of width w (both legs) the longest that turns is 2·√2·w; the search finds
//! the same within its lattice. It stops without a verdict (N0308) past fixed limits on poses
//! and points tested, the same on every machine (a big closed hollow on the way, where every
//! pose would have to be tried, is one).

use ploceus_geom::math::Math;
use ploceus_geom::Vec3;
use std::collections::{BinaryHeap, HashMap, HashSet};

/// The plug on a cable's other end, treated as rigid: its length, mm (a USB-A or barrel plug
/// with its moulding; the strain relief behind it bends).
pub(crate) const RIGID: f64 = 25.0;
/// Poses followed at most before giving up without a verdict.
const MAX_POSES: usize = 100_000;
/// Points tested at most (each a plug cross-section's room, about 4 µs): about 0.6 s.
const MAX_POINTS: usize = 150_000;

/// Where a rigid plug stops: the corner it cannot turn, and how far along the passage it got.
#[derive(Clone)]
pub(crate) struct Stuck {
    pub at: Vec3,
    pub along: f64,
}

/// What the sweep found.
#[derive(Clone)]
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
/// A safety net on a slow machine, seconds: the limits above are what normally stop it (they
/// give the same answer on every machine). Past either there is no verdict (N0308), never a guess.
const BUDGET: f64 = 2.0;

/// Can a rigid plug `len` long get from the start of `path` (the cable's way out, as points a
/// plug's cross-section fits round) out of the design? `Through` when it can (or when there is
/// no pose to start from), where it stops when it cannot, `Unsure` when the search ran long.
///
/// The poses searched first are those whose middle stays near the path (within 0.75 of a plug
/// length: room to turn beside the path); a big hollow on the way would otherwise take every
/// pose in it. When the plug jams there but free poses were left out further from the path,
/// the search is run again with twice the room, then with no limit, so a verdict of "stuck" is
/// never only the limit's doing.
pub(crate) fn rigid(path: &[Vec3], sp: &mut Space, len: f64) -> Turn {
    if path.len() < 2 {
        return Turn::Through;
    }
    let start = std::time::Instant::now();
    let mut cache: HashMap<[i64; 3], bool> = HashMap::new();
    let mut tried = 0usize;
    for tube in [Some(0.75 * len), Some(1.5 * len), None] {
        let found = search(path, sp, len, tube, &mut cache, start);
        if std::env::var("PLOCEUS_DEBUG_CABLE").is_ok() {
            let what = match &found {
                Found::Done(Turn::Through) => "through".to_string(),
                Found::Done(Turn::Stuck(_)) => "stuck".to_string(),
                Found::Done(Turn::Unsure(n)) | Found::OutOfTime(n) => format!("stopped at its limits after {n} poses"),
                Found::Clipped(_, n) => format!("stuck, clipped, {n} poses"),
            };
            eprintln!("plug sweep, tube {tube:?}: {what} at {:.0} ms, {} points tested", start.elapsed().as_secs_f64() * 1e3, cache.len());
        }
        match found {
            Found::Done(t) => return t,
            Found::Clipped(t, n) => {
                tried += n;
                if tube.is_none() {
                    return t;
                }
            }
            Found::OutOfTime(n) => return Turn::Unsure(tried + n),
        }
    }
    Turn::Unsure(tried)
}

enum Found {
    /// A verdict that does not depend on the limit.
    Done(Turn),
    /// Stuck, but free poses beyond the limit were left out; poses tried.
    Clipped(Turn, usize),
    OutOfTime(usize),
}

fn search(path: &[Vec3], sp: &mut Space, len: f64, tube: Option<f64>, cache: &mut HashMap<[i64; 3], bool>, start: std::time::Instant) -> Found {
    let ds = dirs();
    let m = (len / STEP).ceil() as usize;
    let o0 = path[0];
    let at = |c: [i64; 3]| o0 + Vec3 { x: c[0] as f64, y: c[1] as f64, z: c[2] as f64 } * STEP;
    let cell_of = |p: Vec3| {
        let d = (p - o0) * (1.0 / STEP);
        [d.x.round() as i64, d.y.round() as i64, d.z.round() as i64]
    };
    // A pose: back end at `c`, pointing along `d`; free along its whole length.
    let rod_free = |c: [i64; 3], d: Vec3, sp: &mut Space, cache: &mut HashMap<[i64; 3], bool>| -> bool {
        let o = at(c);
        (0..=m).all(|i| {
            let p = o + d * (len * i as f64 / m as f64);
            // Tested at the nearest point of a 0.25 mm lattice, so neighbouring poses share it.
            let key = [(p.x * 4.0).round() as i64, (p.y * 4.0).round() as i64, (p.z * 4.0).round() as i64];
            let snapped = Vec3 { x: key[0] as f64 * 0.25, y: key[1] as f64 * 0.25, z: key[2] as f64 * 0.25 };
            *cache.entry(key).or_insert_with(|| (sp.out)(snapped) || (sp.free)(snapped))
        })
    };
    // How far along the path a point is: the last path point within 1.5 mm, looked up by cell.
    let mut along: HashMap<[i64; 3], usize> = HashMap::new();
    for (i, p) in path.iter().enumerate() {
        let c = cell_of(*p);
        for dx in -2..=2i64 {
            for dy in -2..=2i64 {
                for dz in -2..=2i64 {
                    let k = [c[0] + dx, c[1] + dy, c[2] + dz];
                    if at(k).distance(*p) <= 1.5 {
                        along.insert(k, i);
                    }
                }
            }
        }
    }
    let progress = |p: Vec3| along.get(&cell_of(p)).copied();
    let reach = |c: [i64; 3], k: usize| progress(at(c)).max(progress(at(c) + ds[k] * len)).unwrap_or(0);
    // The path point nearest a point, and how far it is (cached per cell): which poses to try
    // first (those whose front is furthest along, so a way out is found without trying every
    // pose in a wide passage), and whether a pose's middle is within the tube.
    let mut nearest_cache: HashMap<[i64; 3], (usize, f64)> = HashMap::new();
    let mut nearest = |p: Vec3| -> (usize, f64) {
        *nearest_cache.entry(cell_of(p)).or_insert_with(|| {
            path.iter().enumerate().map(|(i, x)| (i, x.distance(p))).fold((0, f64::INFINITY), |a, b| if b.1 < a.1 { b } else { a })
        })
    };
    let mut rank = |c: [i64; 3], k: usize| -> (usize, bool) {
        let o = at(c);
        let (front, _) = nearest(o + ds[k] * len);
        let (back, _) = nearest(o);
        let (_, off) = nearest(o + ds[k] * (len / 2.0));
        (front.max(back), tube.is_none_or(|r| off <= r))
    };
    let mut clipped = false;
    let mut seen: HashSet<([i64; 3], usize)> = HashSet::new();
    // Poses furthest along the passage first (it finds the way out quickly when there is one;
    // when there is none it has to try every pose it can reach anyway).
    let mut q: BinaryHeap<(usize, usize, [i64; 3], usize)> = BinaryHeap::new();
    let mut order = 0usize;
    for &p in path.iter().take(3) {
        let c = cell_of(p);
        for k in 0..ds.len() {
            if rod_free(c, ds[k], sp, cache) && seen.insert((c, k)) {
                order += 1;
                q.push((rank(c, k).0, order, c, k));
            }
        }
    }
    if q.is_empty() {
        return Found::Done(Turn::Through);
    }
    let mut best = 0usize;
    // Directions within 46 degrees of each other: a turn of one step.
    let near: Vec<Vec<usize>> = (0..ds.len()).map(|a| (0..ds.len()).filter(|&b| b != a && ds[a].dot(ds[b]) > 46f64.to_radians().dcos()).collect()).collect();
    let steps: [[i64; 3]; 6] = [[1, 0, 0], [-1, 0, 0], [0, 1, 0], [0, -1, 0], [0, 0, 1], [0, 0, -1]];
    let mut popped = 0usize;
    while let Some((_, _, c, k)) = q.pop() {
        let d = ds[k];
        let o = at(c);
        if (sp.out)(o + d * (len / 2.0)) {
            return Found::Done(Turn::Through);
        }
        best = best.max(reach(c, k));
        popped += 1;
        if seen.len() > MAX_POSES || cache.len() > MAX_POINTS || (popped % 256 == 0 && start.elapsed().as_secs_f64() > BUDGET) {
            return Found::OutOfTime(seen.len());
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
                && !rod_free(bh, half, sp, cache)
            {
                continue;
            }
            if rod_free(c2, ds[k2], sp, cache) {
                let (r2, inside) = rank(c2, k2);
                if !inside {
                    clipped = true;
                    continue;
                }
                seen.insert((c2, k2));
                order += 1;
                q.push((r2, order, c2, k2));
            }
        }
    }
    // Stuck: just past the furthest it got along the passage.
    let i = (best + 1).min(path.len() - 1);
    let dist = path[..=i].windows(2).map(|w| (w[0] - w[1]).length()).sum();
    let t = Turn::Stuck(Stuck { at: path[i], along: dist });
    if clipped { Found::Clipped(t, seen.len()) } else { Found::Done(t) }
}
