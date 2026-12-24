//! Shells whose wall follows position (`shell <faces> 2..4 along z`): each wall varies
//! continuously across its face, closed forms for boxes and round parts; and walls too thick
//! for the part (E0546) name the two faces they meet between, with a thickness that builds.

use ploceus_eval::{Model, digest, evaluate};
use std::f64::consts::PI;

fn ok(src: &str) -> Model {
    let m = evaluate(src);
    assert_eq!(m.errors(), 0, "{}", digest(&m, src, "t.weave"));
    m
}
fn volume(m: &Model) -> f64 {
    ploceus_kernel::mass_props(m.parts[0].body.as_ref().unwrap()).volume
}
fn valid(m: &Model) {
    let v = ploceus_kernel::validate(m.parts[0].body.as_ref().unwrap());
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
        let src = format!("part p material PLA {{\n  b = box(40, 20, h: 10)\n  s = shell b.top {lo}..{hi} along z\n}}\n");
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
    let src = "part p material PLA {\n  b = box(40, 30, h: 20)\n  s = shell 3..5 along x\n}\n";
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
    let src = "part p material PLA {\n  c = cylinder(d: 30, h: 20)\n  s = shell c.top 2..4 along z\n}\n";
    let m = ok(src);
    valid(&m);
    let cavity = integral(|z| PI * (13.0 - 0.1 * z).powi(2), 2.0, 20.0);
    let want = PI * 15.0 * 15.0 * 20.0 - cavity;
    assert!((volume(&m) - want).abs() < 1e-6 * want, "{} against {want}", volume(&m));
}

#[test]
fn a_range_needs_a_direction_and_the_fix_builds() {
    let src = "part p material PLA {\n  b = box(40, 20, h: 10)\n  s = shell b.top 2..4\n}\n";
    let m = evaluate(src);
    let d = m.diags.iter().find(|d| d.code == "E0547").unwrap_or_else(|| panic!("{}", digest(&m, src, "t.weave")));
    let line = d.fix.as_deref().unwrap().split('`').nth(1).unwrap().to_string();
    assert_eq!(line, "s = shell b.top 2..4 along z");
    ok(&src.replace("s = shell b.top 2..4", &line));
    // A curved face whose axis does not run along the law is refused, not built wrong.
    let src = "part p material PLA {\n  c = cylinder(d: 30, h: 20)\n  s = shell c.top 2..4 along x\n}\n";
    let m = evaluate(src);
    assert!(m.errors() > 0, "{}", digest(&m, src, "t.weave"));
}

#[test]
fn walls_as_thick_as_the_part_name_the_faces_and_a_thickness_that_builds() {
    for (line, gap) in [("s = shell b.top 12", "20 mm apart"), ("s = shell b.top 10", "20 mm apart"), ("s = shell 6", "10 mm apart")] {
        let src = format!("part p material PLA {{\n  b = box(40, 20, h: 10)\n  {line}\n}}\n");
        let m = evaluate(&src);
        let d = m.diags.iter().find(|d| d.code == "E0546").unwrap_or_else(|| panic!("{line}: {}", digest(&m, &src, "t.weave")));
        assert!(d.message.contains(gap), "{line}: {}", d.message);
        let fix = d.fix.as_deref().unwrap();
        let new = fix.split('`').nth(1).unwrap();
        let m = ok(&src.replace(line, new));
        valid(&m);
    }
    // With the law too.
    let src = "part p material PLA {\n  b = box(40, 20, h: 10)\n  s = shell b.top 6..12 along z\n}\n";
    let m = evaluate(src);
    let d = m.diags.iter().find(|d| d.code == "E0546").unwrap_or_else(|| panic!("{}", digest(&m, src, "t.weave")));
    let new = d.fix.as_deref().unwrap().split('`').nth(1).unwrap().to_string();
    assert!(new.contains("along z"), "{new}");
    ok(&src.replace("s = shell b.top 6..12 along z", &new));
}

/// The fix line of the first `code` diagnostic, applied to `src` in place of `line`, builds
/// clean and hollows the part.
fn fix_builds(src: &str, line: &str, code: &str) -> String {
    let m = evaluate(src);
    let d = m.diags.iter().find(|d| d.code == code).unwrap_or_else(|| panic!("{line}: {}", digest(&m, src, "t.weave")));
    let new = d.fix.as_deref().unwrap().split('`').nth(1).unwrap().to_string();
    let before = {
        let m0 = evaluate(&src.replace(&format!("  {line}\n"), ""));
        volume(&m0)
    };
    let m = ok(&src.replace(line, &new));
    valid(&m);
    assert!(volume(&m) < before - 1.0, "{new}: hollowed nothing");
    d.message.clone()
}

#[test]
fn walls_that_fill_the_whole_part_are_refused_not_left_solid() {
    // A 3 mm plate shelled 3 or 3.5 thick with its top open: the floor reaches the open top,
    // so the kernel would keep it solid; that is E0546, not a shell that does nothing.
    for line in ["s = shell b.top 3.5", "s = shell b.top 3", "s = shell b.top 3..2 along z"] {
        let src = format!("part p material PLA {{\n  b = box(60, 40, h: 3)\n  {line}\n}}\n");
        let msg = fix_builds(&src, line, "E0546");
        assert!(msg.contains("3 mm apart"), "{line}: {msg}");
    }
}

#[test]
fn a_round_part_thinner_than_two_walls_is_e0546() {
    // A 10 mm rod: walls of 6 meet at its axis.
    for line in ["s = shell c.top 6", "s = shell c.top 2..6 along z"] {
        let src = format!("part p material PLA {{\n  c = cylinder(d: 10, h: 40)\n  {line}\n}}\n");
        let msg = fix_builds(&src, line, "E0546");
        assert!(msg.contains("`c.side` is 10 mm across"), "{line}: {msg}");
    }
}

#[test]
fn a_hole_across_the_law_offers_one_thickness_that_builds() {
    let src = "part p material PLA {\n  b = box(40, 20, h: 30)\n  h1 = cut hole(d: 6) on b.side(+x) through\n  s = shell b.top 2..3 along z\n}\n";
    let m = evaluate(src);
    let d = m.diags.iter().find(|d| d.code == "E0520").unwrap_or_else(|| panic!("{}", digest(&m, src, "t.weave")));
    let fix = d.fix.as_deref().unwrap();
    assert!(fix.contains("move `h1` after the shell"), "{fix}");
    let new = fix.split('`').nth(1).unwrap();
    ok(&src.replace("s = shell b.top 2..3 along z", new));
}

#[test]
fn law_shells_on_other_axes_match_closed_forms() {
    // Along y: the ±y walls 2 and 3, the x walls and the floor t(y) = 2 + (y + 10) / 20.
    let m = ok("part p material PLA {\n  b = box(40, 20, h: 30)\n  s = shell b.top 2..3 along y\n}\n");
    valid(&m);
    let t = |y: f64| 2.0 + (y + 10.0) / 20.0;
    let want = 24000.0 - integral(|y| (40.0 - 2.0 * t(y)) * (30.0 - t(y)), -8.0, 7.0);
    assert!((volume(&m) - want).abs() < 1e-6 * want, "{} against {want}", volume(&m));
    // A cup thinning upward: 4 at the floor to 2 at the rim.
    let m = ok("part p material PLA {\n  c = cylinder(d: 60, h: 80)\n  s = shell c.top 4..2 along z\n}\n");
    let want = PI * 900.0 * 80.0 - integral(|z| PI * (26.0 + z / 40.0).powi(2), 4.0, 80.0);
    assert!((volume(&m) - want).abs() < 1e-6 * want, "{} against {want}", volume(&m));
}
