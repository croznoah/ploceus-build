//! Parts out of sheet meshed one element through, against closed forms.

use ploceus_sim::fea::*;
use ploceus_sim::layer::{Layer, size_for};
use ploceus_sim::tetmesh::{P3, box_surface};
use std::time::Duration;

fn on(v: &[P3], t: &[[u32; 3]], f: impl Fn(P3) -> bool) -> Vec<u32> {
    t.iter().enumerate().filter(|(_, tri)| tri.iter().all(|&i| f(v[i as usize]))).map(|(i, _)| i as u32).collect()
}

/// A flat sheet `a` by `b` by `t`, steel, about `n` elements in the first mesh.
fn sheet(a: f64, b: f64, t: f64, n: usize, held: &[&dyn Fn(P3) -> bool], load: impl Fn(Vec<u32>, Vec<u32>) -> Load) -> FeaResult {
    let (vertices, triangles) = box_surface([0.0; 3], [a, b, t]);
    let top = on(&vertices, &triangles, |p| p[2] == t);
    let tip = on(&vertices, &triangles, |p| p[0] == a);
    let supports = vec![Support::fixed("rim", held.iter().flat_map(|h| on(&vertices, &triangles, h)).collect())];
    let options = FeaOptions { budget: Duration::from_secs(30), work_tets: 60_000, size: Some(size_for(a * b * t, t, n)), layer: Some(Layer { side: top.clone(), t }), ..Default::default() };
    let r = solve(&FeaProblem { vertices, triangles, material: Elastic::isotropic(200_000.0, 0.3, 7850.0), supports, loads: vec![load(top, tip)], options }).unwrap();
    assert!(r.stats.cg_residual < 1e-7 && r.imbalance() < 1e-4, "{:?}", r.stats);
    r
}

#[test]
fn a_strip_bends_as_a_beam() {
    for (t, n) in [(2.0, 200), (1.0, 200), (0.5, 400)] {
        let (l, b, p) = (100.0, 20.0, t * t);
        let r = sheet(l, b, t, n, &[&|p| p[0] == 0.0], |_, tip| Load::force("tip", tip, [0.0, 0.0, -p]));
        let i = b * t.powi(3) / 12.0;
        let by_hand = p * l.powi(3) / (3.0 * 200_000.0 * i);
        let tip = r.displacement_at([l, b / 2.0, t / 2.0]).unwrap()[2];
        assert!((tip / -by_hand - 1.0).abs() < 0.05, "{t} mm: {tip} for {by_hand}, {} elements", r.stats.tets);
        let mid = r.stress_at([l / 2.0, b / 2.0, t]).unwrap()[0];
        let sigma = p * l / 2.0 * (t / 2.0) / i;
        assert!((mid / sigma - 1.0).abs() < 0.04, "{t} mm: {mid} MPa for {sigma}");
    }
}

#[test]
fn a_square_held_all_round_sags_under_pressure() {
    // Timoshenko, Theory of Plates and Shells, table 35: 0.00126 q a4 / D in the middle, and
    // 0.0513 q a2 of bending along the edges' middles.
    let (a, t, q) = (200.0, 2.0, 0.01);
    let r = sheet(a, a, t, 1500, &[&|p| p[0] == 0.0, &|p| p[0] == a, &|p| p[1] == 0.0, &|p| p[1] == a], |top, _| Load::pressure("press", top, q));
    let d = 200_000.0 * t.powi(3) / (12.0 * 0.91);
    let by_hand = 0.00126 * q * a.powi(4) / d;
    let mid = r.displacement_at([a / 2.0, a / 2.0, t / 2.0]).unwrap()[2];
    assert!((mid / -by_hand - 1.0).abs() < 0.02, "{mid} for {by_hand}, {} elements", r.stats.tets);
    // (Along the edge the stress is Poisson's share of that across it.)
    let edge = 6.0 * 0.0513 * q * a * a / (t * t) * 0.889;
    assert!((r.max_von_mises.value / edge - 1.0).abs() < 0.04, "{} for {edge}", r.max_von_mises.value);
}
