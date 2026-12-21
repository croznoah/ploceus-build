//! Booleans read the operands' local tolerances (tolerant vertices and edges, as Parasolid's
//! and ACIS's) and give the result correct ones. A STEP box whose faces were healed across
//! gaps of 2e-4 mm (`heal_box.step`: vertex and edge tolerances up to 6e-4 mm) failed every
//! boolean ("open boundary": each edge's end landed outside the resolution of its vertex);
//! it now cuts, joins and intersects as a valid solid, and the result keeps those tolerances
//! where the healed edges survive, never wider.

use panda_geom::{Frame, v3};
use panda_kernel::*;

fn healed_box() -> Body {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/dialects/heal_box.step");
    step_read::read_step(&std::fs::read_to_string(path).unwrap()).unwrap().body
}

#[test]
fn booleans_on_a_healed_import_build() {
    let a = healed_box();
    let wide = |b: &Body| b.edges.iter().map(|e| e.tol).chain(b.vertices.iter().map(|v| v.tol)).fold(0.0, f64::max);
    let wa = wide(&a);
    assert!(wa > 1e-4, "the fixture should carry tolerant entities (widest {wa:e})");
    let (lo, hi) = a.bounds().unwrap();
    let c = (lo + hi) * 0.5;
    let r = 0.2 * (hi.x - lo.x).min(hi.y - lo.y);
    // Through the box, and through its healed top face.
    let tool = extrude(&Frame::WORLD.offset(v3(c.x + 0.3 * r, c.y + 0.2 * r, lo.z - 1.0)), &Profile::circle(r, "side"), hi.z - lo.z + 2.0, &ExtrudeNames::new("t")).unwrap();
    let (va, vb) = (mass_props(&a).volume, mass_props(&tool).volume);
    let mut vol = [0.0; 3];
    for (k, op) in [BoolOp::Union, BoolOp::Intersect, BoolOp::Subtract].into_iter().enumerate() {
        let r = boolean(&a, &tool, op).unwrap_or_else(|e| panic!("{op:?}: {e}"));
        let ck = check(&r);
        assert!(ck.is_valid(), "{op:?}: {:?}", ck.problems);
        assert!(tessellate(&r, &MeshParams::default()).is_watertight(), "{op:?}: mesh not watertight");
        // The healed edges keep their tolerance, and nothing grows past the widest given.
        let w = wide(&r);
        assert!(w <= wa * (1.0 + 1e-12), "{op:?}: a tolerance of {w:e} mm, wider than the operand's {wa:e}");
        if op != BoolOp::Intersect {
            assert!(w > 1e-4, "{op:?}: the healed edges' tolerances were dropped (widest {w:e})");
        }
        vol[k] = mass_props(&r).volume;
    }
    let [u, i, s] = vol;
    // Exact up to the healed gaps (2e-4 mm over the box's faces).
    let tol = 1e-5 * (va + vb);
    assert!((u + i - va - vb).abs() < tol, "union {u} + intersect {i} != {va} + {vb}");
    assert!((s - (va - i)).abs() < tol, "subtract {s} != {va} - {i}");
}
