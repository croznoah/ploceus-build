//! Tipping over and standing water for moving parts and loaded states: `tip_angle(stand,
//! pose: "arm=90")` poses the parts by their joints first, `tip_angle(stand, case: phone)`
//! adds a load case's forces (the centre of pressure moves with them), and
//! `water_held(dish, pose: "tray=20")` floods the part as posed.

use ploceus_geom::math::Math;
use super::{Answer, Cx, Res, named, pose_values, positional, pt, r1};
use crate::loads::LoadKind;
use ploceus_geom::{Frame, Vec3, v3};
use ploceus_lang::ast::ExprKind;
use ploceus_lang::units::{Dim, show, trim};
use std::collections::HashMap;

/// Where a part is with the joints at `values`: its own joint chain, or that of the part
/// that carries it.
pub(crate) fn pose_of(cx: &Cx, name: &str, values: &[(String, f64)]) -> Frame {
    let map: HashMap<&str, f64> = values.iter().map(|(k, v)| (k.as_str(), *v)).collect();
    let joints = &cx.model.joints;
    let owner = if joints.iter().any(|j| j.part == name) { Some(name.to_string()) } else { joints.iter().find(|j| j.carries.iter().any(|c| c == name)).map(|j| j.part.clone()) };
    match owner {
        Some(o) => crate::motion::world_pose(joints, &o, &map),
        None => Frame::WORLD,
    }
}

pub(crate) fn posed_mesh(cx: &Cx, i: usize, values: &[(String, f64)]) -> Option<ploceus_kernel::Mesh> {
    let m = cx.mesh(i)?;
    let f = pose_of(cx, &cx.ev.parts[i].name, values);
    let mut out = (*m).clone();
    for p in &mut out.positions {
        *p = f.to_world(*p);
    }
    Some(out)
}

/// `tip_angle(part, with: […], pose: "…", case: …)`.
pub(crate) fn tip_angle(cx: &Cx, args: &[ploceus_lang::ast::Arg]) -> Res<Answer> {
    let first = positional(args).into_iter().next().ok_or("`tip_angle` needs a part")?;
    let i = cx.part_arg(first)?;
    let mut group = vec![i];
    if let Some(w) = named(args, "with") {
        let items: Vec<&ploceus_lang::ast::Expr> = match &w.kind {
            ExprKind::List(v) => v.iter().collect(),
            _ => vec![w],
        };
        for it in items {
            let k = cx.part_arg(it)?;
            if !group.contains(&k) {
                group.push(k);
            }
        }
    }
    let values = match named(args, "pose") {
        Some(e) => pose_values(cx, e)?,
        None => Vec::new(),
    };
    // A posed joint brings what moves with it, and the joints it is mounted on (an arm posed
    // at its elbow still has its upper arm).
    for (name, _) in &values {
        let mut cur = cx.model.joints.iter().find(|j| &j.part == name);
        for _ in 0..cx.model.joints.len() {
            let Some(j) = cur else { break };
            for k in super::mass::moving_set(cx, j) {
                if !group.contains(&k) {
                    group.push(k);
                }
            }
            cur = j.parent.as_ref().and_then(|p| cx.model.joints.iter().find(|x| &x.part == p));
        }
    }
    // Weights.
    let mut forces: Vec<(Vec3, Vec3)> = Vec::new();
    let mut meshes = Vec::new();
    let (mut wsum, mut wmom) = (0.0, Vec3::ZERO);
    for &k in &group {
        let m = posed_mesh(cx, k, &values).ok_or_else(|| format!("`{}` did not build", cx.ev.parts[k].name))?;
        let (g, _) = cx.mass_g(k)?;
        let mm = super::tri_mesh(&m).mass();
        let w = g * 1e-3 * ploceus_lang::units::G; // N
        forces.push((mm.centroid, v3(0.0, 0.0, -w)));
        wsum += w;
        wmom += mm.centroid * w;
        meshes.push(m);
    }
    let com = wmom / wsum;
    // A load case's forces on the group.
    let mut loads_text = String::new();
    if let Some(c) = named(args, "case") {
        let name = match &c.kind {
            ExprKind::Name(n) | ExprKind::Str(n) => n.clone(),
            _ => return Err("`case:` names a load case: `case: phone`".into()),
        };
        let lc = cx.model.loads.iter().find(|x| x.name == name).ok_or_else(|| {
            let names: Vec<String> = cx.model.loads.iter().map(|x| format!("`{}`", x.name)).collect();
            format!("no load case `{name}`{}", if names.is_empty() { " (write `loadcase name { load … }`)".to_string() } else { format!(" (there are {})", names.join(", ")) })
        })?;
        let names: Vec<&str> = group.iter().map(|&k| cx.ev.parts[k].name.as_str()).collect();
        let mut used = Vec::new();
        let mut skipped = Vec::new();
        for l in &lc.loads {
            if !names.contains(&l.part.as_str()) {
                continue;
            }
            match l.kind {
                LoadKind::Force | LoadKind::Pressure => {
                    let f = l.resultant();
                    let at = match &l.faces {
                        Some(fp) if l.spread => fp.centroid,
                        _ => l.point,
                    };
                    let at = pose_of(cx, &l.part, &values).to_world(at + l.high);
                    forces.push((at, f));
                    used.push(format!("`{}` ({} {})", l.text, show(f.length(), Dim::FORCE), crate::checks::heading(f.normalized())));
                }
                LoadKind::Torque if l.of_height => {}
                LoadKind::Torque => skipped.push(format!("`{}`", l.text)),
            }
        }
        if used.is_empty() {
            return Err(format!("load case `{name}` has no forces on {}", names.iter().map(|n| format!("`{n}`")).collect::<Vec<_>>().join(", ")));
        }
        loads_text = format!(" under case {name}: {}{}", used.join(", "), if skipped.is_empty() { String::new() } else { format!(" ({} left out: a torque does not move the centre of pressure here)", skipped.join(", ")) });
    }
    // Not resting as posed (one foot a hair low): rocked onto its feet first.
    let turns = crate::checks::rocks(meshes.iter().flat_map(|m| m.positions.iter().copied()), com);
    let com = turns.iter().fold(com, crate::checks::turned);
    for p in meshes.iter_mut().flat_map(|m| &mut m.positions).chain(forces.iter_mut().map(|f| &mut f.0)) {
        *p = turns.iter().fold(*p, crate::checks::turned);
    }
    let rocked = if turns.is_empty() { String::new() } else { format!(", rocked {} deg onto its feet first (as posed one of them is lower than the rest)", trim((turns.iter().map(|t| t.2).sum::<f64>().to_degrees() * 100.0).round() / 100.0)) };
    let floor = meshes.iter().flat_map(|m| m.positions.iter().map(|p| p.z)).fold(f64::INFINITY, f64::min);
    let mut foot: Vec<(f64, f64)> = meshes.iter().flat_map(|m| m.positions.iter().filter(|p| p.z < floor + 0.05).map(|p| (p.x, p.y))).collect();
    let hull = crate::checks::convex_hull(&mut foot);
    if hull.len() < 3 {
        return Err("as posed it stands on a point or a line, so any push tips it".into());
    }
    // Centre of pressure on the floor: where the forces' moments about the floor balance.
    let fz: f64 = forces.iter().map(|f| f.1.z).sum();
    if fz >= -1e-9 {
        return Ok(Answer::Measure(-std::f64::consts::FRAC_PI_2, Dim::ANGLE, format!(" (the loads lift it off the floor{loads_text})")));
    }
    let px = forces.iter().map(|(r, f)| r.x * f.z - (r.z - floor) * f.x).sum::<f64>() / fz;
    let py = forces.iter().map(|(r, f)| r.y * f.z - (r.z - floor) * f.y).sum::<f64>() / fz;
    let h = (com.z - floor).max(1e-9);
    let n = hull.len();
    let mut least = (f64::INFINITY, (0.0, 0.0));
    for k in 0..n {
        let (a, b) = (hull[k], hull[(k + 1) % n]);
        let (ex, ey) = (b.0 - a.0, b.1 - a.1);
        let len = (ex * ex + ey * ey).sqrt();
        if len < 1e-9 {
            continue;
        }
        let d = (ex * (py - a.1) - ey * (px - a.0)) / len;
        let ang = d.datan2(h);
        if ang < least.0 {
            least = (ang, ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0));
        }
    }
    let posed = if values.is_empty() { String::new() } else { format!(" posed {}", values.iter().map(|(k, v)| format!("{k}={}", trim(*v))).collect::<Vec<_>>().join(", ")) };
    let parts: Vec<String> = group.iter().map(|&k| format!("`{}`", cx.ev.parts[k].name)).collect();
    let what = if least.0 < 0.0 { "falls over: its centre of pressure is past the edge" } else { "tips over the edge" };
    Ok(Answer::Measure(
        least.0,
        Dim::ANGLE,
        format!(
            " for {}{posed}{rocked}{loads_text}: centre of mass {} ({} total), centre of pressure ({}, {}) on the floor; {what} near x {}, y {} [tier: reduced (statics on the footprint as posed)]",
            parts.join(" + "),
            pt(com),
            show(wsum / ploceus_lang::units::G * 1e-3, Dim::MASS),
            r1(px),
            r1(py),
            trim(least.1.0.round()),
            trim(least.1.1.round())
        ),
    ))
}

/// `water_held(part, pose: "…")`: water left standing on the part as posed.
pub(crate) fn water_held(cx: &Cx, args: &[ploceus_lang::ast::Arg]) -> Res<Answer> {
    let first = positional(args).into_iter().next().ok_or("`water_held` needs a part")?;
    let i = cx.part_arg(first)?;
    if named(args, "case").is_some() {
        return Err("`water_held` takes a `pose:`, not a load case: loads do not move standing water".into());
    }
    let values = match named(args, "pose") {
        Some(e) => pose_values(cx, e)?,
        None => Vec::new(),
    };
    let m = posed_mesh(cx, i, &values).ok_or("the part did not build")?;
    let low = |k: usize| cx.ev.parts[k].body.as_ref().and_then(|b| b.bounds()).map(|b| b.0.z);
    let mine = m.positions.iter().map(|p| p.z).fold(f64::INFINITY, f64::min);
    let on_counter = !(0..cx.ev.parts.len()).any(|k| k != i && !cx.ev.parts[k].fixed && low(k).is_some_and(|z| z < mine - 0.1));
    let pools = crate::checks::water_held_mesh(&m, on_counter);
    let r = super::water::analyse_mesh(&m, on_counter);
    let basins = super::water::describe_posed(cx, i, &r, &pose_of(cx, &cx.ev.parts[i].name, &values));
    let posed = values.iter().map(|(k, v)| format!("{k}={}", trim(*v))).collect::<Vec<_>>().join(", ");
    Ok(Answer::Measure(
        pools.volume,
        Dim::VOLUME,
        format!(" ({} ml) posed {posed}{} [tier: water columns on the posed part]", trim((pools.volume / 100.0).round() / 10.0), if basins.is_empty() { String::new() } else { format!(": {}", basins.join("; ")) }),
    ))
}

/// The measures that take a `pose:` (`top(platform.deck, pose: "arm=max")`): read with the
/// parts moved by their joints, closed loops solved.
pub(crate) const POSED: &[&str] = &["top", "bottom", "width", "depth", "height", "gap", "clearance"];

/// A part moved to where `values` put it (none when it does not move).
fn posed_part(cx: &Cx, pm: &crate::PartModel, values: &[(String, f64)]) -> Option<crate::PartModel> {
    let f = pose_of(cx, &pm.name, values);
    if (f.origin.length() < 1e-12) && (f.x - Vec3::X).length() < 1e-12 && (f.y - Vec3::Y).length() < 1e-12 {
        return None;
    }
    let mut out = pm.clone();
    out.body = pm.body.as_ref().map(|b| b.placed(&f));
    Some(out)
}

/// `top(part, pose: "…")` and the other posed measures.
pub(crate) fn posed_measure(cx: &Cx, name: &str, args: &[ploceus_lang::ast::Arg]) -> Res<Answer> {
    let values = pose_values(cx, named(args, "pose").ok_or("no pose")?)?;
    let rest: Vec<ploceus_lang::ast::Arg> = args.iter().filter(|a| a.name.as_ref().is_none_or(|n| n.name != "pose")).cloned().collect();
    let posed = values.iter().map(|(k, v)| format!("{k}={}", trim((v * 100.0).round() / 100.0))).collect::<Vec<_>>().join(", ");
    // Only `pose:` (and `to:` for a clearance) besides the parts.
    if let Some(n) = rest.iter().filter_map(|a| a.name.as_ref()).find(|n| !(name == "clearance" && matches!(n.name.as_str(), "on" | "in" | "to"))) {
        return Err(format!("`{name}` takes the part{} and `pose:`, not `{}:`", if matches!(name, "gap" | "clearance") { "s" } else { "" }, n.name));
    }
    // The digest rounds to 3 figures: give the value closer when that hides a difference.
    let exact = |v: f64| {
        let r = (v * 1000.0).round() / 1000.0;
        if (super::round_sig(v, Dim::LENGTH) - v).abs() > 5e-4 { format!(" ({} mm)", trim(r)) } else { String::new() }
    };
    let (v, how) = match name {
        "gap" => {
            let pos = positional(&rest);
            let (Some(a), Some(b)) = (pos.first(), pos.get(1)) else { return Err("`gap` needs two parts: gap(lid, box, pose: \"…\")".into()) };
            let ((pa, fa), (pb, fb)) = (cx.ev.gap_target(a)?, cx.ev.gap_target(b)?);
            let (qa, qb) = (posed_part(cx, pa, &values), posed_part(cx, pb, &values));
            let (d, _, how) = crate::checks::gap_of(qa.as_ref().unwrap_or(pa), fa.as_deref(), qb.as_ref().unwrap_or(pb), fb.as_deref())?;
            (d, format!("{how},"))
        }
        "clearance" => crate::seat::clearance_with(cx.ev, &rest, &|p| posed_part(cx, p, &values))?,
        _ => {
            let first = positional(&rest).into_iter().next().ok_or_else(|| format!("`{name}` needs a part"))?;
            let (pm, feat) = cx.ev.measure_target(first)?;
            let f = pose_of(cx, &pm.name, &values);
            let turned = (f.x - Vec3::X).length() > 1e-9 || (f.y - Vec3::Y).length() > 1e-9;
            let corners = |lo: Vec3, hi: Vec3| -> (Vec3, Vec3) {
                let mut b = (v3(f64::INFINITY, f64::INFINITY, f64::INFINITY), v3(f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY));
                for k in 0..8 {
                    let p = f.to_world(v3(if k & 1 == 0 { lo.x } else { hi.x }, if k & 2 == 0 { lo.y } else { hi.y }, if k & 4 == 0 { lo.z } else { hi.z }));
                    b = (b.0.min(p), b.1.max(p));
                }
                b
            };
            let (lo, hi) = match feat.as_deref() {
                None => {
                    let b = pm.body.as_ref().ok_or_else(|| format!("`{}` did not build", pm.name))?;
                    b.placed(&f).bounds().ok_or_else(|| format!("`{}` is empty", pm.name))?
                }
                Some(fname) => {
                    let ext = pm.features.iter().find(|r| r.name == fname).ok_or_else(|| format!("`{}` has no feature `{fname}`", pm.name))?.extent;
                    // Turned: the feature's own faces, moved (a turned box's corners overstate it).
                    let faces = turned.then(|| pm.body.as_ref()).flatten().and_then(|b| {
                        let m = ploceus_kernel::tessellate(b, &ploceus_kernel::MeshParams { chord_tol: 0.02, max_angle: 0.25 });
                        let mut bb: Option<(Vec3, Vec3)> = None;
                        for (t, fid) in m.triangles.iter().zip(&m.tri_face) {
                            let face = &b.faces[fid.ix()];
                            if face.tag.feature != fname && !face.merged.iter().any(|x| x.feature == fname) {
                                continue;
                            }
                            for &i in t {
                                let p = f.to_world(m.positions[i as usize]);
                                bb = Some(bb.map_or((p, p), |(l, h)| (l.min(p), h.max(p))));
                            }
                        }
                        bb
                    });
                    match (faces, ext) {
                        (Some(b), _) => b,
                        (None, Some((l, h))) => corners(l, h),
                        (None, None) => return Err(format!("`{}.{fname}` has no measured extent", pm.name)),
                    }
                }
            };
            let d = hi - lo;
            (
                match name {
                    "top" => hi.z,
                    "bottom" => lo.z,
                    "width" => d.x,
                    "depth" => d.y,
                    _ => d.z,
                },
                String::new(),
            )
        }
    };
    Ok(Answer::Measure(v, Dim::LENGTH, format!("{}{how} posed {posed} [tier: joints posed, closed loops solved]", exact(v))))
}
