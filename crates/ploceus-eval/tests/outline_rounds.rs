//! Fillets round flat outlines whose sides are curved and meet at sharp corners (spline walls,
//! two arcs, involute teeth): one rolling-ball band round the whole outline, its rounds
//! meeting in a mitre at each corner.

use ploceus_eval::{Model, digest, evaluate};

fn built(src: &str) -> Model {
    let m = evaluate(src);
    let d = digest(&m, src, "t.weave");
    assert_eq!(m.errors(), 0, "{d}");
    assert!(d.contains("the solids are valid"), "{d}");
    m
}

fn volume(m: &Model) -> f64 {
    ploceus_kernel::mass_props(m.parts[0].body.as_ref().expect("body")).volume
}

#[test]
fn a_polygon_with_a_spline_side_rounds_along_its_top() {
    let src = "part p material PLA {\n  s = polygon([0,0],[8,0],spline([14,36],[32,56],[65,65]),[92,68],[92,76,3],[0,76,3],h: 28)\n  r = fillet s.top.edges 1.5\n}\n";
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
    let src = "part p material PLA {\n  a = cylinder(d: 30, h: 10)\n  b = cut cylinder(d: 20, h: 30) at {x: 18, z: -5}\n  r = fillet a.top.edges 2\n}\n";
    let m = built(src);
    let plain = volume(&evaluate(&src.replace("  r = fillet a.top.edges 2\n", "")));
    let took = plain - volume(&m);
    assert!((took - 79.91).abs() < 0.05, "took {took} mm³");
}

#[test]
fn a_gear_with_a_hub_and_a_bore_rounds_its_teeth_last() {
    // Gear, hub, bore, then the teeth rounded: the hub stands on the face being rounded and
    // the bore runs through both. The round goes under the hub, its foot is filled with the
    // same radius, and the bore is as it was. (It was refused, its fix line naming a helical
    // gear.)
    let plain = "part p material PLA {\n  g = gear(teeth: 18, module: 2, h: 8)\n  hub = add cylinder(d: 16, h: 6) at {z: 8}\n  bore = cut hole(d: 5) on hub.top through\n}\n";
    let src = plain.replace("through\n", "through\n  r = fillet g.top.edges 0.5\n");
    let m = built(&src);
    let no_bore = built(&src.replace("  bore = cut hole(d: 5) on hub.top through\n", ""));
    let bore = std::f64::consts::PI * 2.5 * 2.5 * 14.0;
    assert!((volume(&no_bore) - volume(&m) - bore).abs() < 1e-3, "{} {}", volume(&no_bore), volume(&m));
    // The teeth's round less the hub's foot filled: (1 - pi/4) r^2 round 2 pi (8 + 0.22 r).
    let took = volume(&evaluate(plain)) - volume(&m);
    assert!(took > 8.0 && took < 12.0, "took {took} mm³");
}

#[test]
fn a_teardrop_of_one_spline_run_rounds_and_cuts() {
    let src = "part p material PLA {\n  s = polygon([0,0], spline([20,-6],[40,0]), spline([20,12],[0,0]), h: 10)\n  r = fillet s.top.edges 1\n  k = cut box(100, 100, h: 5) at {z: -4}\n}\n";
    let m = built(src);
    assert!(volume(&m) > 0.0);
}

#[test]
fn a_round_along_a_tight_spline_run_builds() {
    // The canal face along the run is fitted piece by piece where it bends (it was fitted
    // uniformly finer everywhere: 1.5 s to build and check; the kernel's tests count the
    // pieces).
    let src = "part p material PLA {\n  s = polygon([0,0], spline([10,-6],[20,0]), spline([30,6],[40,0]), [40,20], [0,20], h: 10)\n  r = fillet s.top.edges 1\n}\n";
    built(src);
}
