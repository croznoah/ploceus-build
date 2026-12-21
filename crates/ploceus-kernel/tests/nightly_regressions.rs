//! Every case a 100k-operation nightly run found failing (`fuzz_nightly --ops 100000` at
//! seeds 0xa001 and 0xa002, 33400 operations each at 0xc201, 0xc202 and 0xc203, a 9000-operation run at 0x7e57 and 18000 each at 0x71a5 and 0x71a6; replay one with `--seed S --case family:index`), kept as a
//! regression test, recorded as one of four outcomes (`fuzzgen::Expect`). Those fixed since
//! must succeed (a refusal fails the test) unless `FIXED_RECORDS` says they must refuse (the
//! result would break the solid model) or are known-unsupported (valid geometry not built
//! yet). The rest are known defects, checked on every run to still fail: one that no longer
//! does fails `nightly_known_failures` until it is recorded as what it now is.
//! `PLOCEUS_CASE=name` runs only the cases whose name contains it.
#[path = "support/fuzzgen.rs"]
mod fuzzgen;
use fuzzgen::*;
use ploceus_geom::Vec3;
use ploceus_kernel::BoolOp;
use Shape::*;

type NightlyCase = TwinCase;

/// Fixed cases that are not must-succeed, each with why: see `fuzzgen::Expect`.
/// Each was found refusing by the four-outcome check (it used to pass as "a plain refusal").
const FIXED_RECORDS: &[(&str, Expect)] = &[
    // The loft's rounded bottom corner starts exactly where the block's +y side meets the
    // shared bottom plane: the corner face is tangent to that side at one point. The loft's
    // -y side crosses the block at 63 degrees along the bottom edge, so every result is a
    // valid solid with no thin part.
    ("loft 0xa001 278", Expect::Unsupported(ALL, "a rounded corner tangent to a side at one point of a shared edge")),
    // The lying cylinder's top line touches the loft's top circle at one point (plane z = 5
    // tangent to the cylinder there), and its bottom line lies on the loft's bottom edge;
    // elsewhere the two cross. Each result meets that point with a smooth (G1) edge or a
    // right angle: valid solids.
    ("loft 0xa001 480", Expect::Unsupported(ALL, "a cap tangent to a cylinder at one point, the shapes crossing elsewhere")),
    // The loft's top rounded corner is the very arc of the slot's end at z = 5: an edge lying
    // on the other body's face, with the faces crossing at an angle. Valid results.
    ("loft 0xa002 1776", Expect::Unsupported(ALL, "a loft edge lying on the slot's end cylinder")),
    // The loft's bottom circle (r 2.5) and its ruling down to the top rectangle's edge y = 2.5
    // touch the cylinder (r 5) from inside along the line x = 10, y = 2.5. Cylinder minus loft
    // leaves a crescent whose thickness falls to zero along that line: a true zero-thickness
    // edge, which must be refused. The union and intersection meet it with tangent faces and
    // no thin part: valid.
    ("loft 0xa002 5476", Expect::Refuse(&[BoolOp::Subtract], "cylinder minus loft is a crescent of zero thickness along the line where they touch inside")),
    ("loft 0xa002 5476", Expect::Unsupported(&[BoolOp::Union, BoolOp::Intersect], "a loft touching a cylinder from inside along a ruling")),
];

const ALL: &[BoolOp] = &[BoolOp::Union, BoolOp::Intersect, BoolOp::Subtract];

/// Cases whose outcome depends on the machine: the records above are this laptop's (x86_64,
/// where the corpus and the budgets are recorded too); on aarch64 (the M1 that `scripts/remote`
/// runs on) these come out otherwise, seen in a remote `scripts/check full` in December 2026.
/// Floating-point results that differ by platform (libm, code generation) decide them, which
/// is a defect of its own: the kernel should give one answer everywhere. Each stays recorded
/// so the difference is noticed when it closes.
const AARCH64_FIXED: &[(&str, Expect)] = &[
    // Valid on x86_64; on aarch64 the union and the subtraction leave edges used once.
    ("splines 0xa001 2843", Expect::Defect("on aarch64 the union and subtraction leave edges used by one face")),
];
const AARCH64_KNOWN: &[(&str, Expect)] = &[
    // Known defects on x86_64 that build valid on aarch64.
    ("loftloft 0xc202 1240", Expect::Succeed),
    ("splines 0xd00d1 588", Expect::Succeed),
];

/// `records`, with `aarch64`'s replacing them case by case on that platform.
fn on_this_platform(records: &[(&'static str, Expect)], aarch64: &[(&'static str, Expect)]) -> Vec<(&'static str, Expect)> {
    if !cfg!(target_arch = "aarch64") {
        return records.to_vec();
    }
    let mut out: Vec<(&'static str, Expect)> = records.iter().filter(|(n, _)| !aarch64.iter().any(|(m, _)| m == n)).copied().collect();
    out.extend_from_slice(aarch64);
    out
}

/// Failing in the nightly run, fixed since (the comment is the failure it had).
#[test]
fn nightly_cases_fixed() {
    let cases: Vec<NightlyCase> = vec![
        // Fixed by probing each sub-face where it has the most room (classify_slivers.rs).
        // Union: boolean produced an invalid body: edge 0 is used by 1 coedges (a closed solid needs 2); edge 3 is used 
        ("loftloft 0xa002 1043", Loft { at: Vec3 { x: -8.77021980201118, y: 8.140690036224651, z: -0.08092514083843882 }, h: 10.0, outlines: [(0, 20.0, 5.0), (1, 20.0, 5.0), (1, 10.0, 10.0)], n: 2, smooth: false }, Loft { at: Vec3 { x: -6.475263350257544, y: 4.244374523067343, z: -3.0870902645941243 }, h: 15.0, outlines: [(1, 30.0, 30.0), (2, 25.0, 15.0), (0, 30.0, 10.0)], n: 2, smooth: false }, None),
        // Union: boolean produced an invalid body: edge 0 is used by 1 coedges (a closed solid needs 2); edge 3 is used 
        ("round 0xa001 4172", Torus { at: Vec3 { x: -3.7, y: -6.2, z: -1.9 }, major: 8.0, minor: 3.0, tilt: Vec3 { x: 0.0, y: 0.0, z: 1.0 } }, Ball { at: Vec3 { x: 2.3, y: -0.2, z: 2.1 }, r: 8.0 }, None),
        // Union: could not rebuild face b.side: edges cross without a shared vertex near Vec3 { x: 2.4999999996408104, y
        ("loft 0xa001 142", Lying { at: Vec3 { x: 2.5, y: 10.0, z: 7.5 }, r: 7.5, l: 25.0, along_y: true }, Loft { at: Vec3 { x: -2.5, y: 0.0, z: 0.0 }, h: 15.0, outlines: [(2, 25.0, 20.0), (1, 10.0, 30.0), (2, 25.0, 15.0)], n: 2, smooth: false }, None),
        // Intersect: boolean produced an invalid body: edge 4 is used by 1 coedges (a closed solid needs 2); edge 9 is u
        ("loft 0xa001 2134", Rounded { at: Vec3 { x: -10.0, y: -10.0, z: 0.0 }, w: 10.0, d: 20.0, h: 15.0, r: 2.5 }, Loft { at: Vec3 { x: -7.5, y: -7.5, z: 10.0 }, h: 10.0, outlines: [(1, 25.0, 15.0), (2, 15.0, 20.0), (2, 15.0, 5.0)], n: 2, smooth: false }, None),
        // Union: could not rebuild face b.corner(-x-y): edges cross without a shared vertex near Vec3 { x: -12.5, y: 5.0
        ("loft 0xa001 278", Block { at: Vec3 { x: -5.0, y: 2.5, z: 0.0 }, w: 25.0, d: 5.0, h: 15.0 }, Loft { at: Vec3 { x: 0.0, y: 10.0, z: 0.0 }, h: 5.0, outlines: [(1, 30.0, 10.0), (1, 10.0, 30.0), (1, 15.0, 10.0)], n: 2, smooth: false }, None),
        // Intersect: boolean produced an invalid body: edge 8 is used by 1 coedges (a closed solid needs 2); edge 15 is 
        ("loft 0xa001 4321", Slot { at: Vec3 { x: 7.5, y: -2.5, z: 5.0 }, l: 20.0, w: 10.0, h: 20.0 }, Loft { at: Vec3 { x: 2.5, y: -5.0, z: 10.0 }, h: 5.0, outlines: [(1, 25.0, 15.0), (2, 15.0, 10.0), (2, 30.0, 25.0)], n: 2, smooth: false }, None),
        // Union: could not rebuild face b.side(+y): edges cross without a shared vertex near Vec3 { x: -2.49173181352767
        ("loft 0xa001 480", Lying { at: Vec3 { x: 2.5, y: 10.0, z: 2.5 }, r: 2.5, l: 15.0, along_y: false }, Loft { at: Vec3 { x: -2.5, y: 7.5, z: 0.0 }, h: 5.0, outlines: [(1, 30.0, 5.0), (2, 5.0, 5.0), (1, 5.0, 5.0)], n: 2, smooth: false }, None),
        // Intersect: boolean produced an invalid body: edge 5 is used by 1 coedges (a closed solid needs 2); edge 9 is u
        ("loft 0xa002 1400", Rounded { at: Vec3 { x: 10.0, y: 10.0, z: 2.5 }, w: 25.0, d: 30.0, h: 20.0, r: 5.0 }, Loft { at: Vec3 { x: 10.0, y: 0.0, z: -5.0 }, h: 15.0, outlines: [(0, 25.0, 15.0), (2, 25.0, 20.0), (2, 30.0, 25.0)], n: 2, smooth: false }, None),
        // Union: could not rebuild face b.side(-x): edges cross without a shared vertex near Vec3 { x: -3.80014673250982
        ("loft 0xa002 1776", Slot { at: Vec3 { x: 7.5, y: 10.0, z: 0.0 }, l: 25.0, w: 5.0, h: 20.0 }, Loft { at: Vec3 { x: 2.5, y: 7.5, z: -5.0 }, h: 10.0, outlines: [(0, 10.0, 15.0), (1, 15.0, 10.0), (2, 30.0, 25.0)], n: 2, smooth: false }, None),
        // Intersect: boolean produced an invalid body: edge 5 is used by 1 coedges (a closed solid needs 2); edge 29 is 
        ("loft 0xa002 4573", Slot { at: Vec3 { x: 2.5, y: 2.5, z: 5.0 }, l: 20.0, w: 5.0, h: 10.0 }, Loft { at: Vec3 { x: -5.0, y: 10.0, z: 5.0 }, h: 15.0, outlines: [(2, 20.0, 15.0), (1, 10.0, 20.0), (2, 15.0, 30.0)], n: 2, smooth: false }, None),
        // Union: boolean produced an invalid body: edge 2 is used by 1 coedges (a closed solid needs 2); edge 21 is used
        ("loft 0xa002 5292", Rounded { at: Vec3 { x: -2.5, y: -2.5, z: 0.0 }, w: 30.0, d: 10.0, h: 20.0, r: 5.0 }, Loft { at: Vec3 { x: 7.5, y: 5.0, z: 5.0 }, h: 15.0, outlines: [(2, 25.0, 15.0), (1, 20.0, 25.0), (2, 25.0, 25.0)], n: 2, smooth: false }, None),
        // Intersect: boolean produced an invalid body: edge 0 is used by 1 coedges (a closed solid needs 2); edge 1 is u
        ("loft 0xa002 5476", Cyl { at: Vec3 { x: 10.0, y: 7.5, z: 5.0 }, r: 5.0, h: 10.0 }, Loft { at: Vec3 { x: 10.0, y: 5.0, z: 10.0 }, h: 5.0, outlines: [(2, 5.0, 30.0), (1, 10.0, 5.0), (1, 10.0, 15.0)], n: 2, smooth: false }, None),
        // Union: mesh not watertight
        ("loftloft 0xa002 616", Loft { at: Vec3 { x: 5.221768656925668, y: 7.900379892555623, z: 6.175386530179358 }, h: 15.0, outlines: [(1, 30.0, 20.0), (2, 5.0, 25.0), (1, 15.0, 10.0)], n: 2, smooth: false }, Loft { at: Vec3 { x: 11.211445338588543, y: 1.87448777397932, z: 4.12703868523975 }, h: 5.0, outlines: [(2, 30.0, 10.0), (1, 10.0, 5.0), (0, 30.0, 5.0)], n: 3, smooth: true }, None),
        // Union: boolean produced an invalid body: edge 7 is used by 1 coedges (a closed solid needs 2); edge 8 is used 
        ("near 0xa001 1465", Cyl { at: Vec3 { x: -5.0, y: 5.0, z: 0.0 }, r: 7.5, h: 10.0 }, Cyl { at: Vec3 { x: -5.0, y: 8.5001, z: 0.0 }, r: 4.0, h: 10.0 }, None),
        // Intersect: mesh volume 0.000 far from exact 0.000
        ("near 0xa001 241", Cyl { at: Vec3 { x: 0.0, y: 2.5, z: 0.0 }, r: 5.0, h: 10.0 }, Ball { at: Vec3 { x: -7.189689441187839, y: 6.008321213811684, z: 5.0 }, r: 3.0 }, None),
        // Union: boolean produced an invalid body: edge 7 is used by 1 coedges (a closed solid needs 2); edge 8 is used 
        ("near 0xa001 4511", Cyl { at: Vec3 { x: 2.5, y: -2.5, z: 0.0 }, r: 7.5, h: 10.0 }, Cyl { at: Vec3 { x: 5.1770241397144385, y: -0.24517367289935743, z: 0.0 }, r: 4.0, h: 10.0 }, None),
        // Union: mesh not watertight
        ("near 0xa001 5452", Cyl { at: Vec3 { x: 0.0, y: 5.0, z: 0.0 }, r: 5.0, h: 10.0 }, Ball { at: Vec3 { x: 3.540600006463633, y: 12.162698625115379, z: 5.0 }, r: 3.0 }, None),
        // Intersect: boolean produced an invalid body: edge 1 is used by 1 coedges (a closed solid needs 2); edge 4 is u
        ("round 0xa001 4637", Torus { at: Vec3 { x: -7.7, y: 5.8, z: -1.9 }, major: 6.0, minor: 3.0, tilt: Vec3 { x: -0.28442727788398636, y: -0.14221363894199318, z: 0.9480909262799545 } }, Block { at: Vec3 { x: -5.0, y: -2.5, z: -5.0 }, w: 10.0, d: 30.0, h: 5.0 }, None),
        // Intersect: boolean produced an invalid body: edge 0 is used by 1 coedges (a closed solid needs 2); edge 1 is u
        ("round 0xa001 699", Torus { at: Vec3 { x: -5.7, y: 1.8, z: 4.1 }, major: 6.0, minor: 3.0, tilt: Vec3 { x: 0.28442727788398636, y: -0.14221363894199318, z: 0.9480909262799545 } }, Lying { at: Vec3 { x: 0.0, y: -10.0, z: 7.5 }, r: 5.0, l: 20.0, along_y: true }, None),
        // Intersect: boolean produced an invalid body: edge 0 is used by 1 coedges (a closed solid needs 2); edge 2 is u
        ("round 0xa002 5411", Torus { at: Vec3 { x: -7.7, y: 1.8, z: 2.1 }, major: 8.0, minor: 1.5, tilt: Vec3 { x: -0.37964208654863796, y: -0.37964208654863796, z: 0.8436490812191956 } }, Slot { at: Vec3 { x: 7.5, y: 0.0, z: -2.5 }, l: 25.0, w: 10.0, h: 5.0 }, None),
        // Intersect: spline 1.224571001 vs analytic 1.224568263
        ("splines 0xa001 1808", Torus { at: Vec3 { x: 8.3, y: -4.2, z: -3.9 }, major: 6.0, minor: 2.0, tilt: Vec3 { x: 0.0, y: 0.0, z: 1.0 } }, Torus { at: Vec3 { x: -3.7, y: 7.8, z: -1.9 }, major: 8.0, minor: 2.0, tilt: Vec3 { x: 0.0, y: 0.0, z: 1.0 } }, Some((false, false))),
        // Intersect: spline 1.133033199 vs analytic 1.133036959
        ("splines 0xa001 1855", Torus { at: Vec3 { x: 6.3, y: -0.2, z: 0.1 }, major: 6.0, minor: 2.0, tilt: Vec3 { x: 0.3958195474201882, y: 0.2638796982801255, z: 0.879598994267085 } }, Torus { at: Vec3 { x: 0.3, y: 5.8, z: 4.1 }, major: 8.0, minor: 3.0, tilt: Vec3 { x: -0.13552618543578768, y: 0.406578556307363, z: 0.9035079029052513 } }, Some((false, false))),
        // Intersect: spline 261.998950628 vs analytic 261.998615037
        ("splines 0xa001 2606", Torus { at: Vec3 { x: 2.3, y: 7.8, z: 0.1 }, major: 8.0, minor: 3.0, tilt: Vec3 { x: 0.0, y: 0.14834045293024462, z: 0.9889363528682975 } }, Cyl { at: Vec3 { x: -7.5, y: 0.0, z: -5.0 }, r: 7.5, h: 10.0 }, Some((false, true))),
        // Intersect: spline 0.928108238 vs analytic 0.928105903
        ("splines 0xa001 2692", Torus { at: Vec3 { x: -1.7, y: 7.8, z: 0.1 }, major: 10.0, minor: 1.5, tilt: Vec3 { x: 0.14834045293024462, y: 0.0, z: 0.9889363528682975 } }, Torus { at: Vec3 { x: -3.7, y: 7.8, z: 4.1 }, major: 6.0, minor: 2.0, tilt: Vec3 { x: 0.2638796982801255, y: -0.3958195474201882, z: 0.879598994267085 } }, Some((false, true))),
        // Intersect: spline 59.263808005 vs analytic 59.263914995
        ("splines 0xa001 3147", Torus { at: Vec3 { x: 0.3, y: 5.8, z: -1.9 }, major: 10.0, minor: 2.0, tilt: Vec3 { x: 0.0, y: 0.0, z: 1.0 } }, Torus { at: Vec3 { x: 6.3, y: -8.2, z: -1.9 }, major: 10.0, minor: 3.0, tilt: Vec3 { x: 0.3958195474201882, y: 0.2638796982801255, z: 0.879598994267085 } }, Some((false, false))),
        // Intersect: spline 0.413002297 vs analytic 0.413000865
        ("splines 0xa001 3371", Torus { at: Vec3 { x: 2.3, y: -4.2, z: 4.1 }, major: 8.0, minor: 2.0, tilt: Vec3 { x: 0.13552618543578768, y: -0.406578556307363, z: 0.9035079029052513 } }, Torus { at: Vec3 { x: -3.7, y: 3.8, z: 0.1 }, major: 8.0, minor: 3.0, tilt: Vec3 { x: 0.0, y: 0.0, z: 1.0 } }, Some((false, true))),
        // Intersect: spline 0.273071749 vs analytic 0.273076208
        ("splines 0xa001 400", Torus { at: Vec3 { x: 4.3, y: -8.2, z: 2.1 }, major: 10.0, minor: 3.0, tilt: Vec3 { x: 0.37964208654863796, y: -0.37964208654863796, z: 0.8436490812191956 } }, Torus { at: Vec3 { x: -3.7, y: 7.8, z: 2.1 }, major: 8.0, minor: 2.0, tilt: Vec3 { x: 0.0, y: 0.0, z: 1.0 } }, Some((true, false))),
        // Intersect: spline 2.115719743 vs analytic 2.115725116
        ("splines 0xa001 4660", Torus { at: Vec3 { x: -5.7, y: 3.8, z: -3.9 }, major: 8.0, minor: 3.0, tilt: Vec3 { x: 0.13552618543578768, y: 0.406578556307363, z: 0.9035079029052513 } }, Torus { at: Vec3 { x: 8.3, y: 1.8, z: 4.1 }, major: 10.0, minor: 1.5, tilt: Vec3 { x: -0.14673479641335554, y: -0.14673479641335554, z: 0.978231976089037 } }, Some((true, true))),
        // Intersect: spline 55.266358323 vs analytic 55.266659644
        ("splines 0xa001 5071", Torus { at: Vec3 { x: -3.7, y: 5.8, z: -1.9 }, major: 6.0, minor: 2.0, tilt: Vec3 { x: 0.0, y: 0.0, z: 1.0 } }, Lying { at: Vec3 { x: -10.0, y: 10.0, z: 2.5 }, r: 5.0, l: 10.0, along_y: true }, Some((true, false))),
        // Intersect: spline 1.790837860 vs analytic 1.790833173
        ("splines 0xa001 663", Torus { at: Vec3 { x: 6.3, y: 1.8, z: -1.9 }, major: 10.0, minor: 1.5, tilt: Vec3 { x: 0.37964208654863796, y: -0.37964208654863796, z: 0.8436490812191956 } }, Torus { at: Vec3 { x: 2.3, y: 3.8, z: -3.9 }, major: 6.0, minor: 3.0, tilt: Vec3 { x: 0.0, y: 0.0, z: 1.0 } }, Some((false, true))),
        // Intersect: spline 32.830603950 vs analytic 32.830555957
        ("splines 0xa001 826", Torus { at: Vec3 { x: -5.7, y: -8.2, z: -3.9 }, major: 10.0, minor: 3.0, tilt: Vec3 { x: -0.14834045293024462, y: 0.0, z: 0.9889363528682975 } }, Torus { at: Vec3 { x: -1.7, y: 3.8, z: 0.1 }, major: 6.0, minor: 2.0, tilt: Vec3 { x: 0.0, y: 0.0, z: 1.0 } }, Some((true, true))),
        // Intersect: spline 0.308045670 vs analytic 0.308044100
        ("splines 0xa002 1265", Torus { at: Vec3 { x: 6.3, y: -8.2, z: 2.1 }, major: 6.0, minor: 2.0, tilt: Vec3 { x: 0.37964208654863796, y: -0.37964208654863796, z: 0.8436490812191956 } }, Torus { at: Vec3 { x: 0.3, y: -0.2, z: 4.1 }, major: 10.0, minor: 2.0, tilt: Vec3 { x: -0.37964208654863796, y: 0.37964208654863796, z: 0.8436490812191956 } }, Some((true, true))),
        // Intersect: spline 0.672387925 vs analytic 0.672405480
        ("splines 0xa002 1547", Torus { at: Vec3 { x: -1.7, y: 5.8, z: -3.9 }, major: 6.0, minor: 3.0, tilt: Vec3 { x: 0.0, y: 0.0, z: 1.0 } }, Lying { at: Vec3 { x: -7.5, y: -2.5, z: 2.5 }, r: 4.0, l: 15.0, along_y: false }, Some((true, false))),
        // Intersect: spline 0.333614052 vs analytic 0.333617075
        ("splines 0xa002 1791", Torus { at: Vec3 { x: -3.7, y: 5.8, z: 4.1 }, major: 8.0, minor: 3.0, tilt: Vec3 { x: 0.0, y: 0.0, z: 1.0 } }, Torus { at: Vec3 { x: 4.3, y: -8.2, z: 4.1 }, major: 10.0, minor: 1.5, tilt: Vec3 { x: 0.37964208654863796, y: -0.37964208654863796, z: 0.8436490812191956 } }, Some((true, true))),
        // Intersect: spline 148.264907054 vs analytic 148.265270573
        ("splines 0xa002 1798", Torus { at: Vec3 { x: 6.3, y: 3.8, z: 4.1 }, major: 10.0, minor: 2.0, tilt: Vec3 { x: 0.406578556307363, y: 0.13552618543578768, z: 0.9035079029052513 } }, Slot { at: Vec3 { x: -5.0, y: -7.5, z: -2.5 }, l: 30.0, w: 10.0, h: 20.0 }, Some((true, true))),
        // Intersect: spline 28.532282152 vs analytic 28.532336615
        ("splines 0xa002 2153", Torus { at: Vec3 { x: 4.3, y: -6.2, z: 4.1 }, major: 10.0, minor: 1.5, tilt: Vec3 { x: -0.276172385369497, y: 0.276172385369497, z: 0.9205746178983235 } }, Block { at: Vec3 { x: 7.5, y: -7.5, z: -2.5 }, w: 25.0, d: 10.0, h: 5.0 }, Some((false, false))),
        // Intersect: spline 2.666502170 vs analytic 2.666507229
        ("splines 0xa002 2164", Torus { at: Vec3 { x: -1.7, y: -2.2, z: 2.1 }, major: 8.0, minor: 1.5, tilt: Vec3 { x: 0.28442727788398636, y: 0.14221363894199318, z: 0.9480909262799545 } }, Lying { at: Vec3 { x: 5.0, y: 0.0, z: 10.0 }, r: 7.5, l: 30.0, along_y: true }, Some((true, false))),
        // Intersect: spline 5.275771466 vs analytic 5.275760910
        ("splines 0xa002 2671", Torus { at: Vec3 { x: -3.7, y: -8.2, z: 0.1 }, major: 6.0, minor: 3.0, tilt: Vec3 { x: 0.28442727788398636, y: 0.14221363894199318, z: 0.9480909262799545 } }, Torus { at: Vec3 { x: 2.3, y: 5.8, z: 4.1 }, major: 8.0, minor: 3.0, tilt: Vec3 { x: 0.0, y: 0.0, z: 1.0 } }, Some((false, true))),
        // Intersect: spline 1.321353230 vs analytic 1.321350324
        ("splines 0xa002 3023", Torus { at: Vec3 { x: -7.7, y: -2.2, z: 0.1 }, major: 6.0, minor: 1.5, tilt: Vec3 { x: 0.0, y: 0.0, z: 1.0 } }, Torus { at: Vec3 { x: 6.3, y: 5.8, z: -3.9 }, major: 8.0, minor: 2.0, tilt: Vec3 { x: 0.14221363894199318, y: 0.28442727788398636, z: 0.9480909262799545 } }, Some((true, true))),
        // Intersect: spline 1.024305543 vs analytic 1.024312342
        ("splines 0xa002 324", Torus { at: Vec3 { x: 8.3, y: 5.8, z: 2.1 }, major: 8.0, minor: 1.5, tilt: Vec3 { x: 0.13552618543578768, y: 0.406578556307363, z: 0.9035079029052513 } }, Lying { at: Vec3 { x: -7.5, y: -2.5, z: 10.0 }, r: 4.0, l: 25.0, along_y: false }, Some((false, true))),
        // Intersect: spline 36.810814087 vs analytic 36.810852070
        ("splines 0xa002 3762", Torus { at: Vec3 { x: -1.7, y: -8.2, z: -1.9 }, major: 10.0, minor: 2.0, tilt: Vec3 { x: 0.0, y: 0.0, z: 1.0 } }, Torus { at: Vec3 { x: -7.7, y: 5.8, z: 0.1 }, major: 8.0, minor: 1.5, tilt: Vec3 { x: -0.14673479641335554, y: -0.14673479641335554, z: 0.978231976089037 } }, Some((false, true))),
        // Intersect: spline 3.398306319 vs analytic 3.398313836
        ("splines 0xa002 3967", Torus { at: Vec3 { x: -7.7, y: 7.8, z: 0.1 }, major: 10.0, minor: 3.0, tilt: Vec3 { x: 0.0, y: 0.0, z: 1.0 } }, Torus { at: Vec3 { x: 8.3, y: -0.2, z: 4.1 }, major: 6.0, minor: 2.0, tilt: Vec3 { x: 0.0, y: 0.0, z: 1.0 } }, Some((true, true))),
        // Intersect: spline 0.786360538 vs analytic 0.786362642
        ("splines 0xa002 4341", Torus { at: Vec3 { x: -3.7, y: -8.2, z: 2.1 }, major: 6.0, minor: 3.0, tilt: Vec3 { x: 0.28442727788398636, y: 0.14221363894199318, z: 0.9480909262799545 } }, Torus { at: Vec3 { x: -7.7, y: -8.2, z: -3.9 }, major: 8.0, minor: 3.0, tilt: Vec3 { x: 0.276172385369497, y: 0.276172385369497, z: 0.9205746178983235 } }, Some((true, true))),
        // Intersect: spline 0.009726817 vs analytic 0.009725421
        ("splines 0xa002 451", Torus { at: Vec3 { x: 6.3, y: 5.8, z: -1.9 }, major: 6.0, minor: 3.0, tilt: Vec3 { x: 0.0, y: 0.0, z: 1.0 } }, Torus { at: Vec3 { x: 6.3, y: -8.2, z: -3.9 }, major: 6.0, minor: 1.5, tilt: Vec3 { x: 0.37964208654863796, y: 0.37964208654863796, z: 0.8436490812191956 } }, Some((true, false))),
        // Intersect: spline 3.544198213 vs analytic 3.544192767
        ("splines 0xa002 4713", Torus { at: Vec3 { x: -1.7, y: 7.8, z: 4.1 }, major: 10.0, minor: 3.0, tilt: Vec3 { x: 0.0, y: 0.0, z: 1.0 } }, Torus { at: Vec3 { x: -7.7, y: -6.2, z: 0.1 }, major: 8.0, minor: 1.5, tilt: Vec3 { x: 0.0, y: 0.0, z: 1.0 } }, Some((false, true))),
        // Intersect: spline 0.085231719 vs analytic 0.085232893
        ("splines 0xa002 4787", Torus { at: Vec3 { x: -5.7, y: 5.8, z: 2.1 }, major: 6.0, minor: 1.5, tilt: Vec3 { x: 0.14673479641335554, y: -0.14673479641335554, z: 0.978231976089037 } }, Torus { at: Vec3 { x: -7.7, y: -8.2, z: -1.9 }, major: 6.0, minor: 1.5, tilt: Vec3 { x: 0.0, y: -0.2873478855663454, z: 0.9578262852211513 } }, Some((true, true))),
        // Intersect: spline 3.831379951 vs analytic 3.831371756
        ("splines 0xa002 4874", Torus { at: Vec3 { x: 0.3, y: -2.2, z: 0.1 }, major: 10.0, minor: 3.0, tilt: Vec3 { x: 0.0, y: 0.0, z: 1.0 } }, Torus { at: Vec3 { x: 8.3, y: -0.2, z: -3.9 }, major: 6.0, minor: 1.5, tilt: Vec3 { x: 0.0, y: 0.0, z: 1.0 } }, Some((false, false))),
        // Intersect: spline 1.051672030 vs analytic 1.051675230
        ("splines 0xa002 5200", Torus { at: Vec3 { x: 4.3, y: -4.2, z: 2.1 }, major: 8.0, minor: 1.5, tilt: Vec3 { x: 0.0, y: 0.0, z: 1.0 } }, Torus { at: Vec3 { x: -7.7, y: 7.8, z: 2.1 }, major: 10.0, minor: 1.5, tilt: Vec3 { x: -0.28442727788398636, y: 0.14221363894199318, z: 0.9480909262799545 } }, Some((true, true))),
        // Intersect: spline 0.043877318 vs analytic 0.043884259
        ("splines 0xa002 560", Torus { at: Vec3 { x: 0.3, y: -6.2, z: -1.9 }, major: 10.0, minor: 1.5, tilt: Vec3 { x: 0.0, y: 0.0, z: 1.0 } }, Ball { at: Vec3 { x: 2.3, y: -8.2, z: 0.1 }, r: 6.0 }, Some((false, true))),
        // Fixed since: march ends on exact boundary points, mesh slivers by topology, near-touching shapes snapped.
        // Union: mesh not watertight
        ("loft 0xa001 1402", Rounded { at: Vec3 { x: 2.5, y: 7.5, z: 0.0 }, w: 30.0, d: 30.0, h: 15.0, r: 2.5 }, Loft { at: Vec3 { x: 2.5, y: 10.0, z: 10.0 }, h: 10.0, outlines: [(1, 15.0, 30.0), (1, 30.0, 30.0), (2, 25.0, 15.0)], n: 2, smooth: false }, None),
        // Union: boolean produced an invalid body: edge 6 is used by 1 coedges (a closed solid needs 2); edge 8 is used 
        ("loft 0xa001 3266", Slot { at: Vec3 { x: 0.0, y: -10.0, z: 0.0 }, l: 25.0, w: 10.0, h: 10.0 }, Loft { at: Vec3 { x: 2.5, y: -10.0, z: 0.0 }, h: 15.0, outlines: [(0, 30.0, 10.0), (1, 10.0, 15.0), (0, 15.0, 15.0)], n: 2, smooth: false }, None),
        // Union: mesh not watertight
        ("loft 0xa001 4038", Block { at: Vec3 { x: 10.0, y: 10.0, z: 5.0 }, w: 15.0, d: 20.0, h: 5.0 }, Loft { at: Vec3 { x: -5.0, y: 7.5, z: -5.0 }, h: 15.0, outlines: [(2, 20.0, 30.0), (2, 15.0, 30.0), (0, 20.0, 5.0)], n: 2, smooth: false }, None),
        // Union: could not rebuild face b.corner(+x-y): edges cross without a shared vertex near Vec3 { x: 2.5, y: 2.5, 
        ("loft 0xa001 4979", Block { at: Vec3 { x: 10.0, y: 0.0, z: -5.0 }, w: 25.0, d: 5.0, h: 15.0 }, Loft { at: Vec3 { x: -7.5, y: 7.5, z: -5.0 }, h: 10.0, outlines: [(1, 15.0, 20.0), (1, 25.0, 10.0), (0, 30.0, 20.0)], n: 2, smooth: false }, None),
        // Union: could not rebuild face b.corner(-x-y): edges cross without a shared vertex near Vec3 { x: 0.0, y: -7.5,
        ("loft 0xa002 109", Rounded { at: Vec3 { x: -7.5, y: 5.0, z: 0.0 }, w: 25.0, d: 25.0, h: 20.0, r: 5.0 }, Loft { at: Vec3 { x: 10.0, y: 2.5, z: -5.0 }, h: 10.0, outlines: [(1, 10.0, 30.0), (1, 25.0, 20.0), (2, 30.0, 15.0)], n: 2, smooth: false }, None),
        // Union: mesh not watertight
        ("loft 0xa002 2323", Block { at: Vec3 { x: -5.0, y: -2.5, z: -2.5 }, w: 20.0, d: 30.0, h: 15.0 }, Loft { at: Vec3 { x: -7.5, y: -5.0, z: 10.0 }, h: 10.0, outlines: [(1, 10.0, 30.0), (1, 15.0, 30.0), (0, 30.0, 5.0)], n: 2, smooth: false }, None),
        // Intersect: mesh not watertight
        ("loft 0xa002 2998", Cyl { at: Vec3 { x: -10.0, y: 7.5, z: 0.0 }, r: 2.5, h: 15.0 }, Loft { at: Vec3 { x: -10.0, y: 5.0, z: 10.0 }, h: 10.0, outlines: [(2, 10.0, 20.0), (0, 10.0, 15.0), (2, 15.0, 30.0)], n: 2, smooth: false }, None),
        // Union: mesh not watertight
        ("loft 0xa002 3709", Block { at: Vec3 { x: 10.0, y: 5.0, z: 5.0 }, w: 30.0, d: 30.0, h: 5.0 }, Loft { at: Vec3 { x: -10.0, y: 7.5, z: 0.0 }, h: 10.0, outlines: [(2, 20.0, 15.0), (2, 10.0, 20.0), (2, 30.0, 10.0)], n: 2, smooth: false }, None),
        // Intersect: boolean produced an invalid body: edge 6 is used by 1 coedges (a closed solid needs 2); edge 9 is u
        ("loft 0xa002 4828", Rounded { at: Vec3 { x: 7.5, y: -7.5, z: 5.0 }, w: 10.0, d: 10.0, h: 10.0, r: 2.5 }, Loft { at: Vec3 { x: 0.0, y: -5.0, z: 10.0 }, h: 10.0, outlines: [(1, 25.0, 30.0), (2, 25.0, 30.0), (1, 15.0, 10.0)], n: 2, smooth: false }, None),
        // Intersect: boolean produced an invalid body: edge 8 is used by 1 coedges (a closed solid needs 2); edge 13 is 
        ("loft 0xa002 5388", Rounded { at: Vec3 { x: -5.0, y: -2.5, z: 0.0 }, w: 20.0, d: 30.0, h: 20.0, r: 2.5 }, Loft { at: Vec3 { x: 0.0, y: 7.5, z: -5.0 }, h: 10.0, outlines: [(1, 25.0, 5.0), (1, 20.0, 15.0), (1, 15.0, 20.0)], n: 2, smooth: false }, None),
        // Intersect: mesh not watertight
        ("loftloft 0xa001 2031", Loft { at: Vec3 { x: -6.278584836501768, y: -6.867459909439212, z: 15.196715637940086 }, h: 5.0, outlines: [(1, 5.0, 25.0), (2, 25.0, 10.0), (1, 20.0, 20.0)], n: 3, smooth: true }, Loft { at: Vec3 { x: -6.704699962188963, y: -9.0138726381579, z: 20.190259248806136 }, h: 15.0, outlines: [(2, 30.0, 5.0), (0, 5.0, 25.0), (1, 5.0, 25.0)], n: 3, smooth: false }, None),
        // Intersect: mesh not watertight
        ("loftloft 0xa001 2443", Loft { at: Vec3 { x: -7.5, y: -7.5, z: -5.0 }, h: 15.0, outlines: [(1, 25.0, 20.0), (1, 10.0, 20.0), (0, 15.0, 10.0)], n: 2, smooth: false }, Loft { at: Vec3 { x: -11.150669134447957, y: -7.131083171072164, z: 4.180669654635868 }, h: 10.0, outlines: [(0, 5.0, 25.0), (2, 10.0, 25.0), (2, 25.0, 10.0)], n: 3, smooth: false }, None),
        // Intersect: mesh not watertight
        ("loftloft 0xa001 2989", Loft { at: Vec3 { x: -9.001306129482662, y: -0.7682252875918331, z: 0.864739417693708 }, h: 5.0, outlines: [(2, 15.0, 30.0), (0, 30.0, 25.0), (2, 20.0, 15.0)], n: 2, smooth: false }, Loft { at: Vec3 { x: -7.409265790403971, y: 1.654295714633517, z: 0.6109808980982885 }, h: 10.0, outlines: [(1, 20.0, 20.0), (1, 20.0, 25.0), (2, 25.0, 20.0)], n: 2, smooth: false }, None),
        // Union: mesh not watertight
        ("loftloft 0xa001 3390", Loft { at: Vec3 { x: 2.5, y: 0.0, z: 10.0 }, h: 5.0, outlines: [(0, 25.0, 15.0), (0, 20.0, 25.0), (1, 30.0, 5.0)], n: 2, smooth: false }, Loft { at: Vec3 { x: -9.952461092046873, y: 5.1294687012097535, z: 10.343776492056424 }, h: 5.0, outlines: [(1, 10.0, 20.0), (1, 10.0, 15.0), (0, 20.0, 5.0)], n: 2, smooth: false }, None),
        // Union: mesh not watertight
        ("loftloft 0xa001 453", Loft { at: Vec3 { x: 5.0, y: 2.5, z: 10.0 }, h: 5.0, outlines: [(2, 30.0, 25.0), (0, 10.0, 20.0), (1, 30.0, 15.0)], n: 2, smooth: false }, Loft { at: Vec3 { x: 2.324276076946383, y: 6.6186457219428085, z: 4.130901661538534 }, h: 10.0, outlines: [(1, 10.0, 20.0), (1, 10.0, 15.0), (1, 5.0, 5.0)], n: 2, smooth: false }, None),
        // Intersect: mesh not watertight
        ("loftloft 0xa001 4673", Loft { at: Vec3 { x: -2.5, y: 5.0, z: -5.0 }, h: 5.0, outlines: [(0, 15.0, 10.0), (2, 15.0, 20.0), (0, 25.0, 5.0)], n: 2, smooth: false }, Loft { at: Vec3 { x: -2.8843069450671237, y: 11.304706369436397, z: -0.012322032935426108 }, h: 5.0, outlines: [(2, 30.0, 15.0), (0, 30.0, 25.0), (2, 30.0, 5.0)], n: 3, smooth: false }, None),
        // Intersect: mesh not watertight
        ("loftloft 0xa001 5148", Loft { at: Vec3 { x: 7.5, y: 5.0, z: 5.0 }, h: 10.0, outlines: [(1, 20.0, 20.0), (1, 15.0, 20.0), (1, 30.0, 10.0)], n: 2, smooth: false }, Loft { at: Vec3 { x: 10.05186706067438, y: 2.0186080280627774, z: 9.535901559190295 }, h: 15.0, outlines: [(1, 10.0, 25.0), (2, 20.0, 15.0), (0, 15.0, 10.0)], n: 3, smooth: false }, None),
        // Union: mesh not watertight
        ("loftloft 0xa001 5157", Loft { at: Vec3 { x: 3.2507925380671585, y: 5.791496183946009, z: 14.479183036838663 }, h: 5.0, outlines: [(0, 30.0, 20.0), (0, 10.0, 15.0), (0, 30.0, 15.0)], n: 3, smooth: true }, Loft { at: Vec3 { x: 7.216372194887206, y: -0.6689098415990191, z: 15.19516634301742 }, h: 15.0, outlines: [(1, 25.0, 25.0), (1, 15.0, 25.0), (2, 15.0, 15.0)], n: 3, smooth: false }, None),
        // Union: mesh not watertight
        ("loftloft 0xa002 1144", Loft { at: Vec3 { x: -5.0, y: 2.5, z: -5.0 }, h: 10.0, outlines: [(0, 5.0, 5.0), (1, 30.0, 20.0), (1, 20.0, 30.0)], n: 2, smooth: false }, Loft { at: Vec3 { x: -12.247067899907186, y: -4.2757647747554905, z: -4.999442538302967 }, h: 10.0, outlines: [(1, 5.0, 15.0), (0, 20.0, 25.0), (2, 20.0, 10.0)], n: 3, smooth: false }, None),
        // Union: mesh not watertight
        ("loftloft 0xa002 130", Loft { at: Vec3 { x: 10.02119310475993, y: 1.536633611146896, z: 14.28920474171122 }, h: 10.0, outlines: [(2, 30.0, 30.0), (1, 20.0, 15.0), (1, 20.0, 20.0)], n: 3, smooth: true }, Loft { at: Vec3 { x: 7.199081120946845, y: -2.156726792841563, z: 12.770174706600177 }, h: 5.0, outlines: [(1, 15.0, 20.0), (1, 25.0, 20.0), (2, 20.0, 15.0)], n: 3, smooth: false }, None),
        // Union: mesh not watertight
        ("loftloft 0xa002 1724", Loft { at: Vec3 { x: -5.0, y: 10.0, z: 0.0 }, h: 5.0, outlines: [(2, 25.0, 25.0), (1, 30.0, 25.0), (2, 5.0, 5.0)], n: 2, smooth: false }, Loft { at: Vec3 { x: -10.9480599430035, y: 4.904620305510788, z: 4.164393658262485 }, h: 15.0, outlines: [(1, 15.0, 10.0), (1, 25.0, 10.0), (2, 20.0, 10.0)], n: 3, smooth: false }, None),
        // union 2314.064030 + intersect 190.783107 != 1670.049770 + 839.903577
        ("loftloft 0xa002 2152", Loft { at: Vec3 { x: -1.0981569381121754, y: -6.2629221128100205, z: 20.548019786047224 }, h: 5.0, outlines: [(1, 30.0, 10.0), (1, 10.0, 30.0), (1, 25.0, 10.0)], n: 3, smooth: true }, Loft { at: Vec3 { x: 4.6655206898899575, y: -11.841762456864073, z: 23.009242165664723 }, h: 15.0, outlines: [(2, 15.0, 30.0), (1, 5.0, 5.0), (2, 5.0, 15.0)], n: 3, smooth: false }, None),
        // Union: mesh not watertight
        ("loftloft 0xa002 234", Loft { at: Vec3 { x: 7.5, y: 0.0, z: -5.0 }, h: 15.0, outlines: [(2, 20.0, 20.0), (1, 20.0, 30.0), (1, 30.0, 20.0)], n: 2, smooth: false }, Loft { at: Vec3 { x: 1.3266828059966365, y: 3.5007361984144563, z: -6.840241793142159 }, h: 15.0, outlines: [(1, 25.0, 25.0), (1, 25.0, 15.0), (2, 25.0, 30.0)], n: 2, smooth: false }, None),
        // Union: mesh not watertight
        ("loftloft 0xa002 2473", Loft { at: Vec3 { x: 5.0, y: 2.5, z: 0.0 }, h: 10.0, outlines: [(0, 30.0, 30.0), (1, 25.0, 25.0), (2, 20.0, 25.0)], n: 2, smooth: false }, Loft { at: Vec3 { x: 2.623771495719046, y: 3.666337562912652, z: 1.0057486522508565 }, h: 10.0, outlines: [(1, 25.0, 25.0), (1, 25.0, 10.0), (0, 15.0, 10.0)], n: 2, smooth: false }, None),
        // Intersect: mesh not watertight
        ("loftloft 0xa002 2923", Loft { at: Vec3 { x: 5.0, y: 10.0, z: 20.0 }, h: 15.0, outlines: [(1, 10.0, 30.0), (1, 10.0, 15.0), (0, 5.0, 10.0)], n: 2, smooth: false }, Loft { at: Vec3 { x: 6.070655679279374, y: 6.317008624593866, z: 23.775564334830168 }, h: 10.0, outlines: [(1, 10.0, 15.0), (2, 15.0, 10.0), (0, 20.0, 20.0)], n: 3, smooth: true }, None),
        // Union: mesh not watertight
        ("loftloft 0xa002 3380", Loft { at: Vec3 { x: 7.5, y: -2.5, z: 20.0 }, h: 5.0, outlines: [(1, 20.0, 25.0), (0, 25.0, 25.0), (2, 25.0, 10.0)], n: 2, smooth: false }, Loft { at: Vec3 { x: 2.476531842933669, y: -4.758442680240085, z: 21.49313879266524 }, h: 15.0, outlines: [(1, 25.0, 15.0), (1, 15.0, 15.0), (0, 15.0, 20.0)], n: 2, smooth: false }, None),
        // Intersect: mesh not watertight
        ("loftloft 0xa002 3809", Loft { at: Vec3 { x: 5.0, y: -5.0, z: 15.0 }, h: 15.0, outlines: [(0, 15.0, 25.0), (1, 15.0, 15.0), (1, 25.0, 30.0)], n: 2, smooth: false }, Loft { at: Vec3 { x: 12.421675200293263, y: -10.537049127398532, z: 12.646643982064685 }, h: 5.0, outlines: [(1, 15.0, 10.0), (1, 10.0, 10.0), (0, 20.0, 20.0)], n: 3, smooth: false }, None),
        // Intersect: mesh not watertight
        ("loftloft 0xa002 4074", Loft { at: Vec3 { x: 6.288250789277923, y: -4.815084592675838, z: -6.141135410536747 }, h: 10.0, outlines: [(1, 30.0, 10.0), (1, 25.0, 10.0), (1, 20.0, 15.0)], n: 2, smooth: false }, Loft { at: Vec3 { x: 7.210223675907537, y: -11.650772581546548, z: -11.884342369593764 }, h: 15.0, outlines: [(0, 5.0, 30.0), (0, 20.0, 15.0), (0, 20.0, 15.0)], n: 3, smooth: false }, None),
        // Union: mesh not watertight
        ("loftloft 0xa002 4367", Loft { at: Vec3 { x: 8.737492714288317, y: -8.587891313147708, z: 9.02329472635161 }, h: 10.0, outlines: [(0, 5.0, 30.0), (2, 20.0, 25.0), (2, 25.0, 20.0)], n: 3, smooth: false }, Loft { at: Vec3 { x: 13.288924624782178, y: -5.180160387876688, z: 4.0339920668468885 }, h: 15.0, outlines: [(1, 20.0, 10.0), (2, 5.0, 5.0), (1, 25.0, 5.0)], n: 2, smooth: false }, None),
        // Union: mesh not watertight
        ("loftloft 0xa002 5252", Loft { at: Vec3 { x: -3.7336838626892668, y: -5.346925166569016, z: 14.01604645680819 }, h: 15.0, outlines: [(1, 30.0, 30.0), (0, 20.0, 25.0), (2, 25.0, 20.0)], n: 2, smooth: false }, Loft { at: Vec3 { x: 0.22812500851782236, y: 5.348421895046758, z: 19.01906378551552 }, h: 10.0, outlines: [(1, 30.0, 15.0), (1, 5.0, 25.0), (1, 20.0, 10.0)], n: 3, smooth: true }, None),
        // Union: mesh not watertight
        ("loftloft 0xa002 5381", Loft { at: Vec3 { x: -7.5, y: -7.5, z: 10.0 }, h: 10.0, outlines: [(0, 15.0, 10.0), (1, 20.0, 20.0), (0, 25.0, 30.0)], n: 2, smooth: false }, Loft { at: Vec3 { x: -1.9856866093779644, y: -14.352214060815273, z: 9.994954672374451 }, h: 10.0, outlines: [(2, 30.0, 5.0), (2, 20.0, 20.0), (2, 25.0, 10.0)], n: 3, smooth: false }, None),
        // Union: mesh not watertight
        ("loftloft 0xa002 5513", Loft { at: Vec3 { x: -10.0, y: 0.0, z: 5.0 }, h: 10.0, outlines: [(1, 30.0, 20.0), (2, 25.0, 15.0), (1, 25.0, 5.0)], n: 2, smooth: false }, Loft { at: Vec3 { x: -12.616902927327907, y: 4.507116158677787, z: 10.0053907874539 }, h: 5.0, outlines: [(2, 25.0, 15.0), (0, 20.0, 25.0), (1, 10.0, 20.0)], n: 3, smooth: true }, None),
        // Intersect: mesh not watertight
        ("loftloft 0xa002 5547", Loft { at: Vec3 { x: -7.5, y: -2.5, z: 5.0 }, h: 5.0, outlines: [(1, 20.0, 25.0), (0, 30.0, 25.0), (2, 15.0, 30.0)], n: 2, smooth: false }, Loft { at: Vec3 { x: -3.6794446461052353, y: -7.972974335000657, z: 7.621827273623673 }, h: 10.0, outlines: [(1, 10.0, 10.0), (1, 10.0, 25.0), (1, 5.0, 10.0)], n: 2, smooth: false }, None),
        // Union: mesh not watertight
        ("loftloft 0xa002 967", Loft { at: Vec3 { x: -5.331649822556354, y: -4.4478420267954775, z: 14.097712501102292 }, h: 5.0, outlines: [(2, 25.0, 10.0), (1, 25.0, 20.0), (2, 30.0, 20.0)], n: 3, smooth: true }, Loft { at: Vec3 { x: -0.27381228082107256, y: -11.538980160795235, z: 9.096929406062976 }, h: 10.0, outlines: [(1, 20.0, 20.0), (2, 5.0, 5.0), (1, 10.0, 25.0)], n: 3, smooth: false }, None),
        // Union: boolean produced an invalid body: edge 2 is used by 1 coedges (a closed solid needs 2); Euler–Poincaré 
        ("round 0xa001 1153", Torus { at: Vec3 { x: -3.7, y: -6.2, z: 0.1 }, major: 6.0, minor: 2.0, tilt: Vec3 { x: 0.0, y: 0.0, z: 1.0 } }, Cyl { at: Vec3 { x: 5.0, y: 0.0, z: -5.0 }, r: 10.0, h: 20.0 }, None),
        // Intersect: boolean produced an invalid body: edge 13 is used by 1 coedges (a closed solid needs 2); edge 14 is
        ("round 0xa001 1202", Torus { at: Vec3 { x: -1.7, y: -2.2, z: 2.1 }, major: 10.0, minor: 1.5, tilt: Vec3 { x: 0.0, y: 0.0, z: 1.0 } }, Lying { at: Vec3 { x: 0.0, y: 0.0, z: 2.5 }, r: 4.0, l: 25.0, along_y: true }, None),
        // Union: could not rebuild face b.tube: a hole lies outside every boundary
        ("round 0xa001 1583", Torus { at: Vec3 { x: -1.7, y: -0.2, z: 0.1 }, major: 8.0, minor: 2.0, tilt: Vec3 { x: -0.2873478855663454, y: 0.0, z: 0.9578262852211513 } }, Torus { at: Vec3 { x: -1.7, y: 3.8, z: 0.1 }, major: 8.0, minor: 2.0, tilt: Vec3 { x: 0.0, y: 0.0, z: 1.0 } }, None),
        // Union: boolean produced an invalid body: edge 5 is used by 1 coedges (a closed solid needs 2); edge 10 is used
        ("round 0xa001 1705", Torus { at: Vec3 { x: 2.3, y: -6.2, z: 0.1 }, major: 10.0, minor: 2.0, tilt: Vec3 { x: 0.37964208654863796, y: -0.37964208654863796, z: 0.8436490812191956 } }, Block { at: Vec3 { x: 2.5, y: 10.0, z: 2.5 }, w: 5.0, d: 10.0, h: 5.0 }, None),
        // Intersect: boolean produced an invalid body: edge 0 is used by 1 coedges (a closed solid needs 2); edge 6 is u
        ("round 0xa001 1779", Torus { at: Vec3 { x: -3.7, y: 7.8, z: -3.9 }, major: 8.0, minor: 2.0, tilt: Vec3 { x: 0.3958195474201882, y: -0.2638796982801255, z: 0.879598994267085 } }, Block { at: Vec3 { x: 5.0, y: 10.0, z: -2.5 }, w: 15.0, d: 15.0, h: 5.0 }, None),
        // Intersect: boolean produced an invalid body: edge 0 is used by 1 coedges (a closed solid needs 2); edge 1 is u
        ("round 0xa001 3416", Torus { at: Vec3 { x: 6.3, y: -4.2, z: 2.1 }, major: 8.0, minor: 1.5, tilt: Vec3 { x: 0.406578556307363, y: -0.13552618543578768, z: 0.9035079029052513 } }, Lying { at: Vec3 { x: 2.5, y: -2.5, z: 5.0 }, r: 2.5, l: 10.0, along_y: false }, None),
        // Intersect: boolean produced an invalid body: edge 0 is used by 1 coedges (a closed solid needs 2); edge 2 is u
        ("round 0xa001 5180", Torus { at: Vec3 { x: 6.3, y: -4.2, z: -1.9 }, major: 10.0, minor: 3.0, tilt: Vec3 { x: -0.28442727788398636, y: 0.14221363894199318, z: 0.9480909262799545 } }, Lying { at: Vec3 { x: -2.5, y: 7.5, z: 0.0 }, r: 2.5, l: 30.0, along_y: false }, None),
        // Union: boolean produced an invalid body: edge 10 is used by 1 coedges (a closed solid needs 2); Euler–Poincaré
        ("round 0xa002 1519", Torus { at: Vec3 { x: 4.3, y: -0.2, z: 0.1 }, major: 8.0, minor: 3.0, tilt: Vec3 { x: -0.13552618543578768, y: -0.406578556307363, z: 0.9035079029052513 } }, Lying { at: Vec3 { x: 5.0, y: -2.5, z: 2.5 }, r: 4.0, l: 25.0, along_y: true }, None),
        // Intersect: boolean produced an invalid body: edge 2 is used by 1 coedges (a closed solid needs 2); edge 3 is u
        ("round 0xa002 1783", Torus { at: Vec3 { x: 2.3, y: 5.8, z: 2.1 }, major: 8.0, minor: 1.5, tilt: Vec3 { x: -0.3958195474201882, y: 0.2638796982801255, z: 0.879598994267085 } }, Block { at: Vec3 { x: 0.0, y: 10.0, z: -5.0 }, w: 10.0, d: 10.0, h: 5.0 }, None),
        // Intersect: boolean produced an invalid body: edge 1 is used by 1 coedges (a closed solid needs 2); edge 2 is u
        ("round 0xa002 196", Torus { at: Vec3 { x: 2.3, y: 7.8, z: 0.1 }, major: 10.0, minor: 2.0, tilt: Vec3 { x: 0.0, y: -0.2873478855663454, z: 0.9578262852211513 } }, Cyl { at: Vec3 { x: -7.5, y: 2.5, z: -2.5 }, r: 7.5, h: 10.0 }, None),
        // Intersect: boolean produced an invalid body: edge 1 is used by 1 coedges (a closed solid needs 2); edge 3 is u
        ("round 0xa002 2338", Torus { at: Vec3 { x: -7.7, y: -4.2, z: -1.9 }, major: 8.0, minor: 2.0, tilt: Vec3 { x: -0.2638796982801255, y: -0.3958195474201882, z: 0.879598994267085 } }, Cyl { at: Vec3 { x: -7.5, y: 0.0, z: -5.0 }, r: 10.0, h: 15.0 }, None),
        // Union: boolean produced an invalid body: edge 3 is used by 1 coedges (a closed solid needs 2); edge 5 is used 
        ("round 0xa002 2373", Torus { at: Vec3 { x: -1.7, y: -0.2, z: 2.1 }, major: 6.0, minor: 2.0, tilt: Vec3 { x: 0.276172385369497, y: 0.276172385369497, z: 0.9205746178983235 } }, Rounded { at: Vec3 { x: 7.5, y: -7.5, z: 0.0 }, w: 30.0, d: 30.0, h: 10.0, r: 5.0 }, None),
        // Intersect: boolean produced an invalid body: edge 0 is used by 1 coedges (a closed solid needs 2); edge 1 is u
        ("splines 0xa001 1438", Torus { at: Vec3 { x: 4.3, y: -4.2, z: 4.1 }, major: 10.0, minor: 2.0, tilt: Vec3 { x: -0.2638796982801255, y: 0.3958195474201882, z: 0.879598994267085 } }, Rounded { at: Vec3 { x: 7.5, y: 2.5, z: -2.5 }, w: 15.0, d: 20.0, h: 5.0, r: 5.0 }, Some((false, false))),
        // Union: mesh not watertight
        ("splines 0xa001 1519", Torus { at: Vec3 { x: 4.3, y: -0.2, z: 2.1 }, major: 6.0, minor: 2.0, tilt: Vec3 { x: 0.0, y: 0.0, z: 1.0 } }, Torus { at: Vec3 { x: -7.7, y: -6.2, z: 4.1 }, major: 6.0, minor: 1.5, tilt: Vec3 { x: 0.0, y: 0.0, z: 1.0 } }, Some((true, true))),
        // Union: mesh not watertight
        ("splines 0xa001 1826", Torus { at: Vec3 { x: -5.7, y: -6.2, z: -1.9 }, major: 10.0, minor: 2.0, tilt: Vec3 { x: 0.0, y: 0.0, z: 1.0 } }, Torus { at: Vec3 { x: -5.7, y: 7.8, z: -3.9 }, major: 10.0, minor: 3.0, tilt: Vec3 { x: 0.0, y: 0.0, z: 1.0 } }, Some((false, false))),
        // Intersect: mesh not watertight
        ("splines 0xa001 3377", Blob { at: Vec3 { x: -5.876289124683433, y: -3.887969332814555, z: 1.2127175508482937 }, s: 1.105605164271815, h: 12.39075505390891, k: 0 }, Blob { at: Vec3 { x: -0.7804380049560393, y: 1.1265095767017401, z: -2.8343554295000972 }, s: 0.980337706036824, h: 4.058564937473536, k: 0 }, None),
        // Union: mesh not watertight
        ("splines 0xa001 4840", Torus { at: Vec3 { x: -7.7, y: 3.8, z: 4.1 }, major: 10.0, minor: 2.0, tilt: Vec3 { x: 0.0, y: 0.0, z: 1.0 } }, Torus { at: Vec3 { x: -5.7, y: 7.8, z: 2.1 }, major: 8.0, minor: 2.0, tilt: Vec3 { x: 0.0, y: 0.0, z: 1.0 } }, Some((true, true))),
        // Union: mesh not watertight
        ("splines 0xa001 5528", Blob { at: Vec3 { x: 4.892483172168777, y: 3.777533053429492, z: 3.394235324881085 }, s: 0.7550169331012515, h: 8.198107480614052, k: 1 }, Blob { at: Vec3 { x: 4.850447748235169, y: 4.809560199421714, z: -0.7774578813141844 }, s: 0.631055933374282, h: 12.4323434189316, k: 1 }, None),
        // Union: mesh not watertight
        ("splines 0xa001 991", Blob { at: Vec3 { x: -1.9285900695383553, y: 1.223795390923983, z: 0.6359153813012748 }, s: 0.8398369024421432, h: 8.011716622943682, k: 0 }, Blob { at: Vec3 { x: 2.3031199207182365, y: 3.270001780597992, z: -3.5342708505774896 }, s: 1.473207950037882, h: 12.16841277568611, k: 0 }, None),
        // Union: mesh not watertight
        ("splines 0xa002 3006", Blob { at: Vec3 { x: -2.1923208186004186, y: 2.8697086834047916, z: -3.080217873138647 }, s: 1.5265129789467031, h: 16.278079551710647, k: 0 }, Blob { at: Vec3 { x: 1.0096132123386212, y: 5.02251075171748, z: -2.866973895444235 }, s: 0.6825925234821858, h: 16.16869419940783, k: 0 }, None),
        // Subtract: mesh not watertight
        ("round 0x7e57 487", Ball { at: Vec3 { x: -1.7, y: -4.2, z: 0.1 }, r: 4.5 }, Torus { at: Vec3 { x: 2.3, y: 3.8, z: -3.9 }, major: 8.0, minor: 3.0, tilt: Vec3 { x: 0.0, y: 0.0, z: 1.0 } }, None),
        // FAIL Subtract: could not rebuild face b.side(-x): edges cross without a shared vertex (three-surface tangency: the cylinder's top line lies in the loft's top plane and touches its top circle)
        ("loft 0xd00d1 560", Lying { at: Vec3 { x: 0.0, y: -2.5, z: 2.5 }, r: 7.5, l: 30.0, along_y: true }, Loft { at: Vec3 { x: 10.0, y: -10.0, z: 0.0 }, h: 10.0, outlines: [(0, 30.0, 15.0), (2, 20.0, 20.0), (1, 5.0, 15.0)], n: 2, smooth: false }, None),
        // Union: could not rebuild face a.tube: edges cross without a shared vertex near Vec3 { x: 0.30023759209831274, 
        ("splines 0xa001 2843", Torus { at: Vec3 { x: 8.3, y: 7.8, z: 0.1 }, major: 6.0, minor: 2.0, tilt: Vec3 { x: 0.0, y: 0.0, z: 1.0 } }, Torus { at: Vec3 { x: 6.3, y: 7.8, z: -1.9 }, major: 6.0, minor: 2.0, tilt: Vec3 { x: 0.0, y: 0.0, z: 1.0 } }, Some((false, false))),
        // Fixed by keeping a section piece only where it lies on both its faces (split at a vertex another face pair found):
        // Union: could not rebuild face b.top: edges cross without a shared vertex near Vec3 { x: 1.0454160550767067, y:
        ("splines 0xa001 609", Blob { at: Vec3 { x: -4.115280012559322, y: -0.391389246216697, z: 2.756740157440226 }, s: 1.112668665729849, h: 16.57018995598642, k: 2 }, Blob { at: Vec3 { x: -4.795233348247569, y: -4.313413273696231, z: 0.9140378673665861 }, s: 1.5587508750922139, h: 16.378978737540766, k: 0 }, None),
        // Union: could not rebuild face a.bottom: edges cross without a shared vertex near Vec3 { x: -10.800256216580337
        ("splines 0xa002 2692", Blob { at: Vec3 { x: -1.2824825666386293, y: 0.20644845755818153, z: 1.2209441221795867 }, s: 1.1000040392577426, h: 4.411399985941105, k: 2 }, Blob { at: Vec3 { x: -4.5043473386987625, y: -0.01567380909408911, z: -2.5837648972043423 }, s: 0.7540883845531645, h: 16.90395107567466, k: 0 }, None),
        // Union: could not rebuild face b.bottom: edges cross without a shared vertex near Vec3 { x: 7.1922203024772715,
        ("splines 0xa002 276", Blob { at: Vec3 { x: 1.8485291180671393, y: -3.0575745119968003, z: -3.1666845369695666 }, s: 0.9324899302288667, h: 8.632199182319, k: 2 }, Blob { at: Vec3 { x: 0.19697480395072553, y: -5.7863970299808685, z: 0.24595947186692602 }, s: 1.226713714891557, h: 16.05879445593293, k: 0 }, None),
        // Union: could not rebuild face b.top: edges cross without a shared vertex near Vec3 { x: -5.569544476527894, y:
        ("splines 0xa002 526", Blob { at: Vec3 { x: 1.8833557150551412, y: -2.720735474670202, z: 2.5947932376415173 }, s: 1.4903411375362923, h: 16.46701234269854, k: 0 }, Blob { at: Vec3 { x: -2.0441566367923794, y: 2.281009195408007, z: 1.1779011572226192 }, s: 0.7958053782346118, h: 12.110782829490779, k: 2 }, None),
        // Union: could not rebuild face b.top: edges cross without a shared vertex near Vec3 { x: -6.066660804536856, y:
        ("splines 0x7e57 308", Blob { at: Vec3 { x: -3.6058703203032683, y: 3.0034014521168064, z: 3.9751537050787364 }, s: 0.7945270358356485, h: 12.85143070488649, k: 0 }, Blob { at: Vec3 { x: -0.07359144165749854, y: 2.438278576239334, z: -2.083548833937658 }, s: 1.3703291438274552, h: 8.086443210604271, k: 2 }, None),
        // FAIL Union: could not rebuild face b.bottom: edges cross without a shared vertex near Vec3 { x: 7.858207839224673, 
        ("splines 0xc203 290", Blob { at: Vec3 { x: 5.3492843288167755, y: 1.6931353032453575, z: 1.5159442071413372 }, s: 0.7449269806746578, h: 12.619066351539946, k: 2 }, Blob { at: Vec3 { x: 4.179521088950027, y: 2.5530974596146976, z: 2.1074986882699447 }, s: 1.0332490802897056, h: 8.31970186273285, k: 2 }, None),
        // FAIL Union: could not rebuild face b.bottom: edges cross without a shared vertex near Vec3 { x: -6.978432852523649,
        ("splines 0xc203 893", Blob { at: Vec3 { x: -0.8011049492313749, y: 1.3478761378176394, z: -1.338098267318668 }, s: 0.8522070302508542, h: 12.573160796486407, k: 0 }, Blob { at: Vec3 { x: -1.1446570656175137, y: 4.095434950192853, z: 3.799735340037313 }, s: 1.1431030000605849, h: 4.227298025954047, k: 1 }, None),
        // Fixed by giving result edges the tolerance their projected pcurves need:
        // Union: boolean produced an invalid body: edge 16 strays 1.74e-5 mm from face a.side(+y) (pcurve and 3D curve d
        ("loftloft 0xa002 3680", Loft { at: Vec3 { x: 5.160896216275588, y: 7.9614929681031334, z: -1.1140963243913968 }, h: 15.0, outlines: [(0, 10.0, 5.0), (0, 20.0, 5.0), (2, 20.0, 25.0)], n: 3, smooth: true }, Loft { at: Vec3 { x: 10.59571604671008, y: 10.289188483527228, z: 4.385366840183593 }, h: 15.0, outlines: [(2, 20.0, 30.0), (2, 20.0, 15.0), (0, 10.0, 15.0)], n: 3, smooth: false }, None),
        // From unseen runs (--ops 18000, seeds 0x71a5 and 0x71a6), fixed by keeping a section piece only on both its faces:
        // Union: could not rebuild face a.top: edges cross without a shared vertex near Vec3 { x: -10.334159071872332, y
        ("splines 0x71a5 306", Blob { at: Vec3 { x: 1.1495887895409584, y: 2.2832110488379698, z: -0.8191394541757058 }, s: 1.3656608519922377, h: 8.97178303620691, k: 2 }, Blob { at: Vec3 { x: -2.486787175588813, y: 1.0407991126261305, z: 3.90762127411168 }, s: 1.0101574253510086, h: 16.064790726489786, k: 0 }, None),
        // Union: could not rebuild face b.top: edges cross without a shared vertex near Vec3 { x: -3.2735789370988533, y
        ("splines 0x71a6 85", Blob { at: Vec3 { x: -2.3377483356981217, y: 5.810688624660759, z: 3.704268458620599 }, s: 0.7810208613301061, h: 16.68168314771012, k: 0 }, Blob { at: Vec3 { x: 5.3662986655082285, y: 5.557411778833805, z: 3.4908299365785807 }, s: 1.54100775277829, h: 4.237749068133256, k: 2 }, None),
        // From unseen-seed runs (0x7a17e001, 0x9e2c1221, 0x51de2212), fixed by keeping a section piece
        // only where it lies on both its faces (local tolerances):
        // Union: could not rebuild face a.bottom: edges cross without a shared vertex near Vec3 { x: 5.396641547180455, 
        ("splines 0x7a17e001 169", Blob { at: Vec3 { x: 5.431248245896713, y: 2.977193887571115, z: 3.920455083026841 }, s: 1.5724737739866685, h: 16.50195251500865, k: 0 }, Blob { at: Vec3 { x: 3.6787005262932713, y: -1.9295624343600712, z: 2.8580830070215253 }, s: 1.5201346139071148, h: 12.907798262043261, k: 2 }, None),
        // Union: could not rebuild face a.bottom: edges cross without a shared vertex near Vec3 { x: -4.292168239789974,
        ("splines 0x7a17e001 516", Blob { at: Vec3 { x: 3.0246600768249152, y: 1.6421531038564732, z: -0.6521196681131185 }, s: 0.8859068968774721, h: 4.4909941798646695, k: 2 }, Blob { at: Vec3 { x: 2.6235418215493134, y: 0.531034973867782, z: -1.6466073244597457 }, s: 0.8761263749819552, h: 8.23741067264249, k: 0 }, None),
        // Union: could not rebuild face a.bottom: edges cross without a shared vertex near Vec3 { x: 0.00672450102943375
        ("splines 0x9e2c1221 300", Blob { at: Vec3 { x: -2.724289771513264, y: -2.99878707330627, z: 0.17103811271896152 }, s: 1.2088596947305055, h: 4.541308856799772, k: 0 }, Blob { at: Vec3 { x: -1.012331873686322, y: -2.354223356273336, z: -0.4221500800474214 }, s: 1.2390844081205303, h: 12.358580764550883, k: 2 }, None),
        // Union: could not rebuild face a.bottom: edges cross without a shared vertex near Vec3 { x: 6.638820822245203, 
        ("splines 0x51de2212 213", Blob { at: Vec3 { x: 1.2094947507511833, y: 1.8276513675796018, z: 2.6045896312429964 }, s: 1.287910557129369, h: 8.915082464017605, k: 2 }, Blob { at: Vec3 { x: 2.5551835183342373, y: 3.193278520465327, z: -0.5383769943294459 }, s: 0.8381756081695435, h: 16.781614209147513, k: 0 }, None),
        // From an unseen-seed run (0x7a17e001), fixed by probing each sub-face where it has the most
        // room and classifying by patch (classify_slivers.rs):
        // Union: boolean produced an invalid body: edge 21 is used by 1 coedges (a closed solid needs 2); edge 45 is use
        ("loftloft 0x7a17e001 135", Loft { at: Vec3 { x: -6.526817584768379, y: -8.768278271426171, z: -0.32948309164202627 }, h: 5.0, outlines: [(0, 5.0, 10.0), (0, 15.0, 20.0), (0, 30.0, 10.0)], n: 3, smooth: true }, Loft { at: Vec3 { x: -10.349111083301167, y: -13.313144125630012, z: -3.0060528999716793 }, h: 10.0, outlines: [(1, 5.0, 10.0), (1, 25.0, 30.0), (2, 15.0, 15.0)], n: 2, smooth: false }, None),
        // Known failures until the nearest-point search on splines looked at every part of the
        // surface that could be nearest, and meshes were made finer where a face's edges crossed:
        // Union: mesh not watertight
        ("loftloft 0xa001 3663", Loft { at: Vec3 { x: 3.2542545281305637, y: 1.8985435167994442, z: 0.02879212729129277 }, h: 5.0, outlines: [(1, 30.0, 30.0), (1, 15.0, 15.0), (2, 25.0, 5.0)], n: 3, smooth: true }, Loft { at: Vec3 { x: 9.473392748460032, y: 1.1956192247349957, z: 2.8155528729217667 }, h: 15.0, outlines: [(2, 5.0, 30.0), (0, 25.0, 25.0), (0, 30.0, 25.0)], n: 3, smooth: false }, None),
        // Union: mesh not watertight
        ("loftloft 0xa001 676", Loft { at: Vec3 { x: -10.0, y: 5.0, z: -5.0 }, h: 10.0, outlines: [(2, 20.0, 5.0), (1, 5.0, 10.0), (1, 15.0, 5.0)], n: 2, smooth: false }, Loft { at: Vec3 { x: -6.783822205849225, y: 3.730275462755821, z: -4.309884729298705 }, h: 10.0, outlines: [(0, 20.0, 30.0), (0, 5.0, 30.0), (1, 30.0, 10.0)], n: 3, smooth: false }, None),
        // Union: mesh not watertight
        ("loftloft 0xa002 1204", Loft { at: Vec3 { x: -6.669373199826126, y: -10.510860097831802, z: 15.862057251403964 }, h: 5.0, outlines: [(0, 5.0, 20.0), (0, 30.0, 10.0), (0, 10.0, 25.0)], n: 2, smooth: false }, Loft { at: Vec3 { x: -0.7565454638075977, y: -5.733907898599462, z: 18.69622231691224 }, h: 15.0, outlines: [(2, 25.0, 20.0), (2, 5.0, 30.0), (0, 5.0, 20.0)], n: 3, smooth: true }, None),
        // Union: mesh not watertight
        ("near 0xa002 24", Ball { at: Vec3 { x: -2.5, y: 2.5, z: 0.0 }, r: 5.0 }, Ball { at: Vec3 { x: 1.1815665485379063, y: 8.809140432344615, z: -3.262001648335129 }, r: 3.0 }, None),
        // Union: mesh not watertight
        ("round 0xa001 1254", Ball { at: Vec3 { x: 2.3, y: -2.2, z: 4.1 }, r: 3.0 }, Rounded { at: Vec3 { x: 7.5, y: 10.0, z: -2.5 }, w: 25.0, d: 20.0, h: 5.0, r: 5.0 }, None),
        // Union: mesh not watertight
        ("round 0xa001 1465", Ball { at: Vec3 { x: -1.7, y: -6.2, z: -3.9 }, r: 6.0 }, Rounded { at: Vec3 { x: 7.5, y: 7.5, z: -2.5 }, w: 10.0, d: 30.0, h: 20.0, r: 5.0 }, None),
        // FAIL Subtract: mesh not watertight
        ("loftloft 0xc201 429", Loft { at: Vec3 { x: 6.163087001822416, y: 2.839221281933726, z: -4.182839353660021 }, h: 5.0, outlines: [(0, 20.0, 10.0), (2, 10.0, 15.0), (2, 30.0, 15.0)], n: 3, smooth: false }, Loft { at: Vec3 { x: 4.767272947457314, y: 9.654232746870461, z: -8.183047588055963 }, h: 15.0, outlines: [(1, 15.0, 10.0), (0, 20.0, 10.0), (1, 10.0, 30.0)], n: 2, smooth: false }, None),
        // FAIL Intersect: mesh not watertight
        ("loftloft 0xc202 1787", Loft { at: Vec3 { x: 6.855495307096871, y: -9.294473504896915, z: 3.9831878792858393 }, h: 5.0, outlines: [(1, 30.0, 30.0), (1, 25.0, 5.0), (0, 5.0, 10.0)], n: 2, smooth: false }, Loft { at: Vec3 { x: 1.722610840653151, y: -3.293512635125044, z: 2.921619497336366 }, h: 5.0, outlines: [(0, 25.0, 15.0), (2, 30.0, 25.0), (2, 5.0, 10.0)], n: 2, smooth: false }, None),
        // FAIL Union: mesh not watertight
        ("loftloft 0xc203 813", Loft { at: Vec3 { x: 9.412448841579995, y: -6.197516125443176, z: 0.4217995865211024 }, h: 5.0, outlines: [(0, 20.0, 15.0), (0, 10.0, 15.0), (0, 30.0, 15.0)], n: 2, smooth: false }, Loft { at: Vec3 { x: 14.15070345889499, y: -6.445185911595781, z: 3.799800331859404 }, h: 10.0, outlines: [(2, 15.0, 5.0), (1, 25.0, 20.0), (0, 20.0, 20.0)], n: 2, smooth: false }, None),
        // FAIL Union: mesh not watertight
        ("loftloft 0xc203 1142", Loft { at: Vec3 { x: 3.8528666398033207, y: 2.9092517241976315, z: 20.458606198425663 }, h: 15.0, outlines: [(1, 10.0, 30.0), (2, 20.0, 10.0), (2, 15.0, 10.0)], n: 3, smooth: true }, Loft { at: Vec3 { x: 9.034473751804367, y: 4.476407429169978, z: 19.399469087410417 }, h: 15.0, outlines: [(0, 20.0, 30.0), (2, 5.0, 15.0), (0, 25.0, 10.0)], n: 3, smooth: false }, None),
        // Intersect: mesh not watertight
        ("near 0x71a5 819", Ball { at: Vec3 { x: -5.0, y: 2.5, z: 0.0 }, r: 6.5 }, Ball { at: Vec3 { x: -6.705781217102063, y: 5.430296264628312, z: -0.8681562306959265 }, r: 3.0 }, None),
        // Union: could not rebuild face b.side(+x): edge does not lie on its surface
        ("loftloft 0xa001 5349", Loft { at: Vec3 { x: 0.6313579428052289, y: -7.220565450770579, z: -4.8766879463521695 }, h: 10.0, outlines: [(1, 5.0, 10.0), (2, 10.0, 30.0), (2, 10.0, 30.0)], n: 3, smooth: true }, Loft { at: Vec3 { x: 3.1366742953366487, y: -1.83147944701584, z: 4.975472980598418 }, h: 5.0, outlines: [(1, 10.0, 5.0), (2, 30.0, 5.0), (0, 20.0, 30.0)], n: 3, smooth: true }, None),
        // Intersect: boolean produced an invalid body: edge 3 is used by 1 coedges (a closed solid needs 2); edge 6 is u
        ("loftloft 0xa002 3071", Loft { at: Vec3 { x: 7.5, y: -2.5, z: 20.0 }, h: 10.0, outlines: [(2, 20.0, 25.0), (2, 30.0, 25.0), (0, 10.0, 15.0)], n: 2, smooth: false }, Loft { at: Vec3 { x: 7.954185459354946, y: -3.186693790133247, z: 21.23215201629782 }, h: 5.0, outlines: [(0, 10.0, 30.0), (0, 30.0, 30.0), (0, 15.0, 5.0)], n: 3, smooth: true }, None),
        // Union: boolean produced an invalid body: edge 27 strays 2.16e0 mm from face b.side(+x) (pcurve and 3D curve di
        ("loftloft 0xa002 5214", Loft { at: Vec3 { x: -4.96025612505277, y: 4.636856449296417, z: 20.6655819352878 }, h: 15.0, outlines: [(1, 25.0, 5.0), (1, 10.0, 25.0), (0, 10.0, 5.0)], n: 2, smooth: false }, Loft { at: Vec3 { x: -7.260141326910229, y: 8.371599128787404, z: 24.01146032781261 }, h: 5.0, outlines: [(1, 20.0, 5.0), (0, 5.0, 30.0), (0, 30.0, 10.0)], n: 3, smooth: true }, None),
        // FAIL Union: could not rebuild face a.side(+x): edge does not lie on its surface
        ("loftloft 0xc201 96", Loft { at: Vec3 { x: -1.709782434652919, y: 1.0846598672535255, z: 18.76728942515141 }, h: 5.0, outlines: [(1, 5.0, 20.0), (0, 25.0, 15.0), (0, 20.0, 30.0)], n: 3, smooth: true }, Loft { at: Vec3 { x: -5.819478402643497, y: 5.448985096123137, z: 24.296071652867642 }, h: 10.0, outlines: [(0, 30.0, 15.0), (2, 30.0, 30.0), (2, 5.0, 15.0)], n: 2, smooth: false }, None),
        // FAIL Union: could not rebuild face a.side(-y): edge does not lie on its surface
        ("loftloft 0xc202 1139", Loft { at: Vec3 { x: 2.4892263496070184, y: -9.9852547370896, z: 5.78250641277886 }, h: 5.0, outlines: [(0, 30.0, 10.0), (1, 5.0, 25.0), (2, 5.0, 10.0)], n: 3, smooth: true }, Loft { at: Vec3 { x: -5.06449267930539, y: -9.758368859872277, z: -3.944818166952474 }, h: 5.0, outlines: [(0, 10.0, 15.0), (0, 30.0, 25.0), (0, 5.0, 30.0)], n: 3, smooth: false }, None),
        // FAIL Union: could not rebuild face b.side(+x): edge does not lie on its surface
        ("loftloft 0xc203 575", Loft { at: Vec3 { x: 10.0, y: -5.0, z: 15.0 }, h: 5.0, outlines: [(2, 20.0, 20.0), (0, 10.0, 15.0), (1, 25.0, 5.0)], n: 2, smooth: false }, Loft { at: Vec3 { x: 8.16189582312526, y: -7.747748417449424, z: 14.677213351595103 }, h: 5.0, outlines: [(0, 10.0, 30.0), (0, 20.0, 5.0), (2, 5.0, 15.0)], n: 3, smooth: true }, None),
        // FAIL Intersect: boolean produced an invalid body: edge 9 is used by 1 coedges (a closed solid needs 2); edge 10 is 
        ("loft 0xc203 701", Slot { at: Vec3 { x: -5.0, y: 2.5, z: -5.0 }, l: 15.0, w: 5.0, h: 20.0 }, Loft { at: Vec3 { x: 2.5, y: 0.0, z: 10.0 }, h: 10.0, outlines: [(1, 25.0, 15.0), (0, 20.0, 5.0), (0, 20.0, 10.0)], n: 2, smooth: false }, None),
        // Union: boolean produced an invalid body: edge 14 strays 1.69e0 mm from face b.side(+y) (pcurve and 3D curve di
        ("loftloft 0x71a5 79", Loft { at: Vec3 { x: 0.0, y: -5.0, z: 0.0 }, h: 15.0, outlines: [(2, 30.0, 30.0), (0, 30.0, 25.0), (0, 15.0, 30.0)], n: 2, smooth: false }, Loft { at: Vec3 { x: 2.640254073655248, y: -6.9636038832961695, z: 2.6313241993132532 }, h: 5.0, outlines: [(0, 5.0, 5.0), (0, 30.0, 25.0), (0, 20.0, 10.0)], n: 3, smooth: true }, None),
    ];
    let wrong = run_recorded(&cases, Expect::Succeed, &on_this_platform(FIXED_RECORDS, AARCH64_FIXED));
    assert!(wrong.is_empty(), "{} of {} not as recorded:\n{}", wrong.len(), cases.len(), wrong.join("\n"));
}

/// Known defects, still failing (the comment is the failure in the nightly run): mostly lofts and loft
/// pairs whose meshes are not watertight, and intersections of rounds and splines with
/// edges used by one face.
#[test]
fn nightly_known_failures() {
    let cases: Vec<NightlyCase> = vec![
        // Intersect: mesh not watertight
        ("loft 0xa002 2538", Cyl { at: Vec3 { x: -10.0, y: 2.5, z: -2.5 }, r: 7.5, h: 20.0 }, Loft { at: Vec3 { x: -10.0, y: -7.5, z: 15.0 }, h: 10.0, outlines: [(1, 15.0, 30.0), (1, 15.0, 5.0), (1, 30.0, 25.0)], n: 2, smooth: false }, None),
        // From a verifying run, --ops 9000 --seed 0x7e57.
        // Intersect: boolean produced an invalid body: edge 0 is used by 1 coedges (a closed solid needs 2); edge 1 is u
        ("splines 0x7e57 55", Torus { at: Vec3 { x: -1.7, y: -8.2, z: 2.1 }, major: 8.0, minor: 1.5, tilt: Vec3 { x: 0.0, y: 0.0, z: 1.0 } }, Torus { at: Vec3 { x: 2.3, y: -8.2, z: 0.1 }, major: 8.0, minor: 2.0, tilt: Vec3 { x: 0.0, y: 0.0, z: 1.0 } }, Some((true, false))),
        // Union: mesh not watertight
        ("loft 0xa001 1657", Rounded { at: Vec3 { x: 5.0, y: 10.0, z: -5.0 }, w: 30.0, d: 20.0, h: 20.0, r: 2.5 }, Loft { at: Vec3 { x: -5.0, y: 5.0, z: 10.0 }, h: 15.0, outlines: [(1, 20.0, 15.0), (1, 10.0, 15.0), (0, 25.0, 20.0)], n: 2, smooth: false }, None),
        // Union: mesh not watertight
        ("loft 0xa001 2097", Rounded { at: Vec3 { x: 0.0, y: 7.5, z: 2.5 }, w: 20.0, d: 20.0, h: 20.0, r: 2.5 }, Loft { at: Vec3 { x: 10.0, y: -2.5, z: 10.0 }, h: 15.0, outlines: [(1, 25.0, 15.0), (1, 25.0, 10.0), (2, 10.0, 20.0)], n: 2, smooth: false }, None),
        // Intersect: boolean produced an invalid body: edge 2 is used by 1 coedges (a closed solid needs 2); edge 3 is u
        ("loft 0xa001 3000", Rounded { at: Vec3 { x: 5.0, y: 2.5, z: -2.5 }, w: 10.0, d: 25.0, h: 20.0, r: 5.0 }, Loft { at: Vec3 { x: 5.0, y: -7.5, z: 10.0 }, h: 5.0, outlines: [(2, 5.0, 20.0), (0, 10.0, 5.0), (1, 10.0, 10.0)], n: 2, smooth: false }, None),
        // Intersect: boolean produced an invalid body: edge 6 is used by 1 coedges (a closed solid needs 2); edge 7 is u
        ("loft 0xa001 4192", Slot { at: Vec3 { x: 0.0, y: -5.0, z: 2.5 }, l: 20.0, w: 5.0, h: 20.0 }, Loft { at: Vec3 { x: -10.0, y: 10.0, z: 5.0 }, h: 15.0, outlines: [(2, 30.0, 15.0), (0, 25.0, 25.0), (2, 25.0, 25.0)], n: 2, smooth: false }, None),
        // Intersect: boolean produced an invalid body: edge 8 is used by 1 coedges (a closed solid needs 2); edge 9 is u
        ("loft 0xa002 1178", Lying { at: Vec3 { x: -5.0, y: -2.5, z: 5.0 }, r: 7.5, l: 20.0, along_y: false }, Loft { at: Vec3 { x: -7.5, y: 5.0, z: -5.0 }, h: 15.0, outlines: [(2, 30.0, 20.0), (1, 10.0, 30.0), (0, 20.0, 5.0)], n: 2, smooth: false }, None),
        // Intersect: boolean produced an invalid body: edge 2 is used by 1 coedges (a closed solid needs 2); edge 4 is u
        ("loft 0xa002 3868", Lying { at: Vec3 { x: -2.5, y: 2.5, z: 10.0 }, r: 2.5, l: 30.0, along_y: false }, Loft { at: Vec3 { x: 2.5, y: -5.0, z: 10.0 }, h: 15.0, outlines: [(0, 15.0, 20.0), (2, 20.0, 5.0), (1, 30.0, 20.0)], n: 2, smooth: false }, None),
        // Intersect: mesh not watertight
        ("loftloft 0xa001 2161", Loft { at: Vec3 { x: -0.44364002291298754, y: -3.673326252679029, z: -3.710111757908293 }, h: 10.0, outlines: [(2, 20.0, 10.0), (2, 20.0, 10.0), (0, 30.0, 30.0)], n: 3, smooth: false }, Loft { at: Vec3 { x: -2.1071439589180656, y: -4.227276255122895, z: -1.8524527178982062 }, h: 15.0, outlines: [(1, 20.0, 25.0), (1, 20.0, 30.0), (1, 10.0, 5.0)], n: 2, smooth: false }, None),
        // Intersect: boolean produced an invalid body: edge 3 is used by 1 coedges (a closed solid needs 2); edge 5 is u
        ("loftloft 0xa001 2468", Loft { at: Vec3 { x: -6.439509052981027, y: -6.558588145071583, z: 13.715735744252346 }, h: 10.0, outlines: [(2, 5.0, 10.0), (2, 25.0, 20.0), (1, 30.0, 5.0)], n: 2, smooth: false }, Loft { at: Vec3 { x: -1.2056804764096984, y: -2.892957728949633, z: 9.856617635884904 }, h: 10.0, outlines: [(2, 30.0, 10.0), (2, 10.0, 5.0), (2, 5.0, 5.0)], n: 2, smooth: false }, None),
        // Intersect: boolean produced an invalid body: edge 8 is used by 1 coedges (a closed solid needs 2); edge 19 is 
        ("loftloft 0xa001 3866", Loft { at: Vec3 { x: 11.089417237620863, y: -1.6676915527822322, z: 4.968727926560804 }, h: 10.0, outlines: [(1, 20.0, 25.0), (0, 30.0, 30.0), (0, 25.0, 10.0)], n: 2, smooth: false }, Loft { at: Vec3 { x: 14.251696579829263, y: 5.447447183090835, z: 4.424380089158452 }, h: 5.0, outlines: [(0, 15.0, 10.0), (1, 25.0, 15.0), (2, 30.0, 20.0)], n: 3, smooth: true }, None),
        // Union: could not rebuild face b.side(+y): edge does not lie on its surface
        ("loftloft 0xa001 409", Loft { at: Vec3 { x: 10.0, y: -7.5, z: 10.0 }, h: 10.0, outlines: [(0, 10.0, 5.0), (1, 30.0, 30.0), (1, 20.0, 5.0)], n: 2, smooth: false }, Loft { at: Vec3 { x: 9.242710773528453, y: -1.2041394769779874, z: 7.214130243960595 }, h: 5.0, outlines: [(1, 5.0, 5.0), (0, 10.0, 20.0), (0, 30.0, 15.0)], n: 3, smooth: true }, None),
        // Intersect: boolean produced an invalid body: edge 8 is used by 1 coedges (a closed solid needs 2); edge 9 is u
        ("loftloft 0xa001 4622", Loft { at: Vec3 { x: 6.0011984122601, y: -4.7305853814712036, z: 0.7594132964049198 }, h: 10.0, outlines: [(0, 25.0, 20.0), (0, 25.0, 30.0), (0, 10.0, 20.0)], n: 2, smooth: false }, Loft { at: Vec3 { x: 8.453035053969757, y: -7.51851706666204, z: 0.48922748239920577 }, h: 10.0, outlines: [(2, 20.0, 5.0), (0, 10.0, 5.0), (0, 10.0, 25.0)], n: 3, smooth: true }, None),
        // Intersect: boolean produced an invalid body: edge 14 is used by 1 coedges (a closed solid needs 2); edge 23 is
        ("loftloft 0xa001 4632", Loft { at: Vec3 { x: -0.9909510585521053, y: 7.436520003302691, z: -6.1964367079726275 }, h: 10.0, outlines: [(2, 25.0, 25.0), (1, 15.0, 10.0), (2, 30.0, 25.0)], n: 3, smooth: false }, Loft { at: Vec3 { x: 4.120171845248184, y: 11.96903546780205, z: -3.867783841596668 }, h: 5.0, outlines: [(1, 10.0, 25.0), (2, 25.0, 10.0), (0, 5.0, 20.0)], n: 3, smooth: true }, None),
        // Union: mesh not watertight
        ("loftloft 0xa001 5275", Loft { at: Vec3 { x: -2.5, y: -2.5, z: 5.0 }, h: 10.0, outlines: [(0, 25.0, 25.0), (2, 30.0, 30.0), (0, 15.0, 25.0)], n: 2, smooth: false }, Loft { at: Vec3 { x: -6.834352368052032, y: 3.9056014695262746, z: 1.5461872967759827 }, h: 15.0, outlines: [(1, 25.0, 30.0), (1, 25.0, 25.0), (0, 20.0, 20.0)], n: 2, smooth: false }, None),
        // Intersect: mesh not watertight
        ("loftloft 0xa002 1758", Loft { at: Vec3 { x: -6.116965355957388, y: 0.5771672152151284, z: 0.42374832679572205 }, h: 10.0, outlines: [(1, 30.0, 25.0), (0, 30.0, 15.0), (2, 25.0, 15.0)], n: 3, smooth: true }, Loft { at: Vec3 { x: -8.679182969591844, y: 1.3202006859939404, z: -3.5077339977333466 }, h: 15.0, outlines: [(1, 25.0, 25.0), (1, 10.0, 25.0), (1, 15.0, 10.0)], n: 2, smooth: false }, None),
        // Union: mesh not watertight
        ("loftloft 0xa002 3386", Loft { at: Vec3 { x: 2.5, y: 5.0, z: 5.0 }, h: 10.0, outlines: [(1, 10.0, 30.0), (2, 30.0, 30.0), (0, 25.0, 20.0)], n: 2, smooth: false }, Loft { at: Vec3 { x: 2.25551402301161, y: 6.753140453925705, z: -0.00398853844778535 }, h: 10.0, outlines: [(0, 25.0, 10.0), (1, 10.0, 30.0), (2, 5.0, 10.0)], n: 3, smooth: false }, None),
        // Subtract: boolean produced an invalid body: edge 15 is used by 1 coedges (a closed solid needs 2); edge 21 is 
        ("loftloft 0xa002 3400", Loft { at: Vec3 { x: 8.431612091642117, y: 3.4605742270212314, z: -0.5229898994189601 }, h: 15.0, outlines: [(2, 15.0, 15.0), (1, 30.0, 20.0), (0, 10.0, 30.0)], n: 2, smooth: false }, Loft { at: Vec3 { x: 7.646275935022482, y: 5.902595140957345, z: 0.30824617447176417 }, h: 10.0, outlines: [(0, 30.0, 30.0), (2, 30.0, 15.0), (1, 10.0, 10.0)], n: 3, smooth: true }, None),
        // Intersect: boolean produced an invalid body: edge 4 is used by 1 coedges (a closed solid needs 2); edge 8 is u
        ("loftloft 0xa002 3798", Loft { at: Vec3 { x: -9.060118950081973, y: -2.4146810510129653, z: 20.717872454201707 }, h: 15.0, outlines: [(0, 30.0, 10.0), (1, 5.0, 10.0), (2, 5.0, 5.0)], n: 2, smooth: false }, Loft { at: Vec3 { x: 11.117196743582712, y: -7.3942752852781215, z: 18.957451749126193 }, h: 5.0, outlines: [(0, 25.0, 10.0), (2, 25.0, 5.0), (2, 30.0, 5.0)], n: 3, smooth: false }, None),
        // Union: could not rebuild face b.side(-y): edge does not lie on its surface
        ("loftloft 0xa002 4413", Loft { at: Vec3 { x: 7.399004220284288, y: 0.4026265578960153, z: 20.57895152580417 }, h: 10.0, outlines: [(1, 5.0, 15.0), (0, 15.0, 15.0), (1, 10.0, 15.0)], n: 3, smooth: true }, Loft { at: Vec3 { x: 3.5910182662041734, y: -1.0076155516416616, z: 20.85785685697231 }, h: 5.0, outlines: [(0, 30.0, 20.0), (0, 10.0, 25.0), (2, 5.0, 20.0)], n: 3, smooth: true }, None),
        // Union: boolean produced an invalid body: edge 3 is used by 1 coedges (a closed solid needs 2); edge 12 is used
        ("loftloft 0xa002 486", Loft { at: Vec3 { x: -5.0, y: -2.5, z: 5.0 }, h: 10.0, outlines: [(1, 5.0, 5.0), (1, 30.0, 15.0), (0, 10.0, 30.0)], n: 2, smooth: false }, Loft { at: Vec3 { x: -12.254141708892073, y: -5.0472615115622474, z: 2.4329399188307126 }, h: 15.0, outlines: [(1, 5.0, 15.0), (2, 20.0, 20.0), (2, 30.0, 5.0)], n: 3, smooth: false }, None),
        // Intersect: boolean produced an invalid body: edge 2 is used by 1 coedges (a closed solid needs 2); edge 3 is u
        ("loftloft 0xa002 4944", Loft { at: Vec3 { x: 2.5, y: -2.5, z: 10.0 }, h: 10.0, outlines: [(2, 5.0, 15.0), (0, 30.0, 10.0), (0, 15.0, 10.0)], n: 2, smooth: false }, Loft { at: Vec3 { x: 6.993769167508907, y: 11.287337356858428, z: 11.075858013544293 }, h: 10.0, outlines: [(2, 30.0, 30.0), (2, 25.0, 15.0), (2, 10.0, 5.0)], n: 2, smooth: false }, None),
        // Union: mesh not watertight
        ("loftloft 0xa002 5396", Loft { at: Vec3 { x: 4.95302476366885, y: -4.489947349062918, z: 4.152412967463742 }, h: 10.0, outlines: [(0, 25.0, 10.0), (1, 15.0, 20.0), (0, 30.0, 15.0)], n: 3, smooth: false }, Loft { at: Vec3 { x: 12.905127360199712, y: -1.84330273614394, z: 9.224771419065831 }, h: 10.0, outlines: [(0, 25.0, 5.0), (2, 5.0, 5.0), (0, 20.0, 25.0)], n: 3, smooth: true }, None),
        // Intersect: boolean produced an invalid body: edge 4 is used by 1 coedges (a closed solid needs 2); edge 5 is u
        ("loftloft 0xa002 677", Loft { at: Vec3 { x: -10.0, y: 10.0, z: 5.0 }, h: 5.0, outlines: [(0, 15.0, 30.0), (2, 10.0, 20.0), (1, 15.0, 15.0)], n: 2, smooth: false }, Loft { at: Vec3 { x: -7.594830315938699, y: 13.913142042527626, z: 4.423640792282602 }, h: 15.0, outlines: [(1, 25.0, 10.0), (0, 30.0, 30.0), (1, 10.0, 30.0)], n: 3, smooth: true }, None),
        // Intersect: boolean produced an invalid body: edge 1 is used by 1 coedges (a closed solid needs 2); edge 2 is u
        ("loftloft 0xa002 938", Loft { at: Vec3 { x: 7.5, y: 5.0, z: 15.0 }, h: 10.0, outlines: [(2, 25.0, 25.0), (1, 5.0, 20.0), (1, 25.0, 5.0)], n: 2, smooth: false }, Loft { at: Vec3 { x: -0.3070907515314296, y: 1.6969367233556714, z: 9.612273484744774 }, h: 15.0, outlines: [(2, 5.0, 10.0), (1, 25.0, 25.0), (0, 20.0, 10.0)], n: 3, smooth: false }, None),
        // Intersect: boolean produced an invalid body: edge 0 is used by 1 coedges (a closed solid needs 2); edge 5 is u
        ("round 0xa001 1266", Torus { at: Vec3 { x: -7.7, y: -0.2, z: -3.9 }, major: 6.0, minor: 1.5, tilt: Vec3 { x: 0.406578556307363, y: -0.13552618543578768, z: 0.9035079029052513 } }, Lying { at: Vec3 { x: -2.5, y: -7.5, z: 0.0 }, r: 5.0, l: 20.0, along_y: false }, None),
        // Intersect: boolean produced an invalid body: edge 1 is used by 1 coedges (a closed solid needs 2); edge 2 is u
        ("round 0xa001 5135", Torus { at: Vec3 { x: 8.3, y: -6.2, z: 0.1 }, major: 6.0, minor: 2.0, tilt: Vec3 { x: -0.14221363894199318, y: 0.28442727788398636, z: 0.9480909262799545 } }, Cyl { at: Vec3 { x: 10.0, y: -2.5, z: 0.0 }, r: 2.5, h: 15.0 }, None),
        // Intersect: boolean produced an invalid body: edge 0 is used by 1 coedges (a closed solid needs 2); edge 4 is u
        ("round 0xa002 2047", Torus { at: Vec3 { x: 2.3, y: -6.2, z: -3.9 }, major: 8.0, minor: 3.0, tilt: Vec3 { x: -0.14834045293024462, y: 0.0, z: 0.9889363528682975 } }, Slot { at: Vec3 { x: -7.5, y: 0.0, z: -5.0 }, l: 20.0, w: 10.0, h: 5.0 }, None),
        // Intersect: boolean produced an invalid body: edge 0 is used by 1 coedges (a closed solid needs 2); edge 2 is u
        ("round 0xa002 3920", Torus { at: Vec3 { x: 4.3, y: -2.2, z: -1.9 }, major: 8.0, minor: 2.0, tilt: Vec3 { x: 0.2873478855663454, y: 0.0, z: 0.9578262852211513 } }, Lying { at: Vec3 { x: -7.5, y: 2.5, z: 5.0 }, r: 7.5, l: 10.0, along_y: true }, None),
        // Intersect: boolean produced an invalid body: edge 0 is used by 1 coedges (a closed solid needs 2); edge 1 is u
        ("round 0xa002 4759", Torus { at: Vec3 { x: -3.7, y: -2.2, z: -1.9 }, major: 8.0, minor: 2.0, tilt: Vec3 { x: 0.0, y: 0.0, z: 1.0 } }, Ball { at: Vec3 { x: -7.7, y: 3.8, z: 0.1 }, r: 4.5 }, None),
        // Intersect: boolean produced an invalid body: edge 1 is used by 1 coedges (a closed solid needs 2); edge 5 is u
        ("splines 0xa001 1516", Blob { at: Vec3 { x: -1.8513019527304255, y: 4.973750756063367, z: 1.3490232273891918 }, s: 1.5917932419792118, h: 12.954999131415487, k: 0 }, Blob { at: Vec3 { x: -1.9299252341301614, y: 3.9141639028762665, z: -1.2203564477346776 }, s: 1.4710956011981584, h: 16.51158917309722, k: 0 }, None),
        // Subtract: boolean produced an invalid body: edge 0 is used by 1 coedges (a closed solid needs 2); edge 1 is us
        ("splines 0xa001 1534", Blob { at: Vec3 { x: -5.257066518923066, y: -4.237719220545243, z: 3.3727990898990665 }, s: 1.5000831921887885, h: 4.511727393134489, k: 2 }, Blob { at: Vec3 { x: -1.4955691542298073, y: -1.5368003811184607, z: -0.9896398406807636 }, s: 1.0573667820045212, h: 8.402082377422934, k: 0 }, None),
        // Intersect: spline 135.611282703 vs analytic 135.613027851
        ("splines 0xa001 2222", Torus { at: Vec3 { x: 2.3, y: 3.8, z: 0.1 }, major: 6.0, minor: 2.0, tilt: Vec3 { x: -0.37964208654863796, y: 0.37964208654863796, z: 0.8436490812191956 } }, Cyl { at: Vec3 { x: 2.5, y: 2.5, z: -5.0 }, r: 5.0, h: 20.0 }, Some((false, false))),
        // Union: spline 1065.608606798 vs analytic 1065.634205586
        ("splines 0xa001 2573", Torus { at: Vec3 { x: -5.7, y: 1.8, z: 2.1 }, major: 10.0, minor: 1.5, tilt: Vec3 { x: 0.14673479641335554, y: 0.14673479641335554, z: 0.978231976089037 } }, Torus { at: Vec3 { x: 6.3, y: 3.8, z: -1.9 }, major: 8.0, minor: 2.0, tilt: Vec3 { x: 0.0, y: 0.0, z: 1.0 } }, Some((false, false))),
        // Intersect: boolean produced an invalid body: edge 0 is used by 1 coedges (a closed solid needs 2); edge 3 is u
        ("splines 0xa001 4079", Ball { at: Vec3 { x: 8.3, y: -0.2, z: 0.1 }, r: 6.0 }, Cyl { at: Vec3 { x: 5.0, y: -5.0, z: -5.0 }, r: 10.0, h: 5.0 }, Some((false, true))),
        // Intersect: boolean produced an invalid body: edge 1 is used by 1 coedges (a closed solid needs 2); edge 2 is u
        ("splines 0xa001 680", Blob { at: Vec3 { x: 3.71866078568034, y: -1.046685018864613, z: -3.0438066628324965 }, s: 0.8793977054493519, h: 8.041619929467446, k: 2 }, Blob { at: Vec3 { x: -1.5153303159906688, y: -3.554737280462165, z: 3.5603900752489777 }, s: 1.4407564304087592, h: 12.717477945685019, k: 2 }, None),
        // Union: mesh not watertight
        ("splines 0xa001 693", Blob { at: Vec3 { x: 5.0993876454236045, y: 5.707159566520254, z: 1.2559490049569382 }, s: 0.7140911182615612, h: 4.606494366636318, k: 1 }, Blob { at: Vec3 { x: 0.6176194303362124, y: 5.317962914664502, z: -2.893083681973595 }, s: 1.5081337840861164, h: 8.739680119161335, k: 1 }, None),
        // Intersect: boolean produced an invalid body: edge 0 is used by 1 coedges (a closed solid needs 2); edge 1 is u
        ("splines 0xa002 1064", Blob { at: Vec3 { x: 2.5297987399692055, y: -0.057507297256888634, z: -1.4441638875963143 }, s: 1.3726841909299794, h: 12.759434023043447, k: 2 }, Blob { at: Vec3 { x: -4.618617237077158, y: -1.796267864392318, z: -1.178991700223885 }, s: 1.2807435473000108, h: 8.1772741432117, k: 0 }, None),
        // Intersect: boolean produced an invalid body: edge 1 is used by 1 coedges (a closed solid needs 2); edge 2 is u
        ("splines 0xa002 1615", Blob { at: Vec3 { x: 1.169125276782295, y: 0.8391019039978422, z: -2.362008031145283 }, s: 1.1900786606719644, h: 8.767942476947345, k: 2 }, Blob { at: Vec3 { x: -5.198070298402831, y: -2.345407435510662, z: 2.8821953529016717 }, s: 1.347258443268844, h: 4.533072733356709, k: 0 }, None),
        // Union: mesh not watertight
        ("splines 0xa002 5438", Blob { at: Vec3 { x: 5.10334272436817, y: -2.1322962229394853, z: 3.731887684776498 }, s: 1.5817368949017145, h: 12.215567963743048, k: 0 }, Blob { at: Vec3 { x: 4.586346396767059, y: -4.22156137999, z: 3.5195040829858932 }, s: 1.4070004952715933, h: 12.436629021576543, k: 2 }, None),
        // Intersect: boolean produced an invalid body: edge 0 is used by 1 coedges (a closed solid needs 2); edge 3 is u
        ("splines 0xa002 675", Blob { at: Vec3 { x: -2.1880531008569504, y: -2.8333368431898713, z: 3.6059828586600515 }, s: 1.4835807927162166, h: 16.094724015198796, k: 0 }, Blob { at: Vec3 { x: 1.8958709943418883, y: 2.327688023790497, z: 3.800902236138815 }, s: 0.8488655086362136, h: 16.951188841908177, k: 2 }, None),
        // Union: mesh not watertight
        ("loftloft 0x7e57 281", Loft { at: Vec3 { x: 5.0, y: -5.0, z: 5.0 }, h: 5.0, outlines: [(1, 15.0, 30.0), (1, 15.0, 30.0), (0, 10.0, 15.0)], n: 2, smooth: false }, Loft { at: Vec3 { x: 7.034268935531493, y: -9.11743764684239, z: 3.325706228359202 }, h: 15.0, outlines: [(1, 10.0, 15.0), (1, 20.0, 15.0), (0, 15.0, 5.0)], n: 2, smooth: false }, None),
        // Union: boolean produced an invalid body: edge 3 is used by 1 coedges (a closed solid needs 2); edge 5 is used 
        ("round 0x7e57 396", Torus { at: Vec3 { x: 6.3, y: -8.2, z: -1.9 }, major: 8.0, minor: 3.0, tilt: Vec3 { x: 0.0, y: -0.14834045293024462, z: 0.9889363528682975 } }, Lying { at: Vec3 { x: -2.5, y: -5.0, z: 5.0 }, r: 5.0, l: 30.0, along_y: false }, None),
        // From a 100k-operation run, --ops 33400 at seeds 0xc201, 0xc202 and 0xc203.
        // FAIL Intersect: mesh not watertight
        ("loftloft 0xc201 356", Loft { at: Vec3 { x: -8.897179986028497, y: -0.5312771624199037, z: 0.5330460332339728 }, h: 15.0, outlines: [(1, 20.0, 10.0), (1, 20.0, 25.0), (1, 10.0, 5.0)], n: 2, smooth: false }, Loft { at: Vec3 { x: 4.952588777543265, y: 5.797768016013231, z: 14.211242797391803 }, h: 15.0, outlines: [(1, 10.0, 30.0), (1, 5.0, 10.0), (2, 10.0, 30.0)], n: 2, smooth: false }, None),
        // FAIL Intersect: boolean produced an invalid body: edge 12 is used by 1 coedges (a closed solid needs 2); edge 13 is
        ("round 0xc201 377", Torus { at: Vec3 { x: -1.7, y: 3.8, z: 0.1 }, major: 10.0, minor: 2.0, tilt: Vec3 { x: -0.406578556307363, y: -0.13552618543578768, z: 0.9035079029052513 } }, Block { at: Vec3 { x: -5.0, y: 7.5, z: 2.5 }, w: 25.0, d: 5.0, h: 15.0 }, None),
        // FAIL Union: mesh not watertight
        ("loft 0xc201 546", Block { at: Vec3 { x: -10.0, y: -10.0, z: 5.0 }, w: 25.0, d: 10.0, h: 10.0 }, Loft { at: Vec3 { x: -10.0, y: 2.5, z: 5.0 }, h: 15.0, outlines: [(1, 30.0, 30.0), (1, 15.0, 30.0), (0, 15.0, 20.0)], n: 2, smooth: false }, None),
        // FAIL Intersect: mesh not watertight
        ("loftloft 0xc201 584", Loft { at: Vec3 { x: -3.8680771493424997, y: -9.367855488368981, z: 9.602655429329793 }, h: 10.0, outlines: [(1, 30.0, 20.0), (1, 20.0, 20.0), (0, 15.0, 20.0)], n: 2, smooth: false }, Loft { at: Vec3 { x: -4.546957018653413, y: 1.3936868352618688, z: 5.022771861277775 }, h: 5.0, outlines: [(1, 20.0, 30.0), (1, 20.0, 15.0), (0, 25.0, 20.0)], n: 2, smooth: false }, None),
        // FAIL Intersect: mesh not watertight
        ("loftloft 0xc201 600", Loft { at: Vec3 { x: -10.0, y: 0.0, z: 0.0 }, h: 10.0, outlines: [(1, 20.0, 20.0), (1, 20.0, 25.0), (2, 5.0, 15.0)], n: 2, smooth: false }, Loft { at: Vec3 { x: -4.841637103844148, y: -1.8802474899415458, z: 2.817523095416634 }, h: 5.0, outlines: [(1, 30.0, 5.0), (2, 30.0, 5.0), (1, 5.0, 25.0)], n: 3, smooth: true }, None),
        // FAIL Union: mesh not watertight
        ("pairs 0xc201 804", Lying { at: Vec3 { x: -5.0, y: 5.0, z: 7.5 }, r: 7.5, l: 25.0, along_y: false }, Lying { at: Vec3 { x: -7.5, y: 7.5, z: 0.0 }, r: 7.5, l: 10.0, along_y: true }, None),
        // FAIL Intersect: boolean produced an invalid body: edge 0 is used by 1 coedges (a closed solid needs 2); edge 1 is u
        ("round 0xc201 1322", Torus { at: Vec3 { x: -1.7, y: -0.2, z: 2.1 }, major: 10.0, minor: 2.0, tilt: Vec3 { x: 0.0, y: 0.0, z: 1.0 } }, Lying { at: Vec3 { x: -10.0, y: -2.5, z: 0.0 }, r: 7.5, l: 15.0, along_y: false }, None),
        // FAIL Subtract: boolean produced an invalid body: edge 14 is used by 1 coedges (a closed solid needs 2); edge 16 is 
        ("loftloft 0xc201 1487", Loft { at: Vec3 { x: -2.5, y: 10.0, z: 15.0 }, h: 15.0, outlines: [(0, 20.0, 10.0), (0, 5.0, 5.0), (2, 10.0, 10.0)], n: 2, smooth: false }, Loft { at: Vec3 { x: 0.5555862359816626, y: 2.1251176421013085, z: 15.205968599404052 }, h: 5.0, outlines: [(1, 30.0, 20.0), (2, 5.0, 30.0), (2, 25.0, 20.0)], n: 3, smooth: true }, None),
        // FAIL Union: could not rebuild face b.corner(+x-y): edges cross without a shared vertex near Vec3 { x: 0.0, y: 0.0, 
        ("loft 0xc201 1514", Lying { at: Vec3 { x: -2.5, y: 2.5, z: 10.0 }, r: 2.5, l: 15.0, along_y: false }, Loft { at: Vec3 { x: -10.0, y: 5.0, z: 10.0 }, h: 15.0, outlines: [(1, 25.0, 10.0), (1, 10.0, 25.0), (0, 25.0, 5.0)], n: 2, smooth: false }, None),
        // FAIL Union: boolean produced an invalid body: edge 0 is used by 1 coedges (a closed solid needs 2); edge 4 is used 
        ("loftloft 0xc201 1690", Loft { at: Vec3 { x: -4.932015519944054, y: 1.461712342197981, z: 10.775159301248587 }, h: 5.0, outlines: [(2, 25.0, 10.0), (2, 5.0, 10.0), (2, 20.0, 30.0)], n: 3, smooth: true }, Loft { at: Vec3 { x: 2.8365361603722317, y: -6.034750139657612, z: 10.504294493582382 }, h: 5.0, outlines: [(0, 30.0, 20.0), (1, 30.0, 15.0), (2, 10.0, 20.0)], n: 2, smooth: false }, None),
        // FAIL Union: boolean produced an invalid body: edge 10 is used by 1 coedges (a closed solid needs 2); edge 16 is use
        ("splines 0xc201 1773", Torus { at: Vec3 { x: 4.3, y: 5.8, z: -3.9 }, major: 8.0, minor: 1.5, tilt: Vec3 { x: -0.28442727788398636, y: 0.14221363894199318, z: 0.9480909262799545 } }, Slot { at: Vec3 { x: 7.5, y: 2.5, z: 0.0 }, l: 15.0, w: 5.0, h: 5.0 }, Some((true, false))),
        // FAIL Union: mesh not watertight
        ("splines 0xc202 75", Blob { at: Vec3 { x: 0.7825029213731955, y: -0.03249413378459742, z: -1.409117571160273 }, s: 1.458163465860291, h: 4.181342806829075, k: 0 }, Blob { at: Vec3 { x: 3.7350598260587855, y: 2.716555881389045, z: -1.8139026355768442 }, s: 0.8836888433086297, h: 4.59206064856723, k: 0 }, None),
        // FAIL Intersect: boolean produced an invalid body: edge 0 is used by 1 coedges (a closed solid needs 2); edge 1 is u
        ("loft 0xc202 129", Lying { at: Vec3 { x: 5.0, y: -2.5, z: 0.0 }, r: 2.5, l: 15.0, along_y: false }, Loft { at: Vec3 { x: 5.0, y: 2.5, z: 0.0 }, h: 15.0, outlines: [(2, 5.0, 30.0), (0, 20.0, 25.0), (1, 30.0, 25.0)], n: 2, smooth: false }, None),
        // FAIL Subtract: boolean produced an invalid body: edge 15 is used by 1 coedges (a closed solid needs 2); edge 16 is 
        ("loftloft 0xc202 139", Loft { at: Vec3 { x: -2.967745401465613, y: 9.808631748967311, z: -0.4488025522366963 }, h: 15.0, outlines: [(1, 20.0, 5.0), (1, 15.0, 15.0), (0, 20.0, 20.0)], n: 3, smooth: true }, Loft { at: Vec3 { x: -3.2746573609116676, y: 10.367063630542177, z: -1.9045304003541423 }, h: 15.0, outlines: [(0, 5.0, 25.0), (1, 30.0, 10.0), (2, 10.0, 30.0)], n: 3, smooth: false }, None),
        // FAIL Intersect: boolean produced an invalid body: edge 0 is used by 1 coedges (a closed solid needs 2); edge 2 is u
        ("loft 0xc202 805", Lying { at: Vec3 { x: -5.0, y: 5.0, z: 0.0 }, r: 2.5, l: 25.0, along_y: false }, Loft { at: Vec3 { x: 10.0, y: 5.0, z: -5.0 }, h: 5.0, outlines: [(2, 30.0, 30.0), (0, 30.0, 5.0), (1, 10.0, 15.0)], n: 2, smooth: false }, None),
        // FAIL Union: could not rebuild face a.side(+x): edge does not lie on its surface
        ("loftloft 0xc202 896", Loft { at: Vec3 { x: -5.521627263767316, y: 8.30799947645499, z: 10.12833142655829 }, h: 5.0, outlines: [(1, 5.0, 10.0), (1, 25.0, 5.0), (0, 20.0, 30.0)], n: 3, smooth: true }, Loft { at: Vec3 { x: -11.939811983435112, y: 12.073401207072111, z: 14.526353682001183 }, h: 15.0, outlines: [(1, 30.0, 25.0), (0, 5.0, 25.0), (2, 30.0, 15.0)], n: 3, smooth: false }, None),
        // FAIL Intersect: boolean produced an invalid body: edge 0 is used by 1 coedges (a closed solid needs 2); edge 3 is u
        ("round 0xc202 952", Ball { at: Vec3 { x: 4.3, y: 5.8, z: 2.1 }, r: 3.0 }, Torus { at: Vec3 { x: -5.7, y: 5.8, z: 0.1 }, major: 6.0, minor: 3.0, tilt: Vec3 { x: -0.14834045293024462, y: 0.0, z: 0.9889363528682975 } }, None),
        // FAIL Intersect: boolean produced an invalid body: edge 2 is used by 1 coedges (a closed solid needs 2); edge 10 is 
        ("loftloft 0xc202 1002", Loft { at: Vec3 { x: -3.9477625007546973, y: 6.62347556053089, z: 14.117590390700872 }, h: 15.0, outlines: [(2, 30.0, 15.0), (2, 30.0, 10.0), (2, 25.0, 10.0)], n: 2, smooth: false }, Loft { at: Vec3 { x: 0.19156365119655128, y: 13.595309786525249, z: 19.342428566743312 }, h: 15.0, outlines: [(2, 25.0, 25.0), (1, 5.0, 30.0), (2, 15.0, 5.0)], n: 3, smooth: false }, None),
        // FAIL Intersect: boolean produced an invalid body: edge 3 is used by 1 coedges (a closed solid needs 2); edge 4 is u
        ("loftloft 0xc202 1144", Loft { at: Vec3 { x: -8.683427155998624, y: 4.544748367399286, z: 6.251832767492103 }, h: 10.0, outlines: [(0, 30.0, 15.0), (0, 5.0, 30.0), (0, 10.0, 30.0)], n: 2, smooth: false }, Loft { at: Vec3 { x: -0.9426173693152986, y: 12.108398251227635, z: 8.39448140231205 }, h: 5.0, outlines: [(2, 5.0, 5.0), (2, 20.0, 10.0), (2, 5.0, 20.0)], n: 3, smooth: true }, None),
        // FAIL Union: boolean produced an invalid body: edge 4 is used by 1 coedges (a closed solid needs 2); edge 9 is used 
        ("loftloft 0xc202 1230", Loft { at: Vec3 { x: 10.0, y: 7.5, z: -5.0 }, h: 15.0, outlines: [(2, 30.0, 5.0), (0, 5.0, 30.0), (1, 5.0, 5.0)], n: 2, smooth: false }, Loft { at: Vec3 { x: 7.366172982943826, y: 4.416980091263513, z: 5.613271738318463 }, h: 5.0, outlines: [(2, 15.0, 5.0), (2, 25.0, 20.0), (2, 5.0, 5.0)], n: 3, smooth: true }, None),
        // FAIL Intersect: mesh not watertight
        ("loftloft 0xc202 1240", Loft { at: Vec3 { x: -5.0, y: -7.5, z: 15.0 }, h: 10.0, outlines: [(1, 15.0, 5.0), (2, 30.0, 25.0), (1, 5.0, 25.0)], n: 2, smooth: false }, Loft { at: Vec3 { x: -9.134372414656465, y: -6.426329423861654, z: 10.95224947296046 }, h: 15.0, outlines: [(1, 20.0, 20.0), (1, 20.0, 30.0), (1, 20.0, 25.0)], n: 3, smooth: false }, None),
        // FAIL Subtract: boolean produced an invalid body: edge 0 is used by 1 coedges (a closed solid needs 2); edge 3 is us
        ("splines 0xc202 1614", Blob { at: Vec3 { x: -0.23197382764637098, y: -4.587425732110853, z: 2.148969523240577 }, s: 1.379443609431996, h: 12.268027280161583, k: 1 }, Blob { at: Vec3 { x: -3.3398313686028924, y: -1.4246781548791514, z: 0.14526851826474996 }, s: 1.2457193061183813, h: 8.804084647676355, k: 1 }, None),
        // FAIL Intersect: boolean produced an invalid body: edge 2 is used by 1 coedges (a closed solid needs 2); edge 3 is u
        ("splines 0xc202 1843", Blob { at: Vec3 { x: 1.655370137970813, y: 5.766555068811359, z: -0.7017642870254566 }, s: 1.0096319842786832, h: 8.99237242527386, k: 2 }, Blob { at: Vec3 { x: -1.820279012056349, y: 2.6417129005044107, z: -3.0225677014592183 }, s: 1.3834200071290026, h: 8.519679351385594, k: 0 }, None),
        // FAIL Intersect: boolean produced an invalid body: edge 0 is used by 1 coedges (a closed solid needs 2); edge 5 is u
        ("round 0xc203 862", Torus { at: Vec3 { x: -1.7, y: 1.8, z: 2.1 }, major: 10.0, minor: 1.5, tilt: Vec3 { x: -0.13552618543578768, y: 0.406578556307363, z: 0.9035079029052513 } }, Lying { at: Vec3 { x: -10.0, y: 7.5, z: 7.5 }, r: 5.0, l: 30.0, along_y: true }, None),
        // FAIL Union: mesh not watertight
        ("splines 0xc203 1293", Blob { at: Vec3 { x: 3.366619924476282, y: 3.7873437511410692, z: -3.9421898069435146 }, s: 1.4479941778409766, h: 16.952480243811813, k: 1 }, Blob { at: Vec3 { x: 5.508757575564328, y: -1.5003613265794113, z: -3.6801156574491944 }, s: 0.7735364852085518, h: 16.73784560503327, k: 2 }, None),
        // From the verifier's run at HEAD, --ops 12000 --seed 0xd00d1 (0 crashes, 0 hangs, 3 failed).
        // FAIL Intersect: mesh not watertight
        ("loft 0xd00d1 122", Block { at: Vec3 { x: 10.0, y: 10.0, z: 0.0 }, w: 25.0, d: 25.0, h: 15.0 }, Loft { at: Vec3 { x: 2.5, y: 10.0, z: 5.0 }, h: 15.0, outlines: [(1, 25.0, 20.0), (1, 20.0, 20.0), (1, 25.0, 15.0)], n: 2, smooth: false }, None),
        // FAIL Union: mesh not watertight
        ("splines 0xd00d1 588", Blob { at: Vec3 { x: 4.058017246933385, y: 1.2839560178183742, z: -1.6440967780123756 }, s: 1.5335535192373597, h: 16.72628344362772, k: 0 }, Blob { at: Vec3 { x: 3.839457751716271, y: 4.614778699892993, z: 2.6408369154570996 }, s: 1.0017828817585244, h: 12.456151720325673, k: 2 }, None),
        // From unseen-seed runs (fuzz_nightly --ops 12000 --seed 0x7a17e001; --ops 6000 --seeds
        // 0x9e2c1221 and 0x51de2212), kept so the discoveries are not lost (also in
        // corpus/refusals/fuzz.tsv). Replay: fuzz_nightly --seed SEED --case family:index.
        // Intersect: spline 0.000000000 vs analytic 0.000485619
        ("splines 0x7a17e001 81", Torus { at: Vec3 { x: 2.3, y: 3.8, z: -1.9 }, major: 8.0, minor: 2.0, tilt: Vec3 { x: 0.28442727788398636, y: -0.14221363894199318, z: 0.9480909262799545 } }, Ball { at: Vec3 { x: -7.7, y: -6.2, z: 4.1 }, r: 6.0 }, Some((true, true))),
        // Union: mesh not watertight
        ("loftloft 0x7a17e001 203", Loft { at: Vec3 { x: 0.3022780470515021, y: 2.987649375206346, z: 4.2053222444889515 }, h: 10.0, outlines: [(1, 15.0, 5.0), (2, 30.0, 25.0), (1, 20.0, 30.0)], n: 2, smooth: false }, Loft { at: Vec3 { x: 6.261074347202179, y: 10.406874478045964, z: -0.794520957374389 }, h: 15.0, outlines: [(1, 15.0, 25.0), (2, 25.0, 5.0), (0, 25.0, 5.0)], n: 2, smooth: false }, None),
        // Union: boolean produced an invalid body: b.bottom loop 0 winds the wrong way in its surface's parameters (area
        ("loftloft 0x7a17e001 414", Loft { at: Vec3 { x: -7.5, y: 0.0, z: -5.0 }, h: 10.0, outlines: [(0, 30.0, 25.0), (2, 25.0, 25.0), (1, 15.0, 10.0)], n: 2, smooth: false }, Loft { at: Vec3 { x: -6.084292304943382, y: -7.7013218874812015, z: -2.131054343654796 }, h: 15.0, outlines: [(0, 25.0, 30.0), (0, 15.0, 25.0), (2, 15.0, 30.0)], n: 3, smooth: true }, None),
        // Union: spline 1967.665597183 vs analytic 1967.663382175; Intersect: spline 0.000000000 vs analytic 0.002215013
        ("splines 0x7a17e001 442", Torus { at: Vec3 { x: -1.7, y: -4.2, z: 2.1 }, major: 10.0, minor: 2.0, tilt: Vec3 { x: -0.406578556307363, y: 0.13552618543578768, z: 0.9035079029052513 } }, Cyl { at: Vec3 { x: 7.5, y: 10.0, z: 0.0 }, r: 5.0, h: 15.0 }, Some((true, false))),
        // Union: boolean produced an invalid body: edge 0 is used by 1 coedges (a closed solid needs 2); edge 7 is used 
        ("loftloft 0x7a17e001 462", Loft { at: Vec3 { x: -7.5, y: -2.5, z: 10.0 }, h: 5.0, outlines: [(2, 20.0, 30.0), (2, 5.0, 20.0), (1, 10.0, 5.0)], n: 2, smooth: false }, Loft { at: Vec3 { x: -2.7730650400629013, y: -3.765375188466191, z: 6.074347516216925 }, h: 10.0, outlines: [(1, 20.0, 5.0), (0, 15.0, 15.0), (2, 20.0, 5.0)], n: 3, smooth: false }, None),
        // Intersect: boolean produced an invalid body: edge 2 is used by 1 coedges (a closed solid needs 2); edge 15 is 
        ("loft 0x7a17e001 486", Slot { at: Vec3 { x: 5.0, y: 2.5, z: -5.0 }, l: 30.0, w: 10.0, h: 10.0 }, Loft { at: Vec3 { x: 0.0, y: 5.0, z: 0.0 }, h: 15.0, outlines: [(2, 20.0, 5.0), (1, 30.0, 5.0), (0, 20.0, 15.0)], n: 2, smooth: false }, None),
        // Union: could not rebuild face b.corner(-x-y): edges cross without a shared vertex near Vec3 { x: -10.0, y: -5.
        ("loft 0x51de2212 249", Slot { at: Vec3 { x: -5.0, y: -2.5, z: -2.5 }, l: 25.0, w: 5.0, h: 20.0 }, Loft { at: Vec3 { x: 0.0, y: 2.5, z: 5.0 }, h: 5.0, outlines: [(1, 10.0, 30.0), (1, 25.0, 15.0), (0, 25.0, 10.0)], n: 2, smooth: false }, None),
        // Subtract: boolean produced an invalid body: edge 5 is used by 1 coedges (a closed solid needs 2); edge 6 is us
        ("loftloft 0x51de2212 283", Loft { at: Vec3 { x: 7.5, y: 7.5, z: 10.0 }, h: 10.0, outlines: [(2, 15.0, 30.0), (0, 30.0, 15.0), (0, 5.0, 15.0)], n: 2, smooth: false }, Loft { at: Vec3 { x: -0.20340078633826408, y: 11.14831750693552, z: 7.036872327113292 }, h: 15.0, outlines: [(0, 25.0, 20.0), (1, 10.0, 25.0), (2, 25.0, 10.0)], n: 2, smooth: false }, None),
        // From unseen runs, --ops 18000 --seed 0x71a5 and 0x71a6 (both before and after local tolerances).
        // Intersect: boolean produced an invalid body: edge 2 is used by 1 coedges (a closed solid needs 2); edge 3 is u
        ("splines 0x71a5 296", Blob { at: Vec3 { x: -1.1973745543852452, y: 1.6451325569415927, z: 1.6044771420788164 }, s: 0.891608946301088, h: 12.146311733373057, k: 2 }, Blob { at: Vec3 { x: -5.203250620034055, y: -3.1763522837575433, z: 0.11406493291633435 }, s: 1.4880135210077508, h: 4.751819200273455, k: 0 }, None),
        // Intersect: boolean produced an invalid body: edge 0 is used by 1 coedges (a closed solid needs 2); edge 5 is u
        ("round 0x71a5 729", Torus { at: Vec3 { x: 8.3, y: 7.8, z: -1.9 }, major: 10.0, minor: 3.0, tilt: Vec3 { x: 0.14834045293024462, y: 0.0, z: 0.9889363528682975 } }, Rounded { at: Vec3 { x: 2.5, y: 2.5, z: 0.0 }, w: 20.0, d: 15.0, h: 10.0, r: 2.5 }, None),
        // Subtract: boolean produced an invalid body: edge 14 is used by 1 coedges (a closed solid needs 2); edge 19 is 
        ("loft 0x71a5 949", Slot { at: Vec3 { x: 7.5, y: -7.5, z: 5.0 }, l: 25.0, w: 10.0, h: 15.0 }, Loft { at: Vec3 { x: 0.0, y: -10.0, z: 15.0 }, h: 5.0, outlines: [(0, 10.0, 30.0), (1, 10.0, 10.0), (0, 20.0, 30.0)], n: 2, smooth: false }, None),
        // Union: could not rebuild face b.corner(+x-y): edges cross without a shared vertex near Vec3 { x: 7.5, y: -7.5,
        ("loft 0x71a6 78", Lying { at: Vec3 { x: 7.5, y: -10.0, z: 5.0 }, r: 2.5, l: 25.0, along_y: false }, Loft { at: Vec3 { x: -5.0, y: 0.0, z: 0.0 }, h: 5.0, outlines: [(1, 10.0, 20.0), (1, 30.0, 15.0), (1, 20.0, 10.0)], n: 2, smooth: false }, None),
        // Subtract: boolean produced an invalid body: edge 2 is used by 1 coedges (a closed solid needs 2); edge 3 is us
        ("loftloft 0x71a6 249", Loft { at: Vec3 { x: 0.0, y: 0.0, z: 10.0 }, h: 5.0, outlines: [(2, 20.0, 30.0), (2, 30.0, 20.0), (1, 10.0, 15.0)], n: 2, smooth: false }, Loft { at: Vec3 { x: 5.346562199850441, y: -1.1697277969472797, z: 8.301871475213412 }, h: 15.0, outlines: [(1, 15.0, 15.0), (2, 25.0, 15.0), (2, 5.0, 20.0)], n: 2, smooth: false }, None),
        // Union: mesh not watertight
        ("pairs 0x71a6 429", Lying { at: Vec3 { x: -7.5, y: -10.0, z: 10.0 }, r: 4.0, l: 30.0, along_y: false }, Lying { at: Vec3 { x: 5.0, y: -5.0, z: 2.5 }, r: 7.5, l: 10.0, along_y: true }, None),
        // Intersect: boolean produced an invalid body: edge 6 is used by 1 coedges (a closed solid needs 2); edge 12 is 
        ("loft 0x71a6 504", Slot { at: Vec3 { x: 2.5, y: 7.5, z: 2.5 }, l: 25.0, w: 10.0, h: 20.0 }, Loft { at: Vec3 { x: -7.5, y: 5.0, z: 15.0 }, h: 10.0, outlines: [(1, 10.0, 30.0), (1, 30.0, 10.0), (2, 5.0, 15.0)], n: 2, smooth: false }, None),
        // Intersect: boolean produced an invalid body: edge 2 is used by 1 coedges (a closed solid needs 2); edge 3 is u
        ("loftloft 0x71a6 841", Loft { at: Vec3 { x: -1.5079507035045825, y: 10.704377493261509, z: -0.30857036914624425 }, h: 5.0, outlines: [(0, 10.0, 10.0), (1, 30.0, 25.0), (1, 30.0, 20.0)], n: 3, smooth: true }, Loft { at: Vec3 { x: 4.016158618787235, y: 11.44760100685, z: -0.5462606228086693 }, h: 10.0, outlines: [(1, 15.0, 30.0), (1, 20.0, 25.0), (1, 25.0, 5.0)], n: 2, smooth: false }, None),
    ];
    // Each still fails (a known defect); one that no longer does is listed, to be recorded
    // as what it now is (moved to `nightly_cases_fixed`, or recorded there as refusing).
    let wrong = run_recorded(&cases, Expect::Defect("failing in the nightly run: the comment above it"), &on_this_platform(&[], AARCH64_KNOWN));
    assert!(wrong.is_empty(), "{} of {} no longer as recorded:\n{}", wrong.len(), cases.len(), wrong.join("\n"));
}

/// The four outcomes are judged as recorded: a refusal of a must-succeed operation fails, a
/// must-refuse must refuse because the result would not be a solid (not for a contact the
/// kernel cannot settle), a known-unsupported operation that builds is reported, and a known
/// defect must still fail.
#[test]
fn recorded_outcomes_are_judged_strictly() {
    let rep = |u: OpOutcome, i: OpOutcome, s: OpOutcome| CaseReport { ops: vec![(BoolOp::Union, u), (BoolOp::Intersect, i), (BoolOp::Subtract, s)], identities: Vec::new() };
    let thin = || OpOutcome::Refused("the result would have zero thickness along an edge near (0, 0, 0)".into());
    let touch = || OpOutcome::Refused("the shapes touch near (0, 0, 0) (a.side, b.top) without crossing: faces tangent there, which the kernel cannot settle exactly".into());
    let ok = || OpOutcome::Ok(1.0);
    let sub = &[BoolOp::Subtract][..];
    assert!(judge(&[Expect::Succeed], &rep(ok(), ok(), ok())).is_ok());
    assert!(judge(&[Expect::Succeed], &rep(ok(), ok(), thin())).is_err(), "a must-succeed that refuses fails");
    assert!(judge(&[Expect::Refuse(sub, "thin")], &rep(ok(), ok(), thin())).is_ok());
    assert!(judge(&[Expect::Refuse(sub, "thin")], &rep(ok(), ok(), touch())).is_err(), "a must-refuse refusing for another reason is not as recorded");
    assert!(judge(&[Expect::Refuse(sub, "thin")], &rep(ok(), ok(), ok())).is_err(), "building what must be refused fails");
    assert!(judge(&[Expect::Unsupported(sub, "touch")], &rep(ok(), ok(), touch())).is_ok());
    assert!(judge(&[Expect::Unsupported(sub, "touch")], &rep(ok(), ok(), ok())).is_err(), "an unsupported case that builds is reported");
    assert!(judge(&[Expect::Unsupported(sub, "touch")], &rep(touch(), ok(), touch())).is_err(), "an op no record names must succeed");
    assert!(judge(&[Expect::Defect("bad")], &rep(ok(), OpOutcome::Failed("mesh not watertight".into()), ok())).is_ok());
    assert!(judge(&[Expect::Defect("bad")], &rep(ok(), ok(), thin())).is_err(), "a defect that no longer fails is reported");
}
