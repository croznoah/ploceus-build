//! Shaking against closed forms: a weight on a thin arm is a spring and a mass.

use ploceus_sim::fea::*;
use ploceus_sim::modal::{Carried, CarriedOn};
use ploceus_sim::shaking::*;
use ploceus_sim::tetmesh::{P3, box_surface};
use std::f64::consts::{FRAC_PI_2, TAU};
use std::time::Duration;

const L: f64 = 100.0;
const B: f64 = 12.0;
const H: f64 = 5.0;
const E: f64 = 2300.0;
const KG: f64 = 0.5;

fn tris_where(v: &[P3], t: &[[u32; 3]], f: impl Fn(P3) -> bool) -> Vec<u32> {
    t.iter().enumerate().filter(|(_, tri)| tri.iter().all(|&i| f(v[i as usize]))).map(|(i, _)| i as u32).collect()
}

/// An arm along x, held at its start.
fn arm(loads: impl Fn(Vec<u32>) -> Vec<Load>) -> (FeaProblem, Vec<u32>) {
    let (v, t) = box_surface([0.0; 3], [L, B, H]);
    let held = tris_where(&v, &t, |q| q[0] == 0.0);
    let end = tris_where(&v, &t, |q| q[0] == L);
    let p = FeaProblem {
        vertices: v,
        triangles: t,
        material: Elastic::isotropic(E, 0.0, 1240.0),
        supports: vec![Support::fixed("wall", held)],
        loads: loads(end.clone()),
        options: FeaOptions { budget: Duration::from_secs(30), size: Some(3.0), adaptive: false, ..Default::default() },
    };
    (p, end)
}

fn opts(end: &[u32], by: By, damping: f64) -> ShakeOptions {
    ShakeOptions { by, damping, along: vec![[0.0, 0.0, 1.0]], carried: weight(end), ..Default::default() }
}

/// How stiff the arm's end is, N/mm, and what it rings at with the weight on it (and 0.2427 of its own).
fn by_hand() -> (f64, f64) {
    let k = 3.0 * E * (B * H.powi(3) / 12.0) / L.powi(3);
    let kg = KG + 0.2427 * L * B * H * 1.24e-6;
    (k, (1e3 * k / kg).sqrt() / TAU)
}

/// The stress halfway along the arm's top, for a push on its end.
fn halfway(push: f64) -> f64 {
    6.0 * push * 0.5 * L / (B * H * H)
}

/// The part solved as it is at its worst moment, on another mesh.
fn then(p: &FeaProblem, r: &ShakeResult, carried: Vec<Carried>, pushed: Option<Load>) -> FeaResult {
    let mut loads = vec![Load::Pull(Pull { at: r.pull.clone(), carried })];
    if let Some(Load::Force { name, triangles, force }) = pushed {
        loads.push(Load::Force { name, triangles, force: force.map(|x| x * r.pushed) });
    }
    solve(&FeaProblem { loads, options: FeaOptions { size: Some(2.6), ..p.options.clone() }, ..p.clone() }).unwrap()
}

fn weight(end: &[u32]) -> Vec<Carried> {
    vec![Carried { on: CarriedOn::Triangles(end.to_vec()), kg: KG, high: [0.0; 3], wide: [[0.0; 3]; 3] }]
}

fn stress_halfway(r: &FeaResult) -> f64 {
    von_mises(&r.stress_at([0.5 * L, 0.5 * B, H - 1e-6]).unwrap())
}

fn close(a: f64, b: f64, by: f64) {
    assert!((a / b - 1.0).abs() < by, "{a} is not {b}");
}

#[test]
fn at_its_own_speed_it_swings_by_its_damping() {
    let (p, end) = arm(|_| Vec::new());
    let (k, own) = by_hand();
    let damping = 0.05;
    // Looked for over a range: the worst is where it rings.
    let r = shake(&p, &opts(&end, By::Speeds { hz: (0.6 * own, 1.5 * own), sway: Sway::Distance(0.1) }, damping)).unwrap();
    close(r.hz, own, 0.02);
    let far = 0.1 / (2.0 * damping);
    close(r.far.0, far, 0.03);
    // Solved at that moment, it goes as far, with the most stress by the wall.
    let s = then(&p, &r, weight(&end), None);
    close(s.max_displacement.value, far, 0.04);
    close(stress_halfway(&s), halfway(k * far), 0.05);
    assert!(s.max_von_mises_away_from_sharp_edges.unwrap_or(s.max_von_mises).value > 1.6 * halfway(k * far));
    // The curve peaks there too.
    let top = r.curve.iter().max_by(|a, b| a.1.total_cmp(&b.1)).unwrap();
    close(top.0, own, 0.03);
}

#[test]
fn well_above_it_the_weight_stays_still() {
    let (p, end) = arm(|_| Vec::new());
    let (_, own) = by_hand();
    let r = shake(&p, &opts(&end, By::Speeds { hz: (4.0 * own, 4.0 * own), sway: Sway::Distance(0.1) }, 0.02)).unwrap();
    // (Against what holds it, it goes as far as that does: r2 / (r2 - 1).)
    close(r.far.0, 0.1 * 16.0 / 15.0, 0.03);
}

#[test]
fn slowly_shaken_it_is_a_push() {
    // A slow push bends it as a still one, though few of the ways it rings are counted.
    let (p, end) = arm(|_| Vec::new());
    let push = Load::force("push", end.clone(), [0.0, 0.0, 2.0]);
    let r = shake(&p, &ShakeOptions { carried: Vec::new(), ..opts(&end, By::Speeds { hz: (0.5, 0.5), sway: Sway::Loads(vec![push.clone()]) }, 0.02) }).unwrap();
    let still = solve(&FeaProblem { loads: vec![push.clone()], ..p.clone() }).unwrap();
    close(r.far.0, still.max_displacement.value, 0.01);
    let s = then(&p, &r, Vec::new(), Some(push));
    close(stress_halfway(&s), halfway(2.0), 0.04);
    close(s.max_displacement.value, still.max_displacement.value, 0.01);
    // And its own weight sideways, held still and shaken slowly.
    let r = shake(&p, &ShakeOptions { carried: Vec::new(), ..opts(&end, By::Speeds { hz: (0.5, 0.5), sway: Sway::Acceleration(G) }, 0.02) }).unwrap();
    let still = solve(&FeaProblem { loads: vec![Load::gravity([0.0, 0.0, -1.0])], ..p.clone() }).unwrap();
    close(r.far.0, still.max_displacement.value, 0.01);
    close(then(&p, &r, Vec::new(), None).max_displacement.value, still.max_displacement.value, 0.01);
}

#[test]
fn random_shaking_is_as_miles_has_it() {
    let (p, end) = arm(|_| Vec::new());
    let (k, own) = by_hand();
    let (damping, s) = (0.03, 0.01);
    let r = shake(&p, &opts(&end, By::Random(vec![(1.0, s), (300.0, s)]), damping)).unwrap();
    let g = (FRAC_PI_2 * own / (2.0 * damping) * s).sqrt();
    let far = g * G / (TAU * own).powi(2);
    close(r.far.0, far, 0.03);
    close(r.hz, own, 0.1);
    let s = then(&p, &r, weight(&end), None);
    close(stress_halfway(&s), halfway(k * far), 0.05);
    close(s.max_displacement.value, far, 0.05);
}

#[test]
fn the_worst_way_is_found() {
    let (p, end) = arm(|_| Vec::new());
    let (_, own) = by_hand();
    let all = ShakeOptions { along: ShakeOptions::default().along, ..opts(&end, By::Speeds { hz: (own, own), sway: Sway::Acceleration(1000.0) }, 0.02) };
    let r = shake(&p, &all).unwrap();
    assert_eq!(r.along, Some([0.0, 0.0, 1.0]));
}

#[test]
fn a_test_level_adds_up_to_what_it_says() {
    // NASA GEVS acceptance: 10.0 g; ASTM D4169 truck, level II: 0.54 g.
    close(overall(&[(20.0, 0.013), (50.0, 0.08), (800.0, 0.08), (2000.0, 0.013)]), 10.0, 0.01);
    close(overall(&[(1.0, 0.00072), (3.0, 0.018), (4.0, 0.018), (6.0, 0.00072), (12.0, 0.00072), (16.0, 0.0036), (25.0, 0.0036), (30.0, 0.00072), (40.0, 0.0036), (80.0, 0.0036), (100.0, 0.00036), (200.0, 0.000018)]), 0.54, 0.02);
}
