//! Materials, load kinds, refusals and digest text of the linear static solver.

use ploceus_sim::fea::*;
use ploceus_sim::tetmesh::{box_surface, P3};
use std::time::Duration;

fn tris_where(v: &[P3], t: &[[u32; 3]], f: impl Fn(P3) -> bool) -> Vec<u32> {
    t.iter().enumerate().filter(|(_, tri)| tri.iter().all(|&i| f(v[i as usize]))).map(|(i, _)| i as u32).collect()
}

fn opts() -> FeaOptions {
    FeaOptions { size: Some(2.0), adaptive: false, budget: Duration::from_secs(30), ..Default::default() }
}

/// Bar 20 x 4 x 4 pulled along `dir` (x, y or z) with symmetry slides: uniform stress.
fn pulled_bar(material: Elastic, dir: usize) -> (FeaResult, f64) {
    let mut hi = [4.0, 4.0, 4.0];
    hi[dir] = 20.0;
    let (v, t) = box_surface([0.0; 3], hi);
    let s: Vec<Vec<u32>> = (0..3).map(|k| tris_where(&v, &t, |p| p[k] == 0.0)).collect();
    let end = tris_where(&v, &t, |p| p[dir] == 20.0);
    let mut f = [0.0; 3];
    f[dir] = 160.0; // 10 MPa on 4 x 4
    let problem = FeaProblem {
        vertices: v,
        triangles: t,
        material,
        supports: vec![Support::slide("x0", s[0].clone()), Support::slide("y0", s[1].clone()), Support::slide("z0", s[2].clone())],
        loads: vec![Load::force("end", end, f)],
        options: opts(),
    };
    let r = solve(&problem).unwrap();
    let mut tip = [2.0, 2.0, 2.0];
    tip[dir] = 20.0;
    let u = r.displacement_at(tip).unwrap();
    (r, u[dir])
}

#[test]
fn printed_material_is_weaker_across_layers() {
    // PETG-like: 2000 MPa in the layer plane, 1500 across layers (z axis)
    let m = || Elastic::transversely_isotropic(2000.0, 0.35, 1500.0, 0.3, 600.0, [0.0, 0.0, 1.0], 1270.0);
    let (_, ux) = pulled_bar(m(), 0);
    let (rz, uz) = pulled_bar(m(), 2);
    // strain = sigma / E exactly (uniform stress state)
    assert!((ux - 10.0 / 2000.0 * 20.0).abs() < 1e-7, "{ux}");
    assert!((uz - 10.0 / 1500.0 * 20.0).abs() < 1e-7, "{uz}");
    // tension across layers is reported for the z pull
    let lt = rz.max_layer_tension.unwrap();
    assert!((lt.value - 10.0).abs() < 1e-5, "{lt:?}");
    assert!(rz.summary().iter().any(|l| l.starts_with("max tension across layers 10.000 MPa")));
}

#[test]
fn material_axis_can_point_anywhere() {
    // the same material with its weak axis along x behaves like the z case above
    let m = Elastic::transversely_isotropic(2000.0, 0.35, 1500.0, 0.3, 600.0, [1.0, 0.0, 0.0], 1270.0);
    let (r, ux) = pulled_bar(m, 0);
    assert!((ux - 10.0 / 1500.0 * 20.0).abs() < 1e-7, "{ux}");
    // and a tilted axis gives a value in between, with shear coupling handled
    let m = Elastic::transversely_isotropic(2000.0, 0.35, 1500.0, 0.3, 600.0, [1.0, 0.0, 1.0], 1270.0);
    let (_, ux2) = pulled_bar(m, 0);
    assert!(ux2 > 10.0 / 2000.0 * 20.0 && ux2 < ux * 1.5, "{ux2}");
    assert!(r.max_layer_tension.is_some());
}

#[test]
fn bad_material_is_refused_with_the_constant() {
    let (v, t) = box_surface([0.0; 3], [10.0; 3]);
    let base = tris_where(&v, &t, |p| p[2] == 0.0);
    let top = tris_where(&v, &t, |p| p[2] == 10.0);
    let p = FeaProblem {
        vertices: v,
        triangles: t,
        material: Elastic::isotropic(2000.0, 0.5, 0.0),
        supports: vec![Support::fixed("base", base)],
        loads: vec![Load::force("top", top, [0.0, 0.0, -1.0])],
        options: opts(),
    };
    let e = solve(&p).unwrap_err();
    assert!(e.to_string().contains("Poisson"), "{e}");
}

fn cube(supports: Vec<Support>, loads: Vec<Load>) -> Result<FeaResult, FeaError> {
    let (v, t) = box_surface([0.0; 3], [10.0; 3]);
    solve(&FeaProblem { vertices: v, triangles: t, material: Elastic::isotropic(2000.0, 0.3, 1000.0), supports, loads, options: opts() })
}

fn cube_tris(f: impl Fn(P3) -> bool) -> Vec<u32> {
    let (v, t) = box_surface([0.0; 3], [10.0; 3]);
    tris_where(&v, &t, f)
}

#[test]
fn unheld_part_is_refused_with_the_free_motions() {
    // a slide on the base only: the part can still slide sideways and spin about z
    let e = cube(vec![Support::slide("base", cube_tris(|p| p[2] == 0.0))], vec![Load::gravity([0.0, 0.0, -1.0])]).unwrap_err();
    let text = e.to_string();
    eprintln!("{text}");
    match e {
        FeaError::NotHeld { free } => {
            assert!(free.contains(&"slide along x".to_string()) && free.contains(&"slide along y".to_string()) && free.contains(&"spin about z".to_string()), "{free:?}");
            assert_eq!(free.len(), 3);
        }
        other => panic!("{other:?}"),
    }
    assert!(text.contains("add a support"));
    let e = cube(vec![], vec![Load::gravity([0.0, 0.0, -1.0])]).unwrap_err();
    assert_eq!(e, FeaError::NoSupports);
    let e = cube(vec![Support::fixed("base", vec![])], vec![Load::gravity([0.0, 0.0, -1.0])]).unwrap_err();
    assert_eq!(e, FeaError::EmptySet { name: "base".into() });
    let e = cube(vec![Support::fixed("base", cube_tris(|p| p[2] == 0.0))], vec![]).unwrap_err();
    assert_eq!(e, FeaError::NoLoads);
}

#[test]
fn self_weight_and_point_load_balance_the_reactions() {
    let r = cube(
        vec![Support::fixed("base", cube_tris(|p| p[2] == 0.0))],
        vec![Load::gravity([0.0, 0.0, -1.0]), Load::point("hook", [5.0, 5.0, 10.0], [3.0, 0.0, -2.0])],
    )
    .unwrap();
    let weight = 1000.0e-9 * 9.80665 * 1000.0; // kg/m^3 * mm^3 * g
    let rf = r.reactions[0].force;
    assert!((rf[2] - (weight + 2.0)).abs() < 1e-6, "{rf:?}");
    assert!((rf[0] + 3.0).abs() < 1e-6, "{rf:?}");
    // the point load stays local: the top centre moves more than a top corner
    let c = r.displacement_at([5.0, 5.0, 10.0]).unwrap();
    let k = r.displacement_at([0.0, 0.0, 10.0]).unwrap();
    assert!(c[2] < k[2], "{c:?} {k:?}");
    let text = r.summary();
    assert!(text[0].starts_with("max von Mises stress"));
    assert!(text.iter().any(|l| l.starts_with("reaction at base:")));
}

#[test]
fn pressure_on_a_closed_box_inside_is_balanced() {
    // pressure on every face of a cube held by one face: the net load is zero, so the
    // reaction is zero, and the stress is the hydrostatic -p everywhere
    let all = cube_tris(|_| true);
    let r = cube(vec![Support::fixed("base", cube_tris(|p| p[2] == 0.0))], vec![Load::pressure("all round", all, 2.0)]).unwrap();
    let rf = r.reactions[0].force;
    assert!(rf.iter().all(|x| x.abs() < 1e-6), "{rf:?}");
    let s = r.stress_at([5.0, 5.0, 8.0]).unwrap();
    for k in 0..3 {
        assert!((s[k] + 2.0).abs() < 0.05, "{s:?}");
    }
}
