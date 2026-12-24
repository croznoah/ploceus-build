//! Sweeps, lofts, spline outlines, drafts and threads from source text, against closed forms.

use ploceus_eval::{Model, evaluate};
use std::f64::consts::PI;

fn volume(m: &Model, part: &str) -> f64 {
    let p = m.parts.iter().find(|p| p.name == part).expect("part");
    ploceus_kernel::mass_props(p.body.as_ref().expect("body")).volume
}
fn rendered(m: &Model, src: &str) -> String {
    m.diags.iter().map(|d| d.render(src, "t.weave")).collect()
}
fn close(a: f64, b: f64) {
    assert!((a - b).abs() <= 1e-7 * b.abs().max(1.0), "{a} != {b}");
}
fn clean(src: &str) -> Model {
    let m = evaluate(src);
    assert_eq!(m.errors(), 0, "{}", rendered(&m, src));
    m
}

#[test]
fn sweeps_along_paths() {
    // A rounded rectangle along a path with two rounded corners: area x path length.
    let src = "part p material PLA {\n  base = box(60, 40, h: 10)\n  handle = add sweep(rect(8, 4, r: 1), along: path([0, 0, 0], [0, 0, 20], [30, 0, 20], r: 6)) on base.top at {x: -20}\n  knob = add cylinder(d: 6, h: 4) on handle.top\n}\n";
    let m = clean(src);
    let area = 32.0 - (4.0 - PI);
    let len = 20.0 + 30.0 - 12.0 + PI / 2.0 * 6.0;
    close(volume(&m, "p"), 24000.0 + area * len + PI * 9.0 * 4.0);
    // A circle round a quarter arc (Pappus), and a spring.
    let src = "part p material PLA {\n  base = sweep(circle(d: 4), along: arc(r: 20, angle: 90))\n}\npart s material PLA {\n  base = sweep(circle(d: 2), along: helix(d: 16, pitch: 5, turns: 4))\n}\n";
    let m = clean(src);
    close(volume(&m, "p"), PI * 4.0 * (PI / 2.0 * 20.0));
    let helix = 4.0 * (PI * PI * 256.0 + 25.0).sqrt();
    let v = volume(&m, "s");
    assert!((v - PI * helix).abs() < 1e-6 * v, "{v} vs {}", PI * helix);
    let d = ploceus_eval::digest(&m, src, "t.weave");
    assert!(d.contains("sweep circle d2 along helix d16 pitch 5 x4 turns"), "{d}");
}

#[test]
fn lofts_and_spline_outlines() {
    let src = "part p material PLA {\n  base = loft(rect(30, 20), rect(20, 10), h: 15)\n  cap = add loft(circle(d: 8), circle(d: 6), h: 6) on base.top\n  hole = cut cylinder(d: 3, depth: 4) on cap.top\n}\npart q material PLA {\n  base = spline([0, 0], [30, -4], [42, 12], [25, 30], [5, 22], h: 8)\n  bore = cut cylinder(d: 8) on base.top at {x: 20, y: 10} through\n}\n";
    let m = clean(src);
    let prismatoid = 15.0 / 6.0 * (600.0 + 4.0 * 375.0 + 200.0);
    let frustum = PI * 6.0 / 3.0 * (16.0 + 12.0 + 9.0);
    close(volume(&m, "p"), prismatoid + frustum - PI * 2.25 * 4.0);
    let q = volume(&m, "q") + PI * 16.0 * 8.0;
    assert!((q / 8.0 - 1249.434089).abs() < 1e-5, "{}", q / 8.0);
}

/// Lofts whose sides lean out over the face below from a cap edge lying on it (a rounded
/// top over a sharp foot), or whose cap runs past that face's edge: the sides touch the face
/// only along the cap's edge, they do not cross it.
#[test]
fn lofts_leaning_over_the_face_below() {
    for (base, base_vol, loft, at) in [
        ("box(40, 40, h: 10)", 16000.0, "loft(rect(20, 10), rect(20, 20, r: 6), h: 15)", "{x: 0}"),
        ("box(40, 40, h: 10)", 16000.0, "loft(rect(40, 20), rect(20, 20, r: 6), h: 15)", "{x: 5, y: 5}"),
        ("box(40, 40, h: 10)", 16000.0, "loft(circle(d: 40), rect(50, 25), h: 15)", "{x: 5, y: 5}"),
        ("cylinder(d: 40, h: 10)", PI * 4000.0, "loft(circle(d: 30), rect(40, 20), h: 15)", "{x: 5, y: 5}"),
    ] {
        let src = format!("part a material PLA {{\n  base = {base}\n  top = add {loft} on base.top at {at}\n}}\npart b material PLA {{\n  body = {loft}\n}}\n");
        let m = clean(&src);
        close(volume(&m, "a"), base_vol + volume(&m, "b"));
    }
}

#[test]
fn drafted_features() {
    let t = 3f64.to_radians().tan();
    let src = "part p material PLA {\n  base = box(60, 40, h: 10)\n  boss = add box(20, 15, h: 12) on base.top draft 3\n  well = cut cylinder(d: 8, depth: 6) on base.top at {x: -20, y: -10} draft 3\n}\n";
    let m = clean(src);
    let (o, h) = (12.0 * t, 12.0);
    let boss = h / 6.0 * (300.0 + 4.0 * (20.0 - o) * (15.0 - o) + (20.0 - 2.0 * o) * (15.0 - 2.0 * o));
    let r1 = 4.0 - 6.0 * t;
    let well = PI * 6.0 / 3.0 * (16.0 + 4.0 * r1 + r1 * r1);
    close(volume(&m, "p"), 24000.0 + boss - well);
    let d = ploceus_eval::digest(&m, src, "t.weave");
    assert!(d.contains("draft 3"), "{d}");
    // Planes stay planes: a later feature stands on the drafted top.
    let src2 = "part p material PLA {\n  base = box(60, 40, h: 10)\n  boss = add box(20, 15, h: 12) on base.top draft 3\n  pin = add cylinder(d: 4, h: 3) on boss.top\n}\n";
    clean(src2);
}

#[test]
fn cosmetic_threads() {
    let src = "part p material PLA {\n  base = box(20, 20, h: 10)\n  tap = cut thread(M6, depth: 8) on base.top\n  stud = add thread(M4, l: 8) on base.bottom\n}\n";
    let m = clean(src);
    let minor = 6.0 - 1.082532 * 1.0;
    close(volume(&m, "p"), 4000.0 - PI * minor * minor / 4.0 * 8.0 + PI * 4.0 * 8.0);
    let d = ploceus_eval::digest(&m, src, "t.weave");
    assert!(d.contains("thread M6 (cosmetic: no helix)"), "{d}");
}

#[test]
fn freeform_mistakes_get_fixes() {
    let cases = [
        ("x = add sweep(circle(d: 50), along: arc(r: 10, angle: 90)) on base.top", "bends tighter"),
        ("x = add loft(rect(10, 10), h: 5) on base.top", "at least two outlines"),
        ("x = add thread(M7, l: 5) on base.top", "ISO metric sizes"),
        ("x = add box(10, 10, h: 5) on base.top draft 50", "at most 30 degrees"),
        ("x = add sweep(box(4, 4), along: path([0, 0, 0], [0, 0, 10], [10, 0, 10])) on base.top", "sharp corner"),
        ("x = add spline([0, 0], [10, 0], h: 3) on base.top", "at least 3 points"),
        ("x = add sweep(circle(d: 2), along: box(3, 3)) on base.top", "runs along a path"),
        ("x = add revolve(spline([0, 0], [5, 0], [3, 4])) on base.top", ""),
    ];
    for (line, want) in cases {
        let src = format!("part p material PLA {{\n  base = box(20, 20, h: 5)\n  {line}\n}}\n");
        let m = evaluate(&src);
        let r = rendered(&m, &src);
        assert!(m.errors() + m.diags.len() > 0 && r.contains(want), "{line}:\n{r}");
    }
}

/// Loft sides that are cylinders, cones or planes get those forms, and a ruled loft creases
/// (a face per band): a hole cut along the cylindrical band meets it as a cylinder.
#[test]
fn lofts_keep_analytic_faces() {
    let kinds = |m: &Model, part: &str| {
        let b = m.parts.iter().find(|p| p.name == part).unwrap().body.as_ref().unwrap();
        let mut k: Vec<&str> = b.faces.iter().map(|f| b.surfaces[f.surface.ix()].kind()).collect();
        k.sort();
        k
    };
    let src = "part a material PLA {\n  t = loft(circle(d: 16), circle(d: 16), h: 12.5)\n}\npart b material PLA {\n  t = loft(circle(d: 16), circle(d: 30), h: 20) at {x: 50}\n}\npart c material PLA {\n  t = loft(rect(30, 20), rect(20, 10), h: 15) at {x: 100}\n}\n";
    let m = clean(src);
    assert_eq!(kinds(&m, "a"), ["cylinder", "plane", "plane"]);
    assert_eq!(kinds(&m, "b"), ["cone", "plane", "plane"]);
    assert!(kinds(&m, "c").iter().all(|&k| k == "plane"), "{:?}", kinds(&m, "c"));
    close(volume(&m, "a"), PI * 64.0 * 12.5);
    close(volume(&m, "b"), PI * 20.0 / 3.0 * (64.0 + 225.0 + 120.0));
    // Prismatoid: h / 6 (bottom + 4 middle + top), the middle 25 x 15.
    close(volume(&m, "c"), 15.0 / 6.0 * (600.0 + 4.0 * 375.0 + 200.0));
    // The mouth runs along the loft's straight band: cutting it changes nothing.
    let cav = "part p material PLA {\n  body = box(40, 40, h: 60)\n  MOUTH\n  cav = cut loft(circle(d: 16), circle(d: 16), rect(36, 36, r: 6), at: [0, 12.5, 40], ruled: true) on body.top\n}\n";
    let with = cav.replace("MOUTH", "mouth = cut cylinder(d: 16, depth: 13) on body.top");
    let without = cav.replace("  MOUTH\n", "");
    close(volume(&clean(&with), "p"), volume(&clean(&without), "p"));
}

#[test]
fn shells_of_sweeps_and_lofts() {
    // A tube swept along a path with a round bend, open at both ends: radii 10 and 8.5
    // along the path (Pappus).
    let src = "part tube material PLA {\n  body = sweep(circle(d: 20), along: path([0, 0, 0], [0, 0, 40], [50, 0, 40], r: 20))\n  walls = shell body.bottom, body.top 1.5\n}\n";
    let m = clean(src);
    let len = 20.0 + PI * 10.0 + 30.0;
    close(volume(&m, "tube"), PI * (100.0 - 72.25) * len);
    // A loft that is really a cone frustum, open at the top.
    let src = "part cup material PLA {\n  body = loft(circle(d: 40), circle(d: 20), h: 30)\n  walls = shell body.top 2\n}\n";
    let m = clean(src);
    let shift = 2.0 * (1.0f64 + 1.0 / 9.0).sqrt();
    let r = |z: f64| 20.0 - z / 3.0 - shift;
    let frustum = |h: f64, r1: f64, r2: f64| PI * h / 3.0 * (r1 * r1 + r1 * r2 + r2 * r2);
    close(volume(&m, "cup"), frustum(30.0, 20.0, 10.0) - frustum(28.0, r(2.0), r(30.0)));
}

#[test]
fn shells_keep_thin_parts_solid() {
    // A 2 mm rib on a box shelled at 1.5 mm: the rib comes out solid.
    let src = "part p material PLA {\n  body = box(60, 40, h: 20)\n  rib = add box(2, 40, h: 10) on body.top\n  walls = shell body.bottom 1.5\n}\n";
    let m = clean(src);
    close(volume(&m, "p"), 48000.0 + 800.0 - 57.0 * 37.0 * 18.5);
    // Two pockets 2 mm apart hollow as one.
    let src = "part p material PLA {\n  body = box(60, 40, h: 20)\n  a = cut box(20, 20, depth: 10) on body.top at {x: -11}\n  c = cut box(20, 20, depth: 10) on body.top at {x: 11}\n  walls = shell body.bottom 1.5\n}\n";
    let m = clean(src);
    close(volume(&m, "p"), 48000.0 - 8000.0 - (57.0 * 37.0 * 18.5 - 45.0 * 23.0 * 10.0));
}

#[test]
fn loft_offsets_preserve_section_area_and_move_the_centroid() {
    let m = clean("part p material PLA {\n  a = loft(rect(30,20), rect(30,20), at: [[0,0,0],[8,-6,50]])\n}\n");
    let mass = ploceus_kernel::mass_props(m.parts[0].body.as_ref().unwrap());
    close(mass.volume, 30000.0);
    close(mass.centroid.x, 4.0);
    close(mass.centroid.y, -3.0);
    close(mass.centroid.z, 25.0);
    for bad in ["[[0,0,0],10]", "[0,[1,2,3]]", "[[0,0],[1,2]]", "[[1,2,9],[4,5,9]]"] {
        let m = evaluate(&format!("part p material PLA {{\n  a = loft(rect(10,10), rect(20,20), at: {bad})\n}}\n"));
        assert!(m.diags.iter().any(|d| d.code == "E0575"), "{bad}");
    }
}
