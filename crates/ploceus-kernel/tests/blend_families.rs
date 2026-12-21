//! Blend failure families (docs/failure-families.md) at the kernel: closed forms for the
//! geometry each fix rests on, and the fuzz cases that found them.

#[path = "support/fuzzgen.rs"]
mod fuzzgen;
#[path = "support/metamorph.rs"]
mod metamorph;
#[path = "support/blendgen.rs"]
mod blendgen;
use blendgen::*;
use ploceus_geom::{Frame, Surface, v3};
use ploceus_kernel::*;

/// A ray through a spindle torus whose major radius R is far under its minor r crosses the
/// torus and its inner lemon a hair apart: on the line y = 0, z = h it meets
/// (|x| - R)^2 + h^2 = r^2 at |x| = R + s and (|x| + R)^2 + h^2 = r^2 at |x| = s - R, with
/// s = sqrt(r^2 - h^2). All four are found, to 1e-9.
#[test]
fn spindle_torus_ray_finds_both_sheets() {
    for (big, small, h) in [(0.03, 2.97, 1.0), (0.01, 2.99, -2.0), (1e-4, 3.0, 0.5), (0.5, 2.0, 0.3)] {
        let t = Surface::Torus { frame: Frame::WORLD, major: big, minor: small };
        let s = (small * small - h * h).sqrt();
        let o = v3(-10.0, 0.0, h);
        let mut want = vec![-(big + s), -(s - big), s - big, big + s];
        want.iter_mut().for_each(|x| *x += 10.0);
        let mut got = intersect::ray_surface(o, v3(1.0, 0.0, 0.0), &t);
        got.sort_by(f64::total_cmp);
        assert_eq!(got.len(), 4, "R {big} r {small} h {h}: {got:?}");
        for (g, w) in got.iter().zip(&want) {
            assert!((g - w).abs() < 1e-9, "R {big} r {small} h {h}: {got:?} vs {want:?}");
        }
    }
    // A ring torus has no lemon: two or four crossings, as before.
    let t = Surface::Torus { frame: Frame::WORLD, major: 5.0, minor: 1.0 };
    assert_eq!(intersect::ray_surface(v3(-10.0, 0.0, 0.0), v3(1.0, 0.0, 0.0), &t).len(), 4);
    assert_eq!(intersect::ray_surface(v3(-10.0, 5.0, 0.0), v3(1.0, 0.0, 0.0), &t).len(), 2);
}

/// F3 SEQBLEND-NEAR-EQUAL: a block's verticals rounded 3, then its top at just under 3 (a
/// spindle torus on each corner, major radius 3 - r2). Valid at every size, the volume
/// falling steadily to the ball corner of equal sizes, on one corner's arc and on the whole
/// outline.
#[test]
fn top_round_just_under_the_vertical_rounds() {
    let base = extrude(&Frame::WORLD, &Profile::rect(7.5, 12.5), 5.0, &ExtrudeNames::new("base")).unwrap();
    let once = blend(&base, &vertical_edges(&base), BlendKind::Fillet, 3.0, "r1").unwrap();
    let top = face_edges(&once, cap_face(&once, true).unwrap());
    let arc = top.iter().copied().find(|&e| matches!(once.edges[e.ix()].curve, ploceus_geom::Curve::Circle { .. })).unwrap();
    for sel in [vec![arc], top.clone()] {
        let mut last = f64::INFINITY;
        for r in [2.9, 2.95, 2.97, 2.99, 2.999, 3.0] {
            let b = blend(&once, &sel, BlendKind::Fillet, r, "r2").unwrap_or_else(|e| panic!("r {r} on {} edges: {e}", sel.len()));
            assert!(check(&b).is_valid(), "r {r}: {:?}", check(&b).problems);
            let v = mass_props(&b).volume;
            assert!(v < last, "r {r}: volume {v} not under {last}");
            last = v;
        }
    }
}
