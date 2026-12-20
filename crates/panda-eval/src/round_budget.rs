//! The time budget of `fillet outside` / `chamfer outside`.
//!
//! Rounding every outside edge of a part tries many blends: all edges at once, then outline
//! by outline, then smaller sizes where there is no room. On a part with curved crossings
//! (grip notches round a knob, a threaded stem) one try can take seconds, and all of them
//! together used to run into the line's 60 s hard limit. The line now keeps to its own
//! budget: it rounds what it can in that time and lists the edges it did not get to (W0524,
//! "not tried"), with the fix of rounding those in a line of their own. While it is within
//! its budget nothing changes; once rounding all edges at once overruns half of it, the plain
//! edges are rounded together first and the slow ones group by group after them.

use panda_kernel::{Body, EdgeId};
use std::time::Duration;

/// The kernel error a blend returns when the line's budget left it no time to try.
pub(crate) const NOT_TRIED: &str = "not tried: the line's time budget is spent";

/// Words in the reason given for such edges (to find them among the others).
pub(crate) const WHY_MARK: &str = "not tried in the time budget";

/// `PANDA_ROUND_BUDGET_S` seconds (fractions allowed), else 5 s; never more than the
/// feature line's own hard limit.
pub(crate) fn round_outside_budget() -> Duration {
    let set = std::env::var("PANDA_ROUND_BUDGET_S").ok().and_then(|s| s.trim().parse::<f64>().ok()).filter(|s| s.is_finite() && *s > 0.0);
    let want = set.map_or(Duration::from_secs(5), Duration::from_secs_f64);
    want.min(panda_kernel::budget::feature_limit().mul_f64(0.9))
}

/// Why an edge was left sharp when the budget ran out before it was tried.
pub(crate) fn why_not_tried(kind: &str, budget: Duration) -> String {
    format!("{WHY_MARK} of {} for `{kind} outside`", panda_kernel::budget::span(budget))
}

/// The fix for edges left untried.
pub(crate) fn fix_not_tried(kind: &str) -> String {
    format!(
        "edges {WHY_MARK} are not refused, only not reached: round them in a line of their own after this one (`{kind} edges(a, b) 1` with the two faces named there; each line has its own budget), or give this line more time with PANDA_ROUND_BUDGET_S"
    )
}

/// The edges in connected groups (joined end to end through shared vertices), each in the
/// order given, groups in the order of their first edge.
pub(crate) fn connected_groups(b: &Body, edges: &[EdgeId]) -> Vec<Vec<EdgeId>> {
    let n = edges.len();
    let mut parent: Vec<usize> = (0..n).collect();
    fn root(p: &mut [usize], mut i: usize) -> usize {
        while p[i] != i {
            p[i] = p[p[i]];
            i = p[i];
        }
        i
    }
    let mut by_vertex: std::collections::HashMap<u32, usize> = std::collections::HashMap::new();
    for (i, e) in edges.iter().enumerate() {
        let ed = &b.edges[e.ix()];
        for v in [ed.start.0, ed.end.0] {
            match by_vertex.get(&v) {
                Some(&j) => {
                    let (a, c) = (root(&mut parent, i), root(&mut parent, j));
                    if a != c {
                        parent[a.max(c)] = a.min(c);
                    }
                }
                None => {
                    by_vertex.insert(v, i);
                }
            }
        }
    }
    let mut groups: Vec<Vec<EdgeId>> = Vec::new();
    let mut slot: std::collections::HashMap<usize, usize> = std::collections::HashMap::new();
    for i in 0..n {
        let r = root(&mut parent, i);
        let g = *slot.entry(r).or_insert_with(|| {
            groups.push(Vec::new());
            groups.len() - 1
        });
        groups[g].push(edges[i]);
    }
    groups
}

/// A plain edge: a line or circle between faces with closed-form surfaces (no splines). Its
/// blend is quick; edges on spline faces or along intersection curves may take seconds.
pub(crate) fn plain(b: &Body, e: EdgeId) -> bool {
    matches!(b.edges[e.ix()].curve, panda_geom::Curve::Line { .. } | panda_geom::Curve::Circle { .. })
        && b.edge_faces(e).iter().all(|&f| !matches!(b.surface_of(f), panda_geom::Surface::Spline(_)))
}

/// The order to round in once rounding all edges at once ran out of its share of the budget:
/// the plain upright edges (a rounded outline needs its corners rounded first, and upright
/// edges seldom meet each other), then the other plain edges, then each connected group of
/// the rest. Smaller blends with simpler corners: what fits in the time left is rounded.
pub(crate) fn fallback_groups(b: &Body, edges: &[EdgeId]) -> Vec<Vec<EdgeId>> {
    let upright = |e: EdgeId| matches!(b.edges[e.ix()].curve, panda_geom::Curve::Line { dir, .. } if dir.normalized().z.abs() > 1.0 - 1e-6);
    let (easy, hard): (Vec<EdgeId>, Vec<EdgeId>) = edges.iter().partition(|&&e| plain(b, e));
    let (ups, flat): (Vec<EdgeId>, Vec<EdgeId>) = easy.iter().partition(|&&e| upright(e));
    let mut out = Vec::new();
    for g in [ups, flat] {
        if !g.is_empty() {
            out.push(g);
        }
    }
    out.extend(connected_groups(b, &hard));
    out
}

/// The share of the budget the first try (all edges at once) may take: half
/// (`PANDA_ROUND_FIRST_SHARE` sets another, for tests of what follows).
pub(crate) fn first_share() -> f64 {
    std::env::var("PANDA_ROUND_FIRST_SHARE").ok().and_then(|s| s.trim().parse::<f64>().ok()).filter(|s| s.is_finite() && *s >= 0.0 && *s <= 1.0).unwrap_or(0.5)
}
