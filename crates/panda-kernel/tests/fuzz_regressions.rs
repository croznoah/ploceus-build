//! Every fuzz case that once failed, kept as a regression test. Each entry is the pair of
//! shapes exactly as the fuzz run printed it (paste the `Shape` debug text), with what it
//! once did wrong. Each must now give valid solids obeying the volume identities, or a
//! refusal in plain words.

#[path = "support/fuzzgen.rs"]
mod fuzzgen;
use fuzzgen::Shape::*;
use fuzzgen::*;
use panda_geom::Vec3;

fn check_pairs(cases: &[(&str, Shape, Shape)]) {
    let mut failures = Vec::new();
    let mut refused = Vec::new();
    for (why, sa, sb) in cases {
        let (Some(a), Some(b)) = (sa.body("a"), sb.body("b")) else {
            failures.push(format!("{why}: an operand no longer builds"));
            continue;
        };
        let c = Case { family: Family::Pairs, seed: 0, index: 0, a, b, twin: None, what: format!("{sa:?} with {sb:?}") };
        match check_case(&c) {
            Outcome::Ok => {}
            Outcome::Refused(r) => refused.push(format!("{why}: {r}")),
            Outcome::Failed(e) => failures.push(format!("{why}: {e}\n    {}", c.what)),
        }
    }
    for r in &refused {
        eprintln!("refused {r}");
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// Lofts against the grid shapes (`fuzz.rs` random_loft_booleans, PANDA_FUZZ=3000 and 20000).
#[test]
fn loft_regressions() {
    let v = |x, y, z| Vec3 { x, y, z };
    check_pairs(&[
        // A cylinder round a lofted cone's axis, tangent inside its bottom circle at the
        // seam: the section's pcurve on the cone wound round it but was unwrapped near its
        // middle, so one end landed a period off (PANDA_FUZZ=20000 case 3638).
        ("loft 3638", Cyl { at: v(7.5, 10.0, 5.0), r: 7.5, h: 20.0 }, Loft { at: v(10.0, 10.0, 10.0), h: 15.0, outlines: [(2, 10.0, 15.0), (2, 30.0, 20.0), (0, 0.0, 0.0)], n: 2, smooth: false }),
        // A plane through a ruling of a ruled loft, and a cap plane along its straight top
        // edge: the march traced both as splines a little off the exact lines (mesh cracks).
        ("loft 422", Slot { at: v(10.0, 7.5, 5.0), l: 15.0, w: 5.0, h: 15.0 }, Loft { at: v(7.5, 5.0, 15.0), h: 5.0, outlines: [(2, 5.0, 5.0), (0, 10.0, 20.0), (0, 0.0, 0.0)], n: 2, smooth: false }),
    ]);
}

/// Spline tori (the fuzz_nightly splines family, seed 0x77 case 9).
#[test]
fn spline_regressions() {
    let v = |x, y, z| Vec3 { x, y, z };
    let z = v(0.0, 0.0, 1.0);
    // Both tori as exact NURBS: two section loops touch b's tube seam at one point each, so
    // in the seam-cut tube face they start and end at one vertex. Ordering pieces at that
    // vertex scaled by the loop's chord (zero) gave garbage turning; "edges cross".
    let (sa, sb) = (Torus { at: v(0.3, 7.8, -1.9), major: 6.0, minor: 2.0, tilt: z }, Torus { at: v(6.3, 1.8, -3.9), major: 10.0, minor: 1.5, tilt: z });
    let (a, b) = (sa.body("a").unwrap(), sb.body("b").unwrap());
    let c = Case { family: Family::Splines, seed: 0x77, index: 9, a: panda_kernel::as_splines(&a, true), b: panda_kernel::as_splines(&b, false), twin: Some((a, b)), what: format!("{sa:?} with {sb:?}") };
    match check_case(&c) {
        Outcome::Failed(e) => panic!("{e}\n    {}", c.what),
        Outcome::Refused(r) => panic!("refused: {r}"),
        Outcome::Ok => {}
    }
}

/// Grid pairs (`fuzz.rs` random_booleans_keep_volume_identities, PANDA_FUZZ=3000).
#[test]
fn pair_regressions() {
    let v = |x, y, z| Vec3 { x, y, z };
    check_pairs(&[
        // A lying cylinder tangent to a side plane where it meets a rounded corner: the mesh
        // refinement for close edges once split chords at a singular point down to 1e-7 mm.
        ("pairs 782", Rounded { at: v(-10.0, -10.0, -2.5), w: 30.0, d: 30.0, h: 20.0, r: 5.0 }, Lying { at: v(-2.5, 7.5, 7.5), r: 7.5, l: 15.0, along_y: false }),
        ("pairs 1570", Rounded { at: v(0.0, 7.5, -5.0), w: 15.0, d: 15.0, h: 10.0, r: 2.5 }, Lying { at: v(10.0, 10.0, 5.0), r: 5.0, l: 20.0, along_y: true }),
    ]);
}

/// Near-coincident and tangent geometry (`fuzz_families.rs` near_coincident_and_tangent).
#[test]
fn near_regressions() {
    let v = |x, y, z| Vec3 { x, y, z };
    check_pairs(&[
        // Inside-tangent cylinders 1e-4 apart: chords of the two circles crossed (mesh).
        ("near 34", Cyl { at: v(0.0, -5.0, 0.0), r: 5.0, h: 10.0 }, Cyl { at: v(6.122621672337193e-17, -4.0001, 2.5), r: 4.0, h: 10.0 }),
        ("near 130", Cyl { at: v(-5.0, -5.0, 0.0), r: 7.5, h: 10.0 }, Cyl { at: v(-7.776704059909676, -0.2522621624945298, -2.5), r: 2.0, h: 10.0 }),
        ("near 143", Cyl { at: v(5.0, -5.0, 0.0), r: 5.0, h: 10.0 }, Cyl { at: v(3.4849568400958275, -2.4095086906867302, 0.0), r: 2.0, h: 10.0 }),
        ("near 286", Cyl { at: v(5.0, 5.0, 0.0), r: 5.0, h: 10.0 }, Cyl { at: v(6.912082522945603, 6.61052489156361, -2.5), r: 2.5, h: 10.0 }),
        // Coaxial cylinders with radii 1e-5 apart: edges on and off the other face.
        ("near 104", Cyl { at: v(5.0, -2.5, 0.0), r: 5.0, h: 10.0 }, Cyl { at: v(5.0, -2.5, 5.0), r: 4.99999, h: 10.0 }),
        ("near 220", Cyl { at: v(-2.5, 5.0, 0.0), r: 5.0, h: 10.0 }, Cyl { at: v(-2.5, 5.0, 5.0), r: 5.00001, h: 10.0 }),
        ("near 161", Cyl { at: v(-5.0, -2.5, 0.0), r: 7.5, h: 10.0 }, Cyl { at: v(-7.776658623760262, 2.2476601486624714, -2.5), r: 2.0, h: 10.0 }),
        // A cylinder 1e-5 into a block's side: a sliver whose chords were split once only.
        ("near 211", Block { at: v(2.5, 0.0, 0.0), w: 20.0, d: 15.0, h: 10.0 }, Cyl { at: v(16.49999, -1.8390297169762437, 0.0), r: 4.0, h: 10.0 }),
        ("near 232", Cyl { at: v(2.5, 0.0, 0.0), r: 7.5, h: 10.0 }, Cyl { at: v(8.00001, 0.0, -2.5), r: 2.0, h: 10.0 }),
        // Inside-tangent cylinders poking out by a hair: a lens (3e-6) or a thin wedge (3e-5).
        ("near 1050", Cyl { at: v(5.0, 2.5, 0.0), r: 7.5, h: 10.0 }, Cyl { at: v(8.500003, 2.5, -2.5), r: 4.0, h: 10.0 }),
        ("near 1050b", Cyl { at: v(5.0, 2.5, 0.0), r: 7.5, h: 10.0 }, Cyl { at: v(8.50001, 2.5, -2.5), r: 4.0, h: 10.0 }),
        ("near 1906", Cyl { at: v(5.0, 0.0, 0.0), r: 7.5, h: 10.0 }, Cyl { at: v(10.000029999999999, 0.0, 2.5), r: 2.5, h: 10.0 }),
        ("near 2168", Cyl { at: v(-5.0, 0.0, 0.0), r: 7.5, h: 10.0 }, Cyl { at: v(-2.499997, 0.0, 2.5), r: 5.0, h: 10.0 }),
    ]);
}
