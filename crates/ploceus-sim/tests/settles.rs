//! What a part is judged by hangs on the part, not on the mesh its solve began with: started coarse,
//! as usual and fine, each comes to the same figure, also at sharp inside corners and at the rims of
//! clamps, where the stress itself has none.

use ploceus_sim::fea::*;
use ploceus_sim::tetmesh::P3;
use ploceus_sim::tetmesh::prism_surface;

const STARTS: [usize; 3] = [2_000, 12_000, 50_000];

fn tris_where(v: &[P3], t: &[[u32; 3]], f: impl Fn(P3) -> bool) -> Vec<u32> {
    (0..t.len()).filter(|&i| t[i].iter().all(|&k| f(v[k as usize]))).map(|i| i as u32).collect()
}

fn judged(r: &FeaResult) -> f64 {
    r.max_von_mises_away_from_sharp_edges.unwrap_or(r.max_von_mises).value
}

/// The figure from each start; all must have settled, within `near` of each other.
fn all(name: &str, near: f64, p: &FeaProblem) -> f64 {
    let got: Vec<f64> = STARTS
        .iter()
        .map(|&initial_tets| {
            let r = solve(&FeaProblem { options: FeaOptions { initial_tets, ..p.options.clone() }, ..p.clone() }).unwrap();
            eprintln!("{name} from {initial_tets}: {:.4} MPa, {:.5} mm, {} tets after {}, last change {:?}", judged(&r), r.max_displacement.value, r.stats.tets, r.stats.refinements, r.peak_change);
            assert!(r.converged, "{name} from {initial_tets}: {:?}", r.notes);
            judged(&r)
        })
        .collect();
    let (lo, hi) = got.iter().fold((f64::INFINITY, 0.0f64), |a, x| (a.0.min(*x), a.1.max(*x)));
    assert!(hi / lo - 1.0 < near, "{name}: {got:?}");
    got[2]
}

/// An L of 5 mm walls 30 mm deep, sharp inside: held by its back, pushed down at its tip.
#[test]
fn a_sharp_inside_corner() {
    let l = [[0.0, 0.0], [40.0, 0.0], [40.0, 5.0], [5.0, 5.0], [5.0, 40.0], [0.0, 40.0]];
    let (v, t) = prism_surface(&l, 0.0, 30.0);
    let back = tris_where(&v, &t, |p| p[0].abs() < 1e-9);
    let tip = tris_where(&v, &t, |p| (p[0] - 40.0).abs() < 1e-9);
    let p = FeaProblem { supports: vec![Support::fixed("wall", back)], loads: vec![Load::force("tip", tip, [0.0, -50.0, 0.0])], vertices: v, triangles: t, material: Elastic::isotropic(2300.0, 0.35, 1240.0), options: Default::default() };
    let s = all("bracket", 0.08, &p);
    // The arm at the corner carries 50 N x 35 mm: M / (b h^2 / 6) = 14 MPa.
    assert!((s / 14.0 - 1.0).abs() < 0.2, "{s} MPa beside 14 by hand");
}

/// A bar held rigidly by its end: what counts is its bending there, not the clamp's spike.
#[test]
fn a_rigid_clamp() {
    let (v, t) = prism_surface(&[[0.0, 0.0], [80.0, 0.0], [80.0, 8.0], [0.0, 8.0]], 0.0, 12.0);
    let held = tris_where(&v, &t, |p| p[0].abs() < 1e-9);
    let tip = tris_where(&v, &t, |p| (p[0] - 80.0).abs() < 1e-9);
    let p = FeaProblem { supports: vec![Support::fixed("wall", held)], loads: vec![Load::force("tip", tip, [0.0, -40.0, 0.0])], vertices: v, triangles: t, material: Elastic::isotropic(2300.0, 0.35, 1240.0), options: Default::default() };
    // 40 N x 80 mm / (12 x 8^2 / 6) = 25 MPa.
    let s = all("bar", 0.08, &p);
    assert!((s / 25.0 - 1.0).abs() < 0.06, "{s} MPa beside 25 by hand");
}

/// A plate with a step in its width, sharp inside, pulled: the narrow part carries 10 MPa.
#[test]
fn a_sharp_step_in_a_pulled_plate() {
    let l = [[0.0, 0.0], [40.0, 0.0], [40.0, 10.0], [80.0, 10.0], [80.0, 20.0], [40.0, 20.0], [40.0, 30.0], [0.0, 30.0]];
    let (v, t) = prism_surface(&l, 0.0, 4.0);
    let held = tris_where(&v, &t, |p| p[0].abs() < 1e-9);
    let tip = tris_where(&v, &t, |p| (p[0] - 80.0).abs() < 1e-9);
    let p = FeaProblem { supports: vec![Support::fixed("wall", held)], loads: vec![Load::force("tip", tip, [400.0, 0.0, 0.0])], vertices: v, triangles: t, material: Elastic::isotropic(70_000.0, 0.33, 2700.0), options: Default::default() };
    let s = all("step", 0.08, &p);
    assert!((10.0..16.0).contains(&s), "{s} MPa");
}
