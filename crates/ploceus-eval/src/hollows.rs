//! Hollows made to hold something (a slot, a pocket, a cup's cavity) with nothing modelled in
//! them, open to the top: their fit is unchecked (N0101). Each copy of a
//! feature made several times is a hollow of its own: sized on its own, and filled or not on
//! its own.

use crate::value::Value;
use crate::{Ev, Status};
use ploceus_geom::Vec3;
use ploceus_geom::math::Math;
use ploceus_lang::ast::{BinOp, Expr, ExprKind, FeatureOp, File, Item, Mode};
use ploceus_lang::units::trim;

type Box3 = (Vec3, Vec3);

/// The hollows open to the top that nothing is modelled in and no check reads: the N0101 list
/// entries (what a part is hollowed for, its weight, its look or the air through it, is not
/// known, so this is no warning). `moving` names the parts that move on a joint.
pub(crate) fn find(ev: &Ev, file: &File, src: &str, moving: &[String]) -> Vec<String> {
    // Filled by any other part: a bought one, or a made one (a lid in its groove).
    let all: Vec<(String, Box3)> = ev.parts.iter().enumerate().filter_map(|(i, p)| Some((p.name.clone(), ev.parts.bounds(i)?))).collect();
    let checks = check_texts(ev, file, src);
    let mut empty: Vec<String> = Vec::new();
    for pm in ev.parts.iter().filter(|p| !p.given) {
        let refs: Vec<Box3> = all.iter().filter(|(n, _)| *n != pm.name).map(|x| x.1).collect();
        let mut prev: Option<f64> = None;
        for f in &pm.features {
            let v = f.volume;
            let removed = match (prev, v) {
                (Some(a), Some(b)) => a - b,
                _ => 0.0,
            };
            prev = v.or(prev);
            if f.extent.is_none() {
                continue;
            }
            // A texture's grooves and hollows hold nothing, nor does a part pinched in.
            let texture = ["knurl ", "dimples ", "pinch ", "bend ", "twist "].iter().any(|t| f.summary.starts_with(t));
            let blind = !f.summary.contains("through") && !f.summary.starts_with("hole") && !f.summary.starts_with("shell") && !texture;
            // What `intersect` leaves is the part itself, not a hollow in it.
            let kept = file.items.iter().any(|i| matches!(i, Item::Part(p) if p.name.name == pm.name && p.features.iter().any(|x| x.name.name == f.name && matches!(x.op, FeatureOp::Shape { mode: Mode::Intersect, .. }))));
            if kept || f.status != Status::Ok || removed < 300.0 || !blind {
                continue;
            }
            let boxes = crate::copy_boxes(pm, f);
            let open: Vec<&(u32, Box3)> = boxes.iter().filter(|(_, bx)| !refs.iter().any(|r| overlaps(r, bx))).collect();
            if open.is_empty() {
                continue;
            }
            let name = format!("{}.{}", pm.name, f.name);
            let size = sizes(&open);
            let n = boxes.len();
            let what = if n == 1 {
                format!("`{name}` {size}")
            } else if open.len() == n {
                format!("`{name}` {size} x{n}")
            } else {
                let which: Vec<String> = open.iter().map(|(k, _)| format!("[{k}]")).collect();
                format!("`{name}` {} ({} of {n} copies) {size}", which.join(", "), open.len())
            };
            // Open upward, it is a place to put something (a pocket, a slot, a cup); a
            // hollow open to the side or below is more often saving material.
            let up = pm.feats.iter().find(|x| x.name == f.name).is_some_and(|x| x.instances.iter().any(|i| i.frame.z.z > 0.5));
            // Checked by name, or what the part holds as liquid (`water_held(mug)`). A check
            // always true (`width(x) >= 0`) tests nothing.
            let on_it: Vec<&(String, bool)> = checks.iter().filter(|(c, _)| mentions(c, &name)).collect();
            let measured = on_it.iter().any(|(_, idle)| !idle) || checks.iter().any(|(c, idle)| !idle && c.replace(' ', "").contains(&format!("water_held({}", pm.name)));
            // A part that moves on a joint is not modelled the way it is used (a lid printed open).
            let moves = moving.iter().any(|m| *m == pm.name);
            // Open at both ends (a slot through a plate, a window through a wall, a channel
            // out to the edges): not a cup. Probed last, only when it decides.
            if up && !measured && !moves && !pm.body.as_ref().is_some_and(|b| through(b, &boxes) || roofed(b, &boxes) || beside(b, &boxes)) {
                empty.push(what);
            }
        }
    }
    empty
}

/// The text of every check, and whether it is always true (`width(x) >= 0`, `volume(x) > 0`).
fn check_texts(ev: &Ev, file: &File, src: &str) -> Vec<(String, bool)> {
    file.items
        .iter()
        .filter_map(|i| match i {
            Item::Check { expr, source, span } | Item::Require { expr, source, span } => {
                Some((source.clone().unwrap_or_else(|| src.get(span.start as usize..span.end as usize).unwrap_or("").to_string()), idle(ev, expr)))
            }
            _ => None,
        })
        .collect()
}

/// `gap(a, b) >= 0`, true of any two parts: the two.
pub(crate) fn gap_of_nothing(ev: &Ev, e: &Expr) -> Option<(String, String)> {
    let ExprKind::Binary { op, lhs, rhs } = &e.kind else { return None };
    let (gap, least) = match op {
        BinOp::Ge => (lhs, rhs),
        BinOp::Le => (rhs, lhs),
        _ => return None,
    };
    let ExprKind::Call { callee, args } = &gap.kind else { return None };
    let [a, b] = args.as_slice() else { return None };
    (matches!(&callee.kind, ExprKind::Name(n) if n == "gap") && a.name.is_none() && b.name.is_none() && matches!(ev.eval(least, None, false), Ok(Value::Num(v, _)) if v <= 0.0))
        .then(|| (crate::expr::check_text(&a.value), crate::expr::check_text(&b.value)))
}

/// A size measure compared with nothing above 0: true of any hollow.
fn idle(ev: &Ev, e: &Expr) -> bool {
    let ExprKind::Binary { op, lhs, rhs } = &e.kind else { return false };
    let size = |x: &Expr| matches!(&x.kind, ExprKind::Call { callee, .. } if matches!(&callee.kind, ExprKind::Name(n) if matches!(n.as_str(), "width" | "depth" | "height" | "volume")));
    let at_most_0 = |x: &Expr| matches!(ev.eval(x, None, false), Ok(Value::Num(v, _)) if v <= 0.0);
    match op {
        BinOp::Ge | BinOp::Gt => size(lhs) && at_most_0(rhs),
        BinOp::Le | BinOp::Lt => size(rhs) && at_most_0(lhs),
        _ => false,
    }
}

/// `name` in a check's text as a whole name (`p.slot`, not `p.slots`), any copy of it too.
fn mentions(check: &str, name: &str) -> bool {
    check.match_indices(name).any(|(i, _)| {
        let before = check[..i].chars().next_back();
        let after = check[i + name.len()..].chars().next();
        !before.is_some_and(|c| c.is_alphanumeric() || c == '_' || c == '.') && !after.is_some_and(|c| c.is_alphanumeric() || c == '_')
    })
}

fn overlaps(a: &Box3, b: &Box3) -> bool {
    (0..3).all(|k| a.0[k] < b.1[k] && a.1[k] > b.0[k])
}

/// Every copy opens out of the body at both ends along some axis, across its whole section
/// (its middle and four points round it, so a small drain hole in a cup's floor does not make the
/// cup a through-cut). Copies whose middle is solid (a ring groove) can't be told this way: not
/// through.
fn through(b: &ploceus_kernel::Body, boxes: &[(u32, Box3)]) -> bool {
    if boxes.is_empty() {
        return false;
    }
    // Spread over the copies: at most 12 looked at.
    let step = boxes.len().div_ceil(12);
    boxes.iter().step_by(step).all(|(_, (lo, hi))| {
        let c = (*lo + *hi) * 0.5;
        if crate::inside_body(b, c) {
            return false;
        }
        (0..3).any(|k| {
            let (u, v) = ((k + 1) % 3, (k + 2) % 3);
            let set = |p: Vec3, i: usize, x: f64| match i {
                0 => Vec3 { x, ..p },
                1 => Vec3 { y: x, ..p },
                _ => Vec3 { z: x, ..p },
            };
            [(0.5, 0.5), (0.25, 0.25), (0.75, 0.25), (0.25, 0.75), (0.75, 0.75)].into_iter().all(|(a, bb)| {
                let p = set(set(c, u, lo[u] + (hi[u] - lo[u]) * a), v, lo[v] + (hi[v] - lo[v]) * bb);
                let at = |x: f64| set(p, k, x);
                !crate::inside_body(b, at(lo[k] - 0.05)) && !crate::inside_body(b, at(hi[k] + 0.05))
            })
        })
    })
}

/// Whether the part itself lies over most of every copy: cut into its underside (a stud's bore, an
/// O-ring's groove in a lid), it opens down, however the cut was placed.
fn roofed(b: &ploceus_kernel::Body, boxes: &[(u32, Box3)]) -> bool {
    let step = boxes.len().div_ceil(12).max(1);
    boxes.iter().step_by(step).all(|(_, (lo, hi))| {
        let (mut empty, mut under) = (0, 0);
        for i in 0..5 {
            for j in 0..5 {
                let at = |a: f64, b: f64, k: i32| a + (b - a) * (f64::from(k) + 0.5) / 5.0;
                let p = Vec3 { x: at(lo.x, hi.x, i), y: at(lo.y, hi.y, j), z: 0.5 * (lo.z + hi.z) };
                if crate::inside_body(b, p) {
                    continue;
                }
                empty += 1;
                under += usize::from(!ploceus_kernel::ray_hits(b, p, Vec3::Z).is_empty());
            }
        }
        empty > 0 && 2 * under > empty
    })
}

/// Whether every copy lies open along its side, over a third of the way round or more: a groove in
/// the outside of a grip, a notch in an edge. Nothing stands in it.
fn beside(b: &ploceus_kernel::Body, boxes: &[(u32, Box3)]) -> bool {
    let step = boxes.len().div_ceil(12).max(1);
    boxes.iter().step_by(step).all(|(_, (lo, hi))| {
        let c = (*lo + *hi) * 0.5;
        let open = (0..24)
            .filter(|k| {
                let a = f64::from(*k) * std::f64::consts::TAU / 24.0;
                ploceus_kernel::ray_hits(b, c, Vec3 { x: a.dcos(), y: a.dsin(), z: 0.0 }).is_empty()
            })
            .count();
        !crate::inside_body(b, c) && open >= 8
    })
}

fn r1(x: f64) -> String {
    trim((x * 10.0).round() / 10.0)
}

fn dims((lo, hi): &Box3) -> Vec3 {
    *hi - *lo
}

/// `9.5 x 6 x 9.5 mm`, or the smallest and largest copy when they differ.
fn sizes(open: &[&(u32, Box3)]) -> String {
    let one = |d: Vec3| format!("{} x {} x {}", r1(d.x), r1(d.y), r1(d.z));
    let ds: Vec<Vec3> = open.iter().map(|(_, b)| dims(b)).collect();
    let vol = |d: &Vec3| d.x * d.y * d.z;
    let lo = ds.iter().min_by(|a, b| vol(a).total_cmp(&vol(b))).copied().unwrap_or(Vec3::ZERO);
    let hi = ds.iter().max_by(|a, b| vol(a).total_cmp(&vol(b))).copied().unwrap_or(Vec3::ZERO);
    if one(lo) == one(hi) { format!("{} mm", one(lo)) } else { format!("{} to {} mm", one(lo), one(hi)) }
}

#[cfg(test)]
mod tests {
    use super::mentions;

    #[test]
    fn a_check_mentions_a_feature_by_its_whole_name() {
        assert!(mentions("width(p.slot) >= 3", "p.slot"));
        assert!(mentions("width(p.slot[2]) >= 3", "p.slot"));
        assert!(!mentions("width(p.slots) >= 3", "p.slot"));
        assert!(!mentions("width(xp.slot) >= 3", "p.slot"));
    }
}
