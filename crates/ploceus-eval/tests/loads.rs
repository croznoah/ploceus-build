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
    assert!(d.contains("loads (solved on every build by the reduced models: the `structural:` notes; checks run FEA)"), "{d}");
    assert!(d.contains("case main: 2 loads, 1 support; the loads add up to 39.613 N toward -z"), "{d}");
    assert!(d.contains("force 20 N at br.arm.top (50, 0, 5) toward -z on `br`"), "{d}");
    assert!(d.contains("fixed br.base.side(-x) on `br` (200 mm², 1 face, facing -x)"), "{d}");
    assert!(d.contains("force 19.613 N over br.base.top (800 mm², 1 face) toward -z on `br`"), "{d}");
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
