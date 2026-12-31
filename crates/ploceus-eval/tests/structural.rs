//! Structural simulation in the build (TODO 7.S2-7.S11, 10.3): the reduced models found from the
//! geometry against closed forms, the tier rule (FEA when the part is not a clean case or the
//! fast answer is near the limit), the FEA cache, print orientation, stress concentrations at
//! steps with the fillet that fixes them, and the detail checks (snap fits, hinges, screws,
//! bolts, fatigue, creep). The example designs under `examples/` are built here and their
//! numbers compared with the textbook formulas they are named for.

use ploceus_eval::{Model, evaluate};

fn rendered(m: &Model, src: &str) -> String {
    m.diags.iter().map(|d| d.render(src, "t.weave")).collect()
}

fn example(name: &str) -> String {
    std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples").join(name)).unwrap()
}

/// The check whose text starts with `start`.
fn check<'a>(m: &'a Model, start: &str) -> &'a ploceus_eval::CheckReport {
    m.checks.iter().find(|c| c.text.starts_with(start)).unwrap_or_else(|| panic!("no check {start}: {:?}", m.checks.iter().map(|c| &c.text).collect::<Vec<_>>()))
}

/// The number the check measured: "… is 5.3 mm …".
fn value(c: &ploceus_eval::CheckReport) -> f64 {
    let after = c.detail.split(" is ").nth(1).unwrap_or_else(|| panic!("no value in {}", c.detail));
    let num: String = after.chars().take_while(|ch| ch.is_ascii_digit() || *ch == '.' || *ch == '-' || *ch == 'e').collect();
    num.parse().unwrap_or_else(|_| panic!("no number in {}", c.detail))
}

fn near(got: f64, want: f64, rel: f64, what: &str) {
    assert!((got - want).abs() <= rel * want.abs(), "{what}: got {got}, closed form {want} (within {}%)", rel * 100.0);
}

/// No disk cache (the tests run one at a time: the cache directory is the process's).
fn no_cache() -> std::sync::MutexGuard<'static, ()> {
    let g = ploceus_eval::sim::fea::test_turn();
    ploceus_eval::sim::fea::set_cache_dir(None);
    g
}

fn pla() -> &'static ploceus_sim::material::Material {
    ploceus_sim::material::lookup("PLA").unwrap()
}

#[test]
fn the_cantilever_hook_matches_beam_theory() {
    let _one = no_cache();
    let src = example("cantilever_hook.weave");
    let m = evaluate(&src);
    assert_eq!(m.errors(), 0, "{}", rendered(&m, &src));
    // 80 mm arm, 10 wide and 4 thick, printed flat: along the layers.
    let (f, l, b, h, e) = (5.0f64, 80.0f64, 10.0f64, 4.0f64, pla().e_xy);
    let i = b * h.powi(3) / 12.0;
    let g = e / (2.0 * (1.0 + pla().poisson));
    let defl = f * l.powi(3) / (3.0 * e * i) + f * l / (5.0 / 6.0 * g * b * h);
    let c = check(&m, "deflection(hook");
    assert_eq!(c.pass, Some(true), "{}", c.detail);
    // The wall plate, held at its back alone, gives a little at the arm's root.
    near(value(c), defl, 0.05, "tip deflection");
    assert!(c.detail.contains("[FEA: ") && c.detail.contains("the reduced model (cantilever beam"), "{}", c.detail);
    let s = check(&m, "stress(hook");
    // (A beam's is the same all over its width; at the root it is a few percent more near the arm's sides, and never less.)
    let root = f * l * (h / 2.0) / i;
    assert!((0.98 * root..1.05 * root).contains(&value(s)), "root stress {}, by hand {root}", value(s));
    let sf = check(&m, "safety_factor(hook");
    let holds = pla().yield_xy / root;
    assert!((0.95 * holds..1.02 * holds).contains(&value(sf)), "safety factor {}, by hand {holds}", value(sf));
}

#[test]
fn the_clamped_plate_matches_roark() {
    let _one = no_cache();
    let src = example("clamped_plate.weave");
    let m = evaluate(&src);
    assert_eq!(m.errors(), 0, "{}", rendered(&m, &src));
    let (q, a, t, e, nu) = (0.01f64, 100.0f64, 2.0f64, pla().e_xy, pla().poisson);
    let d = e * t.powi(3) / (12.0 * (1.0 - nu * nu));
    // Timoshenko & Woinowsky-Krieger Table 35 / Roark Table 11.4: clamped square plate.
    near(value(check(&m, "deflection(lid")), 0.00126 * q * a.powi(4) / d, 0.02, "centre deflection");
    near(value(check(&m, "stress(lid")), 0.3078 * q * a * a / (t * t), 0.04, "edge stress");
    assert!(check(&m, "stress(lid").detail.contains("the reduced model (plate"));
}

#[test]
fn the_pressure_tube_matches_lame() {
    let _one = no_cache();
    let src = example("pressure_tube.weave");
    let m = evaluate(&src);
    assert_eq!(m.errors(), 0, "{}", rendered(&m, &src));
    let (p, ro, ri) = (0.5f64, 20.0f64, 18.0f64);
    let hoop = p * (ro * ro + ri * ri) / (ro * ro - ri * ri);
    let c = check(&m, "stress(tank");
    assert!(c.detail.contains(&format!("(pressure vessel, open cylinder r 18 wall 2 mm at 0.5 MPa) gives {hoop:.2}")), "{}", c.detail);
    // Its foot is held and cannot widen with the rest: there the wall bends (a long shell with a
    // clamped end: M = p r / (2 β² R), β⁴ = 3 (1 − ν²) / (R t)²), which is more than the hoop stress.
    let (r, t, nu) = (19.0f64, 2.0f64, ploceus_sim::material::lookup("PETG").unwrap().poisson);
    let beta2 = (3.0 * (1.0 - nu * nu)).sqrt() / (r * t);
    near(value(c), 6.0 * p * ri / r / (2.0 * beta2) / (t * t), 0.05, "bending at the held foot");
}

#[test]
fn the_column_matches_euler() {
    let _one = no_cache();
    let src = example("column.weave");
    let m = evaluate(&src);
    assert_eq!(m.errors(), 0, "{}", rendered(&m, &src));
    // Fixed foot, free top: effective length 2L. Printed on its side, so it runs along the layers.
    let (e, i, l) = (pla().e_xy, 6f64.powi(4) / 12.0, 120.0f64);
    let pcr = std::f64::consts::PI.powi(2) * e * i / (2.0 * l).powi(2);
    let c = check(&m, "buckling(post");
    near(value(c), pcr / 50.0, 0.02, "buckling factor");
}

#[test]
fn fea_answers_agrees_and_is_cached() {
    let _one = ploceus_eval::sim::fea::test_turn();
    let dir = std::env::temp_dir().join(format!("ploceus-sim-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    ploceus_eval::sim::fea::set_cache_dir(Some(dir.clone()));
    ploceus_eval::sim::fea::clear_memo();
    // 5.33 mm by beam theory.
    let src = "printer { material: PLA, infill: 100 }\npart arm print: -z {\n  bar = box(80, 10, h: 4)\n}\nfixed arm.bar.side(-x)\nload 5 N at arm.bar.side(+x) toward -z\ncheck deflection(arm) <= 6 mm\n";
    let m = evaluate(src);
    let c = &m.checks[0];
    assert!(c.detail.contains("[FEA: "), "{}", c.detail);
    let i = 10.0 * 64.0 / 12.0;
    let beam = 5.0 * 80f64.powi(3) / (3.0 * pla().e_xy * i);
    near(value(c), beam, 0.08, "FEA tip deflection");
    let kept = || std::fs::read_dir(&dir).map_or(0, |d| d.count());
    let before = kept();
    assert!(before > 0, "nothing kept");
    // Once on disk, a fresh process (memo cleared) answers from the cache.
    ploceus_eval::sim::fea::clear_memo();
    // (A comment, so the build is not served whole from the rebuild cache.)
    let again = format!("// again\n{src}");
    let m2 = evaluate(&again);
    assert_eq!(m2.checks[0].detail, c.detail);
    assert_eq!(kept(), before, "solved again");
    // Other loads miss the cache.
    let m3 = evaluate(&src.replace("5 N", "5.2 N"));
    assert!(kept() > before && value(&m3.checks[0]) > value(c), "{}", m3.checks[0].detail);
    let _ = std::fs::remove_dir_all(&dir);
    ploceus_eval::sim::fea::set_cache_dir(None);
}

#[test]
fn a_part_that_is_not_a_clean_case_goes_to_fea() {
    let _one = no_cache();
    // An L: the load path turns a corner, so no straight beam.
    let src = "printer { material: PETG, infill: 100 }\npart l {\n  up = box(10, 6, h: 50)\n  out = add box(10, 6, h: 30) on up.side(+y) at {z: 47}\n}\nfixed l.up.bottom\nload 10 N at l.out.top toward -z\ncheck stress(l) <= 30 MPa\n";
    let m = evaluate(src);
    let c = &m.checks[0];
    assert!(c.pass.is_some(), "{}", c.detail);
    assert!(c.detail.contains("FEA") && c.detail.contains("not a clean"), "{}", c.detail);
    // Without a check, the build only says it is not a clean case (no FEA on every build).
    let m = evaluate(&src.replace("check stress(l) <= 30 MPa\n", ""));
    assert!(m.notes.iter().any(|n| n.contains("structural: `l`") && n.contains("FEA runs when a check reads it")), "{:?}", m.notes);
}

#[test]
fn print_orientation_changes_the_strength() {
    let _one = no_cache();
    // A post bent sideways: printed upright the bend pulls the layers apart; on its side, along them.
    let base = |side: &str| format!("printer {{ material: PLA, infill: 100 }}\npart post print: {side} {{\n  c = box(8, 8, h: 80)\n}}\nfixed post.c.bottom\nload 10 N at post.c.top toward +x\ncheck safety_factor(post) >= 1\ncheck deflection(post) <= 50 mm\n");
    let up = evaluate(&base("-z"));
    let side = evaluate(&base("-y"));
    let (s_up, s_side) = (value(&up.checks[0]), value(&side.checks[0]));
    near(s_side / s_up, pla().yield_xy / pla().tensile_z.min(pla().yield_xy), 0.05, "strength ratio along vs across layers");
    let (d_up, d_side) = (value(&up.checks[1]), value(&side.checks[1]));
    near(d_up / d_side, pla().e_xy / pla().e_z, 0.03, "stiffness ratio");
}

#[test]
fn materials_are_one_table() {
    for name in ["PLA", "PETG", "ABS", "ASA", "TPU", "Nylon"] {
        let Some(sim) = ploceus_sim::material::lookup(name) else { continue };
        let ev = ploceus_eval::material::lookup(name).unwrap_or_else(|| panic!("{name} missing from ploceus_eval"));
        assert!((ev.density - sim.density).abs() < 1e-9, "{name} density");
        assert!(std::ptr::eq(sim, ev), "{name} is one row");
        let m = evaluate(&format!("check material(\"{name}\").yield <= {} MPa\ncheck material(\"{name}\").E >= {} MPa\n", sim.yield_xy + 1e-6, sim.e_xy - 1e-6));
        assert!(m.checks.iter().all(|c| c.pass == Some(true)), "{name}: {:?}", m.checks);
    }
}

#[test]
fn a_sharp_step_warns_with_the_fillet_that_fixes_it() {
    let _one = no_cache();
    let src = example("cantilever_hook.weave");
    let m = evaluate(&src);
    let w = m.diags.iter().find(|d| d.code == "W0644").unwrap_or_else(|| panic!("no W0644: {}", rendered(&m, &src)));
    assert!(w.message.contains("Kt") && w.message.contains("MPa"), "{}", w.message);
    let fix = w.fix.clone().expect("a fix");
    let line = fix.split('`').nth(1).expect("a line in backticks").to_string();
    assert!(line.starts_with("root_round = fillet edges("), "{line}");
    // Following it: the warning goes, the corner is a round, and its stress is lower.
    let fixed = src.replacen("  lip = add", &format!("  {line}\n  lip = add"), 1);
    let m2 = evaluate(&fixed);
    assert_eq!(m2.errors(), 0, "{}", rendered(&m2, &fixed));
    assert!(!m2.diags.iter().any(|d| d.code == "W0644"), "{}", rendered(&m2, &fixed));
    assert!(m2.notes.iter().any(|n| n.starts_with("stress concentration:") && n.contains("mm round")), "{:?}", m2.notes);
}

#[test]
fn snap_hinge_screws_and_bolts() {
    let _one = no_cache();
    let src = "printer { material: PLA, infill: 100 }\npart box {\n  body = box(60, 40, h: 25)\n  hollow = shell body.top 2\n  posts = add cylinder(d: 9, h: 23) on hollow.floor at corners(48, 28)\n  pilot = cut hole(M3 tap, depth: 10) on posts.top\n}\npart lid {\n  plate = box(60, 40, h: 3) on box.body.top\n  screws = cut hole(M3 countersunk) on plate.top at corners(48, 28) through\n  clip = add snap_hook(w: 8, overlap: 0.8) on plate.bottom at {x: 0, y: 12} toward +y\n}\nhardware M3x12 countersunk x4 at lid.screws\ncheck pullout(lid.screws) >= 200 N\ncheck strip_torque(lid.screws) >= 0.3 N*m\ncheck snap_strain(lid.clip) <= 0.01\n";
    let m = evaluate(src);
    assert_eq!(m.errors(), 0, "{}", rendered(&m, src));
    // Pull-out: shearing PLA on the pitch cylinder of an M3 over the thread it bites, four screws.
    let p = check(&m, "pullout");
    assert_eq!(p.pass, Some(true), "{}", p.detail);
    let bite: f64 = p.detail.split("into ").nth(1).unwrap().split(' ').next().unwrap().parse().unwrap();
    let per = std::f64::consts::PI * (3.0 - 0.6495 * 0.5) * bite * pla().shear_strength();
    near(value(p), 4.0 * per, 0.01, "pull-out of four M3 screws");
    assert!(check(&m, "strip_torque").pass == Some(true));
    // The snap arm 1.6 thick, bent 0.8 mm: over the 1% limit, and printed across the layers.
    let s = check(&m, "snap_strain");
    assert_eq!(s.pass, Some(false), "{}", s.detail);
    let f = ploceus_eval::finding::from_check(s);
    assert!(f.fix.as_deref().is_some_and(|x| x.contains("snap_hook(") && x.contains("print:")), "{:?}", f.fix);
    // A living hinge: ε = tθ/2L.
    let src = "printer { material: PETG, infill: 100 }\npart case_ {\n  b = box(60, 30, h: 3)\n  hinge = cut box(1.5, 30, h: 2.5) on b.top at {x: 0, y: 0}\n}\ncheck hinge_strain(case_.hinge, angle: 180 deg) <= 0.1\n";
    let m = evaluate(src);
    let h = check(&m, "hinge_strain");
    near(value(h), 0.5 * std::f64::consts::PI / (2.0 * 1.5), 0.01, "hinge strain");
    assert_eq!(h.pass, Some(false));
    assert!(h.detail.contains("fix: ") && h.detail.contains("lengthen the bending strip"), "{}", h.detail);
    // A bolt pulling on a plate: bearing d t S, the weakest of the three ways it fails.
    let src = "printer { material: PLA, infill: 100 }\npart strap {\n  b = box(60, 20, h: 3)\n  holes = cut hole(M4 clearance) on b.top at {x: 22, y: 0} through\n}\nhardware M4x10 socket x1 at strap.holes\ncheck bearing(strap.holes, load: 200 N, toward: +x) >= 2\n";
    let m = evaluate(src);
    let b = check(&m, "bearing");
    near(value(b), 4.0 * 3.0 * pla().yield_xy.min(pla().tensile_xy) / 200.0, 0.02, "bearing safety factor");
    assert!(b.detail.contains("8 mm to the edge"), "{}", b.detail);
}

#[test]
fn fatigue_and_creep_read_cycles_and_time() {
    let _one = no_cache();
    let base = "printer { material: PLA, infill: 100 }\npart arm print: -z {\n  bar = box(80, 10, h: 4)\n}\nfixed arm.bar.side(-x)\n";
    // `cycles:` and `for:` on the load line.
    let src = format!("{base}load 5 N at arm.bar.side(+x) toward -z cycles: 100000 for: 1 year\ncheck fatigue(arm) >= 1\ncheck creep(arm) <= 20 mm\n");
    let m = evaluate(&src);
    assert_eq!(m.errors(), 0, "{}", rendered(&m, &src));
    let f = check(&m, "fatigue");
    assert!((f.pass.is_some() || f.detail.contains("only an estimate")) && f.detail.contains("100 thousand cycles"), "{}", f.detail);
    let c = check(&m, "creep");
    assert!(c.detail.contains("after 1 years") || c.detail.contains("after 1 year"), "{}", c.detail);
    // Creep grows the 5.3 mm it bends at first.
    assert!(value(c) > 5.4, "{}", c.detail);
    // On the check instead; more cycles allow less.
    let a = evaluate(&format!("{base}load 5 N at arm.bar.side(+x) toward -z\ncheck fatigue(arm, cycles: 1000) >= 1\ncheck fatigue(arm, cycles: 10000000) >= 1\n"));
    assert!(value(&a.checks[0]) > value(&a.checks[1]), "{} / {}", a.checks[0].detail, a.checks[1].detail);
    // Without a count: a reason, not a guess.
    let n = evaluate(&format!("{base}load 5 N at arm.bar.side(+x) toward -z\ncheck fatigue(arm) >= 1\n"));
    assert_eq!(n.checks[0].pass, None);
    assert!(n.checks[0].detail.contains("cycles: 10000"), "{}", n.checks[0].detail);
}

#[test]
fn structural_checks_say_what_is_missing() {
    let _one = no_cache();
    let src = "part arm material PLA {\n  bar = box(80, 10, h: 4)\n}\ncheck stress(arm) <= 10 MPa\n";
    let m = evaluate(src);
    assert_eq!(m.checks[0].pass, None);
    assert!(m.checks[0].detail.contains("nothing loads `arm`") && m.checks[0].detail.contains("fixed arm."), "{}", m.checks[0].detail);
    let src = "part arm material PLA {\n  bar = box(80, 10, h: 4)\n}\nload 5 N at arm.bar.side(+x) toward -z\ncheck stress(arm) <= 10 MPa\n";
    let m = evaluate(src);
    assert!(m.checks[0].detail.contains("nothing holds `arm`"), "{}", m.checks[0].detail);
    // A load case by name.
    let src = "part arm material PLA {\n  bar = box(80, 10, h: 4)\n}\nfixed arm.bar.side(-x)\nload 5 N at arm.bar.side(+x) toward -z\nloadcase drop {\n  load 50 N at arm.bar.side(+x) toward -z\n}\ncheck stress(arm, case: main) <= 100 MPa\ncheck stress(arm, case: drop) <= 100 MPa\ncheck stress(arm, case: nope) <= 100 MPa\n";
    let m = evaluate(src);
    near(value(&m.checks[1]) / value(&m.checks[0]), 10.0, 0.02, "ten times the load");
    assert!(m.checks[2].detail.contains("no load case `nope`"), "{}", m.checks[2].detail);
    // A failing stress check carries a fix.
    let src = "printer { material: PLA, infill: 100 }\npart arm print: -z {\n  bar = box(80, 10, h: 4)\n}\nfixed arm.bar.side(-x)\nload 30 N at arm.bar.side(+x) toward -z\ncheck stress(arm) <= 20 MPa\n";
    let m = evaluate(src);
    let c = &m.checks[0];
    assert_eq!(c.pass, Some(false), "{}", c.detail);
    let f = ploceus_eval::finding::from_check(c);
    assert_eq!(f.code, "C0302");
    assert!(f.fix.as_deref().is_some_and(|x| x.contains("deeper")), "{:?}", f.fix);
}

/// A load at a face with a hole in its middle acts in that middle and is spread all round the hole. It was
/// put on the nearest spot of the rim: a crank's was 7 mm longer, and the solve no longer the design's.
#[test]
fn a_load_in_a_hole_acts_in_the_middle_of_it() {
    let m = evaluate("part crank material al6061 made: machined {\n  hub = cylinder(d: 46, h: 20)\n  arm = add polygon([0, -14], [170, -8], [170, 8], [0, 14], h: 16) at {x: 0, y: 0, z: 0}\n  eye = add cylinder(d: 32, h: 20) at {x: 170, y: 0, z: 0}\n  axle = cut hole(d: 22) on hub.top through\n  pedal = cut hole(d: 14) on eye.top through\n}\nfixed crank.axle\nload 1500 N at crank.eye.top toward +y\ncheck safety_factor(crank) >= 1.5\n");
    let c = &m.checks[0];
    let peak: f64 = c.detail.split("peak ").nth(1).and_then(|t| t.split(' ').next()).and_then(|t| t.parse().ok()).unwrap_or(0.0);
    // 6 F (170 - 22.9) / (16 h²) where the arm leaves the hub, 26.4 mm deep there: 119 MPa, and a little more in
    // the corner it leaves by.
    assert!(c.pass == Some(true) && (117.0..145.0).contains(&peak), "{}", c.detail);
}

/// A pin with a twentieth of a millimetre of play in its hole bends that far before the hole takes
/// anything: it was taken to touch already, and hardly bent at all.
#[test]
fn a_pin_with_play_bends_by_itself_until_it_touches() {
    let m = evaluate("part fork material al6061 {\n  b = box(24, 16, h: 20)\n  h = cut cylinder(d: 8.1, h: 30) at {x: 0, y: -15, z: 10} along +y\n}\npart pin material steel {\n  p = cylinder(d: 8, h: 40) at {x: 0, y: -8, z: 10} along +y\n}\nfixed fork.b.bottom\nfixed pin.p.top\nload 60 N on pin.p.bottom toward -z\ncheck assembly_safety(pin) >= 1\n");
    let c = &m.checks[0];
    let peak: f64 = c.detail.split("peak ").nth(1).and_then(|t| t.split(' ').next()).and_then(|t| t.parse().ok()).unwrap_or(0.0);
    // 32 F L / (pi d³) = 47.7 MPa where it is held; it bends 0.03 mm.
    assert!(c.pass == Some(true) && (41.0..53.0).contains(&peak) && c.detail.contains("apart"), "{}", c.detail);
}

/// A living hinge folds across its web, whichever way that lies: the box round its feature had a groove at 45 degrees 60 mm
/// long, and three grooves in one feature 52.
#[test]
fn a_hinge_is_as_long_as_its_web() {
    let of = |body: &str, ask: &str| {
        let src = format!("printer {{ material: PETG, infill: 100 }}\npart one {{ {body} }}\ncheck hinge_strain(one.hinge, {ask}) <= 0.05\n");
        let m = evaluate(&src);
        check(&m, "hinge_strain").clone()
    };
    let full = 0.4 * 0.5 * std::f64::consts::PI / (2.0 * 1.5);
    for body in [
        "b = box(60, 60, h: 3)\n hinge = cut box(1.5, 90, h: 2.6) on b.top at {x: 0, y: 0} spin 45",
        "b = box(80, 80, h: 3)\n hinge = cut box(1.5, 80, h: 2.6) on b.top at row(3, 25)",
        "b = box(60, 30, h: 3)\n hinge = cut polygon([-10, 0], [10, 0], [10, -1], [0.75, -1], [0.75, -2.6], [-0.75, -2.6], [-0.75, -1], [-10, -1], depth: 30) on b.side(-y) at {x: 0, z: 3}",
    ] {
        near(value(&of(body, "angle: 90 deg")), full, 0.02, body);
    }
    // Slits close together share the fold; a strap longer than it is wide folds along itself.
    near(value(&of("b = box(80, 30, h: 3)\n hinge = cut box(1, 30, h: 2.6) on b.top at row(16, 2.5)", "angle: 90 deg")), 0.0196, 0.03, "sixteen slits");
    near(value(&of("b = box(60, 5, h: 3)\n hinge = cut box(20, 5, h: 2) on b.top at {x: 0, y: 0}", "angle: 90 deg")), 0.0393, 0.06, "a strap");
    // And asked to last a hundred thousand folds it has to.
    let body = "b = box(80, 30, h: 3)\n hinge = cut box(10, 30, h: 2.6) on b.top at {x: 0, y: 0}";
    assert_eq!(of(body, "angle: 55 deg").pass, Some(true));
    let often = of(body, "angle: 55 deg, cycles: 100000");
    assert!(often.pass == Some(false) && often.detail.contains("short of the"), "{}", often.detail);
}

/// Screws hold as the weakest of them does, wherever it is in the list, and those that go into nothing hold nothing.
#[test]
fn each_screw_is_looked_at_for_itself() {
    let four = |at: &str| {
        let m = evaluate(&format!("printer {{ material: PETG, infill: 100 }}\npart box {{ b = box(60, 40, h: 2) at {{x: 0, y: 0, z: 0}}\n boss = add box(14, 14, h: 10) on b.bottom at {{x: -20, y: -10}}\n h = cut hole(M3 tap, depth: 11) on b.top at {at} }}\npart lid {{ p = box(60, 40, h: 3) at {{x: 0, y: 0, z: 2}}\n h = cut hole(M3 clearance) on p.top at {at} through }}\nhardware M3x12 pan x4 at lid.h\ncheck pullout(lid.h) >= 100 N\ncheck strip_torque(lid.h) >= 0.1 N*m\n"));
        (value(check(&m, "pullout")), value(check(&m, "strip_torque")))
    };
    let (first, last) = (four("{x: -20, y: -10}, {x: 20, y: -10}, {x: -20, y: 10}, {x: 20, y: 10}"), four("{x: 20, y: -10}, {x: -20, y: 10}, {x: 20, y: 10}, {x: -20, y: -10}"));
    near(first.0, last.0, 1e-3, "in either order");
    near(first.1, last.1, 1e-3, "and to strip");
    near(first.0, 1242.0, 0.02, "four of 2 mm");
    let m = evaluate("printer { material: PETG, infill: 100 }\npart box { b = box(20, 20, h: 12) at {x: -20, y: -10, z: 0}\n h = cut hole(M3 tap, depth: 11) on b.top at {x: -20, y: -10} }\npart lid { p = box(60, 40, h: 3) at {x: 0, y: 0, z: 12}\n h = cut hole(M3 clearance) on p.top at {x: -20, y: -10}, {x: 20, y: -10}, {x: -20, y: 10}, {x: 20, y: 10} through }\nhardware M3x12 pan x4 at lid.h\ncheck pullout(lid.h) >= 3000 N\n");
    let c = check(&m, "pullout");
    near(value(c), 1397.0, 0.02, "one of four");
    assert!(c.detail.contains("3 of the 4 go into nothing"), "{}", c.detail);
}

/// An insert holds by what of it is in plastic, and a screw by where its head sits.
#[test]
fn an_insert_and_a_sunk_head_go_by_what_is_there() {
    let pull = |src: &str| { let m = evaluate(src); value(check(&m, "pullout")) };
    let plate = |h: f64| pull(&format!("printer {{ material: PETG, infill: 100 }}\npart a {{ b = box(30, 30, h: {h})\n h = cut hole(d: 4) on b.top at {{x: 0, y: 0}} through }}\nhardware M3 insert x1 at a.h\ncheck pullout(a.h) >= 100 N\n"));
    near(plate(2.0) / plate(7.0), 2.0 / 5.7, 0.02, "2 mm of 5.7");
    let lid = |hole: &str, h: f64| pull(&format!("printer {{ material: PETG, infill: 100 }}\npart box {{ b = box(30, 30, h: 20) at {{x: 0, y: 0, z: 0}}\n h = cut hole(M3 tap, depth: 16) on b.top at {{x: 0, y: 0}} }}\npart lid {{ p = box(30, 30, h: {h}) at {{x: 0, y: 0, z: 20}}\n h = cut hole(M3 {hole}) on p.top at {{x: 0, y: 0}} through }}\nhardware M3x12 socket x1 at lid.h\ncheck pullout(lid.h) >= 100 N\n"));
    near(lid("counterbore", 10.0), 825.0, 0.03, "5.3 mm of thread under a sunk head");
    near(lid("clearance", 6.0), 932.0, 0.02, "6 mm under one on the face");
}

/// A bolt that pulls on a plate goes by the side it pulls to, by how deep its hole is, by the plate that is there round a
/// hole too wide for it, and by the thinner strip beside it.
#[test]
fn a_bolt_bears_on_what_is_there() {
    let of = |body: &str, more: &str, ask: &str| { let m = evaluate(&format!("printer {{ material: PLA, infill: 100 }}\npart s {{ {body} }}\n{more}\ncheck bearing(s.h, {ask}) >= 1\n")); value(check(&m, "bearing")) };
    let step = "b = box(60, 30, h: 6) at {x: 0, y: 0, z: 0}\n pad = add box(30, 30, h: 5.9) on b.top at {x: 15, y: 0}\n h = cut hole(d: 6) at {x: 0, y: 0, z: 0} through";
    near(of(step, "", "load: 900 N, toward: -x"), 2.0, 0.02, "to the thin side");
    near(of(step, "", "load: 900 N, toward: +x"), 3.97, 0.02, "to the thick one");
    near(of("b = box(60, 30, h: 10)\n h = cut hole(d: 6, depth: 6) on b.top at {x: 10, y: 0}", "", "load: 900 N, toward: +x"), 2.0, 0.02, "a blind hole");
    near(of("b = box(60, 14, h: 5)\n h = cut hole(d: 8) on b.top at {x: 24, y: 0} through", "hardware M4x10 socket x1 at s.h", "load: 300 N, toward: +x"), 1.15, 0.03, "2 mm ahead of a wide hole");
    near(of("b = box(60, 40, h: 5)\n h = cut hole(d: 6) on b.top at {x: 15, y: 16.5} through", "", "load: 300 N, toward: +x"), 0.83, 0.03, "half a millimetre beside it");
}

/// A snap arm bends by what of it is free, and an arm that stands across its layers takes what they do.
#[test]
fn a_snap_arm_is_as_it_is_built() {
    let lid = |more: &str| { let m = evaluate(&format!("part lid material PETG infill: 100 print: +x {{ p = box(40, 40, h: 4)\n clip = add snap_hook(w: 8, overlap: 0.8, t: 1.6, l: 14) on p.top at {{x: 0, y: 0}} toward +y\n{more} }}\ncheck snap_strain(lid.clip) <= 0.02\n")); check(&m, "snap_strain").clone() };
    near(value(&lid("")), 1.5 * 1.6 * 0.8 / (14.0 * 14.0), 0.01, "by hand");
    let held = lid(" wall = add box(20, 12, h: 8) on p.top at {x: 0, y: -6}");
    near(value(&held), 1.5 * 1.6 * 0.8 / 36.0, 0.06, "its lower 8 mm held");
    assert!(held.pass == Some(false) && held.detail.contains("grown against"), "{}", held.detail);
    // A rib down its back is pressed, and its front is what is pulled (Bayer): 1.3% by the solve that follows it, for 3.9.
    let rib = value(&lid(" rib = add box(1.6, 3, h: 14) on p.top at {x: 0, y: -3}"));
    assert!(rib > 0.012 && rib < 0.019, "{rib}");
}

/// A bolt through both sides of a fork: one is taken to hold it all, and it is said how to ask where they share.
#[test]
fn a_fork_is_told_by_one_side() {
    let of = |gap: &str| { let m = evaluate(&format!("part fork material PLA infill: 100 {{ b = box(x: 60, y: 20, z: 20)\n{gap} h = cut hole(d: 6) on b.side(+y) at {{x: 20, z: 10}} through }}\ncheck bearing(fork.h, load: 600 N, toward: +x) >= 2\n")); check(&m, "bearing").detail.clone() };
    let fork = of(" gap = cut box(30, 10, h: 20) on b.top at {x: 20, y: 0}\n");
    assert!(fork.contains("through 5 mm") && fork.contains("through 2 sides of it") && fork.contains("`load: 300 N`"), "{fork}");
    assert!(!of("").contains("sides of it"));
}

/// A square of plywood held at one edge and pushed down along the other: it moves by its shear, which a
/// sheet gives in far more than an even one as stiff along its plies: 1.2 F l / (G A) + F l³ / (3 E I) =
/// 0.199 mm with the 620 MPa of the Handbook of Finnish Plywood. The same however it is turned.
#[test]
fn a_plywood_panel_gives_in_shear() {
    let answers = [("", "-y"), (" spin 30", "{x: 0.5, y: -0.8660254, z: 0}")].map(|(turn, way)| {
        let m = evaluate(&format!("design t\npart wall material plywood made: cut {{ b = box(200, 200, h: 12){turn} }}\nfixed wall.b.side(-x)\nload 1000 N on wall.b.side(+x) toward {way}\ncheck deflection(wall) < 5\ncheck safety_factor(wall) > 1\n"));
        (value(&check(&m, "deflection")), value(&check(&m, "safety_factor")))
    });
    for (moves, safety) in answers {
        assert!((moves / 0.199 - 1.0).abs() < 0.05, "{moves}");
        assert!((9.0..16.0).contains(&safety), "{safety}");
    }
    assert!((answers[0].0 / answers[1].0 - 1.0).abs() < 0.01, "{answers:?}");
}

/// Screws in boards hold what screws pulled out of boards did, and not by what pulls the board's layers apart (54 N of an M5 in MDF).
#[test]
fn screws_in_boards_hold_as_they_were_measured() {
    let of = |mat: &str, side: &str, long: f64| {
        let hole = if side == "top" { "on b.top at {x: 0, y: 0}" } else { "on b.side(+x) at {y: 0, z: 20}" };
        let lid = if side == "top" { "p = box(x: 40, y: 40, z: 4) at {x: 0, y: 0, z: 40}\n h = cut hole(M5 clearance) on p.top at {x: 0, y: 0} through" } else { "p = box(x: 4, y: 40, z: 40) at {x: 42, y: 0, z: 0}\n h = cut hole(M5 clearance) on p.side(+x) at {y: 0, z: 20} through" };
        let m = evaluate(&format!("part block material {mat} {{ b = box(x: 80, y: 80, z: 40)\n h = cut hole(M5 tap, depth: 30) {hole} }}\npart lid material {mat} {{ {lid} }}\nhardware M5x{} pan x1 at lid.h\ncheck pullout(lid.h) >= 100 N\n", long + 4.0));
        value(&check(&m, "pullout"))
    };
    near(of("mdf", "top", 12.0), 1835.0 * (5.0 * 12.0) / (4.83 * 25.4), 0.03, "MDF, face");
    near(of("mdf", "side", 12.0), 1430.0 * (5.0 * 12.0) / (4.83 * 25.4), 0.03, "MDF, edge");
    let ply = of("plywood", "top", 12.0);
    assert!(ply > 1500.0 && ply < 2300.0, "{ply}");
}
