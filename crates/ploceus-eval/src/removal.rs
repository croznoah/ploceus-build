//! Ways apart in two straight moves: a nut slid out of a side-loaded trap and then lifted, a
//! board slid along its slot and then dropped clear. Parts that no single straight line
//! separates (W0577) are tried along every first direction, stopping at points along the
//! way, then along every second direction from there.

use crate::checks::Bvh;
use ploceus_geom::Vec3;

/// Tolerance below which a hit counts as touching, not blocking (mm), as in the straight test.
const TOL: f64 = 0.05;

/// How far `a` (its surface samples `sa`, mesh `ta`) moves along `d` from where it is shifted
/// by `v` before it meets `b` (`tb`, `sb`); `None` when nothing is in its way.
fn free_run(ta: &Bvh, sa: &[Vec3], tb: &Bvh, sb: &[Vec3], v: Vec3, d: Vec3, limit: f64) -> Option<f64> {
    let mut best: Option<f64> = None;
    for &p in sa {
        let lim = best.unwrap_or(limit);
        if let Some((t, _)) = tb.first_hit_before(p + v, d, TOL, lim) {
            best = Some(best.map_or(t, |b: f64| b.min(t)));
        }
    }
    for &q in sb {
        let lim = best.unwrap_or(limit);
        if let Some((t, _)) = ta.first_hit_before(q - v, -d, TOL, lim) {
            best = Some(best.map_or(t, |b: f64| b.min(t)));
        }
    }
    best
}

/// Whether anything is in the way of `a` moving along `d` from where it is shifted by `v`. The
/// sample that blocked last time (`hint`: index into `sa`, then `sb`) is tried first: from a
/// nearby stop it usually blocks again.
fn blocked_from(ta: &Bvh, sa: &[Vec3], tb: &Bvh, sb: &[Vec3], v: Vec3, d: Vec3, hint: &mut usize) -> bool {
    let hit = |k: usize| {
        if k < sa.len() {
            tb.first_hit_before(sa[k] + v, d, TOL, f64::INFINITY).is_some()
        } else {
            ta.first_hit_before(sb[k - sa.len()] - v, -d, TOL, f64::INFINITY).is_some()
        }
    };
    let n = sa.len() + sb.len();
    if *hint < n && hit(*hint) {
        return true;
    }
    for k in 0..n {
        if hit(k) {
            *hint = k;
            return true;
        }
    }
    false
}

/// A way `a` comes off `b` in two straight moves: along `d1` for `t` mm, then straight out
/// along `d2`. Directions are from `tries`; `reach` bounds how far a move is looked along.
pub(crate) fn two_step(ta: &Bvh, sa: &[Vec3], tb: &Bvh, sb: &[Vec3], tries: &[Vec3], reach: f64) -> Option<(Vec3, f64, Vec3)> {
    let tries: Vec<Vec3> = tries.iter().copied().take(12).collect();
    for &d1 in &tries {
        let run = free_run(ta, sa, tb, sb, Vec3::ZERO, d1, reach).unwrap_or(reach);
        let room = run - TOL;
        if room < 0.2 {
            continue;
        }
        // The shortest slide that frees it: stops from near to far.
        let stops = 16;
        let mut hints = vec![usize::MAX; tries.len()];
        for k in 1..=stops {
            let t = room * k as f64 / stops as f64;
            let v = d1 * t;
            for (i, &d2) in tries.iter().enumerate() {
                if d2.dot(d1).abs() > 0.99 {
                    continue;
                }
                if !blocked_from(ta, sa, tb, sb, v, d2, &mut hints[i]) {
                    return Some((d1, t, d2));
                }
            }
        }
    }
    None
}
