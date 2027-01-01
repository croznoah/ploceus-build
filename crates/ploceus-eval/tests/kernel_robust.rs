//! Robustness cases from the language: a loft whose ruling lies on a block's side and ends
//! where its rounded corner starts (builds, with a sliver warning where it touches the corner; moved 0.01 mm it builds clean); blends that eat a whole face (closed forms); a post rounded on every edge at
//! half its width (refused or reduced, never a creased shape); coaxial sides a hair apart.

use ploceus_eval::{Model, evaluate};

fn volume(m: &Model, part: &str) -> f64 {
    ploceus_kernel::mass_props(m.parts.iter().find(|p| p.name == part).expect("part").body.as_ref().expect("body")).volume
}
fn rendered(m: &Model, src: &str) -> String {
    m.diags.iter().map(|d| d.render(src, "t.weave")).collect()
}
fn clean(src: &str) -> Model {
    let m = evaluate(src);
    assert_eq!(m.errors(), 0, "{}", rendered(&m, src));
    m
}

const LOFT: &str = "part a material PLA {\n  body = rounded_box(size(20, 25), h: 15, r: 2.5) at {x: 10, y: 10, z: 0}\n  neck = add loft(circle(d: 30), rect(20, 30), h: 5) at {x: X, y: 7.5, z: 0}\n}\n";

#[test]
fn tangent_loft_builds_where_it_lies_on_the_side() {
    // The loft's ruling lies on the block's side (found in closed form), and its outline
    // circle touches the rounded corner's arc where that starts. It builds a valid solid; the
    // touching point is placed only to 2.7e-5 mm, which leaves an edge that short, reported
    // as a sliver (W0598) with the move that clears it.
    let src = LOFT.replace("X", "2.5");
    let m = clean(&src);
    let r = rendered(&m, &src);
    assert!(m.diags.iter().all(|d| d.code == "W0598"), "{r}");
    let v = volume(&m, "a");
    assert!(v > 7419.0 + 1000.0, "{v}");
    // Moved 0.01 mm it builds clean (a strip 0.01 mm wide beside the touching line, closer
    // to the loft than the tolerance everywhere, is placed by the side of the loft it is on),
    // and the volume barely changes.
    let src = LOFT.replace("X", "2.51");
    let moved = clean(&src);
    assert!(moved.diags.is_empty(), "{}", rendered(&moved, &src));
    let w = volume(&moved, "a");
    assert!(w > 7419.0 + 1000.0 && (v - w).abs() < 2.0, "{v} vs {w}");
}

#[test]
fn blends_that_eat_a_face_build_to_closed_forms() {
    // A 6 x 6 post rounded r 3 on its top: a cloister vault, 8 r^3 / 3 above the axes.
    let m = clean("part p material PLA {\n  body = box(6, 6, h: 20)\n  dome = fillet body.top.edges 3\n}\n");
    assert!((volume(&m, "p") - (36.0 * 17.0 + 72.0)).abs() < 1e-5, "{}", volume(&m, "p"));
    // An 8 x 8 post chamfered 4 on its top: a pyramid.
    let m = clean("part p material PLA {\n  body = box(8, 8, h: 20)\n  tip = chamfer body.top.edges 4\n}\n");
    assert!((volume(&m, "p") - (64.0 * 16.0 + 64.0 * 4.0 / 3.0)).abs() < 1e-5, "{}", volume(&m, "p"));
    // A 3 mm fin chamfered 1.5 all round its top: a hip roof, ridge 27 long.
    let m = clean("part p material PLA {\n  base = box(40, 30, h: 3)\n  fin = add box(3, 30, h: 12) on base.top\n  roof = chamfer edges(fin.top, fin) 1.5\n}\n");
    let roof = 2.25 * 27.0 + 2.0 * (3.0 * 1.5 * 1.5 / 3.0);
    assert!((volume(&m, "p") - (3600.0 + 3.0 * 30.0 * 10.5 + roof)).abs() < 1e-5, "{}", volume(&m, "p"));
    // A 5 mm pin on a plate chamfered 2.5 at its top: a pointed tip.
    let m = clean("part p material PLA {\n  base = box(20, 20, h: 4)\n  pin = add cylinder(d: 5, h: 8) on base.top\n  tip = chamfer pin.top.edges 2.5\n}\n");
    let pi = std::f64::consts::PI;
    assert!((volume(&m, "p") - (1600.0 + pi * 6.25 * 5.5 + pi * 6.25 * 2.5 / 3.0)).abs() < 1e-5, "{}", volume(&m, "p"));
}

#[test]
fn a_post_rounded_on_every_edge_at_half_its_width_is_never_creased() {
    // The limit of smaller rounds is a capsule (234.57 mm^3); full rounds mitred into the
    // upright rounds gave 238.55, with creases. `outside` rounds it smaller and says so;
    // picked edges are refused with a size that builds.
    let src = "part p material PLA {\n  body = box(4, 4, h: 20)\n  soft = fillet outside 2\n}\n";
    let m = clean(src);
    let v = volume(&m, "p");
    assert!((v - 238.552).abs() > 0.01, "creased: {v}");
    let src = "part p material PLA {\n  body = box(4, 8, h: 20)\n  soft = fillet body.edges 2\n}\n";
    let m = evaluate(src);
    let r = rendered(&m, src);
    if m.errors() > 0 {
        assert!(r.contains("E0520") && r.contains("= idea:"), "{r}");
        clean(&src.replace("edges 2", "edges 1.99"));
    } else {
        assert!((volume(&m, "p") - 544.8).abs() > 0.5, "creased: {}", volume(&m, "p"));
    }
}

#[test]
fn coaxial_sides_a_hair_apart_build() {
    let m = clean("part p material PLA {\n  body = cylinder(d: 10, h: 10)\n  boss = add cylinder(d: 10.000002, h: 5) on body.top\n}\n");
    let want = std::f64::consts::PI * 25.0 * 15.0;
    assert!((volume(&m, "p") - want).abs() < 1e-3 * want, "{}", volume(&m, "p"));
}
