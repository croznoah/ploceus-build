//! Lofts with spline outlines that do not match side for side: a spline loop to a rectangle
//! or a circle, splines through different numbers of points, a polygon with a smooth run
//! (split to match the other outline's corners) to a square. The outlines are brought to one
//! degree and knot vector exactly (Bezier pieces, degree elevation), so the loft's sides are
//! ruled between corresponding points: each cross-section's area is then quadratic in the
//! height, the volume below height z a cubic, which four cuts test (and the ends' areas are
//! the outlines' own). Solids are checked valid.

use ploceus_eval::{Model, evaluate};

fn rendered(m: &Model, src: &str) -> String {
    m.diags.iter().map(|d| d.render(src, "t.weave")).collect()
}
fn volume(src: &str) -> f64 {
    let m = evaluate(src);
    assert_eq!(m.errors(), 0, "{}", rendered(&m, src));
    let b = m.parts[0].body.as_ref().expect("body");
    assert!(ploceus_kernel::check(b).problems.is_empty(), "{:?}\n{src}", ploceus_kernel::check(b).problems);
    ploceus_kernel::mass_props(b).volume
}

/// The loft `shape` of height `h`, with everything above z cut away, for z = h/4, h/2,
/// 3h/4, h: volumes V(z) = A0 z + b z^2 / 2 + c z^3 / 3 must fit with A(h) = `top`.
fn ruled_loft(shape: &str, h: f64, top: f64) -> (f64, f64) {
    let vs: Vec<f64> = [0.25, 0.5, 0.75, 1.0]
        .iter()
        .map(|f| {
            let z = f * h;
            let cut = if *f < 1.0 { format!("  off = cut box(200, 200, h: 100) at {{x: 0, y: 0, z: {z}}}\n") } else { String::new() };
            volume(&format!("part p material PLA {{\n  body = {shape}\n{cut}}}\n"))
        })
        .collect();
    // Solve V(z_k) for (A0, b, c) from the first three, test the fourth and A(h).
    let zs: Vec<f64> = [0.25, 0.5, 0.75, 1.0].iter().map(|f| f * h).collect();
    let row = |z: f64| [z, z * z / 2.0, z * z * z / 3.0];
    let a = [row(zs[0]), row(zs[1]), row(zs[2])];
    let det = |m: [[f64; 3]; 3]| m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1]) - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0]) + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0]);
    let d = det(a);
    let mut x = [0.0; 3];
    for (j, xj) in x.iter_mut().enumerate() {
        let mut m = a;
        for i in 0..3 {
            m[i][j] = vs[i];
        }
        *xj = det(m) / d;
    }
    let v_h = x[0] * zs[3] + x[1] * zs[3] * zs[3] / 2.0 + x[2] * zs[3].powi(3) / 3.0;
    assert!((v_h - vs[3]).abs() < 1e-6 * vs[3], "{shape}: V(h) {} but the cubic gives {v_h}", vs[3]);
    let a_h = x[0] + x[1] * h + x[2] * h * h;
    assert!((a_h - top).abs() < 1e-5 * top, "{shape}: top area {a_h} != {top}");
    (x[0], vs[3])
}

/// The area inside a closed spline outline through `pts` (as `spline(...)` draws it).
fn spline_area(pts: &[(f64, f64)]) -> f64 {
    let v: Vec<ploceus_geom::Vec3> = pts.iter().map(|&(x, y)| ploceus_geom::v3(x, y, 0.0)).collect();
    let c = ploceus_geom::SplineCurve::interpolate(&v, true);
    let n = 200000;
    let mut a = 0.0;
    for i in 0..n {
        let (p, q) = (c.eval(std::f64::consts::TAU * i as f64 / n as f64), c.eval(std::f64::consts::TAU * (i + 1) as f64 / n as f64));
        a += 0.5 * (p.x * q.y - q.x * p.y);
    }
    a.abs()
}

const BLOB: &str = "spline([20, 0], [0, 15], [-20, 0], [0, -15])";

#[test]
fn a_spline_loop_to_a_rectangle_and_a_circle() {
    let a0 = spline_area(&[(20.0, 0.0), (0.0, 15.0), (-20.0, 0.0), (0.0, -15.0)]);
    let (bottom, _) = ruled_loft(&format!("loft({BLOB}, rect(30, 20), h: 30)"), 30.0, 600.0);
    assert!((bottom - a0).abs() < 1e-4 * a0, "{bottom} != {a0}");
    let (bottom, _) = ruled_loft(&format!("loft({BLOB}, circle(d: 30), h: 30)"), 30.0, std::f64::consts::PI * 225.0);
    assert!((bottom - a0).abs() < 1e-4 * a0, "{bottom} != {a0}");
}

#[test]
fn splines_through_different_numbers_of_points() {
    let top = [(15.0, 0.0), (10.0, 10.0), (-15.0, 5.0), (-10.0, -10.0), (5.0, -12.0)];
    let a1 = spline_area(&top);
    ruled_loft(&format!("loft({BLOB}, spline([15, 0], [10, 10], [-15, 5], [-10, -10], [5, -12]), h: 30)"), 30.0, a1);
}

#[test]
fn a_smooth_run_split_to_match_a_square() {
    // The smooth run is split where the square's corners fall on it.
    ruled_loft("loft(polygon([0, 0], [30, 0], spline([35, 15], [25, 30]), [0, 30]), rect(20, 20), h: 25)", 25.0, 400.0);
}

#[test]
fn a_smooth_loft_through_a_spline_a_circle_and_another_spline() {
    let v = volume(&format!("part p material PLA {{\n  body = loft({BLOB}, circle(d: 30), spline([20, 0], [0, 20], [-20, 0], [0, -20], [10, -10]), at: [0, 20, 40])\n}}\n"));
    assert!(v > 25000.0 && v < 45000.0, "{v}");
}
