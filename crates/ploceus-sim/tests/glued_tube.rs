//! What a wall carries at the edge of a glued joint, on any mesh.

use std::f64::consts::{PI, TAU};

use ploceus_sim::assembly::*;
use ploceus_sim::fea::{Elastic, FeaOptions, FeaProblem, Load, Support};
use ploceus_sim::tetmesh::{P3, box_surface, ring_sector_surface};

fn at(p: &FeaProblem, f: impl Fn(P3) -> bool) -> Vec<u32> {
    p.triangles.iter().enumerate().filter(|(_, t)| t.iter().all(|&i| f(p.vertices[i as usize]))).map(|(i, _)| i as u32).collect()
}

/// A tube of 20 with a wall of 3 stood on a block and glued to it by its end, pushed down along itself:
/// what it is judged by, over its even stress, on meshes that begin with elements of `h` and are made
/// finer no more than `finer` times.
fn stood(h: f64, finer: usize) -> f64 {
    let (outer, inner, long, even) = (10.0, 7.0, 30.0, 10.0);
    let part = |(v, t): (Vec<P3>, Vec<[u32; 3]>)| FeaProblem {
        vertices: v,
        triangles: t,
        material: Elastic::isotropic(193_000.0, 0.29, 8000.0),
        supports: Vec::new(),
        loads: Vec::new(),
        options: FeaOptions { size: Some(h), adaptive: false, ..Default::default() },
    };
    let mut block = part(box_surface([-30.0, -30.0, 0.0], [30.0, 30.0, 20.0]));
    let mut tube = part(ring_sector_surface(inner, outer, 0.0, TAU, 20.0, 20.0 + long, 72));
    block.supports.push(Support::fixed("floor", at(&block, |q| q[2] == 0.0)));
    let push = even * PI * (outer * outer - inner * inner);
    tube.loads.push(Load::force("top", at(&tube, |q| q[2] == 20.0 + long), [0.0, 0.0, -push]));
    let glued = Joint { parts: (0, 1), glued: true, welded: false, friction: 0.0, seam: None };
    let r = solve(&[block, tube], &[glued], &[], &AssemblyOptions { max_refinements: finer, ..Default::default() }).unwrap();
    let tube = &r.bodies[1];
    tube.max_von_mises_away_from_sharp_edges.unwrap_or(tube.max_von_mises).value / even
}

/// The wall of a tube glued by its end bends there, held from widening as the rest of it does, and
/// carries 1.13 times the even stress at the edge: so the same tube on a disc, solved as a body of
/// revolution with elements down to 1/2000 of the wall at the edge (CalculiX, six-node triangles), read
/// through its wall beside the edge (1.134) and from further off (1.128). The stress of its outside is
/// 1.08 of the even one a quarter of the wall from the edge, and falls from there.
///
/// Judged by the spots a quarter of the wall off, which are on the spike's slope, it was 1.31, 1.26 and
/// 1.36 on these meshes. (Its flats are 0.9 mm wide and no element gets smaller: with them as small as
/// the elements need be, it comes nearer 1.13.)
#[test]
fn a_glued_tube_is_judged_alike_on_coarse_and_fine_meshes() {
    let read = [stood(3.0, 1), stood(3.0, 8), stood(2.0, 8)];
    for r in read {
        assert!((r / 1.13 - 1.0).abs() < 0.06, "{read:?}");
    }
    let (most, least) = (read.iter().fold(0.0f64, |a, &b| a.max(b)), read.iter().fold(f64::INFINITY, |a, &b| a.min(b)));
    // (The first is stopped after one time finer: 1.18, where it settles at 1.158.)
    assert!(most / least < 1.04, "{read:?}");
}

/// What each mesh says, to look at: `--ignored --nocapture`.
#[test]
#[ignore = "a table to look at"]
fn what_each_mesh_says_of_a_glued_tube() {
    for (h, finer) in [(4.0, 0), (3.0, 0), (2.0, 0), (3.0, 1), (3.0, 2), (3.0, 8), (2.0, 8)] {
        println!("from {h} mm, finer {finer} times at most: {:.4}", stood(h, finer));
    }
}
