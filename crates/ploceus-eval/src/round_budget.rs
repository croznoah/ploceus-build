//! The time budget of `fillet outside` / `chamfer outside`.
//!
//! Rounding every outside edge of a part tries many blends: all edges at once, then outline
//! by outline, then smaller sizes where there is no room. On a part with curved crossings
//! (grip notches round a knob, a threaded stem) one try can take seconds, and all of them
//! together could run into the line's hard limit. So the line keeps to a budget a little
//! inside that: it rounds what it can in that time and lists the edges it did not get to (W0524,
//! "not tried"), with the fix of rounding those in a line of their own. While it is within
//! its budget nothing changes; once rounding all edges at once overruns half of it, the plain
//! edges are rounded together first and the slow ones group by group after them.

use ploceus_kernel::{Body, EdgeId};
use std::time::Duration;

/// The kernel error a blend returns when the line's budget left it no time to try.
pub(crate) const NOT_TRIED: &str = "not tried: the line's time budget is spent";

/// Words in the reason given for such edges (to find them among the others).
pub(crate) const WHY_MARK: &str = "not tried in the time budget";

/// `PLOCEUS_ROUND_BUDGET_S` seconds (fractions allowed), else all the feature line has: which edges
/// come out round is not to hang on how fast the computer is.
pub(crate) fn round_outside_budget() -> Duration {
    let set = std::env::var("PLOCEUS_ROUND_BUDGET_S").ok().and_then(|s| s.trim().parse::<f64>().ok()).filter(|s| s.is_finite() && *s > 0.0);
    let all = ploceus_kernel::budget::feature_limit().mul_f64(0.9);
    set.map_or(all, |s| Duration::from_secs_f64(s).min(all))
}

/// Why an edge was left sharp when the budget ran out before it was tried.
pub(crate) fn why_not_tried(kind: &str, budget: Duration) -> String {
    format!("{WHY_MARK} of {} for `{kind} outside`", ploceus_kernel::budget::span(budget))
}

/// The fix for edges left untried.
pub(crate) fn fix_not_tried(kind: &str) -> String {
    format!(
        "edges {WHY_MARK} are not refused, only not reached: round them in a line of their own after this one (`{kind} edges(body.side, grip) 1` with the two faces or features named there; a pattern copy's face listed as `grip.side[2]` is written `grip[2].side`, and `grip` takes every copy; each line has its own budget), or give this line more time with PLOCEUS_ROUND_BUDGET_S"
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
    matches!(b.edges[e.ix()].curve, ploceus_geom::Curve::Line { .. } | ploceus_geom::Curve::Circle { .. })
        && b.edge_faces(e).iter().all(|&f| !matches!(b.surface_of(f), ploceus_geom::Surface::Spline(_)))
}

/// Plain edges that would not round all together: the upright ones (a rounded outline needs
/// its corners rounded first, and upright edges seldom meet each other), then the others.
pub(crate) fn split_plain(b: &Body, edges: &[EdgeId]) -> Vec<Vec<EdgeId>> {
    let upright = |e: EdgeId| matches!(b.edges[e.ix()].curve, ploceus_geom::Curve::Line { dir, .. } if dir.normalized().z.abs() > 1.0 - 1e-6);
    let (ups, flat): (Vec<EdgeId>, Vec<EdgeId>) = edges.iter().partition(|&&e| upright(e));
    if ups.is_empty() || flat.is_empty() {
        return Vec::new();
    }
    vec![ups, flat]
}

/// The share of the budget the first try (all edges at once) may take: half
/// (`PLOCEUS_ROUND_FIRST_SHARE` sets another, for tests of what follows).
pub(crate) fn first_share() -> f64 {
    std::env::var("PLOCEUS_ROUND_FIRST_SHARE").ok().and_then(|s| s.trim().parse::<f64>().ok()).filter(|s| s.is_finite() && *s >= 0.0 && *s <= 1.0).unwrap_or(0.5)
}

/// Why a new edge where the rounds of two groups meet was left sharp (the fallback rounded
/// group by group, and no group's blend reached it).
pub(crate) const WHY_SEAM: &str = "where the rounds of two groups rounded apart meet; not reached";

/// The fix for seams left sharp.
pub(crate) fn fix_seam(_kind: &str) -> String {
    "rounding all edges at once took over half this line's time budget, so it rounded them group by group, and these short edges where the groups' rounds meet were not reached: give the line more time with PLOCEUS_ROUND_BUDGET_S (rounded all at once, none are left), or leave them sharp".to_string()
}

/// Is `e` a seam: between one of this line's round faces and a face it did not make?
fn is_seam(b: &Body, e: EdgeId, feature: &str) -> bool {
    let fs = b.edge_faces(e);
    let ours = fs.iter().filter(|f| b.faces[f.ix()].tag.feature == feature).count();
    ours >= 1 && ours < fs.len()
}

/// The seams among `cands` (sharp outside edges still to round) of a body this line has
/// rounded group by group.
pub(crate) fn seams(b: &Body, cands: &[EdgeId], feature: &str) -> Vec<EdgeId> {
    cands.iter().copied().filter(|&e| is_seam(b, e, feature)).collect()
}

/// The seams among `cands` joined end to end to `group` (through shared vertices, and on
/// through each other), not already in it: the rest of the group's outline, where rounds of
/// an earlier group cut into it.
pub(crate) fn continuations(b: &Body, cands: &[EdgeId], group: &[EdgeId], feature: &str) -> Vec<EdgeId> {
    let ends = |e: EdgeId| [b.edges[e.ix()].start, b.edges[e.ix()].end];
    let mut at: Vec<ploceus_kernel::topo::VertexId> = group.iter().flat_map(|&e| ends(e)).collect();
    let mut pool: Vec<EdgeId> = cands.iter().copied().filter(|e| !group.contains(e) && is_seam(b, *e, feature)).collect();
    let mut out = Vec::new();
    loop {
        let (hit, rest): (Vec<EdgeId>, Vec<EdgeId>) = pool.iter().partition(|&&e| ends(e).iter().any(|v| at.contains(v)));
        if hit.is_empty() {
            break;
        }
        at.extend(hit.iter().flat_map(|&e| ends(e)));
        out.extend(hit);
        pool = rest;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use ploceus_geom::Frame;
    use ploceus_kernel::{BlendKind, ExtrudeNames, Profile, blend, edge_is_sharp_outside, extrude};

    fn sharp(b: &Body) -> Vec<EdgeId> {
        (0..b.edges.len() as u32).map(EdgeId).filter(|&e| edge_is_sharp_outside(b, e)).collect()
    }

    #[test]
    fn seams_are_the_new_edges_where_a_groups_rounds_end() {
        let b0 = extrude(&Frame::WORLD, &Profile::rect(40.0, 30.0), 10.0, &ExtrudeNames::new("body")).unwrap();
        let all = sharp(&b0);
        assert_eq!(all.len(), 12);
        // The first group: the upright edges (as the fallback rounds them first).
        assert!(all.iter().all(|&e| plain(&b0, e)));
        let (ups, flat) = (split_plain(&b0, &all)[0].clone(), split_plain(&b0, &all)[1].clone());
        assert_eq!((ups.len(), flat.len()), (4, 8));
        let b1 = blend(&b0, &ups, BlendKind::Fillet, 2.0, "soft").unwrap();
        // Rounding the corners cut each outline into its 4 straight edges and 4 new arcs: the
        // arcs are seams, and they continue the straight edges the second group still has.
        let left = sharp(&b1);
        let s = seams(&b1, &left, "soft");
        assert_eq!(s.len(), 8, "4 arcs on the top outline and 4 on the bottom");
        let top: Vec<EdgeId> = left.iter().copied().filter(|&e| !s.contains(&e) && b1.edges[e.ix()].curve.eval(b1.edges[e.ix()].t0).z > 5.0).collect();
        assert_eq!(top.len(), 4);
        let more = continuations(&b1, &left, &top, "soft");
        assert_eq!(more.len(), 4, "the top outline's arcs, not the bottom's");
        // With them the outline rounds whole, and nothing sharp is left.
        let mut outline = top.clone();
        outline.extend(more);
        let bottom: Vec<EdgeId> = left.iter().copied().filter(|e| !outline.contains(e)).collect();
        let b2 = blend(&b1, &outline, BlendKind::Fillet, 2.0, "soft").unwrap();
        let b3 = blend(&b2, &sharp(&b2), BlendKind::Fillet, 2.0, "soft").unwrap();
        assert_eq!(bottom.len(), 8);
        assert!(sharp(&b3).is_empty(), "{} sharp edges left", sharp(&b3).len());
        assert!(seams(&b3, &sharp(&b3), "soft").is_empty());
    }
}
