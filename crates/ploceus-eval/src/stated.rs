//! What a design states beside its loads: how warm it is there, how often a load comes and goes, how
//! long it stays, and where the parts are welded. A strength check counts these, or it is no pass: it
//! says what it leaves out and which check answers that.

use crate::loads::{Load, LoadCase};
use crate::value::Value;
use crate::{CheckReport, Ev, PartModel};
use ploceus_lang::ast::{Arg, Expr, ExprKind, File, Item};
use ploceus_lang::units::{Dim, ZERO_C, trim};
use ploceus_sim::material::Material;
use ploceus_sim::softening;

/// A load that comes and goes less often than this tires nothing that it does not break at once.
const OFTEN: f64 = 1000.0;
/// One that stays for less than this, in hours, is what strength is measured under.
const LONG: f64 = 0.1;

/// How warm the room of a load case is, °C and in words, and whether something heats what is in it.
/// What is written outside the cases is in every one; a case that only says how warm it is (`named` are
/// those with loads) goes with the loads outside: the warmest of those.
pub(crate) fn room(ev: &Ev, file: &File, case: &str, named: &[&str]) -> (Option<(f64, String)>, bool) {
    type Warm = Option<(f64, String)>;
    let (mut shared, mut own, mut alone, mut heated): (Warm, Warm, Warm, bool) = (None, None, None, false);
    for it in &file.items {
        let Item::Loads { case: of, lines, .. } = it else { continue };
        let only = of.as_ref().is_some_and(|c| !named.contains(&c.name.as_str()));
        let with = of.as_ref().is_none_or(|c| c.name == case || case == "main" && only);
        for l in lines.iter().filter(|l| with || only && l.kind.name == "ambient") {
            match (l.kind.name.as_str(), &l.value) {
                ("heat", _) => heated = true,
                ("ambient", Some(v)) => {
                    let t = match ev.eval(v, None, false) {
                        Ok(Value::Num(t, Some(d))) if d == Dim::TEMPERATURE => Some((t - ZERO_C, format!("in a {} °C room", trim(t - ZERO_C)))),
                        _ => if let ExprKind::Name(n) = &v.kind { softening::environment(n).map(|e| (e.temp_c, format!("{} ({} °C)", e.what, trim(e.temp_c)))) } else { None },
                    };
                    let to = if of.is_none() { &mut shared } else if with { &mut own } else { &mut alone };
                    if to.as_ref().is_none_or(|x| t.as_ref().is_some_and(|t| t.0 > x.0)) {
                        *to = t;
                    }
                }
                _ => {}
            }
        }
    }
    // (With no loads of their own the cases that say how warm it is are not the only ones: outside them it is as said there.)
    // (`loadcase hot { ambient 55 degC }` beside cases with loads and no room of their own is of those.)
    let warmest = |of: [Warm; 2]| of.into_iter().flatten().max_by(|a, b| a.0.total_cmp(&b.0));
    let room = if case == "main" { warmest([own, shared]) } else { own.or_else(|| warmest([shared, alone])) };
    (room, heated)
}

/// The call a check makes: what is asked, of which part, in which case.
fn call(e: &Expr) -> Option<(&str, &str, Option<&str>)> {
    let e = if let ExprKind::Binary { lhs, .. } = &e.kind { lhs } else { e };
    let ExprKind::Call { callee, args } = &e.kind else { return None };
    let ExprKind::Name(name) = &callee.kind else { return None };
    fn said(a: &Arg) -> Option<&str> {
        if let ExprKind::Name(n) | ExprKind::Str(n) = &a.value.kind { Some(n) } else { None }
    }
    let part = said(args.iter().find(|a| a.name.is_none())?)?;
    Some((name, part, args.iter().find(|a| a.name.as_ref().is_some_and(|n| n.name == "case")).and_then(said)))
}

/// What a check of a part leaves out, and the checks that answer that.
struct Left {
    what: String,
    answers: &'static [&'static str],
    ask: String,
}

fn left(cases: &[LoadCase], welds: &[(&str, &str)], glues: &[(&str, &str)], check: &str, part: &PartModel, case: Option<&str>) -> Vec<Left> {
    let mut out = Vec::new();
    let name = &part.name;
    let row = crate::material::of(part).map(|o| o.row);
    let m: Option<&Material> = row;
    let welded = welds.iter().any(|w| w.0 == name || w.1 == name);
    let of_weld = check == "weld_safety";
    let together = check == "assembly_safety" || of_weld;
    for c in cases.iter().filter(|c| case.is_none_or(|n| c.name == n)) {
        if let (Some(m), Some((t, said))) = (m.filter(|m| m.class.is_metal()), &c.room) {
            if softening::metal_keeps(m, *t).is_none() {
                out.push(Left { what: format!("it is {said}, and what {} takes that warm is not known here", m.name), answers: &[], ask: format!("keep it under {} °C, or take one that is made for the heat (`ploceus docs materials`)", trim(softening::metal_known_to(m))) });
            } else if *t > 100.0 && (of_weld || together && welded) {
                out.push(Left { what: format!("it is {said}, and its welds are counted as cold"), answers: &[], ask: "keep them under 100 °C".into() });
            }
        }
        if check.ends_with("stress") && let (Some(row), Some(room)) = (row, &c.room) {
            let keeps = if row.class.is_metal() { softening::metal_keeps(row, room.0).map_or(1.0, |k| k.0) } else { softening::keeps(&softening::thermal(row), room.0) };
            if keeps < 0.995 {
                out.push(Left { what: format!("the limit is what {} takes in a cold room, and it is {}", row.name, room.1), answers: &["safety_factor", "assembly_safety"], ask: format!("`check safety_factor({name}) >= 1.5` says") });
            }
        }
        let most = |f: fn(&Load) -> Option<f64>| c.loads.iter().filter(|l| together || l.part == *name).filter_map(f).max_by(f64::total_cmp);
        if check != "shake_safety" {
            if let Some(n) = most(|l| l.cycles).filter(|n| *n >= OFTEN) {
                let ask = if of_weld { format!("`check weld_fatigue({name}, cycles: {}) >= 1` says", trim(n)) } else if together && welded { format!("`check weld_fatigue({name}, cycles: {}) >= 1` and `check fatigue({name}) >= 1` say", trim(n)) } else { format!("`check fatigue({name}) >= 1` says") };
                out.push(Left { what: format!("the load comes and goes {} times, and this is of once", ploceus_sim::fatigue::cycles_fmt(n)), answers: if of_weld { &["weld_fatigue"] } else { &["fatigue", "weld_fatigue"] }, ask });
            }
            // (Metal no warmer than it is meant to be does not creep that is worth counting.)
            let creeps = m.is_none_or(|m| m.creep.is_some() || !m.class.is_metal() || m.creeps_cold || c.room.as_ref().is_some_and(|r| r.0 > m.warm.1));
            if let Some(h) = most(|l| l.hours).filter(|h| *h > LONG && creeps) {
                out.push(Left { what: format!("the load stays on for {}, and this is of a short one", ploceus_sim::creep::hours_fmt(h)), answers: &["creep"], ask: format!("`check creep({name}) <= 1 mm` says") });
            }
        }
        if c.heated && check != "heat_safety" {
            out.push(Left { what: "something in it gives off heat, and this does not count how warm each place of it gets".into(), answers: &["heat_safety"], ask: format!("`check heat_safety({name}) >= 1.5` says") });
        }
    }
    if welded && !together {
        // (A check of the weld is of both parts it joins.)
        let (answers, ask): (&'static [&'static str], String) = if check == "shake_safety" { (&["weld_fatigue"], format!("`check weld_fatigue({name}, cycles: 1000000) >= 1`, with what shakes it as a load, says")) } else { (&["weld_safety", "assembly_safety"], format!("`check weld_safety({name}) >= 1` says")) };
        out.push(Left { what: "it is welded, and this does not count its weld".into(), answers, ask });
    }
    if glues.iter().any(|w| w.0 == name || w.1 == name) && !together {
        let ask = format!("`check assembly_safety({name}) >= 1.5`{} says", if check == "shake_safety" { ", with what shakes it as a load," } else { "" });
        out.push(Left { what: "it is glued, and this does not count the glue".into(), answers: &["assembly_safety"], ask });
    }
    out
}

/// A strength check that keeps its limit but leaves out what the design states is no pass.
pub(crate) fn told(ev: &Ev, file: &File, cases: &[LoadCase], e: &Expr, r: CheckReport) -> CheckReport {
    // (`stress(arm) <= arm.material.yield / 1.5` asks how strong it is; `<= 30 MPa` how high the stress is, no more.)
    let of_strength = if let ExprKind::Binary { rhs, .. } = &e.kind { let t = crate::expr::render(rhs); t.contains(".yield") || t.contains(".strength") } else { false };
    let Some((name, part, case)) = call(e).filter(|c| r.pass == Some(true) && matches!(c.0, "safety_factor" | "assembly_safety" | "shake_safety" | "heat_safety" | "weld_safety") || matches!(c.0, "stress" | "assembly_stress") && of_strength) else { return r };
    let Some(pm) = ev.part_index.get(part).and_then(|&i| ev.parts.get(i)) else { return r };
    fn two<'a>(a: &'a Expr, b: &'a Expr) -> Option<(&'a str, &'a str)> {
        if let (ExprKind::Name(a), ExprKind::Name(b)) = (&a.kind, &b.kind) { Some((a, b)) } else { None }
    }
    let welds: Vec<(&str, &str)> = file.items.iter().filter_map(|it| if let Item::Weld { a, b, .. } = it { two(a, b) } else { None }).collect();
    let glues: Vec<(&str, &str)> = file.items.iter().filter_map(|it| if let Item::Glue { a, b, .. } = it { two(a, b) } else { None }).collect();
    let asks: Vec<(&str, &str, Option<&str>)> = file.items.iter().filter_map(|it| if let Item::Check { expr, .. } | Item::Require { expr, .. } = it { call(expr) } else { None }).collect();
    let answered = |l: &Left| asks.iter().any(|(n, p, _)| {
        let joined = n.starts_with("weld_") || *n == "assembly_safety";
        l.answers.contains(n) && (*p == part || joined && [("weld", &welds), ("glue", &glues)].iter().any(|(k, of)| l.what.contains(k) && of.iter().any(|w| *w == (part, *p) || *w == (*p, part))))
    });
    match left(cases, &welds, &glues, name, pm, case).into_iter().find(|l| !answered(l)) {
        Some(l) => CheckReport { pass: None, detail: format!("not proven: {}: {}. {}", l.what, l.ask, r.detail), ..r },
        // (What another gear pushes its teeth with is no load line of its own.)
        None if name != "heat_safety" && !file.items.iter().any(|it| if let Item::Check { expr, .. } | Item::Require { expr, .. } = it { let t = crate::expr::render(expr); t.starts_with(&format!("gear_safety({part}.")) || t.starts_with(&format!("gear_safety({part},")) } else { false }) => match ev.part_index.get(part).and_then(|&i| crate::mech::gears_of(ev, i).into_iter().find(|g| !matches!(g.1.kind, crate::mech::GearKind::Rack | crate::mech::GearKind::Worm))) {
            Some(g) => CheckReport { detail: format!("{}; the teeth of `{part}.{}` are not judged by this: `check gear_safety({part}.{}, torque: 0.5 N*m) >= 2`, with the torque it turns with", r.detail, g.0, g.0), ..r },
            None => r,
        },
        None => r,
    }
}
