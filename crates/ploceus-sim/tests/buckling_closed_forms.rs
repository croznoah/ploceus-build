//! Linear buckling against closed forms (TODO 10.3): Euler columns and a thin plate.

use ploceus_sim::buckling::*;
use ploceus_sim::fea::*;
use ploceus_sim::tetmesh::{box_surface, P3};
use std::time::Duration;

fn tris_where(v: &[P3], t: &[[u32; 3]], f: impl Fn(P3) -> bool) -> Vec<u32> {
    t.iter().enumerate().filter(|(_, tri)| tri.iter().all(|&i| f(v[i as usize]))).map(|(i, _)| i as u32).collect()
}

fn opts(size: f64) -> FeaOptions {
    FeaOptions { budget: Duration::from_secs(30), size: Some(size), adaptive: false, ..Default::default() }
}

#[test]
fn euler_column_fixed_free() {
    // 10 x 10 x 200 column, clamped base, axial load P on top: Pcr = pi^2 E I / (4 L^2)
    let (b, l, e, p) = (10.0, 200.0, 2000.0, 10.0);
    let (v, t) = box_surface([0.0; 3], [b, b, l]);
    let base = tris_where(&v, &t, |q| q[2] == 0.0);
    let top = tris_where(&v, &t, |q| q[2] == l);
    let problem = FeaProblem {
        vertices: v,
        triangles: t,
        material: Elastic::isotropic(e, 0.3, 0.0),
        supports: vec![Support::fixed("base", base)],
        loads: vec![Load::force("top", top, [0.0, 0.0, -p])],
        options: opts(3.4),
    };
    let r = buckling(&problem, &BucklingOptions { modes: 2, ..Default::default() }).unwrap();
    for line in r.summary() {
        eprintln!("  {line}");
    }
    let i = b.powi(4) / 12.0;
    let pcr = std::f64::consts::PI.powi(2) * e * i / (4.0 * l * l);
    let expect = pcr / p;
    eprintln!("factor {} vs Euler {expect}", r.factors[0]);
    assert!((r.factors[0] - expect).abs() / expect < 0.03, "{} vs {expect}", r.factors[0]);
    // square section: the second mode is the same load bent the other way
    assert!((r.factors[1] - expect).abs() / expect < 0.05, "{:?}", r.factors);
    // the free top moves most
    assert!(r.mode_peak.unwrap().at[2] > 0.95 * l);
    assert!(r.converged);
}

#[test]
fn tension_does_not_buckle() {
    let (v, t) = box_surface([0.0; 3], [10.0, 10.0, 100.0]);
    let base = tris_where(&v, &t, |q| q[2] == 0.0);
    let top = tris_where(&v, &t, |q| q[2] == 100.0);
    let problem = FeaProblem {
        vertices: v,
        triangles: t,
        material: Elastic::isotropic(2000.0, 0.3, 0.0),
        supports: vec![Support::fixed("base", base)],
        loads: vec![Load::force("top", top, [0.0, 0.0, 100.0])],
        options: opts(3.4),
    };
    let r = buckling(&problem, &BucklingOptions::default()).unwrap();
    let text = r.summary().join("\n");
    eprintln!("{text}");
    assert!(r.factors.is_empty(), "{:?}", r.factors);
    assert!(text.contains("no buckling"));
}

#[test]
fn thin_square_plate_in_compression() {
    // simply supported square plate b x b x t, uniform compression on two opposite edges:
    // sigma_cr = 4 pi^2 E t^2 / (12 (1 - nu^2) b^2). Quarter model with symmetry slides.
    let (b, th, e, nu) = (50.0, 2.0, 2000.0, 0.3);
    let half = b / 2.0;
    let (v, t) = box_surface([0.0; 3], [half, half, th]);
    let x0 = tris_where(&v, &t, |q| q[0] == 0.0);
    let y0 = tris_where(&v, &t, |q| q[1] == 0.0);
    let cx = tris_where(&v, &t, |q| q[0] == half);
    let cy = tris_where(&v, &t, |q| q[1] == half);
    let sigma = 1.0;
    let problem = FeaProblem {
        vertices: v,
        triangles: t,
        material: Elastic::isotropic(e, nu, 0.0),
        supports: vec![
            Support::directions("loaded edge", x0.clone(), vec![[0.0, 0.0, 1.0]]),
            Support::directions("side edge", y0, vec![[0.0, 0.0, 1.0]]),
            Support::slide("symmetry x", cx),
            Support::slide("symmetry y", cy),
        ],
        loads: vec![Load::force("compression", x0, [sigma * half * th, 0.0, 0.0])],
        options: opts(1.6),
    };
    let r = buckling(&problem, &BucklingOptions::default()).unwrap();
    for line in r.summary() {
        eprintln!("  {line}");
    }
    let scr = 4.0 * std::f64::consts::PI.powi(2) * e * th * th / (12.0 * (1.0 - nu * nu) * b * b);
    eprintln!("factor {} vs plate theory {scr}", r.factors[0]);
    // The 3D value sits about 5% under Kirchhoff: transverse shear (about 2% at b/t = 25)
    // and the soft simple support of a solid edge. It is not discretisation: h = 1.0 gives
    // the same factor within 0.1%.
    assert!(r.factors[0] < scr, "3D plate should be softer than Kirchhoff");
    assert!((r.factors[0] - scr).abs() / scr < 0.06, "{} vs {scr}", r.factors[0]);
}
