//! Edge cases of units, the printer, loads and variants found when checking TODO 5.5, 8.1,
//! 7.S1 and 5.4 again with inputs their first tests did not try.

use ploceus_eval::loads::LoadKind;
use ploceus_eval::{Model, digest, evaluate};

fn rendered(m: &Model, src: &str) -> String {
    m.diags.iter().map(|d| d.render(src, "t.weave")).collect()
}

fn check(m: &Model, text: &str) -> (Option<bool>, String) {
    let c = m.checks.iter().find(|c| c.text == text).unwrap_or_else(|| panic!("no check `{text}`: {:?}", m.checks));
    (c.pass, c.detail.clone())
}

#[test]
fn a_temperature_is_not_scaled_and_negates_in_degc() {
    let src = "let t = 20 degC\n\
               check 2 * t > 0 degC\n\
               check t / 2 > 0 degC\n\
               check -t == -20 degC\n\
               check abs(-t) == 20 degC\n\
               check (t - 0 degC) * 2 == 40 K\n\
               check 0 degC + (t - 0 degC) * 2 == 40 degC\n";
    let m = evaluate(src);
    for t in ["2 * t > 0 degC", "t / 2 > 0 degC"] {
        let (pass, why) = check(&m, t);
        assert_eq!(pass, None, "{t}: {why}");
        assert!(why.contains("a temperature is a point on a scale"), "{why}");
    }
    for t in ["-t == -20 degC", "abs(-t) == 20 degC", "(t - 0 degC) * 2 == 40 K", "0 degC + (t - 0 degC) * 2 == 40 degC"] {
        assert_eq!(check(&m, t).0, Some(true), "{t}: {:?}", m.checks);
    }
}

#[test]
fn min_and_max_compare_like_kinds_only() {
    let src = "check min(3 N, 2 kg) == 3 N\ncheck max(1 kg, 3 N) > 9.8 N\ncheck max(2 mm, 1 cm) == 10 mm\ncheck min(5, 2 mm) == 2 mm\ncheck min(3 N, 2 mm) > 0\n";
    let m = evaluate(src);
    for t in ["min(3 N, 2 kg) == 3 N", "max(1 kg, 3 N) > 9.8 N", "max(2 mm, 1 cm) == 10 mm", "min(5, 2 mm) == 2 mm"] {
        assert_eq!(check(&m, t).0, Some(true), "{t}: {:?}", m.checks);
    }
    let (pass, why) = check(&m, "min(3 N, 2 mm) > 0");
    assert_eq!(pass, None);
    assert!(why.contains("a force") && why.contains("a length"), "{why}");
}

#[test]
fn a_check_on_a_misspelt_name_says_what_was_meant() {
    let src = "part a material PETG { b = box(5, 5, h: 5) }\ncheck material(PTEG).yield > 1 MPa\ncheck material.yeild > 1 MPa\n";
    let m = evaluate(src);
    assert!(check(&m, "material(PTEG).yield > 1 MPa").1.contains("did you mean `PETG`?"), "{:?}", m.checks);
    assert!(check(&m, "material.yeild > 1 MPa").1.contains("did you mean `.yield`?"), "{:?}", m.checks);
}

#[test]
fn the_bed_fix_names_a_side_that_fits_and_fits_bed_reads_print() {
    // Too tall standing; lying on its -y side it is 40 x 200 x 30 on a 250 x 250 x 60 bed.
    let src = "printer { bed: size(250, 250, 60) }\npart p material PLA {\n  b = box(40, 30, h: 200)\n}\ncheck fits_bed(p)\n";
    let m = evaluate(src);
    let r = rendered(&m, src);
    assert!(r.contains("W0620") && r.contains("`part p material PLA print: -y {` (40 x 200 x 30 mm on the bed, which fits)"), "{r}");
    assert_eq!(m.checks[0].pass, Some(false));
    // Printed that way, the warning goes and `fits_bed` passes.
    let src = src.replace("part p material PLA {", "part p material PLA print: -y {");
    let m = evaluate(&src);
    assert!(!m.diags.iter().any(|d| d.code == "W0620"), "{}", rendered(&m, &src));
    assert_eq!(m.checks[0].pass, Some(true), "{:?}", m.checks);
    // Printed on a side where it does not fit: `fits_bed` says how it lies, the fix says to
    // print it as modelled.
    let src = "printer { bed: size(200, 200, 50) }\npart p material PLA print: -y {\n  b = box(40, 80, h: 30)\n}\ncheck fits_bed(p)\n";
    let m = evaluate(src);
    let r = rendered(&m, src);
    assert!(r.contains("print it as modelled (remove `print: -y`)"), "{r}");
    assert_eq!(m.checks[0].pass, Some(false));
    assert!(m.checks[0].detail.contains("40 x 30 x 80 mm with its -y side down"), "{:?}", m.checks);
    // Too big every way: no side is offered.
    let src = "printer { bed: size(100, 100, 100) }\npart p material PLA {\n  b = box(150, 150, h: 150)\n}\n";
    let r = rendered(&evaluate(src), src);
    assert!(r.contains("it does not fit lying on any side") && !r.contains("print: -"), "{r}");
}

#[test]
fn a_variant_value_of_the_wrong_kind_is_an_error_where_it_is_written() {
    let src = "param wall = 2 mm in 0.5..5\npart p material PLA {\n  b = box(20, 20, h: wall)\n}\nvariant hot { wall: 3 MPa }\n";
    let m = evaluate(src);
    let r = rendered(&m, src);
    assert!(r.contains("E0402") && r.contains("`wall` is a length, got a pressure or stress") && r.contains("t.weave:5:21"), "{r}");
    // The variant keeps the param's own value and builds.
    assert_eq!(m.variants[0].parts[0].1, Some([20.0, 20.0, 2.0]));
}

#[test]
fn a_failing_variant_is_said_under_the_first_line() {
    let src = "param w = 30 in 10..100\npart p material PLA {\n  b = box(w, 20, h: 10)\n}\ncheck width(p) <= 50\nvariant big { w: 80 }\nvariant small { w: 20 }\n";
    let m = evaluate(src);
    assert_eq!(m.checks[0].pass, Some(true));
    let d = digest(&m, src, "t.weave");
    let head: Vec<&str> = d.lines().take(3).collect();
    assert!(head.iter().any(|l| *l == "variants: `big` 1 check FAILED (see variants below)"), "{d}");
    assert!(!head.iter().any(|l| l.contains("small")), "{d}");
    // All variants pass: no such line.
    let ok = src.replace("w: 80", "w: 40");
    let d = digest(&evaluate(&ok), &ok, "t.weave");
    assert!(!d.lines().any(|l| l.starts_with("variants: ")), "{d}");
}

#[test]
fn loads_add_up_in_closed_form() {
    // A 2 kg weight on a 40 x 20 top: 19.6133 N straight down, spread over 800 mm².
    // Self-weight: 40 x 20 x 10 of PLA (1.24 g/cm³) is 9.92 g.
    let src = "printer { infill: 100 }\npart s material PLA {\n  b = box(40, 20, h: 10)\n}\nfixed s.b.bottom\ngravity\nload 2 kg on s.b.top\ntorque 3 N*m on s.b.side(+x) around +x\n";
    let m = evaluate(src);
    assert_eq!(m.errors(), 0, "{}", rendered(&m, src));
    let c = &m.loads[0];
    assert_eq!(c.name, "main");
    let w = c.loads.iter().find(|l| l.kind == LoadKind::Force).unwrap();
    assert!((w.magnitude - 19.6133).abs() < 1e-9 && (w.direction.z + 1.0).abs() < 1e-12, "{w:?}");
    assert!((w.faces.as_ref().unwrap().area - 800.0).abs() < 1e-6);
    let t = c.loads.iter().find(|l| l.kind == LoadKind::Torque).unwrap();
    assert!((t.magnitude - 3000.0).abs() < 1e-9 && (t.direction.x - 1.0).abs() < 1e-12, "{t:?}");
    let g = c.gravity.as_ref().unwrap();
    let (_, mass, at, mat) = &g.parts[0];
    assert!((mass * 1e6 - 9.92).abs() < 1e-6 && mat == "PLA" && (at.z - 5.0).abs() < 1e-9, "{:?}", g.parts);
    assert_eq!(c.supports.len(), 1);
    assert!((c.supports[0].faces.area - 800.0).abs() < 1e-6);
    let d = digest(&m, src, "t.weave");
    assert!(d.contains("torque 3 N·m over s.b.side(+x)") && d.contains("the loads add up to 19.711 N toward -z"), "{d}");
}

#[test]
fn check_text_keeps_the_brackets_that_change_its_meaning() {
    let src = "let a = 3\ncheck (a - 1) * 2 == 4\ncheck a - (1 + 1) == 1\ncheck -(a - 4) == 1\ncheck a - 1 * 2 == 1\ncheck (a * 2) - 1 == 5\n";
    let m = evaluate(src);
    let texts: Vec<&str> = m.checks.iter().map(|c| c.text.as_str()).collect();
    assert_eq!(texts, ["(a - 1) * 2 == 4", "a - (1 + 1) == 1", "-(a - 4) == 1", "a - 1 * 2 == 1", "a * 2 - 1 == 5"]);
    assert!(m.checks.iter().all(|c| c.pass == Some(true)), "{:?}", m.checks);
}

#[test]
fn curved_faces_carry_their_exact_area() {
    // A round pocket 30 across and 45 deep: its walls cancel, its floor (π·15²) takes the push.
    let src = "part tank material PLA {\n  shell = cylinder(d: 40, h: 50)\n  inside = cut cylinder(d: 30, h: 45) on shell.top\n}\nfixed tank.shell.bottom\npressure 0.1 MPa on tank.inside\n";
    let m = evaluate(src);
    assert_eq!(m.errors(), 0, "{}", rendered(&m, src));
    let pi = std::f64::consts::PI;
    let l = &m.loads[0].loads[0];
    let f = l.faces.as_ref().unwrap();
    let exact = pi * 15.0 * 15.0 + pi * 30.0 * 45.0;
    assert!((f.area - exact).abs() < 1e-6 * exact, "{} vs {exact}", f.area);
    assert!((f.areas.iter().sum::<f64>() - exact).abs() < 1e-6 * exact);
    assert!(f.mesh_area() < exact && f.mesh_area() > 0.99 * exact);
    let r = l.resultant();
    assert!((r.z + 0.1 * pi * 225.0).abs() < 1e-6 && r.x.abs() < 1e-6 && r.y.abs() < 1e-6, "{r:?}");
    let s = &m.loads[0].supports[0].faces;
    assert!((s.area - pi * 400.0).abs() < 1e-6, "{}", s.area);
    // Two cases called `main`, and two `gravity` lines in one case, are errors.
    let src = "part s material PLA {\n  b = box(10, 10, h: 10)\n}\nfixed s.b.bottom\nload 5 N on s.b.top toward -z\nloadcase main {\n  gravity\n}\nloadcase drop {\n  gravity\n  gravity 2\n}\n";
    let m = evaluate(src);
    let r = rendered(&m, src);
    assert!(r.contains("`main` is the load case of the lines outside any `loadcase`") && r.contains("a load case has one `gravity` line"), "{r}");
    assert_eq!(m.loads.iter().filter(|c| c.name == "main").count(), 1);
}
