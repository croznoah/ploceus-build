//! Large bending and rubber against closed forms.

use ploceus_sim::fea::*;
use ploceus_sim::nonlinear::*;
use ploceus_sim::tetmesh::{P3, box_surface};
use std::time::Duration;

fn at(v: &[P3], t: &[[u32; 3]], f: impl Fn(P3) -> bool) -> Vec<u32> {
    t.iter().enumerate().filter(|(_, tri)| tri.iter().all(|&i| f(v[i as usize]))).map(|(i, _)| i as u32).collect()
}

fn problem(size: [f64; 3], material: Elastic, h: f64) -> FeaProblem {
    let (v, t) = box_surface([0.0; 3], size);
    let held = at(&v, &t, |q| q[0] == 0.0);
    FeaProblem { vertices: v, triangles: t, material, supports: vec![Support::fixed("wall", held)], loads: Vec::new(), options: FeaOptions { budget: Duration::from_secs(10), size: Some(h), adaptive: false, ..Default::default() } }
}

/// Bisshopp and Drucker (1945): a cantilever with `P L^2 / E I` on its end that stays downwards.
fn elastica(alpha: f64, down: f64, back: f64) {
    let (l, b, h, e) = (60.0, 5.0, 1.8, 2000.0);
    let i = b * h * h * h / 12.0;
    {
        let mut p = problem([l, b, h], Elastic::isotropic(e, 0.0, 0.0), 3.0);
        let end = at(&p.vertices, &p.triangles, |q| q[0] == l);
        p.loads.push(Load::force("end", end, [0.0, 0.0, -alpha * e * i / (l * l)]));
        let r = bend(&p, &LargeOptions::default()).unwrap();
        assert_eq!(r.reached, 1.0);
        let tip = r.mesh.nodes.iter().zip(&r.displacement).filter(|(p, _)| p[0] == l).map(|(_, u)| *u).fold(([0.0; 3], 0.0), |(s, n), u| (std::array::from_fn(|k| s[k] + u[k]), n + 1.0));
        let (x, z) = (tip.0[0] / tip.1 / l, tip.0[2] / tip.1 / l);
        eprintln!("alpha {alpha}: down {z:.4} back {x:.4}; {} steps, {} Newton, {:?}, {} tets", r.steps.len(), r.newton_steps, r.time, r.mesh.tets.len());
        assert!((-z / down - 1.0).abs() < 0.015 && (-x / back - 1.0).abs() < 0.03, "{alpha}: {z} {x}");
    }
}

#[test]
fn a_strip_bends_as_the_elastica_does() {
    elastica(1.0, 0.3017, 0.0564);
}

#[test]
fn a_strip_bends_far_as_the_elastica_does() {
    elastica(3.0, 0.6033, 0.2544);
}

#[test]
fn a_strip_bends_over_as_the_elastica_does() {
    elastica(10.0, 0.8106, 0.5550);
}

/// Rubber pulled to half as long again: `P = mu (l - J^(..)..)` solved for the free sides.
#[test]
fn rubber_stretches_as_by_hand() {
    let (e, nu) = (26.0, 0.45);
    let mut p = problem([20.0, 10.0, 10.0], Elastic::isotropic(e, nu, 0.0), 4.0);
    let slide = |n: &str, t| Support { name: n.into(), triangles: t, kind: SupportKind::Slide };
    let (v, t) = (p.vertices.clone(), p.triangles.clone());
    p.supports = vec![slide("x", at(&v, &t, |q| q[0] == 0.0)), slide("y", at(&v, &t, |q| q[1] == 0.0)), slide("z", at(&v, &t, |q| q[2] == 0.0))];
    let end = at(&v, &t, |q| q[0] == 20.0);
    let o = LargeOptions { law: Law::Rubber { e, nu }, moved: vec![Moved { name: "pull".into(), triangles: end, by: [10.0, 0.0, 0.0], along_only: true }], ..Default::default() };
    let r = bend(&p, &o).unwrap();
    let (mu, la) = (e / (2.0 * (1.0 + nu)), e * nu / ((1.0 + nu) * (1.0 - 2.0 * nu)));
    let l = 1.5f64;
    // The sides' stretch s with nothing pushing on them: mu (s^2 - 1) + la ln(l s^2) = 0.
    let (mut lo, mut hi) = (0.5, 1.0);
    for _ in 0..60 {
        let s: f64 = 0.5 * (lo + hi);
        if mu * (s * s - 1.0) + la * (l * s * s).ln() > 0.0 { hi = s } else { lo = s }
    }
    let f = 100.0 * (mu * (l - 1.0 / l) + la * (l * lo * lo).ln() / l);
    let got = r.steps.last().unwrap().force[0];
    assert!((got / f - 1.0).abs() < 1e-3, "{got} vs {f}");
    assert!((r.max_strain.value - 0.5).abs() < 1e-3, "{}", r.max_strain.value);
    // Half way it has not taken half of the force: it softens.
    assert!(r.steps.windows(2).all(|w| w[1].force[0] > w[0].force[0]));
}

/// A small move is what the ordinary solve says.
#[test]
fn a_little_is_as_before() {
    let mut p = problem([60.0, 10.0, 4.0], Elastic::isotropic(2000.0, 0.35, 0.0), 2.5);
    let end = at(&p.vertices, &p.triangles, |q| q[0] == 60.0);
    p.loads.push(Load::force("end", end, [0.0, 0.0, -0.5]));
    let (a, b) = (bend(&p, &LargeOptions::default()).unwrap(), solve(&p).unwrap());
    assert!((a.max_displacement.value / b.max_displacement.value - 1.0).abs() < 2e-3, "{} {}", a.max_displacement.value, b.max_displacement.value);
    assert!((a.max_von_mises.value / b.max_von_mises.value - 1.0).abs() < 0.03, "{} {}", a.max_von_mises.value, b.max_von_mises.value);
}

/// Pressure follows the surface: blown up from inside or squeezed, equal pressure all round only
/// changes its size.
#[test]
fn pressure_all_round_only_squeezes() {
    let (e, nu) = (26.0, 0.3);
    let mut p = problem([10.0, 10.0, 10.0], Elastic::isotropic(e, nu, 0.0), 4.0);
    let slide = |n: &str, t| Support { name: n.into(), triangles: t, kind: SupportKind::Slide };
    let (v, t) = (p.vertices.clone(), p.triangles.clone());
    p.supports = vec![slide("x", at(&v, &t, |q| q[0] == 0.0)), slide("y", at(&v, &t, |q| q[1] == 0.0)), slide("z", at(&v, &t, |q| q[2] == 0.0))];
    p.loads.push(Load::pressure("sea", (0..3).flat_map(|k| at(&v, &t, move |q| q[k] == 10.0)).collect(), 5.0));
    let r = bend(&p, &LargeOptions { law: Law::Rubber { e, nu }, ..Default::default() }).unwrap();
    // True stress -5 every way: (mu (s^2 - 1) + 3 la ln s) / s^3 = -5.
    let (mu, la) = (e / (2.0 * (1.0 + nu)), e * nu / ((1.0 + nu) * (1.0 - 2.0 * nu)));
    let (mut lo, mut hi) = (0.6, 1.0);
    for _ in 0..60 {
        let s: f64 = 0.5 * (lo + hi);
        if (mu * (s * s - 1.0) + 3.0 * la * s.ln()) / s.powi(3) > -5.0 { hi = s } else { lo = s }
    }
    let e = 10.0 * (1.0 - lo) * 3f64.sqrt();
    assert!((r.max_displacement.value / e - 1.0).abs() < 2e-3, "{} vs {e}", r.max_displacement.value);
    assert!((r.stress[0][0] + 5.0).abs() < 0.02, "{:?}", r.stress[0]);
}
