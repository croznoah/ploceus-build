//! CAD files store the curve two round faces meet in as a spline fitted to a thousandth or so. A
//! cut that crossed such an edge found nothing there (the crossing was a hair off the face), and
//! an imported part could not be cut, or measured against another, wherever that happened.

use ploceus_geom::{Curve, Frame, SplineCurve, Vec3, v3};
use ploceus_kernel::*;
use std::f64::consts::TAU;

fn rod(at: Vec3, along: Vec3, r: f64, l: f64, name: &str) -> Body {
    extrude(&Frame::from_normal(at, along), &Profile::circle(r, "side"), l, &ExtrudeNames::new(name)).unwrap()
}

/// Half a tee: a thinner rod out of the side of a thicker, cut through the middle of both.
fn tee() -> Body {
    let whole = boolean(&rod(v3(0.0, 0.0, -20.0), Vec3::Z, 10.0, 40.0, "a"), &rod(Vec3::ZERO, Vec3::X, 6.0, 25.0, "b"), BoolOp::Union).unwrap();
    let half = extrude(&Frame::WORLD.offset(v3(0.0, 25.0, -30.0)), &Profile::rect(80.0, 50.0), 60.0, &ExtrudeNames::new("half")).unwrap();
    boolean(&whole, &half, BoolOp::Intersect).unwrap()
}

/// The body with the edges its round faces meet in up to `by` mm off, and good to `tol`; how many.
fn spoiled(mut b: Body, by: f64, tol: Option<f64>) -> (Body, usize) {
    let mut n = 0;
    for e in &mut b.edges {
        if !matches!(e.curve, Curve::Section(_) | Curve::Spline(_)) {
            continue;
        }
        const N: usize = 24;
        let at = |t: f64| e.curve.eval(t) + v3(0.8, 0.6, 0.0) * (by * ((t - e.t0) / (e.t1 - e.t0) * TAU * 1.5).sin().powi(2));
        let ts: Vec<f64> = (0..=N).map(|k| e.t0 + (e.t1 - e.t0) * k as f64 / N as f64).collect();
        let h = (e.t1 - e.t0) * 1e-5;
        let ders: Vec<Vec3> = ts.iter().map(|&t| (at((t + h).min(e.t1)) - at((t - h).max(e.t0))) / ((t + h).min(e.t1) - (t - h).max(e.t0))).collect();
        let points: Vec<Vec3> = ts.iter().map(|&t| at(t)).collect();
        e.curve = Curve::Spline(SplineCurve::hermite(&ts, &points, &ders, false, 0.0).into());
        if let Some(tol) = tol {
            e.tol = tol;
        }
        n += 1;
    }
    (b, n)
}

/// How far the edges are off the faces they bound, at most.
fn off(b: &Body) -> f64 {
    let mut worst: f64 = 0.0;
    for (e, uses) in b.edges.iter().zip(&b.edge_uses()) {
        for s in uses.iter().map(|c| b.surface_of(b.face_of_coedge(*c))) {
            for k in 0..=64 {
                let p = e.curve.eval(e.t0 + (e.t1 - e.t0) * k as f64 / 64.0);
                let uv = s.project(p);
                worst = worst.max(s.eval(uv.x, uv.y).distance(p));
            }
        }
    }
    worst
}

/// Thin rods through the edge at places all along it: what is left of `b` after each.
fn cuts(b: &Body, along: &[usize]) -> Vec<Result<f64, String>> {
    along.iter().map(|&k| {
        let a = 0.2 + 2.7 * k as f64 / 11.0;
        let (y, z) = (6.0 * a.sin(), 6.0 * a.cos());
        let tool = rod(v3((100.0 - y * y).sqrt() - 4.0, y, z), v3(1.0, 0.3, 0.2).normalized(), 0.7, 8.0, "t");
        let cut = boolean(b, &tool, BoolOp::Subtract).map_err(|e| e.to_string())?;
        if check(&cut).is_valid() { Ok(mass_props(&cut).volume) } else { Err("not a valid solid".into()) }
    }).collect()
}

fn agree(got: &[Result<f64, String>], want: &[Result<f64, String>], by: f64) {
    for (k, (g, w)) in got.iter().zip(want).enumerate() {
        let (g, w) = (g.as_ref().unwrap_or_else(|e| panic!("cut {k}: {e}")), w.as_ref().unwrap());
        assert!((g - w).abs() < by, "cut {k}: {g} mm³, not {w}");
    }
}

#[test]
fn an_imported_edge_a_hair_off_its_faces_is_put_on_them() {
    let exact = tee();
    let (body, n) = spoiled(exact.clone(), 3e-4, None);
    assert!(n > 0 && off(&body) > 1e-4, "{n} edges, {:e} mm off", off(&body));
    let file = step::step_string("tee", &[step::StepPart { name: "tee", body: &body, colour: None }]);
    let read = step_read::read_step(&file).unwrap();
    assert!(off(&read.body) < 1e-6, "{:e} mm off", off(&read.body));
    assert!((mass_props(&read.body).volume - mass_props(&exact).volume).abs() < 1e-3);
    let all: Vec<usize> = (0..12).collect();
    agree(&cuts(&read.body, &all), &cuts(&exact, &all), 1e-3);
}

/// Where nothing says better where such an edge is, a cut takes it as good to its own tolerance.
#[test]
fn a_cut_across_an_edge_that_is_good_only_to_its_tolerance_builds() {
    let exact = tee();
    let (body, _) = spoiled(exact.clone(), 3e-4, Some(4e-4));
    assert!(off(&body) > 1e-4);
    // (Not the eleventh: that rod's outline just grazes the edge, and it is refused.)
    let clear = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 11];
    agree(&cuts(&body, &clear), &cuts(&exact, &clear), 1e-2);
}

/// Two parts put together by sizes with four places have holes for one pin 5e-5 mm off each
/// other, neither one hole nor two.
#[test]
fn equal_holes_a_hair_off_each_other_are_one() {
    let plate = |x: f64, z: f64, w: f64, name: &str| {
        let flat = extrude(&Frame::WORLD.offset(v3(0.0, 0.0, z)), &Profile::rect(w, 0.75 * w), 5.0, &ExtrudeNames::new(name)).unwrap();
        boolean(&flat, &rod(v3(x, 0.0, z - 1.0), Vec3::Z, 6.0, 7.0, "hole"), BoolOp::Subtract).unwrap()
    };
    let want = 2.0 * (30.0 * 22.5 - std::f64::consts::PI * 36.0);
    for d in [2e-5, 4.6e-5, 9e-5] {
        let both = boolean(&plate(0.0, 0.0, 40.0, "a"), &plate(d, 3.0, 30.0, "b"), BoolOp::Intersect).unwrap_or_else(|e| panic!("{d:e} mm: {e}"));
        assert!(check(&both).is_valid());
        assert!((mass_props(&both).volume - want).abs() < 0.02, "{d:e} mm: {} mm³, not {}", mass_props(&both).volume, want);
    }
}
