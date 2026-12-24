//! Taking away what carries nothing.

use ploceus_sim::fea::*;
use ploceus_sim::lighten::*;
use ploceus_sim::tetmesh::{P3, box_surface, prism_surface};
use std::time::Duration;

fn at(p: &FeaProblem, f: impl Fn(P3) -> bool) -> Vec<u32> {
    p.triangles.iter().enumerate().filter(|(_, t)| t.iter().all(|&i| f(p.vertices[i as usize]))).map(|(i, _)| i as u32).collect()
}

/// A bracket plate of 80 x 6 x 40 mm, held at one end and pushed down at the other.
fn plate() -> FeaProblem {
    let (v, t) = box_surface([0.0; 3], [80.0, 6.0, 40.0]);
    let mut p = FeaProblem { vertices: v, triangles: t, material: Elastic::isotropic(2300.0, 0.35, 1240.0), supports: Vec::new(), loads: Vec::new(), options: FeaOptions { budget: Duration::from_secs(20), adaptive: false, ..Default::default() } };
    p.supports.push(Support::fixed("wall", at(&p, |q| q[0] == 0.0)));
    p.loads.push(Load::force("end", at(&p, |q| q[0] == 80.0), [0.0, 0.0, -50.0]));
    p
}

#[test]
fn the_middle_of_a_plate_goes_and_its_edges_stay() {
    let p = plate();
    let way = [0.0, 1.0, 0.0];
    let o = LightenOptions { along: Some(way), size: Some(3.5), ..Default::default() };
    let r = lighten(&[p.clone()], &[Allowed { stress: 1.6, bend: f64::INFINITY }], &o).unwrap();
    eprintln!("kept {:.3}, {} steps, {:?}, {} tets, {:?} {:?}", r.kept, r.steps.len(), r.time, r.mesh.tets.len(), r.steps.last(), r.stopped_by);
    assert!((0.3..0.8).contains(&r.kept), "{}", r.kept);
    // Bent, it carries by its top and bottom at the wall, not by its middle.
    let mean = |f: &dyn Fn(P3) -> bool| {
        let v: Vec<f64> = r.mesh.nodes.iter().zip(&r.at_nodes).filter(|(p, _)| f(**p)).map(|(_, d)| *d).collect();
        v.iter().sum::<f64>() / v.len() as f64
    };
    let edge = mean(&|p| (5.0..30.0).contains(&p[0]) && !(3.0..37.0).contains(&p[2]));
    let middle = mean(&|p| (8.0..30.0).contains(&p[0]) && (16.0..24.0).contains(&p[2]));
    assert!(edge > 0.85 && middle < 0.6, "{edge} {middle}");
    // The same all the way through.
    let near = |y: f64| mean(&|p: P3| (p[1] - y).abs() < 1.0 && (p[0] - 20.0).abs() < 4.0 && (p[2] - 20.0).abs() < 4.0);
    assert!((near(1.0) - near(5.0)).abs() < 0.15, "{} {}", near(1.0), near(5.0));
    let h = holes(&r, way, 3.0, 4.0, 8);
    eprintln!("{h:?}");
    assert!(h.len() >= 2 && h.iter().all(|h| h.at[0] > h.r + 2.9 && h.at[0] < 77.1 - h.r && h.at[2] > h.r + 2.4 && h.at[2] < 37.6 - h.r));
    assert!(h.iter().enumerate().all(|(i, a)| h[..i].iter().all(|b| ((a.at[0] - b.at[0]).powi(2) + (a.at[2] - b.at[2]).powi(2)).sqrt() > a.r + b.r + 2.5)));
}

#[test]
fn nothing_goes_when_nothing_may() {
    let r = lighten(&[plate()], &[Allowed { stress: 1.0, bend: 1.0 }], &LightenOptions { size: Some(5.0), ..Default::default() }).unwrap();
    assert!(r.kept > 0.99 && r.stopped_by.is_some(), "{}", r.kept);
}

#[test]
fn it_is_cut_where_nothing_holds_it() {
    let free = free_along(&[plate()], 3.0, &[[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]);
    assert!(free[0] < 0.01 && free[1] > 0.8 && free[2] > 0.8, "{free:?}");
}

/// A base with an upright on one end, cut from the side: seen from there the base is in the
/// upright's shadow, but it ends at its own top.
#[test]
fn a_hole_never_comes_out_of_a_step_as_a_groove() {
    let (v, t) = prism_surface(&[[0.0, 0.0], [60.0, 0.0], [60.0, 24.0], [16.0, 24.0], [16.0, 80.0], [0.0, 80.0]], 0.0, 40.0);
    let mut p = FeaProblem { vertices: v, triangles: t, ..plate() };
    p.supports = vec![Support::fixed("floor", at(&p, |q| q[1] == 0.0))];
    p.loads = vec![Load::force("top", at(&p, |q| q[1] == 80.0), [0.0, -5.0, 0.0])];
    let way = [1.0, 0.0, 0.0];
    let o = LightenOptions { along: Some(way), size: Some(4.0), ..Default::default() };
    let r = lighten(&[p], &[Allowed { stress: 50.0, bend: 4.0 }], &o).unwrap();
    let h = holes(&r, way, 2.4, 4.0, 12);
    assert!(!h.is_empty());
    for h in &h {
        let (low, high) = (h.at[1] - h.r, h.at[1] + h.r);
        assert!(high < 24.0 - 1.4 || low > 24.0 + 1.4, "{h:?}");
        // Deep ones are wide: 60 mm through the base, 16 mm through the upright.
        assert!(2.0 * h.r >= if high < 24.0 { 8.5 } else { 4.0 }, "{h:?}");
    }
}
