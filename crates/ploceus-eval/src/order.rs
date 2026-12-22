//! Assembly order: `check assembly_order()`. The order the parts and screws go in, each put
//! in past the parts already there, and a screwdriver's way in to every screw when it goes in.
//!
//! Worked out backwards, by taking the assembly apart: at each step a screw whose driver has a
//! clear straight way in comes out first; then a part that no screw left holds and that the
//! planner (`plan`) gets out past the rest. A screw holds the part its hole is in and the part
//! it bites into (the first part along the hole's axis beyond its own). Parts fixed in the
//! world (`fixed` reference parts: a desk, a wall) stay to the end. The order to assemble is
//! the reverse; at a step where nothing can come out, what is stuck and why is the answer.

use ploceus_geom::math::Math;
use crate::plan::{Solid, dir_word, plan};
use crate::{Ev, PartModel};
use ploceus_geom::{Frame, Vec3};
use ploceus_lang::ast::{Arg, ExprKind};
use ploceus_lang::units::trim;
use std::time::Instant;

fn r1(x: f64) -> f64 {
    let v = (x * 10.0).round() / 10.0;
    if v == 0.0 { 0.0 } else { v }
}

/// A group of screws: those of one hole feature, the part they bite into.
struct Screws {
    size: String,
    part: usize,
    feature: String,
    into: Vec<usize>,
    frames: Vec<Frame>,
    d: f64,
}

/// How far a screwdriver gets straight in to a screw at `fr` (its head at the origin, the driver
/// coming down from +z), against the parts `present`: the first part in its way, and how far up.
const REACH: f64 = 80.0;

fn driver_blocked(fr: &Frame, d: f64, present: &[&Solid]) -> Option<(String, f64)> {
    // The same probes as the screws note: the axis, and four points at the head's radius
    // along the hole's own x and y (a socket or pan head's radius, 0.85 d).
    let r = 0.85 * d;
    let mut best: Option<(String, f64)> = None;
    for k in 0..5 {
        let off = if k == 0 {
            Vec3::ZERO
        } else {
            let a = std::f64::consts::FRAC_PI_2 * k as f64;
            fr.x * (r * a.dcos()) + fr.y * (r * a.dsin())
        };
        let o = fr.origin + off + fr.z * 0.1;
        for s in present {
            if let Some((t, _)) = s.bvh.first_hit_before(o, fr.z, 1e-6, REACH)
                && best.as_ref().is_none_or(|b| t < b.1)
            {
                best = Some((s.name.clone(), t + 0.1));
            }
        }
    }
    best
}

/// The part a screw at `fr` bites into: the first other part along its axis below the head.
fn bites(ev: &Ev, own: usize, fr: &Frame, d: f64) -> Option<usize> {
    let mut best: Option<(f64, usize)> = None;
    for k in 0..4 {
        let a = std::f64::consts::FRAC_PI_2 * k as f64 + 0.3;
        let o = fr.origin + (fr.x * a.dcos() + fr.y * a.dsin()) * (0.5 * d + 0.03);
        for (i, q) in ev.parts.iter().enumerate() {
            if i == own {
                continue;
            }
            let Some(b) = &q.body else { continue };
            for (t, _) in ploceus_kernel::ray_hits(b, o, -fr.z) {
                if t > 0.05 && t <= 40.0 && best.is_none_or(|x| t < x.0) {
                    best = Some((t, i));
                }
            }
        }
    }
    best.map(|b| b.1)
}

enum Step {
    Part { i: usize, how: String },
    Screws { g: usize, driver: String },
}

/// `check assembly_order()`: an order the parts and screws go in. `first: base` names the
/// part it starts from; `budget: 5 s` searches longer.
pub(crate) fn check_order(ev: &Ev, args: &[Arg]) -> Result<(Option<bool>, String), String> {
    let t0 = Instant::now();
    let budget = crate::plan::budget_arg(ev, args, 3000.0)?;
    let first = match args.iter().find(|a| a.name.as_ref().is_some_and(|n| n.name == "first")) {
        Some(a) => match &a.value.kind {
            ExprKind::Name(n) => Some(*ev.part_index.get(n).filter(|&&i| i < ev.parts.len()).ok_or_else(|| format!("no part `{n}`"))?),
            _ => return Err("`first` names the part it starts from: `first: box`".into()),
        },
        None => None,
    };
    let parts: Vec<usize> = (0..ev.parts.len()).filter(|&i| ev.parts[i].body.is_some()).collect();
    if parts.len() < 2 {
        return Ok((Some(true), "one part: nothing to put together".into()));
    }
    let solids: Vec<Option<Solid>> = ev.parts.iter().map(Solid::new).collect();
    // The screws, grouped by the hole feature they go through.
    let mut screws: Vec<Screws> = Vec::new();
    for &i in &parts {
        let pm: &PartModel = &ev.parts[i];
        for (feat, size, d, frames) in &pm.screws {
            let mut into: Vec<usize> = Vec::new();
            for fr in frames {
                if let Some(j) = bites(ev, i, fr, *d)
                    && !into.contains(&j)
                {
                    into.push(j);
                }
            }
            screws.push(Screws { size: size.clone(), part: i, feature: feat.clone(), into, frames: frames.clone(), d: *d });
        }
    }
    // A clearance hole that carries on another part's screw (the lid's screw runs on through
    // the box to its nut) is not a screw of its own: its head is in the other part.
    let carried = |g: &Screws| {
        g.frames.iter().all(|f| {
            screws.iter().any(|h| {
                h.part != g.part
                    && h.frames.iter().any(|f2| {
                        let dv = f2.origin - f.origin;
                        f2.z.dot(f.z) > 0.999 && (dv - f.z * dv.dot(f.z)).length() < 0.3 && dv.dot(f.z) > 0.05
                    })
            })
        })
    };
    let own: Vec<bool> = screws.iter().map(|g| !carried(g)).collect();
    let fixed: Vec<usize> = parts.iter().copied().filter(|&i| ev.parts[i].fixed).collect();
    // The part it starts from: the one named, else the largest made part (the box, not the
    // board that goes in it).
    let vol = |i: usize| ev.parts[i].mass_props().map_or(0.0, |m| m.volume);
    let first = first.or_else(|| {
        if !fixed.is_empty() {
            return None;
        }
        let made: Vec<usize> = parts.iter().copied().filter(|&i| !ev.parts[i].reference).collect();
        let pool = if made.is_empty() { &parts } else { &made };
        pool.iter().copied().max_by(|&a, &b| vol(a).total_cmp(&vol(b)))
    });
    let mut left: Vec<usize> = parts.clone();
    let mut screws_left: Vec<usize> = (0..screws.len()).filter(|&g| own[g] && !screws[g].into.is_empty()).collect();
    let mut out: Vec<Step> = Vec::new();
    let mut stuck: Option<String> = None;
    let per_part = (budget / parts.len() as f64).clamp(150.0, 1200.0);
    // The budget is counted in the planner's work (rays cast), not the clock, so the verdict
    // does not change with how busy the machine is.
    let mut spent_ms = 0.0f64;
    loop {
        let movable: Vec<usize> = left.iter().copied().filter(|i| !fixed.contains(i) && Some(*i) != first).collect();
        let present: Vec<&Solid> = left.iter().filter_map(|&i| solids[i].as_ref()).collect();
        // Screws out first: those the driver can reach.
        if let Some(k) = screws_left.iter().position(|&g| screws[g].frames.iter().all(|fr| driver_blocked(fr, screws[g].d, &present).is_none())) {
            let g = screws_left.remove(k);
            let fr = screws[g].frames[0];
            out.push(Step::Screws { g, driver: format!("driver from {}, clear for {} mm", dir_word(fr.z), trim(REACH)) });
            continue;
        }
        let base_only = movable.is_empty() || left.len() == 1;
        if base_only {
            break;
        }
        // A part no screw left holds, that comes out past the rest. Smaller parts first.
        // Try parts that come straight out (depth 0, slides only) before running multi-step
        // searches with turns on a part currently blocked by another part that lifts right off.
        let mut order = movable.clone();
        order.sort_by(|&a, &b| ev.parts[a].mass_props().map_or(0.0, |m| m.volume).total_cmp(&ev.parts[b].mass_props().map_or(0.0, |m| m.volume)));
        let mut removed = None;
        let mut reasons: Vec<String> = Vec::new();
        let mut unheld: Vec<usize> = Vec::new();
        for &i in &order {
            if let Some(&g) = screws_left.iter().find(|&&g| screws[g].part == i || screws[g].into.contains(&i)) {
                let s = &screws[g];
                let blocker = s.frames.iter().find_map(|fr| driver_blocked(fr, s.d, &present));
                reasons.push(format!(
                    "`{}` is held by the {} screws through `{}.{}`{}",
                    ev.parts[i].name,
                    s.size,
                    ev.parts[s.part].name,
                    s.feature,
                    blocker.map(|(b, t)| format!(", and `{b}` blocks the driver {} mm above them", trim(r1(t)))).unwrap_or_default()
                ));
                continue;
            }
            if solids[i].is_some() {
                unheld.push(i);
            }
        }
        // Pass 1: fast straight-out check (depth 0, no turns).
        for &i in &unheld {
            if spent_ms > budget {
                break;
            }
            let Some(m) = solids[i].as_ref() else { continue };
            let obs: Vec<&Solid> = left.iter().filter(|&&j| j != i).filter_map(|&j| solids[j].as_ref()).collect();
            let p = crate::plan::plan_straight(m, &obs, per_part * 0.2);
            spent_ms += p.rays as f64 / crate::plan::RAYS_PER_MS;
            if let Some(w) = p.way_in() {
                removed = Some((i, w));
                break;
            }
        }
        // Pass 2: full multi-step planner with turns only when no unheld part comes straight out.
        if removed.is_none() {
            for &i in &unheld {
                if spent_ms > budget {
                    break;
                }
                let Some(m) = solids[i].as_ref() else { continue };
                let obs: Vec<&Solid> = left.iter().filter(|&&j| j != i).filter_map(|&j| solids[j].as_ref()).collect();
                let p = plan(m, &obs, 3, per_part);
                spent_ms += p.rays as f64 / crate::plan::RAYS_PER_MS;
                match p.way_in() {
                    Some(w) => {
                        removed = Some((i, w));
                        break;
                    }
                    None => reasons.push(format!("`{}` finds no way out past the rest{}", ev.parts[i].name, if p.out_of_time { " within its share of the budget" } else { "" })),
                }
            }
        }
        match removed {
            Some((i, how)) => {
                left.retain(|&j| j != i);
                out.push(Step::Part { i, how });
            }
            None => {
                let over = spent_ms > budget;
                stuck = Some(format!("{}{}", reasons.join("; "), if over { " (the time budget ran out: try `budget: 8 s`)" } else { "" }));
                break;
            }
        }
    }
    let ms = t0.elapsed().as_secs_f64() * 1e3;
    let name = |i: usize| ev.parts[i].name.clone();
    if let Some(why) = stuck {
        let left_names: Vec<String> = left.iter().map(|&i| format!("`{}`", name(i))).collect();
        let over = why.contains("time budget");
        let detail = format!("{} cannot be put together in any order found ({} ms): {why}. Open a way in for one of them, or change which part holds which", left_names.join(", "), ms.round());
        return Ok((if over { None } else { Some(false) }, detail));
    }
    // Assembly is the reverse of taking it apart.
    let mut steps: Vec<String> = Vec::new();
    let mut bases: Vec<String> = left.iter().map(|&i| format!("`{}`", name(i))).collect();
    bases.sort();
    steps.push(format!("1. start with {}", bases.join(" and ")));
    for (k, s) in out.iter().rev().enumerate() {
        let n = k + 2;
        steps.push(match s {
            Step::Part { i, how } => format!("{n}. `{}`: {how}", name(*i)),
            Step::Screws { g, driver } => {
                let s = &screws[*g];
                format!("{n}. {} x {} through `{}.{}` into `{}` ({driver})", s.frames.len(), s.size, name(s.part), s.feature, s.into.iter().map(|&j| name(j)).collect::<Vec<_>>().join("`, `"))
            }
        });
    }
    let unheld = screws.iter().zip(&own).filter(|(s, o)| **o && s.into.is_empty()).count();
    let tail = if unheld > 0 { format!("; {unheld} screw hole group{} bite into nothing modelled, so not in the order", if unheld == 1 { "" } else { "s" }) } else { String::new() };
    Ok((Some(true), format!("{} ({} ms{tail})", steps.join("; "), ms.round())))
}
