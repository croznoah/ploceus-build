//! A point load near the free end of a deck held up by a rib: the stress spike under the load
//! is the load's (FEA spreads it over about one element), not a sharp inside edge's. It was
//! called a sharp inside edge (the rib's inside corners lie within two coarse elements), and
//! the "peak away from sharp inside edges" then came from nodes far from everything, below the
//! layer tension of the same solution: a safety factor 10x too high.

use panda_sim::fea::*;
use panda_sim::tetmesh::{prism_surface, P3};
use std::time::Duration;

fn tris_where(v: &[P3], t: &[[u32; 3]], f: impl Fn(P3) -> bool) -> Vec<u32> {
    t.iter().enumerate().filter(|(_, tri)| tri.iter().all(|&i| f(v[i as usize]))).map(|(i, _)| i as u32).collect()
}

/// Deck 70 x 4 mm (y, z) on a rib under its back end (y 57..63, down to z -20), 40 mm long in
/// x, printed with layers along z; held on the deck's front strip and the rib's foot.
fn deck(load_at: P3) -> FeaResult {
    let profile = [[0.0, 0.0], [57.0, 0.0], [57.0, -20.0], [63.0, -20.0], [63.0, 0.0], [70.0, 0.0], [70.0, 4.0], [0.0, 4.0]];
    // prism_surface extrudes the (x, y) outline along z: map (y, z, x) of the part onto it
    let (v0, t) = prism_surface(&profile, 0.0, 40.0);
    let v: Vec<P3> = v0.iter().map(|p| [p[2], p[0], p[1]]).collect();
    // the coordinate swap keeps the orientation (it is a cyclic permutation)
    let front = tris_where(&v, &t, |p| p[1] == 0.0);
    let foot = tris_where(&v, &t, |p| p[2] == -20.0);
    let problem = FeaProblem {
        vertices: v,
        triangles: t,
        material: Elastic::transversely_isotropic(3500.0, 0.36, 2800.0, 0.3, 1100.0, [0.0, 0.0, 1.0], 1240.0),
        supports: vec![Support::fixed("front", front), Support::fixed("foot", foot)],
        loads: vec![Load::point("speaker", load_at, [0.0, 0.0, -2.942])],
        options: FeaOptions { initial_tets: 4000, max_refinements: 2, budget: Duration::from_secs(60), ..Default::default() },
    };
    solve(&problem).unwrap()
}

#[test]
fn a_point_load_spike_is_not_a_sharp_inside_edge() {
    let r = deck([20.0, 66.0, 4.0]);
    let text = r.summary().join("\n");
    eprintln!("{text}");
    assert!(!r.singular_peak, "{text}");
    assert!(!text.contains("sharp inside edge"), "{text}");
    assert_eq!(r.peak_under_point_load.as_deref(), Some("speaker"), "{text}");
    assert!(text.contains("spread it over the face"), "{text}");
    // the reported peak is the solution's own, never below another stress figure of it
    let lt = r.max_layer_tension.unwrap();
    assert!(r.max_von_mises.value >= lt.value, "von Mises {:?} below layer tension {lt:?}", r.max_von_mises);
    assert!(r.max_von_mises.value >= r.max_principal.value * 0.9, "{text}");
}

#[test]
fn moving_the_load_a_millimetre_does_not_swing_the_peak() {
    let a = deck([20.0, 66.0, 4.0]).max_von_mises.value;
    let b = deck([21.0, 65.0, 4.0]).max_von_mises.value;
    assert!(a / b < 3.0 && b / a < 3.0, "{a} vs {b}");
}
