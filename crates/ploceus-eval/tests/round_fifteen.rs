//! What earlier designs asked for, closed before round 15: conditions of more than one part, what
//! heat meets between two parts and on a surface, and what a bought thing weighs.

use ploceus_eval::{Model, digest, evaluate};

fn built(src: &str) -> (Model, String) {
    let m = evaluate(src);
    let said = digest(&m, src, "t.weave") + &m.notes.iter().map(|n| format!("{n}\n")).collect::<String>();
    assert_eq!(m.errors(), 0, "{said}");
    (m, said)
}

fn number(src: &str, what: &str) -> f64 {
    let (m, said) = built(src);
    let c = m.checks.iter().find(|c| c.text.contains(what)).unwrap_or_else(|| panic!("{said}"));
    let at = c.detail.find(" is ").unwrap_or_else(|| panic!("{}", c.detail)) + 4;
    c.detail[at..].split(' ').next().unwrap().parse().unwrap_or_else(|_| panic!("{}", c.detail))
}

#[test]
fn a_condition_takes_and_and_or() {
    let volume = |cond: &str| built(&format!("param n = 3 in 1..9\npart a material al6061 {{\n  b = box(10, 10, h: if {cond} then 20 else 10)\n}}\n")).0.parts[0].mass_props().unwrap().volume;
    for (cond, holds) in [
        ("n == 3 or n == 5", true),
        ("n == 4 or n == 5", false),
        ("n > 2 and n < 5", true),
        ("n > 2 and n < 3", false),
        // `and` before `or`.
        ("n == 3 or n == 4 and n == 9", true),
        ("(n == 3 or n == 4) and n == 9", false),
        ("(n + 1) * 2 > 7 and (n > 1)", true),
    ] {
        assert!((volume(cond) - if holds { 2000.0 } else { 1000.0 }).abs() < 1e-6, "{cond}");
    }
}

#[test]
fn loops_leave_out_by_more_than_one_test() {
    // Lines, and items of a list.
    let (m, said) = built("part a material al6061 {\n  b = box(100, 20, h: 5)\n  for i in 1..9 if i == 1 or i == 9 or i > 3 and i < 6 {\n    h[i] = cut hole(4) at {x: -50 + 10*i, y: 0} along -z through\n  }\n}\n");
    let holes = |m: &Model, i: usize| m.parts[i].features.iter().filter(|f| f.name.starts_with('h')).count();
    assert_eq!(holes(&m, 0), 4, "{said}");
    let (m, _) = built("part a material al6061 {\n  b = box(100, 20, h: 5)\n  h = cut hole(4) on b.top at [for i in 1..9 if i != 2 and i != 5: [-50 + 10*i, 0]] through\n}\n");
    let gone = 100.0 * 20.0 * 5.0 - m.parts[0].mass_props().unwrap().volume;
    assert!((gone - 7.0 * std::f64::consts::PI * 4.0 * 5.0).abs() < 0.5, "{gone}");
}

/// A chip on a block, with what is between them; both insulated by little: 20 W go through 10 cm2.
fn chip(gap: f64, more: &str) -> String {
    format!(
        "material sinks from al6061 {{ finish: anodised }}\npart sink material sinks {{\n  b = box(60, 60, h: 12)\n}}\npart chip reference material aluminium {{\n  b = box(20, 50, h: 6) at {{x: 0, y: 0, z: {}}}\n}}\n{more}\nambient 25 degC\nheat 20 W in chip\ncheck temperature(chip) <= 500 degC\ncheck temperature(sink) <= 500 degC\n",
        12.0 + gap
    )
}

#[test]
fn heat_meets_what_a_contact_line_says_is_between_two_parts() {
    let apart = |src: &str| number(src, "temperature(chip)") - number(src, "temperature(sink)");
    let (dry, paste, given) = (apart(&chip(0.0, "")), apart(&chip(0.0, "contact paste between chip, sink")), apart(&chip(0.0, "contact 1 K/W between chip and sink")));
    // 1e-4 m2 K/W over 10 cm2 is 0.1 K/W: 2 K at 20 W, and 0.8 K with paste.
    assert!((dry - paste - 1.2).abs() < 0.4, "{dry} {paste}");
    // (Up to 20 K: the hot chip sheds a few of the watts itself.)
    assert!((15.0..19.5).contains(&(given - paste)), "{given} {paste}");
}

#[test]
fn a_film_of_paste_is_what_stands_between_two_parts() {
    let apart = |src: &str| number(src, "temperature(chip)") - number(src, "temperature(sink)");
    let film = |t: f64, k: f64| {
        let part = format!("material goo from g10 {{ conductivity: {k} W/m/K }}\npart paste reference soft material goo {{\n  f = box(20, 50, h: {t}) at {{x: 0, y: 0, z: 12}}\n}}");
        apart(&chip(t, &part))
    };
    // 0.2 mm at 1 W/m/K over 10 cm2: 0.2 K/W, 4 K; half of it at half the thickness.
    let (thick, thin) = (film(0.2, 1.0), film(0.1, 1.0));
    assert!((thick - thin - 2.0).abs() < 0.5, "{thick} {thin}");
    assert!((film(0.2, 0.5) - thick - 4.0).abs() < 0.8, "{thick}");
}

#[test]
fn a_finish_sheds_heat() {
    let at = |lines: &str| number(&format!("material m from al6061 {{ {lines} }}\npart a material m {{\n  b = box(60, 60, h: 12)\n}}\nambient 25 degC\nheat 5 W in a\ncheck temperature(a) <= 500 degC\n"), "temperature(a)");
    let (bare, black, given) = (at("friction: 0.4"), at("finish: anodised"), at("emissivity: 0.85"));
    assert!(bare > black + 10.0, "{bare} {black}");
    assert_eq!(black, given);
    let m = evaluate("material m from al6061 { finish: shiny }\npart a material m {\n  b = box(6, 6, h: 12)\n}\n");
    assert!(m.diags.iter().any(|d| d.message.contains("not a finish") && d.fix.as_ref().unwrap().contains("anodised")), "{:?}", m.diags);
}

#[test]
fn a_bought_thing_weighs_what_the_design_says() {
    let src = "part tv reference weighs 9 kg {\n  b = box(700, 60, h: 400) at {x: 0, y: 0, z: 10}\n}\npart foot material al6061 {\n  b = box(300, 200, h: 10)\n}\ncheck mass(tv) == 9 kg\n";
    let (m, said) = built(src);
    assert!(m.checks.iter().all(|c| c.pass == Some(true)), "{said}");
    let m = evaluate("part tv reference weighs 9 {\n  b = box(7, 6, h: 4)\n}\n");
    assert!(m.diags.iter().any(|d| d.code == "E0108" && d.fix.as_ref().unwrap().contains("weighs 9 kg")), "{:?}", m.diags);
    // A weight may be a name of the design's own.
    let m = evaluate("part tv reference weighs heavy {\n  b = box(7, 6, h: 4)\n}\n");
    assert!(m.diags.iter().any(|d| d.code == "E0206" && d.message.contains("heavy")), "{:?}", m.diags);
}

fn volume(m: &Model, i: usize) -> f64 {
    m.parts[i].mass_props().unwrap().volume
}

/// A round of many waves was measured at 12 places a turn, which with 12 waves are all alike: its
/// ends turned into circles.
#[test]
fn a_loft_of_twelve_waves_keeps_its_waves() {
    let src = |n: u32| {
        format!(
            "let wave(r) = spline([for i in 0..{}: [(r + 4*cos({n}*i*60/{n})) * cos(i*60/{n}), (r + 4*cos({n}*i*60/{n})) * sin(i*60/{n})]])\npart a material PLA {{\n  s = loft(wave(50), wave(60), wave(45), h: 100)\n}}\n",
            n * 6 - 1
        )
    };
    let (twelve, nine) = (built(&src(12)).0, built(&src(9)).0);
    let (a, b) = (volume(&twelve, 0), volume(&nine, 0));
    assert!((a / b - 1.0).abs() < 0.01, "{a} {b}");
}

#[test]
fn a_support_that_did_not_build_is_not_left_out_quietly() {
    let m = evaluate("part a material PLA {\n  b = box(40, 40, h: 20)\n  s = cut hole(4) on b.nowhere through\n}\nfixed a.s\nload 20 N on a.b.top toward -z\ncheck safety_factor(a) >= 2\n");
    let c = &m.checks[0];
    assert!(c.pass.is_none(), "{}", c.detail);
    // A line of the case that does not read stops the case, too.
    let m = evaluate("part a material PLA {\n  b = box(40, 40, h: 20)\n}\nfixed a.b.bottom\nload 20 N on a.b.top toward -z\nload 20 N on a.b.nowhere\ncheck safety_factor(a) >= 2\n");
    let c = &m.checks[0];
    assert!(c.pass.is_none() && c.detail.contains("could not be read"), "{}", c.detail);
}

/// A face level with a neighbour's is one face with it. What is named is what was made, not all of that: it was held or loaded
/// all over, with a word of warning at most.
#[test]
fn what_is_held_of_a_face_shared_with_a_neighbour_is_what_was_named() {
    let src = |held: &str| format!("part spring material PETG {{\n  hub = box(20, 20, h: 5) at {{x: 0, y: 0}}\n  arm = add box(60, 8, h: 5) at {{x: 35}}\n}}\nfixed {held}\nload 5 N on spring.arm.side(+x) toward -z\ncheck safety_factor(spring) >= 0.1\n");
    let of = |held: &str| { let m = built(&src(held)).0; assert!(!m.diags.iter().any(|d| d.code == "W0641")); m.loads[0].supports.iter().map(|s| s.faces.area).sum::<f64>() };
    assert!((of("spring.hub.top") - 400.0).abs() < 0.1);
    // (Of the arm, 5 mm of 60 are in the hub, and its top too.)
    assert!((of("spring.arm.top") - 480.0).abs() < 0.1);
    assert!((of("spring.hub.top, spring.arm.top") - 880.0).abs() < 0.2);
}

#[test]
fn what_is_loaded_of_a_face_shared_with_a_neighbour_is_what_was_named() {
    // A post in a corner with another beside it, level.
    let src = |load: &str, b: &str| format!("part s material s235 {{\n  foot = box(44, 44, h: 10)\n  a = add box(30, 6, h: 30) at {{x: 0, y: -12, z: 10}}\n  b = add {b}\n}}\nfixed s.foot.bottom\n{load}\n");
    let of = |load: &str, b: &str| { let m = built(&src(load, b)).0; assert!(!m.diags.iter().any(|d| d.code == "W0641"), "{load}"); m.loads[0].loads[0].faces.as_ref().unwrap().area };
    let beside = "box(6, 30, h: 30) at {x: -12, y: 0, z: 10}";
    for on in ["load 6 kN on s.a.top toward +z", "load 6 kN on s.b.top toward +z", "pressure 1 MPa on s.a.top", "load 6 kN on s.a.top within x -15..15, y -15..-9 toward +z"] {
        assert!((of(on, beside) - 180.0).abs() < 0.2, "{on}: {}", of(on, beside));
    }
    // (Both, less the 6 by 6 they share.)
    assert!((of("load 6 kN on s.a.top, s.b.top toward +z", beside) - 324.0).abs() < 0.2);
    assert!((of("load 6 kN on s.a.top toward +z", "box(6, 30, h: 28) at {x: -12, y: 0, z: 10}") - 180.0).abs() < 0.1);
    // A pad in the middle of a beam it is level with.
    let beam = "part p material s355 {\n  pad = box(20, 20, h: 10)\n  beam = add box(280, 20, h: 10)\n}\nfixed p.beam.side(-x), p.beam.side(+x)\nload 1000 N on p.pad.top toward -z\n";
    assert!((built(beam).0.loads[0].loads[0].faces.as_ref().unwrap().area - 400.0).abs() < 0.1);
}

#[test]
fn a_param_may_have_a_list_of_values() {
    let m = |v: &str| evaluate(&format!("param belt = {v} in [9, 15]\nparam screw_size = \"M4\" in [\"M4\", \"M5\"]\npart a material PLA {{\n  b = box(belt, 20, h: 10)\n}}\n"));
    // (`1.5 cm in [9, 15]` is 9 and 15 cm.)
    for (v, errors) in [("9 mm", 0), ("15", 0), ("1.5 cm", 1)] {
        assert_eq!(m(v).errors(), errors, "{v}");
    }
    let bad = m("12 mm");
    let d = bad.diags.iter().find(|d| d.code == "E0401").unwrap();
    assert!(d.message.contains("not one of its values: 9 mm, 15 mm"), "{}", d.message);
}

#[test]
fn assembles_takes_a_list_of_parts() {
    let (m, said) = built("part p material PLA {\n  b = box(30, 20, h: 10)\n}\npart q material PLA {\n  b = box(10, 10, h: 10) on p.b.top\n}\npart s material PLA {\n  b = box(10, 10, h: 10) at {x: 40}\n}\ncheck assembles(q, [p, s])\n");
    assert_eq!(m.checks[0].pass, Some(true), "{said}");
}

#[test]
fn a_leftover_unit_is_not_compared_with_a_plain_number() {
    let m = evaluate("param f = 20\nlet zz = 60 mm3\npart p material PLA {\n  b = box(4, 4, h: 2)\n}\nrequire f / zz <= 20\nrequire f / zz >= 0\nrequire 5 N <= 20\n");
    let pass: Vec<_> = m.checks.iter().map(|c| c.pass).collect();
    assert_eq!(pass, [None, Some(true), Some(true)], "{:?}", m.checks.iter().map(|c| &c.detail).collect::<Vec<_>>());
}

#[test]
fn lines_that_do_not_read_say_what_to_write() {
    let fix = |src: &str| evaluate(src).diags.iter().filter_map(|d| d.fix.clone()).collect::<Vec<_>>().join("\n");
    // On a line of its own, and after another on the same line.
    for nl in ["\n", " "] {
        let f = fix(&format!("part p material PLA {{\n  body = box(40, 40, h: 20){nl}  fillet edges(body.side(+x), body.side(+y)) 5\n}}\n"));
        assert!(f.contains("starts with a name: `soft = fillet"), "{f}");
    }
    let f = fix("param hot = 20\npart p material al6061 {\n  body = box(40, 40, h: 20)\n}\nheat {hot} W in p.body\n");
    assert!(f.contains("`hot W`"), "{f}");
}

/// What stands on a modelled thing stands on that, not on the table.
#[test]
fn a_guide_on_a_stone_does_not_stand_on_the_table() {
    let (m, _) = built("part stone reference {\n  b = box(100, 40, h: 13)\n}\npart guide material PLA {\n  a = box(10, 30, h: 8) at {x: -20, y: 0, z: 13}\n  b = add box(10, 30, h: 8) at {x: 20, y: 0, z: 13}\n  c = add box(50, 30, h: 4) at {x: 0, y: 0, z: 17}\n}\n");
    let n = m.notes.iter().map(|n| n.to_string()).find(|n| n.contains("stands on")).unwrap();
    assert!(n.contains("stands on `stone`"), "{n}");
}

/// A pin loose in its hole: the hole's flat mesh facets once clamped it, and the weld was said to
/// pass on a thousand times the load.
#[test]
fn a_loose_pin_is_not_clamped_by_its_hole() {
    let (m, said) = built("part plate material s355 made: machined {\n  bar = box(100, 8, h: 60) at {x: 0, y: -4, z: 0}\n}\npart rod material s355 made: machined {\n  bar = cylinder(d: 12, h: 150) at {x: 0, y: -8, z: 30} along -y\n}\npart shelf material oak grain: x {\n  board = box(100, 140, h: 32) at {x: 0, y: -80, z: 14}\n  bore = cut cylinder(d: 12.5, h: 160) at {x: 0, y: 0, z: 30} along -y\n}\nweld rod to plate fillet 5 mm\nfixed plate.bar.side(+y)\nload 200 N on shelf.board.top toward -z\ncheck weld_safety(rod) >= 1.5\n");
    let c = &m.checks[0];
    let passed: f64 = c.detail.split("passes on ").nth(1).and_then(|t| t.split(' ').next()).and_then(|t| t.parse().ok()).unwrap_or_else(|| panic!("{said}"));
    assert!((150.0..260.0).contains(&passed), "{}", c.detail);
}

/// An air gap holds back heat by its own width, not by that of the grid's cells.
#[test]
fn an_air_gap_counts_at_its_true_width() {
    let apart = |src: &str| number(src, "temperature(chip)") - number(src, "temperature(sink)");
    let cool = |gap: f64| apart(&chip(gap, "").replace("heat 20 W", "heat 2 W"));
    // 2 W through 10 cm2 of still air: 7.7 K for each 0.1 mm (less what the chip sheds itself).
    let (thin, thick) = (cool(0.1), cool(0.3));
    assert!((5.0..8.2).contains(&thin), "{thin}");
    assert!((2.0..3.1).contains(&(thick / thin)), "{thin} {thick}");
}

/// A board with a thin shell on it: the shell's walls, thinner than a cell, make only their share of
/// the heat (they once got that of whole cells, and read 20 °C too hot).
#[test]
fn a_thin_shell_makes_only_its_share_of_the_heat() {
    let hot = |shell: &str| number(&format!("part house material PETG {{\n  b = box(160, 60, h: 60)\n  in = cut box(154, 54, h: 60) at {{x: 0, y: 0, z: 3}}\n}}\npart charger reference {{\n  pcb = box(28, 17.2, h: 1.6) at {{x: 0, y: 0, z: 3}}\n{shell}}}\nambient 25 degC\nheat 0.5 W in charger\ncheck temperature(charger) <= 500 degC\n"), "temperature(charger)");
    let bare = hot("");
    let shelled = hot("  shell = add box(7.3, 9, h: 3.2) at {x: -10, y: 0, z: 4.6}\n  usb = cut port(8.4, 2.6) on shell.side(-x)\n");
    assert!(shelled < bare + 6.0, "{shelled} {bare}");
}
