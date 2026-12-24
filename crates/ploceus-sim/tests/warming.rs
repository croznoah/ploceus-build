//! Temperatures over time against closed forms.

use ploceus_geom::{Vec3, v3};
use ploceus_sim::solidmesh::SolidMesh;
use ploceus_sim::thermal::*;
use std::time::Duration;

fn block(lo: Vec3, hi: Vec3) -> SolidMesh {
    SolidMesh::cuboid(lo, hi)
}

fn opts(cell: f64) -> ThermalOptions {
    ThermalOptions { cell: Some(cell), budget: Duration::from_secs(20), ..Default::default() }
}

/// A small aluminium block in still air is as warm everywhere: `P / hA (1 - e^(-t hA / C))`.
#[test]
fn a_lump_warms_and_cools_as_by_hand() {
    let mut p = ThermalPart::new("block", block(v3(0.0, 0.0, 0.0), v3(20.0, 20.0, 20.0)), 167.0);
    p.emissivity = 0.0;
    p.holds = 2700.0 * 900.0;
    let mut s = ThermalSetup::new(vec![p], 20.0);
    s.h_outside = 10.0;
    s.sources.push(HeatSource { name: "heat".into(), part: 0, watts: 1.0, region: Region::Whole });
    let ha = 10.0 * 6.0 * 4e-4;
    let tau = 8e-6 * 2700.0 * 900.0 / ha;
    let up = over_time(&s, &opts(2.0), Course::Warms).unwrap();
    assert!(up.settled);
    for x in [0.1, 0.5, 1.0, 2.0, 4.0] {
        let t = x * tau;
        let e = 20.0 + (1.0 - (-x as f64).exp()) / ha;
        assert!((up.max_at(0, t) - e).abs() < 0.15, "{t}: {} vs {e}", up.max_at(0, t));
    }
    // To half of the way: ln 2 of it.
    let half = up.when(0, 20.0 + 0.5 / ha, false).unwrap();
    assert!((half / (tau * 2f64.ln()) - 1.0).abs() < 0.01, "{half}");
    assert!(up.when(0, 20.0 + 1.1 / ha, false).is_none());
    let down = over_time(&s, &opts(2.0), Course::Cools).unwrap();
    let half = down.when(0, 20.0 + 0.5 / ha, true).unwrap();
    assert!((half / (tau * 2f64.ln()) - 1.0).abs() < 0.01, "{half}");
    assert!((down.max(0, 0) - 20.0 - 1.0 / ha).abs() < 0.05);
}

/// One side of a 10 mm plastic wall held hot, the other shut: the far side follows
/// `1 - 4/pi sum (-1)^n / (2n+1) e^(-(2n+1)^2 pi^2 Fo / 4)`.
#[test]
fn heat_soaks_through_a_wall_as_by_hand() {
    let (k, holds, l) = (0.2, 2.0e6, 10.0);
    let mut p = ThermalPart::new("wall", block(v3(0.0, 0.0, 0.0), v3(l, 6.0, 6.0)), k);
    p.emissivity = 0.0;
    p.holds = holds;
    let mut s = ThermalSetup::new(vec![p], 20.0);
    s.h_outside = 0.0;
    let near = Region::Box { lo: v3(-1.0, -1.0, -1.0), hi: v3(1e-6, 9.0, 9.0) };
    s.boundaries = vec![Boundary::Fixed { region: near, temp_c: 120.0 }];
    let r = over_time(&s, &opts(0.5), Course::Warms).unwrap();
    let a = k / holds;
    let far: Vec<usize> = r.steady.field.iter().enumerate().filter(|(_, c)| c.0.x > l - 0.6).map(|c| c.0).collect();
    for fo in [0.1, 0.2, 0.5, 1.0] {
        let t = fo * (l * 1e-3f64).powi(2) / a;
        let x = r.steady.field[far[0]].0.x / l;
        let e: f64 = 1.0 - (0..40).map(|n| { let m = (2 * n + 1) as f64 * std::f64::consts::FRAC_PI_2; 2.0 / m * (m * x).sin() * (-m * m * fo).exp() }).sum::<f64>();
        let got = (f64::from(r.at(t)[far[0]]) - 20.0) / 100.0;
        assert!((got - e).abs() < 0.006, "Fo {fo}: {got} vs {e}");
    }
}
