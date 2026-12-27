//! A part held over a stretch of a face, not all of it.

use ploceus_sim::fea::*;
use ploceus_sim::tetmesh::P3;

/// A bar held over the first of its underside and pushed sideways at its end. What it is judged by at the end
/// of what holds it climbs towards the bar's side: how near the side that was read was up to where the mesh
/// had a node, and one mesh said a sixth more than the next.
#[test]
fn a_bar_held_partway_reads_the_same_on_any_mesh() {
    let x = [0.0, 18.0, 96.0];
    let v: Vec<P3> = (0..12).map(|i| [x[i % 3], 30.0 * (i / 3 % 2) as f64, 5.0 * (i / 6) as f64]).collect();
    let n = |i: usize, j: usize, k: usize| (6 * k + 3 * j + i) as u32;
    let mut t: Vec<[u32; 3]> = Vec::new();
    let mut quad = |a: u32, b: u32, c: u32, d: u32| t.extend([[a, b, c], [a, c, d]]);
    for i in 0..2 {
        quad(n(i, 0, 0), n(i, 1, 0), n(i + 1, 1, 0), n(i + 1, 0, 0));
        quad(n(i, 0, 1), n(i + 1, 0, 1), n(i + 1, 1, 1), n(i, 1, 1));
        quad(n(i, 0, 0), n(i + 1, 0, 0), n(i + 1, 0, 1), n(i, 0, 1));
        quad(n(i + 1, 1, 0), n(i, 1, 0), n(i, 1, 1), n(i + 1, 1, 1));
    }
    quad(n(0, 1, 0), n(0, 0, 0), n(0, 0, 1), n(0, 1, 1));
    quad(n(2, 0, 0), n(2, 1, 0), n(2, 1, 1), n(2, 0, 1));
    let on = |f: &dyn Fn(P3) -> bool| (0..t.len() as u32).filter(|&i| t[i as usize].iter().all(|&j| f(v[j as usize]))).collect::<Vec<_>>();
    let (held, end) = (on(&|p| p[2] == 0.0 && p[0] <= 18.0), on(&|p| p[0] == 96.0));
    let read = |initial_tets: usize| {
        let p = FeaProblem {
            vertices: v.clone(),
            triangles: t.clone(),
            material: Elastic::isotropic(200_000.0, 0.3, 7850.0),
            supports: vec![Support::fixed("under", held.clone())],
            loads: vec![Load::Force { name: "aside".into(), triangles: end.clone(), force: [0.0, -200.0, 0.0] }],
            options: FeaOptions { initial_tets, ..Default::default() },
        };
        let r = solve(&p).unwrap();
        r.max_von_mises_away_from_sharp_edges.unwrap_or(r.max_von_mises).value
    };
    let got = [6000, 12_000, 24_000, 40_000].map(read);
    println!("judged by {got:.2?} MPa");
    let (lo, hi) = got.iter().fold((f64::MAX, 0.0f64), |a, x| (a.0.min(*x), a.1.max(*x)));
    assert!(hi / lo < 1.05, "{got:?}");
}
