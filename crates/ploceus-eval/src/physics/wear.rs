//! Contact and wear points. `wear(crank, cycles: 100000)`: drive the mechanism through its
//! range (back and forth for a joint that does not turn all the way round), take each hinge's
//! force from the quasi-static solve at every position (the parts' weight, and a load case with
//! `case:`) and how far it turns, and wear its pin by Archard's law (ploceus-sim `wear`): depth
//! `k · p · s` with `p` the force over the pin's projected bearing area and `s` the sliding at
//! the pin's surface, `k` the specific wear rate of the softer part's material. Where parts rub
//! without a joint (from the sweep's contact cells) it gives how far they slide each cycle.
//! The runs with momentum (`stays_put`, `stays_upright`) give their rubbing too: where, peak
//! force, time in contact, sliding, and the volume it wears.

use ploceus_geom::math::Math;
use super::{Answer, Cx, Res, named, r1};
use ploceus_geom::{Surface, Vec3};
use ploceus_lang::units::{Dim, trim};
use ploceus_sim::dynamics::Report;
use ploceus_sim::kinematics::{JointKind as SimJoint, SweepSettings};
use ploceus_sim::wear::{self, Journal};

fn pt(p: Vec3) -> String {
    format!("({}, {}, {})", r1(p.x), r1(p.y), r1(p.z))
}

/// Specific wear rate of a part's material (the printer's for no part in particular), and the name.
pub(crate) fn rate_of(cx: &Cx, part: Option<usize>) -> Res<(f64, String)> {
    let m = match part {
        Some(i) => super::made_of(&cx.ev.parts[i])?.0,
        None => cx.model.printer.material.as_deref().and_then(crate::material::lookup).ok_or("nothing says what it wears against: name both parts")?,
    };
    let k = m.wear.ok_or_else(|| format!("Ploceus has no wear rate for {}: a hinge or slide of it wants a bushing or grease, not a dry pin", m.name))?;
    Ok((k, m.name.to_string()))
}

fn fmt_k(k: f64) -> String {
    let e = k.dlog10().floor();
    let m = k / 10f64.dpowf(e);
    format!("{}e{} mm³/N·m", trim((m * 10.0).round() / 10.0), e as i32)
}

fn sci(x: f64) -> String {
    if x.abs() < 1e-9 {
        return "0".into();
    }
    if x.abs() >= 0.01 && x.abs() < 1e4 {
        return trim((x * 1e4).round() / 1e4);
    }
    let e = x.abs().dlog10().floor();
    format!("{}e{}", trim((x / 10f64.dpowf(e) * 100.0).round() / 100.0), e as i32)
}

/// The pin a hinge turns on: the smallest round face of either part about the hinge's axis (a
/// pin or its hole), its diameter, and the shortest such face's length along the axis (where
/// pin and hole overlap); or None.
fn pin_of(cx: &Cx, parts: &[usize], point: Vec3, axis: Vec3) -> Option<(f64, f64)> {
    let a = axis.normalized();
    let mut best: Option<(f64, f64)> = None;
    for &i in parts {
        let Some(b) = cx.ev.parts[i].body.as_ref() else { continue };
        let mesh = cx.mesh(i);
        for f in 0..b.faces.len() {
            let fid = ploceus_kernel::FaceId(f as u32);
            let Surface::Cylinder { frame, radius } = b.surface_of(fid) else { continue };
            let q = frame.origin - point;
            if frame.z.dot(a).abs() < 1.0 - 1e-6 || (q - a * q.dot(a)).length() > 0.05 || *radius < 0.3 {
                continue;
            }
            let len = mesh.as_ref().map_or(0.0, |m| {
                let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
                for (t, tri) in m.triangles.iter().enumerate() {
                    if m.tri_face[t] != fid {
                        continue;
                    }
                    for &v in tri {
                        let s = (m.positions[v as usize] - point).dot(a);
                        lo = lo.min(s);
                        hi = hi.max(s);
                    }
                }
                if hi > lo { hi - lo } else { 0.0 }
            });
            // The pin's diameter (the smallest round face on the axis), and the bearing
            // length (the shortest: a pin longer than its hole bears only in the hole).
            if len > 1e-6 {
                best = Some(match best {
                    None => (2.0 * radius, len),
                    Some((d, l)) => (d.min(2.0 * radius), l.min(len)),
                });
            }
        }
    }
    best
}

/// How thick the thinner of two parts is along an axis (the bearing length of a pin through both).
fn overlap_along(cx: &Cx, parts: &[usize], axis: Vec3) -> f64 {
    parts
        .iter()
        .filter_map(|&i| {
            let m = cx.mesh(i)?;
            let (lo, hi) = m.positions.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(l, h), p| (l.min(p.dot(axis)), h.max(p.dot(axis))));
            (hi > lo).then_some(hi - lo)
        })
        .fold(f64::INFINITY, f64::min)
}

/// `wear(crank, cycles: 100000, case: …)`.
pub(crate) fn check(cx: &Cx, args: &[ploceus_lang::ast::Arg]) -> Res<Answer> {
    if named(args, "case").is_some() {
        return worn(cx, args);
    }
    // With no case named, the one that wears it most.
    let (k, _, _) = super::mech::driven(cx, args, "wear")?;
    let (mech, _, _) = super::mech::mechanism(cx, Some(k))?;
    let moves = |part: &str| mech.links.iter().any(|l| l.name == part) || cx.model.joints.iter().any(|j| j.carries.iter().any(|c| c == part) && mech.links.iter().any(|l| l.name == j.part));
    if let Some(why) = cx.model.loads.iter().find_map(|c| c.refused.as_ref()) {
        return Err(format!("a load case could not be read, so what presses on its pins is not known: {why}"));
    }
    let cases: Vec<&str> = cx.model.loads.iter().filter(|c| c.loads.iter().any(|l| moves(&l.part))).map(|c| c.name.as_str()).collect();
    let mut worst: Option<(f64, Answer)> = None;
    for c in &cases {
        let span = args[0].value.span;
        let mut args = args.to_vec();
        args.push(ploceus_lang::ast::Arg { name: Some(ploceus_lang::ast::Ident { name: "case".into(), span }), value: ploceus_lang::ast::Expr { kind: ploceus_lang::ast::ExprKind::Name(c.to_string()), span } });
        let a = worn(cx, &args)?;
        if let Answer::Measure(v, ..) = &a
            && worst.as_ref().is_none_or(|w| *v > w.0)
        {
            worst = Some((*v, if let (Answer::Measure(v, d, text), true) = (&a, cases.len() > 1) { Answer::Measure(*v, *d, format!("{text} [case {c}, the worst of {}]", cases.len())) } else { a }));
        }
    }
    match worst {
        Some(w) => Ok(w.1),
        None => worn(cx, args),
    }
}

fn worn(cx: &Cx, args: &[ploceus_lang::ast::Arg]) -> Res<Answer> {
    let (k, j, (a, b)) = super::mech::driven(cx, args, "wear")?;
    let (mech, index, held) = super::mech::mechanism(cx, Some(k))?;
    let (loads, text) = super::mech::loads_for(cx, args, &mech)?;
    let cycles = match named(args, "cycles") {
        Some(e) => match cx.eval(e)? {
            crate::Value::Num(n, None) if n > 0.0 => n,
            other => return Err(format!("`cycles:` is how many times it goes through its range, a plain number like 100000, got {}", other.describe())),
        },
        None => 1e5,
    };
    let turns = super::mech::turns_of(j, a, b);
    let sw = crate::kin::sweep(&mech, index[k], a, b, &SweepSettings { steps: super::mech::steps_for(120, turns), mesh_every: 2, ..SweepSettings::default() });
    if sw.samples.len() < 2 {
        return Err("the mechanism could not be moved from where it is built".into());
    }
    // A joint that does not turn all the way round goes there and back each cycle.
    let passes = if sw.full_turn { 1.0 / turns } else { 2.0 };
    let statics: Vec<_> = sw.samples.iter().map(|s| mech.statics(s, index[k], &loads)).collect();
    // Each hinge: the force it carries and how far it turns between positions.
    struct Row {
        name: String,
        depth: f64,
        volume: f64,
        peak: f64,
        slide: f64,
        pin: String,
        mat: String,
    }
    let mut rows: Vec<Row> = Vec::new();
    for (ji, js) in mech.joints.iter().enumerate() {
        let SimJoint::Revolute { axis } = js.kind else { continue };
        // The parts on each side: the link's part (and the frame's parts when grounded).
        let part_of = |l: Option<usize>| l.and_then(|i| cx.ev.part_index.get(&mech.links[i].name).copied());
        let pa = part_of(js.a);
        let pb = part_of(Some(js.b));
        let parts: Vec<usize> = [pa, pb].into_iter().flatten().collect();
        // A hinge to the frame may turn on a pin of a part that stands still (a peg on the base).
        let mut search = parts.clone();
        if js.a.is_none() {
            let links: Vec<usize> = mech.links.iter().filter_map(|l| cx.ev.part_index.get(&l.name).copied()).collect();
            search.extend((0..cx.ev.parts.len()).filter(|i| !links.contains(i) && !cx.ev.parts[*i].fixed && !cx.model.joints.iter().any(|j| j.carries.iter().any(|c| cx.ev.part_index.get(c) == Some(i)))));
        }
        let (pin, assumed) = match pin_of(cx, &search, js.point, axis) {
            Some((d, l)) => (Journal { d, length: l }, false),
            None => (Journal { d: 3.0, length: overlap_along(cx, &parts, axis.normalized()).clamp(1.0, 20.0) }, true),
        };
        let mut steps: Vec<(f64, f64)> = Vec::new();
        let mut peak = 0.0f64;
        let force_at = |s: usize| -> f64 {
            let st = &statics[s];
            let ax = sw.samples[s].poses[js.b].dir_to_world(axis).normalized();
            st.reactions.iter().filter(|r| r.joint == ji).map(|r| (r.force - ax * r.force.dot(ax)).length()).sum()
        };
        for s in 1..sw.samples.len() {
            let (Some(v0), Some(v1)) = (sw.samples[s - 1].values[ji], sw.samples[s].values[ji]) else { continue };
            let f = 0.5 * (force_at(s - 1) + force_at(s));
            peak = peak.max(force_at(s));
            steps.push((f, v1 - v0));
        }
        let turn: f64 = steps.iter().map(|x| x.1.abs()).sum();
        if turn < 1e-9 {
            continue;
        }
        let (kb, mb) = rate_of(cx, pb)?;
        // (Against the frame, the part that turns is the one looked at.)
        let (kk, mat) = match pa.map(|_| rate_of(cx, pa)).transpose()? {
            Some((ka, ma)) if ka > kb => (ka, ma),
            _ => (kb, mb),
        };
        let depth = pin.depth(kk, &steps, cycles * passes);
        let volume = pin.volume(kk, &steps, cycles * passes);
        rows.push(Row {
            name: js.name.clone(),
            depth,
            volume,
            peak,
            slide: pin.sliding(turn) * passes,
            pin: format!("{}{} mm pin {} mm long", if assumed { "an assumed " } else { "its " }, r1(pin.d), r1(pin.length)),
            mat: format!("{mat}, k {}", fmt_k(kk)),
        });
    }
    rows.sort_by(|x, y| y.depth.total_cmp(&x.depth));
    let Some(worst) = rows.first() else {
        return Err(format!("nothing turns on a hinge as `{}` moves: no pins to wear", j.part));
    };
    let mut parts: Vec<String> = rows
        .iter()
        .take(4)
        .map(|r| {
            format!(
                "`{}` hinge: up to {} N on {}, slides {} mm a cycle: {} mm deep ({} mm³) after {} cycles ({})",
                r.name,
                trim((r.peak * 100.0).round() / 100.0),
                r.pin,
                r1(r.slide),
                sci(r.depth),
                sci(r.volume),
                sci(cycles),
                r.mat
            )
        })
        .collect();
    if rows.iter().any(|r| r.pin.starts_with("an assumed")) {
        parts.push("pins not modelled were taken as 3 mm through the thinner part (model the pin and its hole for the real bearing area)".into());
    }
    // Rubbing without a joint: sliding per cycle; the force there is not known from the joints.
    if worst.peak < 1e-6 {
        parts.push("the pins carry no force across them as it moves (its weight lies along the hinge axes, and no load case was given): give what it pushes or lifts with `case:` (`loadcase work { load 5 N at … toward … }`)".into());
    }
    let mut seen: Vec<(String, String)> = Vec::new();
    for r in sw.rubbing.iter() {
        if seen.contains(&(r.a.clone(), r.b.clone())) || seen.len() >= 2 {
            continue;
        }
        seen.push((r.a.clone(), r.b.clone()));
        let per = r.sliding * passes;
        let Ok((kk, _)) = rate_of(cx, cx.ev.part_index.get(&r.a).copied()) else { continue };
        parts.push(format!(
            "`{}` rubs {} near {} (no joint there), sliding {} mm a cycle: {} mm³ worn per newton pressing them together over {} cycles",
            r.a,
            if r.b == "the rest" { "a part that stands still".to_string() } else { format!("`{}`", r.b) },
            pt(r.at),
            r1(per),
            sci(wear::volume(kk, 1.0, per * cycles)),
            sci(cycles)
        ));
    }
    let lock = sw.lock.as_ref().map(|l| format!("; it only reaches {} of its range", if j.turns() { trim(l.at.to_degrees().round()) } else { r1(l.at) })).unwrap_or_default();
    let held = if held.is_empty() { String::new() } else { format!("; {} held where built", held.join(", ")) };
    Ok(Answer::Measure(
        worst.depth,
        Dim::LENGTH,
        format!(
            " at the `{}` hinge after {} cycles of `{}` ({}{}, against {text}){lock}{held}: {} [tier: quasi-static joint forces at {} positions, Archard wear (k · pressure · sliding); wear rates are order-of-magnitude, real wear varies about 3x with speed, heat and lubrication]",
            worst.name,
            sci(cycles),
            j.part,
            if sw.full_turn { "once round each" } else { "there and back each" },
            if sw.full_turn { "" } else { " (through its range)" },
            parts.join("; "),
            sw.samples.len()
        ),
    ))
}

/// A run with momentum's rubbing, for the digest: where, peak force, time in contact, how far,
/// and the volume it wears (k of the parts' material).
pub(crate) fn rubbing(cx: &Cx, r: &Report, parts: &[usize]) -> String {
    // (Where they rub is worth saying of a material with no wear rate too.)
    let rate = rate_of(cx, parts.first().copied()).ok();
    let lines: Vec<String> = r
        .wear
        .iter()
        .filter(|w| w.sliding > 0.05)
        .take(2)
        .map(|w| {
            format!(
                "rubs {} near {}: slides {} mm, peak {} N, {} s in contact{}",
                w.other,
                pt(w.at),
                r1(w.sliding),
                trim((w.peak_force * 100.0).round() / 100.0),
                trim((w.contact_time * 100.0).round() / 100.0),
                rate.as_ref().map_or(String::new(), |(k, mat)| format!(", wears {} mm³ ({mat}, Archard k {})", sci(wear::volume(*k, 1.0, w.force_slide)), fmt_k(*k)))
            )
        })
        .collect();
    if lines.is_empty() { String::new() } else { format!("; {}", lines.join("; ")) }
}
