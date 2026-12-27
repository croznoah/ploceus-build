//! The published NAFEMS benchmarks for heat through solids ("The Standard NAFEMS Benchmarks", TNSB rev. 3,
//! October 1990): the one temperature each asks for. Lengths there are in m, here in mm.

use ploceus_geom::v3;
use ploceus_sim::solidmesh::SolidMesh;
use ploceus_sim::thermal::*;
use std::f64::consts::PI;

fn near(got: f64, want: f64, by: f64, what: &str) {
    println!("{what}: {got:.3}, published {want} ({:+.2}%)", 100.0 * (got / want - 1.0));
    assert!((got / want - 1.0).abs() < by, "{what}: {got}, published {want}");
}

fn within(lo: [f64; 3], hi: [f64; 3]) -> Region {
    Region::Box { lo: v3(lo[0], lo[1], lo[2]), hi: v3(hi[0], hi[1], hi[2]) }
}

/// A block from the origin, in a room of 0 degrees, that nothing leaves but by what `boundaries` says.
fn block(size: [f64; 3], k: f64, holds: f64, boundaries: Vec<Boundary>) -> ThermalSetup {
    let mut p = ThermalPart::new("block", SolidMesh::cuboid(v3(0.0, 0.0, 0.0), v3(size[0], size[1], size[2])), k);
    (p.emissivity, p.holds) = (0.0, holds);
    let mut s = ThermalSetup::new(vec![p], 0.0);
    s.h_outside = 0.0;
    s.boundaries = boundaries;
    s
}

fn opts(cell: f64) -> ThermalOptions {
    ThermalOptions { cell: Some(cell), ..Default::default() }
}

/// T2: a bar at 1000 K at one end, the other radiating to 300 K.
#[test]
fn t2_a_bar_that_radiates_at_its_end() {
    let zero = 273.15;
    let sides = Boundary::Insulated { region: within([-1.0; 3], [99.9, 11.0, 11.0]) };
    let hot = Boundary::Fixed { region: within([-1.0; 3], [0.01, 11.0, 11.0]), temp_c: 1000.0 - zero };
    let mut s = block([100.0, 10.0, 10.0], 55.6, 0.0, vec![sides, hot]);
    s.parts[0].emissivity = 0.98;
    s.ambient_c = 300.0 - zero;
    let r = solve(&s, &opts(1.0)).unwrap();
    let at = |x: f64| r.temp_at(v3(x, 5.5, 5.5)).unwrap();
    near(1.5 * at(99.5) - 0.5 * at(98.5) + zero, 927.0, 0.001, "T2, K");
}

/// T3: a bar at 0 degrees, one end of it kept there, the other at 100 sin(pi t / 40). What is worked out is
/// how it warms with that end at 100 from the start; a temperature that changes is many such steps, one after
/// the other (Duhamel).
#[test]
fn t3_a_bar_with_an_end_that_warms_and_cools() {
    let end = |lo: f64, hi: f64, temp_c: f64| Boundary::Fixed { region: within([lo, -1.0, -1.0], [hi, 11.0, 11.0]), temp_c };
    let s = block([100.0, 10.0, 10.0], 35.0, 7200.0 * 440.5, vec![end(-1.0, 0.01, 0.0), end(99.99, 101.0, 100.0)]);
    let r = over_time(&s, &opts(1.0), Course::Warms).unwrap();
    let beside = |x: f64| r.steady.field.iter().position(|(p, _, _)| (p.x - x).abs() < 0.01).unwrap();
    let (a, b) = (beside(79.5), beside(80.5));
    let step = |t: f64| { let f = r.at(t); 0.5 * f64::from(f[a] + f[b]) };
    let n = 640;
    let dt = 32.0 / n as f64;
    let end = |t: f64| (PI * t / 40.0).sin();
    let got: f64 = (0..n).map(|i| (end((i + 1) as f64 * dt) - end(i as f64 * dt)) * step(32.0 - (i as f64 + 0.5) * dt)).sum();
    near(got, 36.6, 0.01, "T3, degrees C");
}

/// T4: a plate 0.6 by 1 m with its foot at 100 degrees, one side shut, the other and the top cooled by air of 0.
#[test]
fn t4_a_plate_cooled_by_air() {
    let film = |lo: [f64; 3], hi: [f64; 3]| Boundary::Film { region: within(lo, hi), h: 750.0, air_c: 0.0 };
    let boundaries = vec![
        Boundary::Insulated { region: Region::Whole },
        film([599.9, 0.1, 0.1], [601.0, 1000.0, 4.9]),
        film([0.1, 999.9, 0.1], [600.0, 1001.0, 4.9]),
        Boundary::Fixed { region: within([-1.0; 3], [601.0, 0.01, 6.0]), temp_c: 100.0 },
    ];
    let r = solve(&block([600.0, 1000.0, 5.0], 52.0, 0.0, boundaries), &opts(5.0)).unwrap();
    let at = |x: f64| 0.5 * (r.temp_at(v3(x, 197.5, 2.5)).unwrap() + r.temp_at(v3(x, 202.5, 2.5)).unwrap());
    near(1.5 * at(597.5) - 0.5 * at(592.5), 18.3, 0.01, "T4, degrees C");
}
