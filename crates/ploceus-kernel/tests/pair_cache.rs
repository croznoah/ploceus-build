//! The face-pair cache of marched intersection curves (`pair_cache`): a boolean met again
//! with the same faces answers from the cache with the same solid, and after an edit only the
//! pairs with a changed face are marched again. (Own test binary: the cache's counters are
//! process-wide.)

use ploceus_geom::{Frame, v3};
use ploceus_kernel::*;

fn at(z: f64) -> Frame {
    Frame::WORLD.offset(v3(0.0, 0.0, z))
}

/// A lofted vase: its sides are spline faces, so a round hole through them is marched.
fn vase() -> Body {
    loft(
        &[(Profile::rounded_rect(40.0, 40.0, 10.0), at(0.0)), (Profile::rounded_rect(60.0, 60.0, 20.0), at(40.0)), (Profile::rounded_rect(44.0, 44.0, 14.0), at(80.0))],
        true,
        &SweepNames::new("vase"),
    )
    .unwrap()
}

/// A rod through the vase along x at height z, y.
fn rod(y: f64, z: f64, name: &str) -> Body {
    let f = Frame::new(v3(-50.0, y, z), v3(1.0, 0.0, 0.0), v3(0.0, 0.0, 1.0));
    extrude(&f, &Profile::circle(4.0, "side"), 100.0, &ExtrudeNames::new(name)).unwrap()
}

#[test]
fn unchanged_face_pairs_come_from_the_cache_with_the_same_result() {
    let v = vase();
    let tool = compound::combine(vec![rod(0.0, 20.0, "low"), rod(5.0, 60.0, "high")]).unwrap();
    let (h0, m0) = pair_cache::stats();
    let t = std::time::Instant::now();
    let a = boolean(&v, &tool, BoolOp::Subtract).unwrap();
    let cold = t.elapsed();
    let (h1, m1) = pair_cache::stats();
    assert!(m1 > m0, "the first boolean marched no pair: the test does not exercise the cache");
    assert!(check(&a).is_valid());

    // The same boolean again (a rebuild with nothing changed): every marched pair is a hit.
    let t = std::time::Instant::now();
    let b = boolean(&v, &tool, BoolOp::Subtract).unwrap();
    let warm = t.elapsed();
    let (h2, m2) = pair_cache::stats();
    assert_eq!(m2, m1, "a pair was marched again");
    assert_eq!(h2 - h1, m1 - m0 + (h1 - h0), "every pair marched before was answered from the cache");
    assert!(check(&b).is_valid());
    assert_eq!(a.faces.len(), b.faces.len());
    assert_eq!(a.edges.len(), b.edges.len());
    let (va, vb) = (mass_props(&a).volume, mass_props(&b).volume);
    assert!((va - vb).abs() <= 1e-12 * va, "{va} vs {vb}");
    assert!(warm < cold, "cached {warm:?} not faster than marched {cold:?}");

    // An edit: the upper rod moves. The lower rod's pairs are reused; the moved rod's are new.
    let moved = compound::combine(vec![rod(0.0, 20.0, "low"), rod(-5.0, 55.0, "high")]).unwrap();
    let c = boolean(&v, &moved, BoolOp::Subtract).unwrap();
    let (h3, m3) = pair_cache::stats();
    assert!(h3 > h2, "no pair of the unchanged rod came from the cache");
    assert!(m3 > m2, "the moved rod's pairs must be marched afresh");
    assert!(check(&c).is_valid());
    // And the edited result is the one built from nothing: the moved rod alone, marched, then
    // the lower one from the cache, agree with each other's volumes removed.
    let lo_only = boolean(&v, &rod(0.0, 20.0, "low"), BoolOp::Subtract).unwrap();
    let hi_only = boolean(&v, &rod(-5.0, 55.0, "high"), BoolOp::Subtract).unwrap();
    let vv = mass_props(&v).volume;
    let removed = (vv - mass_props(&lo_only).volume) + (vv - mass_props(&hi_only).volume);
    assert!((vv - removed - mass_props(&c).volume).abs() < 1e-6 * vv, "volumes do not add up");
}
