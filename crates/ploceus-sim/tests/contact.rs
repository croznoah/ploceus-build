//! What one part presses on another with, against closed forms: an even pressure on meshes that do not
//! match, a cylinder on a flat (Hertz) and a press fit (Lamé), each small, middling and large.

use ploceus_sim::assembly::*;
use ploceus_sim::fea::{Elastic, FeaOptions, FeaProblem, Load, Support, SurfaceRef, SurfaceSnap};
use ploceus_sim::tetmesh::{P3, box_surface};
use std::sync::Arc;

const E: f64 = 2300.0;
const PI: f64 = std::f64::consts::PI;

fn at(p: &FeaProblem, f: impl Fn(P3) -> bool) -> Vec<u32> {
    p.triangles.iter().enumerate().filter(|(_, t)| t.iter().all(|&i| f(p.vertices[i as usize]))).map(|(i, _)| i as u32).collect()
}

fn made((vertices, triangles): (Vec<P3>, Vec<[u32; 3]>), options: FeaOptions) -> FeaProblem {
    FeaProblem { vertices, triangles, material: Elastic::isotropic(E, 0.0, 1240.0), supports: Vec::new(), loads: Vec::new(), options }
}

fn touching(friction: f64) -> Joint {
    Joint { parts: (0, 1), glued: false, welded: false, friction, seam: None }
}

/// Round faces along y about `mid`, by the way each triangle faces: of these radii, or flat.
struct Round {
    mid: [f64; 2],
    of: Vec<Option<f64>>,
}

impl SurfaceSnap for Round {
    fn face_of(&self, tri: u32) -> u32 {
        self.of[tri as usize].map_or(0, |r| (r * 1e6) as u32)
    }
    fn project(&self, face: u32, p: P3) -> Option<P3> {
        let r = (face > 0).then_some(face as f64 / 1e6)?;
        let (x, z) = (p[0] - self.mid[0], p[2] - self.mid[1]);
        let l = (x * x + z * z).sqrt();
        Some([self.mid[0] + r * x / l, p[1], self.mid[1] + r * z / l])
    }
}

/// A ring (or, with no hole, a disc) along y about `mid`, its round faces in `n` flats.
fn ring(mid: [f64; 2], inner: f64, outer: f64, long: f64, n: u32, size: f64, adaptive: bool) -> FeaProblem {
    let turn = |r: f64, i: u32, y: f64| { let a = 2.0 * PI * (i as f64 + 0.5) / n as f64; [mid[0] + r * a.sin(), y, mid[1] + r * a.cos()] };
    let (mut v, mut t): (Vec<P3>, Vec<[u32; 3]>) = Default::default();
    for (r, y) in [(outer, 0.0), (outer, long), (inner, 0.0), (inner, long)] {
        v.extend((0..n).map(|i| turn(r, i, y)));
    }
    let mut of = Vec::new();
    for i in 0..n {
        let j = (i + 1) % n;
        let quad = |a: u32, b: u32, c: u32, d: u32| [[a, b, c], [a, c, d]];
        t.extend(quad(i, n + i, n + j, j));
        of.extend([Some(outer); 2]);
        if inner > 0.0 {
            t.extend(quad(2 * n + i, 2 * n + j, 3 * n + j, 3 * n + i));
            of.extend([Some(inner); 2]);
            t.extend(quad(i, j, 2 * n + j, 2 * n + i));
            t.extend(quad(n + i, 3 * n + i, 3 * n + j, n + j));
            of.extend([None; 4]);
        }
    }
    if inner == 0.0 {
        v.truncate(2 * n as usize);
        v.extend([[mid[0], 0.0, mid[1]], [mid[0], long, mid[1]]]);
        for i in 0..n {
            let j = (i + 1) % n;
            t.extend([[i, j, 2 * n], [n + j, n + i, 2 * n + 1]]);
            of.extend([None; 2]);
        }
    }
    let volume: f64 = t.iter().map(|t| { let [a, b, c] = t.map(|i| v[i as usize]); a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0]) + a[2] * (b[0] * c[1] - b[1] * c[0]) }).sum();
    if volume < 0.0 {
        t.iter_mut().for_each(|t| t.swap(1, 2));
    }
    made((v, t), FeaOptions { size: Some(size), adaptive, surface: Some(SurfaceRef(Arc::new(Round { mid, of }))), ..Default::default() })
}

/// 2.3 MPa from block to block: everywhere on the joint, on meshes that have nothing in common.
#[test]
fn an_even_pressure_comes_through_even() {
    for s in [0.1, 1.0, 10.0] {
        let block = |lo: f64, h: f64| made(box_surface([0.0, 0.0, lo * s], [10.0 * s, 10.0 * s, (lo + 10.0) * s]), FeaOptions { size: Some(h * s), adaptive: false, ..Default::default() });
        let (mut a, mut b) = (block(0.0, 3.1), block(10.0, 2.3));
        a.supports.push(Support::fixed("floor", at(&a, |q| q[2] == 0.0)));
        b.loads.push(Load::force("top", at(&b, |q| q[2] == 20.0 * s), [0.0, 0.0, -230.0 * s * s]));
        let r = solve(&[a, b], &[touching(0.3)], &[], &AssemblyOptions::default()).unwrap();
        let spots = &r.joints[0].spots;
        let within = |x: &dyn Fn(&Spot) -> f64, by: f64, what: &str| {
            let (least, most) = spots.iter().map(x).fold((f64::INFINITY, 0.0f64), |(l, m), x| (l.min(x), m.max(x)));
            assert!(least > 2.3 * (1.0 - by) && most < 2.3 * (1.0 + by), "{s} times as large, {what}: {least} to {most}");
        };
        // (As the answers have it, by a patch of the joint. At one point of the two meshes it is off by up to 4.8%,
        // over less than a two hundredth of the joint.)
        let reach = 0.15 * spots.iter().map(|p| p.area).sum::<f64>().sqrt();
        let patch = |c: &Spot| {
            let near = spots.iter().filter(|p| (0..2).all(|k| (p.at[k] - c.at[k]).abs() <= reach));
            let (area, push) = near.fold((0.0, 0.0), |t, p| (t.0 + p.area, t.1 + p.area * p.press));
            push / area
        };
        within(&patch, 0.02, "by patches");
        within(&|p| p.press, 0.06, "at each point");
    }
}

/// Hertz, of a slice (no widening, so that it is flat): the pressure in the middle, and how wide it presses.
#[test]
fn a_cylinder_presses_on_a_flat_as_hertz_says() {
    let mut good = true;
    for s in [0.1, 1.0, 10.0] {
        let (r, half, long) = (10.0 * s, 1.0 * s, 0.3 * s);
        let p0 = half * (E / 2.0) / (2.0 * r);
        let force = 0.5 * PI * half * p0 * long;
        let mut low = made(box_surface([-5.0 * s, 0.0, -5.0 * s], [5.0 * s, long, 0.0]), FeaOptions { size: Some(0.25 * s), adaptive: false, ..Default::default() });
        let mut top = ring([0.0, r], 0.0, r, long, 240, 0.35 * s, false);
        low.supports.push(Support::fixed("floor", at(&low, |q| q[2] == -5.0 * s)));
        let push = at(&top, |q| q[2] > 1.98 * r);
        top.loads.push(Load::force("top", push, [0.0, 0.0, -force]));
        let got = solve(&[low, top], &[touching(0.0)], &[], &AssemblyOptions { max_refinements: 0, ..Default::default() }).unwrap();
        let j = &got.joints[0];
        let wide = j.area.1 / long / 2.0;
        eprintln!("{s}: {} of {force} N, hardest {} of {p0}, half width {wide} of {half}", j.press, j.hardest.0);
        good &= (j.press / force - 1.0).abs() < 0.005 && (j.hardest.0 / p0 - 1.0).abs() < 0.05 && (wide / half - 1.0).abs() < 0.08;
    }
    assert!(good);
}

/// Lamé: a solid shaft a hair too thick for its ring presses evenly all round.
#[test]
fn a_press_fit_presses_as_lame_says() {
    let mut good = true;
    for s in [0.1, 1.0, 10.0] {
        let (r, outer, more) = (10.0 * s, 20.0 * s, 0.02 * s);
        // (Both of one stuff that does not widen: shaft r/E, ring r/E (R2 + r2)/(R2 - r2).)
        let p = more / (r / E * (1.0 + (outer * outer + r * r) / (outer * outer - r * r)));
        let mut hub = ring([0.0; 2], r, outer, 3.0 * s, 60, 2.0 * s, false);
        let mut shaft = ring([0.0; 2], 0.0, r + more, 3.0 * s, 72, 2.0 * s, false);
        for b in [&mut hub, &mut shaft] {
            let end = at(b, |q| q[1] == 0.0);
            b.supports.push(Support::slide("end", end));
        }
        let got = solve(&[hub, shaft], &[touching(0.0)], &[], &AssemblyOptions { max_refinements: 1, ..Default::default() }).unwrap();
        let spots = &got.joints[0].spots;
        let area: f64 = spots.iter().map(|x| x.area).sum();
        let mean = spots.iter().map(|x| x.area * x.press).sum::<f64>() / area;
        let off = (spots.iter().map(|x| x.area * (x.press - mean) * (x.press - mean)).sum::<f64>() / area).sqrt();
        eprintln!("{s}: {mean} of {p}, off {off}");
        good &= (mean / p - 1.0).abs() < 0.03 && off < 0.05 * p;
    }
    assert!(good);
}

/// A shaft with play sinks through it onto its ring and is pushed into that: of one stuff they give alike, and
/// hardly rub by the middle of where they do. (The way through the play counted as sliding: each side was rubbed as hard as friction goes,
/// away from the middle of where it lies.)
#[test]
#[ignore = "nightly: 3 minutes of solving"]
fn play_is_not_slid_through() {
    let mut good = true;
    for (s, play) in [(1.0, 0.02), (1.0, 0.1), (3.0, 0.3)] {
        let (r, outer, long) = (10.0 * s, 20.0 * s, 1.0 * s);
        let mut hub = ring([0.0; 2], r, outer, long, 90, 1.2 * s, false);
        let mut shaft = ring([0.0; 2], 0.0, r - play, long, 90, 1.2 * s, false);
        let rim = at(&hub, |q| (q[0] * q[0] + q[2] * q[2]).sqrt() > 0.99 * outer);
        hub.supports.push(Support::fixed("rim", rim));
        for y in [0.0, long] {
            let end = at(&shaft, |q| q[1] == y);
            shaft.supports.push(Support::slide("end", end.clone()));
            shaft.loads.push(Load::force("down", end, [0.0, 0.0, -40.0 * s * s]));
        }
        let got = solve(&[hub, shaft], &[touching(0.4)], &[], &AssemblyOptions { max_refinements: 0, ..Default::default() }).unwrap();
        let (mut press, mut rubs, mut by) = (0.0, 0.0, 0.0);
        for q in &got.joints[0].spots {
            let l = (q.at[0] * q.at[0] + q.at[2] * q.at[2]).sqrt();
            press += q.press * q.area;
            if q.at[0].abs() < 0.1 * l && q.at[2] < 0.0 {
                by += q.press * q.area;
                rubs += ((q.push[0] * q.at[2] - q.push[2] * q.at[0]) / l).abs();
            }
        }
        eprintln!("{s}, play {play}: pressed with {press} N, {by} N by the middle and rubbed with {rubs} N there");
        good &= press > 75.0 * s * s && rubs < 0.1 * by;
    }
    assert!(good);
}

/// Under a loose shaft the skin of its ring reads far more than what pulls there, and is shut in: what pulls counts, or how
/// hard it is pressed, or all of it where that is less. More load never counts for less. (With the first two alone a pin
/// looked half as strong again the moment it pressed harder than its hole's metal yields at.)
#[test]
fn a_harder_push_on_a_loose_shaft_never_looks_safer() {
    let (r, outer, long, play) = (10.0, 20.0, 2.0, 0.1);
    let mut last = 0.0;
    let (mut less, mut more) = (0, 0.0f64);
    for push in [5.0, 20.0, 80.0, 320.0] {
        let mut hub = ring([0.0; 2], r, outer, long, 90, 1.2, false);
        let mut shaft = ring([0.0; 2], 0.0, r - play, long, 90, 1.2, false);
        let rim = at(&hub, |q| (q[0] * q[0] + q[2] * q[2]).sqrt() > 0.99 * outer);
        hub.supports.push(Support::fixed("rim", rim));
        for y in [0.0, long] {
            let end = at(&shaft, |q| q[1] == y);
            shaft.supports.push(Support::slide("end", end.clone()));
            shaft.loads.push(Load::force("down", end, [0.0, 0.0, -push / 2.0]));
        }
        let got = solve(&[hub, shaft], &[touching(0.0)], &[], &AssemblyOptions { max_refinements: 0, ..Default::default() }).unwrap();
        let hub = &got.bodies[0];
        let (all, counts) = (hub.von_mises.iter().copied().fold(0.0, f64::max), hub.max_von_mises_away_from_sharp_edges.unwrap_or(hub.max_von_mises).value);
        eprintln!("{push} N: {counts} MPa counts, of {all}; hardest {}, by its strips {}", got.joints[0].hardest.0, hub.by_its_strips);
        assert!(counts > last, "{push} N: {counts} MPa, after {last} at a quarter of that");
        assert!(counts >= 0.99 * got.joints[0].hardest.0 / 2.5 || !hub.by_its_strips, "{push} N: {counts} MPa under {}", got.joints[0].hardest.0);
        less += hub.by_its_strips as u32;
        more = more.max(all / counts);
        last = counts;
    }
    assert!(less == 4 && more > 1.3, "{less} of 4, by up to {more}");
}

/// A pin two degrees askew in its hole, held at one end, and the ring on it pulled sideways: what touches and what
/// slips settles, and the pin carries the pull. (It went round and round for three hundred rounds. With a degree, more
/// play or smaller elements it settled before too: of 24 such pins only this one did not.)
#[test]
fn a_pin_askew_in_its_hole_settles() {
    let steel = Elastic::isotropic(210_000.0, 0.29, 7850.0);
    let mut lug = ring([0.0; 2], 5.05, 15.0, 8.0, 48, 2.0, false);
    let mut pin = ring([0.0; 2], 0.0, 5.0, 28.0, 48, 2.0, false);
    pin.options.surface = None;
    let (sin, cos) = 2f64.to_radians().sin_cos();
    for v in &mut pin.vertices {
        let (x, y) = (v[0], v[1] - 14.0);
        *v = [x * cos + y * sin, y * cos - x * sin + 4.0, v[2]];
    }
    (lug.material, pin.material) = (steel.clone(), steel);
    let end = at(&pin, |q| q[1] < -9.0);
    pin.supports.push(Support::fixed("end", end));
    let side = at(&lug, |q| q[0].hypot(q[2]) > 14.9 && q[0] < -7.0);
    lug.loads.push(Load::force("pull", side, [-10_000.0, 0.0, 0.0]));
    let r = solve(&[pin, lug], &[touching(0.4)], &[], &AssemblyOptions { max_refinements: 0, ..Default::default() }).unwrap();
    assert!(r.rounds < 150, "{} rounds", r.rounds);
    assert!((0.9..1.3).contains(&(r.joints[0].press / 10_000.0)), "{} N", r.joints[0].press);
}
