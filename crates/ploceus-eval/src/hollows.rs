//! Hollows made to hold something (a slot, a pocket, a cup's cavity) with nothing modelled in
//! them: their fit is unchecked (N0101, and W0546 for one open to the top). Each copy of a
//! feature made several times is a hollow of its own: sized on its own, and filled or not on
//! its own.

use crate::value::Value;
use crate::{Ev, Status};
use ploceus_geom::Vec3;
use ploceus_lang::ast::{BinOp, Expr, ExprKind, FeatureOp, File, Item, Mode};
use ploceus_lang::diag::Diag;
use ploceus_lang::units::trim;

type Box3 = (Vec3, Vec3);

/// The hollows nothing is modelled in: the N0101 list entries, and the W0546 warnings for
/// those open to the top with no check on them. `moving` names the parts that move on a joint.
pub(crate) fn find(ev: &Ev, file: &File, src: &str, moving: &[String]) -> (Vec<String>, Vec<Diag>) {
    // Filled by any other part: a bought one, or a made one (a lid in its groove).
    let all: Vec<(String, Box3)> = ev.parts.iter().enumerate().filter_map(|(i, p)| Some((p.name.clone(), ev.parts.bounds(i)?))).collect();
    let refs_all: Vec<(String, Box3)> = ev.parts.iter().enumerate().filter(|(_, p)| p.reference).filter_map(|(i, p)| Some((p.name.clone(), ev.parts.bounds(i)?))).collect();
    let checks = check_texts(ev, file, src);
    let mut empty: Vec<String> = Vec::new();
    let mut holders: Vec<Diag> = Vec::new();
    for pm in ev.parts.iter().filter(|p| !p.reference) {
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
            // out to the edges): not a cup, so not W0546; still listed as untested. Probed
            // last, only when it decides the warning.
            if up && !measured && !moves && !pm.body.as_ref().is_some_and(|b| through(b, &boxes)) {
                let idle = on_it.iter().find(|(_, idle)| *idle).map_or(String::new(), |(c, _)| {
                    let c = c.trim().trim_start_matches("check ").trim_start_matches("require ").trim();
                    format!(" (`check {c}` is true whatever its size, so it tests nothing)")
                });
                let span = crate::feat_span(file, &pm.name, &f.name);
                let shown = if n > 1 { size.clone() + &format!(" x{n}") } else { size.clone() };
                holders.push(
                    Diag::warning(
                        "W0546",
                        format!("`{name}` ({shown}) is open to the top with nothing modelled in it and no check on it{idle}, so nothing tests what goes in: that it fits, how far it sits below the rim, and that it can be taken out"),
                        span,
                    )
                    .path(name.clone())
                    .fix(suggest(&name, &boxes.iter().collect::<Vec<_>>(), n, removed, &refs_all)),
                );
            } else {
                empty.push(what);
            }
        }
    }
    (empty, holders)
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

/// Rounded down to a tenth: a bound the hollow meets as it is.
fn below(x: f64) -> String {
    trim(((x + 1e-9) * 10.0).floor() / 10.0)
}

/// Checks to write on an untested hollow, with bounds that hold as it is: from a reference
/// part that fits in it (what is likely meant to go in), else from its own size, said so.
fn suggest(name: &str, copies: &[&(u32, Box3)], n: usize, removed: f64, refs: &[(String, Box3)]) -> String {
    // The smallest copy, filled or not: a check on the feature measures each copy, and the
    // smallest decides.
    let least = |k: usize| copies.iter().map(|(_, b)| dims(b)[k]).fold(f64::INFINITY, f64::min);
    let (w, d) = (least(0), least(1));
    let fits = refs.iter().filter(|(_, b)| {
        let s = dims(b);
        s.x <= w + 1e-9 && s.y <= d + 1e-9
    });
    if let Some((rn, rb)) = fits.max_by(|a, b| (dims(&a.1).x * dims(&a.1).y).total_cmp(&(dims(&b.1).x * dims(&b.1).y))) {
        let s = dims(rb);
        return format!(
            "check what it must take: `check width({name}) >= {}`, `check depth({name}) >= {}`. These bounds are the size of `{rn}`, the largest reference part that fits in it (it is {} x {} mm now): change them to the size of what goes in, with play; or model what goes in as a `reference` part where it sits",
            below(s.x),
            below(s.y),
            r1(w),
            r1(d)
        );
    }
    let vol = if n == 1 && removed > 0.0 { format!(", `check volume({name}) >= {} ml`", below(removed / 1000.0)) } else { String::new() };
    let each = if n > 1 { format!(" (each of the {n} copies is measured, the smallest decides)") } else { String::new() };
    format!(
        "check what it must take: `check width({name}) >= {}`, `check depth({name}) >= {}`{vol}{each}. These bounds are its size now, so they pass as it is: change them to the size of what goes in, with play; or model what goes in as a `reference` part where it sits",
        below(w),
        below(d)
    )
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
