//! A round bar given as few flat facets, with the surface they stand for: every solver takes it as round.

use ploceus_sim::assembly::{self, AssemblyOptions, Joint};
use ploceus_sim::buckling::{BucklingOptions, buckling};
use ploceus_sim::fea::{Elastic, FeaOptions, FeaProblem, Load, Support, SurfaceRef, SurfaceSnap};
use ploceus_sim::modal::{ModalOptions, modes};
use std::f64::consts::PI;
use std::sync::Arc;

const R: f64 = 4.0;
const SIDES: usize = 9;
const E: f64 = 200_000.0;

/// Facets `0..2 * SIDES` are the round side.
struct Round;
impl SurfaceSnap for Round {
    fn face_of(&self, tri: u32) -> u32 {
        (tri as usize >= 2 * SIDES) as u32
    }
    fn project(&self, face: u32, p: [f64; 3]) -> Option<[f64; 3]> {
        let r = p[0].hypot(p[1]);
        Some(if face == 0 { [p[0] * R / r, p[1] * R / r, p[2]] } else { p })
    }
}

/// From `z0` to `z1`: its side, then its lower end, then its upper end.
fn bar(z0: f64, z1: f64) -> (Vec<[f64; 3]>, Vec<[u32; 3]>) {
    let n = SIDES as u32;
    let ring = |z: f64| (0..SIDES).map(move |i| { let a = 2.0 * PI * i as f64 / SIDES as f64; [R * a.cos(), R * a.sin(), z] });
    let v: Vec<[f64; 3]> = ring(z0).chain(ring(z1)).chain([[0.0, 0.0, z0], [0.0, 0.0, z1]]).collect();
    let next = |i: u32| (i + 1) % n;
    let mut t: Vec<[u32; 3]> = (0..n).flat_map(|i| [[i, next(i), n + next(i)], [i, n + next(i), n + i]]).collect();
    t.extend((0..n).map(|i| [2 * n, next(i), i]));
    t.extend((0..n).map(|i| [2 * n + 1, n + i, n + next(i)]));
    (v, t)
}

fn low() -> Vec<u32> {
    (2 * SIDES as u32..3 * SIDES as u32).collect()
}
fn high() -> Vec<u32> {
    (3 * SIDES as u32..4 * SIDES as u32).collect()
}

fn problem(z0: f64, z1: f64, supports: Vec<Support>, loads: Vec<Load>) -> FeaProblem {
    let (vertices, triangles) = bar(z0, z1);
    let material = Elastic::isotropic(E, 0.0, 7850.0);
    FeaProblem { vertices, triangles, material, supports, loads, options: FeaOptions { surface: Some(SurfaceRef(Arc::new(Round))), initial_tets: 6_000, ..Default::default() } }
}

fn near(got: f64, want: f64, by: f64, what: &str) {
    assert!((got / want - 1.0).abs() < by, "{what}: {got}, by hand {want}");
}

fn inertia() -> f64 {
    PI * R.powi(4) / 4.0
}

#[test]
fn it_buckles_as_a_round_one() {
    let l = 160.0;
    let p = problem(0.0, l, vec![Support::fixed("foot", low())], vec![Load::force("top", high(), [0.0, 0.0, -100.0])]);
    let r = buckling(&p, &BucklingOptions::default()).unwrap();
    near(r.factors[0], PI * PI * E * inertia() / (4.0 * l * l) / 100.0, 0.02, "times the load");
}

#[test]
fn it_rings_as_a_round_one() {
    let l = 160.0;
    let p = problem(0.0, l, vec![Support::fixed("foot", low())], vec![]);
    let r = modes(&p, &ModalOptions::default()).unwrap();
    let by_length = 7850.0e-9 * PI * R * R;
    // (N/mm2 and kg: a newton is 1000 kg mm/s2.)
    let want = 1.875_104f64.powi(2) / (2.0 * PI) * (1000.0 * E * inertia() / (by_length * l.powi(4))).sqrt();
    near(r.modes[0].hz, want, 0.01, "Hz");
}

#[test]
fn two_halves_joined_bend_and_buckle_as_a_round_one() {
    let l = 160.0;
    let a = problem(0.0, 0.5 * l, vec![Support::fixed("foot", low())], vec![]);
    let b = problem(0.5 * l, l, vec![], vec![Load::force("top", high(), [1.0, 0.0, -100.0])]);
    let r = assembly::solve(&[a, b], &[Joint { parts: (0, 1), glued: true, welded: false, friction: 0.0, seam: None }], &[], &AssemblyOptions { enough: Some(1e6), ..Default::default() }).unwrap();
    near(r.bodies[1].max_displacement.value, l.powi(3) / (3.0 * E * inertia()), 0.03, "mm");
    let b = r.buckles.expect("asked for").expect("found");
    near(b.factor, PI * PI * E * inertia() / (4.0 * l * l) / 100.0, 0.03, "times the load");
}
