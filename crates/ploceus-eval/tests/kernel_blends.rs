//! Hard kernel cases from the language: pointed cone tips, shells of lofts with an added
//! spigot and flange, thin fins and webs between round faces, and fillet junctions.
//! Each against a closed form or a check that would catch a wrong result.

use ploceus_eval::{Model, evaluate};
use std::f64::consts::PI;

fn body<'a>(m: &'a Model, part: &str) -> &'a ploceus_kernel::Body {
    m.parts.iter().find(|p| p.name == part).expect("part").body.as_ref().expect("body")
}
fn volume(m: &Model, part: &str) -> f64 {
    ploceus_kernel::mass_props(body(m, part)).volume
}
fn rendered(m: &Model, src: &str) -> String {
    m.diags.iter().map(|d| d.render(src, "t.weave")).collect()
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
            assert!(ploceus_kernel::check(b).problems.is_empty(), "{}: {:?}", p.name, ploceus_kernel::check(b).problems);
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
    let src = "part tip material PLA {\n  c = cone(d1: 12, d2: 0, h: 15)\n}\n\
               part pit material PLA {\n  b = box(30, 30, 10) at {x: 50, y: 0, z: 0}\n  p = cut cone(d1: 10, d2: 0, depth: 6) on b.top\n}\n\
               part spike material PLA {\n  s = cylinder(d: 8, h: 20) at {x: 100, y: 0, z: 0}\n  t = add cone(d1: 8, d2: 0, h: 10) on s.top\n}\n\
               part top material PLA {\n  c = cone(d1: 0, d2: 10, h: 6) at {x: 150, y: 0, z: 0}\n}\n";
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
    let src = "part a material PLA {\n  c = cone(d1: 12, d2: 0, h: 15)\n  r = fillet c.bottom.edges 1\n}\n\
               part d material PLA {\n  c = cone(d1: 20, d2: 0, h: 20) at {x: 40, y: 0, z: 0}\n  h = shell c.bottom 1.5\n}\n\
               part g material PLA {\n  b = cylinder(d: 10, h: 5) at {x: 80, y: 0, z: 0}\n  t = add cone(d1: 10, d2: 0, h: 8) on b.top\n  hole = cut hole(d: 2) on b.side at {angle: 0, z: 2.5} through\n}\n\
               part p material PLA {\n  s = revolve(polygon([0, 0], [8, 0], [8, 10], [0, 22])) at {x: 120, y: 0, z: 0}\n}\n";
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
    let src = "part a material PLA {\n  c = cone(d1: 0, d2: 0, h: 5)\n}\n";
    let m = evaluate(src);
    assert!(rendered(&m, src).contains("E0905"), "{}", rendered(&m, src));
    let src = "part a material PLA {\n  b = box(20, 20, 10)\n  p = cut cone(d1: 0, d2: 6, depth: 4) on b.top\n}\n";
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
    let src = "part adapter material PLA {\n  flange = rounded_plate(size(120, 120), t: 4, r: 8)\n  cone   = add loft(rect(120, 120, r: 8), circle(d: 50), h: 40) on flange.top\n  spigot = add cylinder(d: 50, h: 30) on cone.top\n  walls  = shell flange.bottom, spigot.top 2\n}\ncheck min_wall(adapter) >= 1.99\ncheck single_solid(adapter)\n";
    let m = clean(src);
    let v = volume(&m, "adapter");
    // The spigot alone is a tube 2 mm thick, 30 mm long, and the flange a plate 2 mm thick
    // under the loft's walls: the whole lies between their sum and a few times it.
    let tube = PI * (25.0f64.powi(2) - 23.0f64.powi(2)) * 30.0;
    assert!(v > tube + 2.0 * 4.0 * 120.0 && v < 60_000.0, "{v}");
    // Without the flange, the loft and spigot shell (the case agents met first).
    let src = "part a material PLA {\n  body = loft(rect(100, 100, r: 10), circle(d: 50), h: 40)\n  spigot = add cylinder(d: 50, h: 30) on body.top\n  walls = shell body.bottom, spigot.top 2\n}\ncheck min_wall(a) >= 1.99\n";
    clean(src);
}

/// Fins and webs thinner than two walls between round faces come out solid.
#[test]
fn thin_fins_and_webs_between_round_faces_stay_solid() {
    // A 2 mm fin on a cylinder's side, shelled at 1.5: the fin stays whole.
    let src = "part a material PLA {\n  body = cylinder(d: 40, h: 30)\n  fin = add box(2, 20, h: 10) on body.side at {angle: 0, z: 15}\n  walls = shell body.top 1.5\n}\n";
    let m = clean(src);
    let fin = volume(&clean("part a material PLA {\n  body = cylinder(d: 40, h: 30)\n  fin = add box(2, 20, h: 10) on body.side at {angle: 0, z: 15}\n}\n"), "a") - PI * 400.0 * 30.0;
    close(volume(&m, "a"), PI * 400.0 * 30.0 + fin - PI * 18.5 * 18.5 * 28.5, 1e-7);
    // A cup whose rim is thinner than two walls: the rim ring stays solid, the base is
    // hollowed under it (closed form).
    let src = "part h material PLA {\n  body = cylinder(d: 40, h: 20)\n  p = cut cylinder(d: 37.5, depth: 8) on body.top\n  walls = shell body.bottom 1.5\n}\n";
    let m = clean(src);
    close(volume(&m, "h"), PI * 400.0 * 20.0 - PI * 18.75 * 18.75 * 8.0 - PI * 18.5 * 18.5 * 10.5, 1e-9);
    // Two pockets 1.5 mm apart and 1 to 1.5 mm from the outside: no wall goes to nothing,
    // and the result stays inside the part.
    let src = "part f material PLA {\n  body = cylinder(d: 40, h: 30)\n  c1 = cut cylinder(d: 18, depth: 10) on body.top at {x: -10, y: 0}\n  c2 = cut cylinder(d: 18, depth: 10) on body.top at {x: 9.5, y: 0}\n  walls = shell body.bottom 1.5\n}\n";
    let m = clean(src);
    let (lo, hi) = body(&m, "f").bounds().unwrap();
    assert!(lo.x >= -20.0 - 1e-9 && hi.x <= 20.0 + 1e-9, "{lo:?} {hi:?}");
    assert!(volume(&m, "f") < PI * 400.0 * 30.0 - 2.0 * PI * 81.0 * 10.0);
}

#[test]
fn fillets_that_eat_a_whole_face_round_it_fully() {
    // A strip exactly twice the fillet wide: its two long rounds meet in a full round (a half
    // cylinder of radius 2 along the top), and the rounds across its ends mitre into it (over
    // each end a quarter of a bicylinder, 4 r^3 / 3), as on a wider strip.
    let src = "part eat material PLA {\n  a = box(30, 4, 10)\n  r = fillet a.top.edges 2\n}\n\
               part long material PLA {\n  a = box(30, 4, 10) at {x: 50, y: 0, z: 0}\n  r = fillet a.top.edges(along: x) 2\n}\n";
    let m = clean(src);
    let half_cyl = |l: f64| PI * 4.0 / 2.0 * l;
    close(volume(&m, "long"), 30.0 * 4.0 * 8.0 + half_cyl(30.0), 1e-9);
    close(volume(&m, "eat"), 26.0 * 4.0 * 8.0 + 2.0 * (2.0 * 4.0 * 8.0) + half_cyl(26.0) + 2.0 * (4.0 * 8.0 / 3.0), 1e-6);
    // Narrower than twice the fillet: refused, with the full round (which builds) as the fix.
    let src = "part thin material PLA {\n  a = box(30, 3.5, 10)\n  r = fillet a.top.edges(along: x) 2\n}\n";
    let m = evaluate(src);
    let r = rendered(&m, src);
    assert_eq!(m.errors(), 1, "{r}");
    assert!(r.contains("`r = fillet a.top full`") && r.contains("radius 1.75 mm"), "{r}");
    let fixed = "part thin material PLA {\n  a = box(30, 3.5, 10)\n  r = fillet a.top full\n}\n";
    let m = clean(fixed);
    close(volume(&m, "thin"), 30.0 * 3.5 * (10.0 - 1.75) + 30.0 * PI * 1.75 * 1.75 / 2.0, 1e-9);
}

#[test]
fn fillets_crossing_earlier_fillets_and_bosses() {
    // A groove cut across a rounded top: its rim runs over the earlier rounds and is rounded
    // all the way round. A boss on a plate with every edge of both rounded.
    let src = "part groove material PLA {\n  a = box(40, 30, 10)\n  f1 = fillet a.top.edges 2\n  s = cut box(4, 40, 3) on a.top\n  f2 = fillet edges(s, [a, f1]) 0.5\n}\n\
               part side material PLA {\n  a = box(40, 30, 10) at {x: 60, y: 0, z: 0}\n  f1 = fillet a.edges(along: y) 2\n  s = cut box(4, 40, 3) on a.top at {x: 72, y: 0}\n  f2 = fillet edges(s, [a, f1]) 0.5\n}\n\
               part boss material PLA {\n  a = box(30, 30, 5) at {x: 0, y: 60, z: 0}\n  b = add box(10, 10, 8) on a.top\n  r = fillet [a.edges, b.edges] 1\n}\n\
               part cross material PLA {\n  a = box(30, 10, 10) at {x: 60, y: 60, z: 0}\n  b = add box(10, 30, 10) at {x: 60, y: 60, z: 0}\n  r = fillet [a.edges, b.edges] 1.5\n}\n";
    let m = clean(src);
    for p in ["groove", "side"] {
        let v = volume(&m, p);
        // Rounding the groove's convex rim only takes material away, a little.
        assert!(v < 12000.0 && v > 11400.0, "{p}: {v}");
    }
    for p in &m.parts {
        assert_eq!(ploceus_kernel::check(p.body.as_ref().unwrap()).genus, Some(0), "{}", p.name);
    }
    // Fillets take away (convex) and add (the boss's foot): the boss stays within its box.
    let v = volume(&m, "boss");
    assert!(v > 30.0 * 30.0 * 5.0 + 800.0 - 100.0 && v < 30.0 * 30.0 * 5.0 + 800.0, "{v}");
}

#[test]
fn corners_where_six_rounded_edges_meet_are_refused_with_a_fix_that_builds() {
    // Three bars crossing at a point: at each inner corner three outside and three inside
    // edges meet. Not built yet: refused (not a wrong solid), with a selection that builds.
    let src = "part plus material PLA {\n  a = box(30, 10, 10)\n  b = add box(10, 30, 10) at {x: 0, y: 0, z: 0}\n  c = add box(10, 10, 20) at {x: 0, y: 0, z: 0}\n  r = fillet [a.edges, b.edges, c.edges] 1.5\n}\n";
    let m = evaluate(src);
    let r = rendered(&m, src);
    assert_eq!(m.errors(), 1, "{r}");
    assert!(r.contains("not built yet") && r.contains("6 of these edges meet") && r.contains("the fillet builds"), "{r}");
    // The fillet left out, the part is still whole and right.
    close(volume(&m, "plus"), 30.0 * 10.0 * 10.0 + 2.0 * 10.0 * 10.0 * 10.0 + 10.0 * 10.0 * 10.0, 1e-9);
}

/// A bar added across a rounded top overhangs the rounds: its underside touches each round
/// tangent along a line, with a gap closing to nothing. No size fits there, so the error says
/// that (not "use a smaller fillet"), and leaving those edges out builds.
#[test]
fn edges_where_faces_touch_tangent_are_refused_as_no_size_fits() {
    let src = "part c material PLA {\n  a = box(40, 30, 10)\n  f1 = fillet a.top.edges 3\n  b = add box(6, 28, 4) on a.top\n  f2 = fillet edges(b, [a, f1]) 1\n}\n";
    let m = evaluate(src);
    let r = rendered(&m, src);
    assert_eq!(m.errors(), 1, "{r}");
    assert!(r.contains("no fillet of any size fits") && r.contains("`b.bottom`") && r.contains("the rest builds"), "{r}");
    assert!(!r.contains("smaller"), "{r}");
    // The fix: the edges of the bar's sides only. Each is 24 mm of concave round, radius 1.
    let fixed = "part c material PLA {\n  a = box(40, 30, 10)\n  f1 = fillet a.top.edges 3\n  b = add box(6, 28, 4) on a.top\n  f2 = fillet edges([b.side(+x), b.side(-x), b.side(+y), b.side(-y)], [a, f1]) 1\n}\n";
    let m = clean(fixed);
    let before = volume(&clean("part c material PLA {\n  a = box(40, 30, 10)\n  f1 = fillet a.top.edges 3\n  b = add box(6, 28, 4) on a.top\n}\n"), "c");
    close(volume(&m, "c") - before, 2.0 * 24.0 * (1.0 - PI / 4.0), 1e-6);
}
