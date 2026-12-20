//! Shells whose wall follows position (`shell <faces> 2..4 along z`): each wall varies
//! continuously across its face, closed forms for boxes and round parts; and walls too thick
//! for the part (E0546) name the two faces they meet between, with a thickness that builds.

use panda_eval::{Model, digest, evaluate};
use std::f64::consts::PI;

fn ok(src: &str) -> Model {
    let m = evaluate(src);
    assert_eq!(m.errors(), 0, "{}", digest(&m, src, "t.panda"));
    m
}
fn volume(m: &Model) -> f64 {
    panda_kernel::mass_props(m.parts[0].body.as_ref().unwrap()).volume
}
fn valid(m: &Model) {
    let v = panda_kernel::validate(m.parts[0].body.as_ref().unwrap());
    assert!(v.problems.is_empty(), "{:?}", v.problems);
}

/// ∫ f over [a, b] (Simpson, exact for the cubics here).
fn integral(f: impl Fn(f64) -> f64, a: f64, b: f64) -> f64 {
    let n = 200;
    let h = (b - a) / n as f64;
    (0..n).map(|i| {
        let x = a + h * i as f64;
        h / 6.0 * (f(x) + 4.0 * f(x + h / 2.0) + f(x + h))
    }).sum()
}

#[test]
fn an_open_box_wall_grows_from_bottom_to_top() {
    // 40 x 20 x 10, walls from 2 at z 0 to 4 at z 10: t(z) = 2 + 0.2 z, the floor 2 thick.
    for &(lo, hi) in &[(2.0, 4.0), (4.0, 2.0), (1.0, 3.0)] {
        let src = format!("part p {{\n  b = box(40, 20, h: 10)\n  s = shell b.top {lo}..{hi} along z\n}}\n");
        let m = ok(&src);
        valid(&m);
        let t = |z: f64| lo + (hi - lo) * z / 10.0;
        let cavity = integral(|z| (40.0 - 2.0 * t(z)) * (20.0 - 2.0 * t(z)), lo, 10.0);
        let want = 40.0 * 20.0 * 10.0 - cavity;
        assert!((volume(&m) - want).abs() < 1e-6 * want, "{lo}..{hi}: {} against {want}", volume(&m));
        assert!(m.parts[0].features[1].summary.contains(&format!("shell {lo}..{hi} along z open b.top")), "{}", m.parts[0].features[1].summary);
    }
}

#[test]
fn a_closed_box_wall_grows_along_x() {
    // Closed, t(x) = 3 + 0.05 (x + 20) from 3 at x -20 to 5 at x 20: the inside's ends at
    // x = -20 + 3 and x = 20 - 5; across it, y and z walls of t(x).
    let src = "part p {\n  b = box(40, 30, h: 20)\n  s = shell 3..5 along x\n}\n";
    let m = ok(src);
    valid(&m);
    let t = |x: f64| 3.0 + 0.05 * (x + 20.0);
    let cavity = integral(|x| (30.0 - 2.0 * t(x)) * (20.0 - 2.0 * t(x)), -17.0, 15.0);
    let want = 40.0 * 30.0 * 20.0 - cavity;
    assert!((volume(&m) - want).abs() < 1e-6 * want, "{} against {want}", volume(&m));
}

#[test]
fn a_round_cup_wall_grows_into_a_cone() {
    // d30 h20, open on top, t(z) = 2 + 0.1 z: the inside a cone of radius 15 - t(z).
    let src = "part p {\n  c = cylinder(d: 30, h: 20)\n  s = shell c.top 2..4 along z\n}\n";
    let m = ok(src);
    valid(&m);
    let cavity = integral(|z| PI * (13.0 - 0.1 * z).powi(2), 2.0, 20.0);
    let want = PI * 15.0 * 15.0 * 20.0 - cavity;
    assert!((volume(&m) - want).abs() < 1e-6 * want, "{} against {want}", volume(&m));
}

#[test]
fn a_range_needs_a_direction_and_the_fix_builds() {
    let src = "part p {\n  b = box(40, 20, h: 10)\n  s = shell b.top 2..4\n}\n";
    let m = evaluate(src);
    let d = m.diags.iter().find(|d| d.code == "E0547").unwrap_or_else(|| panic!("{}", digest(&m, src, "t.panda")));
    let line = d.fix.as_deref().unwrap().split('`').nth(1).unwrap().to_string();
    assert_eq!(line, "s = shell b.top 2..4 along z");
    ok(&src.replace("s = shell b.top 2..4", &line));
    // A curved face whose axis does not run along the law is refused, not built wrong.
    let src = "part p {\n  c = cylinder(d: 30, h: 20)\n  s = shell c.top 2..4 along x\n}\n";
    let m = evaluate(src);
    assert!(m.errors() > 0, "{}", digest(&m, src, "t.panda"));
}

#[test]
fn walls_as_thick_as_the_part_name_the_faces_and_a_thickness_that_builds() {
    for (line, gap) in [("s = shell b.top 12", "20 mm apart"), ("s = shell b.top 10", "20 mm apart"), ("s = shell 6", "10 mm apart")] {
        let src = format!("part p {{\n  b = box(40, 20, h: 10)\n  {line}\n}}\n");
        let m = evaluate(&src);
        let d = m.diags.iter().find(|d| d.code == "E0546").unwrap_or_else(|| panic!("{line}: {}", digest(&m, &src, "t.panda")));
        assert!(d.message.contains(gap), "{line}: {}", d.message);
        let fix = d.fix.as_deref().unwrap();
        let new = fix.split('`').nth(1).unwrap();
        let m = ok(&src.replace(line, new));
        valid(&m);
    }
    // With the law too.
    let src = "part p {\n  b = box(40, 20, h: 10)\n  s = shell b.top 6..12 along z\n}\n";
    let m = evaluate(src);
    let d = m.diags.iter().find(|d| d.code == "E0546").unwrap_or_else(|| panic!("{}", digest(&m, src, "t.panda")));
    let new = d.fix.as_deref().unwrap().split('`').nth(1).unwrap().to_string();
    assert!(new.contains("along z"), "{new}");
    ok(&src.replace("s = shell b.top 6..12 along z", &new));
}
