//! Blend failure families (docs/failure-families.md), from their reproducers and the agent
//! attempts they came from: each against a closed form, a validity check and its nearby
//! dimensions, so a family once fixed stays fixed and its true limits stay refused.

use panda_eval::{Model, evaluate};
use std::f64::consts::PI;

fn body<'a>(m: &'a Model, part: &str) -> &'a panda_kernel::Body {
    m.parts.iter().find(|p| p.name == part).expect("part").body.as_ref().expect("body")
}
fn volume(m: &Model, part: &str) -> f64 {
    panda_kernel::mass_props(body(m, part)).volume
}
fn rendered(m: &Model, src: &str) -> String {
    m.diags.iter().map(|d| d.render(src, "t.panda")).collect()
}
fn close(a: f64, b: f64, rel: f64) {
    assert!((a - b).abs() <= rel * b.abs().max(1.0), "{a} != {b} (rel {:.1e})", (a - b).abs() / b.abs().max(1.0));
}
/// Builds with no errors, every solid valid and its mesh watertight.
fn clean(src: &str) -> Model {
    let m = evaluate(src);
    let r = rendered(&m, src);
    assert_eq!(m.errors(), 0, "{r}");
    for p in &m.parts {
        if let Some(b) = &p.body {
            assert!(panda_kernel::check(b).problems.is_empty(), "{}: {:?}", p.name, panda_kernel::check(b).problems);
            let mesh = panda_kernel::tessellate(b, &panda_kernel::MeshParams::default());
            assert!(mesh.is_watertight(), "{}: mesh not watertight", p.name);
        }
    }
    m
}
/// Refused with `code`, and a fix line offered.
fn refused(src: &str, code: &str) -> String {
    let m = evaluate(src);
    let r = rendered(&m, src);
    assert!(r.contains(code), "expected {code}:\n{r}");
    r
}
/// A rounded rectangle's area.
fn rrect(w: f64, d: f64, r: f64) -> f64 {
    w * d - (4.0 - PI) * r * r
}

// TOUCH-BLEND: both loops of a rim exactly twice the round wide. The two rounds meet tangent
// on the rim's middle line and eat its top face: a full round (`fullband`), not zero
// thickness. Removed per unit length of the middle line: 2 r^2 - pi r^2 / 2 (a chamfer's
// bevels: s^2), the section symmetric about the middle line, so Pappus on its length.

fn tray(size: f64, wall: f64, blend: &str) -> String {
    format!("part tray material PETG {{\n  body = rounded_box(10, 10, h: 3, r: 4)\n  walls = shell body.top {wall}\n  rim = {blend} body.top.edges {size}\n}}\n")
}
/// The shelled 10 x 10 x 3 r4 tray with a 2 mm wall, and its rim's middle line.
fn tray_shelled() -> f64 {
    3.0 * rrect(10.0, 10.0, 4.0) - 1.0 * rrect(6.0, 6.0, 2.0)
}
fn tray_middle() -> f64 {
    4.0 * 2.0 + 2.0 * PI * 3.0
}

#[test]
fn tray_rim_twice_the_round_wide_is_a_full_round() {
    // docs/failure-families/blends-meet-tray-rim.panda
    let src = tray(1.0, 2.0, "fillet");
    let m = clean(&src);
    close(volume(&m, "tray"), tray_shelled() - (2.0 - PI / 2.0) * tray_middle(), 1e-9);
    // The rim's top face is gone: only the rounds, the walls and the floor.
    assert!(!body(&m, "tray").faces.iter().any(|f| f.tag.feature == "body" && f.tag.role == "top"), "the top face survives");
}

#[test]
fn tray_rim_chamfered_to_a_ridge() {
    let m = clean(&tray(1.0, 2.0, "chamfer"));
    close(volume(&m, "tray"), tray_shelled() - 1.0 * tray_middle(), 1e-9);
}

#[test]
fn tray_rim_near_the_full_round() {
    // Just under: the ordinary blend, a strip left between the rounds, a little more kept.
    let m = clean(&tray(0.99, 2.0, "fillet"));
    let full = tray_shelled() - (2.0 - PI / 2.0) * tray_middle();
    let v = volume(&m, "tray");
    assert!(v > full && v < tray_shelled(), "{v} not between {full} and {}", tray_shelled());
    // Just over: the inside wall is 1 mm deep, the round does not fit.
    refused(&tray(1.01, 2.0, "fillet"), "E0520");
    // A thicker wall whose inside is shallower than the round: still refused.
    refused(&tray(1.25, 2.5, "fillet"), "E0520");
    // A smaller round: the control, two rounds and a strip between them.
    let m = clean(&tray(0.5, 2.0, "fillet"));
    close(volume(&m, "tray"), tray_shelled() - (0.25 - PI * 0.25 / 4.0) * ((4.0 * 2.0 + 2.0 * PI * 3.75) + (4.0 * 2.0 + 2.0 * PI * 2.25)), 1e-9);
}

#[test]
fn cup_rim_full_round_is_a_half_torus() {
    // A round cup: whole circles, the tool revolved a full turn. Its middle circle is 14.
    let shelled = PI * 15.0f64.powi(2) * 20.0 - PI * 13.0f64.powi(2) * 18.0;
    let src = "part cup material PETG {\n  body = cylinder(d: 30, h: 20)\n  walls = shell body.top 2\n  rim = fillet body.top.edges 1\n}\n";
    close(volume(&clean(src), "cup"), shelled - 2.0 * PI * 14.0 * (2.0 - PI / 2.0), 1e-9);
    let src = "part cup material PETG {\n  body = cylinder(d: 30, h: 20)\n  walls = shell body.top 2\n  rim = chamfer body.top.edges 1\n}\n";
    close(volume(&clean(src), "cup"), shelled - 2.0 * PI * 14.0, 1e-9);
}

#[test]
fn tray_rim_full_round_turned_and_built_on() {
    // Turned on its side: the same volume.
    let src = "part tray material PETG {\n  body = rounded_box(10, 10, h: 3, r: 4) along +x\n  walls = shell body.top 2\n  rim = fillet body.top.edges 1\n}\n";
    close(volume(&clean(src), "tray"), tray_shelled() - (2.0 - PI / 2.0) * tray_middle(), 1e-9);
    // Later features take the rounded rim: a hole through its wall, the bottom rounded.
    let src = "part tray material PETG {\n  body = rounded_box(30, 20, h: 10, r: 4)\n  walls = shell body.top 2\n  rim = fillet body.top.edges 1\n  slot = cut hole(d: 3) on body.side(-y) at {z: 7} through\n  soft = fillet body.bottom.edges 1\n}\n";
    clean(src);
}

#[test]
fn agent_desk_tray_and_soap_dish_rims_build() {
    // corpus/attempts/026877f2bf1b866b: dividers added after the rim.
    let src = "param length = 200\nparam width = 120\nparam height = 40\nparam wall = 2\nparam corner = 8\n\
               let div_x = (length - 4*wall) / 6 + wall / 2\n\
               part tray material PETG {\n  body = rounded_box(length, width, h: height, r: corner)\n  walls = shell body.top wall\n  rim = fillet body.top.edges 1\n  \
               divider = add box(wall, width - wall, h: height - wall) on walls.floor at [{x: -div_x}, {x: div_x}]\n}\n";
    clean(src);
    // corpus/attempts/91bfe4e0a7ffd987: a pocket's 3 mm rim rounded by 1.5.
    let src = "part dish material PETG {\n  body = rounded_box(105, 75, h: 20, r: 10) at {x: 0, y: 0, z: 5}\n  cavity = cut pocket(inset: 3, depth: 17, r: 7) on body.top\n  \
               drain = cut slot(70, 6, 5) on cavity.floor at [{y: -22}, {y: -11}, {y: 0}, {y: 11}, {y: 22}] through\n  \
               feet = add cylinder(d: 12, h: 5) on body.bottom at corners(105 - 36, 75 - 36)\n  rim = fillet body.top.edges 1.5\n}\n";
    clean(src);
}
