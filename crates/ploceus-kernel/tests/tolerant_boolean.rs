//! Booleans read the operands' local tolerances (tolerant vertices and edges, as Parasolid's
//! and ACIS's) and give the result correct ones. A STEP box whose faces were healed across
//! gaps of 2e-4 mm (`heal_box.step`: vertex and edge tolerances up to 6e-4 mm) failed every
//! boolean ("open boundary": each edge's end landed outside the resolution of its vertex);
//! it now cuts, joins and intersects as a valid solid, and the result keeps those tolerances
//! where the healed edges survive, never wider.

#[path = "support/fuzzgen.rs"]
mod fuzzgen;
use fuzzgen::Shape::*;
use fuzzgen::{Shape, op_vol};
use ploceus_geom::{Frame, Vec3, v3};
use ploceus_kernel::*;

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

/// Two fillets the parameter sweep refused with E0520 "section does not lie on the surface"
/// (`h-edit-enclosure` at `ear_t = 3`, `o-doorstop` at length 192, width 41, heel_h 39,
/// ramp_l 130, tab_h 53, finger 27): a section split at a vertex another face pair found
/// left a piece beyond the rounding tool's face, where its surface does not reach; it was
/// kept on both faces and had no pcurve there. Kept only where it lies on both faces (one
/// decision per piece), the rounds build valid and close.
#[test]
fn fillets_the_sweep_refused_with_e0520_build() {
    let load = |p: &str| dump::load(&std::fs::read_to_string(format!("{}/tests/data/{p}", env!("CARGO_MANIFEST_DIR"))).unwrap()).unwrap();
    let cases: [(&str, Vec<u32>, f64, &str); 2] = [
        ("enclosure_ear3_base_r.brep", vec![0, 4, 7, 11, 14, 17, 20, 23, 27, 34], 2.0, "base_r"),
        ("doorstop_soft.brep", vec![11, 16, 28, 29], 1.5, "soft"),
    ];
    for (file, edges, r, name) in cases {
        let b = load(file);
        let edges: Vec<EdgeId> = edges.into_iter().map(EdgeId).collect();
        let out = blend_sized(&b, &edges, BlendKind::Fillet, Size::constant(r), name).unwrap_or_else(|e| panic!("{file}: {e}"));
        let ck = check(&out);
        assert!(ck.is_valid(), "{file}: {:?}", ck.problems);
        assert!(tessellate(&out, &MeshParams::default()).is_watertight(), "{file}: mesh not watertight");
        // A fillet only takes material off a convex edge (these are), a little of it.
        let (v0, v1) = (mass_props(&b).volume, mass_props(&out).volume);
        assert!(v1 < v0 && v1 > 0.99 * v0, "{file}: volume {v0} -> {v1}");
    }
}

/// Each pair with every operand vertex and edge given local tolerance `tau` (an import
/// healed that far), both orders: the three operations build valid, watertight solids (or
/// refuse in plain words) obeying the volume identities within the tolerance. The failures.
fn tolerant_pairs(cases: &[(&str, Shape, Shape)], tau: f64) -> Vec<String> {
    let widen = |s: &Shape, name: &str| -> Body {
        let mut b = s.body(name).unwrap();
        b.vertices.iter_mut().for_each(|v| v.tol = v.tol.max(tau));
        b.edges.iter_mut().for_each(|e| e.tol = e.tol.max(tau));
        b
    };
    let mut failures = Vec::new();
    for (id, sa, sb) in cases {
        for (x, y) in [(sa, sb), (sb, sa)] {
            let (a, b) = (widen(x, "a"), widen(y, "b"));
            let (va, vb) = (mass_props(&a).volume, mass_props(&b).volume);
            let slack = 4.0 * tau * (mass_props(&a).area + mass_props(&b).area);
            let mut v = [0.0; 3];
            // Refused or failed: the identities cannot be checked.
            let mut refused = false;
            for (k, op) in [BoolOp::Union, BoolOp::Intersect, BoolOp::Subtract].into_iter().enumerate() {
                match op_vol(&a, &b, op) {
                    Ok(Ok(vol)) => v[k] = vol,
                    Ok(Err(_)) => refused = true,
                    Err(e) => {
                        refused = true;
                        failures.push(format!("{id} ({x:?} first): {e}"));
                    }
                }
            }
            let [u, i, s] = v;
            if !refused && ((u + i - va - vb).abs() > slack || (s - (va - i)).abs() > slack) {
                failures.push(format!("{id} ({x:?} first): union {u} intersect {i} subtract {s} from {va} and {vb}"));
            }
        }
    }
    failures
}

/// Operands whose every vertex and edge carries a local tolerance of 1e-4 mm, placed a gap
/// at or under it from touching (the near fuzz family, seed 0x9c42, cases 32, 44, 60, 117
/// and 133). With the boolean ignoring tolerances they built exactly; reading them, they
/// failed: a face counted a section within an edge's tube outside its boundary as on it
/// ("a hole lies outside every boundary"), and two pieces merged as one edge within the
/// tolerance ran a little further apart than it, so the merged edge's tube did not reach the
/// face it lies on ("section does not lie on the surface"). A face's interior stays exact
/// (as `trim` decides it), and an edge merged from two curves grows its tube to the gap
/// measured between them.
#[test]
fn tolerant_operands_a_gap_within_their_tolerance_apart() {
    let block = |x: f64, y: f64| Block { at: Vec3 { x, y, z: 0.0 }, w: 20.0, d: 15.0, h: 10.0 };
    let cases = [
        ("near 0x9c42 32", Cyl { at: Vec3 { x: -2.5, y: 0.0, z: 0.0 }, r: 3.0, h: 10.0 }, Cyl { at: Vec3 { x: -2.5, y: 0.0, z: 5.0 }, r: 3.0001, h: 10.0 }),
        ("near 0x9c42 44", Cyl { at: Vec3 { x: 2.5, y: 2.5, z: 0.0 }, r: 3.0, h: 10.0 }, Cyl { at: Vec3 { x: 1.9951034107896826, y: 3.3632956875855387, z: -2.5 }, r: 2.0, h: 10.0 }),
        ("near 0x9c42 60", block(0.0, 0.0), Cyl { at: Vec3 { x: 14.0001, y: 3.2019869200208984, z: -2.5 }, r: 4.0, h: 5.0 }),
        ("near 0x9c42 117", block(5.0, 2.5), Cyl { at: Vec3 { x: 19.0001, y: -0.8045210935244329, z: 0.0 }, r: 4.0, h: 5.0 }),
        ("near 0x9c42 133", block(5.0, 2.5), Cyl { at: Vec3 { x: 19.00003, y: 2.734591608614039, z: -2.5 }, r: 4.0, h: 10.0 }),
    ];
    let failures = tolerant_pairs(&cases, 1e-4);
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// Still failing with tolerant operands, where the boolean that ignored tolerances built them
/// exactly: faces are not yet tolerant (near-coincident faces within a tolerance are not
/// merged, a face's interior is decided at the resolution), so a vertex ball that takes in a
/// point of the other operand leaves faces that disagree with it. At 3e-5 mm (near 0x9c45
/// 91): a section circle's seam point inside a vertex ball of the other operand makes two
/// loops of a face share that vertex, which check() accepts and the mesh cannot close
/// ("mesh not watertight"). At 1e-3 mm (seed 0x9c44): "edges cross without a shared
/// vertex" where a grazing or near-tangent face lies within the tolerance.
#[test]
#[ignore]
fn tolerant_operands_known_failures() {
    let mut failures = tolerant_pairs(
        &[("near 0x9c45 91", Cyl { at: Vec3 { x: 5.0, y: 0.0, z: 0.0 }, r: 7.5, h: 10.0 }, Cyl { at: Vec3 { x: 10.499970000000001, y: 0.0, z: 2.5 }, r: 2.0, h: 10.0 })],
        3e-5,
    );
    failures.extend(tolerant_pairs(
        &[
            ("loft 0x9c44 42", Cyl { at: Vec3 { x: 2.5, y: 5.0, z: -2.5 }, r: 7.5, h: 20.0 }, Loft { at: Vec3 { x: 7.5, y: 5.0, z: 0.0 }, h: 10.0, outlines: [(2, 20.0, 5.0), (1, 5.0, 5.0), (0, 5.0, 15.0)], n: 2, smooth: false }),
            ("loft 0x9c44 84", Slot { at: Vec3 { x: 2.5, y: -5.0, z: 0.0 }, l: 20.0, w: 10.0, h: 15.0 }, Loft { at: Vec3 { x: 5.0, y: -7.5, z: 5.0 }, h: 15.0, outlines: [(0, 15.0, 15.0), (2, 20.0, 5.0), (0, 15.0, 30.0)], n: 2, smooth: false }),
            ("near 0x9c44 46", Block { at: Vec3 { x: 0.0, y: 0.0, z: 0.0 }, w: 20.0, d: 15.0, h: 10.0 }, Lying { at: Vec3 { x: 13.535463195254618, y: 0.0, z: 13.535463195254618 }, r: 5.0, l: 30.0, along_y: true }),
            ("near 0x9c44 69", Block { at: Vec3 { x: -5.0, y: -2.5, z: 0.0 }, w: 20.0, d: 15.0, h: 10.0 }, Lying { at: Vec3 { x: -5.0, y: 6.414142851694976, z: 11.414142851694976 }, r: 2.0, l: 30.0, along_y: false }),
        ],
        1e-3,
    ));
    eprintln!("{} still fail:\n{}", failures.len(), failures.join("\n"));
}
