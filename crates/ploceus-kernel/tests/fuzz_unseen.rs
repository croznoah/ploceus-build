//! Hand-made cases outside the fuzz generators' grids, written to check the fuzz families'
//! claims on inputs they never produced: planes through other rulings of lofts, near gaps
//! between the generator's steps, and tangencies the near family does not make (a torus
//! lying on a plane, crossed cylinders touching at a point). Each must give valid solids
//! obeying the volume identities, or a refusal in plain words.

#[path = "support/fuzzgen.rs"]
mod fuzzgen;
use fuzzgen::Shape::*;
use fuzzgen::*;
use ploceus_geom::Vec3;

fn v(x: f64, y: f64, z: f64) -> Vec3 {
    Vec3 { x, y, z }
}

/// Runs the cases; returns the refusals. Panics on any failure.
fn check(cases: &[(&str, Shape, Shape)]) -> Vec<String> {
    let mut failures = Vec::new();
    let mut refused = Vec::new();
    for (why, sa, sb) in cases {
        let (Some(a), Some(b)) = (sa.body("a"), sb.body("b")) else {
            failures.push(format!("{why}: an operand does not build"));
            continue;
        };
        let c = Case { family: Family::Pairs, seed: 0, index: 0, a, b, twin: None, what: format!("{sa:?} with {sb:?}") };
        match std::panic::catch_unwind(|| check_case(&c)) {
            Err(_) => failures.push(format!("{why}: panicked")),
            Ok(Outcome::Ok) => {}
            Ok(Outcome::Refused(r)) => refused.push(format!("{why}: {r}")),
            Ok(Outcome::Failed(e)) => failures.push(format!("{why}: {e}\n    {}", c.what)),
        }
    }
    for r in &refused {
        eprintln!("refused {r}");
    }
    assert!(failures.is_empty(), "{} failed:\n{}", failures.len(), failures.join("\n"));
    refused
}

/// Planes through rulings of ruled lofts other than case 422's: circle to rectangle and
/// back, cut through the middle each way, and a smooth loft cut along its symmetry plane.
#[test]
fn planes_through_loft_rulings() {
    let refused = check(&[
        ("circle to wide rect, y = 0", Block { at: v(0.0, -5.0, -2.0), w: 40.0, d: 10.0, h: 20.0 }, Loft { at: v(0.0, 0.0, 0.0), h: 10.0, outlines: [(2, 10.0, 10.0), (0, 20.0, 10.0), (0, 0.0, 0.0)], n: 2, smooth: false }),
        ("circle to wide rect, x = 0", Block { at: v(-10.0, 0.0, -2.0), w: 20.0, d: 40.0, h: 20.0 }, Loft { at: v(0.0, 0.0, 0.0), h: 10.0, outlines: [(2, 10.0, 10.0), (0, 20.0, 10.0), (0, 0.0, 0.0)], n: 2, smooth: false }),
        ("rect to circle, y = 0", Block { at: v(0.0, 7.5, 2.5), w: 40.0, d: 15.0, h: 20.0 }, Loft { at: v(0.0, 0.0, 5.0), h: 15.0, outlines: [(0, 20.0, 15.0), (2, 15.0, 15.0), (0, 0.0, 0.0)], n: 2, smooth: false }),
        ("rounded rect to circle, slot", Slot { at: v(0.0, 4.0, 0.0), l: 30.0, w: 8.0, h: 20.0 }, Loft { at: v(0.0, 0.0, 5.0), h: 10.0, outlines: [(1, 20.0, 20.0), (2, 10.0, 10.0), (0, 0.0, 0.0)], n: 2, smooth: false }),
        ("three-section ruled loft, y = 0", Block { at: v(0.0, -10.0, 0.0), w: 40.0, d: 20.0, h: 30.0 }, Loft { at: v(0.0, 0.0, 5.0), h: 20.0, outlines: [(2, 10.0, 10.0), (0, 20.0, 20.0), (2, 15.0, 15.0)], n: 3, smooth: false }),
        ("smooth loft, x = 0", Block { at: v(10.0, 0.0, 0.0), w: 20.0, d: 40.0, h: 30.0 }, Loft { at: v(0.0, 0.0, 5.0), h: 20.0, outlines: [(2, 10.0, 10.0), (0, 20.0, 20.0), (2, 15.0, 15.0)], n: 3, smooth: true }),
    ]);
    assert!(refused.is_empty(), "lofts cut along rulings should build: {refused:?}");
}

/// Near gaps between the near family's steps (2e-5, 5e-5, 2e-4, 5e-3 mm), and tangencies it
/// does not make.
#[test]
fn near_gaps_and_tangencies_off_the_generator() {
    let block = Block { at: v(0.0, 0.0, 0.0), w: 20.0, d: 15.0, h: 10.0 };
    let lab = |what: &str, d: f64| -> &'static str { Box::leak(format!("{what}, {d:e} mm").into_boxed_str()) };
    let mut cases = Vec::new();
    for d in [2e-5, -2e-5, 5e-5, -5e-5, 2e-4, -2e-4, 5e-3, -5e-3] {
        cases.push((lab("block on block", d), block, Block { at: v(2.5, 1.0, 10.0 + d), w: 10.0, d: 5.0, h: 5.0 }));
        cases.push((lab("ball inside ball", d), Ball { at: v(0.3, 0.2, 0.1), r: 6.0 }, Ball { at: v(0.3 + 3.0 + d, 0.2, 0.1), r: 3.0 }));
        // A torus lying flat on the top: tangent along a whole circle.
        cases.push((lab("torus on plane", d), block, Torus { at: v(0.0, 0.0, 12.0 + d), major: 6.0, minor: 2.0, tilt: Vec3::Z }));
        // Crossed cylinders touching at one point.
        cases.push((lab("crossed cylinders", d), Cyl { at: v(0.0, 0.0, 0.0), r: 5.0, h: 10.0 }, Lying { at: v(8.0 + d, 0.0, 5.0), r: 3.0, l: 20.0, along_y: true }));
        cases.push((lab("ball on torus", d), Torus { at: v(0.0, 0.0, 0.0), major: 8.0, minor: 2.0, tilt: Vec3::Z }, Ball { at: v(0.0, 0.0, 0.0), r: 6.0 - d }));
    }
    let refused = check(&cases);
    // Refusals only where the faces are within a few tolerances.
    for r in &refused {
        let gap: f64 = r.split(", ").nth(1).and_then(|x| x.split(' ').next()).and_then(|x| x.parse().ok()).unwrap();
        assert!(gap.abs() < 1e-4, "refused at a gap the kernel can resolve: {r}");
    }
}
