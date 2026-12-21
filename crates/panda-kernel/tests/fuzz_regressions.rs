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
        // A lying cylinder 1e-5 into a block's top edge: the intersect and subtract were
        // invalid (edges used once), hidden while a refused union stopped the check; now
        // refused as an edge nearly grazing a face (PANDA_FUZZ=1500 case 1096).
        ("near 1096", Block { at: v(0.0, -2.5, 0.0), w: 20.0, d: 15.0, h: 10.0 }, Lying { at: v(0.0, 7.121313272491831, 12.12131327249183), r: 3.0, l: 30.0, along_y: false }),
        // A ball 3e-6 into a cylinder: the intersect came out inside out (volume -1.9e-5);
        // now refused (seed 0x42, PANDA_FUZZ=3000 case 2574).
        ("near 0x42 2574", Cyl { at: v(-5.0, -2.5, 0.0), r: 5.0, h: 10.0 }, Ball { at: v(1.3060590849826452, -7.422760487441659, 5.0), r: 3.0 }),
    ]);
}

/// Spline-against-spline and loft-against-loft cases (`fuzz_families.rs`, seed 0x5eed0001,
/// PANDA_FUZZ=3000) that failed before the near-coincident, uv-flush, seam-loop and
/// edge-of-domain projection fixes: mostly meshes that were not watertight (blob extrusions
/// whose spline sides nearly touch, smooth loft caps), "face has no interior" (tiny uv
/// coordinates) and, for loftloft 900 and 959, edges straying 2 mm from a smooth loft's
/// side (a projection onto the loft stalled at its top edge). The last field gives the
/// spline form's curve flags for cases compared with their analytic twin.
#[test]
fn family_regressions() {
    let v = |x, y, z| Vec3 { x, y, z };
    let loft = |at: Vec3, h: f64, o0: (u8, f64, f64), o1: (u8, f64, f64)| Loft { at, h, outlines: [o0, o1, (0, 0.0, 0.0)], n: 2, smooth: false };
    let cases: Vec<TwinCase> = vec![
        ("splines 11", Blob { at: Vec3 { x: 1.6116818214603406, y: 2.88261940002727, z: 2.364840194818532 }, s: 1.4048793721144754, h: 12.993327577204047, k: 0 }, Blob { at: Vec3 { x: 5.451387282191966, y: -4.526154455889553, z: 3.981894544467454 }, s: 1.1630683513018263, h: 16.517563368550952, k: 0 }, None),
        ("splines 24", Blob { at: Vec3 { x: -2.597013968440582, y: 0.6848272567842395, z: -3.6692861499025753 }, s: 1.213257155909278, h: 12.55792730523405, k: 2 }, Blob { at: Vec3 { x: -4.518481058765929, y: -4.2583673670182325, z: -0.05895607413736936 }, s: 0.6195198514737738, h: 8.865752476871398, k: 0 }, None),
        ("splines 34", Blob { at: Vec3 { x: 5.143385283754872, y: -5.875429379518335, z: -1.4405409746985933 }, s: 0.6209335643645594, h: 8.788297021754493, k: 2 }, Blob { at: Vec3 { x: 5.977812519986671, y: 2.218441130931337, z: -2.5684790910219952 }, s: 1.0461033207521022, h: 12.471262267906612, k: 0 }, None),
        ("splines 38", Blob { at: Vec3 { x: 4.3792692718348505, y: 4.632944479053759, z: -3.403779369170792 }, s: 1.0374766328545473, h: 4.809788010904255, k: 0 }, Blob { at: Vec3 { x: -0.1223244700127264, y: -4.302682705608113, z: -3.39409569921021 }, s: 1.4572439772698584, h: 16.34411171593909, k: 2 }, None),
        ("splines 42", Blob { at: Vec3 { x: 3.681598041210737, y: 2.265007579359235, z: -1.4167332163510675 }, s: 1.1577133737880014, h: 12.897716268378064, k: 1 }, Blob { at: Vec3 { x: 4.071109274875072, y: 5.582214223155841, z: -2.9167697413335993 }, s: 0.9863496698360847, h: 16.68304238443912, k: 0 }, None),
        ("splines 45", Blob { at: Vec3 { x: -3.82719393363221, y: 4.824159728703318, z: -2.957420396368855 }, s: 0.6582104889409748, h: 12.93567358774661, k: 0 }, Blob { at: Vec3 { x: -2.3000578498047717, y: -0.4218065476327144, z: -3.14061653103043 }, s: 1.0551132613018501, h: 16.063048979644268, k: 0 }, None),
        ("splines 46", Torus { at: Vec3 { x: 2.3, y: -0.2, z: -3.9 }, major: 10.0, minor: 2.0, tilt: Vec3 { x: 0.0, y: -0.2873478855663454, z: 0.9578262852211513 } }, Ball { at: Vec3 { x: -5.7, y: 3.8, z: -1.9 }, r: 8.0 }, Some((false, true))),
        ("splines 48", Blob { at: Vec3 { x: -5.225834294473158, y: -4.314159276478367, z: 1.2270977139915393 }, s: 1.5877750473512078, h: 12.15180956637185, k: 0 }, Blob { at: Vec3 { x: 2.3638920475854412, y: -0.9068046766416398, z: 2.915327586474757 }, s: 1.1263759887626872, h: 8.100598783235418, k: 2 }, None),
        ("splines 53", Blob { at: Vec3 { x: 1.7199681374254823, y: 5.440293699925995, z: -1.1426677041295417 }, s: 1.0476610001070354, h: 8.262133491006983, k: 0 }, Blob { at: Vec3 { x: 4.5233653995406495, y: 3.623022089073695, z: -0.1595205043706338 }, s: 1.4377462063747017, h: 4.228669555835892, k: 0 }, None),
        ("splines 84", Blob { at: Vec3 { x: 4.156976180829872, y: -3.390220067126632, z: 2.3903495357903424 }, s: 0.6286366091540913, h: 8.141185496660079, k: 1 }, Blob { at: Vec3 { x: 2.6584890835069004, y: 0.856562858946532, z: -2.691303142990108 }, s: 1.435530633532582, h: 12.699698751768215, k: 2 }, None),
        ("splines 89", Blob { at: Vec3 { x: 4.48638866880388, y: 1.5899883738495877, z: 0.23446202598698473 }, s: 1.4176842241503511, h: 16.73498544825984, k: 0 }, Blob { at: Vec3 { x: 1.3299574237151557, y: 5.163957080131819, z: -1.3837715948067135 }, s: 1.4437305887746388, h: 16.31791383253391, k: 0 }, None),
        ("splines 95", Blob { at: Vec3 { x: 1.7017167186444517, y: -4.0708009307827595, z: 2.394411991778777 }, s: 1.380305014560871, h: 8.41619640466762, k: 2 }, Blob { at: Vec3 { x: 0.6945743554140655, y: 0.996053949918851, z: 0.5538203900263721 }, s: 0.6949253837926732, h: 12.700682692780108, k: 2 }, None),
        ("splines 100", Blob { at: Vec3 { x: -3.339256674110643, y: 5.612684772119396, z: 3.6966857450301225 }, s: 1.4904020695589377, h: 12.047394724587829, k: 0 }, Blob { at: Vec3 { x: 2.920967748736839, y: 1.3858994894728962, z: 1.0452598033586291 }, s: 0.6794547440470886, h: 16.56022014584494, k: 1 }, None),
        ("splines 110", Blob { at: Vec3 { x: -0.6046329092143132, y: -5.412441563627775, z: -0.39605417872368776 }, s: 1.2317302231755525, h: 16.916463313443135, k: 0 }, Blob { at: Vec3 { x: 4.501675491749648, y: 1.2600739955289537, z: -0.9828762199622263 }, s: 0.7043775701008775, h: 8.148426916118266, k: 2 }, None),
        ("splines 123", Blob { at: Vec3 { x: 1.6065833980772277, y: -1.3431454063041546, z: -0.731075309764937 }, s: 1.0979754714010492, h: 16.49446155741338, k: 0 }, Blob { at: Vec3 { x: 5.362228393808945, y: 3.5649988035415063, z: 3.259394276702902 }, s: 0.8928689470724812, h: 8.856337599600726, k: 1 }, None),
        ("splines 131", Blob { at: Vec3 { x: -0.8908844774796094, y: 1.9953509042079887, z: 1.7221820149304135 }, s: 1.5811458788702253, h: 12.01076888783043, k: 2 }, Blob { at: Vec3 { x: -3.7765761260950175, y: -0.5573271179750243, z: 1.5694674713531835 }, s: 1.1705142187012498, h: 8.167818404391847, k: 1 }, None),
        ("splines 155", Blob { at: Vec3 { x: -0.8471872386885355, y: -3.7686439070170374, z: 2.969085930298827 }, s: 1.5972460748533113, h: 8.753535610640595, k: 2 }, Blob { at: Vec3 { x: -2.4942342718496473, y: 5.930089647393311, z: -1.993908858858977 }, s: 1.0306868682851968, h: 16.293940517166874, k: 1 }, None),
        ("splines 171", Blob { at: Vec3 { x: 3.1425283924784058, y: -2.1940659686971125, z: 0.7308534970824159 }, s: 1.340952081804144, h: 4.867341235309801, k: 1 }, Blob { at: Vec3 { x: 4.907930896857707, y: -0.5337620019076832, z: 1.2174899857560497 }, s: 1.1994630805926492, h: 12.906878646943888, k: 1 }, None),
        ("splines 183", Blob { at: Vec3 { x: -3.438866670665263, y: -2.6798508093137543, z: -1.430304599248661 }, s: 1.348143630222265, h: 16.431956756104157, k: 1 }, Blob { at: Vec3 { x: 3.4575770030452375, y: 3.7389723396571988, z: 0.29868747233810566 }, s: 1.3026472925253696, h: 16.758538804506596, k: 0 }, None),
        ("splines 194", Blob { at: Vec3 { x: -5.891987603043809, y: 3.6900596864072543, z: -1.1562172305111824 }, s: 1.3192782201236506, h: 8.33545820084798, k: 2 }, Blob { at: Vec3 { x: -1.616675012610175, y: -2.27507976816808, z: 2.5453871080271266 }, s: 1.2626082885378231, h: 4.050473809271336, k: 1 }, None),
        ("splines 242", Blob { at: Vec3 { x: -2.3253835183466642, y: -4.17008958070829, z: -2.116345068947922 }, s: 0.8635041681178731, h: 16.837439274199195, k: 2 }, Blob { at: Vec3 { x: 5.065191729284363, y: -4.778854665385931, z: -2.2356897136906717 }, s: 0.9085891085498015, h: 16.643534761181037, k: 0 }, None),
        ("splines 282", Blob { at: Vec3 { x: 1.761472762743539, y: -4.5454598193436, z: 3.5786993844018093 }, s: 1.3805068734440813, h: 12.38680825204644, k: 2 }, Blob { at: Vec3 { x: -5.109141260007611, y: -1.2617698881575077, z: 3.5029457108753537 }, s: 1.1222241097598988, h: 16.02079766770384, k: 2 }, None),
        ("splines 288", Torus { at: Vec3 { x: -5.7, y: 5.8, z: 2.1 }, major: 6.0, minor: 2.0, tilt: Vec3 { x: 0.0, y: 0.0, z: 1.0 } }, Torus { at: Vec3 { x: 4.3, y: -0.2, z: 4.1 }, major: 10.0, minor: 1.5, tilt: Vec3 { x: 0.0, y: 0.0, z: 1.0 } }, Some((true, false))),
        ("splines 297", Blob { at: Vec3 { x: -5.489393509135201, y: 0.6514469937072054, z: -3.1639240896650183 }, s: 0.8585020063291237, h: 16.70610109006419, k: 2 }, Blob { at: Vec3 { x: 2.645030854814511, y: -0.64446839394863, z: -0.8143433429482316 }, s: 1.4510446215286668, h: 8.123073659134631, k: 2 }, None),
        ("loftloft 34", Loft { at: Vec3 { x: 9.445964695197626, y: 6.862690428701397, z: -1.2950173604561552 }, h: 10.0, outlines: [(0, 30.0, 15.0), (0, 5.0, 30.0), (2, 25.0, 30.0)], n: 3, smooth: true }, Loft { at: Vec3 { x: 11.889703349707247, y: 2.1459208095066398, z: -1.3324939949503687 }, h: 15.0, outlines: [(1, 20.0, 10.0), (0, 30.0, 5.0), (1, 20.0, 30.0)], n: 3, smooth: true }, None),
        ("loftloft 58", Loft { at: Vec3 { x: 10.0, y: -2.5, z: 10.0 }, h: 15.0, outlines: [(2, 30.0, 25.0), (0, 20.0, 25.0), (0, 5.0, 20.0)], n: 2, smooth: false }, Loft { at: Vec3 { x: -9.170205575164008, y: 2.758436963825222, z: -0.8785050692017189 }, h: 15.0, outlines: [(1, 20.0, 30.0), (0, 10.0, 5.0), (2, 20.0, 10.0)], n: 2, smooth: false }, None),
        ("loftloft 64", Loft { at: Vec3 { x: 4.770639948884592, y: -7.242768676108112, z: 0.5474902713921237 }, h: 10.0, outlines: [(0, 20.0, 15.0), (2, 30.0, 30.0), (1, 5.0, 15.0)], n: 2, smooth: false }, Loft { at: Vec3 { x: -1.7370142069436243, y: -6.923047781129977, z: 3.4118125693138177 }, h: 10.0, outlines: [(2, 5.0, 5.0), (1, 30.0, 15.0), (0, 15.0, 25.0)], n: 3, smooth: false }, None),
        ("loftloft 73", Loft { at: Vec3 { x: 2.5, y: -7.5, z: 10.0 }, h: 15.0, outlines: [(0, 20.0, 25.0), (0, 30.0, 5.0), (2, 20.0, 5.0)], n: 2, smooth: false }, Loft { at: Vec3 { x: 1.995448234358424, y: -9.250375808100989, z: 12.627627544680253 }, h: 15.0, outlines: [(1, 25.0, 10.0), (0, 10.0, 5.0), (1, 10.0, 10.0)], n: 3, smooth: true }, None),
        ("loftloft 115", Loft { at: Vec3 { x: -7.5, y: -10.0, z: 10.0 }, h: 10.0, outlines: [(1, 10.0, 10.0), (1, 25.0, 10.0), (2, 20.0, 5.0)], n: 2, smooth: false }, Loft { at: Vec3 { x: -11.984426256686337, y: -6.751667110883252, z: 13.275450462590669 }, h: 5.0, outlines: [(2, 5.0, 10.0), (2, 5.0, 25.0), (0, 20.0, 5.0)], n: 2, smooth: false }, None),
        ("loftloft 150", Loft { at: Vec3 { x: 8.98897636496666, y: 7.593044468531738, z: -5.545163210690387 }, h: 5.0, outlines: [(1, 20.0, 10.0), (1, 20.0, 10.0), (1, 5.0, 5.0)], n: 3, smooth: true }, Loft { at: Vec3 { x: -0.5260574975515186, y: 6.479539810210755, z: -1.0839385671589588 }, h: 5.0, outlines: [(2, 25.0, 10.0), (2, 20.0, 10.0), (2, 5.0, 10.0)], n: 2, smooth: false }, None),
        ("loftloft 180", Loft { at: Vec3 { x: 7.2245440143077815, y: 1.7740974498133943, z: 15.577010735101124 }, h: 15.0, outlines: [(2, 25.0, 30.0), (2, 5.0, 15.0), (2, 30.0, 5.0)], n: 2, smooth: false }, Loft { at: Vec3 { x: -11.022449529309643, y: 8.769487099627826, z: -0.9065459160509541 }, h: 15.0, outlines: [(2, 20.0, 20.0), (0, 15.0, 10.0), (0, 10.0, 15.0)], n: 3, smooth: false }, None),
        ("loftloft 222", Loft { at: Vec3 { x: -1.004785316553789, y: -7.993857898072025, z: 9.38311438176434 }, h: 15.0, outlines: [(2, 25.0, 15.0), (2, 15.0, 5.0), (2, 5.0, 25.0)], n: 2, smooth: false }, Loft { at: Vec3 { x: 0.7668109989985816, y: -6.2032122536820316, z: 5.722167877460937 }, h: 5.0, outlines: [(1, 20.0, 15.0), (0, 30.0, 10.0), (0, 10.0, 30.0)], n: 3, smooth: false }, None),
        ("loftloft 234", Loft { at: Vec3 { x: -7.5, y: 10.0, z: -5.0 }, h: 15.0, outlines: [(1, 20.0, 20.0), (2, 20.0, 25.0), (2, 30.0, 20.0)], n: 2, smooth: false }, Loft { at: Vec3 { x: -14.591272988559624, y: 16.92595640977473, z: -1.6328404097971472 }, h: 15.0, outlines: [(0, 15.0, 20.0), (1, 25.0, 10.0), (1, 20.0, 15.0)], n: 2, smooth: false }, None),
        ("loftloft 263", Loft { at: Vec3 { x: -9.758537910621541, y: 9.518647559066332, z: -4.279155370130006 }, h: 5.0, outlines: [(0, 30.0, 30.0), (1, 5.0, 15.0), (1, 25.0, 5.0)], n: 3, smooth: false }, Loft { at: Vec3 { x: -10.95552190844053, y: 8.259974845866523, z: -4.964793258651854 }, h: 15.0, outlines: [(0, 25.0, 25.0), (1, 25.0, 30.0), (0, 25.0, 10.0)], n: 3, smooth: true }, None),
        ("loftloft 295", Loft { at: Vec3 { x: -8.796119831903571, y: -8.754254912623404, z: 9.417265279352938 }, h: 10.0, outlines: [(0, 25.0, 20.0), (1, 10.0, 5.0), (1, 25.0, 30.0)], n: 2, smooth: false }, Loft { at: Vec3 { x: -7.71792727818263, y: -16.07270508788328, z: 6.207189226437185 }, h: 5.0, outlines: [(1, 25.0, 15.0), (0, 30.0, 25.0), (1, 5.0, 30.0)], n: 3, smooth: false }, None),
        ("loftloft 298", Loft { at: Vec3 { x: 10.0, y: -2.5, z: -5.0 }, h: 5.0, outlines: [(2, 25.0, 5.0), (0, 25.0, 5.0), (1, 15.0, 5.0)], n: 2, smooth: false }, Loft { at: Vec3 { x: 2.488121550158839, y: -0.6490165577364078, z: -6.450495309187664 }, h: 15.0, outlines: [(0, 25.0, 20.0), (1, 15.0, 20.0), (1, 25.0, 10.0)], n: 3, smooth: true }, None),
        ("loftloft 306", Loft { at: Vec3 { x: 5.0, y: 0.0, z: 5.0 }, h: 10.0, outlines: [(1, 30.0, 10.0), (2, 25.0, 25.0), (2, 15.0, 5.0)], n: 2, smooth: false }, Loft { at: Vec3 { x: 10.953718838302898, y: 4.041525672371522, z: 9.35691727535589 }, h: 10.0, outlines: [(1, 20.0, 10.0), (0, 10.0, 30.0), (0, 30.0, 5.0)], n: 2, smooth: false }, None),
        ("loftloft 344", Loft { at: Vec3 { x: -10.0, y: -10.0, z: -5.0 }, h: 5.0, outlines: [(1, 15.0, 30.0), (2, 25.0, 25.0), (0, 5.0, 5.0)], n: 2, smooth: false }, Loft { at: Vec3 { x: -5.556122802442111, y: -4.531961751589266, z: -7.029638637570866 }, h: 5.0, outlines: [(1, 10.0, 30.0), (1, 5.0, 10.0), (1, 20.0, 30.0)], n: 3, smooth: true }, None),
        ("loftloft 349", Loft { at: Vec3 { x: 7.566301364316892, y: -9.958961439096909, z: -4.5135278899714475 }, h: 15.0, outlines: [(2, 15.0, 15.0), (2, 10.0, 10.0), (1, 5.0, 10.0)], n: 3, smooth: true }, Loft { at: Vec3 { x: -1.3946132355699323, y: 2.8002910329794464, z: 14.787401253821397 }, h: 10.0, outlines: [(2, 30.0, 25.0), (2, 5.0, 15.0), (2, 10.0, 20.0)], n: 3, smooth: false }, None),
        ("loftloft 366", Loft { at: Vec3 { x: -5.0, y: -7.5, z: -5.0 }, h: 10.0, outlines: [(2, 5.0, 20.0), (1, 30.0, 25.0), (2, 15.0, 15.0)], n: 2, smooth: false }, Loft { at: Vec3 { x: -6.388626120582158, y: -8.984180261648554, z: -6.863027886272981 }, h: 15.0, outlines: [(1, 25.0, 10.0), (0, 20.0, 10.0), (0, 5.0, 30.0)], n: 3, smooth: false }, None),
        ("loftloft 381", Loft { at: Vec3 { x: -5.0, y: 5.0, z: 10.0 }, h: 5.0, outlines: [(1, 25.0, 15.0), (1, 5.0, 15.0), (2, 15.0, 10.0)], n: 2, smooth: false }, Loft { at: Vec3 { x: -11.105210915646438, y: 9.460069757066771, z: 4.582638804038583 }, h: 15.0, outlines: [(0, 20.0, 5.0), (1, 10.0, 5.0), (1, 20.0, 10.0)], n: 3, smooth: true }, None),
        ("loftloft 383", Loft { at: Vec3 { x: -7.5, y: 7.5, z: 5.0 }, h: 10.0, outlines: [(1, 15.0, 10.0), (0, 25.0, 25.0), (0, 25.0, 10.0)], n: 2, smooth: false }, Loft { at: Vec3 { x: -4.572173137839652, y: 12.237962403490435, z: -0.8193891087015555 }, h: 15.0, outlines: [(1, 5.0, 20.0), (1, 20.0, 15.0), (1, 20.0, 30.0)], n: 3, smooth: false }, None),
        ("loftloft 388", Loft { at: Vec3 { x: 6.676039066864469, y: 0.497573000548986, z: 19.927687973418152 }, h: 10.0, outlines: [(2, 25.0, 5.0), (2, 20.0, 25.0), (2, 5.0, 20.0)], n: 3, smooth: false }, Loft { at: Vec3 { x: 7.280488186156507, y: -4.6055129654356435, z: 18.162284184438967 }, h: 5.0, outlines: [(1, 30.0, 10.0), (0, 15.0, 10.0), (0, 25.0, 10.0)], n: 3, smooth: true }, None),
        ("loftloft 391", Loft { at: Vec3 { x: 10.954950031104152, y: 1.7988247879057333, z: 10.620318020771009 }, h: 5.0, outlines: [(1, 30.0, 5.0), (2, 20.0, 15.0), (1, 10.0, 5.0)], n: 2, smooth: false }, Loft { at: Vec3 { x: 10.902745750923163, y: -3.766789877298727, z: -5.4435157562474465 }, h: 15.0, outlines: [(2, 20.0, 25.0), (2, 25.0, 25.0), (2, 10.0, 15.0)], n: 2, smooth: false }, None),
        ("loftloft 412", Loft { at: Vec3 { x: 0.0, y: 10.0, z: -5.0 }, h: 15.0, outlines: [(2, 30.0, 15.0), (2, 30.0, 15.0), (0, 10.0, 25.0)], n: 2, smooth: false }, Loft { at: Vec3 { x: 7.644773354280007, y: 16.320054180560383, z: -7.441613419717545 }, h: 5.0, outlines: [(0, 5.0, 25.0), (1, 30.0, 20.0), (1, 25.0, 15.0)], n: 3, smooth: false }, None),
        ("loftloft 415", Loft { at: Vec3 { x: -2.5, y: 7.5, z: 20.0 }, h: 15.0, outlines: [(1, 25.0, 30.0), (0, 10.0, 5.0), (2, 10.0, 10.0)], n: 2, smooth: false }, Loft { at: Vec3 { x: -6.746808104411331, y: 8.161976063529607, z: 17.94806561638004 }, h: 10.0, outlines: [(0, 30.0, 10.0), (1, 15.0, 15.0), (0, 30.0, 30.0)], n: 3, smooth: true }, None),
        ("loftloft 492", Loft { at: Vec3 { x: 3.2115718787588765, y: 6.395432022605312, z: 11.124032319945837 }, h: 10.0, outlines: [(1, 25.0, 30.0), (1, 10.0, 10.0), (1, 10.0, 20.0)], n: 3, smooth: false }, Loft { at: Vec3 { x: 3.470204971408034, y: 13.12249874840964, z: 9.273487024822288 }, h: 10.0, outlines: [(1, 5.0, 15.0), (0, 25.0, 10.0), (1, 10.0, 15.0)], n: 3, smooth: true }, None),
        ("loftloft 493", Loft { at: Vec3 { x: -9.09237182876145, y: 5.165810925211763, z: 4.676478287672032 }, h: 10.0, outlines: [(0, 20.0, 15.0), (0, 25.0, 10.0), (1, 25.0, 15.0)], n: 2, smooth: false }, Loft { at: Vec3 { x: -11.323879535818387, y: 12.42883590175235, z: 5.348648897512244 }, h: 15.0, outlines: [(1, 20.0, 20.0), (0, 30.0, 5.0), (0, 20.0, 30.0)], n: 3, smooth: false }, None),
        ("loftloft 508", Loft { at: Vec3 { x: 10.793573385014026, y: 5.849682354770898, z: 5.938311347092249 }, h: 15.0, outlines: [(1, 10.0, 20.0), (0, 30.0, 30.0), (0, 20.0, 30.0)], n: 2, smooth: false }, Loft { at: Vec3 { x: 16.760110837381667, y: 6.552394973122364, z: 4.740090405979616 }, h: 10.0, outlines: [(1, 20.0, 25.0), (0, 20.0, 5.0), (1, 20.0, 20.0)], n: 2, smooth: false }, None),
        ("loftloft 541", Loft { at: Vec3 { x: 7.8835175358690375, y: 0.1842330072505094, z: 14.312335352496397 }, h: 15.0, outlines: [(0, 10.0, 20.0), (1, 10.0, 30.0), (0, 30.0, 10.0)], n: 3, smooth: true }, Loft { at: Vec3 { x: 12.143136480027222, y: -7.078269401404257, z: 15.52125387015351 }, h: 15.0, outlines: [(1, 30.0, 5.0), (1, 15.0, 25.0), (2, 5.0, 20.0)], n: 3, smooth: false }, None),
        ("loftloft 579", Loft { at: Vec3 { x: -9.488697140117331, y: -2.2200240199122456, z: 16.246255409960828 }, h: 10.0, outlines: [(0, 15.0, 5.0), (0, 20.0, 10.0), (1, 20.0, 20.0)], n: 3, smooth: true }, Loft { at: Vec3 { x: -13.161715606946766, y: -8.169660569669965, z: 14.735482525970697 }, h: 10.0, outlines: [(1, 20.0, 10.0), (0, 30.0, 30.0), (1, 10.0, 10.0)], n: 3, smooth: false }, None),
        ("loftloft 580", Loft { at: Vec3 { x: -6.512173902192803, y: 5.2303944175289985, z: -5.037238671086388 }, h: 15.0, outlines: [(0, 5.0, 20.0), (0, 10.0, 5.0), (0, 30.0, 30.0)], n: 3, smooth: true }, Loft { at: Vec3 { x: -9.648141113900975, y: 8.168536713734799, z: -1.573923220981535 }, h: 5.0, outlines: [(0, 10.0, 5.0), (0, 10.0, 10.0), (0, 20.0, 15.0)], n: 3, smooth: false }, None),
        ("loftloft 586", Loft { at: Vec3 { x: 10.0, y: -2.5, z: 20.0 }, h: 10.0, outlines: [(0, 20.0, 30.0), (0, 30.0, 25.0), (0, 25.0, 5.0)], n: 2, smooth: false }, Loft { at: Vec3 { x: 3.1737892859850945, y: -3.1255526641002653, z: 15.704647890096707 }, h: 15.0, outlines: [(1, 15.0, 25.0), (1, 15.0, 5.0), (0, 30.0, 20.0)], n: 3, smooth: true }, None),
        ("loftloft 588", Loft { at: Vec3 { x: -9.468952285833796, y: 6.2544917160713345, z: 0.4775212754982123 }, h: 10.0, outlines: [(2, 10.0, 15.0), (2, 15.0, 15.0), (1, 25.0, 5.0)], n: 3, smooth: false }, Loft { at: Vec3 { x: -16.833531962305464, y: 13.991723743961192, z: 3.8211887886225586 }, h: 15.0, outlines: [(1, 20.0, 15.0), (0, 5.0, 20.0), (0, 20.0, 10.0)], n: 3, smooth: true }, None),
        ("loftloft 628", Loft { at: Vec3 { x: 5.545155224553915, y: 9.537600514462326, z: -5.122459069475786 }, h: 5.0, outlines: [(1, 5.0, 10.0), (0, 15.0, 30.0), (2, 25.0, 5.0)], n: 2, smooth: false }, Loft { at: Vec3 { x: 7.173419891599953, y: 1.6971299438410163, z: -0.763399603231468 }, h: 15.0, outlines: [(2, 5.0, 20.0), (2, 10.0, 30.0), (2, 25.0, 25.0)], n: 3, smooth: false }, None),
        ("loftloft 636", Loft { at: Vec3 { x: 3.418606549091666, y: 2.5658281504191365, z: 19.311000912085884 }, h: 10.0, outlines: [(0, 30.0, 5.0), (2, 15.0, 15.0), (2, 30.0, 5.0)], n: 2, smooth: false }, Loft { at: Vec3 { x: -0.11546328596425592, y: 1.9152824553621226, z: 21.131206903969904 }, h: 15.0, outlines: [(1, 30.0, 5.0), (1, 10.0, 25.0), (1, 15.0, 20.0)], n: 2, smooth: false }, None),
        ("loftloft 680", Loft { at: Vec3 { x: 5.0, y: -5.0, z: 15.0 }, h: 10.0, outlines: [(0, 30.0, 20.0), (0, 20.0, 10.0), (2, 20.0, 10.0)], n: 2, smooth: false }, Loft { at: Vec3 { x: -1.3622211870072114, y: -1.5578014107970706, z: 14.348323313614927 }, h: 5.0, outlines: [(1, 15.0, 5.0), (0, 5.0, 15.0), (1, 30.0, 25.0)], n: 3, smooth: false }, None),
        ("loftloft 694", Loft { at: Vec3 { x: -4.502929831949351, y: -8.066082311819226, z: -5.974192815426149 }, h: 5.0, outlines: [(1, 20.0, 20.0), (2, 10.0, 15.0), (0, 5.0, 10.0)], n: 2, smooth: false }, Loft { at: Vec3 { x: -1.0531261871986741, y: -3.9981342003695417, z: -11.928236363993154 }, h: 10.0, outlines: [(2, 20.0, 30.0), (2, 5.0, 10.0), (0, 25.0, 15.0)], n: 2, smooth: false }, None),
        ("loftloft 719", Loft { at: Vec3 { x: 7.704581964658479, y: 4.041337908274801, z: 19.930280121601214 }, h: 5.0, outlines: [(0, 20.0, 30.0), (0, 10.0, 10.0), (2, 20.0, 30.0)], n: 3, smooth: true }, Loft { at: Vec3 { x: 9.677238727904953, y: 10.716461191157535, z: 19.24167156738389 }, h: 10.0, outlines: [(0, 5.0, 30.0), (1, 25.0, 10.0), (2, 5.0, 10.0)], n: 2, smooth: false }, None),
        ("loftloft 724", Loft { at: Vec3 { x: -6.846310240577423, y: -5.225302859184885, z: 4.107123292293471 }, h: 10.0, outlines: [(0, 10.0, 5.0), (1, 30.0, 25.0), (0, 30.0, 25.0)], n: 3, smooth: false }, Loft { at: Vec3 { x: -11.946502314017405, y: -4.615604393989339, z: 9.663608867586928 }, h: 5.0, outlines: [(1, 30.0, 25.0), (0, 5.0, 25.0), (2, 10.0, 30.0)], n: 2, smooth: false }, None),
        ("loftloft 733", Loft { at: Vec3 { x: 10.0, y: 2.5, z: 10.0 }, h: 5.0, outlines: [(1, 15.0, 10.0), (1, 20.0, 20.0), (2, 10.0, 20.0)], n: 2, smooth: false }, Loft { at: Vec3 { x: 3.4002228231611173, y: 6.787470098860144, z: 11.531515473896956 }, h: 15.0, outlines: [(1, 20.0, 30.0), (0, 10.0, 10.0), (1, 30.0, 10.0)], n: 3, smooth: true }, None),
        ("loftloft 750", Loft { at: Vec3 { x: 0.0, y: 7.5, z: 15.0 }, h: 5.0, outlines: [(2, 5.0, 5.0), (2, 10.0, 15.0), (1, 15.0, 15.0)], n: 2, smooth: false }, Loft { at: Vec3 { x: 3.8286781679206907, y: -3.583273438361047, z: 15.680889441821558 }, h: 15.0, outlines: [(0, 5.0, 30.0), (1, 30.0, 30.0), (2, 10.0, 15.0)], n: 3, smooth: false }, None),
        ("loftloft 796", Loft { at: Vec3 { x: -9.576817096726938, y: -9.147991597952176, z: 11.277560979636045 }, h: 15.0, outlines: [(1, 25.0, 25.0), (1, 10.0, 10.0), (1, 30.0, 30.0)], n: 3, smooth: false }, Loft { at: Vec3 { x: -9.161185799534701, y: 7.215228760745236, z: 18.812935476254182 }, h: 10.0, outlines: [(2, 20.0, 15.0), (1, 10.0, 20.0), (0, 30.0, 15.0)], n: 3, smooth: false }, None),
        ("loftloft 811", Loft { at: Vec3 { x: 3.1100589728829533, y: -5.522390019524652, z: -3.7106302167861056 }, h: 10.0, outlines: [(1, 20.0, 25.0), (0, 20.0, 20.0), (0, 30.0, 15.0)], n: 2, smooth: false }, Loft { at: Vec3 { x: 2.0466842285527864, y: -9.439291230476691, z: -0.5697305238923018 }, h: 15.0, outlines: [(0, 30.0, 10.0), (1, 30.0, 5.0), (1, 20.0, 20.0)], n: 3, smooth: true }, None),
        ("loftloft 837", Loft { at: Vec3 { x: -2.636562255391385, y: 6.88060183389098, z: 11.198709163871857 }, h: 10.0, outlines: [(0, 5.0, 20.0), (1, 20.0, 25.0), (2, 25.0, 10.0)], n: 3, smooth: true }, Loft { at: Vec3 { x: -3.7541566995123175, y: 9.124357696712652, z: 9.887203014860226 }, h: 15.0, outlines: [(1, 20.0, 15.0), (1, 10.0, 30.0), (1, 30.0, 5.0)], n: 3, smooth: false }, None),
        ("loftloft 846", Loft { at: Vec3 { x: 11.024977735469196, y: 0.24753742254312705, z: 19.064666149643795 }, h: 15.0, outlines: [(1, 25.0, 25.0), (0, 10.0, 5.0), (1, 15.0, 5.0)], n: 2, smooth: false }, Loft { at: Vec3 { x: -5.987713776134314, y: -7.748399189243957, z: 10.16222613956417 }, h: 10.0, outlines: [(0, 15.0, 5.0), (1, 20.0, 30.0), (0, 10.0, 5.0)], n: 2, smooth: false }, None),
        ("loftloft 857", Loft { at: Vec3 { x: -1.0961710021996558, y: 3.5163038751472975, z: 18.96887821743219 }, h: 15.0, outlines: [(0, 15.0, 5.0), (0, 10.0, 25.0), (0, 25.0, 10.0)], n: 3, smooth: true }, Loft { at: Vec3 { x: 6.242169679777486, y: 11.32188429025673, z: 24.54709149869054 }, h: 15.0, outlines: [(2, 30.0, 30.0), (2, 30.0, 25.0), (1, 25.0, 20.0)], n: 2, smooth: false }, None),
        ("loftloft 876", Loft { at: Vec3 { x: -5.0, y: 7.5, z: 5.0 }, h: 10.0, outlines: [(0, 15.0, 25.0), (2, 10.0, 20.0), (1, 5.0, 20.0)], n: 2, smooth: false }, Loft { at: Vec3 { x: 2.161597177600493, y: 9.577663435878964, z: 3.084517003339042 }, h: 5.0, outlines: [(0, 15.0, 30.0), (0, 20.0, 15.0), (1, 15.0, 30.0)], n: 3, smooth: true }, None),
        ("loftloft 894", Loft { at: Vec3 { x: 7.9507134678053095, y: -10.654564259492265, z: 16.287263636866687 }, h: 10.0, outlines: [(1, 10.0, 5.0), (0, 15.0, 25.0), (1, 25.0, 5.0)], n: 2, smooth: false }, Loft { at: Vec3 { x: 8.932569290696446, y: 0.31859352309275857, z: 15.851860647801509 }, h: 15.0, outlines: [(1, 20.0, 10.0), (0, 15.0, 5.0), (1, 5.0, 20.0)], n: 3, smooth: true }, None),
        ("loftloft 900", Loft { at: Vec3 { x: 10.709729327518433, y: 7.838565806000174, z: -4.597063882488409 }, h: 5.0, outlines: [(0, 25.0, 5.0), (2, 5.0, 30.0), (0, 10.0, 20.0)], n: 3, smooth: true }, Loft { at: Vec3 { x: 18.41144517233119, y: 1.9291665080626164, z: -6.806690540805082 }, h: 15.0, outlines: [(1, 10.0, 15.0), (0, 25.0, 10.0), (0, 25.0, 20.0)], n: 2, smooth: false }, None),
        ("loftloft 918", Loft { at: Vec3 { x: -11.277461862354203, y: 3.7544835290932044, z: 14.748938386491231 }, h: 10.0, outlines: [(1, 25.0, 20.0), (0, 5.0, 15.0), (2, 5.0, 10.0)], n: 3, smooth: true }, Loft { at: Vec3 { x: -19.200928614937222, y: -4.103440398087742, z: 12.84232520417279 }, h: 5.0, outlines: [(1, 10.0, 20.0), (0, 5.0, 30.0), (0, 25.0, 15.0)], n: 3, smooth: true }, None),
        ("loftloft 929", Loft { at: Vec3 { x: -2.5, y: 5.0, z: 15.0 }, h: 15.0, outlines: [(1, 10.0, 30.0), (0, 25.0, 15.0), (1, 25.0, 15.0)], n: 2, smooth: false }, Loft { at: Vec3 { x: 0.618600294706555, y: 8.438080673483924, z: 9.96014584834273 }, h: 10.0, outlines: [(0, 10.0, 10.0), (1, 30.0, 20.0), (2, 15.0, 30.0)], n: 2, smooth: false }, None),
        ("loftloft 959", Loft { at: Vec3 { x: 3.5637787409542767, y: 4.700375161907788, z: -0.5354215826602574 }, h: 5.0, outlines: [(1, 25.0, 20.0), (0, 20.0, 15.0), (0, 30.0, 30.0)], n: 2, smooth: false }, Loft { at: Vec3 { x: -2.3039164617206165, y: 1.2956482900714477, z: -6.271459596724437 }, h: 10.0, outlines: [(1, 30.0, 30.0), (0, 15.0, 15.0), (0, 25.0, 30.0)], n: 3, smooth: true }, None),
        // Spline-vs-analytic volume mismatches of 1e-6 to 5e-6 (relative): the volume was
        // measured from the world origin, which a gap along a fitted edge moves it by; a
        // section edge ending a hair from its turn integrated a steep rise past the end; a
        // marched edge with many knots took one Gauss rule over several C1 spans; and two
        // branches meeting at a turn started 1e-7 mm apart.
        ("splines 179", Torus { at: Vec3 { x: 4.3, y: 3.8, z: -3.9 }, major: 8.0, minor: 3.0, tilt: Vec3 { x: 0.276172385369497, y: 0.276172385369497, z: 0.9205746178983235 } }, Torus { at: Vec3 { x: -7.7, y: -6.2, z: -3.9 }, major: 6.0, minor: 3.0, tilt: Vec3 { x: 0.406578556307363, y: 0.13552618543578768, z: 0.9035079029052513 } }, Some((false, true))),
        ("splines 0xd1ce 74", Torus { at: Vec3 { x: -7.7, y: 3.8, z: -3.9 }, major: 6.0, minor: 2.0, tilt: Vec3 { x: 0.276172385369497, y: 0.276172385369497, z: 0.9205746178983235 } }, Slot { at: Vec3 { x: -10.0, y: -2.5, z: -5.0 }, l: 20.0, w: 10.0, h: 5.0 }, Some((true, true))),
        ("splines 0xd1ce 84", Ball { at: Vec3 { x: 0.3, y: 7.8, z: -3.9 }, r: 8.0 }, Torus { at: Vec3 { x: 0.3, y: 7.8, z: -1.9 }, major: 10.0, minor: 1.5, tilt: Vec3 { x: -0.276172385369497, y: 0.276172385369497, z: 0.9205746178983235 } }, Some((true, false))),
        ("splines 0xd1ce 473", Torus { at: Vec3 { x: -3.7, y: -8.2, z: -3.9 }, major: 10.0, minor: 1.5, tilt: Vec3 { x: -0.14221363894199318, y: -0.28442727788398636, z: 0.9480909262799545 } }, Torus { at: Vec3 { x: 8.3, y: -4.2, z: -3.9 }, major: 6.0, minor: 3.0, tilt: Vec3 { x: 0.0, y: 0.0, z: 1.0 } }, Some((false, true))),
        // A ball 0.01 mm into a cylinder, its boundary circle 1.7e-3 mm outside the section
        // loop: the circle bends sharply in the ball's (u, v), its chords there crossed the
        // hole, and the gap test looked only inside each chord, not at the sample the hole
        // passes closest to (seed 0x42, PANDA_FUZZ=3000 near case 2305).
        ("near 0x42 2305", Cyl { at: Vec3 { x: 5.0, y: -2.5, z: 0.0 }, r: 3.0, h: 10.0 }, Ball { at: Vec3 { x: -0.9798175632887158, y: -2.8491158973518864, z: 5.0 }, r: 3.0 }, None),

        // The fuzz.rs loft cases: a plane (or cylinder) face tangent to a ruled loft along a
        // whole ruling. Refused with a 0.01 mm move that builds (`touch`), or built with the
        // solids kept touching along the ruling; 3711 and 3892 (a section where a third face
        // is tangent to both) build on all three ops (`tangent_rulings`).
        ("loft 1354", Rounded { at: v(10.0, 10.0, 0.0), w: 20.0, d: 25.0, h: 15.0, r: 2.5 }, loft(v(2.5, 7.5, 0.0), 5.0, (2, 30.0, 5.0), (0, 20.0, 30.0)), None),
        ("loft 2074", Rounded { at: v(-2.5, 2.5, -5.0), w: 15.0, d: 30.0, h: 20.0, r: 2.5 }, loft(v(2.5, 0.0, -5.0), 15.0, (2, 25.0, 10.0), (0, 10.0, 25.0)), None),
        ("loft 2104", Slot { at: v(-2.5, -2.5, 0.0), l: 20.0, w: 5.0, h: 20.0 }, loft(v(5.0, -7.5, -5.0), 10.0, (0, 15.0, 15.0), (2, 15.0, 30.0)), None),
        ("loft 2264", Rounded { at: v(-2.5, -7.5, 0.0), w: 10.0, d: 20.0, h: 20.0, r: 2.5 }, loft(v(-5.0, -2.5, 10.0), 10.0, (2, 10.0, 15.0), (1, 10.0, 10.0)), None),
        ("loft 2355", Slot { at: v(0.0, -2.5, 2.5), l: 30.0, w: 10.0, h: 20.0 }, loft(v(10.0, -5.0, 0.0), 15.0, (2, 15.0, 20.0), (1, 5.0, 15.0)), None),
        ("loft 2797", Rounded { at: v(-5.0, -2.5, 5.0), w: 15.0, d: 25.0, h: 10.0, r: 5.0 }, loft(v(-2.5, -5.0, 5.0), 15.0, (1, 20.0, 20.0), (2, 20.0, 20.0)), None),
        ("loft 3711", Lying { at: v(5.0, 7.5, 5.0), r: 5.0, l: 25.0, along_y: false }, loft(v(2.5, 2.5, -5.0), 15.0, (0, 30.0, 10.0), (2, 30.0, 25.0)), None),
        ("loft 3892", Lying { at: v(0.0, 0.0, 7.5), r: 7.5, l: 15.0, along_y: false }, loft(v(5.0, 7.5, -5.0), 15.0, (2, 25.0, 25.0), (1, 25.0, 5.0)), None),
        // Once known failures, fixed: mesh slivers on boundary runs decided by topology; marched runs along an edge joined; march ends on exact boundary points.
        ("loft 768", Cyl { at: v(2.5, -5.0, 0.0), r: 5.0, h: 15.0 }, loft(v(2.5, -7.5, 5.0), 10.0, (2, 15.0, 20.0), (0, 5.0, 20.0)), None),
        // Intersect: mesh not watertight
        ("loft 0xd1ce 74", Block { at: Vec3 { x: 2.5, y: -10.0, z: 5.0 }, w: 15.0, d: 25.0, h: 15.0 }, Loft { at: Vec3 { x: -10.0, y: 2.5, z: 10.0 }, h: 15.0, outlines: [(1, 30.0, 30.0), (1, 25.0, 25.0), (0, 20.0, 20.0)], n: 2, smooth: false }, None),
        // Intersect: boolean produced an invalid body: edge 1 is used by 1 coedges (a closed solid needs 2); edge 3 is u
        ("loft 0xd1ce 205", Block { at: Vec3 { x: 0.0, y: -7.5, z: 2.5 }, w: 10.0, d: 10.0, h: 20.0 }, Loft { at: Vec3 { x: 10.0, y: -2.5, z: 20.0 }, h: 10.0, outlines: [(1, 10.0, 20.0), (0, 25.0, 15.0), (2, 10.0, 20.0)], n: 2, smooth: false }, None),
        // Intersect: mesh not watertight
        ("loftloft 0xd1ce 235", Loft { at: Vec3 { x: 5.0, y: 10.0, z: 0.0 }, h: 10.0, outlines: [(1, 15.0, 30.0), (2, 25.0, 30.0), (0, 15.0, 5.0)], n: 2, smooth: false }, Loft { at: Vec3 { x: 10.522839717713541, y: 3.0475432102646156, z: 2.495055776496102 }, h: 15.0, outlines: [(0, 5.0, 25.0), (1, 25.0, 15.0), (1, 15.0, 15.0)], n: 3, smooth: false }, None),
        // Intersect: boolean produced an invalid body: edge 4 is used by 1 coedges (a closed solid needs 2); edge 34 is 
        ("loft 0xd1ce 306", Rounded { at: Vec3 { x: 2.5, y: -2.5, z: -5.0 }, w: 10.0, d: 10.0, h: 10.0, r: 5.0 }, Loft { at: Vec3 { x: -7.5, y: -10.0, z: -5.0 }, h: 5.0, outlines: [(2, 30.0, 20.0), (0, 25.0, 5.0), (0, 10.0, 25.0)], n: 2, smooth: false }, None),
        // Union: mesh not watertight
        ("loftloft 0xd1ce 488", Loft { at: Vec3 { x: 0.0, y: 10.0, z: 0.0 }, h: 10.0, outlines: [(2, 30.0, 30.0), (2, 15.0, 30.0), (2, 20.0, 25.0)], n: 2, smooth: false }, Loft { at: Vec3 { x: 0.9928310341721023, y: 12.51684534083161, z: 2.794212503157322 }, h: 10.0, outlines: [(1, 25.0, 10.0), (1, 10.0, 10.0), (0, 25.0, 30.0)], n: 2, smooth: false }, None),
        // Fixed by keeping a section piece only where it lies on both its faces:
        // Union: could not rebuild face b.bottom: edges cross without a shared vertex near Vec3 { x: -2.878829252754432,
        ("splines 0xd1ce 42", Blob { at: Vec3 { x: -1.1919227650329107, y: 2.811208632726137, z: 0.48129889412135274 }, s: 0.7339480930182571, h: 8.081441750524403, k: 1 }, Blob { at: Vec3 { x: 4.583991038721777, y: 5.0185701995869465, z: 1.374854293159359 }, s: 1.2767469296485277, h: 16.80753855062665, k: 2 }, None),
    ];
    let failures = run_cases(&cases);
    assert!(failures.is_empty(), "{} failed:\n{}", failures.len(), failures.join("\n"));
}

type TwinCase = (&'static str, Shape, Shape, Option<(bool, bool)>);

/// Checks each case on 4 threads; the last field, when set, puts both operands in spline
/// form (with those curve flags) and compares with the analytic twin. Returns the failures.
fn run_cases(cases: &[TwinCase]) -> Vec<String> {
    let failures = std::sync::Mutex::new(Vec::new());
    let next = std::sync::atomic::AtomicUsize::new(0);
    std::thread::scope(|s| {
        for _ in 0..4 {
            s.spawn(|| {
                while let Some((why, sa, sb, curves)) = cases.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) {
                    // `PANDA_CASE=name` runs only the cases whose name contains it.
                    if std::env::var("PANDA_CASE").is_ok_and(|only| !why.contains(only.as_str())) {
                        continue;
                    }
                    let (Some(a), Some(b)) = (sa.body("a"), sb.body("b")) else {
                        failures.lock().unwrap().push(format!("{why}: an operand no longer builds"));
                        continue;
                    };
                    let (a, b, twin) = match *curves {
                        Some((ca, cb)) => (panda_kernel::as_splines(&a, ca), panda_kernel::as_splines(&b, cb), Some((a, b))),
                        None => (a, b, None),
                    };
                    let c = Case { family: Family::Pairs, seed: 0, index: 0, a, b, twin, what: format!("{sa:?} with {sb:?}") };
                    match check_case(&c) {
                        Outcome::Ok => {}
                        Outcome::Refused(r) => eprintln!("refused {why}: {r}"),
                        Outcome::Failed(e) => failures.lock().unwrap().push(format!("{why}: {e}\n    {}", c.what)),
                    }
                }
            });
        }
    });
    failures.into_inner().unwrap()
}

/// Cases that still fail, kept so they are not lost: `cargo test --release -p panda-kernel
/// fuzz_regressions:: -- --ignored`. Move each to the tests above once it passes.
/// - loftloft 539: a hole in the mesh where a smooth loft's bottom cap meets the other loft's
///   side and a rounded corner (the B-rep is valid).
/// - Cases from a nightly run at seed 0xd1ce: lofts and loft pairs (edges used once,
///   meshes not watertight).
#[test]
#[ignore]
fn known_failures() {
    let v = |x, y, z| Vec3 { x, y, z };
    let loft = |at: Vec3, h: f64, o0: (u8, f64, f64), o1: (u8, f64, f64)| Loft { at, h, outlines: [o0, o1, (0, 0.0, 0.0)], n: 2, smooth: false };
    let cases: Vec<TwinCase> = vec![
        ("loftloft 539", Loft { at: Vec3 { x: -9.77550854627902, y: -1.7575369800298957, z: 14.021871883589947 }, h: 5.0, outlines: [(1, 20.0, 10.0), (2, 5.0, 30.0), (2, 20.0, 25.0)], n: 3, smooth: true }, Loft { at: Vec3 { x: -6.422980147042443, y: 0.4039117128302807, z: 8.549415790401063 }, h: 10.0, outlines: [(2, 30.0, 30.0), (1, 25.0, 5.0), (1, 5.0, 10.0)], n: 3, smooth: true }, None),
        // From a fuzz_nightly run, --ops 9000 --seed 0xd1ce (replay with --case family:index).
        // Intersect: boolean produced an invalid body: edge 1 is used by 1 coedges (a closed solid needs 2); edge 2 is u
        ("loftloft 0xd1ce 224", Loft { at: Vec3 { x: 0.6065561399227146, y: -2.224549748951244, z: 21.0645824754374 }, h: 15.0, outlines: [(2, 25.0, 15.0), (2, 5.0, 15.0), (2, 20.0, 5.0)], n: 3, smooth: true }, Loft { at: Vec3 { x: 2.4166782628747576, y: -8.606494658518352, z: 16.654394968791294 }, h: 10.0, outlines: [(2, 20.0, 20.0), (2, 25.0, 5.0), (1, 5.0, 10.0)], n: 3, smooth: false }, None),
        // Union: mesh not watertight
        ("loftloft 0xd1ce 474", Loft { at: Vec3 { x: 9.097884156428304, y: 10.425863710755563, z: 0.8131747176904114 }, h: 10.0, outlines: [(1, 5.0, 15.0), (0, 30.0, 15.0), (2, 30.0, 30.0)], n: 3, smooth: true }, Loft { at: Vec3 { x: 4.855317371828562, y: 17.400109638379654, z: -0.3472126727129152 }, h: 15.0, outlines: [(2, 5.0, 25.0), (1, 25.0, 20.0), (2, 30.0, 10.0)], n: 3, smooth: false }, None),
    ];
    let failures = run_cases(&cases);
    assert!(failures.is_empty(), "{} of {} still fail:\n{}", failures.len(), cases.len(), failures.join("\n"));
}
