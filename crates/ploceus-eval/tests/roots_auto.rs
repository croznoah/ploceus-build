//! Automatic roots and drafts (`root: auto`, `draft auto`) on bosses, ribs and webs, and the
//! warning for a boss whose root is as tall as it (W0652), whose fix builds.

use ploceus_eval::{Model, digest, evaluate};
use std::f64::consts::PI;

fn ok(src: &str) -> Model {
    let m = evaluate(src);
    assert_eq!(m.errors(), 0, "{}", digest(&m, src, "t.weave"));
    m
}
fn delta(m: &Model, feat: &str) -> f64 {
    let fs = &m.parts[0].features;
    let i = fs.iter().position(|f| f.name == feat).unwrap();
    fs[i].volume.unwrap() - if i == 0 { 0.0 } else { fs[i - 1].volume.unwrap() }
}
fn codes(m: &Model) -> Vec<&'static str> {
    m.diags.iter().map(|d| d.code).collect()
}

/// A boss of radius `rr` and height `h` with a root round of `r`: Pappus on the round's
/// cross-section about the boss's axis.
fn boss_with_root(rr: f64, h: f64, r: f64) -> f64 {
    let area = (1.0 - PI / 4.0) * r * r;
    let xc = rr + r * (10.0 - 3.0 * PI) / (3.0 * (4.0 - PI));
    PI * rr * rr * h + 2.0 * PI * xc * area
}

#[test]
fn a_boss_root_auto_is_a_quarter_of_its_diameter_capped_by_its_height() {
    for &(d, h, r) in &[(8.0, 10.0, 2.0), (12.0, 6.0, 2.0), (6.0, 20.0, 1.5)] {
        let src = format!("part p material PLA {{\n  base = box(60, 40, h: 3)\n  b = add boss(d: {d}, h: {h}, root: auto) on base.top\n}}\n");
        let m = ok(&src);
        assert!(codes(&m).is_empty(), "{}", digest(&m, &src, "t.weave"));
        let got = delta(&m, "b");
        let want = boss_with_root(d / 2.0, h, r);
        assert!((got - want).abs() < 1e-6 * want, "d{d} h{h}: {got} against {want} (root {r})");
        assert!(m.parts[0].features[1].summary.contains(&format!("root auto r{r}")), "{}", m.parts[0].features[1].summary);
    }
}

#[test]
fn a_boss_drafted_auto_leans_one_degree() {
    let src = "part p material PLA {\n  base = box(60, 40, h: 3)\n  b = add boss(d: 8, h: 10) on base.top draft auto\n}\n";
    let m = ok(src);
    let (r0, h) = (4.0, 10.0);
    let r1 = r0 - h * 1f64.to_radians().tan();
    let want = PI * h / 3.0 * (r0 * r0 + r0 * r1 + r1 * r1);
    assert!((delta(&m, "b") - want).abs() < 1e-6 * want, "{} against {want}", delta(&m, "b"));
    // Any straight-sided shape takes it too.
    let src = "part p material PLA {\n  base = box(60, 40, h: 3)\n  post = add box(10, 10, h: 10) on base.top draft auto\n}\n";
    ok(src);
}

#[test]
fn ribs_and_webs_take_an_automatic_root() {
    let src = "part b material PLA {\n  base = box(40, 20, h: 3)\n  wall = add box(40, 3, h: 22) on base.top at {y: 8.5}\n  ribs = add rib(size: 10, t: 3, root: auto) between base.top and wall.side(-y)\n}\n";
    let m = ok(src);
    assert!(!codes(&m).contains(&"W0651"), "{}", digest(&m, src, "t.weave"));
    assert!(delta(&m, "ribs") > 150.0 + 0.1, "{}", delta(&m, "ribs"));
    let src = "part f material PLA {\n  base = box(60, 40, h: 4)\n  a = add box(4, 40, h: 30) on base.top at {x: -20}\n  b = add box(4, 40, h: 30) on base.top at {x: 20}\n  w = add web(t: 3, root: auto) between a.side(+x) and b.side(-x)\n}\n";
    let m = ok(src);
    assert!(!codes(&m).contains(&"W0651"), "{}", digest(&m, src, "t.weave"));
    assert!(delta(&m, "w") > 36.0 * 30.0 * 3.0);
}

#[test]
fn a_boss_whose_root_is_its_height_is_warned_with_a_fix_that_builds() {
    let src = "part p material PLA {\n  base = box(60, 40, h: 3)\n  b = add boss(d: 8, h: 2, root: 2) on base.top\n}\n";
    let m = ok(src);
    let w = m.diags.iter().find(|d| d.code == "W0652").unwrap_or_else(|| panic!("{}", digest(&m, src, "t.weave")));
    let fix = w.fix.clone().unwrap();
    let arg = fix.split('`').nth(1).unwrap();
    assert_eq!(arg, "root: 0.6");
    for fixed in [src.replace("root: 2", arg), src.replace("root: 2", "root: auto")] {
        let m = ok(&fixed);
        assert!(codes(&m).is_empty(), "{}", digest(&m, &fixed, "t.weave"));
    }
    // A root under the height is not warned.
    let m = ok(&src.replace("h: 2", "h: 6"));
    assert!(!codes(&m).contains(&"W0652"));
}

#[test]
fn an_automatic_root_shrinks_to_fit_beside_an_edge() {
    // Bosses 1 mm from a plate's edges: the usual r1.5 does not fit there, so `root: auto`
    // takes the largest smaller round that does, and says so; no W0651.
    let src = "part e material PLA {\n  body = box(60, 40, h: 6)\n  b = add boss(d: 6, h: 8, root: auto) on body.top at corners(52, 32)\n}\n";
    let m = ok(src);
    assert!(!codes(&m).contains(&"W0651"), "{}", digest(&m, src, "t.weave"));
    let line = &m.parts[0].features.iter().find(|f| f.name == "b").unwrap().summary;
    assert!(line.contains("where r1.5 does not fit"), "{line}");
    let r: f64 = line.split("(root r").nth(1).unwrap().split_whitespace().next().unwrap().parse().unwrap();
    assert!(r > 0.0 && r < 1.0, "{line}");
    // Rounded at that size: more than the plain bosses, less than four whole r1 roots in the open.
    let plain = ok(&src.replace(", root: auto", ""));
    assert!(delta(&m, "b") > delta(&plain, "b") + 1.0, "{} against {}", delta(&m, "b"), delta(&plain, "b"));
    // An explicit root that does not fit is still a warning (the agent chose that size).
    let m = ok(&src.replace("root: auto", "root: 1.5"));
    assert!(codes(&m).contains(&"W0651"), "{}", digest(&m, src, "t.weave"));
}

#[test]
fn a_root_beside_a_wall_runs_into_it_whole() {
    // Bosses 1 mm from a pocket's walls: the r1.5 root goes on into the walls. The fill left
    // outside them is 40.26 mm³ (summed ring by ring), 40.47 in the open.
    let src = "part e material PLA {\n  body = box(60, 40, h: 20)\n  cav = cut pocket(inset: 2, depth: 18) on body.top\n  b = add boss(d: 6, h: 8, root: auto) on cav.floor at corners(48, 28)\n}\n";
    let m = ok(src);
    assert!(codes(&m).is_empty(), "{}", digest(&m, src, "t.weave"));
    let filled = delta(&m, "b") - delta(&ok(&src.replace(", root: auto", "")), "b");
    assert!((filled - 40.26).abs() < 0.05, "{filled}");
}
