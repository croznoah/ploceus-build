//! Loads and supports in the language, resolved against the built geometry and stored as
//! typed load cases on the model (TODO 7.S1). Nothing is solved; the data must be right.

use ploceus_eval::loads::LoadKind;
use ploceus_eval::{Model, digest, evaluate};
use ploceus_geom::v3;

fn rendered(m: &Model, src: &str) -> String {
    m.diags.iter().map(|d| d.render(src, "t.weave")).collect()
}
fn close(a: f64, b: f64, tol: f64) {
    assert!((a - b).abs() <= tol, "{a} != {b}");
}

/// A 40 x 20 x 10 block standing on z = 0 with an 8 x 6 arm 30 long out of its +x side
/// (x 20..50, y -4..4, z 2..8).
const BRACKET: &str = "part br material PETG {\n  base = box(40, 20, h: 10)\n  arm = add box(8, 6, h: 30) on base.side(+x)\n}\n";

#[test]
fn pressure_on_a_face_adds_up_to_pressure_times_area() {
    let src = format!("{BRACKET}pressure 0.2 MPa on br.base.top\nfixed br.base.bottom\n");
    let m = evaluate(&src);
    assert_eq!(m.errors(), 0, "{}", rendered(&m, &src));
    assert_eq!(m.loads.len(), 1);
    let c = &m.loads[0];
    assert_eq!(c.name, "main");
    let l = &c.loads[0];
    assert_eq!(l.kind, LoadKind::Pressure);
    assert_eq!(l.part, "br");
    let f = l.faces.as_ref().expect("faces");
    // The top is 40 x 20 (the arm grows from the side, below it): 800 mm².
    close(f.area, 800.0, 1e-6);
    close(f.normal.z, 1.0, 1e-9);
    close(f.centroid.z, 10.0, 1e-9);
    // 0.2 MPa on 800 mm² pushes 160 N down, into the block.
    let r = l.resultant();
    close(r.z, -160.0, 1e-6);
    close(r.x.abs() + r.y.abs(), 0.0, 1e-9);
    // The support: the bottom, 800 mm², facing -z.
    let s = &c.supports[0];
    close(s.faces.area, 800.0, 1e-6);
    close(s.faces.normal.z, -1.0, 1e-9);
    // Every triangle's normal points out of the part.
    assert!(f.normals.iter().all(|n| (n.z - 1.0).abs() < 1e-9));
}

#[test]
fn pressure_inside_a_closed_tube_balances() {
    // A tube's bore: pressure all round pushes outward on the walls and nets to nothing.
    let src = "part tank material PLA {\n  shell_ = tube(od: 30, id: 26, h: 40)\n}\npressure 0.5 MPa on tank.shell_.bore\nfixed tank.shell_.bottom\n";
    let m = evaluate(src);
    if m.errors() > 0 {
        // The tube's inner face may be named differently: list them in the failure.
        panic!("{}", rendered(&m, src));
    }
    let l = &m.loads[0].loads[0];
    let f = l.faces.as_ref().unwrap();
    // Bore area pi d h = pi * 26 * 40, to the mesh's chord tolerance.
    close(f.area, std::f64::consts::PI * 26.0 * 40.0, 0.01 * f.area);
    assert!(l.resultant().length() < 1e-6 * f.area, "{:?}", l.resultant());
}

#[test]
fn a_force_at_a_face_and_a_weight_on_one() {
    let src = format!("{BRACKET}load 20 N at br.arm.top toward -z\nload 2 kg on br.base.top\nfixed br.base.side(-x)\n");
    let m = evaluate(&src);
    assert_eq!(m.errors(), 0, "{}", rendered(&m, &src));
    let c = &m.loads[0];
    let (a, b) = (&c.loads[0], &c.loads[1]);
    assert_eq!((a.kind, a.spread), (LoadKind::Force, false));
    // The arm's top is its +x end (it grew out of base.side(+x)): its middle at x 50.
    close(a.point.x, 50.0, 1e-9);
    close(a.point.z, 5.0, 1e-9);
    assert_eq!(a.direction, v3(0.0, 0.0, -1.0));
    close(a.magnitude, 20.0, 1e-12);
    // A mass is its weight, down, spread over the face.
    assert!(b.spread);
    close(b.magnitude, 2.0 * 9.80665, 1e-9);
    assert_eq!(b.direction, v3(0.0, 0.0, -1.0));
    let d = digest(&m, &src, "t.weave");
    assert!(d.contains("loads (the `structural:` notes say what the quick models make of them, where one fits; checks run FEA)"), "{d}");
    assert!(d.contains("case main: 2 loads, 1 support; the loads add up to 39.613 N toward -z"), "{d}");
    assert!(d.contains("force 20 N at br.arm.top (50, 0, 5) toward -z on `br`"), "{d}");
    assert!(d.contains("fixed br.base.side(-x) on `br` (200 mm², 1 face, facing -x)"), "{d}");
    assert!(d.contains("force 19.613 N over br.base.top (800 mm², 1 face, facing +z) toward -z on `br`"), "{d}");
}

#[test]
fn a_force_on_a_face_and_a_torque_go_the_way_they_say() {
    let src = format!("{BRACKET}load 50 N on br.arm.top toward -x\ntorque 2 N*m on br.arm.top around +x\nfixed br.base.bottom\n");
    let m = evaluate(&src);
    assert_eq!(m.errors(), 0, "{}", rendered(&m, &src));
    let c = &m.loads[0];
    assert_eq!(c.loads[0].direction, v3(-1.0, 0.0, 0.0));
    assert_eq!(c.loads[1].kind, LoadKind::Torque);
    assert_eq!(c.loads[1].direction, v3(1.0, 0.0, 0.0));
    close(c.loads[1].magnitude, 2000.0, 1e-9);
    // `around` sets the axis.
    let src = format!("{BRACKET}torque 300 N*mm on br.arm.top around -z\nfixed br.base.bottom\n");
    let m = evaluate(&src);
    assert_eq!(m.loads[0].loads[0].direction, v3(0.0, 0.0, -1.0));
}

#[test]
fn a_point_is_put_on_the_nearest_surface() {
    let src = format!("{BRACKET}load 10 N at {{x: 0, y: 0, z: 10.4}} toward -z\nfixed br.base.bottom\n");
    let m = evaluate(&src);
    assert_eq!(m.errors(), 0, "{}", rendered(&m, &src));
    let l = &m.loads[0].loads[0];
    assert!(l.faces.is_none());
    close(l.point.z, 10.0, 1e-9);
    // Far from every part: a located error saying how far.
    let src = format!("{BRACKET}load 10 N at {{x: 0, y: 0, z: 60}} toward -z\nfixed br.base.bottom\n");
    let m = evaluate(&src);
    let r = rendered(&m, &src);
    assert!(r.contains("E0641") && r.contains("mm from the nearest part, `br`"), "{r}");
    // A point load needs a direction.
    let src = format!("{BRACKET}load 10 N at {{x: 0, y: 0, z: 10}}\nfixed br.base.bottom\n");
    let r = rendered(&evaluate(&src), &src);
    assert!(r.contains("which way does it push?") && r.contains("toward -z"), "{r}");
    // So does one on a face, and a torque its axis: neither is guessed. A weight goes down.
    for (line, offered) in [("load 10 N on br.arm.top", "toward -x"), ("load 10 N on br.base.top", "toward -z"), ("torque 1 N*m on br.arm.top", "around +x")] {
        let src = format!("{BRACKET}{line}\nfixed br.base.bottom\n");
        let r = rendered(&evaluate(&src), &src);
        assert!(r.contains("E0642") && r.contains(offered), "{r}");
        let src = format!("{BRACKET}{line} {offered}\nfixed br.base.bottom\n");
        assert_eq!(evaluate(&src).errors(), 0, "{src}");
    }
    let src = format!("{BRACKET}load 1 kg on br.arm.top\nfixed br.base.bottom\n");
    assert_eq!(evaluate(&src).errors(), 0, "{src}");
}

#[test]
fn self_weight_counts_every_made_part() {
    let src = format!("printer {{ infill: 100 }}\n{BRACKET}fixed br.base.bottom\ngravity\n");
    let m = evaluate(&src);
    assert_eq!(m.errors(), 0, "{}", rendered(&m, &src));
    let g = m.loads[0].gravity.as_ref().expect("gravity");
    close(g.accel.z, -9806.65, 1e-9);
    let (name, mass, _, mat) = &g.parts[0];
    // 40*20*10 + 8*6*30 = 9,440 mm³ of PETG at 1.27 g/cm³ = 11.9888 g.
    assert_eq!((name.as_str(), mat.as_str()), ("br", "PETG"));
    close(*mass * 1e6, 11.9888, 1e-9);
    // With infill, its walls and 15% of the rest: what `printed_mass` says too.
    let src = format!("printer {{ infill: 15 }}\n{BRACKET}fixed br.base.bottom\ngravity\ncheck printed_mass(br) >= 1 g\n");
    let m = evaluate(&src);
    let grams = m.loads[0].gravity.as_ref().unwrap().parts[0].1 * 1e6;
    let said: f64 = m.checks[0].detail.split(" is ").nth(1).unwrap().split(' ').next().unwrap().parse().unwrap();
    assert!(grams < 8.0 && (grams / said - 1.0).abs() < 0.02, "{grams} {}", m.checks[0].detail);
    let src = format!("{BRACKET}fixed br.base.bottom\ngravity 2 toward -y\n");
    let g = evaluate(&src).loads[0].gravity.clone().unwrap();
    close(g.accel.y, -2.0 * 9806.65, 1e-9);
}

#[test]
fn load_cases_share_the_supports() {
    let src = format!(
        "{BRACKET}fixed br.base.bottom\ngravity\nload 5 N at br.arm.top toward -z\nloadcase drop {{\n  load 100 N on br.arm.top toward -x\n}}\nloadcase hang {{\n  load 30 N at br.arm.top toward -z\n  fixed br.base.side(-x)\n}}\n"
    );
    let m = evaluate(&src);
    assert_eq!(m.errors(), 0, "{}", rendered(&m, &src));
    let names: Vec<&str> = m.loads.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names, ["main", "drop", "hang"]);
    let counts: Vec<(usize, usize, bool)> = m.loads.iter().map(|c| (c.loads.len(), c.supports.len(), c.gravity.is_some())).collect();
    assert_eq!(counts, [(1, 1, true), (1, 1, true), (1, 2, true)]);
    // Only named cases: no `main`.
    let src = format!("{BRACKET}fixed br.base.bottom\nloadcase a {{\n  load 1 N on br.arm.top toward -x\n}}\n");
    let m = evaluate(&src);
    assert_eq!(m.loads.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["a"]);
}

#[test]
fn bad_references_and_amounts_are_located_with_a_fix() {
    let cases: &[(&str, &[&str])] = &[
        ("load 20 N at br.arn toward -z\nfixed br.base.bottom\n", &["E0309", "did you mean `arm`?"]),
        ("load 20 N at br.arm.topp toward -z\nfixed br.base.bottom\n", &["E0641", "`br.arm` has no face `topp`", "did you mean `br.arm.top`? Its faces: ", "(`br.arm.top` faces +x)"]),
        ("load 0.2 MPa on br.arm.top toward -x\nfixed br.base.bottom\n", &["E0640", "`load` takes a force", "a pressure: `pressure 0.2 MPa on tank.inside`"]),
        ("pressure 20 N on br.arm.top\nfixed br.base.bottom\n", &["E0640", "`pressure` takes a pressure", "spread"]),
        ("load 20 N at br.arm.top toward 5 mm\nfixed br.base.bottom\n", &["E0642", "`toward` takes a direction"]),
        ("load 20 N at br.arm.top toward sideways\nfixed br.base.bottom\n", &["E0206", "unknown name `sideways`"]),
        ("load 20 N near br.arm.top\n", &["E0110", "`at` a point or face, `on` faces it spreads over"]),
        ("load 20 N at br.arm.top towards -z\n", &["E0110", "did you mean `toward`?"]),
        ("fixed\n", &["E0110", "fixed hook.screws", "rests hook.back"]),
        ("load 20 N on br.arm.top toward -x\n", &["W0640", "nothing holding the parts still", "fixed br."]),
        ("fixed {x: 0, y: 0, z: 0}\n", &["`fixed` holds faces, not a point"]),
        ("loadcase a {\n  load 1 N on br.arm.top toward -x\n}\nloadcase a {\n  load 2 N on br.arm.top toward -x\n}\nfixed br.base.bottom\n", &["E0643"]),
    ];
    for (lines, want) in cases {
        let src = format!("{BRACKET}{lines}");
        let m = evaluate(&src);
        let r = rendered(&m, &src);
        for w in *want {
            assert!(r.contains(w), "`{}` should give {w}:\n{r}", lines.trim());
        }
    }
    // `pressure` with a force gets the hint to spread a load.
    let src = format!("{BRACKET}pressure 20 N on br.arm.top\nfixed br.base.bottom\n");
    let r = rendered(&evaluate(&src), &src);
    assert!(r.contains("a force spread over faces is `load 20 N on <faces> toward -z`"), "{r}");
}

#[test]
fn a_face_a_later_feature_removed_is_refused() {
    let src = "part p material PLA {\n  a = box(20, 20, h: 10)\n  b = add box(10, 10, h: 5) on a.top\n  c = cut box(30, 30, h: 3) on b.top\n}\nload 5 N on p.b.top toward -z\nfixed p.a.bottom\n";
    let m = evaluate(src);
    let r = rendered(&m, src);
    assert!(r.contains("E0641") && r.contains("has no face `top` left in the finished part"), "{r}");
}

/// A name with one face of its own left and one that is level with a neighbour's went on the first alone, unsaid: a pocket was
/// pressed on its walls and not on its floor, and of two pads only on the one that stood by itself.
#[test]
fn what_is_level_with_a_neighbour_is_loaded_beside_what_is_not() {
    let area = |src: &str| {
        let m = evaluate(src);
        assert_eq!(m.errors(), 0, "{}", rendered(&m, src));
        m.loads[0].loads[0].faces.as_ref().expect("faces").area
    };
    let block = "part p material s355 {\n  block = box(140, 80, h: 30)\n  room1 = cut box(20, 30, h: 27) at {x: -50, y: 0, z: 3}\n  room2 = cut box(100, 60, h: 27) at {x: 9, y: 0, z: 3}\n}\nfixed p.block.side(-x)\n";
    // The floor, 100 x 60, and the walls less the 1 mm by 30 that the rooms meet over.
    let walls = 2.0 * (100.0 + 60.0) * 27.0 - 30.0 * 27.0;
    close(area(&format!("{block}pressure 0.5 MPa on p.room2\n")), 6000.0 + walls, 40.0);
    let pads = "part p material s355 {\n  beam = box(200, 20, h: 14) at {x: 100, y: 0, z: 0}\n  stop = add box(10, 20, h: 10) at {x: 180, y: 0, z: 14}\n  pads = add box(10, 20, h: 10) on beam.top at row(2, 140)\n}\nfixed p.beam.side(-x)\n";
    close(area(&format!("{pads}load 1000 N on p.pads.top toward -z\n")), 400.0, 0.1);
}

/// The stretch of an arm that stands at an angle was the upright box round it: half its load lay on the plate beside its root.
#[test]
fn a_level_face_that_lies_askew_is_not_guessed() {
    let src = |turn: &str, z: &str| format!("part p material s355 {{\n  plate = box(60, 200, h: 12) at {{x: -30, y: 0, z: 0}}\n  arm = add box(140, 14, h: {z}) at {{x: 40, y: 40, z: 0}}{turn}\n}}\nfixed p.plate.side(-x)\nload 1000 N on p.arm.top toward -z\n");
    for (turn, z) in [(" spin 45", "12"), ("", "12"), (" spin 45", "12.02")] {
        let m = evaluate(&src(turn, z));
        assert_eq!(m.errors(), 0, "{turn} {z}: {:?}", m.diags);
        close(m.loads[0].loads[0].faces.as_ref().expect("faces").area, 1960.0, 1.0);
        close(m.loads[0].loads[0].point.x, 40.0, 0.05);
    }
}

/// Whose a stretch of a shared face is was told by the boxes of the features there. An audit found a dozen ways round that, each a
/// part that passed with its load or its hold beside where it belongs.
#[test]
fn a_name_takes_the_outline_it_was_made_with() {
    let made = |parts: &str, line: &str| { let src = format!("{parts}\n{line}\n"); let m = evaluate(&src); (m.errors() == 0).then(|| m.loads[0].loads.first().and_then(|l| l.faces.as_ref()).map_or_else(|| m.loads[0].supports[0].faces.area, |f| f.area)).ok_or_else(|| rendered(&m, &src)) };
    let is = |parts: &str, line: &str, area: f64| { let got = made(parts, line).unwrap_or_else(|e| panic!("{e}")); assert!((got - area).abs() < 0.002 * area, "{line}: {got} for {area}") };
    let beam = "  beam = box(200, 20, h: 14) at {x: 100, y: 0, z: 0}\n";
    let part = |more: &str| format!("part p material s355 {{\n{more}}}");
    // One copy of several that touch, or that a rail joins.
    is(&part(&format!("{beam}  pads = add box(40, 20, h: 5) at [{{x: 170, y: 0, z: 14}}, {{x: 130, y: 0, z: 14}}]\n")), "load 1000 N on p.pads[1].top toward -z", 800.0);
    let feet = part("  feet = box(20, 20, h: 10) at [{x: 10, y: 0, z: 0}, {x: 190, y: 0, z: 0}]\n  rail = add box(160, 2, h: 10) at {x: 100, y: 0, z: 0}\n");
    is(&feet, "fixed p.feet[1].bottom", 400.0);
    is(&feet, "fixed p.feet.bottom", 800.0);
    // The far one of two treads, level with a block.
    is(&part(&format!("{beam}  tip = add box(10, 20, h: 5) at {{x: 195, y: 0, z: 14}}\n  step = add polygon([0, 0], [170, 0], [170, 5], [20, 5], [20, 10], [0, 10], h: 20) at {{x: 20, y: 10, z: 14}} along -y\n")), "load 1000 N on p.step.side(+z) toward -z", 3400.0);
    // An outline with a corner out of it.
    is(&part("  pad = polygon([0, -10], [200, -10], [200, 10], [180, 10], [180, -8], [0, -8], h: 14) at {x: 0, y: 0, z: 0}\n  fill = add box(180, 18, h: 14) at {x: 90, y: 1, z: 0}\n"), "load 1000 N on p.pad.top toward -z", 760.0);
    // What a component is made of.
    is("component lever(l) {\n  bar = box(l, 20, h: 14) at {x: l/2, y: 0, z: 0}\n  tip = add box(20, 30, h: 14) at {x: l - 10, y: 0, z: 0}\n}\npart p material s355 {\n  a = lever(200)\n}", "load 1000 N on p.a.tip.top toward -z", 600.0);
    // A word cut in a round face after that; a part turned; and one bent.
    let pads = format!("{beam}  stop = add box(10, 20, h: 10) at {{x: 180, y: 0, z: 14}}\n  pads = add box(10, 20, h: 10) on beam.top at row(2, 140)\n");
    is(&part(&format!("{pads}  boss = add cylinder(d: 18, h: 40) at {{x: 100, y: 0, z: 14}}\n  words = cut text(\"AB\", 8, depth: 0.5) on boss.side at {{angle: 270, z: 20}}\n")), "load 1000 N on p.pads.top toward -z", 400.0);
    is(&part(&format!("{pads}  curl = bend(20, toward: +z, at: 100)\n")), "load 1000 N on p.pads.top toward -z", 400.0);
    // A foot that is all of the face it shares with the web on it: nothing to warn of.
    let foot = part("  web = box(60, 10, h: 40) at {x: 0, y: 0, z: 0}\n  foot = add box(100, 40, h: 8) at {x: 0, y: 0, z: 0}\n");
    let m = evaluate(&format!("{foot}\nrests p.foot.bottom\nload 100 N on p.web.top toward -z\n"));
    assert!(!m.diags.iter().any(|d| d.code == "W0641") && (m.loads[0].supports[0].faces.area - 4000.0).abs() < 1.0, "{:?}", m.diags);
    // And a stretch where only the neighbour is.
    let beside = made(&foot, "load 100 N on p.web.bottom within x 40..50 toward -z");
    assert!(beside.as_ref().is_err_and(|e| e.contains("Level with it is `p.foot.bottom`")), "{beside:?}");
    // An arm at an angle, level with a plate that grooves cut in three: all of it but the groove across it.
    is(&part("  plate = box(60, 120, h: 10) at {x: -30, y: 0, z: 0}\n  arm = add box(100, 10, h: 10) at {x: 0, y: 0, z: 0} spin 45\n  g1 = cut box(60, 1, h: 1) at {x: -30, y: 8, z: 9}\n  g2 = cut box(60, 1, h: 1) at {x: -30, y: -8, z: 9}\n"), "load 1000 N on p.arm.top toward -z", 1000.0 - 10.0 * 2.0f64.sqrt());
    // Round ones: the tip of a crank, one that is half on its hub, and a ring.
    let crank = |x: f64| part(&format!("  hub = cylinder(d: 18, h: 9) at {{x: 0, y: 0, z: 0}}\n  arm = add box({x}, 8, h: 9) at {{x: {}, y: 0, z: 0}}\n  tip = add cylinder(d: 13, h: 9) at {{x: {x}, y: 0, z: 0}}\n", x / 2.0));
    for x in [35.0, 9.0] {
        let (src, disc) = (crank(x), 169.0 * std::f64::consts::PI / 4.0);
        let got = made(&src, "load 20 N on p.tip.top toward -z").unwrap_or_else(|e| panic!("{e}"));
        assert!((0.985..1.002).contains(&(got / disc)), "{x}: {got} for {disc}");
    }
    let got = made(&part("  plate = box(60, 60, h: 5) at {x: 0, y: 0, z: 0}\n  ring = add tube(od: 40, id: 20, h: 5) at {x: 20, y: 0, z: 0}\n"), "load 20 N on p.ring.top toward -z").unwrap_or_else(|e| panic!("{e}"));
    assert!((0.985..1.01).contains(&(got / (300.0 * std::f64::consts::PI))), "{got}");
}

/// Of two features' faces that look opposite ways, one got nothing, and passed as if it were not loaded.
#[test]
fn a_face_that_does_not_face_the_push_is_told() {
    let src = |on: &str| format!("part p material s355 {{\n  back = box(20, 20, h: 50) at {{x: -10, y: 0, z: 0}}\n  a = add box(100, 20, h: 9) at {{x: 50, y: 0, z: 36}}\n  b = add box(100, 20, h: 5) at {{x: 50, y: 0, z: 5}}\n  slot = cut box(10, 8, h: 9) at {{x: 80, y: 0, z: 36}}\n}}\nfixed p.back.side(-x)\nload 400 N on {on}\n");
    let said = |on: &str| evaluate(&src(on)).diags.iter().find(|d| d.code == "E0641").map(|d| d.message.clone());
    assert!(said("p.a.top, p.b.bottom toward -z").expect("it is refused").contains("`p.b.bottom` does not face this push"));
    assert_eq!(said("p.a.top, p.b.top toward -z"), None);
    // What sits in a slot pushes on one side of it.
    assert_eq!(said("p.slot.side(+y), p.slot.side(-y) toward +y"), None);
}

/// The way into a slanted face is told as it can be typed in. (`toward -z tilted 20° toward +x`, as the digest says it to be read, was an
/// error of its own.)
#[test]
fn the_way_into_a_slanted_face_can_be_typed_in_as_told() {
    let of = |way: &str| ploceus_eval::evaluate(&format!("part w material PETG {{ b = polygon([0, 0], [40, 0], [40, 10], [0, 25], h: 20) at {{x: 0, y: 0, z: 0}} along +y }}\nfixed w.b.side(1)\nload 10 N on w.b.side(3) {way}\ncheck safety_factor(w) >= 1\n"));
    let fix = of("").diags.iter().find(|d| d.code == "E0642").and_then(|d| d.fix.clone()).expect("asks which way");
    let way = fix.split('`').nth(1).expect("a way in backquotes");
    assert!(way.starts_with("toward ["), "{fix}");
    let m = of(way);
    assert_eq!(m.errors(), 0, "{way}: {:?}", m.diags.iter().map(|d| &d.message).collect::<Vec<_>>());
    assert!(!m.diags.iter().any(|d| d.code == "W0654"), "{way} only drags on it");
}
