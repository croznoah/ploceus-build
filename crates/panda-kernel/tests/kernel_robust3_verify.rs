//! Verifier's unseen cases for the kernel-robust-3 items: near-coincident snapping must not
//! turn a correct refusal into a wrong body, equal cross-drilled holes, and planes touching
//! a ruled loft along a ruling, each checked against closed forms or the volume identity.

#[path = "support/fuzzgen.rs"]
mod fuzzgen;
use fuzzgen::{op_vol, valid};
use panda_geom::{Frame, Vec3, v3};
use panda_kernel::sweep::{SweepNames, loft};
use panda_kernel::{BoolOp, Body, ExtrudeNames, Profile, boolean, compound, extrude, mass_props};

fn block(lo: Vec3, hi: Vec3, name: &str) -> Body {
    let c = (lo + hi) * 0.5;
    let s = hi - lo;
    extrude(&Frame::WORLD.offset(v3(c.x, c.y, lo.z)), &Profile::rect(s.x, s.y), s.z, &ExtrudeNames::new(name)).unwrap()
}

fn rod(from: Vec3, dir: Vec3, r: f64, l: f64, name: &str) -> Body {
    extrude(&Frame::from_normal(from, dir), &Profile::circle(r, "side"), l, &ExtrudeNames::new(name)).unwrap()
}

fn vol(b: &Body) -> f64 {
    mass_props(b).volume
}

/// Two blocks meeting exactly along one edge: the union is a contact of zero thickness and
/// must stay refused (snapping only acts on gaps of 1e-8 mm and more, never on exact
/// contact, so it must not pull them apart into two bodies).
#[test]
fn exact_edge_contact_stays_refused() {
    let a = block(v3(0.0, 0.0, 0.0), v3(10.0, 10.0, 10.0), "a");
    let b = block(v3(10.0, 10.0, 0.0), v3(20.0, 20.0, 10.0), "b");
    match boolean(&a, &b, BoolOp::Union) {
        Err(e) => assert!(e.message.contains("zero thickness") || e.message.contains("touch"), "{e}"),
        Ok(u) => {
            // If built, it must be the two blocks exactly, with no hidden move.
            valid(&u).unwrap();
            assert!((vol(&u) - 2000.0).abs() < 1e-6, "{}", vol(&u));
        }
    }
}

/// A block standing 2e-6 mm above another (below the kernel's resolution): joined as one.
/// Sunk 2e-6 mm into it: joined as one. Either way one shell of the summed volume.
#[test]
fn blocks_a_hair_apart_or_into_each_other_join() {
    let a = block(v3(0.0, 0.0, 0.0), v3(20.0, 20.0, 10.0), "a");
    for dz in [2e-6, -2e-6, 8e-6] {
        let b = block(v3(5.0, 5.0, 10.0 + dz), v3(15.0, 15.0, 20.0 + dz), "b");
        let u = boolean(&a, &b, BoolOp::Union).unwrap_or_else(|e| panic!("dz {dz}: {e}"));
        valid(&u).unwrap();
        assert_eq!(u.shells.len(), 1, "dz {dz}");
        assert!((vol(&u) - 5000.0).abs() < 1e-2, "dz {dz}: {}", vol(&u));
    }
}

/// A pocket cut 3e-6 mm short of the bottom: either a through hole (the skin is below
/// resolution) or a refusal, never an invalid body; its volume is the block less the hole.
#[test]
fn pocket_a_hair_short_of_through() {
    let a = block(v3(0.0, 0.0, 0.0), v3(20.0, 20.0, 10.0), "a");
    let b = block(v3(5.0, 5.0, 3e-6), v3(15.0, 15.0, 12.0), "pocket");
    match boolean(&a, &b, BoolOp::Subtract) {
        Ok(r) => {
            valid(&r).unwrap();
            assert!((vol(&r) - 3000.0).abs() < 1e-2, "{}", vol(&r));
        }
        Err(e) => assert!(e.message.contains("zero thickness") || e.message.contains("nearly"), "{e}"),
    }
}

/// Parallel rods 3e-6 mm apart: two bodies side by side (they are apart). Intersection
/// empty, difference leaves the first whole.
#[test]
fn rods_side_by_side_a_hair_apart() {
    let a = rod(v3(0.0, 0.0, 0.0), Vec3::X, 2.0, 20.0, "a");
    let b = rod(v3(0.0, 4.0 + 3e-6, 0.0), Vec3::X, 2.0, 20.0, "b");
    let u = boolean(&a, &b, BoolOp::Union).unwrap();
    valid(&u).unwrap();
    assert_eq!(u.shells.len(), 2);
    assert!((vol(&u) - 2.0 * vol(&a)).abs() < 1e-6 * vol(&a));
    match boolean(&a, &b, BoolOp::Intersect) {
        Err(e) => assert_eq!(e.message, "the result is empty"),
        Ok(i) => assert!(vol(&i) < 1e-6, "{}", vol(&i)),
    }
    let s = boolean(&a, &b, BoolOp::Subtract).unwrap();
    valid(&s).unwrap();
    assert!((vol(&s) - vol(&a)).abs() < 1e-6 * vol(&a));
}

/// Cross-drilled holes of one size in a block (the agent's "two holes meeting at right
/// angles"): the cut is valid and removes 2 pi r^2 L less the Steinmetz overlap 16 r^3 / 3.
#[test]
fn cross_drilled_equal_holes_in_a_block() {
    let a = block(v3(-10.0, -10.0, 0.0), v3(10.0, 10.0, 20.0), "body");
    let r = 2.5;
    let hx = rod(v3(-12.0, 0.0, 10.0), Vec3::X, r, 24.0, "hx");
    let hy = rod(v3(0.0, -12.0, 10.0), Vec3::Y, r, 24.0, "hy");
    let before = compound::fallbacks();
    let tool = compound::combine(vec![hx.clone(), hy.clone()]).unwrap();
    assert_eq!(compound::fallbacks(), before, "the direct join failed and fell back");
    let cut = boolean(&a, &tool, BoolOp::Subtract).unwrap();
    valid(&cut).unwrap();
    let want = 8000.0 - (2.0 * std::f64::consts::PI * r * r * 20.0 - 16.0 * r * r * r / 3.0);
    assert!((vol(&cut) - want).abs() < 1e-6 * want, "{} vs {want}", vol(&cut));
    // One hole at a time gives the same.
    let seq = boolean(&boolean(&a, &hx, BoolOp::Subtract).unwrap(), &hy, BoolOp::Subtract).unwrap();
    valid(&seq).unwrap();
    assert!((vol(&seq) - want).abs() < 1e-6 * want, "{} vs {want}", vol(&seq));
}

/// Equal holes crossing off-centre (axes do not meet) are not the Steinmetz case: no
/// ellipses may be claimed for them. Whatever happens must be valid or a refusal.
#[test]
fn equal_holes_with_skew_axes_are_not_taken_for_crossing() {
    let a = rod(v3(-12.0, 0.0, 0.0), Vec3::X, 2.0, 24.0, "a");
    let b = rod(v3(0.0, -12.0, 1.0), Vec3::Y, 2.0, 24.0, "b");
    if let Ok(u) = boolean(&a, &b, BoolOp::Union) {
        valid(&u).unwrap();
        let i = boolean(&a, &b, BoolOp::Intersect).unwrap();
        valid(&i).unwrap();
        assert!((vol(&u) + vol(&i) - vol(&a) - vol(&b)).abs() < 1e-6 * vol(&a));
    }
}

/// A loft from a circle (r 10) to a 20 x 20 square: the plane x = 10 touches it along the
/// ruling from (10, 0, 0) up to the square's edge. A block whose end face lies on that
/// plane, crossing the loft: union, intersection and cut obey the volume identity.
#[test]
fn block_ending_on_a_loft_tangent_plane() {
    let sections = vec![(Profile::circle(10.0, "side"), Frame::WORLD), (Profile::rect(20.0, 20.0), Frame::WORLD.offset(v3(0.0, 0.0, 10.0)))];
    let l = loft(&sections, false, &SweepNames::new("l")).unwrap();
    valid(&l).unwrap();
    let mut failures = Vec::new();
    for (lo, hi) in [(v3(-5.0, -3.0, 2.0), v3(10.0, 3.0, 8.0)), (v3(10.0, -3.0, 2.0), v3(14.0, 3.0, 8.0)), (v3(4.0, -12.0, 2.0), v3(10.0, 12.0, 8.0))] {
        let b = block(lo, hi, "b");
        let beside = lo.x == 10.0;
        let (va, vb) = (vol(&l), vol(&b));
        let mut v = [f64::NAN; 3];
        for (k, op) in [BoolOp::Union, BoolOp::Intersect, BoolOp::Subtract].into_iter().enumerate() {
            match op_vol(&l, &b, op) {
                Ok(Ok(x)) => v[k] = x,
                // Beside the loft, touching it only along the ruling: the union is a line
                // contact of zero thickness, correctly refused.
                Ok(Err(why)) if beside && op == BoolOp::Union && why.contains("zero thickness") => {}
                Ok(Err(why)) => failures.push(format!("{lo:?}: refused {why}")),
                Err(e) => failures.push(format!("{lo:?}: {e}")),
            }
        }
        let [u, i, s] = v;
        if u.is_finite() && i.is_finite() && (u + i - va - vb).abs() > 1e-6 * (va + vb) {
            failures.push(format!("{lo:?}: union {u} + intersect {i} != {va} + {vb}"));
        }
        if beside && (i != 0.0 || (s - va).abs() > 1e-6 * va) {
            failures.push(format!("{lo:?}: beside the loft, intersect {i} (want 0), subtract {s} (want {va})"));
        }
        if s.is_finite() && i.is_finite() && (s - (va - i)).abs() > 1e-6 * (va + vb) {
            failures.push(format!("{lo:?}: subtract {s} != {va} - {i}"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// Parallel rods overlapping by 3e-6 mm, and a rod sunk 3e-6 mm into a block's top: the
/// shapes overlap, so a union must never come back as two separate bodies (a snap that
/// pulled them apart). Refused as zero thickness, or one body.
#[test]
fn shapes_overlapping_by_a_hair_are_never_pulled_apart() {
    let a = rod(v3(0.0, 0.0, 0.0), Vec3::X, 2.0, 20.0, "a");
    let b = rod(v3(0.0, 4.0 - 3e-6, 0.0), Vec3::X, 2.0, 20.0, "b");
    let blk = block(v3(-5.0, -10.0, -12.0), v3(25.0, 10.0, -2.0 + 3e-6), "blk");
    for (x, y) in [(&a, &b), (&b, &a), (&blk, &a), (&a, &blk)] {
        match boolean(x, y, BoolOp::Union) {
            Ok(u) => {
                valid(&u).unwrap();
                assert_eq!(u.shells.len(), 1, "overlapping shapes came back as separate bodies");
            }
            Err(e) => assert!(e.message.contains("zero thickness") || e.message.contains("nearly touch"), "{e}"),
        }
    }
}
