//! What one input moves: gears, belts and cams turning linkages, all the way through; turning
//! round and round; stops on driven parts that limit their driver; racks, rings, compound gears
//! and axes that point opposite ways; and one entry a real input for the app's Motion panel.

use ploceus_eval::drive::{Input, Moves};
use ploceus_eval::{Model, evaluate, loops};

fn msgs(m: &Model) -> Vec<String> {
    m.diags.iter().map(|d| format!("{} {} | {}", d.code, d.message, d.fix.clone().unwrap_or_default())).collect()
}
fn has(m: &Model, code: &str) -> bool {
    m.diags.iter().any(|d| d.code == code)
}
fn input<'a>(m: &'a Model, part: &str) -> &'a Input {
    m.inputs.iter().find(|i| i.part == part).unwrap_or_else(|| panic!("no input `{part}`: {:?}, {:#?}", m.inputs, msgs(m)))
}
fn follows(m: &Model, part: &str) -> f64 {
    m.joints.iter().find(|j| j.part == part).and_then(|j| j.follows.as_ref()).unwrap_or_else(|| panic!("`{part}` follows nothing: {:#?}", msgs(m))).1
}
fn close(a: f64, b: f64, tol: f64) {
    assert!((a - b).abs() < tol, "{a} is not {b}");
}

/// A motor turning a crank (pin 15 from its pivot) by a gear a third as fast, a coupler 45 long
/// and a rocker 35 long: a crank-rocker, its gears in a layer of their own.
fn geared_linkage(motor: &str) -> String {
    format!(
        "part motor material PLA {{\n  g = gear(teeth: 12, module: 1, h: 4, backlash: 0.2) at {{x: -24, z: 12}}\n}}\npart crank material PLA {{\n  g = gear(teeth: 36, module: 1, h: 4) at {{z: 12}} spin 5\n  arm = add box(6, 21, h: 12) at {{x: 0, y: 7.5, z: 0}}\n}}\npart rocker material PLA {{\n  arm = box(6, 41, h: 4) at {{x: 40, y: 17.5, z: -10}}\n}}\npart coupler material PLA {{\n  bar = polygon([-3, 13], [3, 12], [43, 32], [37, 38], h: 4) at {{z: -5}}\n}}\nassembly {{\n  motor hinge +z at {{x: -24}} {motor}\n  crank hinge +z at {{x: 0, y: 0}} gear motor\n  coupler hinge +z at {{x: 0, y: 15}} on crank\n  rocker hinge +z at {{x: 40, y: 0}}\n  coupler hinge +z at {{x: 40, y: 35}} on rocker\n}}\n"
    )
}

#[test]
fn a_gear_turns_a_linkage() {
    let m = evaluate(&geared_linkage("continuous"));
    let i = input(&m, "motor");
    assert_eq!(m.inputs.len(), 1, "{:?}", m.inputs);
    assert!(i.endless, "{i:?} {:#?}", msgs(&m));
    assert_eq!(i.moves, ["crank", "coupler", "rocker"]);
    // The motor three turns: the crank one, and the rocker back where it was.
    let at = loops::pose(&m, &[("motor".into(), 1080.0)]).unwrap();
    close(at["crank"], -360.0, 0.01);
    close(at["rocker"], 0.0, 0.05);
    // The same values from the solver and from the table the panel uses, over many turns.
    let moves = Moves { joints: &m.joints, cycles: &m.cycles };
    for v in [90.0, 400.0, 1500.0, -700.0] {
        let (a, b) = (loops::pose(&m, &[("motor".into(), v)]).unwrap(), moves.values("motor", v));
        for p in ["crank", "coupler", "rocker"] {
            close(a[p], b[p], 0.05);
        }
    }
    let r = moves.values("motor", 540.0)["rocker"];
    assert!(r.abs() > 10.0, "the rocker stays at {r}");
}

#[test]
fn a_pose_goes_back_up_the_train() {
    let m = evaluate(&geared_linkage("continuous"));
    let at = loops::pose(&m, &[("crank".into(), 30.0)]).unwrap();
    close(at["motor"], -90.0, 1e-6);
    let e = loops::pose(&m, &[("motor".into(), 30.0), ("crank".into(), 30.0)]).unwrap_err();
    assert!(e.contains("`crank`") && e.contains("Give one of them"), "{e}");
}

#[test]
fn a_linkage_that_locks_is_told_by_its_motor() {
    // A rocker shorter than the crank: the crank cannot go all the way round.
    let src = geared_linkage("continuous").replace("coupler hinge +z at {x: 0, y: 15}", "coupler hinge +z at {x: 0, y: 38}");
    let m = evaluate(&src);
    let d = m.diags.iter().find(|d| d.code == "W0711").unwrap_or_else(|| panic!("{:#?}", msgs(&m)));
    assert!(d.message.contains("`motor` cannot go through its range"), "{}", d.message);
    let i = input(&m, "motor");
    assert!(!i.endless && i.range.1 < 1080.0, "{i:?}");
}

const TWO_GEARS: &str = "part a material PLA {\n  g = gear(teeth: 12, module: 1, h: 5, backlash: 0.2)\n}\npart b material PLA {\n  g = gear(teeth: 24, module: 1, h: 5) at {x: 18} spin 7.5\n}\n";

#[test]
fn a_hinge_with_no_stops_is_endless_and_one_with_stops_is_not() {
    for (line, endless) in [("a hinge +z at {}", true), ("a hinge +z at {} continuous", true), ("a hinge +z at {} range [0, 360]", true), ("a hinge +z at {} range [0, 90]", false), ("a hinge +z at {} range [0, 720]", false)] {
        let m = evaluate(&format!("{TWO_GEARS}assembly {{\n  {line}\n  b gear a\n}}\n"));
        assert_eq!(input(&m, "a").endless, endless, "{line}: {:#?}", msgs(&m));
    }
}

#[test]
fn continuous_is_for_a_hinge_and_not_with_a_range() {
    for (line, says) in [("a hinge +z continuous range [0, 90]", "keep one"), ("a slide +z continuous", "range [0, 40]"), ("a hinge +z range [0, inf]", "`continuous`")] {
        let m = evaluate(&format!("{TWO_GEARS}assembly {{\n  {line}\n}}\n"));
        assert!(m.diags.iter().any(|d| d.severity == ploceus_lang::Severity::Error && d.fix.as_deref().is_some_and(|f| f.contains(says))), "{line}: {:#?}", msgs(&m));
    }
}

#[test]
fn a_driven_parts_stop_limits_its_driver() {
    // Its own line has no range: quietly.
    let m = evaluate(&format!("{TWO_GEARS}assembly {{\n  a hinge +z at {{}}\n  b gear a range [-60, 10]\n}}\n"));
    let i = input(&m, "a");
    assert!(!i.endless);
    assert_eq!(i.range, (-20.0, 120.0));
    assert!(!has(&m, "W0721"), "{:#?}", msgs(&m));
    // It asks for more than the stop allows: said, with both ways out.
    let m = evaluate(&format!("{TWO_GEARS}assembly {{\n  a hinge +z at {{}} range [0, 300]\n  b gear a range [-60, 10]\n}}\n"));
    let d = m.diags.iter().find(|d| d.code == "W0721").unwrap_or_else(|| panic!("{:#?}", msgs(&m)));
    assert!(d.message.contains("`b` stops it"), "{}", d.message);
    assert!(d.fix.as_deref().unwrap().contains("range [0, 120]") && d.fix.as_deref().unwrap().contains("range [-150, 0]"), "{:?}", d.fix);
    assert_eq!(input(&m, "a").range, (0.0, 120.0));
}

#[test]
fn axes_that_point_opposite_ways_count_the_same_turn_the_same() {
    let m = evaluate(&format!("{TWO_GEARS}assembly {{\n  a hinge +z at {{}}\n  b hinge -z at {{x: 18}} gear a\n}}\n"));
    close(follows(&m, "b"), 0.5, 1e-9);
    let m = evaluate(&format!("{TWO_GEARS}assembly {{\n  a hinge +z at {{}}\n  b hinge +z at {{x: 18}} gear a\n}}\n"));
    close(follows(&m, "b"), -0.5, 1e-9);
}

#[test]
fn a_ring_turns_the_way_of_the_pinion_in_it() {
    let m = evaluate("part a material PLA {\n  g = gear(teeth: 12, module: 1, h: 5, backlash: 0.2) at {x: 12}\n}\npart b material PLA {\n  g = ring_gear(teeth: 36, module: 1, h: 5)\n}\nassembly {\n  a hinge +z at {x: 12} continuous\n  b gear a\n}\n");
    close(follows(&m, "b"), 1.0 / 3.0, 1e-9);
}

#[test]
fn a_pinion_slides_a_rack_and_a_rack_turns_a_pinion() {
    let parts = "part pinion material PLA {\n  g = gear(teeth: 20, module: 1.5, h: 6, backlash: 0.2)\n}\npart bar material PLA {\n  r = rack(teeth: 20, module: 1.5, h: 6) at {y: -15}\n}\n";
    let mm = 15.0 * std::f64::consts::PI / 180.0;
    let m = evaluate(&format!("{parts}assembly {{\n  pinion hinge +z at {{}} range [-90, 90]\n  bar gear pinion\n}}\n"));
    close(follows(&m, "bar"), mm, 1e-9);
    assert_eq!(m.inputs.len(), 1);
    // Sliding the other way along the same line counts the other way.
    let m = evaluate(&format!("{parts}assembly {{\n  pinion hinge +z at {{}}\n  bar slide -x gear pinion range [-10, 12]\n}}\n"));
    close(follows(&m, "bar"), -mm, 1e-9);
    let i = input(&m, "pinion");
    assert!(!i.endless, "a rack runs out");
    close(i.range.1, 10.0 / mm, 0.01);
    let m = evaluate(&format!("{parts}assembly {{\n  bar slide +x range [-10, 12]\n  pinion hinge +z at {{}} gear bar\n}}\n"));
    close(follows(&m, "pinion"), 1.0 / mm, 1e-9);
}

#[test]
fn a_compound_gear_is_driven_by_one_and_drives_by_the_other() {
    let src = |c: &str| {
        format!("part a material PLA {{\n  g = gear(teeth: 12, module: 1, h: 5, backlash: 0.2)\n}}\npart b material PLA {{\n  big = gear(teeth: 36, module: 1, h: 5) at {{x: 24}} spin 5\n  small = add gear(teeth: 10, module: 1, h: 6, backlash: 0.2) at {{x: 24, z: 5}}\n}}\npart c material PLA {{\n  g = gear(teeth: 40, module: 1, h: 5) at {{x: 49, z: 6}} spin 4.5\n}}\nassembly {{\n  a hinge +z at {{}} continuous\n  b gear a\n  {c}\n}}\n")
    };
    for c in ["c gear b", "c gear b.small"] {
        let m = evaluate(&src(c));
        close(follows(&m, "b"), -1.0 / 3.0, 1e-9);
        close(follows(&m, "c"), -0.25, 1e-9);
    }
    let m = evaluate(&src("c gear b.tiny"));
    assert!(msgs(&m).iter().any(|s| s.contains("`b.tiny` is not a gear") && s.contains("`b.small`")), "{:#?}", msgs(&m));
}

#[test]
fn a_cam_lifts_a_linkage() {
    // An off-centre disc under a slide that carries one end of a link; the link swings an arm.
    let src = "part shaft material PLA {\n  cam = cylinder(d: 20, h: 6) at {x: 4}\n}\npart lift material PLA {\n  foot = box(6, 40, h: 6) at {y: 34.5, x: 0}\n}\npart arm material PLA {\n  bar = box(40, 6, h: 4) at {x: 20, y: 60, z: 8}\n}\npart link material PLA {\n  bar = box(6, 30, h: 4) at {x: 0, y: 47, z: 14}\n}\nassembly {\n  shaft hinge +z at {} continuous\n  lift slide +y cam shaft\n  link hinge +z at {x: 0, y: 40} on lift\n  arm hinge +z at {x: 40, y: 60}\n  link hinge +z at {x: 0, y: 60} on arm\n}\n";
    let m = evaluate(src);
    let i = input(&m, "shaft");
    assert!(i.endless, "{i:?} {:#?}", msgs(&m));
    assert_eq!(i.moves, ["lift", "link", "arm"], "{:#?}", msgs(&m));
    let moves = Moves { joints: &m.joints, cycles: &m.cycles };
    let a = |v: f64| moves.values("shaft", v)["arm"];
    let (lo, hi) = (0..36).map(|k| a(k as f64 * 10.0)).fold((f64::MAX, f64::MIN), |(l, h), x| (l.min(x), h.max(x)));
    assert!(hi - lo > 5.0, "the arm swings {lo}..{hi}");
    close(a(50.0), a(410.0), 0.05);
}

#[test]
fn what_turns_together_is_not_in_the_way_where_it_is_built() {
    // The motor and the crank's gear mesh and turn together, the crank on a loop: neither is a
    // still part the other runs into.
    let m = evaluate(&geared_linkage("continuous"));
    assert!(!has(&m, "W0570") && !has(&m, "W0720"), "{:#?}", msgs(&m));
}

fn note(m: &Model, code: &str) -> String {
    m.notes.iter().filter(|n| n.code == code).map(|n| n.text.clone()).collect::<Vec<_>>().join("\n")
}

#[test]
fn a_linkage_that_needs_many_turns_of_its_input_is_followed_until_it_repeats() {
    // The motor turns three times for one of the crank: after one turn nothing is back yet.
    let m = evaluate(&(geared_linkage("continuous") + "check cycle(motor)\n"));
    let c = &m.checks[0];
    assert_eq!(c.pass, Some(true), "{c:?}");
    assert!(!c.detail.contains("does not return"), "{}", c.detail);
    assert!(c.detail.contains("turns back"), "{}", c.detail);
}

#[test]
fn a_slide_the_linkage_moves_needs_no_range_and_a_free_one_does() {
    let crank = |range: &str| {
        format!("part crank material PLA {{\n  b = box(30, 6, h: 4) at {{x: 10}}\n}}\npart rod material PLA {{\n  b = box(60, 6, h: 4) at {{x: 50, z: 5}}\n}}\npart slider material PLA {{\n  b = box(10, 10, h: 4) at {{x: 80, z: 10}}\n}}\nassembly {{\n  crank hinge +z continuous\n  rod hinge +z at {{x: 20}} on crank\n  rod hinge +z at {{x: 80}} on slider\n  slider slide +x{range}\n}}\n")
    };
    let m = evaluate(&crank(""));
    assert!(!has(&m, "E0574"), "{:#?}", msgs(&m));
    let j = m.joints.iter().find(|j| j.part == "slider").unwrap();
    close(j.range.0, -40.0, 0.2);
    close(j.range.1, 0.0, 0.2);
    let m = evaluate("part a material PLA {\n  b = box(9, 9, h: 9)\n}\nassembly {\n  a slide +x\n}\n");
    assert!(m.diags.iter().any(|d| d.code == "E0574" && d.message.contains("`a`") && d.fix.is_some()), "{:#?}", msgs(&m));
    assert!(!note(&m, "N0300").contains("moves freely"), "{}", note(&m, "N0300"));
}

#[test]
fn teeth_that_clash_are_told_once() {
    let pair = |spin: &str| format!("part g material PLA {{\n  t = gear(teeth: 12, module: 1.5, h: 5, backlash: 0.2)\n}}\npart k material PLA {{\n  t = gear(teeth: 24, module: 1.5, h: 5) at {{x: 27}}{spin}\n}}\nassembly {{\n  g hinge +z continuous\n  k gear g\n}}\n");
    let m = evaluate(&pair(""));
    let bad: Vec<_> = msgs(&m).into_iter().filter(|t| ["W0520", "W0570", "W0710"].iter().any(|c| t.starts_with(c))).collect();
    assert_eq!(bad.len(), 1, "{bad:#?}");
    assert!(bad[0].starts_with("W0710") && bad[0].contains("spin 7.5"), "{bad:#?}");
    // As it says: they run.
    let m = evaluate(&pair(" spin 7.5"));
    assert!(!["W0520", "W0570", "W0710"].iter().any(|c| has(&m, c)), "{:#?}", msgs(&m));
    assert!(note(&m, "N0300").contains("hits nothing"), "{}", note(&m, "N0300"));
}

#[test]
fn what_is_fixed_to_a_fixed_part_turns_with_the_shaft() {
    let m = evaluate(
        "part shaft material PLA {\n  b = cylinder(d: 8, h: 20)\n}\npart crank material PLA {\n  b = box(30, 8, h: 4) at {x: 11, z: 20}\n}\npart knob material PLA {\n  b = cylinder(d: 8, h: 12) at {x: 22, z: 24}\n}\nassembly {\n  shaft hinge +z continuous\n  crank with shaft\n  knob with crank\n}\ncheck right(knob, pose: \"shaft=180\") <= 0\n",
    );
    assert!(!m.diags.iter().any(|d| d.code.starts_with('E')), "{:#?}", msgs(&m));
    let at = loops::pose(&m, &[("shaft".into(), 90.0)]).unwrap();
    close(at["shaft"], 90.0, 1e-9);
    assert_eq!(m.inputs.len(), 1, "{:?}", m.inputs);
    let i = input(&m, "shaft");
    assert!(i.moves.iter().any(|p| p == "knob") || m.joints[0].carries.iter().any(|p| p == "knob"), "{i:?} {:?}", m.joints[0].carries);
}

#[test]
fn a_gear_on_a_motors_own_shaft_does_not_run_into_the_motor() {
    let m = evaluate(
        "part motor reference {\n  body = std.tt_motor(\"TT\")\n}\npart g material PLA {\n  t = gear(teeth: 16, module: 1.5, h: 5) at {z: 19.5}\n  hole = cut box(5.7, 3.9, h: 30) at {z: 10}\n}\nassembly {\n  g hinge +z continuous\n}\n",
    );
    assert!(!has(&m, "W0570"), "{:#?}", msgs(&m));
    assert!(note(&m, "N0300").contains("hits nothing"), "{}", note(&m, "N0300"));
}

#[test]
fn what_stops_a_movement_is_named() {
    // A drawer that comes against the back of its case at 0 and against a lip at 20.
    let m = evaluate(
        "part case material PLA {\n  floor = box(60, 20, h: 3)\n  back = add box(4, 20, h: 13) at {x: -28}\n  lip = add box(4, 20, h: 13) at {x: 28}\n}\npart drawer material PLA {\n  b = box(32, 18, h: 8) at {x: -10, z: 3.2}\n}\nassembly {\n  drawer slide +x range [0, 20]\n}\n",
    );
    let n = note(&m, "N0300");
    assert!(n.contains("stopped at 0 mm") && n.contains("20 mm"), "{n}\n{:#?}", msgs(&m));
    assert!(!n.contains("nothing stops it"), "{n}");
}

/// Two 12-tooth bevels at right angles, one on a shaft with a hub behind its teeth.
fn bevels(hub: &str, trim: &str) -> String {
    format!("part a material PLA {{\n  g = bevel_gear(teeth: 12, module: 2.25, mate: 12, face: 6, backlash: 0.2) at {{z: 13.5}} along -z spin 15\n}}\npart b material PLA {{\n  g = bevel_gear(teeth: 12, module: 2.25, mate: 12, face: 6) at {{x: -13.5}} along +x\n  hub = add {hub} at {{x: -13.5}} along -x\n{trim}}}\nassembly {{\n  a hinge +z continuous\n  b hinge +x gear a\n}}\ncheck meshes(a.g, b.g)\n")
}

#[test]
fn a_hub_that_runs_into_the_other_gears_teeth_is_named_once() {
    let m = evaluate(&bevels("cone(21, 10, h: 5.5)", ""));
    assert_eq!(m.checks[0].pass, Some(true), "{:?}", m.checks);
    assert!(m.diags.iter().all(|d| !["W0520", "W0570", "W0710"].contains(&d.code)), "{:#?}", msgs(&m));
    let m = evaluate(&bevels("cylinder(d: 27, h: 7.5)", ""));
    let bad: Vec<_> = msgs(&m).into_iter().filter(|t| ["W0520", "W0570", "W0710"].iter().any(|c| t.starts_with(c))).collect();
    assert_eq!(bad.len(), 1, "{bad:#?}");
    assert!(bad[0].starts_with("W0710") && bad[0].contains("`b.hub`") && bad[0].contains("beside their teeth"), "{bad:#?}");
}

#[test]
fn gears_whose_teeth_are_gone_do_not_mesh() {
    // Placed right, but a later feature turned the teeth off.
    let m = evaluate(&bevels("cone(21, 10, h: 5.5)", "  trim = intersect cylinder(d: 14, h: 40) at {x: -30} along +x\n"));
    let c = &m.checks[0];
    assert_eq!(c.pass, Some(false), "{c:?}");
    assert!(c.detail.contains("do not reach each other"), "{}", c.detail);
}

#[test]
fn a_gear_fixed_to_a_shaft_drives_as_the_shaft_turns() {
    // `a` has the teeth and `ax` the joint, and `b` two gears of which one meshes.
    let m = evaluate(
        "part ax material PLA {\n  b = cylinder(d: 5, h: 5) at {z: 6}\n}\npart a material PLA {\n  g = gear(teeth: 20, module: 1.5, h: 5, backlash: 0.2)\n}\npart b material PLA {\n  g = gear(teeth: 30, module: 1.5, h: 5) at {x: 37.5} spin 6\n  low = add gear(teeth: 10, module: 1.5, h: 5) at {x: 37.5, z: 5}\n}\npart c material PLA {\n  g = gear(teeth: 20, module: 1.5, h: 5, backlash: 0.2) at {x: 60, z: 5} spin 9\n}\nassembly {\n  ax hinge +z continuous\n  a with ax\n  b gear a\n  c gear b\n}\n",
    );
    assert!(!m.diags.iter().any(|d| d.code.starts_with('E') || d.code == "W0570" || d.code == "W0710"), "{:#?}", msgs(&m));
    close(follows(&m, "b"), -2.0 / 3.0, 1e-9);
    close(follows(&m, "c"), -0.5, 1e-9);
    assert!(note(&m, "N0300").contains("hits nothing"), "{}", note(&m, "N0300"));
    // Tooth on tooth, told of the part with the teeth.
    let m = evaluate("part ax material PLA {\n  b = cylinder(d: 5, h: 5) at {z: 6}\n}\npart a material PLA {\n  g = gear(teeth: 20, module: 1.5, h: 5, backlash: 0.2)\n}\npart b material PLA {\n  g = gear(teeth: 30, module: 1.5, h: 5) at {x: 37.5}\n}\nassembly {\n  ax hinge +z continuous\n  a with ax\n  b gear a\n}\n");
    let bad: Vec<_> = msgs(&m).into_iter().filter(|t| ["W0520", "W0570", "W0710"].iter().any(|c| t.starts_with(c))).collect();
    assert!(bad.len() == 1 && bad[0].contains("`b` and `a`") && bad[0].contains("spin 6"), "{bad:#?}");
}

#[test]
fn what_is_round_about_the_axis_is_asked_once_and_a_key_all_round() {
    // A shaft standing in a bore on its floor: round, so it touches the same way all round.
    let src = |more: &str, still: &str| {
        format!("part base material PLA {{\n  b = box(40, 40, h: 20)\n  bore = cut cylinder(d: 10.4, h: 30) at {{z: 5}}\n{still}}}\npart shaft material PLA {{\n  s = cylinder(d: 10, h: 30) at {{z: 5}}\n{more}}}\nassembly {{\n  shaft hinge +z continuous\n}}\n")
    };
    let m = evaluate(&src("", ""));
    assert!(!has(&m, "W0570") && note(&m, "N0300").contains("hits nothing"), "{:#?}", msgs(&m));
    // A key on it that meets a post beside the bore a quarter of a turn on, and only there.
    let (key, post) = ("  key = add box(10, 3, h: 4) at {x: 8, z: 22}\n", "  post = add cylinder(d: 4, h: 6) at {x: 0, y: 11, z: 20}\n");
    let m = evaluate(&src(key, post));
    let hit = m.diags.iter().find(|d| d.code == "W0570").unwrap_or_else(|| panic!("{:#?}", msgs(&m)));
    assert!(hit.message.contains("`shaft.key`") && hit.message.contains("`base.post`"), "{}", hit.message);
    assert!(!hit.message.contains("all the way round"), "{}", hit.message);
    // A collar too wide for the bore: into it at every angle.
    let m = evaluate(&src("  collar = add cylinder(d: 14, h: 4) at {z: 10}\n", ""));
    let hit = m.diags.iter().find(|d| d.code == "W0570").unwrap_or_else(|| panic!("{:#?}", msgs(&m)));
    assert!(hit.message.contains("all the way round"), "{}", hit.message);
}

/// One turn of a crank behind a reduction is a few degrees of what it drives: the note says how
/// much was looked at, and the range it gives covers the whole turn.
#[test]
fn the_motion_note_says_how_far_a_slow_part_was_turned() {
    let src = "part a material PLA {\n  g = gear(teeth: 12, module: 2, h: 6, backlash: 0.2)\n}\npart b material PLA {\n  g = gear(teeth: 48, module: 2, h: 6) at {x: 60, y: 0, z: 0} spin 3.75\n}\nassembly {\n  a hinge +z at {x: 0, y: 0, z: 0} continuous\n  b gear a\n}\n";
    let note = |src: &str| {
        let m = evaluate(src);
        assert_eq!(m.errors(), 0, "{:#?}", msgs(&m));
        m.notes.iter().find(|n| n.text.starts_with("motion:")).map(|n| n.text.clone()).unwrap_or_else(|| panic!("{:#?}", msgs(&m)))
    };
    let n = note(src);
    assert!(n.contains("checked over 3 turns of `a`, in which `b` turns only 270°: with `range [0, 1440]` on `a`"), "{n}");
    let n = note(&src.replace("continuous", "range [0, 1440]"));
    assert!(!n.contains("turns only"), "{n}");
    // Two to one: two turns are looked at without asking.
    let n = note(&src.replace("teeth: 48", "teeth: 24").replace("x: 60", "x: 36").replace("spin 3.75", "spin 7.5"));
    assert!(n.ends_with("checked over 2 turns of `a`"), "{n}");
}

/// A gear that did not build is not "not made with a gear shape" as well.
#[test]
fn a_gear_that_failed_is_told_once() {
    let m = evaluate("part a material PLA {\n  g = gear(teeth: 12, module: 2, h: 6)\n}\npart b material PLA {\n  g = gear(teeth: 24, module: 2, h: 6, chamfer: 3) at {x: 36, y: 0, z: 0}\n}\nassembly {\n  a hinge +z continuous\n  b gear a\n}\n");
    assert!(has(&m, "E0680") && !has(&m, "E0713"), "{:#?}", msgs(&m));
}

/// Two wheels made by one component that starts with a bevel gear.
fn component_bevels(hub: &str) -> String {
    format!(
        "component wheel(turn: 0) {{\n  g = bevel_gear(teeth: 16, module: 1.5, mate: 16, face: 5, backlash: 0.15) spin turn\n  hub = add cylinder({hub}) along -z\n}}\npart a material PLA {{\n  g = wheel(turn: 0) at {{x: 0, y: 0, z: -12}}\n}}\npart b material PLA {{\n  g = wheel(turn: 11.25) at {{x: 12, y: 0, z: 0}} along -x\n}}\nassembly {{\n  a hinge +z at {{x: 0, y: 0, z: 0}} continuous\n  b gear a\n}}\ncheck meshes(a.g, b.g)\n"
    )
}

/// A gear that is the first line of a component is a gear of the part that uses the component.
#[test]
fn a_gear_in_a_component_turns_its_mate() {
    let m = evaluate(&component_bevels("d: 10, h: 6"));
    assert_eq!(m.errors(), 0, "{:#?}", msgs(&m));
    assert!((follows(&m, "b").abs() - 1.0).abs() < 1e-9);
    assert!(m.checks.iter().all(|c| c.pass == Some(true)), "{:#?}", m.checks);
    assert!(!has(&m, "W0710") && !has(&m, "W0570") && !has(&m, "W0520"), "{:#?}", msgs(&m));
}

/// How far a gear turns with one whose teeth are not known is not guessed: the motion is not
/// checked (it took minutes of clashes that were not there) and not said to be free.
#[test]
fn motion_waits_for_a_gear_that_is_not_known() {
    let m = evaluate("part a material PLA {\n  g = gear(teeth: 12, module: 2, h: 6)\n}\npart b material PLA {\n  g = cylinder(d: 48, h: 6) at {x: 36, y: 0, z: 0}\n}\nassembly {\n  a hinge +z continuous\n  b gear a\n}\n");
    assert!(has(&m, "E0713") && !has(&m, "W0570"), "{:#?}", msgs(&m));
    assert!(m.notes.iter().any(|n| n.text.contains("not checked, since how `b` turns with it is not known")), "{:#?}", msgs(&m));
}

/// A gear turned through one that stands still (its line not written yet) is told in a moment:
/// the teeth run into each other all the way, which a few steps show.
#[test]
fn a_gear_turned_through_a_still_one_is_told_soon() {
    let src = component_bevels("d: 10, h: 6").replace("  b gear a\n", "");
    let t = std::time::Instant::now();
    let m = evaluate(&src);
    let told: Vec<_> = m.diags.iter().filter(|d| d.code == "W0570").collect();
    assert!(told.len() == 1 && told[0].message.contains("`a` runs into `b`"), "{:#?}", msgs(&m));
    assert!(t.elapsed().as_secs() < 30, "{:?}", t.elapsed());
}

/// Between the steps a loop is solved at, its parts are where they belong: a crank and slider,
/// against the formula, to a ten-thousandth of a millimetre.
#[test]
fn a_loop_is_exact_between_its_steps() {
    let src = "part crank material PLA {\n  c = cylinder(d: 6, h: 3)\n}\npart rod material PLA {\n  c = cylinder(d: 6, h: 3) at {x: 10, y: 0, z: 4}\n}\npart piston material PLA {\n  c = cylinder(d: 6, h: 3) at {x: 40, y: 0, z: 8}\n}\nassembly {\n  crank hinge +z at {x: 0, y: 0, z: 0} continuous\n  rod hinge +z at {x: 10, y: 0, z: 0} on crank\n  piston slide +x\n  rod hinge +z at {x: 40, y: 0, z: 0} on piston\n}\n";
    let m = evaluate(src);
    assert_eq!(m.errors(), 0, "{:#?}", msgs(&m));
    let moves = Moves { joints: &m.joints, cycles: &m.cycles };
    for k in 0..200 {
        let v = 1.37 + 1.79 * f64::from(k);
        let t = v.to_radians();
        let want = 10.0 * t.cos() + (900.0 - (10.0 * t.sin()).powi(2)).sqrt() - 40.0;
        close(moves.values("crank", v)["piston"], want, 1e-4);
    }
}

/// A sun (20 teeth), a planet (16) on a carrier and a ring (52) round them, with the joint lines
/// given.
fn planets(joints: &str) -> Model {
    let src = "part sun material PLA {\n  g = gear(teeth: 20, module: 1, h: 6, backlash: 0.2)\n}\npart planet material PLA {\n  g = gear(teeth: 16, module: 1, h: 6, backlash: 0.2) at {x: 18} spin 180/16\n  bore = cut hole(d: 5.6) on g.top through\n}\npart ring material PLA {\n  g = ring_gear(teeth: 52, module: 1, h: 6, rim: 4, backlash: 0.2) at {x: 0, y: 0, z: 0} spin 0\n}\npart carrier material PLA {\n  plate = cylinder(d: 44, h: 4) at {z: 7}\n  pin = add cylinder(d: 5, h: 6) at {x: 18, z: 1}\n}\n";
    evaluate(&format!("{src}assembly {{\n{joints}}}\n"))
}

/// A planet that rolls round a gear standing still, or one that turns, gets its ratio from the
/// teeth, as gears on fixed axes do.
#[test]
fn a_gear_on_a_carrier_is_turned_by_its_teeth() {
    // Round a sun that stands still, and in a ring that does.
    let on = "  carrier hinge +z at {x: 0, y: 0} continuous\n  planet hinge +z at {x: 18, y: 0} on carrier";
    let m = planets(&format!("{on} gear sun\n"));
    assert_eq!(m.errors(), 0, "{:#?}", msgs(&m));
    close(follows(&m, "planet"), 20.0 / 16.0, 1e-9);
    // (The ring is not turned with it, so the planet's teeth do run into the ring's.)
    let m = planets(&format!("{on} gear ring\n  sun hinge +z at {{x: 0, y: 0}} gear planet\n"));
    assert_eq!(m.errors(), 0, "{:#?}", msgs(&m));
    close(follows(&m, "planet"), -52.0 / 16.0, 1e-9);
    close(follows(&m, "sun"), 1.0 + 52.0 / 20.0, 1e-9);
    assert_eq!(m.inputs.len(), 1, "{:?}", m.inputs);
    assert!(!m.diags.iter().any(|d| d.code == "W0570" && d.message.contains("`sun`")), "{:#?}", msgs(&m));
    // Axes that point the other way change signs only.
    let m = planets("  carrier hinge +z at {x: 0, y: 0} continuous\n  planet hinge -z at {x: 18, y: 0} on carrier gear ring\n  sun hinge -z at {x: 0, y: 0} gear planet\n");
    close(follows(&m, "planet"), 52.0 / 16.0, 1e-9);
    close(follows(&m, "sun"), -(1.0 + 52.0 / 20.0), 1e-9);
}

/// The sun turned by hand, the carrier and the planets after it: the planet by the teeth, for one
/// unit of the carrier, whatever the order of the lines.
#[test]
fn a_planet_goes_with_a_sun_that_turns() {
    let m = planets("  planet hinge +z at {x: 18, y: 0} on carrier gear sun\n  carrier hinge +z at {x: 0, y: 0} follows sun ratio 1/(1 + 52/20)\n  sun hinge +z at {x: 0, y: 0} continuous\n");
    assert_eq!(m.errors(), 0, "{:#?}", msgs(&m));
    let moves = Moves { joints: &m.joints, cycles: &m.cycles };
    let v = moves.values("sun", 36.0);
    close(v["carrier"], 10.0, 1e-9);
    // In the carrier's frame the sun turned 26°: the planet 26 * 20/16 the other way.
    close(v["planet"], -26.0 * 20.0 / 16.0, 1e-9);
}

#[test]
fn a_gear_on_a_carrier_that_cannot_be_worked_out_is_told_why() {
    let e = |m: &Model| m.diags.iter().find(|d| d.code == "E0713").unwrap_or_else(|| panic!("{:#?}", msgs(m))).message.clone();
    // Two hands: a differential.
    let m = planets("  sun hinge +z at {x: 0, y: 0} continuous\n  carrier hinge +z at {x: 0, y: 0} continuous\n  planet hinge +z at {x: 18, y: 0} on carrier gear sun\n");
    assert!(e(&m).contains("`sun` and `carrier` each move by themselves"), "{:#?}", msgs(&m));
    // A carrier that turns about another point leaves the still gear.
    let m = planets("  carrier hinge +z at {x: 5, y: 0} continuous\n  planet hinge +z at {x: 18, y: 0} on carrier gear sun\n");
    assert!(e(&m).contains("`sun` is not on the axis `carrier` turns about"), "{:#?}", msgs(&m));
    // Fixed to what it rides on.
    let m = planets("  carrier hinge +z at {x: 0, y: 0} continuous\n  sun with carrier\n  planet hinge +z at {x: 18, y: 0} on carrier gear sun\n");
    assert!(e(&m).contains("`sun` is fixed to `carrier`"), "{:#?}", msgs(&m));
}

/// Tooth on tooth on a carrier is told with the turn that cures it.
#[test]
fn a_planet_tooth_on_tooth_is_told_its_spin() {
    let src = "part sun material PLA {\n  g = gear(teeth: 20, module: 1, h: 6, backlash: 0.2)\n}\npart planet material PLA {\n  g = gear(teeth: 16, module: 1, h: 6, backlash: 0.2) at {x: 18} spin SPIN\n}\npart carrier material PLA {\n  plate = cylinder(d: 44, h: 4) at {z: 7}\n}\nassembly {\n  carrier hinge +z at {x: 0, y: 0} continuous\n  planet hinge +z at {x: 18, y: 0} on carrier gear sun\n}\n";
    let m = evaluate(&src.replace("SPIN", "0"));
    let d = m.diags.iter().find(|d| d.code == "W0710").unwrap_or_else(|| panic!("{:#?}", msgs(&m)));
    assert!(d.fix.as_deref().unwrap().contains("add `spin "), "{:#?}", msgs(&m));
    assert!(m.diags.len() == 1, "told once: {:#?}", msgs(&m));
    let m = evaluate(&src.replace("SPIN", "180/16"));
    assert!(m.diags.is_empty(), "{:#?}", msgs(&m));
}
