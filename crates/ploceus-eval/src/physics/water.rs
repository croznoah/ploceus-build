//! Water beyond `water_held`: each basin by the face it stands on, where it overflows and into
//! what, its drain holes and how long they take to empty it, what surface tension keeps back,
//! and where rain runs off. `drain_time(part)` and `water_left(part)` make them checks.

use ploceus_lang::ast::Item;
use super::{Answer, Cx, Res, face_near, positional, pt, r1};
use crate::kept::{Kept, Key};
use ploceus_lang::units::{Dim, trim};
use ploceus_sim::water::{self, SpillTo, WaterOptions, WaterResult};

/// The water analysis of a part as it sits (standing on the table, or held up by another part)
/// with its parts posed as given.
pub(crate) fn analyse_mesh(m: &ploceus_kernel::Mesh, on_counter: bool) -> WaterResult {
    analyse_at(m, on_counter, None)
}

/// The water on a mesh, kept between builds by its geometry (a few dozen at most): the same
/// part rebuilt answers at once.
fn analyse_at(m: &ploceus_kernel::Mesh, on_counter: bool, cell: Option<f64>) -> WaterResult {
    static WATER: Kept<WaterResult> = Kept::new(48);
    let mut key = Key::new(4);
    key.mesh(&m.positions, &m.triangles);
    key.word(on_counter as u64);
    key.word(cell.map_or(u64::MAX, f64::to_bits));
    (*WATER.get(key, || water::analyse(&super::solid_mesh(m), &WaterOptions { on_counter, cell, ..WaterOptions::default() }), |_| true)).clone()
}

/// The facts' grid: 1/120 of the footprint, never finer than 0.4 mm; 1/200, as the checks', for
/// a part with a way through it (coarser, water leaks through a can's thin sloping spout).
fn facts_cell(m: &ploceus_kernel::Mesh) -> Option<f64> {
    let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
    for p in &m.positions {
        lo = [lo[0].min(p.x), lo[1].min(p.y)];
        hi = [hi[0].max(p.x), hi[1].max(p.y)];
    }
    let span = (hi[0] - lo[0]).max(hi[1] - lo[1]);
    // (Corners less edges plus faces: 2 for a solid with no way through it, 0 for a ring.)
    let used = m.triangles.iter().flatten().collect::<std::collections::HashSet<_>>().len() as i64;
    let through = used - m.triangles.len() as i64 / 2 < 2;
    span.is_finite().then(|| (span / if through { 200.0 } else { 120.0 }).max(0.4))
}

/// Whether a part stands on the table (its bottom is the lowest of the design) rather than
/// being held up by another part.
fn on_counter(cx: &Cx, i: usize) -> bool {
    let low = |k: usize| cx.ev.parts[k].body.as_ref().and_then(|b| b.bounds()).map(|b| b.0.z);
    let Some(mine) = low(i) else { return true };
    // (`mounted on wall`: nothing stands on anything.)
    if cx.ev.mounted {
        return false;
    }
    !(0..cx.ev.parts.len()).any(|k| k != i && !cx.ev.parts[k].fixed && low(k).is_some_and(|z| z < mine - 0.1))
}

fn analyse(cx: &Cx, i: usize) -> Res<WaterResult> {
    let m = cx.mesh(i).ok_or_else(|| format!("`{}` did not build", cx.ev.parts[i].name))?;
    Ok(analyse_mesh(&m, on_counter(cx, i)))
}

fn time(t: f64) -> String {
    ploceus_lang::units::show((t * 100.0).round() / 100.0, Dim::TIME)
}

/// The basins of a part as digest text, each named by the face it stands on.
pub(crate) fn describe(cx: &Cx, i: usize, r: &WaterResult) -> Vec<String> {
    describe_posed(cx, i, r, &ploceus_geom::Frame::WORLD)
}

/// As `describe`, for a part moved to `pose` (its points shown where they are, its faces
/// named from where they were built).
pub(crate) fn describe_posed(cx: &Cx, i: usize, r: &WaterResult, pose: &ploceus_geom::Frame) -> Vec<String> {
    let face_near = |cx: &Cx, i: usize, p: ploceus_geom::Vec3| face_near(cx, i, pose.to_local(p));
    let mut out = Vec::new();
    for (k, b) in r.basins.iter().enumerate() {
        let on = face_near(cx, i, b.lowest).map(|f| format!(" on `{f}`")).unwrap_or_default();
        let to = match &b.spills_to {
            SpillTo::Basin(j) => format!("into basin {}", j + 1),
            SpillTo::OffPart(p) => format!("off the part near {}{}", pt(*p), face_near(cx, i, *p).map(|f| format!(" over `{f}`")).unwrap_or_default()),
            SpillTo::Under(p) => format!("down under the part near {}", pt(*p)),
        };
        let mut s = format!("basin {}{on}: {} ml, {} mm deep, lowest at {}; overflows at {} {to}", k + 1, trim((b.volume / 10.0).round() / 100.0), r1(b.deepest), pt(b.lowest), pt(b.sill));
        match b.drain_time_s {
            None => s += &format!("; no drain: it holds it all (a drain hole at {} or a floor sloping to an edge empties it)", pt(b.lowest)),
            Some(t) => {
                let holes: Vec<String> = b.drains.iter().map(|d| format!("{} mm at {}", r1(d.diameter_mm), pt(d.at))).collect();
                s += &format!("; drains through {} hole(s) ({}) in {}", b.drains.len(), holes.join(", "), time(t));
                if b.left > 1.0 {
                    s += &format!(", leaving {} ml", trim((b.left / 10.0).round() / 100.0));
                    if b.held_by_tension > 1.0 {
                        let head = b.drains.iter().map(|d| d.held_head_mm).fold(f64::INFINITY, f64::min);
                        s += &format!(
                            " ({} ml of it held by surface tension: water under {} mm deep does not push through the holes; slope the floor down to the holes so it runs in, or double the hole size to halve that depth)",
                            trim((b.held_by_tension / 10.0).round() / 100.0),
                            r1(head)
                        );
                    }
                }
            }
        }
        out.push(s);
    }
    out.extend(r.notes.iter().cloned());
    out
}

/// `drain_time(part)`: the slowest basin's time to drain; `water_left(part)`: what stays.
pub(crate) fn check(cx: &Cx, name: &str, args: &[ploceus_lang::ast::Arg]) -> Res<Answer> {
    let first = positional(args).into_iter().next().ok_or_else(|| format!("`{name}` needs a part: `{name}(dish)`"))?;
    let i = cx.part_arg(first)?;
    let r = analyse(cx, i)?;
    let tier = format!("tier: water columns on a {} mm grid, Torricelli drains (Cd 0.61), surface tension over small holes", trim((r.cell * 100.0).round() / 100.0));
    let basins = describe(cx, i, &r);
    let what = if basins.is_empty() { "nothing pools: it runs off everywhere".to_string() } else { basins.join("; ") };
    if name == "water_left" {
        return Ok(Answer::Measure(r.left, Dim::VOLUME, format!(" after draining ({}) [{tier}]", what)));
    }
    if r.basins.is_empty() {
        return Ok(Answer::Measure(0.0, Dim::TIME, format!(" ({what}) [{tier}]")));
    }
    // (What never runs out is not drained: a dip under the drain, or a hole the water skins over. The
    // skin that lies on any flat floor, as deep as a puddle stands on plastic, is not counted.)
    let held: f64 = r.basins.iter().map(|b| b.volume).sum();
    let skin: f64 = r.basins.iter().filter(|b| b.drains.iter().any(|d| d.held_head_mm <= 4.0)).map(|b| b.held_by_tension).sum();
    if r.left - skin > (0.02 * held).max(200.0) {
        return Ok(Answer::Measure(f64::INFINITY, Dim::TIME, format!(": it never empties, {} ml stays ({what}) [{tier}]", trim((r.left / 10.0).round() / 100.0))));
    }
    let slowest = r.basins.iter().map(|b| b.drain_time_s.unwrap_or(f64::INFINITY)).fold(0.0, f64::max);
    Ok(Answer::Measure(slowest, Dim::TIME, format!(" ({what}) [{tier}]")))
}

/// The `water:` facts: every part that keeps water after a rinse, basin by basin.
pub(crate) fn facts(cx: &Cx) -> Vec<String> {
    let mut out = Vec::new();
    // (A part that is checked to hold water is meant to. The table under a hole is no plug.)
    let asked: Vec<String> = cx.file.iter().flat_map(|f| &f.items).filter_map(|i| if let Item::Check { expr, .. } | Item::Require { expr, .. } = i { Some(crate::expr::check_text(expr).replace(' ', "")) } else { None }).collect();
    // (Told where the design asks about water; for the rest the part's own line says what stays in it.)
    if !asked.iter().any(|c| ["water_held(", "drain_time(", "water_left("].iter().any(|w| c.contains(w))) {
        return out;
    }
    let meant = |p: &str| asked.iter().any(|c| c.contains('>') && (c.starts_with(&format!("water_held({p})")) || c.starts_with(&format!("water_held({p},"))));
    let all: Vec<_> = cx.ev.parts.iter().enumerate().filter(|(_, p)| !p.given && p.water.is_some() && p.body.is_some() && !meant(&p.name)).filter_map(|(i, _)| Some((i, cx.mesh(i)?, false))).collect();
    let each: Vec<(&ploceus_kernel::Mesh, bool)> = all.iter().map(|x| (&*x.1, x.2)).collect();
    let found = ploceus_kernel::par::map(&each, |(m, on)| analyse_at(m, *on, facts_cell(m)));
    for (&(i, ..), r) in all.iter().zip(&found) {
        let p = &cx.ev.parts[i];
        if r.basins.is_empty() {
            continue;
        }
        let total: f64 = r.basins.iter().map(|b| b.volume).sum();
        // (Most things stay dry: one plain line first, for the one that does not.)
        let mut s = format!("water: left out in the wet, `{}` fills with up to {} ml in {} basin(s), {} ml stays after draining (nothing to do for a thing that stays dry or is meant to hold it): {}", p.name, trim((total / 10.0).round() / 100.0), r.basins.len(), trim((r.left / 10.0).round() / 100.0), describe(cx, i, r).join("; "));
        if let Some(run) = r.runoff.iter().max_by(|a, b| a.share.total_cmp(&b.share)) {
            s += &format!("; most rain ({}%) leaves {} near {}", trim((run.share * 100.0).round()), if run.under { "underneath" } else { "over the edge" }, pt((run.lo + run.hi) * 0.5));
        }
        s += " [tier: water columns, Torricelli drains; `check drain_time(…)`, `check water_left(…)`]";
        out.push(s);
    }
    out
}
