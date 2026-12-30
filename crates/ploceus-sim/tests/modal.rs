//! Natural frequencies against closed forms.

use ploceus_sim::fea::*;
use ploceus_sim::modal::*;
use ploceus_sim::tetmesh::{P3, box_surface};
use std::time::Duration;

fn tris_where(v: &[P3], t: &[[u32; 3]], f: impl Fn(P3) -> bool) -> Vec<u32> {
    t.iter().enumerate().filter(|(_, tri)| tri.iter().all(|&i| f(v[i as usize]))).map(|(i, _)| i as u32).collect()
}

/// A beam along x, held at one end or both.
fn beam(l: f64, b: f64, h: f64, both: bool, size: f64) -> FeaProblem {
    let (v, t) = box_surface([0.0; 3], [l, b, h]);
    let mut held = tris_where(&v, &t, |q| q[0] == 0.0);
    if both {
        held.extend(tris_where(&v, &t, |q| q[0] == l));
    }
    FeaProblem {
        vertices: v,
        triangles: t,
        material: Elastic::isotropic(2300.0, 0.3, 1240.0),
        supports: vec![Support::fixed("ends", held)],
        loads: Vec::new(),
        options: FeaOptions { budget: Duration::from_secs(30), size: Some(size), adaptive: false, ..Default::default() },
    }
}

/// Euler-Bernoulli: f = (bl)^2 / (2 pi) sqrt(E I / (rho A L^4)).
fn by_hand(bl: f64, l: f64, h: f64) -> f64 {
    let (e, rho, l, h) = (2300e6, 1240.0, l * 1e-3, h * 1e-3);
    bl * bl / std::f64::consts::TAU * (e * h * h / 12.0 / (rho * l.powi(4))).sqrt()
}

#[test]
fn a_cantilever_rings_as_by_hand() {
    let r = modes(&beam(150.0, 10.0, 5.0, false, 4.0), &ModalOptions::default()).unwrap();
    let f: Vec<f64> = r.modes.iter().map(|m| m.hz).collect();
    // Bent about its thin side, its wide side, and its thin side again.
    let expect = [by_hand(1.8751, 150.0, 5.0), by_hand(1.8751, 150.0, 10.0), by_hand(4.6941, 150.0, 5.0)];
    for (f, e) in f.iter().zip(expect) {
        assert!((f / e - 1.0).abs() < 0.02, "{f} vs {e}");
    }
    assert!(f.windows(2).all(|w| w[0] <= w[1]));
    // 61% of the mass goes with the first, up and down; its end moves most.
    let first = &r.modes[0];
    assert!((first.share[2] - 0.613).abs() < 0.02 && first.share[1] < 0.01, "{:?}", first.share);
    assert!(first.peak.1[0] > 149.0);
    assert!((r.mass - 150.0 * 50.0 * 1.24e-6).abs() < 1e-9);
}

#[test]
fn held_at_both_ends() {
    let r = modes(&beam(150.0, 10.0, 5.0, true, 4.0), &ModalOptions { modes: 1, ..Default::default() }).unwrap();
    let e = by_hand(4.7300, 150.0, 5.0);
    assert!((r.modes[0].hz / e - 1.0).abs() < 0.03, "{} vs {e}", r.modes[0].hz);
}

#[test]
fn a_weight_on_the_end_slows_it() {
    let p = beam(150.0, 10.0, 5.0, false, 4.0);
    let end = tris_where(&p.vertices, &p.triangles, |q| q[0] == 150.0);
    let kg = 0.2;
    let r = modes(&p, &ModalOptions { modes: 1, carried: vec![Carried { on: CarriedOn::Triangles(end), kg, high: [0.0; 3], wide: [[0.0; 3]; 3] }], ..Default::default() }).unwrap();
    // k = 3 E I / L^3 with the weight and 0.243 of the beam's own on it.
    let k = 3.0 * 2300e6 * (0.01 * 0.005f64.powi(3) / 12.0) / 0.15f64.powi(3);
    let e = (k / (kg + 0.2427 * 9.3e-3)).sqrt() / std::f64::consts::TAU;
    assert!((r.modes[0].hz / e - 1.0).abs() < 0.02, "{} vs {e}", r.modes[0].hz);
    assert!((r.mass - kg - 9.3e-3).abs() < 1e-9);
}

#[test]
fn a_weight_that_stands_off_the_end_swings_on_its_arm() {
    let p = beam(150.0, 10.0, 5.0, false, 4.0);
    let end = tris_where(&p.vertices, &p.triangles, |q| q[0] == 150.0);
    let (kg, off) = (0.2, 40.0);
    let r = modes(&p, &ModalOptions { modes: 2, carried: vec![Carried { on: CarriedOn::Triangles(end), kg, high: [off, 0.0, 0.0], wide: [[0.0; 3]; 3] }], ..Default::default() }).unwrap();
    // How far its middle goes for each newton on it: the end goes and turns, and it with that.
    let hz = |h: f64, w: f64| {
        let (l, a, ei) = (0.15, 0.001 * off, 2300e6 * w * h.powi(3) / 12.0);
        let gives = (l * l * l / 3.0 + a * l * l + a * a * l) / ei;
        (1.0 / gives / (kg + 0.2427 * 9.3e-3 * (l * l * l / 3.0 / ei) / gives)).sqrt() / std::f64::consts::TAU
    };
    for (m, e) in r.modes.iter().zip([hz(0.005, 0.01), hz(0.01, 0.005)]) {
        assert!((m.hz / e - 1.0).abs() < 0.02, "{} vs {e}", m.hz);
    }
    assert!((r.mass - kg - 9.3e-3).abs() < 1e-9);
}

#[test]
fn it_swings_most_at_its_own_frequency() {
    assert!((amplification(50.0, 50.0, 0.05) - 10.0).abs() < 1e-9);
    assert!((amplification(0.0, 50.0, 0.05) - 1.0).abs() < 1e-12);
    assert!(amplification(150.0, 50.0, 0.05) < 0.13);
}
