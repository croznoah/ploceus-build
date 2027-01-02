//! What the designs of round 14 wanted to write and could not, or got a wrong answer for.

use ploceus_eval::{Model, digest, evaluate};

fn read(src: &str) -> (Model, String) {
    let m = evaluate(src);
    let said = digest(&m, src, "t.weave");
    let notes = m.notes.iter().map(|n| format!("{n}\n")).collect::<String>();
    (m, said + &notes)
}

fn built(src: &str) -> (Model, String) {
    let (m, said) = read(src);
    assert_eq!(m.errors(), 0, "{said}");
    (m, said)
}

fn has(m: &Model, code: &str) -> bool {
    m.diags.iter().any(|d| d.code == code)
}

/// A fork, an arm between its cheeks and the bolt through both: 30 mm in all.
fn fork(line: &str, more: &str) -> String {
    format!(
        "part fork material al6061 made: machined {{\n  base = box(40, 40, h: 8)\n  l = add box(6, 30, h: 30) on base.top at {{x: -12, y: 0}}\n  r = add box(6, 30, h: 30) on base.top at {{x: 12, y: 0}}\n  hole = cut hole(M8 clearance) at {{x: -15, y: 0, z: 25}} along +x through\n{more}}}\npart arm material al6061 {{\n  eye = box(17, 24, h: 60) at {{x: 0, y: 0, z: 13}}\n  hole = cut hole(M8 clearance) at {{x: -8.5, y: 0, z: 25}} along +x through\n}}\n{line}\n"
    )
}

#[test]
fn a_nut_and_washers_go_on_the_far_side_of_the_stack() {
    let (m, said) = built(&fork("hardware M8x50 hex bolt x1 at fork.hole nut: lock washer: both", ""));
    assert!(said.contains("held by a lock nut and washer against `fork`, 30 mm from the face it goes in at"), "{said}");
    assert!(said.contains("2x M8 washer") && said.contains("M8 lock nut"), "{said}");
    assert!(!has(&m, "W0685") && !has(&m, "W0730"), "{said}");
    // Drawn where they sit: the head out by its washer, the nut past x 15.
    let nut = m.hardware.iter().find(|l| l.words.contains("nut")).expect("the nut is a line of its own");
    assert!((nut.placed[0].1.origin.x - 15.0).abs() < 3.0, "{:?}", nut.placed);
    let bolt = m.hardware.iter().find(|l| l.words.contains("bolt")).unwrap();
    assert!((-17.5..-16.0).contains(&bolt.placed[0].1.origin.x), "{:?}", bolt.placed);
}

#[test]
fn a_bolt_too_short_for_its_nut_names_the_length_that_does() {
    let (m, said) = built(&fork("hardware M8x35 hex bolt x1 at fork.hole nut: lock washer: both", ""));
    let d = m.diags.iter().find(|d| d.code == "W0685").unwrap_or_else(|| panic!("{said}"));
    let better = d.fix.as_deref().unwrap_or("").split('`').nth(1).unwrap_or("").to_string();
    assert!(better.starts_with("hardware M8x45"), "{better}");
    let (m, said) = built(&fork(&better, ""));
    assert!(!has(&m, "W0685"), "{said}");
}

#[test]
fn a_nut_of_no_kind_is_told_the_kinds() {
    let (_, said) = read(&fork("hardware M8x50 hex bolt x1 at fork.hole nut: sticky", ""));
    assert!(said.contains("E0580") && said.contains("`nut: lock`"), "{said}");
    let (_, said) = read(&fork("hardware M8x50 hex bolt x1 at fork.hole nut: M8 locknut", ""));
    assert!(said.contains("`nut: lock`"), "{said}");
    let (_, said) = read(&fork("hardware M8x50 hex bolt x1 at fork.hole nut: lock washer: under", ""));
    assert!(said.contains("E0580") && said.contains("washer: both"), "{said}");
}

#[test]
fn a_clamps_own_thread_holds_its_screw() {
    let jaw = "part clamp material \"Aluminium 6061-T6\" {\n  body = box(40, 30, h: 20)\n  slit = cut box(50, 2, h: 30) at {x: 0, y: 0, z: -5}\n  back = add box(6, 10, h: 20) at {x: -17, y: 0, z: 0}\n  hole = cut hole(M5 clearance, depth: 14) at {x: 10, y: -15, z: 10} along +y\n  tap  = cut hole(M5 tap, depth: 14) at {x: 10, y: 1, z: 10} along +y\n}\nhardware M5x25 socket head screw x1 at clamp.hole\n";
    let (m, said) = built(jaw);
    assert!(said.contains("thread 9 mm into `clamp`"), "{said}");
    assert!(!has(&m, "W0730") && !has(&m, "W0521"), "{said}");
    // With no thread there, it runs into the other jaw.
    let (m, said) = built(&jaw.replace("  tap  = cut hole(M5 tap, depth: 14) at {x: 10, y: 1, z: 10} along +y\n", ""));
    assert!(has(&m, "W0581"), "{said}");
}

#[test]
fn a_set_screw_goes_in_until_it_presses() {
    let hub = "part hub material \"Aluminium 6061-T6\" {\n  ring = cylinder(d: 40, h: 12)\n  bore = cut hole(d: 10.1) on ring.top through\n  tap = cut hole(M5 tap, depth: 16) along -y at {x: 0, y: 20, z: 6}\n}\npart shaft material \"Steel S355\" {\n  rod = cylinder(d: 10, h: 40) at {x: 0, y: 0, z: -10}\n}\n";
    let (m, said) = built(&format!("{hub}hardware M5x10 set screw x1 at hub.tap\n"));
    assert!(said.contains("5 mm down from the face, its tip against `shaft`, 10 mm of thread held"), "{said}");
    assert!((m.hardware[0].placed[0].1.origin.y - 15.0).abs() < 0.05, "{:?}", m.hardware[0].placed);
    let (_, said) = built(&format!("{hub}hardware M5x10 set screw x1 at hub.tap depth: 2\n"));
    assert!(said.contains("2 mm down from the face, its tip 3 mm short of `shaft`"), "{said}");
}

#[test]
fn a_screw_in_its_own_thread_is_no_collision() {
    let with = |tap: &str| format!("part hub material \"Aluminium 6061-T6\" {{\n  b = box(30, 30, h: 20)\n  t = cut hole({tap} tap, depth: 14) on b.top at {{x: 0, y: 0}}\n}}\npart screw bought {{ s = std.set_screw(\"M5\", l: 10) at {{x: 0, y: 0, z: 19}} along +z }}\n");
    let (m, said) = built(&with("M5").replace("along +z", "along -z"));
    assert!(!has(&m, "W0520"), "{said}");
    let (m, said) = built(&with("M4").replace("along +z", "along -z"));
    assert!(has(&m, "W0520"), "{said}");
}

/// A box with a groove round a rounded rectangle, its lid on it.
fn sealed(ring: &str, deep: f64) -> String {
    format!(
        "part body material PETG {{\n  base = rounded_box(90, 70, h: 20, r: 12)\n  groove = cut rounded_box(76, 56, h: {deep}, r: 13) at {{x: 0, y: 0, z: {0}}}\n  island = add rounded_box(68, 48, h: {deep}, r: 9) at {{x: 0, y: 0, z: {0}}}\n}}\npart lid material PETG {{ plate = rounded_box(90, 70, h: 5, r: 12) at {{x: 0, y: 0, z: 20}} }}\nhardware {ring} o ring x1 at body.groove\n",
        20.0 - deep
    )
}

#[test]
fn an_o_ring_follows_its_groove() {
    let (m, said) = built(&sealed("68x3", 2.25));
    assert!(said.contains("in a groove 4 mm wide and 2.25 mm deep that is not round (corners r 9); pressed 25 % of its cord by `lid`"), "{said}");
    assert!(!has(&m, "W0594"), "{said}");
    // It is drawn along the groove, on its floor, not as a round ring through the walls.
    let l = &m.hardware[0];
    let own = evaluate(l.design.as_ref().unwrap());
    let (lo, hi) = own.parts[0].body.as_ref().unwrap().placed(&l.placed[0].1).bounds().unwrap();
    assert!((hi.x - lo.x) < 76.1 && (hi.x - lo.x) > 70.0 && (lo.z - 17.75).abs() < 0.01 && hi.z < 20.01, "{lo:?} {hi:?}");
}

#[test]
fn an_o_ring_that_does_not_seal_is_told() {
    // Too long: the size that fits, which then says nothing.
    let (m, said) = built(&sealed("80x3", 2.25));
    let d = m.diags.iter().find(|d| d.code == "W0594").unwrap_or_else(|| panic!("{said}"));
    let better = d.fix.as_deref().unwrap_or("").split('`').nth(1).unwrap_or("").replace(" o ring", "");
    let (m, said) = built(&sealed(&better, 2.25));
    assert!(!has(&m, "W0594"), "{better}: {said}");
    // A groove as deep as the cord presses nothing.
    let (m, said) = built(&sealed("68x3", 3.0));
    assert!(m.diags.iter().any(|d| d.code == "W0594" && d.message.contains("not pressed")), "{said}");
}

#[test]
fn an_o_ring_leaks_where_a_hole_or_the_end_of_its_lid_is() {
    let on = |more: &str, lid: &str, ring: &str| {
        let (m, _) = built(&format!("part body material al6061 {{\n  b = cylinder(d: 80, h: 15)\n  groove = cut tube(od: 58.5, id: 50.5, h: 2.3) on b.top\n{more}}}\npart lid material al6061 {{\n{lid}}}\nhardware {ring} o ring x1 at body.groove\n"));
        m.diags.iter().filter(|d| d.code == "W0594").map(|d| d.message.clone()).collect::<Vec<_>>().join("\n")
    };
    let whole = "  b = cylinder(d: 80, h: 6) at {x: 0, y: 0, z: 15}\n";
    assert_eq!(on("", whole, "50x3"), "");
    // A screw hole in the middle of the floor, one that takes some of the wall with it, and one clear of the groove.
    for (x, d, leaks) in [(27.0, 2.0, true), (27.0, 4.0, true), (35.0, 4.0, false)] {
        let said = on(&format!("  s = cut cylinder(d: {d}, h: 20) at {{x: {x}, y: 0, z: -2}}\n"), whole, "50x3");
        assert_eq!(said.contains("`s` goes through the floor"), leaks, "{x} {d}: {said}");
        assert_eq!(said.lines().count(), leaks as usize, "{said}");
    }
    // A lid that covers half of it, one with a screw hole over the ring, one that is smaller than the groove.
    assert!(on("", "  b = box(80, 40, h: 6) at {x: 0, y: 20, z: 15}\n", "50x3").contains("not covered all the way round"));
    assert!(on("", &format!("{whole}  s = cut cylinder(d: 3.4, h: 20) at {{x: 0, y: 26.5, z: 10}}\n"), "50x3").contains("not covered all the way round"));
    // All that is wrong with one is said at once.
    let said = on("  s = cut cylinder(d: 2, h: 20) at {x: 27, y: 0, z: -2}\n", "  b = box(80, 40, h: 6) at {x: 0, y: 20, z: 15}\n", "60x3");
    assert!(["goes through the floor", "not covered all the way round", "longer than the way round"].iter().all(|w| said.contains(w)), "{said}");
}

#[test]
fn an_o_ring_off_centre_leaks_on_one_side() {
    let at = |off: f64| {
        let (m, _) = built(&format!("part cyl material al6061 {{ b = tube(od: 80, id: 60, h: 60) }}\npart pis material al6061 {{\n  b = cylinder(d: 59, h: 30) at {{x: {off}, y: 0, z: 10}}\n  groove = cut tube(od: 62, id: 55, h: 4) at {{x: {off}, y: 0, z: 23}}\n}}\nhardware 54x3 o ring x1 at pis.groove\n"));
        m.diags.iter().filter(|d| d.code == "W0594").map(|d| d.message.clone()).collect::<Vec<_>>().join("\n")
    };
    assert_eq!(at(0.0), "");
    assert!(at(0.4).contains("only 3 %"), "{}", at(0.4));
}

#[test]
fn an_o_ring_round_a_shaft_is_judged_against_the_bore() {
    let src = "part shaft material \"Aluminium 6061-T6\" {\n  rod = cylinder(d: 20, h: 60)\n  gland = cut tube(od: 24, id: 17, h: 2.8) at [{x: 0, y: 0, z: 20}, {x: 0, y: 0, z: 40}]\n}\npart sleeve material \"Aluminium 6061-T6\" { bush = tube(od: 30, id: 20.1, h: 50) at {x: 0, y: 0, z: 5} }\nhardware 17x2 o ring x2 at shaft.gland\n";
    let (m, said) = built(src);
    assert!(said.contains("in a groove 2.8 mm wide and 1.5 mm deep; pressed 22 % of its cord by `sleeve`"), "{said}");
    assert!(!has(&m, "W0594"), "{said}");
    let mut at: Vec<f64> = m.hardware[0].placed.iter().map(|p| p.1.origin.z).collect();
    at.sort_by(f64::total_cmp);
    assert!((at[0] - 21.4).abs() < 0.01 && (at[1] - 41.4).abs() < 0.01, "{at:?}");
}

#[test]
fn pounds_inches_and_psi_are_units() {
    let (m, said) = built("design b \"US bracket\"\ndrawing inch\npart b material \"Aluminium 6061-T6\" { p = box(1 ft, 2 inch, h: 1/4 inch) }\nfixed b.p.side(-x)\nload 10 lbf on b.p.side(+x) toward -z\ncheck mass(b) <= 1 lb\ncheck volume(b) >= 98 cm3\n");
    assert!(m.inches, "{said}");
    assert!(m.checks.iter().all(|c| c.pass != Some(false)), "{said}");
    let f = m.loads.iter().flat_map(|c| &c.loads).map(|l| format!("{l:?}")).collect::<String>();
    assert!(f.contains("44.48"), "{f}");
    let (_, said) = read("drawing furlong\npart b material PLA { p = box(1, 2, h: 3) }\n");
    assert!(said.contains("E0621"), "{said}");
    assert!(!built("part b material PLA { p = box(10, 20, h: 3) }\n").0.inches);
}

#[test]
fn a_fraction_of_an_inch_is_one() {
    for (w, mm) in [("3/8 inch", 9.525), ("2 * 3/8 inch", 19.05), ("1 inch + 1/4 inch", 31.75), ("k / 4 inch * 1 inch * 1 inch", 12.7)] {
        let (m, said) = built(&format!("let k = 2\npart b material PLA {{ p = box({w}, 20, h: 5) }}\n"));
        let (lo, hi) = m.parts[0].body.as_ref().unwrap().bounds().unwrap();
        assert!((hi.x - lo.x - mm).abs() < 1e-9, "{w}: {said}");
    }
}

const STRUT: &str = "part s material al6063 {\n  w = polygon([-10,0],[310,0],[310,40],[-10,40], h: 4)\n  f = add box(320, 4, h: 40) at {x: 150, y: 2}\n  a = cut hole(d: 8) on w.top at {x: 0, y: 20} through\n  b = cut hole(d: 8) on w.top at {x: 300, y: 20} through\n}\nfixed s.a\n";

#[test]
fn buckling_judges_the_cases_that_press() {
    let _turn = ploceus_eval::sim::fea::test_turn();
    let src = format!("{STRUT}loadcase push {{ load 500 N on s.b toward -x }}\nloadcase pull {{ load 500 N on s.b toward +x }}\ncheck buckling(s, case: push) >= 3\ncheck buckling(s) >= 3\n");
    let m = evaluate(&src);
    let said = digest(&m, &src, "t.weave");
    assert!(m.checks.iter().all(|c| c.pass == Some(true)), "{said}");
    // The worst case is the one that presses, not "not loaded in compression".
    let lead = |i: usize| m.checks[i].detail.split_once(" is ").map(|x| x.1.split(' ').next().unwrap_or("").trim_end_matches(',').to_string());
    assert_eq!(lead(0), lead(1), "{said}");
}

#[test]
fn steps_that_do_not_go_up_name_the_pair() {
    let src = "part a material PLA { b = cylinder(d: 20, h: 5) }\npart c material PLA { b = cylinder(d: 20, h: 5) at {x: 40} }\nassembly {\n  a hinge +z at {x: 0, y: 0} continuous \"turn\"\n  c hinge +z at {x: 40, y: 0} follows a steps [[0, 0], [15, 10], [15, 20], [360, 0]]\n}\n";
    let (_, said) = read(src);
    assert!(said.contains("E0575") && said.contains("15 is there twice"), "{said}");
}

#[test]
fn a_rod_with_a_slot_in_it_slides_out_of_a_close_bore() {
    // The finger of a lathe steady: 0.01 mm loose all round, machined, on a slant.
    let src = "let a = 210\npart frame material al6082 made: machined {\n  body = box(200, 24, h: 60) at {x: 0, y: 0, z: 20}\n  bore = cut cylinder(d: 10, h: 200) at {x: 60, y: 0, z: 90} along [cos(a), 0, sin(a)]\n}\npart finger material c932 made: machined {\n  rod = cylinder(d: 9.98, h: 60) at {x: 20, y: 0, z: 66.906} along [cos(a), 0, sin(a)]\n  way = cut stroke([5, 58.246], [-12, 48.431], w: 5.5, h: 4, round: true) at {x: 0, y: -1, z: 0} along -y\n}\n";
    let (m, said) = built(src);
    assert!(!has(&m, "W0577"), "{said}");
}

#[test]
fn a_flat_foot_is_the_foot_though_toes_dip_a_hair_below_it() {
    let (_, said) = built("part a material PLA print: -z {\n  body = ellipsoid(90, 76, h: 128) at {x: 0, y: 0, z: 52}\n  toes = add ellipsoid(11, 24, h: 18) at [for i in [-21, -11, 11, 21]: {x: i, y: -26, z: 0}]\n  foot = cut box(400, 300, h: 60) at {x: 0, y: 0, z: -60}\n}\n");
    assert!(!said.contains(" 0 mm² on the bed"), "{said}");
}

#[test]
fn a_limit_that_is_no_temperature_says_how_to_write_one() {
    let _turn = ploceus_eval::sim::fea::test_turn();
    let src = "param drop = 3\npart base material \"Aluminium 6061-T6\" { b = box(60, 60, h: 10) }\nheat 1 W in base\ncheck temperature(base) <= (80 - drop) * 1 degC\ncheck temperature(base) <= 80 degC - drop * 1 K\n";
    let m = evaluate(src);
    let said = digest(&m, src, "t.weave");
    assert_eq!(m.checks[0].pass, None, "{said}");
    assert!(m.checks[0].detail.contains("80 degC - drop * 1 K"), "{said}");
    assert_eq!(m.checks[1].pass, Some(true), "{said}");
}

#[test]
fn a_size_worked_out_from_a_param_is_told_why_not() {
    let (_, said) = read("param grip = 20\npart b material PLA {\n  p = box(30, 30, h: 5)\n  h = cut hole(M4 clearance) on p.top at {x: 0, y: 0} through\n}\nhardware M4x{grip} socket head screw x1 at b.h\n");
    assert!(said.contains("E0107") && said.contains("written in figures"), "{said}");
}
