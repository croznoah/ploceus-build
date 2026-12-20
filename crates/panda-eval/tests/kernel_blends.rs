//! Hard kernel cases from the language: pointed cone tips, shells of lofts with an added
//! spigot and flange, thin fins and webs between round faces, and fillet junctions.
//! Each against a closed form or a check that would catch a wrong result.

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
/// Builds with no errors, every solid valid, no wall warnings, every check passing.
fn clean(src: &str) -> Model {
    let m = evaluate(src);
    let r = rendered(&m, src);
    assert_eq!(m.errors(), 0, "{r}");
    assert!(!r.contains("W0530"), "thin wall:\n{r}");
    for p in &m.parts {
        if let Some(b) = &p.body {
            assert!(panda_kernel::check(b).problems.is_empty(), "{}: {:?}", p.name, panda_kernel::check(b).problems);
        }
    }
    assert!(m.checks.iter().all(|c| c.pass == Some(true)), "checks: {:?}", m.checks);
    m
}
fn cone(r: f64, h: f64) -> f64 {
    PI * r * r * h / 3.0
}

#[test]
fn pointed_cones_add_cut_and_stand_on_their_point() {
    let src = "part tip {\n  c = cone(d1: 12, d2: 0, h: 15)\n}\n\
               part pit {\n  b = box(30, 30, 10) at {x: 50, y: 0, z: 0}\n  p = cut cone(d1: 10, d2: 0, depth: 6) on b.top\n}\n\
               part spike {\n  s = cylinder(d: 8, h: 20) at {x: 100, y: 0, z: 0}\n  t = add cone(d1: 8, d2: 0, h: 10) on s.top\n}\n\
               part top {\n  c = cone(d1: 0, d2: 10, h: 6) at {x: 150, y: 0, z: 0}\n}\n";
    let m = clean(src);
    close(volume(&m, "tip"), cone(6.0, 15.0), 1e-9);
    close(volume(&m, "pit"), 9000.0 - cone(5.0, 6.0), 1e-9);
    close(volume(&m, "spike"), PI * 16.0 * 20.0 + cone(4.0, 10.0), 1e-9);
    close(volume(&m, "top"), cone(5.0, 6.0), 1e-9);
    // The tip has no `top` face: it ends in a point.
    assert!(!body(&m, "tip").faces.iter().any(|f| f.tag.role == "top"));
}

#[test]
fn pointed_cones_take_fillets_shells_and_holes() {
    let src = "part a {\n  c = cone(d1: 12, d2: 0, h: 15)\n  r = fillet c.bottom.edges 1\n}\n\
               part d {\n  c = cone(d1: 20, d2: 0, h: 20) at {x: 40, y: 0, z: 0}\n  h = shell c.bottom 1.5\n}\n\
               part g {\n  b = cylinder(d: 10, h: 5) at {x: 80, y: 0, z: 0}\n  t = add cone(d1: 10, d2: 0, h: 8) on b.top\n  hole = cut hole(d: 2) on b.side at {angle: 0, z: 2.5} through\n}\n\
               part p {\n  s = revolve(polygon([0, 0], [8, 0], [8, 10], [0, 22])) at {x: 120, y: 0, z: 0}\n}\n";
    let m = clean(src);
    assert!(volume(&m, "a") < cone(6.0, 15.0));
    // The shell's inside is the same cone, its apex 1.5 / sin(a) lower, open at the bottom.
    let a = (10.0f64 / 20.0).atan();
    let hi = 20.0 - 1.5 / a.sin();
    close(volume(&m, "d"), cone(10.0, 20.0) - cone(hi * a.tan(), hi), 1e-6);
    close(volume(&m, "p"), PI * 64.0 * 10.0 + cone(8.0, 12.0), 1e-9);
}

#[test]
fn a_pointed_cone_needs_one_end_and_an_opening() {
    let src = "part a {\n  c = cone(d1: 0, d2: 0, h: 5)\n}\n";
    let m = evaluate(src);
    assert!(rendered(&m, src).contains("E0905"), "{}", rendered(&m, src));
    let src = "part a {\n  b = box(20, 20, 10)\n  p = cut cone(d1: 0, d2: 6, depth: 4) on b.top\n}\n";
    let m = evaluate(src);
    let r = rendered(&m, src);
    assert!(r.contains("E0905") && r.contains("give d1"), "{r}");
}

/// The fan adapter from an agent run: a flange, a loft on it with the flange's own outline,
/// a spigot, shelled through both ends ("the offset of edge 27 could not be fitted", then
/// four faces in two tangent pairs at each corner of the flange that no longer met at one
/// point once moved).
#[test]
fn shell_of_a_loft_with_flange_and_spigot() {
    let src = "part adapter {\n  flange = rounded_plate(size(120, 120), t: 4, r: 8)\n  cone   = add loft(rect(120, 120, r: 8), circle(d: 50), h: 40) on flange.top\n  spigot = add cylinder(d: 50, h: 30) on cone.top\n  walls  = shell flange.bottom, spigot.top 2\n}\ncheck min_wall(adapter) >= 1.99\ncheck single_solid(adapter)\n";
    let m = clean(src);
    let v = volume(&m, "adapter");
    // The spigot alone is a tube 2 mm thick, 30 mm long, and the flange a plate 2 mm thick
    // under the loft's walls: the whole lies between their sum and a few times it.
    let tube = PI * (25.0f64.powi(2) - 23.0f64.powi(2)) * 30.0;
    assert!(v > tube + 2.0 * 4.0 * 120.0 && v < 60_000.0, "{v}");
    // Without the flange, the loft and spigot shell (the case agents met first).
    let src = "part a {\n  body = loft(rect(100, 100, r: 10), circle(d: 50), h: 40)\n  spigot = add cylinder(d: 50, h: 30) on body.top\n  walls = shell body.bottom, spigot.top 2\n}\ncheck min_wall(a) >= 1.99\n";
    clean(src);
}

/// Fins and webs thinner than two walls between round faces come out solid.
#[test]
fn thin_fins_and_webs_between_round_faces_stay_solid() {
    // A 2 mm fin on a cylinder's side, shelled at 1.5: the fin stays whole.
    let src = "part a {\n  body = cylinder(d: 40, h: 30)\n  fin = add box(2, 20, h: 10) on body.side at {angle: 0, z: 15}\n  walls = shell body.top 1.5\n}\n";
    let m = clean(src);
    let fin = volume(&clean("part a {\n  body = cylinder(d: 40, h: 30)\n  fin = add box(2, 20, h: 10) on body.side at {angle: 0, z: 15}\n}\n"), "a") - PI * 400.0 * 30.0;
    close(volume(&m, "a"), PI * 400.0 * 30.0 + fin - PI * 18.5 * 18.5 * 28.5, 1e-7);
    // A cup whose rim is thinner than two walls: the rim ring stays solid, the base is
    // hollowed under it (closed form).
    let src = "part h {\n  body = cylinder(d: 40, h: 20)\n  p = cut cylinder(d: 37.5, depth: 8) on body.top\n  walls = shell body.bottom 1.5\n}\n";
    let m = clean(src);
    close(volume(&m, "h"), PI * 400.0 * 20.0 - PI * 18.75 * 18.75 * 8.0 - PI * 18.5 * 18.5 * 10.5, 1e-9);
    // Two pockets 1.5 mm apart and 1 to 1.5 mm from the outside: no wall goes to nothing,
    // and the result stays inside the part.
    let src = "part f {\n  body = cylinder(d: 40, h: 30)\n  c1 = cut cylinder(d: 18, depth: 10) on body.top at {x: -10, y: 0}\n  c2 = cut cylinder(d: 18, depth: 10) on body.top at {x: 9.5, y: 0}\n  walls = shell body.bottom 1.5\n}\n";
    let m = clean(src);
    let (lo, hi) = body(&m, "f").bounds().unwrap();
    assert!(lo.x >= -20.0 - 1e-9 && hi.x <= 20.0 + 1e-9, "{lo:?} {hi:?}");
    assert!(volume(&m, "f") < PI * 400.0 * 30.0 - 2.0 * PI * 81.0 * 10.0);
}
