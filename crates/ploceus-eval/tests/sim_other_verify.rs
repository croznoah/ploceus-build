//! Verifier's cases for the heat, expansion, mechanism, pose and drop checks (TODO 7.T1–T5,
//! 7.M1–M5, 7.P1): designs written fresh, each answer against a closed form or a fact the
//! design fixes.

use ploceus_eval::{Model, evaluate};

fn rendered(m: &Model, src: &str) -> String {
    m.diags.iter().map(|d| d.render(src, "t.weave")).collect()
}

fn check<'a>(m: &'a Model, start: &str) -> &'a ploceus_eval::CheckReport {
    m.checks.iter().find(|c| c.text.starts_with(start)).unwrap_or_else(|| panic!("no check `{start}` in {:?}", m.checks.iter().map(|c| &c.text).collect::<Vec<_>>()))
}

fn num_after(s: &str, key: &str) -> f64 {
    let at = s.find(key).unwrap_or_else(|| panic!("`{key}` not in {s}")) + key.len();
    let t: String = s[at..].trim_start().chars().take_while(|c| c.is_ascii_digit() || *c == '.' || *c == '-' || *c == ',').filter(|c| *c != ',').collect();
    t.trim_end_matches(['.', ',']).parse().unwrap_or_else(|_| panic!("no number after `{key}` in {s}"))
}

fn close(a: f64, b: f64, rel: f64, what: &str) {
    assert!((a - b).abs() <= rel * b.abs().max(1e-9), "{what}: {a} vs {b} (±{}%)", rel * 100.0);
}

const G: f64 = 9.80665;

/// A held temperature is a temperature, not a rise: in a hotter room the part next to an 85 °C
/// mug is at 85 °C, not 85 °C plus the room.
#[test]
fn a_held_face_is_not_added_to_the_environment() {
    let src = "part sleeve material PETG {\n  ring = cylinder(d: 90, h: 60)\n  bore = cut hole(d: 82, depth: 57) on ring.top\n}\npart mug reference {\n  m = cylinder(d: 80, h: 70) at {x: 0, y: 0, z: 3}\n}\nheat 85 degC on mug\ncheck temperature(sleeve) <= 90 degC\ncheck keeps_shape(sleeve, in: heated_bed)\ncheck keeps_shape(sleeve, in: hot_drink)\n";
    let m = evaluate(src);
    assert_eq!(m.errors(), 0, "{}", rendered(&m, src));
    let t = num_after(&check(&m, "temperature(sleeve)").detail, "temperature is");
    assert!(t <= 85.05, "nothing in the design is hotter than the 85 °C mug: {t}");
    for env in ["heated_bed", "hot_drink"] {
        let k = check(&m, &format!("keeps_shape(sleeve, in: {env})"));
        let at = num_after(&k.detail, "unloaded) at");
        assert!(at <= 85.5 && at >= 60.0, "{env}: the sleeve is between the room and the mug, got {at}: {}", k.detail);
        // PETG softens at 80 °C: 85 °C is past it either way.
        assert_eq!(k.pass, Some(false), "{}", k.detail);
    }
    assert!(m.notes.iter().any(|n| n.starts_with("heat: `heat 85 degC on mug`")), "the note says what heats it, not 0 W: {:?}", m.notes);
}

/// A fit is only as good as the plastic holding it: past the glass transition it fails,
/// whatever the clearance says.
#[test]
fn a_fit_over_a_range_past_the_plastics_softening_point_fails() {
    let src = |hi: &str| format!("part axle material steel {{\n  a = cylinder(d: 8, h: 40)\n}}\npart wheel material PLA {{\n  w = cylinder(d: 30, h: 10) at {{x: 0, y: 0, z: 15}}\n  bore = cut hole(d: 8.2) on w.top through\n}}\ncheck thermal_fit(axle, wheel, 0 degC..{hi})\n");
    let warm = evaluate(&src("45 degC"));
    assert_eq!(check(&warm, "thermal_fit").pass, Some(true), "{}", check(&warm, "thermal_fit").detail);
    let hot = evaluate(&src("80 degC"));
    let c = check(&hot, "thermal_fit");
    assert_eq!(c.pass, Some(false), "{}", c.detail);
    assert!(c.detail.contains("`wheel` (PLA) goes soft at 60 °C"), "{}", c.detail);
}

/// An arm on a shoulder hinge with an elbow mounted on it, a steel weight at the end: driving
/// the shoulder holds the elbow where built, and the effort is the weight's moment plus the
/// load's, the weight acting at the true (mixed-material) centre of mass.
#[test]
fn the_effort_to_drive_a_shoulder_is_the_moment_of_everything_it_lifts() {
    let src = "part base material PLA {\n  b = box(80, 80, h: 15)\n}\npart upper material PLA {\n  u = box(10, 10, h: 120) at {x: 0, y: 0, z: 15}\n}\npart fore material PLA {\n  f = box(100, 10, h: 10) at {x: 50, y: 0, z: 136}\n}\npart head reference material steel {\n  h = box(20, 20, h: 20) at {x: 110, y: 0, z: 120}\n}\nassembly {\n  upper hinge +y at {x: 0, y: 0, z: 15} range [-45, 45]\n  fore hinge +y at {x: 0, y: 0, z: 140} range [-60, 60] on upper\n  head with fore\n}\nloadcase lamp {\n  load 2 N at fore.f.top toward -z\n}\ncheck drive_torque(upper, case: lamp) <= 1000 N*mm\ncheck cycle(upper)\ncheck tip_angle(base, pose: \"fore=30\") >= -90 deg\n";
    let m = evaluate(src);
    assert_eq!(m.errors(), 0, "{}", rendered(&m, src));
    let bal = m.notes.iter().find(|n| n.starts_with("balance: `upper`")).unwrap_or_else(|| panic!("{:?}", m.notes));
    let grams = num_after(bal, "`head` (");
    let (cx, cz) = (num_after(bal, "centre of mass ("), num_after(bal, &format!("centre of mass ({}, 0, ", bal.split("centre of mass (").nth(1).unwrap().split(',').next().unwrap())));
    // At +45° about +y through (0, 0, 15): x' = x cos + (z − 15) sin.
    let s = std::f64::consts::FRAC_1_SQRT_2;
    let weight = grams * 1e-3 * G * (cx * s + (cz - 15.0) * s);
    // The 2 N on the forearm's top, centred at (50, 0, 146).
    let load = 2.0 * (50.0 * s + (146.0 - 15.0) * s);
    let dt = check(&m, "drive_torque(upper");
    assert!(dt.detail.contains("`fore` held where built"), "{}", dt.detail);
    close(num_after(&dt.detail, "drive_torque is"), weight + load, 0.02, "shoulder effort at 45°");
    let cyc = check(&m, "cycle(upper)");
    assert!(!cyc.detail.contains("free motions"), "the elbow is held, not loose: {}", cyc.detail);
    // Posed at the elbow only, the upper arm it is mounted on still counts.
    let tip = check(&m, "tip_angle(base, pose: \"fore=30\")");
    assert!(tip.detail.contains("`upper`"), "{}", tip.detail);
}

/// Water on a tilted tray: the wedge left in the low corner, named by the tray's own floor.
#[test]
fn water_on_a_posed_part_is_named_by_its_own_faces() {
    let src = "part stand material PLA {\n  s = box(20, 20, h: 40)\n}\npart tray material PLA {\n  t = box(80, 60, h: 10) at {x: 0, y: 0, z: 40}\n  well = cut pocket(inset: 3, depth: 7) on t.top\n}\nassembly {\n  tray hinge +y at {x: 0, y: 0, z: 40} range [0, 30]\n}\ncheck water_held(tray, pose: \"tray=30\") <= 1 ml\n";
    let m = evaluate(src);
    assert_eq!(m.errors(), 0, "{}", rendered(&m, src));
    let c = check(&m, "water_held(tray");
    // A wedge along the 54 mm low edge of the 74 x 54 x 7 well tilted 30°: ½ · 7 · 7/tan 30° · 54.
    let wedge = 0.5 * 7.0 * 7.0 / 30f64.to_radians().tan() * 54.0;
    close(num_after(&c.detail, "water_held is"), wedge, 0.1, "water in the tilted well (mm³)");
    assert!(c.detail.contains("on `tray.well.floor`"), "{}", c.detail);
    assert!(!c.detail.contains("tray.t.bottom"), "{}", c.detail);
}

/// A closed hollow pot dropped flat lands on its outside bottom, not on the floor of its void.
#[test]
fn a_drop_names_the_face_it_lands_on() {
    let src = "part pot material PLA {\n  b = cylinder(d: 50, h: 120)\n  void = shell 2\n}\ncheck survives_drop(pot, from: 0.5 m)\n";
    let m = evaluate(src);
    let c = check(&m, "survives_drop");
    assert!(c.detail.contains("(`pot.b."), "the outside face: {}", c.detail);
    assert!(!c.detail.contains("pot.void"), "{}", c.detail);
}

/// A push given as a height: the tipping force is W r / h at that height; shoved hard below
/// its centre of mass it slides and its foot is knocked out (moments about the back edge:
/// F (hc − h) > W r + μ W hc).
#[test]
fn a_push_at_a_height_tips_at_weight_times_lever_over_that_height() {
    let src = "part post material PLA {\n  b = cylinder(d: 40, h: 150)\n}\ncheck stays_upright(post, push: 0.5 N, at: 50 mm)\ncheck stays_upright(post, push: 10 N, at: 50 mm)\n";
    let m = evaluate(src);
    assert_eq!(m.errors(), 0, "{}", rendered(&m, src));
    let soft = check(&m, "stays_upright(post, push: 0.5 N");
    assert_eq!(soft.pass, Some(true), "{}", soft.detail);
    let grams = num_after(&soft.detail, "(");
    let w = grams * 1e-3 * G;
    close(num_after(&soft.detail, "tips at"), w * 20.0 / 50.0, 0.05, "tip force at 50 mm");
    let hard = check(&m, "stays_upright(post, push: 10 N");
    assert_eq!(hard.pass, Some(false), "{}", hard.detail);
    assert!(hard.detail.contains("foot is knocked out"), "{}", hard.detail);
    close(num_after(&hard.detail, "falls back toward the push (from"), (w * 20.0 + 0.3 * w * 75.0) / 25.0, 0.05, "shove that knocks the foot out");
}

/// A 40 mm fan over a 38 mm round hole: the hole is far wider than a vent slot, but the fan
/// covers it, so the box is still an enclosure with the fan as its inlet; the same with the
/// fan modelled as well, which alone says nothing. The heat the air carries is ρ cp Q ΔT.
#[test]
fn a_fan_over_a_round_hole_wider_than_a_vent_still_makes_an_enclosure() {
    let base = "part case material PETG {\n  body = box(100, 80, h: 50)\n  void = shell 2.5\n  fanhole = cut hole(d: 38) on body.side(-x) at {z: 25} through wall\n  out = cut slot(40, 3) on body.side(+x) at {z: 15}, {z: 25}, {z: 35} through wall\n}\npart board reference {\n  pcb = box(60, 50, h: 2) at {x: 0, y: 0, z: 10}\n}\nheat 5 W in board\ncheck air_rise(case) <= 10 K\n";
    let modelled = "part fan reference {\n  f = box(10, 40, h: 40) at {x: -55, y: 0, z: 5}\n}\n";
    let line = "fan 40 mm on case.fanhole toward +x\n";
    for (extra, way) in [(line.to_string(), ", in)"), (format!("{modelled}{line}"), ", in)"), (line.replace("+x", "-x"), ", out)")] {
        let src = format!("{base}{extra}");
        let m = evaluate(&src);
        assert_eq!(m.errors(), 0, "{}", rendered(&m, &src));
        let c = check(&m, "air_rise(case)");
        assert!(c.pass.is_none() && c.detail.contains("only an estimate, so no pass: it keeps the limit"), "{extra}: {}", c.detail);
        assert!(c.detail.contains("40 mm fan") && c.detail.contains(way), "{}", c.detail);
        let dt = num_after(&c.detail, "air_rise is");
        let q = num_after(&c.detail, "inside,");
        let with_air = num_after(&c.detail, "W/K), ");
        let rho = 101325.0 / (287.05 * (25.0 + dt + 273.15));
        close(with_air, rho * 1005.0 * q / 3600.0 * dt, 0.15, "heat carried by the air");
        // A 40 mm fan moves at most its free-air 10.2 m³/h.
        assert!(q > 1.0 && q <= 10.2, "{q}");
    }
    // Only named like one: which way it blows is not guessed, and nothing passes for it.
    let m = evaluate(&format!("{base}{modelled}check temperature(board) <= 200 degC\n"));
    for of in ["air_rise(case)", "temperature(board)"] {
        let c = check(&m, of);
        assert!(c.pass.is_none() && c.detail.contains("looks like a fan") && c.detail.contains("toward +x"), "{}", c.detail);
    }
    // Without a fan the 38 mm hole is an uncovered opening over 16 mm: still an enclosure,
    // the hole taken as a vent (the hot air leaves by it and the slots, by buoyancy alone).
    let m = evaluate(base);
    let c = check(&m, "air_rise(case)");
    assert!(c.pass.is_some() && c.detail.contains("uncovered opening") && !c.detail.contains("mm fan"), "{}", c.detail);
    let area = num_after(&c.detail[c.detail.find("uncovered opening").unwrap()..], "uncovered opening");
    close(area, std::f64::consts::PI * 19.0 * 19.0, 0.12, "the 38 mm hole's area");
}

/// Heat near some faces or at a point, not through the whole part.
#[test]
fn heat_on_faces_and_at_a_point_warm_that_spot_most() {
    let base = "part bar material PETG {\n  b = box(120, 20, h: 10)\n}\nambient 20 degC\n";
    for line in ["heat 1 W on bar.b.side(+x)\n", "heat 1 W at {x: 55, y: 0, z: 5}\n"] {
        let src = format!("{base}{line}check temperature(bar) <= 200 degC\n");
        let m = evaluate(&src);
        assert_eq!(m.errors(), 0, "{}", rendered(&m, &src));
        let c = check(&m, "temperature(bar)");
        let hottest_x = num_after(&c.detail, " at (");
        assert!(hottest_x > 40.0, "{line}: hottest near +x: {}", c.detail);
        let (max, mean) = (num_after(&c.detail, "temperature is"), num_after(&c.detail, "(mean"));
        assert!(max > mean + 1.0, "a spot source makes the part uneven: {}", c.detail);
    }
}
