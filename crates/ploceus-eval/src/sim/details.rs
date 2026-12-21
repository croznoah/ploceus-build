//! Checks on details (TODO 7.S7, 7.S8): snap-fit arms and living hinges by the strain they
//! take, and screws, inserts and bolts from the design's `hardware` lines by what holds them
//! in printed plastic (pull-out, stripping torque, bearing). Each reads the printed material
//! oriented by how the part is printed.

use super::{Measured, Sim, g, named};
use crate::Ev;
use crate::value::{PartRef, Value};
use ploceus_geom::{Frame, Surface, Vec3};
use ploceus_kernel::{Body, FaceId, ray_hits};
use ploceus_lang::ast::{Arg, Expr, ExprKind, Item};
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
    let w: Vec<&str> = s.split_whitespace().collect();
    let width = w.first().and_then(|x| num(x.trim_start_matches('w'))).ok_or("cannot read the snap's width")?;
    let (t, l) = w.iter().position(|x| *x == "arm").and_then(|k| w.get(k + 1)).and_then(|x| x.split_once('x')).and_then(|(a, b)| Some((num(a)?, num(b)?))).ok_or("cannot read the snap's arm")?;
    let undercut = w.iter().position(|x| *x == "overlap").and_then(|k| w.get(k + 1)).and_then(|x| num(x)).ok_or("cannot read the snap's overlap")?;
    let release = s.split("hand (").nth(1).and_then(|r| num(r.split(' ').next()?)).unwrap_or(90.0);
    let dir = pm.feats.iter().find(|x| x.name == f).map(|x| x.instances[0].frame.z).unwrap_or(Vec3::Z);
    let once = named(args, "once").is_some_and(|e| matches!(ev.eval(e, None, false), Ok(Value::Bool(true))));
    let m = sim.mat(ev, i)?;
    let arm = ploceus_sim::fasteners::SnapArm { length: l, root_thickness: t, tip_thickness: t, width, undercut, insert_angle: 30.0, release_angle: release, friction: None, repeated: !once };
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
        if m.across_layers(dir) { "across the layers" } else { "along the layers" },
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
        let l_new = (l * (r.strain / r.allowed_strain.max(1e-9)).sqrt().max(1.0) * 2.0).ceil() / 2.0;
        format!("{f}; the longer arm: `{f_name} = add snap_hook(w: {}, overlap: {}, t: {}, l: {}) …` (keep its `on`, `at` and `toward`)", g(width), g(undercut), g(t), g(l_new), f_name = fr.name)
    });
    Ok(Measured { value: r.strain, dim: Dim::NONE, detail, fix })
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
    let walls = crate::checks::walls(b, &[], 3.0);
    let inside = |p: Vec3| (0..3).all(|k| p[k] >= lo[k] - 0.5 && p[k] <= hi[k] + 0.5);
    let w = walls.iter().filter(|w| inside(w.at)).min_by(|a, b| a.thick.total_cmp(&b.thick)).ok_or_else(|| format!("no thin web (under 3 mm) where `{}.{f}` is: a living hinge is the thin strip a groove leaves", pm.name))?;
    let nrm = match b.surface_of(w.faces.0) {
        Surface::Plane { frame } => frame.z,
        _ => return Err("the hinge web's faces are not flat".into()),
    };
    let ext = hi - lo;
    let axes = [(Vec3::X, ext.x), (Vec3::Y, ext.y), (Vec3::Z, ext.z)];
    let mut across: Vec<(Vec3, f64)> = axes.iter().cloned().filter(|(a, _)| a.dot(nrm).abs() < 0.5).collect();
    across.sort_by(|a, b| a.1.total_cmp(&b.1));
    let (along, len) = across.first().cloned().ok_or("cannot tell the hinge's length")?;
    let width = across.last().map(|x| x.1).unwrap_or(len);
    let m = sim.mat(ev, i)?;
    let r = ploceus_sim::fasteners::living_hinge(&m.frame(), along, w.thick, len, width, angle, cycles)?;
    let mut detail = format!(
        " ({}% folding a {} mm web over {} mm by {} deg; {} allows {}% over and over {}; {} N·mm to hold it folded{}; {} {})",
        g(r.strain * 100.0),
        g(w.thick),
        g(len),
        g(angle),
        m.m.name,
        g(r.allowed_strain * 100.0),
        if m.across_layers(along) { "across the layers" } else { "along the layers" },
        g(r.moment),
        r.fatigue.as_ref().map(|x| format!("; life: {}", x.cycles_text())).unwrap_or_default(),
        m.name,
        m.lies
    );
    if m.m.name != "PETG" && m.m.name != "TPU" && !m.m.name.contains("Nylon") {
        detail += &format!("; {} is a poor hinge material: PP, nylon or PETG fold for longer", m.m.name);
    }
    Ok(Measured { value: r.strain, dim: Dim::NONE, detail, fix: r.fix })
}

/// The `hardware` line that goes in `part.feature`: its words, count and the frames of the
/// places it goes.
fn hardware_at(ev: &Ev, sim: &Sim, i: usize, f: &str) -> Option<(Vec<String>, u32, Vec<Frame>)> {
    for it in &sim.hardware {
        let Item::Hardware { words, count, clauses, .. } = it else { continue };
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
            return Some((words.clone(), *count, frames));
        }
    }
    None
}

fn screw_size(words: &[String]) -> Option<(f64, f64)> {
    words.iter().find_map(|w| {
        let w = w.strip_prefix('M').or_else(|| w.strip_prefix('m'))?;
        let (d, l) = w.split_once(['x', 'X'])?;
        Some((d.parse().ok()?, l.parse().ok()?))
    })
}

/// ISO coarse pitch.
fn pitch(d: f64) -> f64 {
    [(2.0, 0.4), (2.5, 0.45), (3.0, 0.5), (3.5, 0.6), (4.0, 0.7), (5.0, 0.8), (6.0, 1.0), (8.0, 1.25), (10.0, 1.5), (12.0, 1.75)].iter().find(|(x, _)| (*x - d).abs() < 0.01).map_or(0.15 * d, |x| x.1)
}

/// The common length of a heat-set insert for metric size `d` (mm).
fn insert_len(d: f64) -> f64 {
    [(2.0, 3.0), (2.5, 4.0), (3.0, 5.7), (4.0, 8.1), (5.0, 9.5), (6.0, 12.7)].iter().find(|(x, _)| (*x - d).abs() < 0.01).map_or(2.0 * d, |x| x.1)
}

/// The knurl diameter of a heat-set insert for metric size `d`.
fn insert_od(d: f64) -> f64 {
    [(2.0, 3.6), (2.5, 4.0), (3.0, 4.6), (4.0, 6.3), (5.0, 7.1), (6.0, 8.7)].iter().find(|(x, _)| (*x - d).abs() < 0.01).map_or(1.5 * d, |x| x.1)
}

fn spans(b: &Body, o: Vec3, dir: Vec3) -> Vec<(f64, f64)> {
    let mut ts: Vec<f64> = ray_hits(b, o, dir).into_iter().map(|(t, _)| t).filter(|t| *t > 0.0).collect();
    ts.sort_by(|a, b| a.total_cmp(b));
    ts.dedup_by(|a, b| (*a - *b).abs() < 1e-7);
    ts.chunks(2).filter(|c| c.len() == 2).map(|c| (c[0], c[1])).collect()
}

/// `pullout(lid.screws)` (N, all the screws together) and `strip_torque(lid.screws)` (per
/// screw): what holds the screws of the `hardware` line at those holes in the plastic they bite.
fn screws(ev: &Ev, sim: &mut Sim, n: &str, args: &[Arg]) -> Result<Measured, String> {
    let (i, f) = target(ev, args, n)?;
    let pm = &ev.parts[i];
    let (words, count, frames) = hardware_at(ev, sim, i, &f).ok_or_else(|| format!("no `hardware` line goes in `{}.{f}`: write what goes there, `hardware M3x12 x{} at {}.{f}`", pm.name, pm.feats.iter().find(|x| x.name == f).map_or(1, |x| x.instances.len()), pm.name))?;
    let what = words.join(" ");
    let insert = words.iter().any(|w| w.eq_ignore_ascii_case("insert") || w.eq_ignore_ascii_case("inserts"));
    // An insert named by its thread alone (`M3 insert`) is the common length for that thread.
    let (d, len) = screw_size(&words)
        .or_else(|| if insert { words.iter().find_map(|w| w.strip_prefix(['M', 'm'])?.parse::<f64>().ok()).map(|d| (d, insert_len(d))) } else { None })
        .ok_or_else(|| format!("`{what}` is not a screw or insert size like M3x12 (or `M3 insert`)"))?;
    let fr = *frames.first().ok_or_else(|| format!("`{}.{f}` did not build", pm.name))?;
    let through = pm.screws.iter().any(|s| s.0 == f);
    // What the thread bites: past a clearance hole, the next part along the screw; in a tapped,
    // pilot or insert hole, this part.
    let dir = -fr.z;
    let start = fr.origin - dir * 0.01;
    let side = fr.x * (0.45 * d);
    let (bitten, bite) = if insert {
        (i, len)
    } else {
        let mut best: Option<(usize, f64)> = None;
        for (k, q) in ev.parts.iter().enumerate() {
            if (through && k == i) || (!through && k != i) {
                continue;
            }
            let Some(b) = &q.body else { continue };
            let mut l = 0.0;
            for (a, z) in spans(b, start + side, dir) {
                let (a, z) = (a.max(0.0), z.min(len + 0.01));
                if z > a {
                    l += z - a;
                }
            }
            if l > 1e-6 && best.is_none_or(|x| l > x.1) {
                best = Some((k, l));
            }
        }
        best.ok_or_else(|| {
            // Into a heat-set insert: the insert's own line says what holds it.
            let inserts: Vec<String> = sim
                .hardware
                .iter()
                .filter_map(|it| match it {
                    Item::Hardware { words, clauses, .. } if words.iter().any(|w| w.eq_ignore_ascii_case("insert") || w.eq_ignore_ascii_case("inserts")) => clauses.iter().find(|c| c.kw.name == "at").and_then(|c| c.value.as_ref()).map(|v| crate::expr::render(v)),
                    _ => None,
                })
                .collect();
            match inserts.first() {
                Some(at) => format!("the {what} screws at `{}.{f}` reach no plastic to thread (they go into metal: an insert or a nut); what holds an insert in the plastic is `pullout({at})`", pm.name),
                None => format!("the {what} screws at `{}.{f}` bite into nothing in the design (into a wall or a nut not modelled), so there is no plastic thread to check", pm.name),
            }
        })?
    };
    let bp = &ev.parts[bitten];
    if crate::material::lookup(bp.material.as_deref().unwrap_or("PLA")).is_some_and(|m| m.density > 2.5) {
        return Err(format!("the {what} screws bite into `{}`, which is metal: the plastic thread is not what holds them", bp.name));
    }
    let m = sim.mat(ev, bitten)?;
    let summary = bp.features.iter().find(|x| x.name == f).map(|x| x.summary.clone()).unwrap_or_default();
    let (hold, kind) = if insert {
        (ploceus_sim::fasteners::heat_set_insert(&m.m, insert_od(d), len, None), format!("M{} heat-set insert {} mm long", g(d), g(len)))
    } else if summary.contains("thread") {
        (ploceus_sim::fasteners::internal_thread(&m.m, d, pitch(d), bite), format!("M{} into a printed thread, {} mm engaged", g(d), g(bite)))
    } else {
        (ploceus_sim::fasteners::self_tapping(&m.m, d, pitch(d), bite), format!("M{} thread-forming into {} mm of `{}`", g(d), g(bite), bp.name))
    };
    let k = frames.len().max(1) as f64;
    let _ = count;
    let notes = hold.notes.iter().skip(1).cloned().collect::<Vec<_>>().join("; ");
    let base = format!("{kind} ({} {}), x{}: each pulls out at {} N, strips at {} N·m, tighten to {} N·m at most{}", m.name, if m.across_layers(fr.z) { "across the layers" } else { "along the layers" }, k, g(hold.pullout), g(hold.strip_torque / 1000.0), g(hold.tighten_torque / 1000.0), if notes.is_empty() { String::new() } else { format!("; {notes}") });
    let fix = if insert {
        "use a longer or larger insert, or more of them".to_string()
    } else {
        // The insert goes in the hole the screw bites: this one, or the next part's under it.
        let into = if bitten == i { format!("{}.{f}", pm.name) } else { format!("<the hole in {} under it>", bp.name) };
        format!("engage more thread: a deeper boss or hole under `{}.{f}` (at least {} mm, 2× the screw), a longer screw, more screws, or a heat-set insert in a hole {} across: `hardware M{} insert x{} at {into}`", pm.name, g(2.0 * d), g(insert_od(d) - 0.4), g(d), k)
    };
    if n == "pullout" {
        Ok(Measured { value: hold.pullout * k, dim: Dim::FORCE, detail: format!(" ({base})"), fix: Some(fix) })
    } else {
        Ok(Measured { value: hold.strip_torque, dim: Dim::TORQUE, detail: format!(" per screw ({base})"), fix: Some(fix) })
    }
}

/// `bearing(bracket.holes, load: 200 N, toward: +x)`: the bolts in those holes pull on the
/// plate; the safety factor of its weakest way to fail (crushing, tearing out, breaking across).
fn bearing(ev: &Ev, sim: &mut Sim, args: &[Arg]) -> Result<Measured, String> {
    let (i, f) = target(ev, args, "bearing")?;
    let pm = &ev.parts[i];
    let load = match named(args, "load") {
        Some(e) => match ev.eval(e, None, false) {
            Ok(Value::Num(x, Some(d))) if d == Dim::FORCE || d == Dim::MASS => ploceus_lang::units::as_force(x, Some(d)).unwrap_or(x),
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
    let bolt = hardware_at(ev, sim, i, &f).and_then(|(w, _, _)| screw_size(&w)).map_or(d_hole, |x| x.0);
    let fr = *frames.first().ok_or("no holes")?;
    let b = pm.body.as_ref().ok_or("did not build")?;
    // Thickness along the bolt (from the hole's face, whichever way its frame points); edge
    // distance toward the pull; width across it.
    let side = fr.x * (0.5 * d_hole + 0.3);
    let (axis, t, mid) = [fr.z, -fr.z]
        .into_iter()
        .find_map(|a| {
            let o = fr.origin + a * 0.05 + side;
            let sp = *spans(b, o, -a).first()?;
            (sp.0 < 0.3).then(|| (a, sp.1 - sp.0, fr.origin - a * (sp.0 - 0.05 + 0.5 * (sp.1 - sp.0))))
        })
        .ok_or("no material around the hole")?;
    let pull = (dir - axis * dir.dot(axis)).try_normalized().ok_or("the pull runs along the bolt: that is pull-out, `pullout(…)`")?;
    let edge = spans(b, mid, pull).first().map(|s| s.1).ok_or("no edge toward the pull")?;
    let across = axis.cross(pull);
    let w1 = spans(b, mid, across).first().map(|s| s.1).unwrap_or(0.0);
    let w2 = spans(b, mid, -across).first().map(|s| s.1).unwrap_or(0.0);
    let m = sim.mat(ev, i)?;
    let k = frames.len().max(1) as f64;
    let r = ploceus_sim::fasteners::bolt_bearing(&m.frame(), pull, axis, bolt, t, edge, w1 + w2, load / k)?;
    let facts = r.facts();
    Ok(Measured {
        value: r.safety,
        dim: Dim::NONE,
        detail: format!(" ({} N on each of {} bolts ⌀{} through {} mm of {}, {} mm to the edge, {} mm across: {})", g(load / k), k, g(bolt), g(t), m.name, g(edge), g(w1 + w2), facts.first().cloned().unwrap_or_default()),
        fix: r.fix,
    })
}

fn direction(ev: &Ev, e: &Expr) -> Result<Vec3, String> {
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

#[allow(dead_code)]
fn face_normal(b: &Body, f: FaceId) -> Option<Vec3> {
    match b.surface_of(f) {
        Surface::Plane { frame } => Some(if b.faces[f.ix()].sense { frame.z } else { -frame.z }),
        _ => None,
    }
}
