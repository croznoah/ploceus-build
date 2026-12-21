//! The coarse CFD against the network model on a simple box, its mass balance, and the dead
//! air it finds where nothing flows.

use ploceus_sim::airflow_cfd::*;
use ploceus_sim_testmods::timing;

/// The default settings, the time budget scaled by this thread's share of a core (1 on a quiet
/// machine): the crate's other tests run beside these.
fn cfd() -> CfdSettings {
    let d = CfdSettings::default();
    CfdSettings { budget: d.budget.mul_f64(timing::starved()), ..d }
}

/// A box of air 100 x 60 x 40 mm in 2 mm cells.
fn grid() -> AirGrid {
    let n = [50, 30, 20];
    AirGrid { n, lo: [0.0, 0.0, 0.0], cell: 2.0, air: vec![true; n[0] * n[1] * n[2]] }
}

/// The cells on a face of the box (axis, low or high side) within a rectangle of the other two.
fn patch(g: &AirGrid, axis: usize, high: bool, a: (f64, f64), b: (f64, f64)) -> Vec<usize> {
    (0..g.air.len())
        .filter(|&c| {
            let ijk = [c % g.n[0], (c / g.n[0]) % g.n[1], c / (g.n[0] * g.n[1])];
            let on = if high { ijk[axis] == g.n[axis] - 1 } else { ijk[axis] == 0 };
            let p = g.centre(c);
            let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
            on && p[u] >= a.0 && p[u] <= a.1 && p[v] >= b.0 && p[v] <= b.1
        })
        .collect()
}

fn fan() -> Vec<(f64, f64)> {
    vec![(0.0, 30.0), (5.0, 22.0), (10.0, 10.0), (13.0, 0.0)]
}

#[test]
fn a_simple_box_matches_the_network_and_balances() {
    let g = grid();
    let op = vec![
        Opening { name: "fan".into(), kind: OpeningKind::Fan { curve: fan(), blows_in: true }, cells: patch(&g, 0, false, (10.0, 50.0), (5.0, 35.0)), z_mm: 20.0 },
        Opening { name: "end".into(), kind: OpeningKind::Vent { area_mm2: 200.0, cd: 0.61 }, cells: patch(&g, 0, true, (20.0, 40.0), (10.0, 30.0)), z_mm: 20.0 },
        Opening { name: "top".into(), kind: OpeningKind::Vent { area_mm2: 100.0, cd: 0.61 }, cells: patch(&g, 2, true, (70.0, 90.0), (20.0, 40.0)), z_mm: 40.0 },
    ];
    let set = cfd();
    let r = solve(&g, &op, &set).unwrap();
    let net = network_of(&op, &set).unwrap();
    let sum: f64 = r.flows.iter().map(|x| x.1).sum();
    let fan_q = r.flows[0].1;
    assert!(fan_q > 1.0, "{:?}", r.flows);
    assert!(sum.abs() < 1e-6 * fan_q, "mass: {sum} of {fan_q}");
    for ((n, q), (_, w)) in r.flows.iter().zip(&net) {
        assert!((q - w).abs() < 0.03 * fan_q, "{n}: CFD {q} vs network {w}");
    }
    // Its own no-approach balance is the network too.
    for ((_, q), (_, w)) in r.network.iter().zip(&net) {
        assert!((q - w).abs() < 1e-3 * fan_q, "{q} vs {w}");
    }
    // The bigger vent takes the larger share of what the fan blows, out.
    assert!(r.flows[1].1 < r.flows[2].1 && r.flows[2].1 < 0.0, "{:?}", r.flows);
    assert!(r.converged, "{r:?}");
}

#[test]
fn air_far_from_a_short_circuit_is_dead() {
    let g = grid();
    // In and out on the same end, side by side: the far end of the box hardly moves.
    let op = vec![
        Opening { name: "fan".into(), kind: OpeningKind::Fan { curve: fan(), blows_in: true }, cells: patch(&g, 0, false, (2.0, 22.0), (5.0, 35.0)), z_mm: 20.0 },
        Opening { name: "out".into(), kind: OpeningKind::Vent { area_mm2: 300.0, cd: 0.61 }, cells: patch(&g, 0, false, (38.0, 58.0), (5.0, 35.0)), z_mm: 20.0 },
    ];
    let r = solve(&g, &op, &cfd()).unwrap();
    let (vol, at) = r.dead_zone.expect("a dead zone");
    assert!(at[0] > 50.0 && vol > 20.0, "dead zone {vol} ml at {at:?}");
    assert!(r.dead_share > 0.2, "{}", r.dead_share);
    // Through flow end to end: much less of it is dead.
    let through = vec![
        op[0].clone(),
        Opening { name: "out".into(), kind: OpeningKind::Vent { area_mm2: 300.0, cd: 0.61 }, cells: patch(&g, 0, true, (2.0, 58.0), (2.0, 38.0)), z_mm: 20.0 },
    ];
    let r2 = solve(&g, &through, &cfd()).unwrap();
    assert!(r2.dead_share < 0.5 * r.dead_share, "{} vs {}", r2.dead_share, r.dead_share);
}

/// The flows are a function of the grid and openings only: a budget too short refuses the run,
/// never returns flows from fewer passes (which moved with machine load).
#[test]
fn a_short_budget_refuses_or_gives_the_same_flows() {
    let g = grid();
    let op = vec![
        Opening { name: "fan".into(), kind: OpeningKind::Fan { curve: fan(), blows_in: true }, cells: patch(&g, 0, false, (10.0, 50.0), (5.0, 35.0)), z_mm: 20.0 },
        Opening { name: "top".into(), kind: OpeningKind::Vent { area_mm2: 100.0, cd: 0.61 }, cells: patch(&g, 2, true, (70.0, 90.0), (20.0, 40.0)), z_mm: 40.0 },
    ];
    let set = |ms| CfdSettings { budget: std::time::Duration::from_millis(ms), ..CfdSettings::default() };
    let full = solve(&g, &op, &set(600_000)).unwrap();
    let mut refused = 0;
    for ms in [0, 1, 5, 20, 100, 400] {
        match solve(&g, &op, &set(ms)) {
            Ok(r) => {
                for ((_, a), (_, b)) in r.flows.iter().zip(&full.flows) {
                    assert_eq!(a.to_bits(), b.to_bits(), "{ms} ms: {:?} vs {:?}", r.flows, full.flows);
                }
                assert_eq!(r.iterations, full.iterations, "{ms} ms");
            }
            Err(e) => {
                assert!(e.contains("did not finish within its budget"), "{ms} ms: {e}");
                refused += 1;
            }
        }
    }
    assert!(refused >= 1, "a 0 ms budget must refuse");
}
