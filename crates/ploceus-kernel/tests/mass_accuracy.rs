//! Volumes do not move with where a body is placed, and spline-form bodies agree with their
//! analytic twins to well inside the fuzz tolerance. Faces meet along fitted edges only to
//! the fit tolerance, so a volume measured from the world origin drifted with the body's
//! distance from it; section edges ending at (or a hair short of) a turn, and marched edges
//! with many knots, were integrated a few 1e-6 off.

#[path = "support/fuzzgen.rs"]
mod fuzzgen;
use fuzzgen::Shape::{self, *};
use ploceus_geom::Vec3;
use ploceus_kernel::*;

fn moved(s: Shape, d: Vec3) -> Shape {
    match s {
        Ball { at, r } => Ball { at: at + d, r },
        Torus { at, major, minor, tilt } => Torus { at: at + d, major, minor, tilt },
        Slot { at, l, w, h } => Slot { at: at + d, l, w, h },
        Lying { at, r, l, along_y } => Lying { at: at + d, r, l, along_y },
        other => panic!("not used here: {other:?}"),
    }
}

/// Intersect volume of `sa` and `sb` as built, and with both in spline form (`curves`).
fn vols(sa: Shape, sb: Shape, curves: (bool, bool)) -> (f64, f64) {
    let (a, b) = (sa.body("a").unwrap(), sb.body("b").unwrap());
    let an = mass_props(&boolean(&a, &b, BoolOp::Intersect).unwrap()).volume;
    let sp = mass_props(&boolean(&as_splines(&a, curves.0), &as_splines(&b, curves.1), BoolOp::Intersect).unwrap()).volume;
    (an, sp)
}

#[test]
fn volumes_stay_put_when_moved_and_match_spline_twins() {
    let t = |x, y, z| Vec3 { x, y, z }.normalized();
    let cases: Vec<(&str, Shape, Shape, (bool, bool))> = vec![
        // A 0.32 mm^3 lens far from the origin: the gap along its marched edges.
        ("ball and torus", Ball { at: Vec3 { x: 0.3, y: 7.8, z: -3.9 }, r: 8.0 }, Torus { at: Vec3 { x: 0.3, y: 7.8, z: -1.9 }, major: 10.0, minor: 1.5, tilt: t(-0.3, 0.3, 1.0) }, (true, false)),
        // A cylinder end grazing a torus: section edges ending at or near their turns.
        ("torus and slot", Torus { at: Vec3 { x: -7.7, y: 3.8, z: -3.9 }, major: 6.0, minor: 2.0, tilt: t(0.3, 0.3, 1.0) }, Slot { at: Vec3 { x: -10.0, y: -2.5, z: -5.0 }, l: 20.0, w: 10.0, h: 5.0 }, (true, true)),
        ("torus and lying cylinder", Torus { at: Vec3 { x: 2.3, y: 5.8, z: 2.1 }, major: 8.0, minor: 2.0, tilt: t(0.3, -0.15, 1.0) }, Lying { at: Vec3 { x: 10.0, y: -5.0, z: 2.5 }, r: 1.5, l: 20.0, along_y: false }, (true, true)),
        // Two tori: a closed marched edge with many knots round a torus face.
        ("two tori", Torus { at: Vec3 { x: -3.7, y: -8.2, z: -3.9 }, major: 10.0, minor: 1.5, tilt: t(-0.15, -0.3, 1.0) }, Torus { at: Vec3 { x: 8.3, y: -4.2, z: -3.9 }, major: 6.0, minor: 3.0, tilt: Vec3::Z }, (false, true)),
    ];
    let mut bad = Vec::new();
    for (what, sa, sb, curves) in cases {
        let (an, sp) = vols(sa, sb, curves);
        let away = Vec3 { x: 30.0, y: -20.0, z: 10.0 };
        let (an2, sp2) = vols(moved(sa, away), moved(sb, away), curves);
        let tol = 1e-7 * (an.abs() + 1.0);
        for (k, v) in [("spline", sp), ("analytic moved", an2), ("spline moved", sp2)] {
            if (v - an).abs() > tol {
                bad.push(format!("{what}: {k} {v:.10} vs analytic {an:.10}"));
            }
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// A bar through a ring, near its end: their crossing runs nearly straight up the bar's side
/// for a hundredth of its length, which twenty points a part stepped over (what the two share
/// came out 17.97 mm^3, not 16.72).
#[test]
fn a_crossing_with_a_steep_stretch_is_measured_whole() {
    let ring = Torus { at: Vec3 { x: 0.3, y: -8.2, z: -3.9 }, major: 8.0, minor: 3.0, tilt: Vec3 { x: -0.13552618543578768, y: -0.406578556307363, z: 0.9035079029052513 } }.body("a").unwrap();
    let bar = Lying { at: Vec3 { x: -7.5, y: -2.5, z: 5.0 }, r: 4.0, l: 20.0, along_y: false }.body("b").unwrap();
    let vol = |op| mass_props(&boolean(&ring, &bar, op).unwrap()).volume;
    let (a, b) = (mass_props(&ring).volume, mass_props(&bar).volume);
    let both = vol(BoolOp::Intersect);
    assert!((vol(BoolOp::Union) - (a + b - both)).abs() < 1e-4);
    assert!((vol(BoolOp::Subtract) - (a - both)).abs() < 1e-4);
    // And by the mesh, which follows the shape and not the measure of it.
    let shared = boolean(&ring, &bar, BoolOp::Intersect).unwrap();
    let mesh = tessellate(&shared, &MeshParams { chord_tol: 0.001, max_angle: 0.1 }).volume();
    assert!((mesh - both).abs() < 0.05, "mesh {mesh}, exact {both}");
}
