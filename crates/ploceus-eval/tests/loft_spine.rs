//! Lofts along a spine: `loft(a, b, along: path(…))`. The outlines stand square to the path
//! and change with distance along it, so a round outline's tube has volume (Pappus, with the
//! section's centroid on the path) the integral of its area along the path: equal circles
//! give pi r^2 L, a circle shrinking linearly pi L (r0^2 + r0 r1 + r1^2) / 3. The end faces
//! are the outlines, square to the path at its ends.

use ploceus_eval::{Model, evaluate};
use ploceus_geom::Surface;
use ploceus_kernel::FaceId;
use std::f64::consts::PI;

const PATH: &str = "path([0, 0, 0], [0, 0, 40], [40, 0, 40], r: 20)";

fn rendered(m: &Model, src: &str) -> String {
    m.diags.iter().map(|d| d.render(src, "t.weave")).collect()
}
fn clean(src: &str) -> Model {
    let m = evaluate(src);
    assert_eq!(m.errors(), 0, "{}", rendered(&m, src));
    let b = m.parts[0].body.as_ref().expect("body");
    assert!(ploceus_kernel::check(b).problems.is_empty(), "{:?}", ploceus_kernel::check(b).problems);
    m
}
fn volume(m: &Model) -> f64 {
    ploceus_kernel::mass_props(m.parts[0].body.as_ref().unwrap()).volume
}
fn fails_with(src: &str, code: &str, want: &str) {
    let m = evaluate(src);
    let r = rendered(&m, src);
    assert!(m.errors() > 0 && r.contains(code) && r.contains(want), "wanted {code} {want:?}:\n{r}");
}

/// The path's length: two straight legs of 20 and a quarter turn of radius 20.
fn length() -> f64 {
    40.0 + PI * 10.0
}

#[test]
fn equal_circles_along_a_bent_path_are_a_sweep() {
    let m = clean(&format!("part p material PLA {{\n  tube = loft(circle(d: 20), circle(d: 20), along: {PATH})\n}}\n"));
    let want = PI * 100.0 * length();
    assert!((volume(&m) - want).abs() < 1e-5 * want, "{} != {want}", volume(&m));
}

#[test]
fn a_circle_shrinking_along_the_path() {
    let m = clean(&format!("part p material PLA {{\n  horn = loft(circle(d: 20), circle(d: 10), along: {PATH})\n}}\n"));
    let want = PI * length() * (100.0 + 50.0 + 25.0) / 3.0;
    assert!((volume(&m) - want).abs() < 1e-5 * want, "{} != {want}", volume(&m));
    // The ends: the bottom flat on the face (normal -z) at the origin, the top square to the
    // path's last leg (+x) at its end.
    let b = m.parts[0].body.as_ref().unwrap();
    for (role, n, at) in [("bottom", [0.0, 0.0, -1.0], [0.0, 0.0, 0.0]), ("top", [1.0, 0.0, 0.0], [40.0, 0.0, 40.0])] {
        let f = (0..b.faces.len()).map(|i| FaceId(i as u32)).find(|&f| b.faces[f.ix()].tag.role == role).expect(role);
        let Surface::Plane { frame } = b.surface_of(f) else { panic!("{role} is flat") };
        let z = if b.faces[f.ix()].sense { frame.z } else { -frame.z };
        assert!((z.x - n[0]).abs() + (z.y - n[1]).abs() + (z.z - n[2]).abs() < 1e-6, "{role}: {z:?}");
        let o = frame.origin;
        assert!((o.x - at[0]).abs() + (o.y - at[1]).abs() + (o.z - at[2]).abs() < 1e-6, "{role}: {o:?}");
        let s = m.parts[0].features[0].summary.clone();
        assert!(s.contains("along path of 3 points"), "{s}");
    }
}

#[test]
fn outlines_placed_along_the_path() {
    // Square to round to hex, smooth through all three, the middle one at 30 mm along.
    clean(&format!("part p material PLA {{\n  grip = loft(rect(20, 14, r: 3), circle(d: 16), hex(af: 12), along: {PATH}, at: [0, 30, {}])\n}}\n", length()));
    // A square standing part way along, the rest of the path unused.
    let m = clean("part p material PLA {\n  neck = loft(circle(d: 20), rect(10, 10), along: path([0, 0, 0], [0, 0, 30], [30, 0, 60], [30, 0, 90], r: 12), at: [0, 50])\n}\n");
    assert!(volume(&m) > 50.0 * 100.0 && volume(&m) < 50.0 * PI * 100.0);
}

#[test]
fn lofts_along_paths_that_cannot_be() {
    fails_with(&format!("part p material PLA {{\n  t = loft(circle(d: 20), circle(d: 10), along: {PATH}, h: 30)\n}}\n"), "E0575", "not `h:`");
    fails_with(&format!("part p material PLA {{\n  t = loft(circle(d: 20), circle(d: 10), along: {PATH}, at: [20, 10])\n}}\n"), "E0575", "must go up");
    fails_with(&format!("part p material PLA {{\n  t = loft(circle(d: 20), circle(d: 10), along: {PATH}, at: [0, 500])\n}}\n"), "E0575", "its length");
    fails_with("part p material PLA {\n  t = loft(circle(d: 50), circle(d: 10), along: path([0, 0, 0], [0, 0, 40], [40, 0, 40], r: 10))\n}\n", "E0520", "bends tighter");
}

/// A rail the outline reaches all along: equal circles with a straight rail leaning out
/// from radius 10 to 15 make the frustum, pi h (r0^2 + r0 r1 + r1^2) / 3.
#[test]
fn a_rail_makes_a_frustum_of_equal_circles() {
    let m = clean("part p material PLA {\n  cone = loft(circle(d: 20), circle(d: 20), h: 40, rail: path([10, 0, 0], [15, 0, 40]))\n}\n");
    let want = PI * 40.0 * (100.0 + 150.0 + 225.0) / 3.0;
    assert!((volume(&m) - want).abs() < 1e-5 * want, "{} != {want}", volume(&m));
    let s = &m.parts[0].features[0].summary;
    assert!(s.contains("guided by a rail"), "{s}");
}

/// A bottle whose shoulder follows a curved rail: the rail lies on the side all along.
#[test]
fn a_rail_lies_on_the_side() {
    let m = clean("part p material PLA {\n  bottle = loft(circle(d: 30), rect(20, 20, r: 4), h: 60, rail: path([15, 0, 0], [18, 0, 25], [10, 0, 60], smooth: true))\n}\n");
    let b = m.parts[0].body.as_ref().unwrap();
    let rail = ploceus_geom::SplineCurve::interpolate(&[ploceus_geom::v3(15.0, 0.0, 0.0), ploceus_geom::v3(18.0, 0.0, 25.0), ploceus_geom::v3(10.0, 0.0, 60.0)], false);
    let sides: Vec<FaceId> = (0..b.faces.len()).map(|i| FaceId(i as u32)).filter(|&f| b.faces[f.ix()].tag.role != "top" && b.faces[f.ix()].tag.role != "bottom").collect();
    let (t0, t1) = rail.domain();
    let mut worst: f64 = 0.0;
    for k in 1..20 {
        let p = rail.eval(t0 + (t1 - t0) * k as f64 / 20.0);
        let d = sides.iter().map(|&f| {
            let s = b.surface_of(f);
            let uv = s.project(p);
            s.eval(uv.x, uv.y).distance(p)
        }).fold(f64::INFINITY, f64::min);
        worst = worst.max(d);
    }
    assert!(worst < 2e-3, "the rail strays {worst} mm from the side");
}

#[test]
fn rails_that_cannot_be() {
    fails_with("part p material PLA {\n  t = loft(circle(d: 20), circle(d: 20), h: 60, rail: path([10, 0, 0], [10, 0, 20]))\n}\n", "E0520", "rail");
    fails_with("part p material PLA {\n  t = loft(circle(d: 20), circle(d: 20), at: [[0, 0, 0], [5, 0, 30]], rail: path([10, 0, 0], [10, 0, 30]))\n}\n", "E0575", "heights");
}

#[test]
fn refusals_whose_fix_builds() {
    // Distances that do not go up: the fix gives one per outline, and it builds.
    let src = "part p material PLA {\n  body = loft(circle(d: 20), rect(10, 10), along: path([0, 0, 0], [0, 0, 40], [40, 0, 40], r: 20), at: [-5, 60])\n}\n";
    fails_with(src, "E0575", "must go up");
    let m = evaluate(src);
    let r = rendered(&m, src);
    let fix = r.lines().find(|l| l.contains("= idea:")).expect("fix");
    let at = fix.split('`').nth(1).expect("the at to write");
    clean(&src.replace("at: [-5, 60]", at));
    // One rail per loft: a second is named as such.
    fails_with(
        "part p material PLA {\n  body = loft(circle(d: 40), circle(d: 20), h: 80, rail: path([20, 0, 0], [26, 0, 30], [10, 0, 80], smooth: true), rail: path([-20, 0, 0], [-26, 0, 30], [-10, 0, 80], smooth: true))\n}\n",
        "E0321",
        "takes `rail:` once",
    );
}
