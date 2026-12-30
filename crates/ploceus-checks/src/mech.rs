//! Gears, springs and joints as built ([`ploceus_parts::mech`]): what the build found out about
//! them, and whether they mesh.

pub use ploceus_parts::mech::*;
use crate::reads::Fp;
use crate::value::Value;
use ploceus_kernel::gearing;
use ploceus_lang::diag::Span;
use std::sync::Arc;
use crate::{Ev, Model, PartModel};
use ploceus_geom::math::Math;
use ploceus_geom::{Frame, Vec2, Vec3, v2, v3};
use ploceus_kernel::Body;
use ploceus_lang::Diag;
use ploceus_lang::units::trim;
use std::f64::consts::{PI, TAU};

/// The way the layers of `pm` stack: the side the printing puts down (as modelled, written, or
/// picked by `print: auto`).
pub fn print_up(pm: &PartModel, model: &Model) -> Vec3 {
    side_up(&crate::printing::side_for(pm, &model.loads, None).0)
}

/// The build direction of a part that lies on its `side` (`-z` as modelled).
pub fn side_up(side: &str) -> Vec3 {
    let sign = if side.starts_with('+') { 1.0 } else { -1.0 };
    let axis = match side.trim_start_matches(['+', '-']) {
        "x" => Vec3::X,
        "y" => Vec3::Y,
        _ => Vec3::Z,
    };
    -(axis * sign)
}

pub fn note_gear(pm: &PartModel, r: &MechRec, g: &GearSpec) -> String {
    let path = format!("{}.{}", pm.name, r.feature);
    match g.kind {
        GearKind::Rack => format!("gears: `{path}` rack, {} teeth of module {} ({} mm pitch), pressure {} deg, {} mm long: its pitch line runs along its x through the point it is placed at, the teeth toward its +y, {} mm out of the face; a gear meshes with its axis out of the same face, its pitch radius from that line", g.teeth, trim(g.m), t2(PI * g.m), t1(g.alpha.to_degrees()), t2(g.teeth as f64 * PI * g.m), trim(g.h)),
        GearKind::Worm => format!(
            "gears: `{path}` worm, axial module {}, {} start{} {} hand, pitch d {}, tip d {}, root d {}, lead {} mm, lead angle {} deg: a wheel for it is `gear(teeth: N, module: {}, h: …, helix: {} deg)` with its axis square to the worm's, {} mm + half the wheel's pitch diameter away",
            trim(g.m), g.starts, if g.starts == 1 { "" } else { "s" }, if g.back < 0.0 { "left" } else { "right" }, t2(g.d), t2(g.d + 2.0 * g.m), t2(g.d - 2.5 * g.m), t2(g.starts as f64 * PI * g.m), t2(g.lead_angle().to_degrees()), t4(g.m * g.lead_angle().dcos()), t2(g.lead_angle().to_degrees() * if g.back < 0.0 { -1.0 } else { 1.0 }), t2(g.d / 2.0)
        ),
        _ => {
            let (mt, _) = g.transverse();
            let extra = match g.kind {
                GearKind::Helical => format!(", helix {} deg {} hand (transverse module {}), axial overlap {}", t1(g.helix.abs().to_degrees()), if g.helix > 0.0 { "right" } else { "left" }, t2(mt), t2(g.h * g.helix.dtan().abs() / (PI * g.m))),
                GearKind::Bevel => format!(", pitch cone {} deg, face {}, apex {} mm up its axis (both gears' apexes must meet)", t1(g.cone.to_degrees()), t1(g.h), t2(g.rp() / g.cone.dtan())),
                GearKind::Ring => format!(", outside d {}; a pinion inside runs on centres m(z_ring − z_pinion)/2", t1(g.rim)),
                _ => String::new(),
            };
            let undercut = undercut_teeth(g);
            format!(
                "gears: `{path}` {} {} teeth, module {}, pressure {} deg: pitch d {}, tip d {}, root d {}, base d {}{extra}{}",
                g.name(), g.teeth, trim(g.m), t1(g.alpha.to_degrees()), t2(2.0 * g.rp()), t2(2.0 * g.ra()), t2(2.0 * g.rf()), t2(2.0 * g.rb()),
                if g.kind != GearKind::Ring && (g.teeth as f64) < undercut { format!("; under {} teeth the cutter would undercut the roots (as modelled the flanks run straight in below the base circle)", trim(undercut.ceil())) } else { String::new() }
            )
        }
    }
}

/// Fewest teeth without undercut (virtual teeth for helical and bevel gears).
pub fn undercut_teeth(g: &GearSpec) -> f64 {
    let base = 2.0 / g.alpha.dsin().powi(2);
    match g.kind {
        GearKind::Helical => base * g.helix.dcos().powi(3),
        GearKind::Bevel => base * g.cone.dcos(),
        _ => base,
    }
}

pub fn spring_facts(pm: &PartModel, r: &MechRec, sp: &SpringSpec, out: &mut Vec<crate::Note>, diags: &mut Vec<Diag>) {
    let path = format!("{}.{}", pm.name, r.feature);
    // (A bought spring's rate is its maker's; of no material said, it is not the printer's plastic.)
    if pm.given && pm.material.is_none() {
        return;
    }
    let Some(mat) = material(pm) else { return };
    let e = mat.e_xy;
    let g_mod = mat.g_xy();
    let eps = mat.strain_repeated;
    let sigma_ok = e * eps;
    let tau_ok = sigma_ok / 3f64.sqrt();
    let matname = mat.name;
    match sp.kind {
        SpringKind::Compression => {
            let (d, w, n) = (sp.d, sp.wire, sp.turns);
            let k = g_mod * w.powi(4) / (8.0 * d.powi(3) * n);
            let c = d / w;
            let wahl = (4.0 * c - 1.0) / (4.0 * c - 4.0) + 0.615 / c;
            let pitch = (sp.l - 1.5 * w) / n;
            let to_solid = n * (pitch - w);
            // τ = K 8 F D / (π d³), F = k δ.
            let per_mm = wahl * 8.0 * k * d / (PI * w.powi(3));
            let safe = tau_ok / per_mm;
            out.push(crate::Note::new("N0651", format!(
                "springs: `{path}` compression spring in {matname}: rate {} N/mm, {} mm of travel to solid, safe to {} mm ({} N) at {}% strain repeated; spring index {} (wire {} on coils {} across), assumes round wire, G = E/2(1+ν), Wahl factor {}",
                t2(k), t2(to_solid), t2(safe.min(to_solid)), t2(k * safe.min(to_solid)), t1(eps * 100.0), t1(c), trim(w), trim(d), t2(wahl)
            )));
            if let Some(tr) = sp.travel {
                let solid_hit = tr > to_solid + 1e-9;
                if solid_hit || tr > safe + 1e-9 {
                    // More turns spread the stress; a longer spring keeps the coils apart.
                    let need_n = (n * tr / safe * 1.05).ceil().max(n + 1.0);
                    let need_l = (1.5 * w + need_n * (w + clearance()) + tr) * 1.02;
                    let need_l = (need_l * 2.0).ceil() / 2.0;
                    diags.push(
                        Diag::warning(
                            "W0680",
                            if solid_hit {
                                format!("`{path}` must move {} mm but goes solid after {} mm", trim(tr), t2(to_solid))
                            } else {
                                format!("`{path}` moving {} mm overstresses it: {matname} takes {} mm of this spring before it sets", trim(tr), t2(safe))
                            },
                            r.span,
                        )
                        .path(path.clone())
                        .fix(format!("`spring(d: {}, wire: {}, turns: {}, l: {}, travel: {})`", trim(d), trim(w), trim(need_n), trim(need_l), trim(tr))),
                    );
                }
            }
        }
        SpringKind::Torsion => {
            let (d, w, n) = (sp.d, sp.wire, sp.turns);
            let k = e * w.powi(4) / (64.0 * d * n);
            let c = d / w;
            let ki = (4.0 * c * c - c - 1.0) / (4.0 * c * (c - 1.0));
            let per_rad = ki * 32.0 * k / (PI * w.powi(3));
            let safe = sigma_ok / per_rad;
            out.push(crate::Note::new("N0651", format!(
                "springs: `{path}` torsion spring in {matname}: {} N·mm per degree, safe to {} deg ({} N·mm) at {}% strain repeated; legs {} long, assumes round wire and stiff legs",
                t2(k * PI / 180.0), t1(safe.to_degrees()), t1(k * safe), t1(eps * 100.0), trim(sp.leg)
            )));
            if let Some(a) = sp.travel
                && a > safe + 1e-9
            {
                let need_n = (n * a / safe * 1.05).ceil();
                diags.push(
                    Diag::warning("W0680", format!("`{path}` wound {} deg overstresses it: {matname} takes {} deg of this spring", t1(a.to_degrees()), t1(safe.to_degrees())), r.span)
                        .path(path.clone())
                        .fix(format!("`torsion_spring(d: {}, wire: {}, turns: {}, leg: {}, angle: {})`", trim(d), trim(w), trim(need_n), trim(sp.leg), t1(a.to_degrees()))),
                );
            }
        }
        SpringKind::Flat => {
            let pts = flat_points(sp);
            let i = sp.h * sp.t.powi(3) / 12.0;
            let ei = e * i;
            let pull = v2(1.0, 0.0);
            let dx = ploceus_sim::reduced::planar_path_deflection(&pts, ei, pull).x;
            let k = 1.0 / dx;
            let end = *pts.last().unwrap();
            let arm = pts.iter().map(|p| (end.y - p.y).abs()).fold(0.0, f64::max);
            // Strain at the worst bend for 1 mm of pull.
            let per_mm = k * arm * (sp.t / 2.0) / ei;
            let safe = eps / per_mm;
            out.push(crate::Note::new("N0651", format!(
                "springs: `{path}` flat spring in {matname}: rate {} N/mm pulled end to end along x, safe to {} mm ({} N) at {}% strain repeated (beam model of its centre line, bending only; printed flat, bending in the layers)",
                t2(k), t2(safe), t2(k * safe), t1(eps * 100.0)
            )));
            if let Some(tr) = sp.travel
                && tr > safe + 1e-9
            {
                // Strain per mm goes as 1/legs at a fixed leg length: more legs, same pitch room.
                let need = ((sp.legs as f64) * tr / safe * 1.1).ceil() as usize;
                let need_l = r1(need as f64 * sp.l / sp.legs as f64);
                diags.push(
                    Diag::warning("W0680", format!("`{path}` stretched {} mm overstresses it: {matname} takes {} mm of this spring", trim(tr), t2(safe)), r.span)
                        .path(path.clone())
                        .fix(format!("`flat_spring(l: {}, w: {}, t: {}, h: {}, legs: {need}, travel: {})`", trim(need_l), trim(sp.w), trim(sp.t), trim(sp.h), trim(tr))),
                );
            }
        }
    }
}

/// A flat spring's centre line as points, from its first end to its last.
pub fn flat_points(sp: &SpringSpec) -> Vec<Vec2> {
    let mut pts: Vec<Vec2> = Vec::new();
    for p in flat_centre(sp) {
        let seg: Vec<Vec2> = match p {
            Piece::Line(a, b) => (0..=8).map(|k| a + (b - a) * (k as f64 / 8.0)).collect(),
            Piece::Arc { c, r, a0, sweep } => ploceus_sim::reduced::arc_points(c, r, a0, a0 + sweep, 24),
        };
        for q in seg {
            if pts.last().is_none_or(|l: &Vec2| l.distance(q) > 1e-9) {
                pts.push(q);
            }
        }
    }
    pts
}

/// Notes and warnings for every mechanism in the design.
pub fn facts(ev: &mut Ev, model: &mut Model) {
    let mut together = Vec::new();
    let mut notes: Vec<crate::Note> = Vec::new();
    let mut diags: Vec<Diag> = Vec::new();
    for pm in &ev.parts {
        // Spur gears made by `gear(…)`, read from their lines.
        for f in &pm.features {
            if let Some(g) = spur_from_summary(&f.summary) {
                let rec = MechRec { feature: f.name.clone(), spec: Arc::new(MechSpec::Gear(g.clone())), cutting: false, frame: Frame::WORLD, span: Span::default() };
                notes.push(crate::Note::new("N0650", note_gear(pm, &rec, &g)));
            }
        }
        let mut seen: Vec<&str> = Vec::new();
        for r in &pm.mechs {
            // One note per feature, not per copy.
            if seen.contains(&r.feature.as_str()) {
                continue;
            }
            seen.push(&r.feature);
            if !pm.features.iter().any(|f| f.name == r.feature && f.status == crate::Status::Ok) {
                continue;
            }
            match r.spec.as_ref() {
                MechSpec::Gear(g) => notes.push(crate::Note::new("N0650", note_gear(pm, r, g))),
                MechSpec::Spring(sp) => spring_facts(pm, r, sp, &mut notes, &mut diags),
                MechSpec::Hinge(hs) => hinge_facts(pm, r, hs, print_up(pm, model), &mut notes, &mut diags),
                MechSpec::Flexure(fs) => flex_facts(pm, r, fs, print_up(pm, model), &mut notes),
                MechSpec::Pin(_) | MechSpec::NutTrap(_) => {}
                MechSpec::Infill(sp) => {
                    if let Some(c) = core_of(pm) {
                        let Some(mat) = material(pm) else { continue };
                        let solid = pm.mass_props().map_or(0.0, |m| m.volume);
                        let printed = solid - c.void_volume;
                        notes.push(crate::Note::new("N0654", format!(
                            "infill: `{}.{}` {} core, cell {}, {} {}, {} skin: {}% of the core is solid; the part is {} cm³ as modelled and {} cm³ printed ({}% lighter), {} g in {}. Exported meshes carry the core; the views show the outside",
                            pm.name, r.feature, if sp.kind == InfillKind::Gyroid { "gyroid" } else { "cubic lattice" }, trim(sp.cell), if sp.kind == InfillKind::Gyroid { "walls" } else { "struts" }, trim(sp.wall), trim(sp.skin),
                            t1(c.solid_fraction * 100.0), t2(solid / 1000.0), t2(printed / 1000.0), t1(c.void_volume / solid.max(1e-9) * 100.0), t1(printed / 1000.0 * mat.density), mat.name
                        )));
                        if c.core_volume <= 0.0 {
                            diags.push(
                                Diag::warning("W0684", format!("`{}.{}` leaves no core: the part is nowhere thicker than twice its {} mm skin", pm.name, r.feature, trim(sp.skin)), r.span)
                                    .path(format!("{}.{}", pm.name, r.feature))
                                    .fix(format!("give a thinner skin (`skin: {}`), or leave the core out", trim(crate::printer::current().sturdy_wall()))),
                            );
                        }
                    }
                }
            }
        }
        pin_facts(ev, pm, &mut together, &mut notes, &mut diags);
        nut_slots_cross(pm, &mut diags);
    }
    ev.diags.extend(diags);
    model.notes.extend(notes);
    model.in_place.extend(together);
}

pub fn hinge_facts(pm: &PartModel, r: &MechRec, hs: &HingeSpec, up: Vec3, out: &mut Vec<crate::Note>, diags: &mut Vec<Diag>) {
    let path = format!("{}.{}", pm.name, r.feature);
    let Some(mat) = material(pm) else { return };
    let (t, l) = (hs.t.unwrap_or(0.4), hs.l.unwrap_or(4.0));
    let frame = mat.printed(up);
    let along = r.frame.x;
    match ploceus_sim::fasteners::living_hinge(&frame, along, t, l, hs.w, hs.fold.to_degrees(), hs.cycles) {
        Ok(h) => {
            out.push(crate::Note::new("N0652", format!(
                "hinges: `{path}` living hinge in {}: strip {} thick and {} across the fold, {} along it; folded {} deg it strains {}% (allowed {}% repeated), {} N·mm holds it folded{}. Assumes the strip bends to an even arc (ε = tθ/2L)",
                mat.name, trim(t), trim(l), trim(hs.w), t1(hs.fold.to_degrees()), t2(h.strain * 100.0), t2(h.allowed_strain * 100.0), t1(h.moment),
                h.fatigue.as_ref().map(|f| format!(", lasts {}", f.cycles_text())).unwrap_or_default()
            )));
            let across = along.dot(up).abs();
            if across > 0.5 {
                diags.push(
                    Diag::warning("W0681", format!("`{path}` bends across the layers (its strip runs {}): printed hinges break along a layer line", crate::part::lean_name(along)), r.span)
                        .path(path.clone())
                        .fix("print the part so the hinge strip lies flat on the bed (the fold line in the layers), or turn the hinge so its strip runs along the bed"),
                );
            }
            if !h.passes {
                let need_l = t * hs.fold / (2.0 * h.allowed_strain) * 1.05;
                diags.push(
                    Diag::warning("W0682", format!("`{path}` does not last: {}", h.fix.clone().unwrap_or_default()), r.span)
                        .path(path.clone())
                        .fix(format!("`living_hinge(w: {}, fold: {}, t: {}, l: {})`", trim(hs.w), t1(hs.fold.to_degrees()), trim(t), t1((need_l.max(l * 1.2) * 10.0).ceil() / 10.0))),
                );
            }
        }
        Err(e) => out.push(crate::Note::new("N0652", format!("hinges: `{path}`: {e}"))),
    }
}

pub fn flex_facts(pm: &PartModel, r: &MechRec, fs: &FlexSpec, up: Vec3, out: &mut Vec<crate::Note>) {
    let path = format!("{}.{}", pm.name, r.feature);
    let Some(mat) = material(pm) else { return };
    let (t, l) = (fs.t.unwrap_or(1.0), fs.l.unwrap_or(10.0));
    let frame = mat.printed(up);
    let e = frame.modulus_along(r.frame.z);
    let ei = e * fs.w * t.powi(3) / 12.0;
    let (k, strain) = if fs.guided { (12.0 * ei / l.powi(3), 3.0 * t * fs.travel / (l * l)) } else { (3.0 * ei / l.powi(3), 1.5 * t * fs.travel / (l * l)) };
    // Large deflection: the pseudo-rigid-body model's force for the same travel.
    let big = if fs.guided {
        // Bisection on the fixed-guided model.
        let (mut lo, mut hi) = (0.0, 10.0 * k * fs.travel + 1.0);
        for _ in 0..80 {
            let mid = 0.5 * (lo + hi);
            if ploceus_sim::fasteners::prbm_fixed_guided(l, ei, mid).tip_y < fs.travel { lo = mid } else { hi = mid }
        }
        Some(0.5 * (lo + hi))
    } else {
        ploceus_sim::fasteners::prbm_force_for(l, ei, fs.travel)
    };
    let allowed = frame.strain_repeated_along(r.frame.z);
    out.push(crate::Note::new("N0653", format!(
        "flexures: `{path}` {} blade in {}: {} thick, {} wide, {} long; stiffness {} N/mm, {} N to move it {} mm{}; strain {}% (allowed {}% repeated)",
        if fs.guided { "guided (parallel)" } else { "cantilever" }, mat.name, trim(t), trim(fs.w), trim(l), t2(k), t2(k * fs.travel), trim(fs.travel),
        big.map(|f| format!(" (large-deflection model {} N)", t2(f))).unwrap_or_default(), t2(strain * 100.0), t2(allowed * 100.0)
    )));
}

/// Side-loaded nut traps whose slot runs through another trap's pocket: the nut loaded for the
/// far one slides past the near one, and the near one has no end to stop against.
pub fn nut_slots_cross(pm: &PartModel, diags: &mut Vec<Diag>) {
    let traps: Vec<(usize, &MechRec, &NutSpec)> = pm
        .mechs
        .iter()
        .filter_map(|r| match r.spec.as_ref() {
            MechSpec::NutTrap(n) if n.side.is_some() => Some((r, n)),
            _ => None,
        })
        .enumerate()
        .map(|(i, (r, n))| (i, r, n))
        .collect();
    for &(i, a, na) in &traps {
        let h = na.nh + na.c;
        let ca = a.frame.origin - a.frame.z * (na.roof + h / 2.0);
        for &(j, b, nb) in &traps {
            if i == j {
                continue;
            }
            let cb = b.frame.origin - b.frame.z * (nb.roof + (nb.nh + nb.c) / 2.0);
            let off = cb - ca;
            let along = off.dot(a.frame.x);
            // Its pocket inside this one's slot: further along the slot, within its width and height.
            if along > 0.5 * na.af && off.dot(a.frame.y).abs() < (na.af + nb.af) / 2.0 && off.dot(a.frame.z).abs() < (h + nb.nh + nb.c) / 2.0 {
                let at = |p: Vec3| format!("({}, {}, {})", t1(p.x), t1(p.y), t1(p.z));
                let name = |r: &MechRec| if r.feature == a.feature && r.feature == b.feature { format!("`{}.{}` at {}", pm.name, r.feature, at(r.frame.origin)) } else { format!("`{}.{}`", pm.name, r.feature) };
                diags.push(
                    Diag::warning("W0686", format!("the side slot of {} runs {} through the pocket of {}: a nut slid in for one slides on past the other, so neither stays put", name(a), crate::part::lean_name(a.frame.x), name(b)), a.span)
                        .path(format!("{}.{}", pm.name, a.feature))
                        .fix(format!("load each nut from the side nearest it: give the traps on the far side their own line with `side_load: {}`, or load these along another direction", crate::part::lean_name(-a.frame.x))),
                );
                return;
            }
        }
    }
}

/// Print-in-place pins: each pin with the bore it turns in, and the gaps that must print open.
pub fn pin_facts(ev: &Ev, pm: &PartModel, together: &mut Vec<(String, String)>, out: &mut Vec<crate::Note>, diags: &mut Vec<Diag>) {
    let printer = crate::printer::current();
    for r in pm.mechs.iter().filter(|r| !r.cutting) {
        let MechSpec::Pin(ps) = r.spec.as_ref() else { continue };
        let path = format!("{}.{}", pm.name, r.feature);
        // The bore: a cut pin joint on another part on the same axis.
        let mut found = None;
        for q in &ev.parts {
            for b in q.mechs.iter().filter(|b| b.cutting) {
                let MechSpec::Pin(bs) = b.spec.as_ref() else { continue };
                let off = b.frame.origin - r.frame.origin;
                let perp = (off - r.frame.z * off.dot(r.frame.z)).length();
                if perp < 0.3 && b.frame.z.dot(r.frame.z).abs() > 0.999 {
                    found = Some((q, b, bs));
                }
            }
        }
        let Some((q, b, bs)) = found else {
            diags.push(
                Diag::warning("W0683", format!("`{path}` has no bore to turn in: no `cut pin_joint` on another part on its axis"), r.span)
                    .path(path.clone())
                    .fix(format!("cut the bore in the part that turns on it, at the same place: `cut pin_joint(d: {}, l: {}) on <its face facing this one>`", trim(ps.d), trim(ps.l))),
            );
            continue;
        };
        let radial = (bs.d / 2.0 + bs.c) - ps.d / 2.0;
        // The turning part's thickness along the pin, from the pin's foot.
        // Probed just outside the bore (along the axis itself is the empty bore).
        let probe = r.frame.origin + r.frame.x * (bs.d / 2.0 + bs.c + 0.4) - r.frame.z * 0.01;
        let thick = q.body.as_ref().map(|qb| spans(qb, probe, r.frame.z)).unwrap_or_default();
        let z_head = ps.l + 2.0 * ps.c;
        let (lo, hi) = thick.iter().filter(|(a, _)| *a < z_head + ps.lip + 1.0).fold((f64::INFINITY, 0.0f64), |(l, h), (a, z)| (l.min(*a), h.max(*z)));
        let mut faults = Vec::new();
        if radial < printer.clearance - 1e-9 {
            faults.push(format!("the bore is only {} mm wider than the pin all round (the printer needs {})", t2(radial), trim(printer.clearance)));
        }
        if lo.is_finite() {
            let below = lo - 0.01;
            let above = z_head - (hi - 0.01);
            if below < printer.clearance - 1e-6 {
                faults.push(format!("`{}` sits {} mm above `{}` at the pin, under the {} mm clearance", q.name, t2(below.max(0.0)), pm.name, trim(printer.clearance)));
            }
            if above < printer.clearance - 1e-6 {
                faults.push(format!("`{}` is {} mm thick at the pin, so the pin's head is {} mm above it (under the {} mm clearance)", q.name, t2(hi - lo), t2(above), trim(printer.clearance)));
            }
        }
        if faults.is_empty() {
            let vertical = r.frame.z.z.abs() > 0.99;
            together.push((pm.name.clone(), q.name.clone()));
            out.push(crate::Note::new("N0302", format!(
                "print in place: pin `{path}` turns in `{}.{}`: {} mm clearance round it and {} mm above and below `{}`; the head's underside slopes 45 degrees{}",
                q.name, b.feature, t2(radial), trim(ps.c), q.name,
                if vertical {
                    format!(", but with the pin's axis up `{}` lies {} mm over `{}` round the pin, a flat gap that fuses as it prints: print the pair side by side with the pin along the bed, or open that gap to 1 mm or more", q.name, trim(ps.c), pm.name)
                } else {
                    format!("; the pin lies along the bed, so print the pair side by side as modelled (the gaps between them stand upright); the bore's roof bridges {} mm over the pin: if it sags onto it, raise `clearance:` in the printer block", t1(bs.d + 2.0 * bs.c))
                }
            )));
        } else {
            diags.push(
                Diag::warning("W0683", format!("`{path}` in `{}.{}` fuses as it prints: {}", q.name, b.feature, faults.join("; ")), r.span)
                    .path(path.clone())
                    .fix(format!("make `l` the turning part's thickness at the pin, on the pin and its bore: `pin_joint(d: {}, l: {})` on both lines, and leave `{}` {} mm clear of `{}`", trim(ps.d), t2(if lo.is_finite() { hi - lo } else { ps.l }), q.name, trim(printer.clearance), pm.name)),
            );
        }
    }
}

/// How far the second of two gears is turned from sitting in the first's gaps, where
/// `check meshes` says a tooth meets a tooth (degrees to turn it).
/// A turn in tooth pitches: exactly half of one is the same either way, so said one way.
pub fn half_up(r: f64) -> f64 {
    if r < -0.499 { r + 1.0 } else { r }
}

pub fn phase_off(ev: &Ev, a: (usize, &str), b: (usize, &str)) -> Option<f64> {
    let (ok, why) = check_meshes(ev, a, b).ok()?;
    if ok || !why.contains("meets a tooth of") {
        return None;
    }
    why.split("(`spin ").nth(1)?.split('`').next()?.parse().ok()
}

/// `check meshes(a.g, b.g)`: the two gears named.
pub fn check_meshes_args(ev: &Ev, args: &[ploceus_lang::ast::Arg]) -> Result<(bool, String), String> {
    let pos: Vec<&ploceus_lang::ast::Arg> = args.iter().filter(|a| a.name.is_none()).collect();
    if pos.len() != 2 {
        return Err("`meshes` takes two gears: `meshes(a.gear, b.gear)`".into());
    }
    let mut got = Vec::new();
    for a in pos {
        match ev.eval(&a.value, None, false) {
            Ok(Value::Feature(crate::value::PartRef::Other(i), f)) | Ok(Value::Faces(crate::value::PartRef::Other(i), f, _)) => got.push((i, f)),
            Ok(v) => return Err(format!("`meshes` takes gears like `a.gear`, got {}", v.describe())),
            Err(_) => return Err("one of the gears did not build".into()),
        }
    }
    check_meshes(ev, (got[0].0, &got[0].1), (got[1].0, &got[1].1))
}

/// Whether two gears run together, and why not.
pub fn check_meshes(ev: &Ev, a: (usize, &str), b: (usize, &str)) -> Result<(bool, String), String> {
    let (g1, f1, p1) = gear_at(ev, a.0, a.1).ok_or_else(|| format!("`{}` is not a gear (gear, helical gear, bevel_gear, rack, worm or ring_gear)", a.1))?;
    let (g2, f2, p2) = gear_at(ev, b.0, b.1).ok_or_else(|| format!("`{}` is not a gear (gear, helical gear, bevel_gear, rack, worm or ring_gear)", b.1))?;
    use GearKind::*;
    // Order: a worm, rack or ring second.
    let swap = matches!(g1.kind, Worm | Rack | Ring) && !matches!(g2.kind, Worm | Rack | Ring);
    // Asked by a check, by the joints, by each of them that has gears: once for the same two.
    let bodies = [a.0, b.0].map(|i| ev.parts[i].body.is_some().then(|| ev.parts.body(i)));
    let key = || {
        let mut h = Fp::new("gears mesh");
        h.int((a.0 == b.0) as usize).str(a.1).str(b.1);
        for ((g, f, path), body) in [(&g1, &f1, &p1), (&g2, &f2, &p2)].into_iter().zip(bodies) {
            h.debug(g).of(f).str(path).key(body.unwrap_or_default());
        }
        h.end()
    };
    crate::cache::memo(key, || {
        let (one, two) = ((g1.clone(), f1, p1.clone()), (g2.clone(), f2, p2.clone()));
        let (one, two) = if swap { (two, one) } else { (one, two) };
        gears_mesh(ev, a, b, one, two, swap)
    })
}

/// [`check_meshes`] of two gears, each with its frame and its name; `swap`: the first is `b`'s.
pub fn gears_mesh(ev: &Ev, a: (usize, &str), b: (usize, &str), (g1, f1, p1): (GearSpec, Frame, String), (g2, f2, p2): (GearSpec, Frame, String), swap: bool) -> Result<(bool, String), String> {
    use GearKind::*;
    let mut bad: Vec<String> = Vec::new();
    let mut facts: Vec<String> = Vec::new();
    let par = f1.z.dot(f2.z).abs();
    let tol = 0.02 * g1.m.max(g2.m) + 0.01;
    // Whether the teeth's phase was worked out exactly (else it is found on the meshes).
    let mut analytic = false;
    match (&g1.kind, &g2.kind) {
        (Spur | Helical, Spur | Helical) | (Spur | Helical, Ring) => {
            let internal = g2.kind == Ring;
            if (g1.m - g2.m).abs() > 1e-6 {
                bad.push(format!("modules differ ({} and {}): give both `module: {}`", trim(g1.m), trim(g2.m), trim(g1.m)));
            }
            if (g1.alpha - g2.alpha).abs() > 1e-6 {
                bad.push(format!("pressure angles differ ({} and {} deg)", t1(g1.alpha.to_degrees()), t1(g2.alpha.to_degrees())));
            }
            let want_helix = if internal { g1.helix } else { -g1.helix };
            if (g2.helix - want_helix).abs() > 1e-6 {
                bad.push(if internal {
                    format!("a pinion inside a ring turns the same hand: give `{p2}` `helix: {} deg`", t1(want_helix.to_degrees()))
                } else {
                    format!("helical gears on parallel shafts have opposite hands and the same angle: give `{p2}` `helix: {} deg`", t1(want_helix.to_degrees()))
                });
            }
            if par < 0.9998 {
                bad.push(format!("their axes are {} deg apart; these gears run on parallel shafts", t1(par.clamp(-1.0, 1.0).dacos().to_degrees())));
            }
            let off = f2.origin - f1.origin;
            let a_got = (off - f1.z * off.dot(f1.z)).length();
            let a0 = if internal { g2.rp() - g1.rp() } else { g1.rp() + g2.rp() };
            let (mt, at) = g1.transverse();
            // How much looser than standard: further apart outside, closer together in a ring
            // (a pinion moved toward the ring's axis draws back from the ring's teeth).
            let loose = if internal { a0 - a_got } else { a_got - a0 };
            let (nearer, further) = if internal { ("further from the ring's axis", "closer to the ring's axis") } else { ("closer", "more") };
            if loose < -tol {
                bad.push(format!("their axes are {} mm apart, {} mm {nearer} than the {} mm they mesh at: the teeth jam", t2(a_got), t2(-loose), t2(a0)));
            } else if loose > 0.25 * g1.m {
                bad.push(format!("their axes are {} mm apart, {} mm {further} than the {} mm they mesh at: the teeth barely touch", t2(a_got), t2(loose), t2(a0)));
            }
            // Faces must overlap along the axis.
            let z1: (f64, f64) = (0.0, g1.h);
            let s = off.dot(f1.z) * f1.z.dot(f2.z).signum();
            let z2 = if f1.z.dot(f2.z) > 0.0 { (off.dot(f1.z), off.dot(f1.z) + g2.h) } else { (off.dot(f1.z) - g2.h, off.dot(f1.z)) };
            let _ = s;
            let overlap = z1.1.min(z2.1) - z1.0.max(z2.0);
            if overlap < 0.5 * g1.h.min(g2.h) {
                bad.push(format!("their faces overlap {} mm along the axis (of {} and {})", t2(overlap.max(0.0)), t2(g1.h), t2(g2.h)));
            }
            if bad.is_empty() || loose >= -tol {
                let e = gearing::contact_ratio(g1.ra(), g1.rb(), g2.ra(), g2.rb(), a_got.max(1e-9), at, mt, internal);
                let backlash = 2.0 * loose.max(0.0) * at.dtan() + g1.backlash + g2.backlash;
                facts.push(format!("centre distance {} mm (standard {}), contact ratio {}{}, backlash about {} mm{}, ratio {}:{}", t2(a_got), t2(a0), t2(e), if g1.helix != 0.0 { format!(" plus {} from the helix", t2(g1.h.min(g2.h) * g1.helix.dtan().abs() / (PI * g1.m))) } else { String::new() }, t2(backlash),
                    // Printed teeth are a little fat and rough: they want some play.
                    if backlash < 0.1 { " (printed teeth run freer with 0.1 to 0.2 mm: `backlash: 0.15` on one of the two gears thins its teeth that much)".to_string() } else { String::new() },
                    g2.teeth, g1.teeth));
                if e < 1.2 && g1.helix == 0.0 {
                    bad.push(format!("the contact ratio is {}: under 1.2 the teeth hand over roughly or not at all", t2(e)));
                }
            }
            // Tooth into space: rolling keeps f1 + f2 (outside) or f1 − f2 (in a ring) fixed,
            // where f is how far round from a tooth the mesh point is, in pitches.
            let flat = f1.z.dot(f2.z) > 0.9998 && (off.dot(f1.z).abs() < 1e-6 || (g1.helix == 0.0 && g2.helix == 0.0));
            if flat && (a_got - a0).abs() <= tol {
                analytic = true;
                let e2 = f1.z.cross(f1.x);
                let ang = |v: Vec3| v.dot(e2).datan2(v.dot(f1.x));
                let frac = |x: f64| x - x.floor();
                let th2 = ang(f2.x);
                let (z1, z2) = (g1.teeth as f64, g2.teeth as f64);
                let (phi1, phi2) = if internal { (ang(-off), ang(-off)) } else { (ang(off), ang(-off)) };
                let fa = frac(z1 * phi1 / (2.0 * PI));
                let fb = frac(z2 * (phi2 - th2) / (2.0 * PI));
                let r = if internal { frac(fa - fb + 0.5) - 0.5 } else { frac(fa + fb - 0.5 + 0.5) - 0.5 };
                if r.abs() > 0.05 {
                    // Turning the second by δ moves fb by −z2 δ / 2π.
                    let delta = half_up(if internal { -r } else { r }) * 360.0 / z2;
                    bad.push(format!("a tooth of `{p1}` meets a tooth of `{p2}` where they mesh: turn `{p2}` {} deg about its axis (`spin {}` on its line, added to any spin it has)", t2(delta), t2(delta)));
                }
            }
            if internal && g2.teeth < g1.teeth + 12 {
                bad.push(format!("a ring of {} teeth round a {}-tooth pinion: under 12 teeth apart their tips foul", g2.teeth, g1.teeth));
            }
        }
        (Spur, Rack) => {
            if (g1.m - g2.m).abs() > 1e-6 {
                bad.push(format!("modules differ ({} and {}): give both `module: {}`", trim(g1.m), trim(g2.m), trim(g1.m)));
            }
            if par < 0.9998 {
                bad.push("the gear's axis must run the way the rack's teeth are extruded (square to its face)".into());
            }
            // Distance from the gear's axis to the rack's pitch line (its frame's x axis).
            let off = f1.origin - f2.origin;
            let across = off.dot(f2.y);
            let want = g1.rp();
            // Tooth into space: the gear's tooth toward the rack where the rack has a gap.
            // Rolling keeps fa − fr fixed (fa: round from a gear tooth, fr: along from a
            // rack tooth, in pitches).
            if f1.z.dot(f2.z) > 0.9998 && (across - want).abs() <= tol {
                let e2 = f1.z.cross(f1.x);
                let ang = |v: Vec3| v.dot(e2).datan2(v.dot(f1.x));
                let frac = |x: f64| x - x.floor();
                let z1 = g1.teeth as f64;
                let p = PI * g2.m;
                let x0 = -(g2.teeth as f64) * p / 2.0;
                let fa = frac(z1 * ang(-f2.y) / TAU);
                let fr = frac((off.dot(f2.x) - x0) / p - 0.5);
                let r = frac(fa - fr) - 0.5;
                if r.abs() > 0.05 {
                    let delta = half_up(r) * 360.0 / z1;
                    bad.push(format!("a tooth of `{p1}` meets a tooth of `{p2}` where they mesh: turn `{p1}` {} deg about its axis (`spin {}` on its line, added to any spin it has)", t2(delta), t2(delta)));
                }
                analytic = true;
            }
            if (across - want).abs() > tol {
                bad.push(format!("the gear's axis is {} mm from the rack's pitch line, not its pitch radius {} mm (on the teeth side, +y of the rack)", t2(across), t2(want)));
            } else {
                facts.push(format!("pitch line {} mm from the axis (pitch radius {}), {} mm of travel per turn", t2(across), t2(want), t2(PI * g1.m * g1.teeth as f64)));
            }
        }
        (Bevel, Bevel) => {
            if (g1.m - g2.m).abs() > 1e-6 {
                bad.push(format!("modules differ ({} and {})", trim(g1.m), trim(g2.m)));
            }
            let apex1 = f1.origin + f1.z * (g1.rp() / g1.cone.dtan());
            let apex2 = f2.origin + f2.z * (g2.rp() / g2.cone.dtan());
            let shaft = f1.z.dot(f2.z).clamp(-1.0, 1.0).dacos();
            if (shaft - (g1.cone + g2.cone)).abs() > 0.2f64.to_radians() {
                bad.push(format!("their axes are {} deg apart but their pitch cones add to {} deg", t1(shaft.to_degrees()), t1((g1.cone + g2.cone).to_degrees())));
            }
            let miss = apex1.distance(apex2);
            if miss > tol {
                // Moving the second gear by the apexes' difference puts its apex on the first's.
                let mv = apex1 - apex2;
                let to = f2.origin + mv;
                bad.push(format!(
                    "their pitch cones' apexes are {} mm apart (at ({}, {}, {}) and ({}, {}, {})): move `{p2}` by ({}, {}, {}) mm, to `at {{x: {}, y: {}, z: {}}}` when it is placed with `at`",
                    t2(miss), t1(apex1.x), t1(apex1.y), t1(apex1.z), t1(apex2.x), t1(apex2.y), t1(apex2.z), t2(mv.x), t2(mv.y), t2(mv.z), t2(to.x), t2(to.y), t2(to.z)
                ));
            } else {
                facts.push(format!("apexes meet, shaft angle {} deg, ratio {}:{}", t1(shaft.to_degrees()), g2.teeth, g1.teeth));
            }
        }
        (Spur | Helical, Worm) => {
            let w = &g2;
            let gamma = w.lead_angle();
            let hand = if w.back < 0.0 { -1.0 } else { 1.0 };
            let want_m = w.m * gamma.dcos();
            if (g1.m - want_m).abs() > 2e-4 * w.m || (g1.helix - hand * gamma).abs() > 0.3f64.to_radians() {
                bad.push(format!("a wheel for this worm has normal module {} and helix {} deg (the worm's lead angle, same hand): `gear(teeth: {}, module: {}, h: {}, helix: {} deg)`", t2(want_m), t2(hand * gamma.to_degrees()), g1.teeth, t4(want_m), trim(g1.h), t2(hand * gamma.to_degrees())));
            }
            if par > 0.002 {
                bad.push(format!("the worm's axis must be square to the wheel's (now {} deg)", t1(90.0 - par.clamp(-1.0, 1.0).dacos().to_degrees().min(180.0 - par.dacos().to_degrees()))));
            }
            // Shortest distance between the axes.
            let n = f1.z.cross(f2.z);
            let a_got = if n.length() > 1e-9 { (f2.origin - f1.origin).dot(n.normalized()).abs() } else { 0.0 };
            let a0 = g1.rp() + w.rp();
            if (a_got - a0).abs() > tol {
                bad.push(format!("the axes are {} mm apart; they mesh at {} mm (half the wheel's {} plus half the worm's {})", t2(a_got), t2(a0), t2(2.0 * g1.rp()), t2(w.d)));
            } else {
                facts.push(format!("centre distance {} mm, ratio {}:{}, lead angle {} deg; {}", t2(a_got), g1.teeth, w.starts, t2(gamma.to_degrees()), if gamma < 5f64.to_radians() { "self-locking (the wheel cannot drive the worm)" } else { "the wheel can back-drive the worm" }));
            }
        }
        _ => return Err(format!("`{p1}` ({}) and `{p2}` ({}) do not run together", g1.name(), g2.name())),
    }
    // Placed right, the teeth must still go into spaces: two parts sharing space where they
    // mesh are tooth against tooth.
    if bad.is_empty()
        && !analytic
        && a.0 != b.0
        && let (Some(ba), Some(bb)) = (&ev.parts[a.0].body, &ev.parts[b.0].body)
        && let (Some((alo, ahi)), Some((blo, bhi))) = (ba.bounds(), bb.bounds())
    {
        let (lo, hi) = (alo.max(blo), ahi.min(bhi));
        if lo.x < hi.x && lo.y < hi.y && lo.z < hi.z {
            let mp = ploceus_kernel::MeshParams { chord_tol: 0.01, max_angle: 0.2 };
            let ta = crate::checks::cached_bvh(ba, ev.parts.body(a.0), &mp);
            let tb = crate::checks::cached_bvh(bb, ev.parts.body(b.0), &mp);
            if crate::checks::meshes_may_overlap(&ta, &tb)
                && let Some((v, _, _)) = sampled_overlap(&ta, &tb, lo, hi)
                && v > 0.05
            {
                // Turn the round gear (a rack or worm second is not turned to phase it): try
                // turns through one pitch, on a coarser grid, and keep the one that clears.
                let (ia, fa) = if swap { (b.0, f1) } else { (a.0, f1) };
                let _ = ia;
                let pitch = TAU / g1.teeth.max(1) as f64;
                let steps = 12;
                let mut best = (f64::INFINITY, 0.0);
                let (ma, mb) = if swap { (&tb, &ta) } else { (&ta, &tb) };
                // (What stands still holds the same points at every turn.)
                let held = Held::new(mb, lo, hi, 28);
                let at = |angs: Vec<f64>| -> Vec<(f64, f64)> { ploceus_kernel::par::map(&angs, |&ang| (held.shared(ma, fa, ang), ang)) };
                for (got, ang) in std::iter::once((v, 0.0)).chain(at((1..steps).map(|k| pitch * k as f64 / steps as f64).collect())) {
                    if got < best.0 {
                        best = (got, ang);
                    }
                }
                // Then finer round the best: the middle of the turns that clear.
                let fine = pitch / steps as f64 / 6.0;
                let mut clear: Vec<f64> = Vec::new();
                for (got, ang) in at((-6i32..=6).map(|j| best.1 + fine * j as f64).collect()) {
                    if got < 0.05 {
                        clear.push(ang);
                    }
                    if got < best.0 {
                        best = (got, ang);
                    }
                }
                if !clear.is_empty() {
                    best = (0.0, clear.iter().sum::<f64>() / clear.len() as f64);
                }
                let mut deg = best.1.to_degrees().rem_euclid(pitch.to_degrees());
                if deg > 0.5 * pitch.to_degrees() {
                    deg -= pitch.to_degrees();
                }
                if best.0 < 0.05 {
                    bad.push(format!("tooth meets tooth: the two share about {} mm³ where they mesh; turn `{p1}` {} deg about its axis (`spin {}` on its line, added to any spin it has)", t1(v), t2(deg), t2(deg)));
                } else if let Some(what) = crate::motion::beside_teeth(ev, a, b) {
                    // Turning does not clear it because it is not the teeth that meet.
                    bad.push(format!("they run into each other beside their teeth, about {} mm³ however `{p1}` is turned: {what}; make that smaller or move it back, clear of the other's teeth", t1(v)));
                } else {
                    bad.push(format!("the teeth share about {} mm³ however `{p1}` is turned (at least {} mm³): check the centre distance and the face widths", t1(v), t1(best.0)));
                }
            }
        }
    }
    // The teeth as they are now, after every later feature: turned half a tooth on its own, a
    // gear in mesh runs into the other. One that does not has lost its teeth, or does not reach.
    if bad.is_empty()
        && a.0 != b.0
        && let (Some(ba), Some(bb)) = (&ev.parts[a.0].body, &ev.parts[b.0].body)
    {
        let mp = ploceus_kernel::MeshParams { chord_tol: 0.01, max_angle: 0.2 };
        let bvh = |b: &ploceus_kernel::Body| crate::checks::cached_bvh(b, crate::reads::body_key(b), &mp);
        let (first, second) = if swap { (bb, ba) } else { (ba, bb) };
        let (ta, tb) = (bvh(first), bvh(second));
        let half = TAU / g1.teeth.max(1) as f64 / 2.0;
        let turned = |ang: f64| {
            let (s, c) = ang.dsin_cos();
            let turn = Frame { x: f1.x * c + f1.y * s, y: f1.y * c - f1.x * s, ..f1 };
            // Where a point of the part goes when `f1` turns to `turn`.
            let to = |d: Vec3| turn.x * d.dot(f1.x) + turn.y * d.dot(f1.y) + turn.z * d.dot(f1.z);
            Frame { origin: turn.origin - to(f1.origin), x: to(Vec3::X), y: to(Vec3::Y), z: to(Vec3::Z) }
        };
        if ![half, half / 2.0, -half / 2.0].iter().any(|&k| crate::checks::meshes_may_overlap_posed(&ta, &turned(k), &tb, &Frame::WORLD)) {
            bad.push(format!("they are placed right, but in the finished parts the teeth do not reach each other: `{p1}` turns half a tooth without touching `{p2}`; look for a later cut or `intersect` that takes the teeth off one of them"));
        }
    }
    let pass = bad.is_empty();
    let mut d = if pass { format!("`{p1}` meshes with `{p2}`: ") } else { format!("`{p1}` does not mesh with `{p2}`: ") };
    d += &bad.into_iter().chain(facts).collect::<Vec<_>>().join("; ");
    Ok((pass, d))
}

/// The space two meshed solids share, sampled on a grid over the box `lo..hi` where both
/// are: its volume (mm³) and the box of the samples inside both. `None` when no sample is.
pub fn sampled_overlap(ta: &crate::checks::Bvh, tb: &crate::checks::Bvh, lo: Vec3, hi: Vec3) -> Option<(f64, Vec3, Vec3)> {
    sampled_overlap_where(ta, tb, lo, hi, 56, |p| p, |p| p)
}

/// The points of an `n`³ grid over a box that are inside a mesh.
pub struct Held {
    pub points: Vec<Vec3>,
    /// The volume each stands for.
    pub each: f64,
}

impl Held {
    pub fn new(t: &crate::checks::Bvh, lo: Vec3, hi: Vec3, n: usize) -> Held {
        let step = (hi - lo) / n as f64;
        let layers: Vec<usize> = (0..n).collect();
        let points = ploceus_kernel::par::map(&layers, |&i| {
            let at = |j: usize, k: usize| lo + v3((i as f64 + 0.5) * step.x, (j as f64 + 0.5) * step.y, (k as f64 + 0.5) * step.z);
            (0..n * n).map(|c| at(c / n, c % n)).filter(|&p| t.holds(p)).collect::<Vec<Vec3>>()
        });
        Held { points: points.concat(), each: step.x * step.y * step.z }
    }
    /// How much a second mesh shares with it, turned by `angle` radians about the z of `about`.
    pub fn shared(&self, t: &crate::checks::Bvh, about: Frame, angle: f64) -> f64 {
        let (s, c) = (-angle).dsin_cos();
        let back = |p: Vec3| {
            let q = about.to_local(p);
            about.to_world(v3(c * q.x - s * q.y, s * q.x + c * q.y, q.z))
        };
        let count = self.points.iter().filter(|&&p| t.holds(back(p))).count();
        // (As few as in `sampled_overlap_where`.)
        if count > 2 { (count as f64 * self.each * 10.0).round() / 10.0 } else { 0.0 }
    }
}

/// As `sampled_overlap` on an `n`³ grid; `back_a` and `back_b` take a point of the box to where
/// it is in each mesh as it was made.
pub fn sampled_overlap_where(ta: &crate::checks::Bvh, tb: &crate::checks::Bvh, lo: Vec3, hi: Vec3, n: usize, back_a: impl Fn(Vec3) -> Vec3 + Sync, back_b: impl Fn(Vec3) -> Vec3 + Sync) -> Option<(f64, Vec3, Vec3)> {
    sampled_in_both(lo, hi, n, |p| tb.holds(back_b(p)) && ta.holds(back_a(p)))
}

/// As `sampled_overlap_where`, of whatever `both` says is in the one and in the other.
pub fn sampled_in_both(lo: Vec3, hi: Vec3, n: usize, both: impl Fn(Vec3) -> bool + Sync) -> Option<(f64, Vec3, Vec3)> {
    let size = hi - lo;
    let step = v3(size.x / n as f64, size.y / n as f64, size.z / n as f64);
    // Layer by layer, the layers shared out: each sample stands alone, and a count and a box
    // come out the same in whatever order they are put together.
    let none = (v3(f64::INFINITY, f64::INFINITY, f64::INFINITY), v3(f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY));
    let layers: Vec<usize> = (0..n).collect();
    let found = ploceus_kernel::par::map(&layers, |&i| {
        let mut count = 0usize;
        let (mut blo, mut bhi) = none;
        for j in 0..n {
            for k in 0..n {
                let p = lo + v3((i as f64 + 0.5) * step.x, (j as f64 + 0.5) * step.y, (k as f64 + 0.5) * step.z);
                if both(p) {
                    count += 1;
                    blo = v3(blo.x.min(p.x), blo.y.min(p.y), blo.z.min(p.z));
                    bhi = v3(bhi.x.max(p.x), bhi.y.max(p.y), bhi.z.max(p.z));
                }
            }
        }
        (count, blo, bhi)
    });
    let mut count = 0usize;
    let (mut blo, mut bhi) = none;
    for (c, l, h) in found {
        count += c;
        blo = v3(blo.x.min(l.x), blo.y.min(l.y), blo.z.min(l.z));
        bhi = v3(bhi.x.max(h.x), bhi.y.max(h.y), bhi.z.max(h.z));
    }
    // A sample or two is the mesh's chord error at teeth in contact, not an overlap.
    let r = |v: Vec3| v3((v.x * 10.0).round() / 10.0, (v.y * 10.0).round() / 10.0, (v.z * 10.0).round() / 10.0);
    (count > 2).then(|| ((count as f64 * step.x * step.y * step.z * 10.0).round() / 10.0, r(blo - step * 0.5), r(bhi + step * 0.5)))
}

/// What two solids share where the kernel cannot work it out: about how much, and where.
pub struct Measured {
    pub volume: f64,
    pub lo: Vec3,
    pub hi: Vec3,
    /// A ring round nothing shared: a screw drawn at its full width in its tapped hole.
    pub ring: bool,
}

/// As [`Measured`], by points of a grid over the box both are in; `None` where they share nothing.
/// Each solid with its mesh and where it stands. The meshes find the points, the solids have the
/// say: by its mesh alone a snug pin is a hair into the wall of its hole.
pub fn measured((a, ta, pa): (&Body, &crate::checks::Bvh, &Frame), (b, tb, pb): (&Body, &crate::checks::Bvh, &Frame)) -> Option<Measured> {
    const N: usize = 48;
    const ASKED: usize = 200;
    let ((alo, ahi), (blo, bhi)) = (a.placed(pa).bounds()?, b.placed(pb).bounds()?);
    let (lo, hi) = (alo.max(blo), ahi.min(bhi));
    if hi.x <= lo.x || hi.y <= lo.y || hi.z <= lo.z {
        return None;
    }
    let step = (hi - lo) / N as f64;
    let layers: Vec<usize> = (0..N).collect();
    let points = ploceus_kernel::par::map(&layers, |&i| {
        let at = |c: usize| lo + v3((i as f64 + 0.5) * step.x, ((c / N) as f64 + 0.5) * step.y, ((c % N) as f64 + 0.5) * step.z);
        (0..N * N).map(at).filter(|&p| ta.holds(pa.to_local(p)) && tb.holds(pb.to_local(p))).collect::<Vec<Vec3>>()
    })
    .concat();
    let asked: Vec<Vec3> = points.iter().copied().step_by(points.len().div_ceil(ASKED).max(1)).collect();
    let inside: Vec<Vec3> = ploceus_kernel::par::map(&asked, |&p| (crate::inside_body(a, pa.to_local(p)) && crate::inside_body(b, pb.to_local(p))).then_some(p)).into_iter().flatten().collect();
    if inside.len() < 3 {
        return None;
    }
    let volume = points.len() as f64 * step.x * step.y * step.z * inside.len() as f64 / asked.len() as f64;
    let of = if inside.len() == asked.len() { &points } else { &inside };
    let (lo, hi) = of.iter().fold((of[0], of[0]), |(l, h), p| (l.min(*p), h.max(*p)));
    let (mid, half) = ((lo + hi) * 0.5, (hi - lo) * 0.5 + step * 0.5);
    let ring = (0..3).any(|k| {
        let (u, v) = ((k + 1) % 3, (k + 2) % 3);
        of.iter().all(|p| ((p[u] - mid[u]) / half[u]).dhypot((p[v] - mid[v]) / half[v]) > 0.6)
    });
    Some(Measured { volume, lo: lo - step * 0.5, hi: hi + step * 0.5, ring })
}

/// Features thin by design: living hinge strips and flexure blades.
pub fn thin_on_purpose(pm: &PartModel) -> Vec<String> {
    pm.mechs.iter().filter(|r| matches!(r.spec.as_ref(), MechSpec::Hinge(_) | MechSpec::Flexure(_))).map(|r| r.feature.clone()).collect()
}
