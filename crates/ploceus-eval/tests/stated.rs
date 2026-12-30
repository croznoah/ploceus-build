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
