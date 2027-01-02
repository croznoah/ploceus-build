//! Checks on details (TODO 7.S7, 7.S8): snap-fit arms and living hinges by the strain they
//! take, and screws, inserts and bolts from the design's `hardware` lines by what holds them
//! in printed plastic (pull-out, stripping torque, bearing). Each reads the printed material
//! oriented by how the part is printed.

use super::{Measured, Sim, g, named};
use crate::Ev;
use ploceus_geom::math::Math;
use crate::value::{PartRef, Value};
use ploceus_geom::{Frame, Surface, Vec3};
use ploceus_kernel::{Body, ray_hits};
use ploceus_lang::ast::{Arg, Expr, ExprKind, Item};
use ploceus_lang::diag::Diag;
use ploceus_lang::units::Dim;

/// `part.feature` as written in a check.
fn target(ev: &Ev, args: &[Arg], n: &str) -> Result<(usize, String), String> {
    let first = args.iter().find(|a| a.name.is_none()).ok_or_else(|| format!("`{n}` needs a feature: `{n}(lid.clip)`"))?;
    match &first.value.kind {
        ExprKind::Field { base, field } => match &base.kind {
            ExprKind::Name(p) => {
                let i = *ev.part_index.get(p).ok_or_else(|| format!("no part `{p}` (write the check below the parts)"))?;
                if !ev.parts[i].features.iter().any(|f| f.name == field.name) {
                    let have: Vec<&str> = ev.parts[i].features.iter().map(|f| f.name.as_str()).collect();
                    return Err(format!("`{p}` has no feature `{}`{}", field.name, ploceus_lang::diag::suggest(&field.name, have.iter().copied()).map(|s| format!(": did you mean `{p}.{s}`?")).unwrap_or_default()));
                }
                Ok((i, field.name.clone()))
            }
            _ => Err(format!("`{n}` takes `part.feature`")),
        },
        _ => Err(format!("`{n}` takes a feature, `part.feature`: `{n}(lid.clip)`")),
    }
}

fn num(s: &str) -> Option<f64> {
    s.trim_end_matches(|c: char| !c.is_ascii_digit()).parse().ok()
}

pub(super) fn measure(ev: &Ev, sim: &mut Sim, n: &str, args: &[Arg]) -> Result<Measured, String> {
    match n {
        "snap_strain" => snap(ev, sim, args),
        "hinge_strain" => hinge(ev, sim, args),
        "pullout" | "strip_torque" => screws(ev, sim, n, args),
        _ => bearing(ev, sim, args),
    }
}

/// `snap_strain(lid.clip)`: the strain at the root of a `snap_hook` arm as it bends past its
/// catch, against what the printed material takes over and over (`once: true`: once).
fn snap(ev: &Ev, sim: &mut Sim, args: &[Arg]) -> Result<Measured, String> {
    let (i, f) = target(ev, args, "snap_strain")?;
    let pm = &ev.parts[i];
    let fr = pm.features.iter().find(|x| x.name == f).unwrap();
    let s = fr.summary.strip_prefix("snap_hook ").ok_or_else(|| format!("`{}.{f}` is not a `snap_hook` (it is {})", pm.name, fr.summary))?;
    let hook = crate::snaps::Hook::parse(&fr.summary).ok_or_else(|| format!("cannot read the snap's sizes (`{s}`)"))?;
    let (width, t, l, undercut, release) = (hook.w, hook.t, hook.l, hook.overlap, hook.release);
    let once = named(args, "once").is_some_and(|e| matches!(ev.eval(e, None, false), Ok(Value::Bool(true))));
    let m = sim.mat(ev, i)?;
    let copies = pm.feats.iter().find(|x| x.name == f).map_or(&[][..], |x| &x.instances);
    let (built, at) = crate::snaps::worst(pm.body.as_ref(), copies, &hook, |z| m.frame().strain_repeated_along(z)).ok_or_else(|| format!("`{}.{f}` did not build", pm.name))?;
    let dir = at.z;
    let arm = ploceus_sim::fasteners::SnapArm { length: built.l, root_thickness: built.t, tip_thickness: built.t, width, undercut, insert_angle: hook.lead, release_angle: release, friction: None, repeated: !once };
    let r = ploceus_sim::fasteners::snap_fit(&arm, &m.frame(), dir)?;
    let mut detail = format!(
        " ({}% at the root of a {} × {} mm arm bent {} mm; {} allows {}% {} {}; {} N to bend it, {} N to push it on, {}; {} {})",
        g(r.strain * 100.0),
        g(t),
        g(l),
        g(undercut),
        m.m.name,
        g(r.allowed_strain * 100.0),
        if once { "once" } else { "over and over" },
        m.way(dir),
        g(r.deflection_force),
        if r.insert_force.is_finite() { g(r.insert_force) } else { "jams".into() },
        match r.release_force {
            Some(x) => format!("{} N to pull it off", g(x)),
            None => "locks (comes off only by pushing the hook back)".into(),
        },
        m.name,
        m.lies
    );
    for n in &r.notes {
        detail += &format!("; {n}");
    }
    let mut fix = r.fix.clone();
    if (built.l, built.t) != (l, t) {
        detail += &format!("; with what is grown against the arm or cut out of it, it bends as one {} × {} mm would", g(built.t), g(built.l));
        fix = fix.map(|_| "leave more of the arm free of what is grown against it".into());
    }
    if m.across_layers(dir)
        && let Some(side) = super::mat::side_along(pm, dir)
    {
        let p = format!("print it with the arm along the layers: `part {} print: {side}`", pm.name);
        fix = Some(match fix {
            Some(f) => format!("{f}; or {p}"),
            None => p,
        });
    }
    // The line with the longer arm written out (strain goes as t·y / l², so l grows as the
    // square root of how far over it is), rounded up to half a millimetre.
    let fix = fix.map(|f| {
        if (built.l, built.t) != (l, t) {
            return f;
        }
        let l_new = (l * (r.strain / r.allowed_strain.max(1e-9)).sqrt().max(1.0) * 2.0).ceil() / 2.0;
        format!("{f}; the longer arm: `{f_name} = add snap_hook(w: {}, overlap: {}, t: {}, l: {}) …` (keep its `on`, `at` and `toward`)", g(width), g(undercut), g(t), g(l_new), f_name = fr.name)
    });
    // (Past what it takes even once is W0586 already in a build, check or no check; and no limit lets that pass.)
    let single = m.frame().strain_single_along(dir);
    let cracks = r.strain > 1.001 * single;
    if cracks {
        detail += &format!("; it cracks the first time: {} takes {}% once {}", m.m.name, g(100.0 * single), m.way(dir));
    } else {
        past(sim, args, &format!("`{}.{f}` bends", pm.name), (r.strain, r.allowed_strain), m.m.name, !once, fix.as_deref());
    }
    Ok(Measured { value: r.strain, dim: Dim::NONE, detail, fix, fails: cracks })
}

/// A strain past what the material takes is one whatever limit the check gives.
fn past(sim: &mut Sim, args: &[Arg], what: &str, (strain, takes): (f64, f64), material: &str, often: bool, fix: Option<&str>) {
    if strain > 1.001 * takes {
        let d = Diag::warning("W0649", format!("{what} {}% where {material} takes {}%{}: it cracks or stays bent, whatever limit the check has", g(100.0 * strain), g(100.0 * takes), if often { " over and over" } else { " once" }), args[0].value.span);
        if sim.diags.iter().all(|x| x.message != d.message) {
            sim.diags.push(match fix { Some(f) => d.fix(f.to_string()), None => d });
        }
    }
}

/// `hinge_strain(box.hinge, angle: 180 deg)`: a living hinge, the thin web a feature leaves,
/// folded by the angle.
fn hinge(ev: &Ev, sim: &mut Sim, args: &[Arg]) -> Result<Measured, String> {
    let (i, f) = target(ev, args, "hinge_strain")?;
    let pm = &ev.parts[i];
    let angle = match named(args, "angle") {
        Some(e) => match ev.eval(e, None, false) {
            Ok(Value::Num(x, Some(d))) if d == Dim::ANGLE => x.to_degrees(),
            Ok(Value::Num(x, None)) => x,
            _ => return Err("`angle` is how far it folds: `angle: 180 deg`".into()),
        },
        None => return Err(format!("how far does it fold? `hinge_strain({}.{f}, angle: 180 deg)`", pm.name)),
    };
    let cycles = match named(args, "cycles") {
        Some(e) => match ev.eval(e, None, false) {
            Ok(Value::Num(x, d)) if d.is_none_or(|d| d.is_none()) && x >= 1.0 => Some(x),
            _ => return Err("`cycles` is how many times it folds: `cycles: 1000`".into()),
        },
        None => None,
    };
    let b = pm.body.as_ref().ok_or_else(|| format!("`{}` did not build", pm.name))?;
    let (lo, hi) = pm.features.iter().find(|x| x.name == f).and_then(|x| x.extent).ok_or_else(|| format!("`{}.{f}` has no extent", pm.name))?;
    let walls = crate::checks::walls(b, &[], &[], 3.0);
    let inside = |p: Vec3| (0..3).all(|k| p[k] >= lo[k] - 0.5 && p[k] <= hi[k] + 0.5);
    // (Each thin place there by itself: the thinnest is not always the one that is strained most.)
    let mut thin: Vec<&crate::walls::Wall> = walls.iter().filter(|w| inside(w.at)).collect();
    thin.sort_by(|a, b| a.thick.total_cmp(&b.thick));
    let least = thin.first().ok_or_else(|| format!("no thin web (under 3 mm) where `{}.{f}` is: a living hinge is the thin strip a groove leaves", pm.name))?.thick;
    let m = sim.mat(ev, i)?;
    // (By what it takes that way: a feature may fold along the layers in one place and across them in another.)
    let near = |f: &Fold| f.thick / f.long / m.frame().strain_repeated_along(f.along).max(1e-9);
    let fold = thin
        .iter()
        .take_while(|w| w.thick < 3.0 * least)
        .take(40)
        .filter_map(|w| {
            let flat = |f| match b.surface_of(f) { Surface::Plane { frame } => Some(frame.z), _ => None };
            Fold::of(b, w.at, flat(w.faces.0).or_else(|| flat(w.faces.1))?)
        })
        .max_by(|a, b| near(a).total_cmp(&near(b)))
        .ok_or_else(|| format!("cannot tell which way `{}.{f}` folds: no thin web there runs from one thicker piece to another", pm.name))?;
    if fold.bridged {
        return Err(format!("`{}.{f}` leaves strips side by side that join the same two pieces, as slits right through a plate do: they twist and hold each other, and do not fold as a thin web does. Cut a groove that leaves one thin web right across, or see how far it bends by `flex_strain`", pm.name));
    }
    let Fold { along, thick, long: len, wide: width, webs, web, .. } = fold;
    let mut r = ploceus_sim::fasteners::living_hinge(&m.frame(), along, thick, len, width, angle, cycles)?;
    let mut detail = format!(
        " ({}% folding {} over {} mm{} by {} deg; {} allows {}% over and over {}; {} N·mm to hold it folded{}; {} {})",
        g(r.strain * 100.0),
        match web { Some(w) => format!("what crosses the groove beside its {} mm web, {} mm thick,", g(w), g(thick)), None => format!("a {} mm web", g(thick)) },
        g(len),
        if webs > 1 { format!(", all {webs} of its webs that share the fold together,") } else { String::new() },
        g(angle),
        m.m.name,
        g(r.allowed_strain * 100.0),
        m.way(along),
        g(r.moment),
        r.fatigue.as_ref().map(|x| format!("; life: {}", x.cycles_text())).unwrap_or_default(),
        m.name,
        m.lies
    );
    if web.is_some() && r.fix.is_some() {
        r.fix = Some("cut the groove right across, so that nothing thicker crosses the fold".into());
    }
    if !["PETG", "TPU", "Polypropylene"].contains(&m.m.name) && !m.m.name.contains("Nylon") && m.m.class != ploceus_sim::material::Class::Rubber {
        detail += &format!("; {} is a poor hinge material: PP, nylon or PETG fold for longer", m.m.name);
    }
    past(sim, args, &format!("`{}.{f}` folds", pm.name), (r.strain, r.allowed_strain), m.m.name, true, r.fix.as_deref());
    // (Asked to last so many folds, it holds only if it does, whatever strain the check lets it have.)
    let short = cycles.zip(r.fatigue.as_ref()).is_some_and(|(n, f)| f.cycles < n);
    if short {
        detail += &format!("; that is short of the {} folds asked for", ploceus_sim::fatigue::cycles_fmt(cycles.unwrap_or(0.0)));
    }
    let single = m.frame().strain_single_along(along).max(r.allowed_strain);
    let cracks = r.strain > 1.001 * single;
    if cracks {
        detail += &format!("; it cracks the first time: {} takes {}% once {}", m.m.name, g(100.0 * single), m.way(along));
    }
    Ok(Measured { value: r.strain, dim: Dim::NONE, detail, fix: r.fix, fails: short || cracks })
}

/// How a thin web folds: the way across its fold line, how thin it gets, how long a web of that thickness all along would
/// fold as sharply, how wide it is, and over how many webs that is.
struct Fold {
    along: Vec3,
    thick: f64,
    long: f64,
    wide: f64,
    webs: usize,
    /// The web itself, where something thicker that crosses the groove beside it is what is strained most.
    web: Option<f64>,
    /// Another piece beside it joins the same two ends, so that it is no hinge.
    bridged: bool,
}

impl Fold {
    /// The web at `at`, whose faces look along `n`. It folds across the way in which it runs from one thicker piece to
    /// another soonest. (By the box round its feature, a groove at 45 degrees was 60 mm long, not 1.5, and three grooves in
    /// one feature were one of 52.) The same moment bends all of it, each place by one over its thickness cubed, so what is
    /// thick folds next to nothing, and slits close together share the fold.
    fn of(b: &Body, at: Vec3, n: Vec3) -> Option<Fold> {
        const FAR: f64 = 1000.0;
        // From how many times as thick on it is no web any more.
        const THICKER: f64 = 1.7;
        // How thick it is at a place, and where the middle of that is: what goes on from `h` along `n`.
        let there = |p: Vec3, h: (f64, f64)| {
            spans(b, p - n * FAR, n).into_iter().map(|(a, z)| (a - FAR, z - FAR)).filter(|(a, z)| *a < h.1 && *z > h.0).max_by(|x, y| (x.1.min(h.1) - x.0.max(h.0)).total_cmp(&(y.1.min(h.1) - y.0.max(h.0))))
        };
        let u = n.any_perpendicular().normalized();
        let v = n.cross(u);
        // (The thinnest spot may be on the very edge of it.)
        let at = [(0.0, 0.0), (1.0, 1.0), (-1.0, 1.0), (-1.0, -1.0), (1.0, -1.0)].into_iter().map(|(a, c)| at + (u * a + v * c) * 0.03).find(|p| there(*p, (-0.05, 0.05)).is_some())?;
        let first = there(at, (-0.05, 0.05))?;
        let thick = first.1 - first.0;
        let way = |deg: f64| { let a = deg.to_radians(); u * a.dcos() + v * a.dsin() };
        // How far it goes that way till it is a good deal thicker; an error where it ends in the air.
        let ends = |at: Vec3, d: Vec3| -> Result<f64, f64> {
            let (mut s, mut h, step) = (0.0, first, (0.25 * thick).clamp(0.02, 0.2));
            while s < FAR {
                let on = s + step.max(0.02 * s);
                let goes_on = |s: f64| there(at + d * s, h).filter(|x| x.1 - x.0 <= THICKER * thick);
                match goes_on(on) {
                    Some(x) => (s, h) = (on, x),
                    None => {
                        let (mut a, mut z) = (s, on);
                        for _ in 0..12 {
                            let m = 0.5 * (a + z);
                            if goes_on(m).is_some() { a = m } else { z = m }
                        }
                        return if there(at + d * z, h).is_some() { Ok(z) } else { Err(z) };
                    }
                }
            }
            Err(FAR)
        };
        // (From the middle of it: beside its end the ways across look alike.)
        let far = |at: Vec3, d: Vec3| match ends(at, d) { Ok(s) | Err(s) => s };
        let at = [u, v, u, v].into_iter().fold(at, |at, d| at + d * (0.5 * (far(at, d) - far(at, -d))));
        let first = there(at, first)?;
        let across = |deg: f64| Some(ends(at, way(deg)).ok()? + ends(at, way(deg + 180.0)).ok()?);
        let mut best = (0..60).map(|k| 3.0 * k as f64).filter_map(|d| Some((d, across(d)?))).min_by(|a, b| a.1.total_cmp(&b.1))?;
        for turn in [1.5, 0.75, 0.4, 0.2, 0.1] {
            for d in [best.0 - turn, best.0 + turn] {
                if let Some(l) = across(d).filter(|l| *l < best.1 - 1e-9) {
                    best = (d, l);
                }
            }
        }
        let along = way(best.0);
        // All along the fold: over what is thick between two webs too, where that is no wider than three times its thickness.
        let step = (thick / 40.0).max(0.005);
        let mut least = thick;
        let mut cut: Vec<(f64, (f64, f64))> = Vec::new();
        let mut webs = 1;
        for d in [along, -along] {
            let (mut h, mut land, mut kept) = (first, 0.0, 0);
            let mut on = Vec::new();
            for k in 0..60_000 {
                let Some(x) = there(at + d * ((k as f64 + 0.5) * step), h) else { break };
                let t = x.1 - x.0;
                on.push((if d == along { 1.0 } else { -1.0 } * (k as f64 + 0.5) * step, x));
                h = x;
                // (Up to three times as thick it still folds a little: a round groove gets there by and by.)
                if t < 2.9 * thick {
                    kept = on.len();
                }
                if t > THICKER * thick {
                    land += step;
                    if land > 3.0 * t {
                        break;
                    }
                } else {
                    if land > 0.0 {
                        webs += 1;
                    }
                    land = 0.0;
                    least = least.min(t);
                }
            }
            on.truncate(kept);
            cut.extend(on);
        }
        cut.sort_by(|a, b| a.0.total_cmp(&b.0));
        let (from, to) = (cut.first()?, cut.last()?);
        let side = n.cross(along);
        // All of it across the fold, not only along one line: as much bending goes through every line across, so that is bent as
        // sharply as what crosses it there, all together, is slack; and what is thickest on it is strained most. (By the web alone a
        // groove that stops 5 mm short of both edges of a 3 mm plate took 1.8%, for 13.5% in what is left there, and two webs
        // in a row, one 40 wide and one 10, shared the fold evenly.)
        let ds = ((far(at, side) + far(at, -side)) / 60.0).max(0.25);
        let place = |x: f64, j: i64| at + along * x + side * ((j as f64 + 0.5) * ds);
        // (Lines that are alike are taken together.)
        let mut lines: Vec<(f64, f64, (f64, f64))> = Vec::new();
        let (mut k, most) = (0, (cut.len() / 24).max(1));
        while k < cut.len() {
            let t = |k: usize| cut[k].1.1 - cut[k].1.0;
            let n = (k..cut.len()).take(most).take_while(|&q| (t(q) / t(k) - 1.0).abs() < 0.01).count();
            let (x, h) = cut[k + n / 2];
            lines.push((x, n as f64 * step, h));
            k += n;
        }
        // How far it goes to either side without a gap, on any line through the web.
        let reach = |x: f64, h: (f64, f64), up: bool| (0..2000i64).take_while(|&j| there(place(x, if up { j } else { -1 - j }), h).is_some()).count() as i64;
        let (mut lo, mut hi) = (0, 0);
        for (x, _, h) in lines.iter().filter(|l| l.2.1 - l.2.0 <= THICKER * thick) {
            lo = lo.max(reach(*x, *h, false));
            hi = hi.max(reach(*x, *h, true));
        }
        let each: Vec<(f64, f64, f64)> = lines
            .iter()
            .map(|(x, long, h)| {
                let (mut stiff, mut most) = (0.0, 0.0f64);
                for (a, z) in (-lo..hi).filter_map(|j| there(place(*x, j), *h)) {
                    stiff += (z - a).powi(3) * ds;
                    most = most.max(z - a);
                }
                (*long, stiff, most)
            })
            .filter(|l| l.1 > 0.0)
            .collect();
        let slack: f64 = each.iter().map(|l| l.0 / l.1).sum();
        let worst = each.iter().max_by(|a, b| (a.2 / a.1).total_cmp(&(b.2 / b.1)))?;
        let (thick, long) = (worst.2, slack * worst.1);
        // Whether something beside it goes from the one thick end to the other as well.
        let all = |x: f64| spans(b, at + along * x - n * FAR, n).into_iter().map(|(a, z)| (a - FAR, z - FAR)).collect::<Vec<_>>();
        let meet = |a: &(f64, f64), b: &(f64, f64)| a.0 < b.1 && b.0 < a.1;
        let end = |x: f64, h: &(f64, f64)| all(x).into_iter().filter(|e| meet(e, h)).collect::<Vec<_>>();
        let past = 0.5 * least;
        let mut beside = end(from.0 - past, &from.1);
        for (x, _, h) in &lines {
            beside = all(*x).into_iter().filter(|e| !meet(e, h) && beside.iter().any(|b| meet(b, e))).collect();
        }
        let bridged = end(to.0 + past, &to.1).iter().any(|e| beside.iter().any(|b| meet(b, e)));
        (long > 0.0).then_some(Fold { along, thick, long, wide: long / (thick.powi(3) * slack), webs, web: (thick > THICKER * least).then_some(least), bridged })
    }
}

/// The `hardware` line that goes in `part.feature`: its words, count and the frames of the
/// places it goes, and its `specs`.
fn hardware_at(ev: &Ev, sim: &Sim, i: usize, f: &str) -> Option<(Vec<String>, bool, Vec<Frame>, Vec<String>)> {
    for it in &sim.hardware {
        let Item::Hardware { words, custom, clauses, specs, .. } = it else { continue };
        let Some(at) = clauses.iter().find(|c| c.kw.name == "at").and_then(|c| c.value.as_ref()) else { continue };
        let hits = |v: &Value| matches!(v, Value::Feature(PartRef::Other(k), x) | Value::Faces(PartRef::Other(k), x, _) if *k == i && crate::value::split_copy(x).0 == f);
        let ok = match ev.eval(at, None, false) {
            Ok(Value::List(vs)) => vs.iter().any(hits),
            Ok(v) => hits(&v),
            Err(_) => false,
        };
        if ok {
            let pm = &ev.parts[i];
            let frames = match pm.screws.iter().find(|s| s.0 == f) {
                Some(s) => s.3.clone(),
                None => pm.feats.iter().find(|x| x.name == f).map(|x| x.instances.iter().map(|k| k.frame).collect()).unwrap_or_default(),
            };
            return Some((words.clone(), *custom, frames, specs.iter().map(|s| s.value.clone()).collect()));
        }
    }
    None
}

fn spans(b: &Body, o: Vec3, dir: Vec3) -> Vec<(f64, f64)> {
    let mut ts: Vec<f64> = ray_hits(b, o, dir).into_iter().map(|(t, _)| t).filter(|t| *t > 0.0).collect();
    ts.sort_by(|a, b| a.total_cmp(b));
    ts.dedup_by(|a, b| (*a - *b).abs() < 1e-7);
    ts.chunks(2).filter(|c| c.len() == 2).map(|c| (c[0], c[1])).collect()
}

/// How far along `dir` a body starts, from `o`.
fn free_to(b: &Body, o: Vec3, dir: Vec3) -> f64 {
    spans(b, o, dir).first().map_or(0.0, |s| s.0.max(0.0))
}

/// The free-standing post a screw of radius `r` sits in at `p`: how much of it is left round the
/// screw, mm², and how wide it is. None where it is not free all round (a block, a plate).
fn post(b: &Body, p: Vec3, dir: Vec3, r: f64) -> Option<(f64, f64)> {
    let u = dir.any_perpendicular().normalized();
    let v = dir.cross(u);
    const N: usize = 24;
    let far = (0..N)
        .map(|k| {
            let a = std::f64::consts::TAU * (k as f64 + 0.5) / N as f64;
            spans(b, p, u * a.dcos() + v * a.dsin()).first().map(|s| s.1).filter(|x| *x > r)
        })
        .collect::<Option<Vec<f64>>>()?;
    // (A rib or two make no block of it. What runs out on one side only is pulled off its middle and helps little: so much of
    // it counts as is near. One 2.5 mm wide on a post of 4 round an M3 had that hold 1242 N for some 250.)
    let long = |k: usize| far[k] > 5.0 * r;
    if (0..N).filter(|&k| long(k)).count() > N / 4 {
        return None;
    }
    let area = (0..N).map(|k| { let to = if !long(k) { far[k] } else if long((k + N / 2) % N) { 5.0 * r } else { 2.5 * r }; 0.5 * (to * to - r * r) * std::f64::consts::TAU / N as f64 }).sum();
    let wide = (0..N).filter(|&k| !long(k)).fold(0.0, |w: f64, k| w.max(2.0 * far[k]));
    Some((area, wide))
}

/// What tears the wall round a hole out of a print that has infill behind it, N, for a thread or an insert of radius `r` that
/// goes `bite` mm into the plastic met from `start` along `dir`; and how much of that goes through solid layers. That wall is
/// what the thread bites, and it hangs in the skins it goes through and in the infill along it. (It was taken for solid: an
/// M3 in 6 mm of PETG with two walls and 15% infill held 932 N. A maker of inserts pulled an M6 of 7.9 mm out of PLA with 15%
/// infill at 1.0, 1.5 and 1.9 kN with one, two and three walls, and with two walls at 2.8 kN with 60%; this has 0.66, 0.72,
/// 0.78 and 1.9, and solid had 2.3 for all: https://www.spirol.com/assets/files/inserts-for-3d-printed-assemblies-us.pdf,
/// figures 8 and 9.) None for a solid print, and in a post so narrow that its own walls meet those of the hole, or leave
/// less than a line's width between, which is filled.
pub(crate) fn torn_out(body: &Body, m: &super::mat::SimMat, start: Vec3, dir: Vec3, r: f64, bite: f64) -> Option<(f64, f64)> {
    let core = m.core.as_ref()?;
    let u = dir.any_perpendicular().normalized();
    let v = dir.cross(u);
    let wall = core.wall(u.to_array());
    let first = free_to(body, start + u * (0.9 * r), dir);
    if post(body, start + dir * (first + 0.5 * bite), dir, r).is_some_and(|(_, wide)| 0.5 * wide <= r + 2.0 * wall + 0.4) {
        return None;
    }
    let skin = core.wall(dir.to_array());
    // (Beside the hole, on the side that has least.)
    let solid = [u, -u, v, -v]
        .map(|way| {
            let (mut left, mut solid) = (bite, 0.0);
            for (a, z) in spans(body, start + way * (r + 0.5 * wall), dir) {
                let l = left.min(z - a);
                // (Its first skin, and the last if the screw gets that far.)
                let last = (a + l - (z - skin)).max(0.0);
                solid += (skin.min(l) + last).min(l);
                left -= l;
                if left <= 1e-6 {
                    break;
                }
            }
            solid
        })
        .into_iter()
        .fold(f64::INFINITY, f64::min);
    let tau = m.frame().strength_along(dir).min(m.frame().strength_along(u)) / 3f64.sqrt();
    Some((std::f64::consts::TAU * (r + wall) * (solid + core.stiff * (bite - solid).max(0.0)) * tau, solid))
}

/// `pullout(lid.screws)` (N, all the screws together) and `strip_torque(lid.screws)` (per
/// screw): what holds the screws of the `hardware` line at those holes in the plastic they bite.
fn screws(ev: &Ev, sim: &mut Sim, n: &str, args: &[Arg]) -> Result<Measured, String> {
    let (i, f) = target(ev, args, n)?;
    let pm = &ev.parts[i];
    let (words, custom, frames, specs) = hardware_at(ev, sim, i, &f).ok_or_else(|| format!("no `hardware` line goes in `{}.{f}`: write what goes there, `hardware M3x12 x{} at {}.{f}`", pm.name, pm.feats.iter().find(|x| x.name == f).map_or(1, |x| x.instances.len()), pm.name))?;
    let what = words.join(" ");
    let own = ev.components.own_entries();
    let th = crate::hardware::thing(&words, custom, &own);
    let insert = th.insert.is_some();
    let value = |k: &str| th.item.as_ref().ok().and_then(|it| it.value(k));
    // (A length no catalogue has counts as written: `M6x7.92 insert` was taken for one of 12 mm.)
    // An insert named by its thread alone (`M3 insert`) is the common length for that thread.
    let (d, len) = if insert { th.insert.flatten().map(|d| (d, value("l").or_else(|| crate::hardware::length_said(&words)).unwrap_or(2.0 * d))) } else { th.screw }
        .ok_or_else(|| format!("`{what}` is not a machine screw or insert by its size, like M3x12 or `M3 insert`{}", if what.contains("wood") { ": a wood screw between two boards is judged by `assembly_safety(…)`" } else { "" }))?;
    let knurl = value("od").unwrap_or(1.5 * d);
    let pitch = value("pitch").or_else(|| crate::catalog::thread(&format!("M{}", ploceus_lang::units::trim(d))).map(|t| t.pitch)).unwrap_or(0.15 * d);
    if frames.is_empty() {
        return Err(format!("`{}.{f}` did not build", pm.name));
    }
    let through = pm.screws.iter().any(|s| s.0 == f);
    let summary = |p: usize| ev.parts[p].features.iter().find(|x| x.name == f).map(|x| x.summary.clone()).unwrap_or_default();
    let sunk = summary(i).contains("countersunk") || words.iter().any(|w| ["countersunk", "flat"].contains(&w.as_str()));
    // What the thread bites: past a clearance hole, the next part along the screw; in a tapped, pilot or insert hole, this
    // part. Each for itself. (By the first of them alone, four screws in a 2 mm floor held as much as the one in a deep boss.)
    let bites = |fr: &Frame| -> Option<(usize, f64)> {
        let start = fr.origin + fr.z * 0.01;
        let len = if insert {
            len
        } else if through {
            // (From where its head sits: at the bottom of a counterbore, not at the face that is in.)
            len + if sunk { 0.0 } else { pm.body.as_ref().map_or(0.0, |b| sits(b, start, fr, 0.75 * d)) }
        } else {
            // (Named by the hole it is tapped into: less what lies on that with a hole of its own for it.)
            len - over(ev, i, fr, d)
        };
        let ring = 0.5 * if insert { 0.98 * knurl } else { 0.9 * d };
        (0..ev.parts.len())
            .filter(|&k| if insert || !through { k == i } else { k != i })
            .filter_map(|k| Some((k, bite(ev.parts[k].body.as_ref()?, start, fr, ring, len))))
            // (A tip that just gets to a part is in nothing yet.)
            .filter(|x| x.1 > 0.05)
            .fold(None, |best: Option<(usize, f64)>, x| if best.is_none_or(|b| x.1 > b.1) { Some(x) } else { best })
    };
    let held: Vec<(Frame, usize, f64)> = frames.iter().filter_map(|fr| bites(fr).map(|(k, l)| (*fr, k, l))).collect();
    if held.is_empty() {
        if insert {
            return Err(format!("the {what} at `{}.{f}` touches no plastic: its hole is wider than it is (⌀{} mm)", pm.name, g(knurl)));
        }
    // Into a heat-set insert: the insert's own line says what holds it.
    let inserts: Vec<String> = sim
        .hardware
        .iter()
        .filter_map(|it| match it {
            Item::Hardware { words, custom, clauses, .. } if crate::hardware::thing(words, *custom, &own).insert.is_some() => clauses.iter().find(|c| c.kw.name == "at").and_then(|c| c.value.as_ref()).map(|v| crate::expr::render(v)),
            _ => None,
        })
        .collect();
    return Err(match inserts.first() {
        Some(at) => format!("the {what} screws at `{}.{f}` reach no plastic to thread (they go into metal: an insert or a nut); what holds an insert in the plastic is `pullout({at})`", pm.name),
        None => format!("the {what} screws at `{}.{f}` bite into nothing in the design (into a wall or a nut not modelled), so there is no plastic thread to check", pm.name),
    });
    }
    let mut each: Vec<(ScrewHeld, f64)> = Vec::new();
    for (fr, bitten, bite) in &held {
        // (Those that are held alike are looked at once.)
        if let Some(k) = each.iter().position(|(h, _)| h.bitten == *bitten && (h.bite - bite).abs() < 1e-6 && h.alike(ev, fr, d)) {
            each[k].1 += 1.0;
            continue;
        }
        each.push((one(ev, sim, (n, &f, &words, &specs), (d, len, knurl, pitch), insert, fr, (*bitten, *bite))?, 1.0));
    }
    let by = |h: &ScrewHeld| if n == "pullout" { h.pullout } else { h.strips };
    let weakest = each.iter().map(|x| &x.0).min_by(|a, b| by(a).total_cmp(&by(b))).expect("one is held");
    let k = held.len() as f64;
    let mut said = String::new();
    if each.iter().any(|x| by(&x.0) > 1.02 * by(weakest)) {
        said += &format!("; that is the weakest, at {}: the best holds {}", crate::checks::pt(weakest.at), { let most = each.iter().map(|x| by(&x.0)).fold(0.0, f64::max); if n == "pullout" { format!("{} N", g(most)) } else { format!("{} N·m", g(most / 1000.0)) } });
    }
    if held.len() < frames.len() {
        said += &format!("; {} of the {} go into nothing and count for nothing", frames.len() - held.len(), frames.len());
    }
    let base = weakest.said.replace("{k}", &g(k)) + &said;
    let bp = &ev.parts[weakest.bitten];
    let fix = if weakest.hollow {
        format!("print `{}` more solid (`infill: 100` on its line, or `walls: 4`)", bp.name)
    } else if insert {
        "use a longer or larger insert, or more of them".to_string()
    } else {
        // The insert goes in the hole the screw bites: this one, or the next part's under it.
        let into = if weakest.bitten == i { format!("{}.{f}", pm.name) } else { format!("<the hole in {} under it>", bp.name) };
        format!("engage more thread: a deeper boss or hole under `{}.{f}` (at least {} mm, 2× the screw), a longer screw, more screws, or a heat-set insert in a hole {} across: `hardware M{} insert x{} at {into}`", pm.name, g(2.0 * d), g(crate::catalog::find(&[format!("M{}", ploceus_lang::units::trim(d)), "insert".into()], &own).ok().and_then(|i| i.number("hole")).unwrap_or(1.4 * d)), g(d), k)
    };
    if n == "pullout" {
        Ok(Measured { value: weakest.pullout * k, dim: Dim::FORCE, detail: format!(" ({base})"), fix: Some(fix), fails: false })
    } else {
        Ok(Measured { value: weakest.strips, dim: Dim::TORQUE, detail: format!(" per screw ({base})"), fix: Some(fix), fails: false })
    }
}

/// How far down its own hole a screw's head sits, as wide as `r`: the bottom of a counterbore, half the way round at least.
fn sits(b: &Body, start: Vec3, fr: &Frame, r: f64) -> f64 {
    let mut at: Vec<f64> = round(fr, r).map(|o| free_to(b, start + o, -fr.z)).collect();
    at.sort_by(f64::total_cmp);
    at[at.len() / 2 - 1]
}

/// Places round a hole's axis, `r` off it.
fn round(fr: &Frame, r: f64) -> impl Iterator<Item = Vec3> {
    let (x, y) = (fr.x, fr.y);
    (0..8).map(move |k| { let a = std::f64::consts::TAU * k as f64 / 8.0 + 0.3; x * (r * a.dcos()) + y * (r * a.dsin()) })
}

/// How thick what lies on part `i` at a tapped hole is, that a screw goes through to it by a hole of its own.
fn over(ev: &Ev, i: usize, fr: &Frame, d: f64) -> f64 {
    let mut to = 0.0f64;
    loop {
        let on = ev.parts.iter().enumerate().filter(|(k, q)| *k != i && !q.given).filter_map(|(_, q)| {
            let b = q.body.as_ref()?;
            let from = fr.origin - fr.z * 0.05;
            let next = |o: Vec3| spans(b, from + o, fr.z).into_iter().find(|(a, z)| *a <= to + 0.4 && *z > to + 0.2).map(|s| s.1);
            if next(Vec3::ZERO).is_some() {
                return None;
            }
            let mut at: Vec<f64> = round(fr, 0.75 * d).filter_map(next).collect();
            at.sort_by(f64::total_cmp);
            (at.len() >= 5).then(|| at[at.len() / 2])
        });
        match on.max_by(f64::total_cmp) {
            Some(t) => to = t,
            None => return (to - 0.05).max(0.0),
        }
    }
}

/// How much of the `len` mm a screw or an insert goes in from `start` has plastic at its thread, `r` off its axis: over all
/// of the way round. (Seen toward one side only, a screw half out of the side of a block was held all round or not at all.)
fn bite(b: &Body, start: Vec3, fr: &Frame, r: f64, len: f64) -> f64 {
    let reached = |from: Vec3| spans(b, from, -fr.z).into_iter().map(|(a, z)| (a.max(0.0), z.min(len + 0.01))).filter(|(a, z)| z > a).collect::<Vec<_>>();
    let middle = reached(start);
    round(fr, r)
        .map(|o| {
            let on = reached(start + o);
            let l: f64 = on.iter().map(|(a, z)| z - a).sum();
            // Past the bottom of its hole it is in no thread: the hole is only so deep. (With no
            // hole drawn for it, it is taken to make its own.)
            let deep: f64 = middle.iter().flat_map(|m| on.iter().map(move |r| (m.1.min(r.1) - m.0.max(r.0)).max(0.0))).sum();
            if deep < l - 0.3 { l - deep } else { l }
        })
        .sum::<f64>()
        / 8.0
}

/// One screw or insert, and what it takes to pull it out and to strip it.
struct ScrewHeld {
    at: Vec3,
    bitten: usize,
    bite: f64,
    /// What is round it, by how far it goes on, for telling two alike.
    round: Vec<f64>,
    pullout: f64,
    strips: f64,
    hollow: bool,
    /// With `{k}` for how many there are.
    said: String,
}

impl ScrewHeld {
    fn alike(&self, ev: &Ev, fr: &Frame, d: f64) -> bool {
        around(ev, self.bitten, fr, d).iter().zip(&self.round).all(|(a, b)| (a - b).abs() < 1e-6)
    }
}

/// How far what is round a hole goes on from its axis, to 12 times across it, and how thick that is under it.
fn around(ev: &Ev, part: usize, fr: &Frame, d: f64) -> Vec<f64> {
    let Some(b) = &ev.parts[part].body else { return Vec::new() };
    let start = fr.origin + fr.z * 0.01;
    let down = free_to(b, start + fr.x * (0.6 * d), -fr.z);
    let mid = start - fr.z * (down + 0.5 * d);
    let mut far: Vec<f64> = (0..24).map(|k| { let a = std::f64::consts::TAU * (k as f64 + 0.5) / 24.0; spans(b, mid, fr.x * a.dcos() + fr.y * a.dsin()).first().map_or(0.0, |s| s.1.min(12.0 * d)) }).collect();
    far.push(down);
    far.extend(round(fr, 0.7 * d).map(|o| spans(b, start + o, -fr.z).first().map_or(0.0, |s| (s.1 - s.0).min(12.0 * d))));
    far
}

/// What one screw or insert holds that `bite` mm of are in part `bitten`.
#[allow(clippy::type_complexity)]
fn one(ev: &Ev, sim: &mut Sim, (n, f, words, specs): (&str, &str, &[String], &[String]), (d, len, knurl, pitch): (f64, f64, f64, f64), insert: bool, fr: &Frame, (bitten, bite): (usize, f64)) -> Result<ScrewHeld, String> {
    let dir = -fr.z;
    let start = fr.origin - dir * 0.01;
    let side = fr.x * (0.45 * d);
    let bp = &ev.parts[bitten];
    let m = sim.mat(ev, bitten)?;
    let metal = m.m.class.is_metal();
    if metal && insert {
        return Err(format!("`{}` is metal: a heat-set insert is for plastic; tap the hole instead", bp.name));
    }
    let summary = bp.features.iter().find(|x| x.name == f).map(|x| x.summary.clone()).unwrap_or_default();
    let (hold, kind) = if insert {
        (ploceus_sim::fasteners::heat_set_insert(&m.m, knurl, bite, None), format!("M{} heat-set insert {} mm long{}", g(d), g(len), if bite < 0.97 * len { format!(", {} mm of it in plastic", g(bite)) } else { String::new() }))
    } else if summary.contains("thread") || metal {
        (ploceus_sim::fasteners::internal_thread(&m.m, d, pitch, bite), format!("M{} into a {} thread, {} mm engaged", g(d), if m.printed { "printed" } else { "tapped" }, g(bite)))
    } else {
        (ploceus_sim::fasteners::self_tapping(&m.m, d, pitch, bite), format!("M{} thread-forming into {} mm of `{}`", g(d), g(bite), bp.name))
    };
    // The screw itself, and the post it sits in, give too.
    let mut hold = hold;
    // (Into the end of the grain it holds three quarters of what it does from the side: Wood Handbook, chapter 8.)
    if m.m.grain == ploceus_sim::material::Grain::Along && dir.dot(m.up).abs() > 0.7 {
        hold.pullout *= 0.75;
        hold.strip_torque *= 0.75;
        hold.tighten_torque *= 0.75;
    }
    if let Some(tau) = ploceus_sim::fasteners::board_thread(&m.m, dir.dot(m.up).abs() < 0.7) {
        let held = std::f64::consts::PI * bite * tau * if insert { 0.6 * knurl } else { d };
        let more = held / hold.pullout;
        hold.pullout = held;
        hold.strip_torque *= more;
        hold.tighten_torque *= more;
        hold.notes = vec![format!("holds by {} MPa over its thread, as screws pulled out of such boards do (Wood Handbook)", g(tau))];
    }
    // (What an insert is made of says nothing of the screw in it.)
    let grade = if insert { None } else { crate::hardware::grade(words.iter().map(String::as_str).chain(specs.iter().map(String::as_str)), d) }.unwrap_or_else(ploceus_sim::fasteners::Grade::usual);
    if let Some(w) = &grade.unknown {
        return Err(crate::hardware::unknown_stuff(w));
    }
    let threads = hold.pullout;
    let (steel, _) = grade.takes(d, pitch);
    let mut gives = String::new();
    if steel < hold.pullout {
        gives = format!("; the screw itself gives first, at {} N ({})", g(steel), grade.said);
        hold.pullout = steel;
    }
    let mut hollow = false;
    if let (Some(core), Some(body)) = (&m.core, &bp.body)
        && let Some((tears, solid)) = torn_out(body, &m, start, dir, 0.5 * if insert { knurl } else { d }, bite)
        && tears < threads
    {
        // (What the thread is drawn against is that wall, and what an insert turns in: it goes at that share of the torque.)
        hold.strip_torque *= tears / threads;
        hold.tighten_torque *= tears / threads;
        hollow = n != "pullout";
        if tears < hold.pullout {
            hollow = true;
            gives = format!("; the wall round its hole tears out of the print first, at {} N ({} of its {} mm go through solid layers, the rest hangs in {}% infill)", g(tears), g(solid), g(bite), g((core.fill * 100.0).round()));
            hold.pullout = tears;
        }
    }
    // Twisted that hard the screw breaks (class 8.8: 800 MPa where it starts to give at 640).
    let twists = grade.torque(d, pitch) / 0.7 * grade.breaks / grade.yields;
    let strips = if twists < hold.strip_torque { format!("the screw twists off at {} N·m, before its thread strips", g(twists / 1000.0)) } else { format!("strips at {} N·m", g(hold.strip_torque / 1000.0)) };
    hold.strip_torque = hold.strip_torque.min(twists);
    hold.tighten_torque = hold.tighten_torque.min(grade.torque(d, pitch));
    let standing = bp.body.as_ref().and_then(|b| post(b, fr.origin + dir * (free_to(b, start + side, dir) + 0.5 * bite.min(len)), dir, 0.5 * if insert { knurl } else { d }));
    if let Some((area, wide)) = standing {
        let tears = area * m.frame().strength_along(dir);
        if tears < hold.pullout {
            gives = format!("; the post round it tears off first, at {} N ({} mm across, {} mm² of it left round the hole)", g(tears), g(wide), g(area));
            hold.pullout = tears;
        }
    }
    let notes = hold.notes.iter().skip(1).cloned().collect::<Vec<_>>().join("; ");
    let base = format!("{kind} ({} {}), x{{k}}: each pulls out at {} N, {strips}, tighten to {} N·m at most{gives}{}", m.name, m.way(fr.z), g(hold.pullout), g(hold.tighten_torque / 1000.0), if notes.is_empty() { String::new() } else { format!("; {notes}") });
    Ok(ScrewHeld { at: fr.origin, bitten, bite, round: around(ev, bitten, fr, d), pullout: hold.pullout, strips: hold.strip_torque, hollow, said: base })
}

/// `bearing(bracket.holes, load: 200 N, toward: +x)`: the bolts in those holes pull on the
/// plate; the safety factor of its weakest way to fail (crushing, tearing out, breaking across).
fn bearing(ev: &Ev, sim: &mut Sim, args: &[Arg]) -> Result<Measured, String> {
    let (i, f) = target(ev, args, "bearing")?;
    let pm = &ev.parts[i];
    let load = match named(args, "load") {
        Some(e) => match ev.eval(e, None, false) {
            Ok(Value::Num(x, Some(d))) if (d == Dim::FORCE || d == Dim::MASS) && x > 0.0 => ploceus_lang::units::as_force(x, Some(d)).unwrap_or(x),
            Ok(Value::Num(_, Some(d))) if d == Dim::FORCE || d == Dim::MASS => return Err("`load` is how hard the bolts pull, more than 0 N: turn `toward:` round for the other way".into()),
            _ => return Err("`load` is the force on all the bolts together: `load: 200 N`".into()),
        },
        None => return Err(format!("what pulls on the bolts? `bearing({}.{f}, load: 200 N, toward: +x)`", pm.name)),
    };
    let toward = named(args, "toward").ok_or_else(|| format!("which way do the bolts pull? `bearing({}.{f}, load: {} N, toward: +x)`", pm.name, g(load)))?;
    let dir = direction(ev, toward)?;
    let (d_hole, frames): (f64, Vec<Frame>) = match pm.screws.iter().find(|s| s.0 == f) {
        Some(s) => (s.2, s.3.clone()),
        None => {
            let fr = pm.features.iter().find(|x| x.name == f).unwrap();
            let d = fr.summary.split_whitespace().find_map(|w| w.strip_prefix('d').and_then(num)).ok_or_else(|| format!("`{}.{f}` is not a hole", pm.name))?;
            (d, pm.feats.iter().find(|x| x.name == f).map(|x| x.instances.iter().map(|k| k.frame).collect()).unwrap_or_default())
        }
    };
    let bolt = hardware_at(ev, sim, i, &f).and_then(|(w, custom, ..)| crate::hardware::thing(&w, custom, &ev.components.own_entries()).screw).map_or(d_hole, |x| x.0);
    let b = pm.body.as_ref().ok_or("did not build")?;
    if frames.is_empty() {
        return Err("no holes".into());
    }
    let m = sim.mat(ev, i)?;
    let k = frames.len() as f64;
    // Each hole for itself: the worst is what the joint takes.
    let mut worst: Option<(f64, String, Option<String>)> = None;
    for fr in &frames {
        // Thickness along the bolt (from the hole's face, whichever way its frame points); edge
        // distance toward the pull; width across it.
        // (Where the bolt pulls: beside a step, the other side may be twice as thick.)
        let flat = (dir - fr.z * dir.dot(fr.z)).try_normalized().ok_or("the pull runs along the bolt: that is pull-out, `pullout(…)`")?;
        let side = flat * (0.5 * d_hole + 0.3);
        let (axis, t, mid) = [fr.z, -fr.z]
            .into_iter()
            .find_map(|a| {
                let o = fr.origin + a * 0.05 + side;
                let mut sp = *spans(b, o, -a).first()?;
                // (No more than the hole is deep: a blind one.)
                if let Some(floor) = spans(b, o - side, -a).first().filter(|s| s.0 > sp.0 + 0.1) {
                    sp.1 = sp.1.min(floor.0);
                }
                (sp.0 < 0.3).then(|| (a, sp.1 - sp.0, fr.origin - a * (sp.0 - 0.05 + 0.5 * (sp.1 - sp.0))))
            })
            .ok_or("no material at the hole on the side it is pulled to")?;
        // (The two sides of a fork, or two walls of a tube: how they share it is for what sits between them or beside them to say.)
        let sides = spans(b, fr.origin + axis * 0.05 + side, -axis).iter().filter(|s| !crate::inside_body(b, fr.origin + axis * 0.05 - axis * (0.5 * (s.0 + s.1)))).count();
        let pull = (dir - axis * dir.dot(axis)).try_normalized().ok_or("the pull runs along the bolt: that is pull-out, `pullout(…)`")?;
        let across = axis.cross(pull);
        let edge = spans(b, mid, pull).first().map(|s| s.1).ok_or("no edge toward the pull")?;
        // Where the others are, seen from this one: along the pull and across it.
        let others: Vec<(f64, f64)> = frames.iter().map(|o| { let v = o.origin - fr.origin; (v.dot(pull), v.dot(across)) }).filter(|v| v.0.dhypot(v.1) > 0.1).collect();
        // The plate beside it, to the edge or half way to the next hole.
        let beside = |way: f64| {
            let w = spans(b, mid, across * way).first().map_or(0.0, |s| s.1);
            others.iter().filter(|v| v.0.abs() < d_hole && v.1 * way > 0.1).map(|v| 0.5 * v.1.abs()).fold(w, f64::min)
        };
        // (Twice the lesser side: the strip that is left on that breaks first, and the plate then tears open from there.)
        let width = 2.0 * beside(1.0).min(beside(-1.0));
        // (And of a hole wider than its bolt, what is there of the plate, not what would be round the bolt.)
        let play = (d_hole - bolt).max(0.0);
        // What is left across it carries the holes ahead of it in its line as well.
        let line = 1 + others.iter().filter(|v| v.0 > 0.1 && v.1.abs() < 0.5 * d_hole).count();
        let r = ploceus_sim::fasteners::bolt_bearing_in(&m.frame(), m.core.as_ref(), pull, axis, bolt, t, edge - 0.5 * play, bolt + (width - play - bolt) / line as f64, load / k)?;
        if worst.as_ref().is_none_or(|w| r.safety < w.0) {
            let at = if frames.len() > 1 { format!(", worst at the one at {}", crate::checks::pt(fr.origin)) } else { String::new() };
            let alone = if sides > 1 { format!("; the bolt goes through {sides} sides of it, and one is taken to hold it all: where what pulls sits between two of them each has half, `load: {} N`", g(0.5 * load)) } else { String::new() };
            let shared = if line > 1 { format!(" and {line} in line on it") } else { String::new() };
            worst = Some((r.safety, format!(" ({} N on each of {} bolts ⌀{} through {} mm of {}{at}, {} mm to the edge, {} mm across{shared}: {}{alone})", g(load / k), k, g(bolt), g(t), m.name, g(edge), g(width), r.facts().first().cloned().unwrap_or_default()), r.fix));
        }
    }
    let (value, detail, fix) = worst.expect("there is a hole");
    let mut detail = detail;
    if m.core.is_some() {
        detail += &format!(" (its walls and solid layers count in full, the {}% infill between them by how stiff it is)", g((m.core.map_or(0.0, |c| c.fill) * 100.0).round()));
    }
    Ok(Measured { value, dim: Dim::NONE, detail, fix, fails: false })
}

pub(crate) fn direction(ev: &Ev, e: &Expr) -> Result<Vec3, String> {
    match ev.eval(e, None, true) {
        Ok(Value::Dir(s)) => {
            let mut acc = Vec3::ZERO;
            let mut sign = 1.0;
            for c in s.chars() {
                match c {
                    '+' => sign = 1.0,
                    '-' => sign = -1.0,
                    'x' => acc = acc + Vec3::X * sign,
                    'y' => acc = acc + Vec3::Y * sign,
                    'z' => acc = acc + Vec3::Z * sign,
                    _ => {}
                }
            }
            acc.try_normalized().ok_or_else(|| "not a direction".to_string())
        }
        _ => Err("`toward` is a direction like +x or -z".into()),
    }
}
