//! Mechanism components: gears beyond the spur and their meshing check, springs, living
//! hinges, flexures, print-in-place pins, captive nuts and lattice cores.

use ploceus_eval::{Model, digest, evaluate};
use std::f64::consts::PI;
use std::time::Instant;
use ploceus_eval_testmods::timing;

fn volume(m: &Model, part: &str) -> f64 {
    let p = m.parts.iter().find(|p| p.name == part).expect("part");
    ploceus_kernel::mass_props(p.body.as_ref().expect("body")).volume
}
fn shown(m: &Model, src: &str) -> String {
    digest(m, src, "t.weave")
}
fn codes(m: &Model) -> Vec<&str> {
    m.diags.iter().map(|d| d.code).collect()
}
fn note<'a>(m: &'a Model, start: &str) -> &'a str {
    m.notes.iter().find(|n| n.starts_with(start)).map(|s| s.as_str()).unwrap_or_else(|| panic!("no `{start}` note in {:?}", m.notes))
}
fn inside(b: &ploceus_kernel::Body, q: ploceus_geom::Vec3) -> bool {
    let odd = |d: ploceus_geom::Vec3| ploceus_kernel::ray_hits(b, q, d.normalized()).into_iter().filter(|(t, _)| *t > 1e-6).count() % 2 == 1;
    odd(ploceus_geom::v3(0.31, 0.57, 0.76)) && odd(ploceus_geom::v3(-0.62, 0.23, -0.75))
}
fn check<'a>(m: &'a Model, i: usize) -> (Option<bool>, &'a str) {
    (m.checks[i].pass, m.checks[i].detail.as_str())
}

// ------------------------------------------------------------------------------------ gears

/// A helical gear has the volume of its transverse outline times its face width (a screw
/// motion keeps the area of every cross-section), and twists by h tan β / rp.
#[test]
fn helical_gear_keeps_its_section_and_twists() {
    let src = "part a material PLA {\n  g = gear(teeth: 20, module: 2, h: 10, helix: 20 deg)\n}\npart b material PLA {\n  g = gear(teeth: 20, module: 2, h: 10, helix: -20 deg) at {x: 50, y: 0, z: 0}\n}\n";
    let t = Instant::now();
    let m = evaluate(src);
    let ms = t.elapsed().as_millis();
    assert_eq!(m.errors(), 0, "{}", shown(&m, src));
    // The transverse outline: module 2/cos20, pressure atan(tan20/cos20), addendum 2, dedendum 2.5.
    let b = 20f64.to_radians();
    let mt = 2.0 / b.cos();
    let at = (20f64.to_radians().tan() / b.cos()).atan();
    let form = ploceus_kernel::gearing::ToothForm { z: 20.0, m: mt, alpha: at, add: 2.0, ded: 2.5, thin: 0.0 };
    let area = ploceus_kernel::gearing::outline(20, &form).unwrap().outer.signed_area().abs();
    let v = volume(&m, "a");
    assert!((v - area * 10.0).abs() < 1e-4 * v, "{v} vs {}", area * 10.0);
    assert!((volume(&m, "b") - v).abs() < 1e-4 * v);
    let n = note(&m, "gears: `a.g` helical gear 20 teeth");
    assert!(n.contains("pitch d 42.57") && n.contains("right hand"), "{n}");
    assert!(note(&m, "gears: `b.g`").contains("left hand"));
    // The top face is the bottom turned by h tan β / rp about the axis.
    let pm = m.parts.iter().find(|p| p.name == "a").unwrap();
    let body = pm.body.as_ref().unwrap();
    let rp = mt * 10.0;
    let twist = 10.0 * b.tan() / rp;
    // A point on the middle of a tooth tip at the bottom, turned by the twist at the top.
    let ra = rp + 2.0;
    let probe = |z: f64, ang: f64| inside(body, ploceus_geom::v3((ra - 0.3) * ang.cos(), (ra - 0.3) * ang.sin(), z));
    assert!(probe(0.01, 0.0) && probe(9.99, twist) && !probe(9.99, 0.0) || twist.abs() < 0.05, "tooth does not twist by {twist}");
    eprintln!("helical pair built in {ms} ms");
}

/// Rack, ring and bevel volumes from their exact outlines.
#[test]
fn rack_ring_and_bevel_volumes() {
    let src = "part r material PLA {\n  rack1 = rack(teeth: 8, module: 1.5, h: 6)\n}\npart ring material PLA {\n  g = ring_gear(teeth: 48, module: 1, h: 5)\n}\npart bev material PLA {\n  g = bevel_gear(teeth: 20, module: 2, mate: 20, face: 8)\n}\n";
    let m = evaluate(src);
    assert_eq!(m.errors(), 0, "{}", shown(&m, src));
    let a = 20f64.to_radians();
    let rack = ploceus_kernel::gearing::rack_outline(8, 1.5, a, 3.0, 0.0).unwrap().outer.signed_area().abs();
    assert!((volume(&m, "r") - rack * 6.0).abs() < 1e-6 * rack * 6.0, "{} {}", volume(&m, "r"), rack * 6.0);
    let (ring, _) = ploceus_kernel::gearing::ring_outline(48, 1.0, a, 24.0 + 1.25 + 2.5, 0.0).unwrap();
    let ra = ring.outer.signed_area().abs() - ring.holes[0].signed_area().abs();
    assert!((volume(&m, "ring") - ra * 5.0).abs() < 1e-6 * ra * 5.0);
    // A bevel's teeth are ruled through the apex: the volume is the frustum of similar
    // sections, A0 h (1 + k + k²) / 3, with k the scale at the top.
    let pm = m.parts.iter().find(|p| p.name == "bev").unwrap();
    let (lo, hi) = pm.body.as_ref().unwrap().bounds().unwrap();
    let delta = 45f64.to_radians();
    let h = 8.0 * delta.cos();
    assert!(((hi.z - lo.z) - h).abs() < 1e-6, "{}", hi.z - lo.z);
    let apex = 20.0 / delta.tan();
    let k = 1.0 - h / apex;
    let v = volume(&m, "bev");
    // A0 from the solid's own bottom face area.
    let a0 = v * 3.0 / (h * (1.0 + k + k * k));
    assert!(a0 > PI * 19.0 * 19.0 && a0 < PI * 22.5 * 22.5, "{a0}");
    assert!(note(&m, "gears: `bev.g`").contains("pitch cone 45 deg"), "{}", note(&m, "gears: `bev.g`"));
}

/// `check meshes`: a correct pair passes with its contact ratio; wrong spacing, wrong hands
/// and wrong modules fail with the change that fixes them.
#[test]
fn gears_mesh_or_say_why_not() {
    let ok = "part a material PLA {\n  g = gear(teeth: 20, module: 2, h: 8)\n}\npart b material PLA {\n  g = gear(teeth: 40, module: 2, h: 8) at {x: 60, y: 0, z: 0} spin 4.5\n}\ncheck meshes(a.g, b.g)\n";
    let m = evaluate(ok);
    let (p, d) = check(&m, 0);
    assert_eq!(p, Some(true), "{d}");
    assert!(d.contains("contact ratio 1.6") && d.contains("ratio 40:20"), "{d}");
    let bad = ok.replace("x: 60", "x: 59");
    let m = evaluate(&bad);
    let (p, d) = check(&m, 0);
    assert_eq!(p, Some(false), "{d}");
    assert!(d.contains("59 mm apart") && d.contains("60 mm they mesh at"), "{d}");
    // Tooth against tooth: the check says how far to turn one.
    let m = evaluate(&ok.replace(" spin 4.5", ""));
    let (p, d) = check(&m, 0);
    assert_eq!(p, Some(false), "{d}");
    assert!(d.contains("meets a tooth") && d.contains("4.5"), "{d}");
    // Helical gears on parallel shafts need opposite hands.
    let hel = "part a material PLA {\n  g = gear(teeth: 20, module: 2, h: 8, helix: 15 deg)\n}\npart b material PLA {\n  g = gear(teeth: 30, module: 2, h: 8, helix: 15 deg) at {x: 51.76, y: 0, z: 0} spin 6\n}\ncheck meshes(a.g, b.g)\n";
    let m = evaluate(hel);
    let (p, d) = check(&m, 0);
    assert_eq!(p, Some(false), "{d}");
    assert!(d.contains("helix: -15 deg"), "{d}");
    let fixed = hel.replace("h: 8, helix: 15 deg) at", "h: 8, helix: -15 deg) at");
    let m = evaluate(&fixed);
    assert_eq!(check(&m, 0).0, Some(true), "{}", check(&m, 0).1);
    // A pinion inside a ring.
    let ring = "part r material PLA {\n  g = ring_gear(teeth: 60, module: 1, h: 6)\n}\npart p material PLA {\n  g = gear(teeth: 20, module: 1, h: 6) at {x: 20, y: 0, z: 0}\n}\ncheck meshes(p.g, r.g)\n";
    let m = evaluate(ring);
    assert_eq!(m.errors(), 0, "{}", shown(&m, ring));
    assert_eq!(check(&m, 0).0, Some(true), "{}", check(&m, 0).1);
    // A gear on a rack.
    let rack = "part r material PLA {\n  t = rack(teeth: 10, module: 2, h: 8)\n}\npart p material PLA {\n  g = gear(teeth: 15, module: 2, h: 8) at {x: 0, y: 15, z: 0}\n}\ncheck meshes(p.g, r.t)\n";
    let m = evaluate(rack);
    // Tooth on tooth as written: the check finds the turn that clears, and with it the pair meshes.
    let (p, d) = check(&m, 0);
    assert_eq!(p, Some(false), "{d}");
    let spin = d.split("(`spin ").nth(1).unwrap().split('`').next().unwrap().to_string();
    let turned = rack.replace("at {x: 0, y: 15, z: 0}", &format!("at {{x: 0, y: 15, z: 0}} spin {spin}"));
    let m = evaluate(&turned);
    assert_eq!(check(&m, 0).0, Some(true), "{}", check(&m, 0).1);
    assert!(!codes(&m).contains(&"W0520"), "{}", shown(&m, &turned));
    // Different modules.
    let m = evaluate(&ok.replace("teeth: 40, module: 2", "teeth: 40, module: 1.5"));
    assert!(check(&m, 0).1.contains("modules differ"), "{}", check(&m, 0).1);
    // The check has its own code in the digest.
    let m = evaluate(ok);
    assert!(shown(&m, ok).contains("[C0150]"), "{}", shown(&m, ok));
}

/// Bevel pairs mesh when their apexes meet; a worm and its wheel when the wheel has the
/// worm's lead angle and sits on the right centres.
#[test]
fn bevels_and_worms_mesh() {
    // Two 20-tooth bevels at right angles: apexes at 20 mm up each axis.
    let src = "part a material PLA {\n  g = bevel_gear(teeth: 20, module: 2, mate: 20, face: 8)\n}\npart b material PLA {\n  g = bevel_gear(teeth: 20, module: 2, mate: 20, face: 8) at {x: -20, y: 0, z: 20} along +x spin 9\n}\ncheck meshes(a.g, b.g)\n";
    let m = evaluate(src);
    assert_eq!(m.errors(), 0, "{}", shown(&m, src));
    assert_eq!(check(&m, 0).0, Some(true), "{}", check(&m, 0).1);
    assert!(!codes(&m).contains(&"W0520"), "{}", shown(&m, src));
    // Tooth on tooth: the check says to turn one half a tooth.
    let m = evaluate(&src.replace(" spin 9", ""));
    assert_eq!(check(&m, 0).0, Some(false), "{}", check(&m, 0).1);
    assert!(check(&m, 0).1.contains("9 deg about"), "{}", check(&m, 0).1);
    let m = evaluate(&src.replace("x: -20, y: 0, z: 20", "x: -22, y: 0, z: 20"));
    assert_eq!(check(&m, 0).0, Some(false), "{}", check(&m, 0).1);
    assert!(check(&m, 0).1.contains("apexes are 2 mm apart"), "{}", check(&m, 0).1);
    // A worm along x under a 30-tooth wheel; the wheel's numbers come from the worm's note.
    let worm = "part w material PLA {\n  s = worm(module: 1.5, d: 16, l: 30) at {x: -15, y: 0, z: 0} along +x\n}\npart wheel material PLA {\n  g = gear(teeth: 30, module: 1.4935, h: 6, helix: 5.36 deg) at {x: 0, y: -3, z: 30.5} along +y spin -0.3\n}\ncheck meshes(wheel.g, w.s)\n";
    let t = Instant::now();
    let m = evaluate(worm);
    eprintln!("worm pair built in {} ms", t.elapsed().as_millis());
    assert_eq!(m.errors(), 0, "{}", shown(&m, worm));
    let n = note(&m, "gears: `w.s` worm");
    assert!(n.contains("lead angle 5.36 deg") && n.contains("module: 1.493"), "{n}");
    let (p, d) = check(&m, 0);
    assert_eq!(p, Some(true), "{d}");
    assert!(d.contains("back-drive"), "{d}");
    let m = evaluate(&worm.replace("helix: 5.36 deg", "helix: 12 deg"));
    let (p, d) = check(&m, 0);
    assert_eq!(p, Some(false), "{d}");
    assert!(d.contains("helix 5.36 deg"), "{d}");
}

/// Refusals with a fix that builds.
#[test]
fn gear_refusals_have_fixes_that_build() {
    let m = evaluate("part a material PLA {\n  g = bevel_gear(teeth: 20, module: 2, face: 8)\n}\n");
    let d = m.diags.iter().find(|d| d.code == "E0682").expect("E0682");
    let fix = d.fix.clone().unwrap();
    let line = fix.split('`').nth(1).unwrap();
    let m2 = evaluate(&format!("part a material PLA {{\n  g = {line}\n}}\n"));
    assert_eq!(m2.errors(), 0, "{line}: {:?}", m2.diags);
    let m = evaluate("part a material PLA {\n  g = gear(teeth: 20, module: 2, h: 8, helix: 60 deg)\n}\n");
    assert!(codes(&m).contains(&"E0681"), "{:?}", codes(&m));
}

// ---------------------------------------------------------------------------------- springs

/// A compression spring: its rate is G d⁴ / 8 D³ n in its material, and asking for more
/// travel than it takes warns with a spring that does.
#[test]
fn compression_spring_rate_and_travel() {
    let src = "part s material PETG {\n  sp = spring(d: 12, wire: 1.6, turns: 5, l: 24, travel: 4)\n}\n";
    let t = Instant::now();
    let m = evaluate(src);
    eprintln!("spring built in {} ms", t.elapsed().as_millis());
    assert_eq!(m.errors(), 0, "{}", shown(&m, src));
    let pm = m.parts.iter().find(|p| p.name == "s").unwrap();
    let (lo, hi) = pm.body.as_ref().unwrap().bounds().unwrap();
    assert!((hi.z - 24.0).abs() < 1e-6 && lo.z.abs() < 1e-6, "{lo:?} {hi:?}");
    let mat = ploceus_sim::material::lookup("PETG").unwrap();
    let k = mat.g_xy() * 1.6f64.powi(4) / (8.0 * 12f64.powi(3) * 5.0);
    let n = note(&m, "springs: `s.sp` compression spring in PETG");
    assert!(n.contains(&format!("rate {} N/mm", (k * 100.0).round() / 100.0)), "{n} (k {k})");
    // The coil spacing: (24 − 1.5·1.6)/5 − 1.6 = 2.72 per coil, 13.6 to solid.
    assert!(n.contains("13.6 mm of travel to solid"), "{n}");
    // Too much travel: a warning whose fix builds and no longer warns.
    let far = src.replace("travel: 4", "travel: 14");
    let m = evaluate(&far);
    let w = m.diags.iter().find(|d| d.code == "W0680").expect("W0680");
    let fix = w.fix.clone().unwrap();
    let line = fix.trim_matches('`');
    let again = format!("part s material PETG {{\n  sp = {line}\n}}\n");
    let m2 = evaluate(&again);
    assert_eq!(m2.errors(), 0, "{again}\n{}", shown(&m2, &again));
    assert!(!codes(&m2).contains(&"W0680"), "{again}\n{}", shown(&m2, &again));
    // Coils closer than the printer's clearance are refused, with a spring that prints.
    let tight = "part s material PLA {\n  sp = spring(d: 12, wire: 1.6, turns: 12, l: 20)\n}\n";
    let m = evaluate(tight);
    let e = m.diags.iter().find(|d| d.code == "E0686").expect("E0686");
    let line = e.fix.clone().unwrap().split('`').nth(1).unwrap().to_string();
    let m2 = evaluate(&format!("part s material PLA {{\n  sp = {line}\n}}\n"));
    assert_eq!(m2.errors(), 0, "{line}");
}

#[test]
fn torsion_and_flat_springs() {
    let src = "part t material PLA {\n  sp = torsion_spring(d: 10, wire: 1.5, turns: 4, leg: 12, angle: 60)\n}\npart f material PLA {\n  sp = flat_spring(l: 30, w: 14, t: 1.2, h: 6, legs: 6)\n}\n";
    let m = evaluate(src);
    assert_eq!(m.errors(), 0, "{}", shown(&m, src));
    let mat = ploceus_sim::material::lookup("PLA").unwrap();
    let k = mat.e_xy * 1.5f64.powi(4) / (64.0 * 10.0 * 4.0) * PI / 180.0;
    let n = note(&m, "springs: `t.sp` torsion spring");
    assert!(n.contains(&format!("{} N·mm per degree", (k * 100.0).round() / 100.0)), "{n} {k}");
    // Flat spring: the outline is the strip round its centre line, t × length × h.
    let s = 5.0;
    let a = 14.0 - s - 1.2;
    let centre = 6.0 * a + 5.0 * PI * s / 2.0 + 2.0 * s / 2.0;
    let v = volume(&m, "f");
    assert!((v - centre * 1.2 * 6.0).abs() < 1e-6 * v, "{v} vs {}", centre * 1.2 * 6.0);
    // Rate from bending energy: pulled along the line through both ends (both at the bottom
    // for six legs), the moment anywhere is F times the height above that line, so the
    // compliance is ∫ y² ds / EI over the centre line: legs, half-turns and end stubs.
    let n = note(&m, "springs: `f.sp` flat spring");
    let k_rate: f64 = n.split("rate ").nth(1).unwrap().split(' ').next().unwrap().parse().unwrap();
    let (rr, h0) = (s / 2.0, -a / 2.0 - s / 2.0);
    let ei = mat.e_xy * 6.0 * 1.2f64.powi(3) / 12.0;
    let steps = 20000;
    let mut c = 0.0;
    // Legs: y from -a/2 to a/2, height y - h0.
    let leg = (0..steps).map(|k| { let y = -a / 2.0 + a * (k as f64 + 0.5) / steps as f64; (y - h0).powi(2) * a / steps as f64 }).sum::<f64>();
    c += 6.0 * leg;
    // Half-turns: three over the top (centre a/2), two under (centre -a/2).
    let arc = |yc: f64, up: bool| (0..steps).map(|k| { let th = PI * (k as f64 + 0.5) / steps as f64; let y = yc + if up { rr * th.sin() } else { -rr * th.sin() }; (y - h0).powi(2) * PI * rr / steps as f64 }).sum::<f64>();
    c += 3.0 * arc(a / 2.0, true) + 2.0 * arc(-a / 2.0, false);
    // End stubs: from the bottom line up to -a/2.
    let stub = (0..steps).map(|k| { let y = h0 + rr * (k as f64 + 0.5) / steps as f64; (y - h0).powi(2) * rr / steps as f64 }).sum::<f64>();
    c += 2.0 * stub;
    let want = ei / c;
    assert!((k_rate - want).abs() <= 0.01 + 0.02 * want, "{k_rate} vs {want}");
}

// ------------------------------------------------------------------- hinges, flexures, pins

/// A living hinge works out its strip from the printer and its length from the material's
/// repeated strain; one written too short is refused with one that builds.
#[test]
fn living_hinge_sized_by_material() {
    let src = "printer { nozzle: 0.4 mm, layer: 0.2 mm }\npart lid material PETG {\n  plate = box(60, 40, h: 2)\n  hinge = cut living_hinge(w: 40, fold: 180) on plate.top\n}\n";
    let m = evaluate(src);
    assert_eq!(m.errors(), 0, "{}", shown(&m, src));
    let n = note(&m, "hinges: `lid.hinge` living hinge in PETG");
    let mat = ploceus_sim::material::lookup("PETG").unwrap();
    // Printed flat, the strip bends along x, in the layers.
    let need = 0.4 * PI / (2.0 * mat.printed(ploceus_geom::Vec3::Z).strain_repeated_along(ploceus_geom::Vec3::X));
    let l = ((need * 1.1) * 2.0).ceil() / 2.0;
    assert!(n.contains("strip 0.4 thick") && n.contains(&format!("{} across the fold", ploceus_lang::units::trim(l))), "{n}");
    // Groove l × 40 down to 0.4 of the 2 mm plate.
    let v = volume(&m, "lid");
    assert!((v - (60.0 * 40.0 * 2.0 - l * 40.0 * 1.6)).abs() < 1e-6 * v, "{v}");
    assert!(!codes(&m).contains(&"W0682"), "{:?}", codes(&m));
    let short = src.replace("fold: 180)", "fold: 180, l: 2)");
    let m = evaluate(&short);
    let e = m.diags.iter().find(|d| d.code == "E0687").expect("E0687");
    let line = e.fix.clone().unwrap().split('`').nth(1).unwrap().to_string();
    let m2 = evaluate(&src.replace("living_hinge(w: 40, fold: 180)", &line));
    assert_eq!(m2.errors(), 0, "{line}");
}

#[test]
fn flexure_reports_stiffness() {
    let src = "part stage material PETG {\n  base = box(40, 20, h: 4)\n  blade = add flexure(w: 10, travel: 1.5) on base.top bends +x\n}\n";
    // `bends` is an argument, not a clause.
    let src = src.replace(" bends +x\n", "\n").replace("travel: 1.5)", "travel: 1.5, bends: +x)");
    let m = evaluate(&src);
    assert_eq!(m.errors(), 0, "{}", shown(&m, &src));
    let n = note(&m, "flexures: `stage.blade` guided");
    let mat = ploceus_sim::material::lookup("PETG").unwrap();
    // The blade stands up out of the face: it bends across the layers.
    let frame = mat.printed(ploceus_geom::Vec3::Z);
    let need = (3.0 * 0.8 * 1.5 / frame.strain_repeated_along(ploceus_geom::Vec3::Z)).sqrt();
    let l = ((need * 1.1) * 2.0).ceil() / 2.0;
    // Fixed-guided: k = 12 E I / l³, I = w t³ / 12.
    let k = 12.0 * frame.modulus_along(ploceus_geom::Vec3::Z) * 10.0 * 0.8f64.powi(3) / 12.0 / l.powi(3);
    assert!(n.contains(&format!("{} long", ploceus_lang::units::trim(l))) && n.contains(&format!("stiffness {} N/mm", (k * 100.0).round() / 100.0)), "{n} {k}");
    // The blade's thin side faces x.
    let pm = m.parts.iter().find(|p| p.name == "stage").unwrap();
    let (lo, hi) = pm.features.iter().find(|f| f.name == "blade").unwrap().extent.unwrap();
    assert!((hi.x - lo.x - 0.8).abs() < 1e-6 && (hi.y - lo.y - 10.0).abs() < 1e-6, "{lo:?} {hi:?}");
}

/// A pin and its bore print in place: clearance from the printer, and the turning part's
/// thickness checked against the pin's length.
#[test]
fn print_in_place_pin() {
    // A knuckle on its side: the pin out of the block's +x side through the arm's bore, both
    // standing on the bed.
    let src = "part base material PLA {\n  block = box(10, 20, h: 10)\n  pin = add pin_joint(d: 5, l: 4) on block.side(+x) at {z: 5}\n}\npart arm material PLA {\n  bar = box(x: 4, y: 12, z: 10) at {x: 7.3, y: 0, z: 0}\n  bore = cut pin_joint(d: 5, l: 4) on bar.side(-x) at {z: 5}\n}\n";
    let m = evaluate(src);
    assert_eq!(m.errors(), 0, "{}", shown(&m, src));
    let n = note(&m, "print in place: pin `base.pin` turns in `arm.bore`");
    assert!(n.contains("0.3 mm clearance") && n.contains("print the pair side by side as modelled"), "{n}");
    assert!(!codes(&m).contains(&"W0683") && !codes(&m).contains(&"W0577"), "{}", shown(&m, src));
    // The pin's head sits 0.3 mm past the arm and the arm turns on it, so the parts cannot be
    // pulled apart in a straight line: the build says they print together.
    assert!(m.notes.iter().any(|n| n.starts_with("print in place: `arm` and `base` interlock")), "{:?}", m.notes);
    // An arm too thick for the pin fuses against its head.
    let thick = src.replace("x: 4, y: 12", "x: 4.5, y: 12").replace("x: 7.3", "x: 7.55");
    let m = evaluate(&thick);
    let w = m.diags.iter().find(|d| d.code == "W0683").unwrap_or_else(|| panic!("{}", shown(&m, &thick)));
    assert!(w.message.contains("4.5 mm thick"), "{}", w.message);
    assert!(w.fix.as_ref().unwrap().contains("l: 4.5"), "{:?}", w.fix);
    let fixed = thick.replace("l: 4)", "l: 4.5)");
    let m = evaluate(&fixed);
    assert!(!codes(&m).contains(&"W0683") && !codes(&m).contains(&"W0577"), "{}", shown(&m, &fixed));
}

// -------------------------------------------------------------------------------- nut traps

#[test]
fn side_loaded_nut_trap_runs_to_the_edge() {
    let src = "part block material PLA {\n  b = box(30, 20, h: 12)\n  trap = cut nut_trap(M3, side_load: +x, roof: 3) on b.top\n  hole = cut hole(M3 clearance) on b.bottom through\n}\n";
    let m = evaluate(src);
    assert_eq!(m.errors(), 0, "{}", shown(&m, src));
    let pm = m.parts.iter().find(|p| p.name == "block").unwrap();
    let (lo, hi) = pm.features.iter().find(|f| f.name == "trap").unwrap().extent.unwrap();
    // From the far half of the hex out through the +x side, under 3 mm of roof.
    assert!((hi.x - 15.0).abs() < 1e-6, "{lo:?} {hi:?}");
    assert!((hi.z - 9.0).abs() < 1e-6 && (lo.z - (9.0 - 2.7)).abs() < 1e-6, "{lo:?} {hi:?}");
    assert!((hi.y - lo.y - 5.8).abs() < 1e-6, "{lo:?} {hi:?}");
    // A roof with no way in is refused with a fix that builds.
    let m = evaluate("part block material PLA {\n  b = box(30, 20, h: 12)\n  trap = cut nut_trap(M3, roof: 3) on b.top\n}\n");
    let e = m.diags.iter().find(|d| d.code == "E0691").expect("E0691");
    let line = e.fix.clone().unwrap().split('`').nth(1).unwrap().to_string();
    let m2 = evaluate(&format!("part block material PLA {{\n  b = box(30, 20, h: 12)\n  trap = cut {line} on b.top\n}}\n"));
    assert_eq!(m2.errors(), 0, "{line}");
}

// ---------------------------------------------------------------------------------- cores

/// A gyroid core: the volume removed is the core's volume times the pattern's emptiness, the
/// core being the inside deeper than the skin.
#[test]
fn gyroid_core_volume() {
    let src = "part brick material PLA {\n  b = box(40, 40, h: 40)\n  core = cut gyroid(cell: 10, wall: 1, skin: 2)\n}\n";
    let slow = timing::starved();
    let t = Instant::now();
    let m = evaluate(src);
    let ms = t.elapsed().as_millis();
    assert_eq!(m.errors(), 0, "{}", shown(&m, src));
    let pm = m.parts.iter().find(|p| p.name == "brick").unwrap();
    let c = ploceus_eval::infill::core_of(pm).unwrap();
    let want_core = 36.0f64.powi(3);
    assert!((c.core_volume - want_core).abs() < 0.03 * want_core, "{} vs {want_core}", c.core_volume);
    assert!(c.solid_fraction > 0.2 && c.solid_fraction < 0.4, "{}", c.solid_fraction);
    let n = note(&m, "infill: `brick.core` gyroid core");
    assert!(n.contains("64 cm³ as modelled"), "{n}");
    eprintln!("gyroid core build {ms} ms: {n}");
    assert!((ms as f64) < timing::scale(3000.0, slow), "{ms} ms");
}

/// The exported mesh of a cored part: the exact skin with the core's void surface inside,
/// closed (every edge shared by two triangles), and its volume the printed volume.
#[test]
fn cored_part_exports_a_closed_mesh() {
    let src = "part brick material PLA {\n  b = box(30, 30, h: 30)\n  core = cut lattice(cell: 6, strut: 1.2, skin: 2)\n}\n";
    let m = evaluate(src);
    assert_eq!(m.errors(), 0, "{}", shown(&m, src));
    let pm = m.parts.iter().find(|p| p.name == "brick").unwrap();
    let skin = ploceus_kernel::tessellate(pm.body.as_ref().unwrap(), &ploceus_kernel::MeshParams { chord_tol: 0.005, max_angle: 0.2 });
    let t = Instant::now();
    let mesh = ploceus_eval::infill::with_core(pm, skin.clone(), 2_000_000);
    eprintln!("core meshed in {} ms, {} triangles", t.elapsed().as_millis(), mesh.triangles.len());
    assert!(mesh.triangles.len() > skin.triangles.len() * 10);
    let mut edges = std::collections::HashMap::new();
    for t in &mesh.triangles {
        for k in 0..3 {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            *edges.entry((a.min(b), a.max(b))).or_insert(0i32) += if a < b { 1 } else { -1 };
        }
    }
    // Each edge once each way: closed and consistently oriented.
    assert!(edges.values().all(|&v| v == 0), "{} open or flipped edges", edges.values().filter(|&&v| v != 0).count());
    let c = ploceus_eval::infill::core_of(pm).unwrap();
    let printed = ploceus_eval::infill::mesh_volume(&mesh);
    let want = 27000.0 - c.void_volume;
    assert!((printed - want).abs() < 0.04 * want, "{printed} vs {want}");
    // The core is the inside 2 mm in from the skin: 26³.
    assert!((c.core_volume - 26f64.powi(3)).abs() < 0.03 * 26f64.powi(3), "{}", c.core_volume);
}

// ----------------------------------------------------------------------------- captive nuts

const NUT_SRC: &str = "part base material PLA {\n  b = box(30, 20, h: 12)\n  hole = cut hole(M3 clearance) on b.top through\n  trap = cut nut_trap(M3, side_load: +x, roof: 4) on b.top\n}\npart lid material PLA {\n  plate = box(30, 20, h: 3) on base.b.top\n  screw = cut hole(M3 clearance) on plate.top through\n}\nhardware M3x12 socket x1 at lid.screw nut: base.trap\n";

/// `nut:` matches each screw with the trap on its axis and says where the nut sits; a screw
/// too short to pass through it warns with a length that does.
#[test]
fn screws_into_captive_nuts() {
    let m = evaluate(NUT_SRC);
    assert_eq!(m.errors(), 0, "{}", shown(&m, NUT_SRC));
    assert!(!codes(&m).contains(&"W0685"), "{}", shown(&m, NUT_SRC));
    // Lid top at 15; the nut (2.4 + 0.3) sits under 4 of roof: middle at 8 - 1.35 = 6.65.
    let n = note(&m, "hardware: M3x12 socket screws into captive nuts in `base.trap`");
    assert!(n.contains("8.4 mm below") && n.contains("2.5 mm beyond"), "{n}");
    // Its line says what it holds in: neither hole it goes through is told where it first bites,
    // and the base's hole, screwed from the lid's side, has no driver coming to it.
    assert!(!m.notes.iter().any(|n| n.contains("first bite")), "{:?}", m.notes);
    assert!(!m.notes.iter().any(|n| n.contains("DRIVER BLOCKED")), "{:?}", m.notes);
    let short = NUT_SRC.replace("M3x12", "M3x8");
    let m = evaluate(&short);
    let w = m.diags.iter().find(|d| d.code == "W0685").unwrap_or_else(|| panic!("{}", shown(&m, &short)));
    let fix = w.fix.clone().unwrap();
    assert!(fix.contains("M3x12"), "{fix}");
    // A trap for another size.
    let m = evaluate(&NUT_SRC.replace("nut_trap(M3", "nut_trap(M4"));
    assert!(m.diags.iter().any(|d| d.code == "W0685" && d.message.contains("M4 nut")), "{:?}", codes(&m));
    // A screw with no trap under it.
    let m = evaluate(&NUT_SRC.replace("on b.top\n}", "on b.top at {x: 6, y: 0}\n}"));
    assert!(m.diags.iter().any(|d| d.code == "W0685" && d.message.contains("no nut trap on their axis")), "{:?}", m.diags.iter().map(|d| &d.message).collect::<Vec<_>>());
}

/// A nut in a pocket open toward the screw's head is pulled out by tightening.
#[test]
fn nut_pocket_open_toward_the_head() {
    let src = "part base material PLA {\n  b = box(30, 20, h: 12)\n  hole = cut hole(M3 clearance) on b.top through\n  nut = cut hex(M3 nut) on b.top\n}\npart lid material PLA {\n  plate = box(30, 20, h: 3) on base.b.top\n  screw = cut hole(M3 clearance) on plate.top through\n}\nhardware M3x16 socket x1 at lid.screw nut: base.nut\n";
    let m = evaluate(src);
    assert!(m.diags.iter().any(|d| d.code == "W0584" && d.message.contains("tightening pulls it out")), "{}", shown(&m, src));
    // Opened on the far face, it holds.
    let m = evaluate(&src.replace("nut = cut hex(M3 nut) on b.top", "nut = cut hex(M3 nut) on b.bottom").replace("M3x16", "M3x16"));
    assert!(!m.diags.iter().any(|d| d.code == "W0584" && d.message.contains("tightening")), "{}", shown(&m, src));
}

// ------------------------------------------------------------------------- two-move removal

/// A slider under a lip comes out by sliding to the mouth and lifting: not locked (W0577),
/// and the note says the two moves.
#[test]
fn slides_then_lifts_out() {
    let src = "part base material PLA {\n  b = box(40, 20, h: 10)\n  channel = cut box(x: 30, y: 12, z: 6) at {x: 0, y: 0, z: 2}\n  mouth = cut box(x: 12, y: 12, z: 3) at {x: 7, y: 0, z: 7}\n}\npart slider material PLA {\n  s = box(x: 6, y: 8, z: 4) at {x: -8, y: 0, z: 3}\n}\n";
    let m = evaluate(src);
    assert!(!codes(&m).contains(&"W0577"), "{}", shown(&m, src));
    let n = note(&m, "comes apart: `slider` comes off `base` in two moves");
    // From x -11..-5 it must reach x 1..13: 12 to 18 mm along +x.
    let t: f64 = n.split("toward +x ").nth(1).unwrap().split(' ').next().unwrap().parse().unwrap();
    assert!((12.0..=18.0).contains(&t) && n.contains("then up"), "{n}");
    // With no mouth it is shut in: locked.
    let shut = src.replace("  mouth = cut box(x: 12, y: 12, z: 3) at {x: 7, y: 0, z: 7}\n", "");
    let m = evaluate(&shut);
    assert!(codes(&m).contains(&"W0577"), "{}", shown(&m, &shut));
}

/// The example builds clean: every component, the meshes check passing, no warnings.
#[test]
fn mechanisms_example_builds_clean() {
    let src = include_str!("../../../examples/mechanisms.weave");
    let m = evaluate(src);
    assert_eq!(m.errors(), 0, "{}", shown(&m, src));
    // No warnings: the meshing gears' bottom outlines are chamfered for the first layer
    // (`chamfer:`, so no elephant foot binds them, W0755) and the return spring is a flat
    // zig-zag that prints with nothing overhanging (a coil's wire needs support, W0751).
    assert_eq!(codes(&m), Vec::<&str>::new(), "{}", shown(&m, src));
    assert_eq!(check(&m, 0).0, Some(true), "{}", check(&m, 0).1);
    for start in ["gears:", "springs:", "hinges:", "infill:", "hardware: M3x12 socket screws into captive nuts"] {
        note(&m, start);
    }
}

// ------------------------------------------------------------- verifier: unseen designs

/// A hinge that would not fit is refused, not cut into nonsense: on a part's side (the groove
/// would hollow the whole part) or wider than the plate across the fold. The fold-less fix builds.
#[test]
fn living_hinge_that_does_not_fit_is_refused() {
    let side = "part lid material PETG {\n  plate = box(60, 40, h: 2)\n  hinge = cut living_hinge(w: 40, fold: 180) on plate.side(+x)\n}\n";
    let m = evaluate(side);
    let e = m.diags.iter().find(|d| d.code == "E0687").unwrap_or_else(|| panic!("{}", shown(&m, side)));
    assert!(e.message.contains("60 mm thick under this face"), "{}", e.message);
    let narrow = "part lid material PETG {\n  plate = box(30, 40, h: 2)\n  hinge = cut living_hinge(w: 40, fold: 180) on plate.top\n}\n";
    let m = evaluate(narrow);
    let e = m.diags.iter().find(|d| d.code == "E0687").unwrap_or_else(|| panic!("{}", shown(&m, narrow)));
    assert!(e.message.contains("runs only 15 mm"), "{}", e.message);
    let fix = e.fix.clone().unwrap();
    assert!(fix.contains("18.5 mm each side"), "{fix}");
    let line = fix.split('`').nth(1).unwrap().to_string();
    let again = narrow.replace("living_hinge(w: 40, fold: 180)", &line);
    let m2 = evaluate(&again);
    assert_eq!(m2.errors(), 0, "{again}\n{}", shown(&m2, &again));
    // What it leaves: plate on both sides of the groove.
    let v = volume(&m2, "lid");
    assert!(v > 30.0 * 40.0 * 0.4 + 100.0, "{v}");
}

/// Captive nuts are bought parts; the screw's note says they hold it; a screw with no trap on
/// its axis leaves no empty note.
#[test]
fn captive_nuts_in_the_bill_and_notes() {
    let m = evaluate(NUT_SRC);
    let bom = note(&m, "bill of materials");
    assert!(bom.contains("M3 nut (captive in `base.trap`)"), "{bom}");
    assert!(m.notes.iter().any(|n| n.starts_with("hardware: 1x M3x12 socket at `lid.screw`") && n.contains("held by the captive nuts in `base.trap`")), "{:?}", m.notes);
    let off = NUT_SRC.replace("on b.top\n}", "on b.top at {x: 6, y: 0}\n}");
    let m = evaluate(&off);
    assert!(!m.notes.iter().any(|n| n.starts_with("hardware: M3x12 socket screws into captive nuts")), "{:?}", m.notes);
    assert!(!note(&m, "bill of materials").contains("nut"), "{:?}", m.notes);
}

/// A roof so deep the pocket breaks out of the far face is refused, with a roof that builds.
#[test]
fn nut_trap_roof_through_the_far_face_is_refused() {
    let deep = NUT_SRC.replace("roof: 4", "roof: 11");
    let m = evaluate(&deep);
    let e = m.diags.iter().find(|d| d.code == "E0691").unwrap_or_else(|| panic!("{}", shown(&m, &deep)));
    assert!(e.message.contains("reaches the far face"), "{}", e.message);
    let line = e.fix.clone().unwrap().split('`').nth(1).unwrap().to_string();
    let fixed = deep.replace("nut_trap(M3, side_load: +x, roof: 11)", &line);
    let m2 = evaluate(&fixed);
    assert_eq!(m2.errors(), 0, "{fixed}\n{}", shown(&m2, &fixed));
    // A trap with no hole under it still runs its slot out to the edge.
    let plain = "part block material PLA {\n  b = box(30, 20, h: 12)\n  trap = cut nut_trap(M3, side_load: -x, roof: 3) on b.top\n}\n";
    let m = evaluate(plain);
    let pm = m.parts.iter().find(|p| p.name == "block").unwrap();
    let (lo, _) = pm.features.iter().find(|f| f.name == "trap").unwrap().extent.unwrap();
    assert!((lo.x + 15.0).abs() < 1e-6, "{lo:?}");
}

/// Traps in a line loaded the same way: one's slot runs through the other's pocket (W0686);
/// loaded from their own sides, no warning.
#[test]
fn nut_slots_through_each_other_warn() {
    let src = "part base material PLA {\n  b = box(60, 40, h: 10)\n  traps = cut nut_trap(M3, side_load: +y, roof: 3) on b.top at [{x: 20, y: -12}, {x: 20, y: 12}]\n}\n";
    let m = evaluate(src);
    assert!(m.diags.iter().any(|d| d.code == "W0686" && d.fix.as_ref().unwrap().contains("side_load: -y")), "{}", shown(&m, src));
    let split = "part base material PLA {\n  b = box(60, 40, h: 10)\n  near = cut nut_trap(M3, side_load: +y, roof: 3) on b.top at {x: 20, y: 12}\n  far = cut nut_trap(M3, side_load: -y, roof: 3) on b.top at {x: 20, y: -12}\n}\n";
    let m = evaluate(split);
    assert!(!codes(&m).contains(&"W0686"), "{}", shown(&m, split));
}

/// Bevel gears off their apex: the fix names the move that puts the apexes together, and with
/// it the pair meshes.
#[test]
fn bevel_apex_fix_builds() {
    let src = "part a material PLA {\n  g = bevel_gear(teeth: 15, module: 2, mate: 30, face: 6) spin 12\n}\npart b material PLA {\n  g = bevel_gear(teeth: 30, module: 2, mate: 15, face: 6) at {x: -30, y: 0, z: 15} along +x\n}\ncheck meshes(a.g, b.g)\n";
    let m = evaluate(src);
    let (p, d) = check(&m, 0);
    assert_eq!(p, Some(false), "{d}");
    let at = d.split("to `at ").nth(1).unwrap().split('`').next().unwrap().to_string();
    let moved = src.replace("at {x: -30, y: 0, z: 15}", &format!("at {at}"));
    let m = evaluate(&moved);
    assert_eq!(check(&m, 0).0, Some(true), "{moved}\n{}", check(&m, 0).1);
}

/// In a ring the pinion jams when it moves away from the ring's axis and loosens toward it
/// (the other way round from an outside pair); a pair with no play says the centres that give
/// printed teeth some, and those centres pass.
#[test]
fn ring_pair_centre_distance_direction() {
    let src = "part r material PLA {\n  g = ring_gear(teeth: 48, module: 1, h: 6)\n}\npart p material PLA {\n  g = gear(teeth: 12, module: 1, h: 6) at {x: 0, y: Y, z: 0}\n}\ncheck meshes(p.g, r.g)\n";
    let m = evaluate(&src.replace("Y", "18.2"));
    let (p, d) = check(&m, 0);
    assert_eq!(p, Some(false), "{d}");
    assert!(d.contains("the teeth jam"), "{d}");
    let m = evaluate(&src.replace("Y", "17.8"));
    let (p, d) = check(&m, 0);
    assert_eq!(p, Some(true), "{d}");
    assert!(d.contains("backlash about 0.15 mm"), "{d}");
    assert!(!codes(&m).contains(&"W0520"));
    let m = evaluate(&src.replace("Y", "18"));
    let (p, d) = check(&m, 0);
    assert_eq!(p, Some(true), "{d}");
    // The play it says to give one of the two.
    assert!(d.contains("`backlash: 0.15`"), "{d}");
    let m = evaluate(&src.replace("Y", "18").replace("teeth: 12, module: 1, h: 6", "teeth: 12, module: 1, h: 6, backlash: 0.15"));
    let (p, d) = check(&m, 0);
    assert_eq!(p, Some(true), "{d}");
    assert!(d.contains("backlash about 0.15 mm"), "{d}");
}
