//! Fillets round flat outlines whose sides are curved and meet at sharp corners (spline walls,
//! two arcs, involute teeth): one rolling-ball band round the whole outline, its rounds
//! meeting in a mitre at each corner.

use panda_eval::{Model, digest, evaluate};

fn built(src: &str) -> Model {
    let m = evaluate(src);
    let d = digest(&m, src, "t.panda");
    assert_eq!(m.errors(), 0, "{d}");
    assert!(d.contains("the solids are valid"), "{d}");
    m
}

fn volume(m: &Model) -> f64 {
    panda_kernel::mass_props(m.parts[0].body.as_ref().expect("body")).volume
}

#[test]
fn a_polygon_with_a_spline_side_rounds_along_its_top() {
    let src = "part p {\n  s = polygon([0,0],[8,0],spline([14,36],[32,56],[65,65]),[92,68],[92,76,3],[0,76,3],h: 28)\n  r = fillet s.top.edges 1.5\n}\n";
    let m = built(src);
    let plain = volume(&evaluate(&src.replace("  r = fillet s.top.edges 1.5\n", "")));
    // (1 - pi/4) r^2 per mm of convex edge, less at the concave spline: the outline is about
    // 330 mm round.
    let took = plain - volume(&m);
    assert!(took > 100.0 && took < 0.483 * 330.0, "took {took} mm³");
}

#[test]
fn a_cylinder_bitten_by_a_larger_one_rounds_both_arcs() {
    // A d30 cylinder less a d20 one 18 mm off: the top outline is two arcs meeting at sharp
    // corners, the bite concave. The law (area moved in by d, integrated over the quarter
    // round) gives 79.91 mm³.
    let src = "part p {\n  a = cylinder(d: 30, h: 10)\n  b = cut cylinder(d: 20, h: 30) at {x: 18, z: -5}\n  r = fillet a.top.edges 2\n}\n";
    let m = built(src);
    let plain = volume(&evaluate(&src.replace("  r = fillet a.top.edges 2\n", "")));
    let took = plain - volume(&m);
    assert!((took - 79.91).abs() < 0.05, "took {took} mm³");
}
