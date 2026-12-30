//! A check does not pass while it leaves out something the design states.

use ploceus_eval::{CheckReport, evaluate};

fn one(src: &str) -> CheckReport {
    let m = evaluate(src);
    assert_eq!(m.errors(), 0, "{}", m.diags.iter().map(|d| d.render(src, "t.weave")).collect::<String>());
    m.checks.into_iter().next().unwrap()
}

/// The number after `key`.
fn after(s: &str, key: &str) -> f64 {
    let t = s.split(key).nth(1).unwrap_or_else(|| panic!("no `{key}` in {s}")).trim_start();
    t.split(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-')).next().unwrap().trim_end_matches('.').parse().unwrap_or_else(|_| panic!("{s}"))
}

const ARM: &str = "printer { material: PLA, infill: 100 }\npart arm { a = box(60, 12, h: 8) }\nfixed arm.a.side(-x)\n";

#[test]
fn a_warm_room_weakens_what_is_in_it() {
    let cold = one(&format!("{ARM}load 5 N on arm.a.side(+x) toward -z\ncheck safety_factor(arm) >= 1\n"));
    let hot = one(&format!("{ARM}ambient 55 degC\nload 5 N on arm.a.side(+x) toward -z\ncheck safety_factor(arm) >= 1\n"));
    let (a, b) = (after(&cold.detail, "safety_factor(arm) is"), after(&hot.detail, "safety_factor(arm) is"));
    assert!(b < 0.8 * a && hot.detail.contains("keeps"), "{a} cold, {b}: {}", hot.detail);
}

#[test]
fn a_load_that_repeats_or_stays_on_is_not_proven_by_strength_alone() {
    let r = one(&format!("{ARM}load 5 N on arm.a.side(+x) toward -z cycles: 100000\ncheck safety_factor(arm) >= 1\n"));
    assert!(r.pass.is_none() && r.detail.contains("not proven") && r.detail.contains("check fatigue(arm)"), "{}", r.detail);
    let r = one(&format!("{ARM}load 5 N on arm.a.side(+x) toward -z cycles: 100000\ncheck safety_factor(arm) >= 1\ncheck fatigue(arm) >= 1\n"));
    assert_eq!(r.pass, Some(true), "{}", r.detail);
    let r = one(&format!("{ARM}load 5 N on arm.a.side(+x) toward -z for: 1000 h\ncheck safety_factor(arm) >= 1\n"));
    assert!(r.pass.is_none() && r.detail.contains("check creep(arm)"), "{}", r.detail);
}

/// A post on a plate: 10 mm square, pushed 100 N at 30 mm up: 18 MPa at the edge of its foot by hand.
fn post(glue: &str) -> CheckReport {
    one(&format!("part base material s235 {{ p = box(30, 30, h: 6) }}\npart post material s235 {{ r = box(10, 10, h: 30) at {{x: 0, y: 0, z: 6}} }}\n{glue}\nfixed base.p.bottom\nload 100 N on post.r.top toward +y\ncheck assembly_safety(post) >= 1.2\n"))
}

#[test]
fn glue_is_judged_by_its_own_strength() {
    let weak = post("glue post to base 5 MPa");
    assert_eq!(weak.pass, Some(false), "{}", weak.detail);
    let s = 5.0 / after(&weak.detail, "assembly_safety is");
    assert!((17.0..27.0).contains(&s) && weak.detail.contains("the glue between"), "{s} MPa for 18 and up: {}", weak.detail);
    let strong = post("glue post to base 60 MPa");
    assert_eq!(strong.pass, Some(true), "{}", strong.detail);
    let unsaid = post("glue post to base");
    assert!(unsaid.pass.is_none() && unsaid.detail.contains("`glue base to post 15 MPa`"), "{}", unsaid.detail);
}

#[test]
fn what_is_screwed_on_weighs_on_what_rings() {
    let plate = |more: &str| one(&format!("part plate material al6061 {{\n  a = box(120, 40, h: 3)\n  h = cut hole(M4 clearance) on a.bottom at {{x: 45, y: -12}}, {{x: 45, y: 12}} through\n}}\nfixed plate.a.side(-x)\n{more}check natural_frequency(plate) >= 5 Hz\n"));
    let motor = "part motor material steel {\n  m = box(30, 36, h: 40) at {x: 45, y: 0, z: 3}\n  t = cut hole(M4 tap, depth: 12) on m.bottom at {x: 45, y: -12}, {x: 45, y: 12}\n}\nhardware M4x10 socket x2 at plate.h\n";
    let (bare, with) = (plate(""), plate(motor));
    let (a, b) = (after(&bare.detail, "natural_frequency is"), after(&with.detail, "natural_frequency is"));
    assert!(b < 0.3 * a && with.detail.contains("`motor`, screwed to it"), "{a} bare, {b}: {}", with.detail);
    // Held at the same spot, as heavy: the same thing said by hand.
    let g = after(&with.detail, "g with");
    let hand = after(&plate(&format!("load {g} g on plate.a.top height 20 mm within x 30..60\n")).detail, "natural_frequency is");
    assert!((b / hand - 1.0).abs() < 0.05, "{b} for {hand} said by hand");
}

#[test]
fn a_drive_counts_what_rubs() {
    let src = |on: &str| format!("part nut material PETG {{ body = box(30, 30, 10) at {{x: 0, y: 0, z: 40}}\n  h = cut hole(8.4) on body.top at {{x: 0, y: 0}} through }}\npart crank material steel {{ body = cylinder(d: 8, h: 100) }}\nassembly {{\n  crank hinge +z at {{x: 0, y: 0}} continuous\n  nut slide +z follows crank {on}\n}}\nloadcase lift {{ load 100 N on nut.body.top toward -z }}\ncheck drive_torque(crank, case: lift) <= 200 N*mm\n");
    let r = one(&src("steps [[0, 0], [360, 2]]"));
    // 100 N on 2 mm a turn is 32 N·mm; the thread rubs at 4 mm from the middle.
    let (all, bare) = (after(&r.detail, "drive_torque is"), after(&r.detail, "the parts' weight:"));
    assert!((31.0..33.0).contains(&bare) && all > 4.0 * bare && r.pass == Some(false), "{}", r.detail);
}

#[test]
fn a_print_that_gives_no_infill_is_not_solid() {
    let r = one("printer { material: PLA }\npart arm { a = box(60, 20, h: 20) }\nfixed arm.a.side(-x)\nload 5 N on arm.a.side(+x) toward -z\ncheck safety_factor(arm) >= 1\n");
    assert!(r.detail.contains("15% infill, as slicers print"), "{}", r.detail);
}

#[test]
fn a_gear_is_told_of_its_teeth() {
    let gear = |more: &str| one(&format!("part pinion material s355 {{ g = gear(teeth: 20, module: 2, h: 10) }}\n{more}"));
    let r = gear("check gear_safety(pinion.g, torque: 10 N*m) >= 1.5\n");
    // Lewis by hand: 500 N on 10 mm of module 2 at 0.322 is 77.6 MPa, before the corner; a fifth more
    // with the small round taken at its foot.
    let s = after(&r.detail, "its whole 10 mm, puts") / after(&r.detail, "MPa there,");
    assert!((77.0..98.0).contains(&s) && r.pass == Some(true), "{s}: {}", r.detail);
    let often = gear("check gear_safety(pinion, torque: 10 N*m, cycles: 1000000) >= 1.5\n");
    assert!(after(&often.detail, "gear_safety is") <= after(&r.detail, "gear_safety is"), "{}", often.detail);
}

/// The skins of a hollow arm end on the soft inside of the plate it stands on, which gives way long before
/// they do: said so, with what helps. (CalculiX, walls and infill as two materials: the tip goes 2.96 mm.)
#[test]
fn a_sparse_root_says_it_is_the_infill() {
    let of = |infill: u32| {
        evaluate(&format!("printer {{ infill: {infill} }}\npart rail material PETG {{\n  plate = box(60, 6, h: 50) at {{x: 0, y: 0, z: 0}}\n  arm = add box(14, 8, h: 45) on plate.side(+y) at {{x: 0, z: 30}}\n}}\nfixed rail.plate.side(-y)\nload 40 N on rail.arm.top toward -z\ncheck stress(rail) <= 20 MPa\ncheck deflection(rail) <= 9 mm\n"))
    };
    let (sparse, solid) = (of(15), of(100));
    let c = &sparse.checks[0];
    assert!(c.pass == Some(false) && c.detail.contains("in its infill") && c.detail.contains("infill: 50"), "{}", c.detail);
    let moved = sparse.checks[1].detail.split(" is ").nth(1).unwrap().split(' ').next().unwrap().parse::<f64>().unwrap();
    assert!((moved / 2.96 - 1.0).abs() < 0.06, "{}", sparse.checks[1].detail);
    assert!(solid.checks[0].pass == Some(true) && !solid.checks[0].detail.contains("in its infill"), "{}", solid.checks[0].detail);
}

#[test]
fn the_weakest_glue_in_a_row_counts() {
    // 10 MPa goes through each joint; the lower one takes 2.
    let r = one("part base material s235 { p = box(10, 10, h: 6) }\npart mid material s235 { r = box(10, 10, h: 6) at {x: 0, y: 0, z: 6} }\npart top material s235 { r = box(10, 10, h: 6) at {x: 0, y: 0, z: 12} }\nglue mid to base 2 MPa\nglue top to mid 60 MPa\nfixed base.p.bottom\nload 1000 N on top.r.top toward +z\ncheck assembly_safety(top) >= 1.2\n");
    assert!(r.pass == Some(false) && r.detail.contains("the glue between `base` and `mid` gives first"), "{}", r.detail);
}

#[test]
fn a_weld_under_a_load_that_repeats_is_not_proven_by_its_strength() {
    let r = one("part base material s355 { p = box(100, 100, h: 10) }\npart arm material s355 { r = box(10, 60, h: 100) at {x: 0, y: 0, z: 10} }\nweld arm to base fillet 5 mm\nfixed base.p.bottom\nload 2000 N on arm.r.top toward +x cycles: 2000000\ncheck weld_safety(arm) >= 1.5\n");
    assert!(r.pass.is_none() && r.detail.contains("check weld_fatigue(arm, cycles: 2000000)"), "{}", r.detail);
}

#[test]
fn a_limit_of_cold_strength_is_no_pass_in_a_warm_room() {
    let r = one(&format!("{ARM}ambient 55 degC\nload 5 N on arm.a.side(+x) toward -z\ncheck stress(arm) <= arm.material.yield / 1.5\n"));
    assert!(r.pass.is_none() && r.detail.contains("in a cold room"), "{}", r.detail);
    // How high the stress is, no more, is as true there.
    let r = one(&format!("{ARM}ambient 55 degC\nload 5 N on arm.a.side(+x) toward -z\ncheck stress(arm) <= 20 MPa\n"));
    assert_eq!(r.pass, Some(true), "{}", r.detail);
    // A case of its own that only says how warm it is.
    let r = one(&format!("{ARM}loadcase hot {{ ambient 55 degC }}\nloadcase push {{ load 5 N on arm.a.side(+x) toward -z }}\ncheck safety_factor(arm) >= 1\n"));
    assert!(r.detail.contains("keeps"), "{}", r.detail);
}

#[test]
fn metal_gives_sooner_in_the_heat() {
    let at = |m: &str, t: &str| one(&format!("part arm material {m} {{ a = box(60, 12, h: 8) }}\nfixed arm.a.side(-x)\nambient {t} degC\nload 100 N on arm.a.side(+x) toward -z\ncheck safety_factor(arm) >= 1.5\n"));
    let (cold, hot) = (at("s355", "20"), at("s355", "600"));
    let by = after(&hot.detail, "safety_factor(arm) is") / after(&cold.detail, "safety_factor(arm) is");
    assert!((by - 0.3).abs() < 0.01, "{by}: {}", hot.detail);
    let r = at("al6061", "200");
    assert!(r.pass.is_none() && r.detail.contains("not known here"), "{}", r.detail);
}

#[test]
fn a_screw_is_as_strong_as_what_it_is_made_of() {
    let of = |w: &str| evaluate(&format!("part plate material s235 {{ p = box(40, 40, h: 10)\n h = cut hole(M4 tap) on p.top through }}\npart lid material s235 {{ l = box(40, 40, h: 4) at {{x: 0, y: 0, z: 10}}\n h = cut hole(M4 clearance) on l.top through }}\nhardware M4x12 {w} socket x1 at lid.h\ncheck pullout(lid.h) >= 1000 N\n")).checks.remove(0);
    assert_eq!(of("steel").pass, Some(true));
    // 45 MPa over the 8.8 mm² its thread leaves.
    let r = of("nylon");
    assert!(r.pass == Some(false) && r.detail.contains("395 N"), "{}", r.detail);
    let r = of("oak");
    assert!(r.pass.is_none() && r.detail.contains("not proven"), "{}", r.detail);
}

#[test]
fn a_long_bar_across_a_strip_is_slow_to_turn() {
    // The strip's twist (J G / L, 84 kN mm per radian) against the bar's m l² / 12: 26 Hz.
    let r = one("part strip material s235 {\n  a = box(100, 20, h: 2)\n  h = cut hole(M3 clearance) on a.bottom at {x: 40, y: -5}, {x: 40, y: 5} through\n}\npart bar material s235 {\n  m = box(10, 300, h: 10) at {x: 40, y: 0, z: 2}\n  t = cut hole(M3 tap, depth: 6) on m.bottom at {x: 40, y: -5}, {x: 40, y: 5}\n}\nhardware M3x6 socket x2 at strip.h\nfixed strip.a.side(-x)\ncheck natural_frequency(strip) >= 31 Hz\n");
    let hz = after(&r.detail, "natural_frequency is");
    assert!((25.0..28.0).contains(&hz), "{hz}: {}", r.detail);
}

#[test]
fn a_slide_pushed_off_its_middle_jams() {
    // 20 N at 130 mm off a guide of 30: 173 N on either end of it, and 0.3 of that rubs.
    let r = one("part rail material PETG { body = box(200, 20, 10) }\npart sled material PETG { body = box(30, 150, 10) at {x: 0, y: 65, z: 10} }\nassembly {\n  sled slide +x range [0, 80]\n}\nloadcase push { load 20 N at {x: 15, y: 130, z: 15} on sled toward -x }\ncheck drive_torque(sled, case: push) <= 30 N\n");
    let n = after(&r.detail, "drive_torque is");
    assert!((n - 72.0).abs() < 2.0, "{n}: {}", r.detail);
}

#[test]
fn a_worm_loses_most_of_what_drives_it() {
    let r = one("let m = 1.5\nlet worm_d = 16\nlet teeth = 36\nlet lead = atan(m / worm_d)\nlet apart = worm_d/2 + m*teeth/2\npart screw material steel {\n  thread = worm(module: m, d: worm_d, l: 28) at {x: -14, y: -apart, z: 6} along +x\n}\npart wheel material POM {\n  g = gear(teeth: teeth, module: m * cos(lead), h: 12, helix: lead, backlash: 0.2) spin 3.06\n}\nassembly {\n  screw hinge +x at {x: 0, y: -apart, z: 6} continuous\n  wheel gear screw\n}\nloadcase lift { torque 2 N*m on wheel.g.top around +z }\ncheck drive_torque(screw, case: lift) <= 120 N*mm\n");
    // tan(lead + friction) / tan(lead) times what it takes with nothing rubbing.
    let mu = after(&r.detail, "the worm's thread at") / 20f64.to_radians().cos();
    let t: f64 = 1.5 / 16.0;
    let want = 2000.0 / 36.0 * (t.atan() + mu.atan()).tan() / t;
    let n = after(&r.detail, "drive_torque is");
    assert!((n / want - 1.0).abs() < 0.02, "{n} against {want}: {}", r.detail);
}
