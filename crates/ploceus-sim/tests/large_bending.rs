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

/// How much of its length a strip of neo-Hookean rubber, 45 wide and `long`, has lost when it goes aside: it slides on what it
/// stands on, its top is held sideways, and it gets no thicker. Worked out by the small moves of what is already squeezed
/// (Biot, Mechanics of Incremental Deformations, 1965), for rubber that keeps its volume: f'' (y) goes by k and by k l^2.
fn strip_goes_aside_at(long: f64) -> f64 {
    let sign = |l: f64| {
        let k = std::f64::consts::PI / (2.0 * long * l);
        let half = 22.5 / l;
        let (along, across) = (l * l, 1.0 / (l * l));
        let row = |q: f64| (across * (q * q + k * k) * (q * half).cosh(), ((along + 2.0 * across) * k * k * q - across * q * q * q) * (q * half).sinh());
        let (a, b) = (row(k), row(k * l * l));
        a.0 * b.1 - b.0 * a.1
    };
    let (mut hi, mut step) = (0.999, 1e-3);
    while step > 1e-9 {
        if sign(hi) * sign(hi - step) < 0.0 { step *= 0.1 } else { hi -= step }
    }
    1.0 - hi
}

/// A box `long` by the last of `ys` by `z`, its faces cut along each of `ys`.
fn in_bands(long: f64, ys: &[f64], z: f64) -> (Vec<P3>, Vec<[u32; 3]>) {
    let v: Vec<P3> = ys.iter().flat_map(|&y| [[0.0, y, 0.0], [long, y, 0.0], [long, y, z], [0.0, y, z]]).collect();
    let mut t = Vec::new();
    for k in 0..ys.len() as u32 - 1 {
        for i in 0..4 {
            let (a, b) = (4 * k + i, 4 * k + (i + 1) % 4);
            t.extend([[a, a + 4, b], [b, a + 4, b + 4]]);
        }
    }
    let last = 4 * (ys.len() as u32 - 1);
    t.extend([[0, 1, 2], [0, 2, 3], [last, last + 2, last + 1], [last, last + 3, last + 2]]);
    (v, t)
}

#[test]
fn squat_rubber_goes_aside_no_sooner_than_it_does() {
    let (e, nu) = (5.52, 0.495);
    for (long, size) in [(120.0, 12.0), (80.0, 10.0), (60.0, 8.0)] {
        // (Held along a narrow line of its top only: all of it held sideways could not spread there.)
        let (v, t) = in_bands(long, &[0.0, 21.5, 23.5, 45.0], 10.0);
        let line = at(&v, &t, |q| q[0] == long && (21.5..=23.5).contains(&q[1]));
        let slide = |n: &str, t| Support { name: n.into(), triangles: t, kind: SupportKind::Slide };
        let top = at(&v, &t, |q| q[0] == long);
        let l = 1.0 - strip_goes_aside_at(long);
        // (What presses it so much shorter, of what it was: mu (l - l^-3) with no thickening and its volume kept.)
        let by_hand = e / 3.0 * (1.0 / (l * l * l) - l) * 450.0;
        let supports = vec![slide("x", at(&v, &t, |q| q[0] == 0.0)), slide("z", at(&v, &t, |q| q[2] == 0.0)), slide("Z", at(&v, &t, |q| q[2] == 10.0)), Support { name: "line".into(), triangles: line, kind: SupportKind::Directions(vec![[0.0, 1.0, 0.0]]) }];
        let options = FeaOptions { budget: Duration::from_secs(600), size: Some(size), adaptive: false, ..Default::default() };
        let p = FeaProblem { vertices: v, triangles: t, material: Elastic::isotropic(e, nu, 0.0), supports, loads: vec![Load::force("top", top, [-1.5 * by_hand, 0.0, 0.0])], options };
        let linear = ploceus_sim::buckling::buckling(&p, &Default::default()).unwrap().factors[0] * 1.5 * by_hand;
        let r = bend(&p, &LargeOptions { law: Law::Rubber { e, nu }, aside: true, first: 0.1, ..Default::default() }).unwrap();
        let got = r.aside.map(|a| 1.5 * by_hand * a);
        eprintln!("{long} long: goes aside at {got:?} N, by hand {by_hand:.1} ({:.1}% shorter); linear {linear:.1}; {} tets, {:?}", 100.0 * (1.0 - l), r.mesh.tets.len(), r.time);
        assert!((0.93..1.02).contains(&(got.unwrap() / by_hand)), "{long}: {got:?} for {by_hand}");
    }
}

/// How much a part is squeezed goes by where it takes its load: a long block pressed on a strip of its top as much as one of
/// just that strip, about; an arm that only bends, not at all.
#[test]
fn what_is_pressed_is_squeezed_and_what_only_bends_is_not() {
    let (v, t) = in_bands(12.0, &[0.0, 50.0, 70.0, 120.0], 45.0);
    let solved = |held: Vec<u32>, load: Load| {
        let options = FeaOptions { budget: Duration::from_secs(60), size: Some(6.0), adaptive: false, ..Default::default() };
        solve(&FeaProblem { vertices: v.clone(), triangles: t.clone(), material: Elastic::isotropic(5.0, 0.48, 0.0), supports: vec![Support::fixed("held", held)], loads: vec![load], options }).unwrap().squeeze()
    };
    let strip = at(&v, &t, |q| q[0] == 12.0 && (50.0..=70.0).contains(&q[1]));
    let pressed = solved(at(&v, &t, |q| q[0] == 0.0), Load::force("strip", strip, [-900.0, 0.0, 0.0]));
    // 1 MPa on it: a fifth where it could spread, less as its foot is held.
    assert!((0.08..0.2).contains(&pressed), "{pressed}");
    let bent = solved(at(&v, &t, |q| q[1] == 0.0), Load::force("end", at(&v, &t, |q| q[1] == 120.0), [-5.0, 0.0, 0.0]));
    assert!(bent.abs() < 0.02 * pressed, "{bent}");
}
