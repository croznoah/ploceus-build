//! Coaxial cylinders whose radii differ by a hair (up to the kernel's resolution, 1e-5 mm)
//! are snapped to one radius and build, instead of being refused as nearly touching;
//! differences the snap leaves alone are still refused in plain words or build.
#[path = "support/fuzzgen.rs"]
mod fuzzgen;
use fuzzgen::*;
use ploceus_geom::Vec3;

fn case(sa: Shape, sb: Shape) -> Outcome {
    let (a, b) = (sa.body("a").unwrap(), sb.body("b").unwrap());
    check_case(&Case { family: Family::Near, seed: 0, index: 0, a, b, twin: None, what: format!("{sa:?} with {sb:?}") })
}

#[test]
fn coaxial_sides_a_hair_apart_build() {
    let v = |x, y, z| Vec3 { x, y, z };
    for (r, d) in [(5.0, 1e-6), (3.0, -1e-6), (5.0, -1e-6), (3.0, 1e-6)] {
        let lo = Shape::Cyl { at: v(5.0, 5.0, 0.0), r, h: 10.0 };
        let hi = Shape::Cyl { at: v(5.0, 5.0, 5.0), r: r + d, h: 10.0 };
        for (sa, sb) in [(lo, hi), (hi, lo)] {
            match case(sa, sb) {
                Outcome::Ok => {}
                o => panic!("r {r}, {d:e} apart: {o:?}"),
            }
        }
    }
}

/// Up to the kernel's resolution (1e-5 mm) the sides are one surface: snapped, and the
/// volume identities hold exactly against the snapped operand.
#[test]
fn differences_up_to_the_resolution_build() {
    let v = |x, y, z| Vec3 { x, y, z };
    for (r, d) in [(3.0, 3e-6), (3.0, -1e-5), (5.0, 1e-5), (5.0, -3e-6), (0.5, 1e-5)] {
        let lo = Shape::Cyl { at: v(0.0, 0.0, 0.0), r, h: 10.0 };
        let hi = Shape::Cyl { at: v(0.0, 0.0, 5.0), r: r + d, h: 10.0 };
        for (sa, sb) in [(lo, hi), (hi, lo)] {
            match case(sa, sb) {
                Outcome::Ok => {}
                o => panic!("r {r}, {d:e} apart: {o:?}"),
            }
        }
    }
}

#[test]
fn larger_differences_still_refuse_or_build() {
    let v = |x, y, z| Vec3 { x, y, z };
    for d in [3e-5, -5e-5, 1e-3] {
        let lo = Shape::Cyl { at: v(0.0, 0.0, 0.0), r: 3.0, h: 10.0 };
        let hi = Shape::Cyl { at: v(0.0, 0.0, 5.0), r: 3.0 + d, h: 10.0 };
        if let Outcome::Failed(e) = case(lo, hi) {
            panic!("{d:e} apart: {e}");
        }
    }
}

/// Concentric balls whose radii differ by up to the resolution are one sphere as far as the
/// kernel can tell: snapped (the second scaled about the centre), every operation builds and
/// the identities hold against the snapped operand; the result is within the resolution of
/// the shapes as given (its volume off by at most the sphere's area times the difference).
/// Larger differences are resolved exactly. (Once a wrong identity at 7e-6 and a refusal at
/// 1e-5.)
#[test]
fn concentric_balls_a_hair_apart_build() {
    use ploceus_kernel::{BoolOp, boolean, mass_props};
    let v = |x, y, z| Vec3 { x, y, z };
    for (r, d) in [(5.0, 7e-6), (5.0, -7e-6), (5.0, 1e-5), (2.0, -1e-5), (8.0, 1.5e-6), (5.0, 3e-5), (5.0, -1e-3)] {
        let c = v(1.3, -0.7, 2.1);
        let (sa, sb) = (Shape::Ball { at: c, r }, Shape::Ball { at: c, r: r + d });
        for (sa, sb) in [(sa, sb), (sb, sa)] {
            match case(sa, sb) {
                Outcome::Ok => {}
                o => panic!("r {r}, {d:e} apart: {o:?}"),
            }
        }
        let (a, b) = (sa.body("a").unwrap(), sb.body("b").unwrap());
        let big = 4.0 / 3.0 * std::f64::consts::PI * r.max(r + d).powi(3);
        let u = mass_props(&boolean(&a, &b, BoolOp::Union).unwrap()).volume;
        assert!((u - big).abs() <= 4.0 * std::f64::consts::PI * r * r * d.abs() * 1.01 + 1e-9, "r {r} {d:e}: union {u} vs {big}");
    }
}
