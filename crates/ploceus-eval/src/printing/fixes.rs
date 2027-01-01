//! Fix lines for the printing warnings that are built and checked before they are offered:
//! each candidate line is built on a copy of the part, the copy is analysed lying the same
//! way, and the line is offered only where the problem is gone and nothing new needs support
//! in its place. A rib brace where a chamfer does not fit, a post under an island, a rib
//! across a bridge too long, a teardrop for a level hole.

use super::analyse::{self, Analysis, Issue, Kind, Prepared, Settings};
use super::{MESH, PartPrint};
use crate::Ev;
use ploceus_geom::{Vec3, v3};
use ploceus_lang::ast::Item;
use ploceus_lang::units::trim;

/// A name for a new feature: `base`, else `base2`, `base3`, …
pub(super) fn fresh(base: &str, taken: &[String]) -> String {
    let mut name = base.to_string();
    let mut k = 2;
    while taken.iter().any(|t| *t == name) {
        name = format!("{base}{k}");
        k += 1;
    }
    name
}

/// `line` built on a copy of part `i` and analysed lying on `pp.side`: None where it does not
/// parse, build, or leave a valid solid.
fn trial(ev: &mut Ev, i: usize, pp: &PartPrint, line: &str, s: &Settings) -> Option<Analysis> {
    trial_lines(ev, i, pp, &[line], s)
}

/// Several lines built in turn on one copy of part `i`, as `trial`.
fn trial_lines(ev: &mut Ev, i: usize, pp: &PartPrint, lines: &[&str], s: &Settings) -> Option<Analysis> {
    let (f, d) = ploceus_lang::parser::parse(&format!("part {} material PLA {{\n{}}}\n", pp.part, lines.iter().map(|l| format!("  {l}\n")).collect::<String>()));
    if !d.is_empty() {
        return None;
    }
    let feats = f.items.iter().find_map(|it| if let Item::Part(q) = it { Some(q.features.clone()) } else { None })?;
    if feats.len() != lines.len() {
        return None;
    }
    let mut copy = ev.parts[i].clone();
    let before = ev.diags.len();
    let built = feats.iter().all(|feat| ev.feature(&mut copy, feat).is_ok());
    ev.diags.truncate(before);
    let body = copy.body.as_ref().filter(|_| built)?;
    if !ploceus_kernel::validate(body).is_valid() {
        return None;
    }
    let prep = Prepared::new(body, ploceus_kernel::tessellate(body, &MESH));
    Some(analyse::analyse(&prep, &pp.side, s))
}

/// The copy is better: the issue is gone (by `gone`), no more support than before less the
/// issue's, and no new islands.
fn better(pp: &PartPrint, issue: &Issue, after: &Analysis, gone: impl Fn(&Issue) -> bool) -> bool {
    let a = &pp.analysis;
    after.issues.iter().all(|x| !gone(x)) && after.support <= a.support - issue.area + 1e-6 && after.islands <= a.islands.saturating_sub(matches!(issue.kind, Kind::Island) as usize)
}

/// Same face, same kind of issue.
fn same(issue: &Issue) -> impl Fn(&Issue) -> bool + '_ {
    move |x: &Issue| x.face == issue.face && std::mem::discriminant(&x.kind) == std::mem::discriminant(&issue.kind)
}

/// A ledge or a sloped underside held by a wall on one side, where a chamfer does not fit
/// (an arm flush with the stem it sticks out of): a rib as deep as the underside reaches and
/// as wide as it, in the corner between the wall and the underside. Each side of the wall is
/// tried.
pub(super) fn rib_brace(ev: &mut Ev, i: usize, pp: &PartPrint, issue: &Issue, s: &Settings, taken: &mut Vec<String>) -> Option<String> {
    let feature = issue.face.split(['.', '[']).next()?;
    if issue.face.contains('[') {
        return None;
    }
    // The walls: a ledge names the one holding it; a sloped underside, the features beside it.
    let walls: Vec<String> = match (&issue.kind, issue.wall.as_deref()) {
        (Kind::Ledge { .. }, Some(w)) if w != feature => vec![w.to_string()],
        (Kind::Overhang { .. }, _) => {
            let touches = |lo: Vec3, hi: Vec3| (0..3).all(|k| lo[k] <= issue.hi[k] + 0.5 && issue.lo[k] <= hi[k] + 0.5);
            ev.parts[i].features.iter().filter(|f| f.name != feature && f.extent.is_some_and(|(lo, hi)| touches(lo, hi))).map(|f| f.name.clone()).take(4).collect()
        }
        _ => return None,
    };
    let name = fresh(&format!("{feature}_rib"), taken);
    let ext = issue.hi - issue.lo;
    let e = [ext.x, ext.y, ext.z];
    let down = |x: f64| (x * 100.0).floor() / 100.0;
    for wall in &walls {
        for side in ["+x", "-x", "+y", "-y", "+z", "-z"] {
            // As wide as the issue across one axis; as long as it runs across the other two.
            for k in 0..3 {
                if e[k] <= 0.5 {
                    continue;
                }
                let w = (e[k] * 100.0).round() / 100.0;
                let sizes: Vec<String> = match issue.kind {
                    Kind::Ledge { reach } => vec![trim((reach * 10.0).ceil() / 10.0)],
                    _ => {
                        let l = down((e[(k + 1) % 3].powi(2) + e[(k + 2) % 3].powi(2)).sqrt());
                        vec![format!("[{}, {}]", trim(down(l)), trim(l)), format!("[{}, {}]", trim(down(0.8 * l)), trim(l))]
                    }
                };
                for size in sizes {
                    let line = format!("{name} = add rib(size: {size}, t: {}) between {wall}.side({side}) and {}", trim(w), issue.face);
                    let Some(after) = trial(ev, i, pp, &line, s) else { continue };
                    if better(pp, issue, &after, same(issue)) {
                        taken.push(name);
                        return Some(line);
                    }
                }
            }
        }
    }
    // A ledge sticking out on both sides of its wall (a T, arms through a stem): one rib
    // under each side, as two lines built together.
    if let Kind::Ledge { reach } = issue.kind {
        let size = trim((reach * 10.0).ceil() / 10.0);
        let second = fresh(&format!("{feature}_rib"), &[taken.clone(), vec![name.clone()]].concat());
        for wall in &walls {
            for (a, b) in [("+x", "-x"), ("+y", "-y")] {
                // As thick as the underside is wide across the wall's side.
                let k = if a == "+x" { 1 } else { 0 };
                if e[k] <= 0.5 {
                    continue;
                }
                let w = trim((e[k] * 100.0).round() / 100.0);
                let l1 = format!("{name} = add rib(size: {size}, t: {w}) between {wall}.side({a}) and {}", issue.face);
                let l2 = format!("{second} = add rib(size: {size}, t: {w}) between {wall}.side({b}) and {}", issue.face);
                let Some(after) = trial_lines(ev, i, pp, &[&l1, &l2], s) else { continue };
                if better(pp, issue, &after, same(issue)) {
                    taken.push(name);
                    taken.push(second);
                    // Shown as two lines in backticks by the caller.
                    return Some(format!("{l1}`, `{l2}"));
                }
            }
        }
    }
    None
}

/// Where a ray down from `p` first meets part `i`, else the bottom of the part (the bed).
fn floor_under(ev: &Ev, i: usize, p: Vec3) -> Option<f64> {
    let b = ev.parts[i].body.as_ref()?;
    let hit = ploceus_kernel::ray_hits(b, p, v3(0.0, 0.0, -1.0)).into_iter().map(|(t, _)| t).find(|t| *t > 1e-6);
    match hit {
        Some(t) => Some(p.z - t),
        None => {
            let m = ploceus_kernel::tessellate(b, &MESH);
            Some(m.positions.iter().map(|q| q.z).fold(f64::INFINITY, f64::min))
        }
    }
}

/// An island (lying as modelled, +z up): a post under it, from the part below (or the bed)
/// up to it, as wide as the island (a narrower one leaves a ledge round its top).
pub(super) fn island_post(ev: &mut Ev, i: usize, pp: &PartPrint, issue: &Issue, s: &Settings, taken: &mut Vec<String>) -> Option<String> {
    if issue.kind != Kind::Island || pp.side != "-z" {
        return None;
    }
    let feature = issue.face.split(['.', '[']).next()?;
    let name = fresh(&format!("{feature}_post"), taken);
    let c = (issue.lo + issue.hi) * 0.5;
    let top = issue.lo.z;
    let floor = floor_under(ev, i, v3(c.x, c.y, top - 1e-3))?;
    let h = top - floor;
    if !(h > 0.2) {
        return None;
    }
    let side = |e: f64| (e.max(3.0 * s.nozzle.max(0.4)) * 100.0).round() / 100.0;
    let (w, d) = (side(issue.hi.x - issue.lo.x), side(issue.hi.y - issue.lo.y));
    let r = |x: f64| trim((x * 100.0).round() / 100.0);
    let line = format!("{name} = add box({}, {}, h: {}) at {{x: {}, y: {}, z: {}}}", r(w), r(d), r(h), r(c.x), r(c.y), r(floor));
    if another_there(ev, i, v3(c.x - 0.5 * w, c.y - 0.5 * d, floor), v3(c.x + 0.5 * w, c.y + 0.5 * d, top)) {
        return None;
    }
    let after = trial(ev, i, pp, &line, s)?;
    let near = |x: &Issue| x.kind == Kind::Island && x.face == issue.face;
    if better(pp, issue, &after, near) {
        taken.push(name);
        return Some(line);
    }
    None
}

/// Whether another part is somewhere in this box: a hinge's knuckles in turn with these, whose
/// place a post would fill.
fn another_there(ev: &Ev, i: usize, lo: Vec3, hi: Vec3) -> bool {
    let up = v3(0.0, 0.0, 1.0);
    ev.parts.iter().enumerate().filter(|(k, _)| *k != i).filter_map(|(_, p)| p.body.as_ref()).any(|b| {
        (0..9).any(|k| {
            let at = |n: usize, a: f64, b: f64| a + (b - a) * [0.1, 0.5, 0.9][n];
            let from = v3(at(k % 3, lo.x, hi.x), at(k / 3, lo.y, hi.y), lo.z);
            // (Its material somewhere above the floor and under the top.)
            crate::hardware::spans(b, from, up).iter().any(|s| s.0 < hi.z - lo.z - 0.05)
        })
    })
}

/// A bridge too long (lying as modelled, +z up): ribs under it from the floor below, across
/// the span, splitting it into bridges the material spans. Both ways across are tried.
pub(super) fn bridge_ribs(ev: &mut Ev, i: usize, pp: &PartPrint, issue: &Issue, s: &Settings, taken: &mut Vec<String>) -> Option<String> {
    let Kind::Bridge { span } = issue.kind else { return None };
    if pp.side != "-z" {
        return None;
    }
    let feature = issue.face.split(['.', '[']).next()?;
    let name = fresh(&format!("{feature}_rib"), taken);
    let t = (2.0 * s.nozzle.max(0.4) * 2.0).max(1.6);
    let n = ((span + t) / (s.max_bridge + t)).ceil().max(2.0) as usize - 1;
    let c = (issue.lo + issue.hi) * 0.5;
    let top = issue.lo.z;
    let floor = floor_under(ev, i, v3(c.x, c.y, top - 1e-3))?;
    let h = top - floor;
    if !(h > 0.2) {
        return None;
    }
    let r = |x: f64| trim((x * 100.0).round() / 100.0);
    let ext = issue.hi - issue.lo;
    // Across x (ribs standing in y-z planes, spaced along x), then across y.
    for along_x in [true, false] {
        let (len, across) = if along_x { (ext.x, ext.y) } else { (ext.y, ext.x) };
        if (len - span).abs() > 0.25 * span.max(1.0) {
            continue;
        }
        let pitch = len / (n + 1) as f64;
        let (sx, sy) = if along_x { (t, across) } else { (across, t) };
        let feet: Vec<Vec3> = (1..=n).map(|k| if along_x { v3(issue.lo.x + pitch * k as f64, c.y, floor) } else { v3(c.x, issue.lo.y + pitch * k as f64, floor) }).collect();
        let half = v3(0.5 * sx, 0.5 * sy, 0.0);
        if feet.iter().any(|q| another_there(ev, i, *q - half, *q + half + v3(0.0, 0.0, h))) {
            continue;
        }
        let pts: Vec<String> = feet.iter().map(|q| format!("{{x: {}, y: {}, z: {}}}", r(q.x), r(q.y), r(q.z))).collect();
        let line = format!("{name} = add box({}, {}, h: {}) at {}", r(sx), r(sy), r(h), pts.join(", "));
        let Some(after) = trial(ev, i, pp, &line, s) else { continue };
        let still = |x: &Issue| matches!(x.kind, Kind::Bridge { .. }) && x.face == issue.face;
        if better(pp, issue, &after, still) && after.bridges.iter().filter(|x| x.face == issue.face).all(|x| matches!(x.kind, Kind::Bridge { span } if span <= s.max_bridge + 1e-6)) {
            taken.push(name);
            return Some(line);
        }
    }
    None
}

/// Is it the flat round end of something cut (a blind bore, a socket, the ceiling of a pot)?
pub(super) fn round_end(p: &crate::PartModel, issue: &Issue) -> bool {
    let Kind::Bridge { span } = issue.kind else { return false };
    let feature = crate::value::split_copy(issue.face.split('.').next().unwrap_or("")).0;
    let ext = issue.hi - issue.lo;
    let round = std::f64::consts::FRAC_PI_4 * ext.x * ext.y;
    p.cuts.iter().any(|c| c == feature) && ext.x > 0.8 * span && ext.y > 0.8 * span && (issue.area / round - 1.0).abs() < 0.05
}

/// The flat round end of a hole closed by a cone at 45 degrees, as a line that was built and
/// checked. A rib there would stand in the way of what goes into the hole.
pub(super) fn cone_end(ev: &mut Ev, i: usize, pp: &PartPrint, issue: &Issue, s: &Settings, taken: &mut Vec<String>) -> Option<String> {
    let ext = issue.hi - issue.lo;
    if pp.side != "-z" || !round_end(&ev.parts[i], issue) || (ext.x - ext.y).abs() > 0.05 * ext.x {
        return None;
    }
    let feature = issue.face.split(['.', '[']).next()?;
    let name = fresh(&format!("{feature}_roof"), taken);
    let (d, c) = (ext.x.min(ext.y), (issue.lo + issue.hi) * 0.5);
    let r = |x: f64| trim((x * 100.0).round() / 100.0);
    // (A hair inside the rim, so that the cone meets the end and not the wall.)
    let foot = ((d - 0.1) * 10.0).floor() / 10.0;
    let line = format!("{name} = cut cone({}, 1.6, h: {}) at {{x: {}, y: {}, z: {}}}", r(foot), r((foot - 1.6) / 2.0), r(c.x), r(c.y), r(issue.lo.z));
    let after = trial(ev, i, pp, &line, s)?;
    let still = |x: &Issue| matches!(x.kind, Kind::Bridge { .. }) && x.face == issue.face;
    (better(pp, issue, &after, still) && after.bridges.iter().all(|x| x.face != issue.face)).then(|| {
        taken.push(name);
        line
    })
}

/// The long upper edge of a shallow recess (an inlay's seat), sloped at 45 degrees nearly as deep
/// as the recess, as a line that was built and checked.
pub(super) fn sloped_ledge(ev: &mut Ev, i: usize, pp: &PartPrint, issue: &Issue, s: &Settings, taken: &mut Vec<String>) -> Option<String> {
    let feature = issue.face.split('.').next()?;
    if !ev.parts[i].cuts.iter().any(|c| c == crate::value::split_copy(feature).0) || issue.face.contains('[') {
        return None;
    }
    let ext = issue.hi - issue.lo;
    let mut across = [ext.x, ext.y, ext.z];
    across.sort_by(f64::total_cmp);
    let deep = across[1];
    if !(deep > 0.4 && deep <= 3.0 && across[2] > 4.0 * deep) {
        return None;
    }
    let name = fresh(&format!("{feature}_slope"), taken);
    let line = format!("{name} = chamfer edges({}, {feature}.opening) {}", issue.face, trim(((deep - 0.4) * 10.0).round() / 10.0));
    let after = trial(ev, i, pp, &line, s)?;
    let still = |x: &Issue| x.face == issue.face && matches!(x.kind, Kind::Bridge { span } if span > s.max_bridge);
    better(pp, issue, &after, still).then(|| {
        taken.push(name);
        line
    })
}

/// A round hole lying level, too big to bridge: a plain `hole(…)` takes a 45-degree point on
/// top (`print: teardrop`). The feature's name and its call, for the fix line.
pub(super) fn teardrop(ev: &Ev, i: usize, issue: &Issue) -> Option<String> {
    let Kind::Hole { .. } = issue.kind else { return None };
    let feature = issue.face.split(['.', '[']).next()?;
    let f = ev.parts[i].features.iter().find(|f| f.name == feature)?;
    // Plain holes only (a fit hole or a counterbore cannot take a print shape).
    if !f.summary.starts_with("hole d") || f.summary.contains(" fit ") || f.summary.contains("cbore") || f.summary.contains("csk") || f.summary.contains("teardrop") || f.summary.contains("diamond") {
        return None;
    }
    Some(feature.to_string())
}
