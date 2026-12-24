//! Textures on round faces that go only part of the way round (a D-shaped shaft, half a
//! cylinder or cone): copies go where the face is, and none off it.

use ploceus_eval::{Model, digest, evaluate};

fn ok(src: &str) -> Model {
    let m = evaluate(src);
    assert_eq!(m.errors(), 0, "{}", digest(&m, src, "t.weave"));
    for p in &m.parts {
        let v = ploceus_kernel::validate(p.body.as_ref().unwrap());
        assert!(v.problems.is_empty(), "{}: {:?}", p.name, v.problems);
    }
    m
}
fn summary<'a>(m: &'a Model, part: usize, feat: &str) -> &'a str {
    &m.parts[part].features.iter().find(|f| f.name == feat).unwrap().summary
}
fn count(s: &str, word: &str) -> usize {
    s.split(": ").nth(1).and_then(|r| r.split_whitespace().next()).and_then(|n| n.parse().ok()).unwrap_or_else(|| panic!("no count of {word} in {s}"))
}

#[test]
fn a_d_shaped_shaft_is_knurled_where_it_is_round() {
    let whole = ok("part s material PLA {\n  c = cylinder(d: 20, h: 30)\n  grip = cut knurl(pitch: 2, depth: 0.4) on c.side\n}\n");
    let d = ok("part s material PLA {\n  c = cylinder(d: 20, h: 30)\n  flat = cut box(30, 30, h: 40) at {x: 0, y: 23, z: -5}\n  grip = cut knurl(pitch: 2, depth: 0.4) on c.side\n}\n");
    let (n_whole, n_d) = (count(summary(&whole, 0, "grip"), "grooves"), count(summary(&d, 0, "grip"), "grooves"));
    // The flat takes 2 acos(8/10) of the way round (73.7 degrees): about a fifth of the grooves.
    let frac = n_d as f64 / n_whole as f64;
    let open = 1.0 - 2.0 * (0.8f64).acos() / std::f64::consts::TAU;
    assert!(n_d < n_whole && (frac - open).abs() < 0.06, "{n_d} of {n_whole}: {frac} against {open}");
    assert!(summary(&d, 0, "grip").contains("part of the way round"), "{}", summary(&d, 0, "grip"));
    // No groove touches the flat: the flat face keeps its area.
    let flat_area = |m: &Model| {
        let b = m.parts[0].body.as_ref().unwrap();
        (0..b.faces.len()).filter(|&i| b.faces[i].tag.feature == "flat").map(|i| ploceus_kernel::face_area_centroid(b, ploceus_kernel::FaceId(i as u32)).0).sum::<f64>()
    };
    let plain = ok("part s material PLA {\n  c = cylinder(d: 20, h: 30)\n  flat = cut box(30, 30, h: 40) at {x: 0, y: 23, z: -5}\n}\n");
    assert!((flat_area(&d) - flat_area(&plain)).abs() < 1e-6, "{} against {}", flat_area(&d), flat_area(&plain));
}

#[test]
fn half_a_cylinder_and_half_a_cone_take_dimples_bumps_and_grooves() {
    let src = "part half material PLA {\n  c = cylinder(d: 30, h: 20)\n  cut1 = cut box(40, 40, h: 30) at {x: 0, y: -20, z: -5}\n  bumps = add bumps(d: 2, h: 0.6) on c.side\n}\npart dots material PLA {\n  c = cylinder(d: 30, h: 20) at {x: 40}\n  cut1 = cut box(40, 40, h: 30) at {x: 40, y: -20, z: -5}\n  dots = cut dimples(d: 2.5, depth: 0.5) on c.side\n}\npart cone material PLA {\n  k = cone(d1: 30, d2: 20, h: 20) at {x: 80}\n  cut1 = cut box(40, 40, h: 30) at {x: 80, y: -20, z: -5}\n  grip = cut knurl(pitch: 2, depth: 0.5) on k.side\n}\n";
    let m = ok(src);
    // Everything stays on the half that is there (y >= 0).
    for (i, f) in [(0, "bumps"), (1, "dots"), (2, "grip")] {
        let r = &m.parts[i].features.iter().find(|x| x.name == f).unwrap();
        let (lo, _) = r.extent.unwrap();
        assert!(lo.y > 0.0, "{f}: {lo:?}");
    }
    let whole = ok("part half material PLA {\n  c = cylinder(d: 30, h: 20)\n  bumps = add bumps(d: 2, h: 0.6) on c.side\n}\n");
    let (a, b) = (count(summary(&m, 0, "bumps"), "bumps"), count(summary(&whole, 0, "bumps"), "bumps"));
    assert!((a as f64 / b as f64 - 0.5).abs() < 0.08, "{a} of {b}");
}

#[test]
fn a_diamond_knurl_on_a_round_face_builds_as_straight_grooves_do() {
    // Once refused (E0664): now two hands of helical grooves.
    let src = "part k material PLA {\n  c = cylinder(d: 20, h: 15)\n  grip = cut knurl(pitch: 2, depth: 0.4, angle: 30 deg) on c.side\n}\n";
    let m = ok(src);
    assert!(m.diags.iter().all(|d| d.code != "E0664"), "{}", digest(&m, src, "t.weave"));
    assert!(summary(&m, 0, "grip").contains("diamond"), "{}", summary(&m, 0, "grip"));
    ok(&src.replace(", angle: 30 deg", ""));
}
