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
    // (Past what it takes even once is W0586 already, check or no check.)
    if r.strain <= m.frame().strain_single_along(dir) {
        past(sim, args, &format!("`{}.{f}` bends", pm.name), (r.strain, r.allowed_strain), m.m.name, !once, fix.as_deref());
    }
    Ok(Measured { value: r.strain, dim: Dim::NONE, detail, fix })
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
        m.way(along),
        g(r.moment),
        r.fatigue.as_ref().map(|x| format!("; life: {}", x.cycles_text())).unwrap_or_default(),
        m.name,
        m.lies
    );
    if !["PETG", "TPU", "Polypropylene"].contains(&m.m.name) && !m.m.name.contains("Nylon") && m.m.class != ploceus_sim::material::Class::Rubber {
        detail += &format!("; {} is a poor hinge material: PP, nylon or PETG fold for longer", m.m.name);
    }
    past(sim, args, &format!("`{}.{f}` folds", pm.name), (r.strain, r.allowed_strain), m.m.name, true, r.fix.as_deref());
    Ok(Measured { value: r.strain, dim: Dim::NONE, detail, fix: r.fix })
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
    let mut area = 0.0;
    let mut wide = 0.0f64;
    for k in 0..N {
        let a = std::f64::consts::TAU * (k as f64 + 0.5) / N as f64;
        let d = u * a.dcos() + v * a.dsin();
        let far = spans(b, p, d).first().map(|s| s.1).filter(|x| *x > r)?;
        if far > 5.0 * r {
            return None;
        }
        area += 0.5 * (far * far - r * r) * std::f64::consts::TAU / N as f64;
        wide = wide.max(2.0 * far);
    }
    Some((area, wide))
}

/// What tears the wall round a hole out of a print that has infill behind it, N, for a thread or an insert of radius `r` that
/// goes `bite` mm into the plastic met from `start` along `dir`; and how much of that goes through solid layers. That wall is
/// what the thread bites, and it hangs in the skins it goes through and in the infill along it. (It was taken for solid: an
/// M3 in 6 mm of PETG with two walls and 15% infill held 932 N. A maker of inserts pulled an M6 of 7.9 mm out of PLA with 15%
/// infill at 1.0, 1.5 and 1.9 kN with one, two and three walls, and with two walls at 2.8 kN with 60%; this has 0.66, 0.72,
/// 0.78 and 1.9, and solid had 2.3 for all: https://www.spirol.com/assets/files/inserts-for-3d-printed-assemblies-us.pdf,
/// figures 8 and 9.) None for a solid print, and in a post so narrow that its own walls meet those of the hole.
pub(crate) fn torn_out(body: &Body, m: &super::mat::SimMat, start: Vec3, dir: Vec3, r: f64, bite: f64) -> Option<(f64, f64)> {
    let core = m.core.as_ref()?;
    let u = dir.any_perpendicular().normalized();
    let v = dir.cross(u);
    let wall = core.wall(u.to_array());
    let first = free_to(body, start + u * (0.9 * r), dir);
    if post(body, start + dir * (first + 0.5 * bite), dir, r).is_some_and(|(_, wide)| 0.5 * wide <= r + 2.0 * wall) {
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
            let reached = |from: Vec3| spans(b, from, dir).into_iter().map(|(a, z)| (a.max(0.0), z.min(len + 0.01))).filter(|(a, z)| z > a).collect::<Vec<_>>();
            let (round, middle) = (reached(start + side), reached(start));
            let mut l: f64 = round.iter().map(|(a, z)| z - a).sum();
            // Past the bottom of its hole it is in no thread: the hole is only so deep. (With no
            // hole drawn for it, it is taken to make its own.)
            let deep: f64 = middle.iter().flat_map(|m| round.iter().map(move |r| (m.1.min(r.1) - m.0.max(r.0)).max(0.0))).sum();
            if deep < l - 0.3 {
                l -= deep;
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
                    Item::Hardware { words, custom, clauses, .. } if crate::hardware::thing(words, *custom, &own).insert.is_some() => clauses.iter().find(|c| c.kw.name == "at").and_then(|c| c.value.as_ref()).map(|v| crate::expr::render(v)),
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
    let m = sim.mat(ev, bitten)?;
    let metal = m.m.class.is_metal();
    if metal && insert {
        return Err(format!("`{}` is metal: a heat-set insert is for plastic; tap the hole instead", bp.name));
    }
    let summary = bp.features.iter().find(|x| x.name == f).map(|x| x.summary.clone()).unwrap_or_default();
    let (hold, kind) = if insert {
        (ploceus_sim::fasteners::heat_set_insert(&m.m, knurl, len, None), format!("M{} heat-set insert {} mm long", g(d), g(len)))
    } else if summary.contains("thread") || metal {
        (ploceus_sim::fasteners::internal_thread(&m.m, d, pitch, bite), format!("M{} into a {} thread, {} mm engaged", g(d), if m.printed { "printed" } else { "tapped" }, g(bite)))
    } else {
        (ploceus_sim::fasteners::self_tapping(&m.m, d, pitch, bite), format!("M{} thread-forming into {} mm of `{}`", g(d), g(bite), bp.name))
    };
    // The screw itself, and the post it sits in, give too.
    let mut hold = hold;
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
    let k = frames.len().max(1) as f64;
    let notes = hold.notes.iter().skip(1).cloned().collect::<Vec<_>>().join("; ");
    let base = format!("{kind} ({} {}), x{}: each pulls out at {} N, {strips}, tighten to {} N·m at most{gives}{}", m.name, m.way(fr.z), k, g(hold.pullout), g(hold.tighten_torque / 1000.0), if notes.is_empty() { String::new() } else { format!("; {notes}") });
    let fix = if hollow {
        format!("print `{}` more solid (`infill: 100` on its line, or `walls: 4`)", bp.name)
    } else if insert {
        "use a longer or larger insert, or more of them".to_string()
    } else {
        // The insert goes in the hole the screw bites: this one, or the next part's under it.
        let into = if bitten == i { format!("{}.{f}", pm.name) } else { format!("<the hole in {} under it>", bp.name) };
        format!("engage more thread: a deeper boss or hole under `{}.{f}` (at least {} mm, 2× the screw), a longer screw, more screws, or a heat-set insert in a hole {} across: `hardware M{} insert x{} at {into}`", pm.name, g(2.0 * d), g(crate::catalog::find(&[format!("M{}", ploceus_lang::units::trim(d)), "insert".into()], &own).ok().and_then(|i| i.number("hole")).unwrap_or(1.4 * d)), g(d), k)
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
        let across = axis.cross(pull);
        let edge = spans(b, mid, pull).first().map(|s| s.1).ok_or("no edge toward the pull")?;
        // Where the others are, seen from this one: along the pull and across it.
        let others: Vec<(f64, f64)> = frames.iter().map(|o| { let v = o.origin - fr.origin; (v.dot(pull), v.dot(across)) }).filter(|v| v.0.dhypot(v.1) > 0.1).collect();
        // The plate beside it, to the edge or half way to the next hole.
        let beside = |way: f64| {
            let w = spans(b, mid, across * way).first().map_or(0.0, |s| s.1);
            others.iter().filter(|v| v.0.abs() < d_hole && v.1 * way > 0.1).map(|v| 0.5 * v.1.abs()).fold(w, f64::min)
        };
        let width = beside(1.0) + beside(-1.0);
        // What is left across it carries the holes ahead of it in its line as well.
        let line = 1 + others.iter().filter(|v| v.0 > 0.1 && v.1.abs() < 0.5 * d_hole).count();
        let r = ploceus_sim::fasteners::bolt_bearing_in(&m.frame(), m.core.as_ref(), pull, axis, bolt, t, edge, bolt + (width - bolt) / line as f64, load / k)?;
        if worst.as_ref().is_none_or(|w| r.safety < w.0) {
            let at = if frames.len() > 1 { format!(", worst at the one at {}", crate::checks::pt(fr.origin)) } else { String::new() };
            let shared = if line > 1 { format!(" and {line} in line on it") } else { String::new() };
            worst = Some((r.safety, format!(" ({} N on each of {} bolts ⌀{} through {} mm of {}{at}, {} mm to the edge, {} mm across{shared}: {})", g(load / k), k, g(bolt), g(t), m.name, g(edge), g(width), r.facts().first().cloned().unwrap_or_default()), r.fix));
        }
    }
    let (value, detail, fix) = worst.expect("there is a hole");
    let mut detail = detail;
    if m.core.is_some() {
        detail += &format!(" (its walls and solid layers count in full, the {}% infill between them by how stiff it is)", g((m.core.map_or(0.0, |c| c.fill) * 100.0).round()));
    }
    Ok(Measured { value, dim: Dim::NONE, detail, fix })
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
