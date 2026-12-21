//! Timing of a typical bracket (run with --ignored --nocapture; prints phase times).
use ploceus_sim::fea::*;
use ploceus_sim::tetmesh::{prism_surface, P3};
use std::time::Duration;

fn tris_where(v: &[P3], t: &[[u32; 3]], f: impl Fn(P3) -> bool) -> Vec<u32> {
    t.iter().enumerate().filter(|(_, tri)| tri.iter().all(|&i| f(v[i as usize]))).map(|(i, _)| i as u32).collect()
}

#[test]
#[ignore]
fn bracket_timing() {
    let l = [[0.0, 0.0], [40.0, 0.0], [40.0, 5.0], [5.0, 5.0], [5.0, 40.0], [0.0, 40.0]];
    let (v, t) = prism_surface(&l, 0.0, 30.0);
    let back = tris_where(&v, &t, |p| p[0] == 0.0);
    let tip = tris_where(&v, &t, |p| p[0] == 40.0);
    for threads in [1, 0] {
        let p = FeaProblem {
            vertices: v.clone(),
            triangles: t.clone(),
            material: Elastic::isotropic(3500.0, 0.36, 1240.0),
            supports: vec![Support::fixed("wall back", back.clone())],
            loads: vec![Load::force("shelf tip", tip.clone(), [0.0, -50.0, 0.0])],
            options: FeaOptions { threads, adaptive: false, budget: Duration::from_secs(60), ..Default::default() },
        };
        let r = solve(&p).unwrap();
        eprintln!("threads {threads}: {:?}", r.stats);
    }
}
