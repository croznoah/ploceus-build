//! A point load near the free end of a deck held up by a rib: the stress spike under the load
//! is the load's (FEA spreads it over about one element), not a sharp inside edge's. It was
//! called a sharp inside edge (the rib's inside corners lie within two coarse elements), and
//! the "peak away from sharp inside edges" then came from nodes far from everything, below the
//! layer tension of the same solution: a safety factor 10x too high.

use ploceus_sim::fea::*;
use ploceus_sim::tetmesh::{prism_surface, P3};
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
        loads: vec![Load::Point { name: "speaker".into(), point: load_at, force: [0.0, 0.0, -2.942], radius: Some(0.8), over: Vec::new() }],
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

/// A point load pressing on the middle of a block's top. Spread over one element of each new
/// mesh, the stress under it grew with every refinement (refinement chases it: in the eval's
/// wall hook it went 6.8, 25, 32, 41, 51 MPa and outgrew the arm's real bending stress ten
/// times over, so a sound hook failed its safety factor). Spread over a patch of the first
/// mesh's size it settles as the mesh refines, and the note gives the patch.
fn block(refinements: usize) -> FeaResult {
    let profile = [[-15.0, -15.0], [15.0, -15.0], [15.0, 15.0], [-15.0, 15.0]];
    let (v, t) = prism_surface(&profile, 0.0, 10.0);
    let bottom = tris_where(&v, &t, |p| p[2] == 0.0);
    let problem = FeaProblem {
        vertices: v,
        triangles: t,
        material: Elastic::isotropic(2100.0, 0.38, 1270.0),
        supports: vec![Support::fixed("bottom", bottom)],
        loads: vec![Load::point("press", [0.0, 0.0, 10.0], [0.0, 0.0, -50.0])],
        options: FeaOptions { initial_tets: 1500, max_refinements: refinements, budget: Duration::from_secs(60), ..Default::default() },
    };
    solve(&problem).unwrap()
}

#[test]
fn refining_does_not_chase_a_point_load_spike() {
    let a = block(0);
    let b = block(3);
    let text = b.summary().join("\n");
    assert!(b.stats.refinements >= 1, "{text}");
    let (pa, pb) = (a.max_von_mises.value, b.max_von_mises.value);
    assert!(pb < 1.6 * pa, "{pa} MPa under the load on the first mesh, {pb} MPa after {} refinements\n{text}", b.stats.refinements);
    assert_eq!(b.peak_under_point_load.as_deref(), Some("press"), "{text}");
    let r = b.point_load_radius.expect("the patch radius");
    assert!(text.contains(&format!("{r:.1} mm in radius")), "{text}");
}

/// A fork of two 4.5 mm prongs 1 mm apart, a point load on one prong's top by the slot. The
/// patch a point load is spread over (about one element of the first mesh, here wider than the
/// slot) must stay on the surface it touches, not reach across the slot onto the other prong
/// (it put nearly half the load there).
#[test]
fn a_point_load_patch_does_not_jump_a_slot() {
    let fork = |radius: Option<f64>| {
        let profile = [[-5.0, 0.0], [5.0, 0.0], [5.0, 30.0], [0.5, 30.0], [0.5, 6.0], [-0.5, 6.0], [-0.5, 30.0], [-5.0, 30.0]];
        let (v, t) = prism_surface(&profile, 0.0, 4.0);
        let root = tris_where(&v, &t, |p| p[1] == 0.0);
        let problem = FeaProblem {
            vertices: v,
            triangles: t,
            material: Elastic::isotropic(2100.0, 0.38, 1270.0),
            supports: vec![Support::fixed("root", root)],
            loads: vec![Load::Point { name: "press".into(), point: [-0.7, 29.0, 4.0], force: [0.0, 0.0, -5.0], radius, over: Vec::new() }],
            options: FeaOptions { initial_tets: 500, max_refinements: 0, budget: Duration::from_secs(60), ..Default::default() },
        };
        let r = solve(&problem).unwrap();
        (r.displacement_at([-2.75, 29.5, 2.0]).unwrap()[2].abs(), r.displacement_at([2.75, 29.5, 2.0]).unwrap()[2].abs())
    };
    // the default patch, and one well inside the loaded prong (the base's twist moves the
    // other prong a little either way)
    let (loaded, other) = fork(None);
    let (loaded_ref, other_ref) = fork(Some(0.6));
    assert!(other < 1.5 * other_ref + 0.02 * loaded_ref, "the other prong moved {other} mm (with a small patch {other_ref} mm)");
    assert!(loaded > 0.7 * loaded_ref, "the loaded prong moved {loaded} mm (with a small patch {loaded_ref} mm)");
}
