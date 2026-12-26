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

/// A bar along z on its foot, `b` by `h` by `l`, pushed on its top.
fn bar(b: f64, h: f64, l: f64, push: P3, size: f64) -> FeaProblem {
    let (v, t) = box_surface([0.0; 3], [b, h, l]);
    let base = tris_where(&v, &t, |q| q[2] == 0.0);
    let top = tris_where(&v, &t, |q| q[2] == l);
    FeaProblem {
        vertices: v,
        triangles: t,
        material: Elastic::isotropic(2000.0, 0.3, 0.0),
        supports: vec![Support::fixed("base", base)],
        loads: vec![Load::force("top", top, push)],
        options: opts(size),
    }
}

/// A blade bent on edge, with nothing pressing along it, gives way sideways and turns:
/// P = 4.013 √(E I · G J) / L² for a load at the middle of its end.
#[test]
fn a_blade_bent_on_edge_goes_sideways() {
    // (The foot it is clamped by keeps it from warping there: less of the whole, the longer it is.)
    let off = [150.0, 300.0, 600.0].map(|l| {
        let (b, h, e) = (3.0f64, 30.0, 2000.0);
        let r = buckling(&bar(b, h, l, [0.0, 10.0, 0.0], 4.0), &BucklingOptions::default()).unwrap();
        let i = h * b.powi(3) / 12.0;
        let j = h * b.powi(3) / 3.0 * (1.0 - 0.63 * b / h);
        r.factors[0] / (4.013 * (e * i * e / 2.6 * j).sqrt() / (l * l) / 10.0) - 1.0
    });
    assert!(off[2].abs() < 0.04 && off[0] > off[1] && off[1] > off[2], "{off:?}");
}

/// A column pushed sideways as well bends 3 (tan β − β) / β³ times as far as it would without what
/// presses it, β = kL: at half of what buckles it, 1.98 times.
#[test]
fn what_bends_it_the_way_it_buckles_is_told() {
    let p = bar(10.0, 14.0, 200.0, [0.2, 0.0, -10.0], 3.4);
    let r = buckling(&p, &BucklingOptions::default()).unwrap();
    let beta = std::f64::consts::FRAC_PI_2 * 0.5f64.sqrt();
    let more = 3.0 * (beta.tan() - beta) / beta.powi(3) - 1.0;
    assert!((r.leans.bends / more - 1.0).abs() < 0.03, "{:?} vs {more}", r.leans);
    // The bending at its foot is tan β / β times as much. (More at the clamp's very edge.)
    // Of what is there at first: that bending, and what presses it, which are both most on one side.
    let bent = 0.2 * 200.0 / (14.0 * 100.0 / 6.0);
    let more = bent * (beta.tan() / beta - 1.0) / (bent + 10.0 / 140.0);
    assert!(r.leans.strains > 0.9 * more && r.leans.strains < 1.1 * more, "{:?} vs {more}", r.leans);
    assert!(r.leans.most >= 0.99 * r.leans.strains, "{:?}", r.leans);
    // Pushed only the way it is stiffer, it buckles the other way all the same, and bends less for it.
    let first = r.factors[0];
    let r = buckling(&bar(10.0, 14.0, 200.0, [0.0, 0.2, -10.0], 3.4), &BucklingOptions::default()).unwrap();
    assert!((r.factors[0] / first - 1.0).abs() < 1e-3, "{} and {first}", r.factors[0]);
    let beta = std::f64::consts::FRAC_PI_2 * (0.5f64 / 1.96).sqrt();
    let more = 3.0 * (beta.tan() - beta) / beta.powi(3) - 1.0;
    assert!((r.leans.bends / more - 1.0).abs() < 0.05, "{:?} vs {more}", r.leans);
}

/// Enough is enough, and never more than there is.
#[test]
fn it_stops_once_that_is_enough() {
    let p = bar(10.0, 14.0, 200.0, [0.1, 0.0, -10.0], 3.4);
    let all = buckling(&p, &BucklingOptions::default()).unwrap();
    let some = buckling(&p, &BucklingOptions { enough: Some(0.5 * all.factors[0]), ..Default::default() }).unwrap();
    assert!(some.factors[0] >= 0.5 * all.factors[0] && some.factors[0] <= 1.001 * all.factors[0], "{:?} {:?}", some.factors, all.factors);
    let more = buckling(&p, &BucklingOptions { enough: Some(2.0 * all.factors[0]), ..Default::default() }).unwrap();
    assert!(!more.at_least && more.factors == all.factors, "{:?} {:?}", more.factors, all.factors);
    // A stub is far from it, which a few steps show.
    let stub = buckling(&bar(20.0, 20.0, 30.0, [0.0, 0.0, -10.0], 4.0), &BucklingOptions { enough: Some(20.0), ..Default::default() }).unwrap();
    assert!(stub.factors[0] >= 20.0 && stub.lanczos_steps <= 12, "{:?} in {}", stub.factors, stub.lanczos_steps);
}

/// A wall it only leans on holds it up while it is pressed on it, and not where the load takes it away.
#[test]
fn a_wall_it_comes_away_from_does_not_hold_it() {
    let free = bar(10.0, 14.0, 200.0, [0.1, 0.0, -10.0], 3.4);
    let mut by_a_wall = free.clone();
    let side = tris_where(&free.vertices, &free.triangles, |q| q[0] == 0.0);
    by_a_wall.supports.push(Support::pushes("wall", side));
    let alone = buckling(&free, &BucklingOptions::default()).unwrap().factors[0];
    let r = buckling(&by_a_wall, &BucklingOptions::default()).unwrap().factors[0];
    assert!((r / alone - 1.0).abs() < 0.25, "{r} beside a wall, {alone} without");
}
