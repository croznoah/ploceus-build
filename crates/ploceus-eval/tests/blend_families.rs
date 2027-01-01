//! Blend failure families (docs/failure-families.md), from their reproducers and the agent
//! attempts they came from: each against a closed form, a validity check and its nearby
//! dimensions, so a family once fixed stays fixed and its true limits stay refused.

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
/// Builds with no errors, every solid valid and its mesh watertight.
fn clean(src: &str) -> Model {
    let m = evaluate(src);
    let r = rendered(&m, src);
    assert_eq!(m.errors(), 0, "{r}");
    for p in &m.parts {
        if let Some(b) = &p.body {
            assert!(ploceus_kernel::check(b).problems.is_empty(), "{}: {:?}", p.name, ploceus_kernel::check(b).problems);
            let mesh = ploceus_kernel::tessellate(b, &ploceus_kernel::MeshParams::default());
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
    // docs/failure-families/blends-meet-tray-rim.weave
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
fn ring_rounded_top_and_bottom_fits_only_where_the_wall_is_twice_the_round_high() {
    // A ring 2 mm wide (d 40 less a d 36 bore), both its end faces bands. Each band's round
    // takes 1 mm of the walls' height. 2 mm high: the two half rounds meet tangent, the section
    // is a whole circle (a torus, 2 pi 19 x pi). 1.8 mm high they would cross each other in a
    // crease touching neither wall: refused, as before the full band (it built a lens-shaped
    // ring that was no fillet). 3 mm: a strip of wall between the rounds.
    let ring = |h: f64, blend: &str| format!("part ring material PETG {{\n  body = cylinder(d: 40, h: {h})\n  hole = cut hole(d: 36) on body.top through\n  rim = {blend} [body.top.edges, body.bottom.edges] 1\n}}\n");
    close(volume(&clean(&ring(2.0, "fillet")), "ring"), 2.0 * PI * 19.0 * PI, 1e-9);
    let removed = 2.0 * 2.0 * PI * 19.0 * (2.0 - PI / 2.0);
    close(volume(&clean(&ring(3.0, "fillet")), "ring"), PI * (400.0 - 324.0) * 3.0 - removed, 1e-9);
    for h in [1.8, 1.99] {
        refused(&ring(h, "fillet"), "E0520");
        refused(&ring(h, "chamfer"), "E0520");
    }
    // The top alone on the 1.8 mm ring: one half round, the wall below it.
    let src = ring(1.8, "fillet").replace("[body.top.edges, body.bottom.edges]", "body.top.edges");
    close(volume(&clean(&src), "ring"), PI * 76.0 * 1.8 - removed / 2.0, 1e-9);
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

// TERMINATE: a blend along an outline that turns sharp corners between curved walls (a knob's
// grooves, a handle's rounded corners against a mug), or that ends where its side face meets
// a curved wall in a crease. Removed by a round of radius r along convex edges of total length
// L: at most (1 - pi/4) r^2 L (the mitres at the outline's outside corners take less, not
// more), and here at least 90% of it (the corners are a small part of the outline).

/// Total length of the edges lying in the plane z = `z` (the outline of a flat top or bottom).
fn outline_at(b: &ploceus_kernel::Body, z: f64) -> f64 {
    b.edges
        .iter()
        .filter(|e| [0.0, 0.25, 0.5, 0.75, 1.0].iter().all(|&k| (e.curve.eval(e.t0 + (e.t1 - e.t0) * k).z - z).abs() < 1e-7))
        .map(|e| e.curve.length(e.t0, e.t1))
        .sum()
}
fn knob(r: f64, extra: &str) -> String {
    format!(
        "part knob material PETG {{\n  body = cylinder(d: 35, h: 18){extra}\n  grip = cut cylinder(d: 3, h: 18) on body.top at circle(14, d: 36) through\n  \
         bore = cut hole(d: 6.1, depth: 14) on body.bottom\n  top_r = fillet body.top.edges {r}\n}}\n"
    )
}
fn knob_bare() -> Model {
    let src = "part knob material PETG {\n  body = cylinder(d: 35, h: 18)\n  grip = cut cylinder(d: 3, h: 18) on body.top at circle(14, d: 36) through\n  \
               bore = cut hole(d: 6.1, depth: 14) on body.bottom\n}\n";
    clean(src)
}

#[test]
fn knob_grooves_top_round_ends_each_groove_in_a_mitre() {
    // corpus/attempts/95dba29b5f2416e6: the top outline alternates the disc's arcs and the
    // grooves' (each groove's arc split where the cut met its cylinder's seam).
    let bare = knob_bare();
    let (v0, l) = (volume(&bare, "knob"), outline_at(body(&bare, "knob"), 18.0));
    for r in [0.5, 1.0, 1.5] {
        let m = clean(&knob(r, ""));
        let removed = v0 - volume(&m, "knob");
        let full = (1.0 - PI / 4.0) * r * r * l;
        assert!(removed <= full && removed >= 0.9 * full, "r {r}: removed {removed}, the outline's round {full}");
    }
}

#[test]
fn knob_grooves_round_turned_and_built_on() {
    let flat = volume(&clean(&knob(1.5, "")), "knob");
    // Turned to lie along x: the same volume.
    let turned = volume(&clean(&knob(1.5, " along +x")), "knob");
    close(turned, flat, 1e-7);
    // A later feature cut through the rounded top, and the bottom chamfered.
    let src = knob(1.5, "").replace("}\n", "  mark = cut slot(10, 2.5, depth: 1) on body.top at {y: 10} spin 90\n  base = chamfer edges(body.bottom, body) 0.5\n}\n");
    clean(&src);
}

#[test]
fn knob_flutes_chamfer_ends_on_each_flute() {
    // corpus/attempts/0728b0b72ca63369: the bottom's arcs between flutes chamfered; each
    // chamfer ends where its cone meets the flute's cylinder (the crease between the disc's
    // side and the flute), cut by that cylinder (`blend_end`).
    let src = "param knob_d = 35\nparam knob_h = 20\nparam shaft_d = 6\nparam shaft_flat = 4.6\nparam engage = 12\nparam flutes = 24\nparam flute_d = 3\n\
               part knob material PETG {\n  body = cylinder(d: knob_d, h: knob_h)\n  top_r = fillet body.top.edges 2\n  \
               bore = cut hole(d: shaft_d + 0.2, flat: shaft_flat + 0.2, depth: engage) on body.bottom\n  \
               ridges = cut hole(d: flute_d) on body.bottom at circle(flutes, d: knob_d - 0.6) through\n  \
               pointer = cut slot(10, 2.5, depth: 1) on body.top at {y: 10} spin 90\n  base_c = chamfer edges(body.bottom, body) CH\n}\n";
    let bare = clean(&src.replace("\n  base_c = chamfer edges(body.bottom, body) CH", ""));
    let v0 = volume(&bare, "knob");
    let arcs: f64 = body(&bare, "knob")
        .edges
        .iter()
        .filter(|e| matches!(e.curve, ploceus_geom::Curve::Circle { radius, .. } if (radius - 17.5).abs() < 1e-9) && e.curve.eval(e.t0).z.abs() < 1e-9)
        .map(|e| e.curve.length(e.t0, e.t1))
        .sum();
    for s in [0.4, 0.6, 0.8] {
        let m = clean(&src.replace("CH", &s.to_string()));
        let removed = v0 - volume(&m, "knob");
        // The bevel along the disc's arcs between the flutes, less a little where it ends on them.
        let rim = s * s / 2.0 * arcs;
        assert!(removed > 0.9 * rim && removed < rim, "s {s}: removed {removed} of at most {rim}");
    }
}

#[test]
fn ledge_and_handle_rounds_end_on_the_body() {
    // docs/failure-families/blend-terminate-organizer-ledge.weave: a rounded ledge's top
    // round ends where its corner meets the body's rounded corner in a crease.
    let src = "part organizer material PLA {\n  body = rounded_box(180, 60, h: 2, r: 1)\n  ledge = add rounded_box(180, 30, 1, r: 4) at {y: -(46 + 2*5)/2 - 14}\n  ledge_t = fillet edges(ledge.top, ledge) 1\n}\n";
    let m = clean(src);
    let v0 = volume(&clean(&src.replace("\n  ledge_t = fillet edges(ledge.top, ledge) 1", "")), "organizer");
    let removed = v0 - volume(&m, "organizer");
    // The ledge's exposed top outline: 172 mm along the front, two quarter circles of r4 and
    // the two sides back to the body (23 mm each, less what the body's corner takes).
    let most = (1.0 - PI / 4.0) * (172.0 + PI * 4.0 + 2.0 * 23.0);
    assert!(removed > 0.95 * most && removed <= most, "removed {removed} of at most {most}");
    // corpus/attempts/1c633a16fccdea11: a D handle's faces rounded where they run into the mug.
    let src = "param mug_d = 82\nparam mug_h = 95\nparam wall = 3.5\nparam foot_r = 6\nparam grip_w = 12\nparam bar = 8\n\
               let r = mug_d / 2\nlet hx0 = r - 3\nlet hx1 = r + 31\nlet hz = mug_h / 2 + 2\nlet hh = 70\n\
               part mug material ceramic {\n  body = cylinder(d: mug_d, h: mug_h)\n  foot = fillet body.bottom.edges foot_r\n  cup = shell body.top wall\n  \
               handle = add rounded_box(hx1 - hx0, hh, h: grip_w, r: 12) at {x: (hx0 + hx1)/2, y: -grip_w/2, z: hz} along +y\n  \
               window = cut rounded_box(hx1 - bar - (r + 4), hh - 2*bar, h: grip_w + 2, r: 8) at {x: (r + 4 + hx1 - bar)/2, y: -grip_w/2 - 1, z: hz} along +y\n  \
               grip = fillet edges([handle.top, handle.bottom], [handle, window]) 3\n}\n";
    clean(src);
}

/// Rounds of exactly half the width of what lies between them (1.5 mm on both sides of a 3 mm
/// wall): a full round, whether the whole face is that wide (a tray's rim, with a divider) or
/// only a strip of it (between two slots). Each a hair lighter than with a hair less round.
#[test]
fn rounds_of_half_a_walls_width_meet_in_a_full_round() {
    let tray = "part p material PLA {\n  body = box(60, 40, h: 20)\n  c = cut box(54, 34, h: 17) on body.top\n  r = fillet body.edges {R}\n}\n";
    let divided = "part p material PLA {\n  body = rounded_box(60, 40, h: 20, r: 8)\n  walls = shell body.top 3\n  d = add box(3, 36, h: 17) on walls.floor\n  r = fillet body.top.edges {R}\n}\n";
    let slots = "part p material PLA {\n  body = rounded_box(60, 40, h: 10, r: 8)\n  s = cut slot(30, 7, 3) on body.top at grid(1, 3, 0, 10) through\n  r = fillet body.bottom.edges {R}\n}\n";
    for src in [tray, divided, slots] {
        let at = |r: &str| volume(&clean(&src.replace("{R}", r)), "p");
        let (full, less, lesser) = (at("1.5"), at("1.498"), at("1.496"));
        assert!(full < less && less < lesser, "{full} {less} {lesser}\n{src}");
        // (The volume falls evenly: no piece more or less gone.)
        close(less - full, lesser - less, 0.05);
    }
    // Narrower than the two together, the rounds would meet in a ridge: refused as before.
    refused(&tray.replace("{R}", "1.6"), "E0520");
}

/// A leaf whose outline doubles back at a tip and comes to a bend of 0.15 mm: the round follows it
/// from the edge itself past the bend, which is a notch and holds up no size, and finds the leaf's
/// wall on the right side of the tip.
#[test]
fn a_round_follows_a_leaf_past_its_sharp_bends() {
    let leaf = |r: &str| {
        format!(
            "part p material PLA {{\n  body = spline([0, 0], [-6.22, -0.27], [-13.26, -0.49], [-14.31, -6.88], [2.18, -17.15], [56.74, 17.51], [42.82, 83.82], [38.53, 26.71], [4.26, 16.39], [-6.45, 12.59], [-9.88, 7.2], [-5.36, 2.81], h: 4)\n  soft = fillet body.top.edges {r}\n}}\n"
        )
    };
    let took = |r: &str| {
        let m = evaluate(&leaf(r));
        assert_eq!(m.errors(), 0, "{r}: {:?}", m.diags.iter().map(|d| (d.code, d.message.clone())).collect::<Vec<_>>());
        let b = m.parts[0].body.as_ref().unwrap();
        assert!(ploceus_kernel::check(b).problems.is_empty(), "{r}: {:?}", ploceus_kernel::check(b).problems);
        m.parts[0].features[0].volume.unwrap() - ploceus_kernel::mass::mass_props(b).volume
    };
    // Every point on the wall is found where it is, not across the tip.
    let m = evaluate(&leaf("0.1"));
    let b = m.parts[0].body.as_ref().unwrap();
    let f = b.faces.iter().find(|f| f.tag.to_string() == "body.side").unwrap();
    let s = &b.surfaces[f.surface.ix()];
    for k in 0..2000 {
        let q = s.eval(k as f64 / 2000.0 * std::f64::consts::TAU, 2.0);
        let uv = s.project(q);
        assert!(s.eval(uv.x, uv.y).distance(q) < 1e-6, "{q:?} found at {uv:?}");
    }
    // What a round takes goes with the square of its size.
    let (a, b, c) = (took("0.1") / 0.01, took("0.2") / 0.04, took("2") / 4.0);
    assert!((a - b).abs() < 0.002 * a && (a - c).abs() < 0.02 * a, "{a} {b} {c}");
}

/// A round too large for a bend of its edge says how tight that is, and a size under it builds.
#[test]
fn a_round_too_large_for_a_bend_says_how_tight_it_is() {
    // (On a slope. Where the walls stand square on the face one past its bends builds:
    // `easy_rounds::a_round_at_a_foot_past_its_bends`, `a_floors_round_holds_what_it_should`.)
    let knob = |r: &str| format!("part p material PLA {{\n  body = polygon([-45, 0], [45, 0], [45, 14], [-45, 6], h: 80) at {{x: 0, y: 40, z: 0}} along -y\n  knob = add spline([-30, 0], [0, -20], [22, -20], [30, -12], [20, 0], [30, 12], [22, 20], [0, 20], h: 30) at {{x: 0, y: 0, z: 2}}\n  cove = fillet edges(knob, body) {r}\n}}\n");
    let m = evaluate(&knob("6"));
    let d = m.diags.iter().find(|d| d.code == "E0520").expect("too large");
    let r: f64 = d.message.split("bends to a radius of ").nth(1).and_then(|x| x.split(' ').next()).and_then(|x| x.parse().ok()).unwrap_or_else(|| panic!("{}", d.message));
    // (Measured across the slope there: along it the edge bends a little tighter still.)
    let m = evaluate(&knob(&format!("{:.2}", 0.9 * r)));
    assert_eq!(m.errors(), 0, "{r}: {:?}", m.diags.iter().map(|d| (d.code, d.message.clone())).collect::<Vec<_>>());
}

/// Two crossing balls cut in half, bevelled round the flat face: the bevels meet at one height
/// in the neck between them and pass each other cleanly. What each takes goes with the square of
/// its size, and one of 0.1 mm leaves no thin wall.
#[test]
fn a_bevel_round_half_a_snowman_passes_its_neck() {
    let took = |s: &str| {
        let m = clean(&format!("part p material PLA {{\n  body = sphere(d: 30)\n  head = add sphere(d: 20) at {{x: 16, y: 0, z: 0}}\n  split = intersect box(200, 100, h: 200) at {{x: 0, y: 50, z: -100}}\n  lead = chamfer split.edges {s}\n}}\n"));
        let half = clean("part p material PLA {\n  body = sphere(d: 30)\n  head = add sphere(d: 20) at {x: 16, y: 0, z: 0}\n  split = intersect box(200, 100, h: 200) at {x: 0, y: 50, z: -100}\n}\n");
        let s: f64 = s.parse().unwrap();
        (volume(&half, "p") - volume(&m, "p")) / (s * s)
    };
    let (a, b, c) = (took("0.1"), took("0.4"), took("1.2"));
    assert!((a - b).abs() < 0.01 * a && (a - c).abs() < 0.03 * a, "{a} {b} {c}");
}

/// A bevel along an outline that bends by hardly anything (two bars laid a few microns out of
/// line), outward or inward, and along the foot of such a shape: as large as along a straight one.
#[test]
fn a_bevel_passes_a_slight_bend_of_its_outline() {
    for bend in [1e-5, 1e-4, 3e-4, 1e-3, 1e-2] {
        for y in [-5.0 - 20.0 * bend, -5.0 + 20.0 * bend] {
            let bar = format!("polygon([-20, -5], [0, -5], [20, {y:.9}], [20, 5], [-20, 5], h: 6)");
            let took = |src: &str| {
                let bare: String = src.lines().filter(|l| !l.contains("chamfer")).map(|l| format!("{l}\n")).collect();
                (volume(&clean(src), "p") - volume(&clean(&bare), "p")).abs()
            };
            let rim = took(&format!("part p material PLA {{\n  body = {bar}\n  soft = chamfer body.top.edges 0.5\n}}\n"));
            // Half the size squared all the way round, less what the four corners share.
            close(rim, 0.125 * 100.0 - 4.0 * 0.125 / 3.0, 0.01);
            let foot = took(&format!("part p material PLA {{\n  body = box(60, 30, h: 4)\n  up = add {bar} on body.top\n  soft = chamfer edges(body, up) 0.5\n}}\n"));
            close(foot, 0.125 * 100.0 + 4.0 * 0.125 / 3.0, 0.01);
        }
    }
}

/// A bored hub, its bore eased by two small grooves, with a flat key standing in the bore from
/// 0.6 above the bottom: the bevel of the bore's mouth passes under the key at any size up to
/// there (a wall further from the edge than the bevel reaches is not in its way).
#[test]
fn a_bores_bevel_passes_under_a_key_it_does_not_reach() {
    let hub = "part p material PLA {\n  hub = cylinder(d: 18, h: 10)\n  bore = cut cylinder(d: 10.2, h: 8) at {x: 0, y: 0, z: -1}\n  key = add box(x: 2.6, y: 5.6, z: 6.4) at {x: 4.82, y: 0, z: 0.6}\n  ease = cut cylinder(d: 1.6, h: 8) at [{x: 3.4, y: 3.67, z: -1}, {x: 3.4, y: -3.67, z: -1}]\n";
    let bare = volume(&clean(&format!("{hub}}}\n")), "p");
    let took = |s: f64| (bare - volume(&clean(&format!("{hub}  foot = chamfer edges(hub.bottom, bore) {s}\n}}\n")), "p")) / (s * s);
    let (a, b, c) = (took(0.2), took(0.4), took(0.58));
    // (Evenly more per size squared as the ring it takes widens.)
    assert!(a < b && b < c, "{a} {b} {c}");
    close((c - b) / 0.18, (b - a) / 0.2, 0.2);
}

/// A boss standing 0.4 behind a plate's edge: a blend of the edge wider than that stops at the
/// boss's sides, each only as far as it goes, so past a corner of the boss it is the next side
/// that stops it: flat sides that meet at corners, one of them slanting away from the edge, then
/// flat sides that run into round corners. What it takes is the whole blend less what the
/// boss's foot covers of it, added up along the edge.
#[test]
fn a_blend_under_a_boss_stops_at_each_side_only_as_far_as_it_goes() {
    let took = |kind: &str, boss: &str, s: f64| {
        let part = format!("part p material PLA {{\n  plate = box(4, 10, h: 4)\n  boss = add {boss}\n");
        volume(&clean(&format!("{part}}}\n")), "p") - volume(&clean(&format!("{part}  soft = {kind} edges(plate.top, plate.side(-y)) {s}\n}}\n")), "p")
    };
    // (What the blend's section loses to a boss standing `gap` behind the edge: of a bevel a
    // triangle as wide as the boss's foot reaches under it, of a round what its arc leaves there.)
    let lost = |kind: &str, s: f64, gap: f64| {
        let a = (s - gap).max(0.0);
        if kind == "fillet" { s * a - a / 2.0 * (s * s - a * a).sqrt() - s * s / 2.0 * (a / s).asin() } else { a * a / 2.0 }
    };
    let want = |kind: &str, gap: &dyn Fn(f64) -> f64, s: f64| {
        let (n, dx) = (40000, 1e-4);
        4.0 * lost(kind, s, 0.0) - (0..n).map(|i| lost(kind, s, gap(-2.0 + (f64::from(i) + 0.5) * dx)) * dx).sum::<f64>()
    };
    let cornered = "polygon([-1.8, 1.5], [-0.3, 0.4], [1.2, 0.4], [1.2, 3], [-1.8, 3], h: 3) at {x: 0, y: -5, z: 4}";
    let beside = |x: f64| if (-1.8..=1.2).contains(&x) { 0.4 - (x + 0.3).min(0.0) * 1.1 / 1.5 } else { f64::INFINITY };
    let rounded = "rounded_box(3, 2.6, h: 3, r: 0.8) at {x: 0.2, y: -3.3, z: 4}";
    let round = |x: f64| {
        let d = (-0.5 - x).max(x - 0.9).max(0.0);
        if d < 0.8 { 1.2 - (0.64 - d * d).sqrt() } else { f64::INFINITY }
    };
    for (kind, sizes) in [("chamfer", [0.3, 0.5, 0.8, 1.5]), ("fillet", [0.3, 0.5, 1.0, 1.5])] {
        for s in sizes {
            close(took(kind, cornered, s), want(kind, &beside, s), 1e-4);
            close(took(kind, rounded, s), want(kind, &round, s), 1e-4);
        }
    }
}

/// A round boss standing flush out of a plate's rounded edge: a blend of its rim ends where its
/// side comes out of the round, and takes only what stands above it. The volumes are the strip
/// under the blend and over the plate's round, added up in small steps.
#[test]
fn a_blend_of_a_flush_boss_ends_where_it_comes_out_of_a_round() {
    let took = |kind: &str, soft: f64, x: f64, s: f64| {
        let part = format!("part p material PLA {{\n  plate = box(60, 30, h: 12)\n  soft = fillet plate.top.edges {soft}\n  cam = add cylinder(d: 20, h: 12) at {{x: {x}, y: 0, z: 0}}\n");
        volume(&clean(&format!("{part}}}\n")), "p") - volume(&clean(&format!("{part}  brim = {kind} edges(cam.top, cam) {s}\n}}\n")), "p")
    };
    let want = |fillet: bool, soft: f64, x: f64, s: f64| {
        let (n, m) = (100, 800);
        let mut v = 0.0;
        for i in 0..n {
            let d = (f64::from(i) + 0.5) * s / f64::from(n);
            let rho = 10.0 - s + d;
            let cone = if fillet { s - (s * s - d * d).sqrt() } else { d };
            for j in 0..m {
                let c = ((f64::from(j) + 0.5) * std::f64::consts::PI / f64::from(m)).cos();
                let (at, line) = (x + rho * c, 30.0 - soft);
                if x + 10.0 * c < line || at < line {
                    continue;
                }
                let round = if at > 30.0 { f64::MAX } else { soft - (soft * soft - (at - line).powi(2)).sqrt() };
                v += cone.min(round) * rho;
            }
        }
        2.0 * v * s / f64::from(n) * std::f64::consts::PI / f64::from(m)
    };
    // (At 1.5 and up the plate's own side is within reach too: only what is behind both is in the way.)
    for (fillet, soft, x, s) in [(false, 5.0, 28.0, 0.5), (false, 5.0, 34.0, 2.0), (false, 5.0, 20.0, 1.0), (false, 2.0, 34.0, 2.2), (true, 2.0, 28.0, 1.5), (true, 2.0, 34.0, 2.0), (true, 5.0, 20.0, 1.0)] {
        let (a, b) = (took(if fillet { "fillet" } else { "chamfer" }, soft, x, s), want(fillet, soft, x, s));
        assert!((a - b).abs() < 0.005 * b + 0.01, "fillet {fillet}, plate {soft}, at {x}, size {s}: took {a}, not {b}");
    }
}

/// The underside of a straight handle on a body that widens or narrows upward, all its edges
/// rounded at once: the round along the body reaches out past the handle's side, which cuts it.
/// What it takes per size squared runs evenly on from the sizes where it does not.
#[test]
fn a_handles_underside_rounds_on_a_leaning_body() {
    for body in ["[0, 0], [49, 0], [51, 40], [0, 40]", "[0, 0], [60, 0], [40, 40], [0, 40]"] {
        let part = format!("part p material PLA {{\n  body = revolve(polygon({body}))\n  handle = add polygon([30, -17], [110, -17], [110, 17], [30, 17], h: 10) at {{x: 0, y: 0, z: 15}}\n");
        let bare = volume(&clean(&format!("{part}}}\n")), "p");
        let took = |s: f64| (bare - volume(&clean(&format!("{part}  soft = fillet handle.bottom.edges {s}\n}}\n")), "p")) / (s * s);
        let (a, b, c) = (took(1.0), took(1.5), took(2.5));
        assert!(a > b && b > c, "{a} {b} {c}");
        close((b - c) / 1.0, (a - b) / 0.5, 0.3);
    }
}

/// A step cut across a block whose outline turns off just outside it (rounded, or cut
/// slanting): the round in the step's inside corner fills no further out than the block's own
/// outline at its ends.
#[test]
fn an_inside_round_keeps_within_an_outline_that_curves_off() {
    for corner in ["[20, 12], [15, 20]", "[20, 20, r: 8]"] {
        let part = format!("part p material PLA {{\n  body = polygon([-20, 0], [20, 0], {corner}, [-20, 20], h: 30)\n  step = cut box(x: 60, y: 30, z: 20) at {{x: 0, y: 25, z: 15}}\n");
        let bare = volume(&clean(&format!("{part}}}\n")), "p");
        let took = |s: f64| (volume(&clean(&format!("{part}  root = fillet edges(step.floor, step.side(-y)) {s}\n}}\n")), "p") - bare) / (s * s);
        let (a, b) = (took(1.0), took(1.9));
        close(b, a, 1e-6);
        // (The outline turns off 2 out from the step's side: a little less from there on.)
        let c = took(3.0);
        assert!(c < a && c > 0.97 * a, "{corner}: {a} {c}");
    }
}

// FADE-OUT: an edge whose two faces come tangent at one end of it, so its bend closes to
// nothing there (the crease between two rounds that cross, at the flat both run into). The
// ball's two contacts close on the edge in step with the bend, so a blend along it narrows to
// that point and has no end face. Two cylinders of radius R whose axes cross at right angles
// meet in such creases, four to each point where they touch. Along a quarter of one (from
// that point to where the faces stand square), with the ball's centre at
// (R - r)(cos t, sin t, cos t): the flat between the ball's two contacts takes R r^2 / 3 (the
// divergence theorem over it and the two strips of cylinder), and the round leaves of that the
// disc segments between flat and arc, which stand square to the centre's path (Pappus):
//   r^2 R (1 - J/2) + r^3 ((J - 4/3)/2 - (pi/2 - 1)/3),  J = integral over 0..pi/2 of acos(cos^2 t) sqrt(1 + cos^2 t) dt.
// In the inside corner of the two cylinders' union the round adds the same with the r^3 term
// turned round. A chamfer along an edge that fades out is that flat (it too narrows to the
// point; at a square edge it is the chamfer of equal setbacks).

/// Simpson's rule over [a, b].
fn simpson(f: impl Fn(f64) -> f64, a: f64, b: f64) -> f64 {
    let n = 2000;
    let h = (b - a) / n as f64;
    (0..=n).map(|i| f(a + i as f64 * h) * if i == 0 || i == n { 1.0 } else if i % 2 == 1 { 4.0 } else { 2.0 }).sum::<f64>() * h / 3.0
}
/// What a round of `r` takes along a quarter crease of two crossing cylinders of radius `big`
/// (`inside`: what it adds along one of their union).
fn fade_quarter(big: f64, r: f64, inside: bool) -> f64 {
    let j = simpson(|t| (t.cos() * t.cos()).min(1.0).acos() * (1.0 + t.cos() * t.cos()).sqrt(), 0.0, PI / 2.0);
    let cube = (j - 4.0 / 3.0) / 2.0 - (PI / 2.0 - 1.0) / 3.0;
    r * r * big * (1.0 - j / 2.0) + if inside { -cube } else { cube } * r * r * r
}
fn crossed(op: &str, blend: &str) -> String {
    format!("part p material PLA {{\n  a = cylinder(d: 20, h: 40) at {{x: 0, y: 0, z: -20}}\n  b = {op} cylinder(d: 20, h: 40) at {{x: -20, y: 0, z: 0}} along +x\n{blend}}}\n")
}
/// No flat end face of `feature` is left on the part.
fn no_end_faces(m: &Model, feature: &str) {
    let ends: Vec<String> = body(m, "p").faces.iter().filter(|f| f.tag.feature == feature && f.tag.role != "face").map(|f| f.tag.to_string()).collect();
    assert!(ends.is_empty(), "end faces left: {ends:?}");
}

#[test]
fn blends_fade_out_at_both_ends_where_crossing_cylinders_touch() {
    // What both cylinders hold, and what either does.
    let both = 16.0 * 1000.0 / 3.0;
    let either = 2.0 * PI * 100.0 * 40.0 - both;
    close(volume(&clean(&crossed("intersect", "")), "p"), both, 1e-9);
    // Outside edges: every crease fades out at both of its ends.
    let m = clean(&crossed("intersect", "  soft = fillet edges(a, b) 1\n"));
    close(volume(&m, "p"), both - 8.0 * fade_quarter(10.0, 1.0, false), 1e-8);
    no_end_faces(&m, "soft");
    let m = clean(&crossed("intersect", "  soft = chamfer edges(a, b) 1\n"));
    close(volume(&m, "p"), both - 8.0 * 10.0 / 3.0, 1e-8);
    no_end_faces(&m, "soft");
    // Inside edges.
    let m = clean(&crossed("add", "  soft = fillet edges(a, b) 1\n"));
    close(volume(&m, "p"), either + 8.0 * fade_quarter(10.0, 1.0, true), 1e-8);
    no_end_faces(&m, "soft");
}

/// An arm rounded in two views: `u` upright with rounds of `ru`, `s` cutting it from the side
/// with a round of `rs`. The two rounds cross and both run into the flat end y = -40, so the
/// crease between them fades out there, and runs on smoothly into the arm's other edges.
fn arm(ru: f64, rs: f64, blend: &str) -> String {
    format!("part p material PLA {{\n  u = polygon([0, 0], [0, -40, r: {ru}], [30, -40, r: {ru}], [30, 0], h: 60)\n  s = intersect polygon([0, 0], [-40, 0], [-40, 50, r: {rs}], [0, 50], h: 30) at {{x: 0, y: 0, z: 0}} along +x\n{blend}}}\n")
}

#[test]
fn arm_rounds_of_one_radius_fade_out_and_run_on_round_the_top() {
    // The creases of two rounds of 5 are quarters of the crossing cylinders'; from where they
    // stand square the blend runs on along the top's straight edges (35, 35 and 30 mm), which
    // meet in two mitres (each r^3 (5/3 - pi/2) twice taken; s^3 / 3 for a chamfer).
    let bare = volume(&clean(&arm(5.0, 5.0, "")), "p");
    let picked = "edges(s.round(3), u), edges(s.side(3), u)";
    for r in [0.5, 2.0] {
        let m = clean(&arm(5.0, 5.0, &format!("  soft = fillet {picked} {r}\n")));
        close(bare - volume(&m, "p"), 2.0 * fade_quarter(5.0, r, false) + (1.0 - PI / 4.0) * r * r * 100.0 - 2.0 * r * r * r * (5.0 / 3.0 - PI / 2.0), 1e-5);
        no_end_faces(&m, "soft");
        let m = clean(&arm(5.0, 5.0, &format!("  soft = chamfer {picked} {r}\n")));
        close(bare - volume(&m, "p"), 2.0 * 5.0 * r * r / 3.0 + 50.0 * r * r - 2.0 * r * r * r / 3.0, 1e-5);
        no_end_faces(&m, "soft");
    }
}

#[test]
fn arm_rounds_of_two_radii_fade_out_on_a_straight_line_of_sizes() {
    // The shape as met (rounds of 5 and 6): no closed form, but what a blend takes over its
    // size squared runs on a line whose start is the integral along the edges of what a
    // vanishing ball takes: tan(b/2) - b/2 for a round, tan^2(b/2) sin(b)/2 for the flat
    // between its contacts, b the bend between the faces. Along the crease y = -40 + s^2,
    // x = 5 - s sqrt(10 - s^2), z = 44 + s sqrt(12 - s^2), cos b = (s^2 - 5)(s^2 - 6) / 30.
    let crease = |per: &dyn Fn(f64) -> f64| {
        simpson(
            |s| {
                let (dx, dy, dz) = ((10.0 - 2.0 * s * s) / (10.0 - s * s).sqrt(), 2.0 * s, (12.0 - 2.0 * s * s) / (12.0 - s * s).sqrt());
                per((((s * s - 5.0) * (s * s - 6.0)) / 30.0).clamp(-1.0, 1.0).acos()) * (dx * dx + dy * dy + dz * dz).sqrt()
            },
            0.0,
            5f64.sqrt(),
        )
    };
    // Square edges: the top's three straight ones and the two short arcs of the round of 6.
    let square = 34.0 + 34.0 + 30.0 + 2.0 * 6.0 * (1.0f64 / 6.0).asin();
    let picked = "edges(s.round(3), u), edges(s.side(3), u), edges(s.side(2), u)";
    let bare = volume(&clean(&arm(5.0, 6.0, "")), "p");
    let round: &dyn Fn(f64) -> f64 = &|b| (b / 2.0).tan() - b / 2.0;
    let flat: &dyn Fn(f64) -> f64 = &|b| (b / 2.0).tan().powi(2) * b.sin() / 2.0;
    for (blend, start) in [("fillet", 2.0 * crease(round) + square * (1.0 - PI / 4.0)), ("chamfer", 2.0 * crease(flat) + square / 2.0)] {
        let took = |r: f64| {
            let m = clean(&arm(5.0, 6.0, &format!("  soft = {blend} {picked} {r}\n")));
            no_end_faces(&m, "soft");
            (bare - volume(&m, "p")) / (r * r)
        };
        let (a, b, c) = (took(0.5), took(1.0), took(2.0));
        close(b, a + (c - a) / 3.0, 1e-4);
        close(2.0 * a - b, start, 1e-4);
    }
    // The largest that was asked for, and with the radii a little off.
    clean(&arm(5.0, 6.0, &format!("  soft = fillet {picked} 4\n")));
    clean(&arm(5.05, 5.95, &format!("  soft = fillet {picked} 2\n")));
    // A ball as large as the round it must roll in still does not fit.
    refused(&arm(3.0, 10.0, &format!("  soft = fillet {picked} 3\n")), "E0520");
}

/// The same on a body that widens steeply, where the round along the handle's side touches its
/// end past the body, which cuts it; and under a handle with spline sides, where the crease of
/// the round along the body runs out along the handle's outline and ends a hair short.
#[test]
fn a_handles_underside_rounds_on_a_cone_and_under_spline_sides() {
    let straight = "[30, -17], [110, -17], [110, 17], [30, 17]";
    let spline = "[30, -20], spline([48, -17], [70, -10.5], [90, -13], [105, -9], [112, 0], [105, 9], [90, 13], [70, 10.5], [48, 17]), [30, 20]";
    for (body, handle) in [("[0, 0], [35, 0], [60, 40], [0, 40]", straight), ("[0, 0], [50, 0], [50, 40], [0, 40]", spline), ("[0, 0], [49, 0], [51, 40], [0, 40]", spline)] {
        let part = format!("part p material PLA {{\n  body = revolve(polygon({body}))\n  handle = add polygon({handle}, h: 10) at {{x: 0, y: 0, z: 15}}\n");
        let bare = volume(&clean(&format!("{part}}}\n")), "p");
        let took = |s: f64| (bare - volume(&clean(&format!("{part}  soft = fillet handle.bottom.edges {s}\n}}\n")), "p")) / (s * s);
        let (a, b, c, d) = (took(0.5), took(1.0), took(1.5), took(2.5));
        assert!(a > b && b > c && c > d, "{a} {b} {c} {d}");
        close((b - c) / 0.5, (a - b) / 0.5, 0.1);
        close((c - d) / 1.0, (b - c) / 0.5, 0.1);
    }
}

/// Every edge of a plain handle on a round body, root and rim together. The rims' rounds end
/// at the body, and what they uncover of it there is one face with the rest of it, also where
/// the body's seam runs along the handle's side (y = 0).
#[test]
fn a_box_handle_is_rounded_all_over_on_a_round_body() {
    for (y, half) in [(-5.0, 5.0f64), (0.0, 0.0)] {
        let part = format!("part p material PLA {{\n  body = cylinder(d: 80, h: 90)\n  handle = add box(50, 40, h: 10) at {{x: 58, y: {y}, z: 45}} along +y\n");
        let bare = volume(&clean(&format!("{part}}}\n")), "p");
        let took = |s: f64| (bare - volume(&clean(&format!("{part}  soft = fillet handle.edges {s}\n}}\n")), "p")) / (s * s);
        // A vanishing round takes 1 - pi/4 of its size squared per mm of a square outside edge,
        // and adds cot(a/2) - (pi - a)/2 per mm of an inside corner of angle a.
        let ys = if half > 0.0 { [-half, half] } else { [0.0, 10.0] };
        let rim: f64 = ys.iter().map(|&y| 2.0 * (83.0 - (1600.0 - y * y).sqrt())).sum::<f64>() + 80.0 + 20.0;
        let fill = |a: f64| 1.0 / (a / 2.0).tan() - (PI - a) / 2.0;
        // The body falls away from the handle's upper side, towards or from its lower one.
        let root: f64 = [(ys[0], -1.0), (ys[1], 1.0)].iter().map(|&(y, n): &(f64, f64)| 40.0 * fill(PI / 2.0 + n * (y / 40.0).asin())).sum();
        let arcs = 2.0 * 40.0 * ((ys[1] / 40.0).asin() - (ys[0] / 40.0).asin());
        let limit = (rim - arcs) * (1.0 - PI / 4.0) - root;
        let (a, b) = (took(0.5), took(1.0));
        close(2.0 * a - b, limit, 2e-3);
        let (c, d) = (took(2.0), took(3.0));
        assert!(a > b && b > c && c > d && d > 0.98 * a, "{a} {b} {c} {d}");
    }
}

/// A bar, a boss and a crossbar that stand across the rim of a round body, every edge rounded
/// or bevelled. Round the outside of the rim the upright between a side and the body's wall
/// meets the line between that side and the body's flat end: each fill stops at the other's
/// face, and what both would fill past it is filled. On the boss what the two ends lose and
/// what the foot gains all but cancel. At small sizes each edge counts once: what the outside
/// edges lose, less what the inside ones gain, the uprights opening wider than square by the
/// angle the body's wall has turned through there.
#[test]
fn what_stands_across_a_round_bodys_rim_is_blended_all_over() {
    // Where the bars' sides leave the body, the wall across a bar, the foot of the boss on
    // one flat end, and how far the uprights open (the same for bar and boss here).
    let (foot, across, round) = (1575.0f64.sqrt(), 80.0 * 0.125f64.asin(), 20.0 * 0.125f64.acos());
    let open = PI / 2.0 + 0.125f64.asin();
    // The feature, its outside edges, its square inside ones, its uprights.
    let shapes = [
        ("box(50, 10, h: 20) at {x: 58, y: 0, z: -10}", 120.0 + 2.0 * (83.0 - foot) + 10.0 + 40.0 + 20.0, 2.0 * (foot - 33.0) + 10.0 + across, 20.0),
        ("cylinder(d: 20, h: 50) at {x: 40, y: 0, z: -10}", 2.0 * 20.0 * PI, 2.0 * round, 60.0),
        ("box(100, 10, h: 10) at {x: 0, y: 0, z: 25}", 220.0 + 2.0 * (2.0 * (50.0 - foot) + 10.0) + 40.0, 4.0 * foot + 2.0 * across, 20.0),
    ];
    for (feature, outside, square, uprights) in shapes {
        let part = format!("part p material PLA {{\n  body = cylinder(d: 80, h: 30)\n  f = add {feature}\n");
        let bare = volume(&clean(&format!("{part}}}\n")), "p");
        // Per mm of a square edge, and of an inside one that opens to `open`.
        for (blend, each, wide) in [("fillet", 1.0 - PI / 4.0, 1.0 / (open / 2.0).tan() - (PI - open) / 2.0), ("chamfer", 0.5, open.sin() / 2.0)] {
            let took = |s: f64| (bare - volume(&clean(&format!("{part}  soft = {blend} f.edges {s}\n}}\n")), "p")) / (s * s);
            let [a, b, c, d] = [0.25, 0.5, 0.75, 1.0].map(took);
            let gained = each * square + wide * uprights;
            // Where the parabola through three sizes starts, against what the outside edges lose.
            close((8.0 * a - 6.0 * b + d) / 3.0 + gained, each * outside, 2e-3);
            // On one line with size: the fourth lies on that parabola.
            close(c + gained, b + (d - a) / 3.0 + gained, 2e-5);
        }
    }
}

/// The same on a ball, whose own faces are cut into patches with axes of their own.
#[test]
fn a_box_handle_is_rounded_all_over_on_a_ball() {
    let part = "part p material PLA {\n  body = sphere(d: 80)\n  handle = add box(60, 20, h: 10) at {x: 50, y: 0, z: 20}\n";
    let bare = volume(&clean(&format!("{part}}}\n")), "p");
    let took = |s: f64| (bare - volume(&clean(&format!("{part}  soft = fillet handle.edges {s}\n}}\n")), "p")) / (s * s);
    let (a, b, c) = (took(0.5), took(1.0), took(2.0));
    close(b, a, 1e-3);
    close(c, a, 5e-3);
}

/// A ledge as long as the wall it stands on, rounded along its front, one end and its
/// underside: at that end six edges meet the wall's own, and those that make a corner
/// together are rounded together.
#[test]
fn a_ledge_flush_with_its_walls_ends_is_rounded_on_three_sides() {
    let part = "part p material PETG {\n  body = box(156, 5, h: 50)\n  ledge = add box(156, 40, 20) on body.side(-y) at {z: 20}\n";
    let bare = volume(&clean(&format!("{part}}}\n")), "p");
    let took = |pick: &str, s: f64| bare - volume(&clean(&format!("{part}  soft = fillet [{pick}] {s}\n}}\n")), "p");
    let (top, end, under) = ("edges(ledge.top)", "edges(ledge.side(+x))", "edges(ledge.side(-z))");
    let all = |s: f64| took(&format!("{top}, {end}, {under}"), s);
    // The two pairs, less what they share: the end, and the edge between front and underside.
    let shared = (1.0 - std::f64::consts::FRAC_PI_4) * 1.5 * 1.5 * 156.0;
    let pairs = took(&format!("{top}, {end}"), 1.5) + took(&format!("{end}, {under}"), 1.5) - took(end, 1.5) - shared;
    close(all(1.5), pairs, 3e-3);
    close(all(0.5) / 0.25, all(1.0), 5e-3);
}

/// A box flush with the end of the cylinder it grows out of, bevelled all over: the outline of
/// the two on their common end turns in at the uprights between them, and is bevelled with
/// those first. Each edge once: at small sizes half the square of the size along the outside
/// edges, less what the inside ones fill.
#[test]
fn a_box_flush_with_a_cylinders_end_is_bevelled_all_over() {
    let part = "part p material PLA {\n  body = cylinder(d: 80, h: 60)\n  handle = add box(50, 20, h: 10) at {x: 58, y: 0, z: 0}\n";
    let bare = volume(&clean(&format!("{part}}}\n")), "p");
    let took = |s: f64| (bare - volume(&clean(&format!("{part}  soft = chamfer handle.edges {s}\n}}\n")), "p")) / (s * s);
    let (half, foot) = ((10.0f64 / 40.0).asin(), (1500.0f64).sqrt());
    let outside = 0.5 * (40.0 * (2.0 * PI - 2.0 * half) + 2.0 * (2.0 * (83.0 - foot) + 20.0) + 20.0);
    let inside = 0.5 * (40.0 * 2.0 * half + 20.0 * half.cos());
    let (a, b, c) = (took(0.25), took(0.5), took(1.0));
    close(2.0 * a - b, outside - inside, 1e-3);
    close(c - b, 2.0 * (b - a), 1e-2);
}

// POCKET-OUTLINES: a leaf cut through a disc, ribs left standing across it, and every edge of
// its pockets rounded: the upright inside corners first, then the outlines on both faces as
// closed smooth loops. A rib's wall meets the leaf's curved side in an edge the boolean
// marched, whose range ends a hair past its vertex: a round's end cap is where the vertex is,
// or the tool's edges lie beside the part's and the union leaves an edge a few microns long
// where the corner's round runs into the outline. And where an outline passes from the leaf's
// side onto a corner's round, the tool's wall on one only touches the part's other along the
// edge between them. Either fails on and off with size. What the outlines take, by Pappus:
// (1 - pi/4) r^2 along each loop, its centroid (5/6 - pi/4) r / (1 - pi/4) outside it.

fn pockets(veins: usize, blend: &str) -> String {
    let vein2 = if veins > 1 { "  vein2 = add stroke([71, 18.5], [55, 0], [71, -18.5], w: 5, h: 20) at {x: 0, y: 0, z: 0}\n" } else { "" };
    format!(
        "part p material PLA {{\n  disc = cylinder(d: 200, h: 20)\n  \
         leaf = cut polygon([20, 0], spline([34, 14], [51, 22.5], [70, 17]), [92, 0], spline([70, -17], [51, -22.5], [34, -14]), h: 20) at {{x: 0, y: 0, z: 0}}\n  \
         mid = add polygon([18, -2.5], [93, -2.5], [93, 2.5], [18, 2.5], h: 20) at {{x: 0, y: 0, z: 0}}\n  \
         vein1 = add stroke([53, 25.5], [34, 0], [53, -25.5], w: 5, h: 20) at {{x: 0, y: 0, z: 0}}\n{vein2}{blend}}}\n"
    )
}

#[test]
fn a_leafs_pockets_round_all_over_on_one_line_with_size() {
    use ploceus_kernel::{BlendKind, EdgeId, Size, blend_sized, mass_props};
    for (veins, sizes) in [(1, &[0.3, 0.5, 1.2][..]), (2, &[1.4, 1.9, 2.4][..])] {
        let bare = clean(&pockets(veins, ""));
        let b = body(&bare, "p");
        // The upright inside corners: every upright edge but the disc's own.
        let ups: Vec<EdgeId> = (0..b.edges.len() as u32)
            .map(EdgeId)
            .filter(|e| {
                let ed = &b.edges[e.ix()];
                let (p, q) = (b.vertices[ed.start.ix()].point, b.vertices[ed.end.ix()].point);
                (p.z - q.z).abs() > 1.0 && p.x.hypot(p.y) < 99.0
            })
            .collect();
        assert_eq!(ups.len(), 4 + 8 * veins);
        for &r in sizes {
            let cornered = blend_sized(b, &ups, BlendKind::Fillet, Size::constant(r), "bit_r").unwrap_or_else(|e| panic!("{r}: {}", e.message));
            // No scrap of an edge where a corner's round runs into the outline.
            let short = cornered.edges.iter().map(|e| e.curve.length(e.t0, e.t1)).fold(f64::INFINITY, f64::min);
            assert!(short > 0.01, "{r}: an edge {short:.1e} mm long");
            // A pocket either side of the midrib between each two ribs, an outline on each face;
            // the disc's rim is not one.
            let loops = 4.0 * (veins as f64 + 1.0);
            let outline = outline_at(&cornered, 0.0) + outline_at(&cornered, 20.0) - 2.0 * PI * 200.0;
            let expect = mass_props(&cornered).volume - (1.0 - PI / 4.0) * r * r * outline - loops * 2.0 * PI * (5.0 / 6.0 - PI / 4.0) * r * r * r;
            let veins_list = if veins > 1 { "leaf, mid, vein1, vein2" } else { "leaf, mid, vein1" };
            let m = clean(&pockets(veins, &format!("  bit_r = fillet edges([{veins_list}], [{veins_list}]) {r}\n")));
            close(volume(&m, "p"), expect, 1e-8);
        }
    }
}

// STEPPED-MOUTH: a mouth cut through a turned ring whose bore steps in over a leaning wall
// (corpus/attempts/5b0d4714aa24a05d, the tips of a bottle cage's arms). The mouth's faces
// hold the ring's axis, so every wall stands square on them, but the walls lean differently
// to each other: where the outline turns in (bore wall to cone) each round goes on behind the
// other's wall as far as the other's contact crosses its way, and the two reach the walls'
// common edge a hair apart. Sizes between 0.7 and 3 were refused as leaving a step or built
// with flats in that corner. Against a sum made without the kernel (cells of size/120, the
// kept solid the outline's and/or form of each wall's wedge with its edge rolled round;
// good to about 1 in 1000), and on one smooth line. (Sizes 1 and 1.5 are not built yet.)

fn stepped_ring(tips: &str) -> String {
    format!(
        "part p material PETG {{\n  arms = revolve(polygon([34.5, 0], [42, 0], [42, 12], [37, 12], [37, 8], [34.5, 4]))\n  mouth = cut polygon([0, 0], [80*sin(120), 80*cos(120)], [80*sin(120), -90], [-80*sin(120), -90], [-80*sin(120), 80*cos(120)], h: 40) at {{x: 0, y: 0, z: -10}}\n{tips}}}\n"
    )
}

#[test]
fn a_mouth_through_a_stepped_ring_rounds_past_the_corner_that_turns_in() {
    let bare = volume(&clean(&stepped_ring("")), "p");
    let took = |s: f64| {
        let m = clean(&stepped_ring(&format!("  tips = fillet edges(mouth, arms) {s}\n")));
        no_end_faces(&m, "tips");
        // The ring's eight faces and one round an edge: no flat left in a corner.
        assert_eq!(body(&m, "p").faces.len(), 20, "size {s}");
        (bare - volume(&m, "p")) / (s * s)
    };
    let (a, b, c, d) = (took(0.5), took(2.0), took(2.5), took(3.0));
    // (The sum's: 15.5801, 14.4365, 14.0753 and 13.7111 mm^3 per mm^2 of size.)
    close(a, 15.5801, 2e-3);
    close(b, 14.4365, 2e-3);
    close(d, 13.7111, 2e-3);
    // One line: evenly between its neighbours, and the small size where the large ones point
    // (the line bends a little).
    close(c, (b + d) / 2.0, 2e-4);
    close(a, b + 1.5 * (b - d), 5e-3);
}

// THIN-ROUND: walls thicker than a round that runs right round a flat face's outline (a box's
// bottom edges, all its edges, a hole's mouth). The inside has a sharp corner there: the hollow
// is that of the part with the round filled back. Every one of these was refused.

#[test]
fn walls_thicker_than_the_round_along_an_outline_leave_a_sharp_corner_inside() {
    use std::f64::consts::PI;
    // The hollow of a w by d outline with corners of r.
    let hollow = |w: f64, d: f64, r: f64, h: f64| (w * d - (4.0 - PI) * r * r) * h;
    for (body, round, shell, inside) in [
        ("box(60, 40, h: 30)", "a.bottom.edges 1", "a.top 2.4", hollow(55.2, 35.2, 0.0, 27.6)),
        ("box(60, 40, h: 30)", "a.edges 1", "a.top 2.4", hollow(55.2, 35.2, 0.0, 27.6)),
        ("box(60, 40, h: 30)", "a.edges 1", "2.4", hollow(55.2, 35.2, 0.0, 25.2)),
        ("rect(60, 40, r: 6, h: 30)", "a.bottom.edges 1", "a.top 2.4", hollow(55.2, 35.2, 3.6, 27.6)),
        ("rect(60, 40, r: 6, h: 30)", "a.bottom.edges 2.4", "a.top 2.4", hollow(55.2, 35.2, 3.6, 27.6)),
        ("rect(60, 40, r: 6, h: 30)", "a.top.edges 1", "a.top 2.4", hollow(55.2, 35.2, 3.6, 27.6)),
        ("cylinder(d: 40, h: 30)", "a.bottom.edges 1", "a.top 2.4", PI * 17.6 * 17.6 * 27.6),
        ("polygon([0, 0], [50, 0], [50, 20], [20, 20], [20, 50], [0, 50], h: 25)", "a.bottom.edges 1.5", "a.top 2", (46.0 * 16.0 + 16.0 * 30.0) * 23.0),
    ] {
        let solid = format!("part p material PLA {{\n  a = {body}\n  b = fillet {round}\n}}\n");
        let walls = solid.replace("}\n", &format!("  v = shell {shell}\n}}\n"));
        let took = volume(&clean(&solid), "p") - volume(&clean(&walls), "p");
        close(took, inside, 1e-6);
    }
    // Bevels too narrow for an inside of their own.
    for (body, inside) in [("rect(60, 40, r: 6, h: 30)", hollow(55.2, 35.2, 3.6, 27.6)), ("cylinder(d: 40, h: 30)", PI * 17.6 * 17.6 * 27.6)] {
        let solid = format!("part p material PLA {{\n  a = {body}\n  b = chamfer a.bottom.edges 1\n}}\n");
        let took = volume(&clean(&solid), "p") - volume(&clean(&solid.replace("}\n", "  v = shell a.top 2.4\n}\n")), "p");
        close(took, inside, 1e-6);
    }
    // A slot rounded at both mouths and the outline round it: the tube round the slot too.
    let slotted = "part p material PLA {\n  a = rect(60, 40, r: 6, h: 20)\n  s = cut slot(20, 5) on a.top through\n  b = fillet a.top.edges 1\n  c = fillet edges(s, a.bottom) 0.8\n}\n";
    let took = volume(&clean(slotted), "p") - volume(&clean(&slotted.replace("}\n", "  v = shell a.bottom 2\n}\n")), "p");
    close(took, hollow(56.0, 36.0, 4.0, 18.0) - (PI * 4.5 * 4.5 + 15.0 * 9.0) * 18.0, 1e-6);
    // A hole's mouth: its tube keeps its wall.
    let holed = "part p material PLA {\n  a = rect(60, 40, r: 6, h: 30)\n  h = cut hole(d: 12) on a.top through\n  b = fillet h.edges 1\n}\n";
    let took = volume(&clean(holed), "p") - volume(&clean(&holed.replace("}\n", "  v = shell a.bottom 2.4\n}\n")), "p");
    close(took, hollow(55.2, 35.2, 3.6, 27.6) - PI * 8.4 * 8.4 * 27.6, 1e-6);
}

// ... also where the sides lean or curve (a pot, a bowl, a tray with draft, an oval dish): the
// hollow is that of the part before it was rounded. And a round there bigger than the walls has
// an inside of its own.

#[test]
fn leaning_walls_thicker_than_the_round_below_them_are_hollowed_as_before_it() {
    let took = |solid: &str, wall: f64| volume(&clean(solid), "p") - volume(&clean(&solid.replace("}\n", &format!("  v = shell a.top {wall}\n}}\n"))), "p");
    let pot = "loft(rect(60, 60, r: 8), rect(90, 90, r: 12), at: [0, 80])";
    for (body, wall) in [(pot, 3.0), ("loft(circle(d: 50), circle(d: 90), circle(d: 110), at: [0, 25, 50])", 3.0), ("rect(60, 40, r: 6, h: 30) draft 3", 2.4), ("ellipse(90, 60, h: 20)", 2.4)] {
        let plain = took(&format!("part p material PLA {{\n  a = {body}\n}}\n"), wall);
        for blend in ["fillet a.bottom.edges 1", "fillet a.bottom.edges 2", "chamfer a.bottom.edges 1"] {
            // (The bowl leans so far that this bevel leaves a narrow one inside.)
            if blend.starts_with("chamfer") && body.starts_with("loft(circle") {
                continue;
            }
            close(took(&format!("part p material PLA {{\n  a = {body}\n  b = {blend}\n}}\n"), wall), plain, 1e-5);
        }
    }
    // Round the 192 mm or so of the inside's edge, a round of r - wall takes about a fifth of
    // its square (the pot's sides lean out).
    let solid = |r: f64| format!("part p material PLA {{\n  a = {pot}\n  b = fillet a.bottom.edges {r}\n}}\n");
    let plain = took(&solid(2.0), 3.0);
    let (one, two) = (plain - took(&solid(4.0), 3.0), plain - took(&solid(5.0), 3.0));
    assert!(one > 20.0 && one < 45.0 && (two / one - 4.0).abs() < 0.1, "{one} then {two}");
}

// A plate with round corners, or a slot or a disc on its side, set into a round body (a flat mug
// handle): where the plate's round corner crosses the body's side the crease turns back, and one
// that ended exactly in its turn was not known for one (its mirror image, a hair off, was).

#[test]
fn a_round_cornered_plate_set_into_a_round_body_is_rounded_all_over() {
    let plate = |at: &str, r: Option<f64>| {
        let round = r.map_or(String::new(), |r| format!("  j = fillet edges(h, b) {r}\n"));
        volume(&clean(&format!("part p material PLA {{\n  b = cylinder(d: 80, h: 60)\n  h = add {at} along +y\n{round}}}\n")), "p")
    };
    for (at, k) in [
        ("rect(50, 30, r: 12, h: 8) at {x: 55, y: -4, z: 30}", 14.5),
        ("rect(50, 30, r: 12, h: 2) at {x: 55, y: -1, z: 30}", 12.7),
        ("slot(50, 30, h: 8) at {x: 52, y: -4, z: 30}", 15.0),
        ("cylinder(d: 24, h: 8) at {x: 40, y: -4, z: 30}", 11.0),
        // Across the body's bottom rim too.
        ("rect(50, 30, r: 12, h: 8) at {x: 55, y: -4, z: 0}", 13.5),
    ] {
        let sharp = plate(at, None);
        for r in [0.6, 1.0, 2.0] {
            let added = (plate(at, Some(r)) - sharp) / (r * r);
            assert!((added / k - 1.0).abs() < 0.08, "{at} {r}: {added} r²");
        }
    }
}

// A small lofted cap with round corners (a keycap), its walls nearly as thick as the corners'
// radius: refused as folding (by a curved face's box, a hair too big) or as not meeting (the
// inside's corner, small and aside of the outside's). The hollow of such a part, all its faces
// ruled, is a cubic in the walls' thickness.

#[test]
fn a_small_cap_is_hollowed_by_walls_nearly_its_corners_radius() {
    for (cap, open) in [
        ("loft(rect(18, 18, r: 2), rect(12, 13, r: 2), at: [0, 9])", "a.bottom "),
        ("loft(rect(18, 18, r: 2), rect(12, 13, r: 2), at: [0, 9])", "a.top "),
        ("loft(rect(18, 18, r: 2), rect(12, 13, r: 2), at: [0, 9])", ""),
        ("loft(rect(12, 12, r: 2), rect(18, 18, r: 2), at: [0, 9])", "a.top "),
    ] {
        let walls = |t: f64| volume(&clean(&format!("part p material PLA {{\n  a = {cap}\n  v = shell {open}{t}\n}}\n")), "p");
        let w = [0.0, walls(0.4), walls(0.8), walls(1.2), walls(1.6)];
        let fourth = w[0] - 4.0 * w[1] + 6.0 * w[2] - 4.0 * w[3] + w[4];
        assert!(fourth.abs() < 1e-3 * w[4], "{cap} {open}: {w:?} {fourth}");
    }
    // A round smaller than the walls on top of it changes nothing inside.
    let solid = "part p material PLA {\n  a = loft(rect(18, 18, r: 2), rect(12, 13, r: 2), at: [0, 9])\n}\n";
    let took = |s: &str| volume(&clean(s), "p") - volume(&clean(&s.replace("}\n", "  v = shell a.bottom 1.5\n}\n")), "p");
    close(took(&solid.replace("}\n", "  t = fillet a.top.edges 0.5\n}\n")), took(solid), 1e-5);
}

// Every edge of an L rounded, then hollowed: the round of its inside corner is followed (the
// inside turns round it by the walls more), those of the outside edges are not. Refused before.

#[test]
fn an_l_with_every_edge_rounded_is_hollowed() {
    let a = "polygon([0, 0], [60, 0], [60, 30], [30, 30], [30, 60], [0, 60], h: 25)";
    for r in [0.5, 1.0, 2.0] {
        for (open, h) in [("a.top ", 23.0), ("", 21.0)] {
            let solid = format!("part p material PLA {{\n  a = {a}\n  b = fillet a.edges {r}\n}}\n");
            let took = volume(&clean(&solid), "p") - volume(&clean(&solid.replace("}\n", &format!("  v = shell {open}2\n}}\n"))), "p");
            close(took, (56.0 * 26.0 + 26.0 * 30.0 + (1.0 - PI / 4.0) * (r + 2.0) * (r + 2.0)) * h, 1e-6);
        }
    }
}

// Two bevels that meet at a corner of a lug on a round body, with a sliver along their mitre:
// that was taken for a wall 0.2 mm thick between them.

#[test]
fn bevels_that_meet_at_a_lugs_corner_are_no_thin_wall() {
    let lug = |r: f64| volume(&clean(&format!("part p material PLA {{\n  a = cylinder(d: 60, h: 30)\n  h = add slot(40, 16, h: 8) at {{x: 32, y: 0, z: 0}}\n  j = chamfer edges(h, a) {r}\n}}\n")), "p");
    let sharp = volume(&clean("part p material PLA {\n  a = cylinder(d: 60, h: 30)\n  h = add slot(40, 16, h: 8) at {x: 32, y: 0, z: 0}\n}\n"), "p");
    for r in [1.0, 1.6, 2.0, 2.5, 3.0] {
        let k = (lug(r) - sharp) / (r * r);
        assert!((k - (15.83 + 0.55 * r)).abs() < 0.05, "{r}: {k} r²");
    }
}

/// A leaning wall flush with its base's side, the edge between them rounded together with the wall's own
/// foot edges: what fills the inside edge stops short of the corner. That is a warning with the one
/// edge to pick instead, and what it offers builds with no notch and the whole fill.
#[test]
fn a_flat_notch_where_an_inside_edge_meets_an_outside_one_is_told() {
    let src = |sel: &str| format!("part p material PLA {{\n  a = box(70, 80, h: 6)\n  b = add box(70, 6, h: 90) at {{x: 0, y: 20, z: 3}} along [0, -0.3, 1]\n  j = {sel}\n}}\n");
    // (What meets is the inside edges alone.)
    let plain = src("fillet edges(b, a.top) 1");
    let m = evaluate(&plain);
    assert!(m.diags.is_empty(), "{}", rendered(&m, &plain));
    let with = src("fillet [edges(b, a.top), edges(a.top, a.side(+x))] 1");
    let m = evaluate(&with);
    let r = rendered(&m, &with);
    assert!(r.contains("W0533") && r.contains("small flat notch at"), "{r}");
    let told = r.split("` takes the inside edge").next().and_then(|t| t.rsplit('`').next()).expect("a pick");
    let alone = src(&format!("{told} 1"));
    let m = evaluate(&alone);
    let r = rendered(&m, &alone);
    assert!(!r.contains("W0533") && !r.contains("error"), "{alone}{r}");
}

// COVERED-CREASE: the crease of two rounded bodies that a third covers part of (three balls; an
// agent's sleeping fox, its snout's crease running in under the tail). The crease ends where
// three inside creases meet, with no face there for the fill to end on: it runs on along the
// crease's own continuation into the third body and ends buried in it, the other two creases
// running across its face up to the third. Between balls it was refused at every size (the
// tool, run on by a crude length, wound round onto itself); between a loft and an ellipsoid it
// was built with a flat end face left at each corner. Against a sum made without the kernel
// (cells of size/40: a point is filled where it is outside all three and no ball of the size
// kept outside the first two holds it; good to about 1 in 1000), on one line with size, and
// towards what the uncovered crease gives as the size goes to nothing: the section between the
// faces' tangent planes, tan(a/2) - a/2 for normals a apart, along its length.

fn covered(a: &str, b: &str, c: &str, blend: &str) -> String {
    format!("part p material PLA {{\n  a = {a}\n  b = add {b}\n  c = add {c}\n{blend}}}\n")
}

#[test]
fn a_fill_runs_on_under_a_third_body_that_covers_its_crease() {
    // What the fill adds over the size squared: no flat end left, a face of it along each edge
    // of the crease and nothing else new.
    let adds = |shapes: [&str; 3], faces: usize, s: f64, tier: &str| {
        let bare = volume(&clean(&covered(shapes[0], shapes[1], shapes[2], "")), "p");
        let m = clean(&covered(shapes[0], shapes[1], shapes[2], &format!("  j = blend a to b {s}{tier}\n")));
        no_end_faces(&m, "j");
        assert_eq!(body(&m, "p").faces.len(), faces, "size {s}");
        (volume(&m, "p") - bare) / (s * s)
    };
    // Where four sizes point at a fifth among them (1, 2, 4 and 6 at 3).
    let between = |at: [f64; 4]| -0.2 * at[0] + 0.75 * at[1] + 0.5 * at[2] - 0.05 * at[3];

    // Three balls, the round (a ball rolled along the crease).
    let balls = ["sphere(d: 40) at {x: 0, y: 0, z: 30}", "sphere(d: 30) at {x: 24, y: 0, z: 30}", "sphere(d: 24) at {x: 12, y: -16, z: 28}"];
    let round = |s: f64| adds(balls, 15, s, " continuity: G1");
    let (h, a, b, c, d) = (round(0.5), round(1.0), round(2.0), round(4.0), round(6.0));
    // (The sum's: 9.6657, 9.0228, 7.9131, 6.2862 and 5.1242 mm^3 per mm^2 of size.)
    close(h, 9.6657, 2e-3);
    close(a, 9.0228, 2e-3);
    close(b, 7.9131, 2e-3);
    close(c, 6.2862, 2e-3);
    close(d, 5.1242, 2e-3);
    close(round(3.0), between([a, b, c, d]), 1e-3);
    // The crease is a circle where the first two balls meet, their normals `apart` there; the
    // third leaves `open` of it uncovered. Sizes halving towards nothing point at that (the
    // line bends a little, so three of them).
    let x: f64 = (24.0 * 24.0 + 20.0 * 20.0 - 15.0 * 15.0) / 48.0;
    let rho = (20.0 * 20.0 - x * x).sqrt();
    let apart = ((20.0 * 20.0 + 15.0 * 15.0 - 24.0 * 24.0) / (2.0 * 20.0 * 15.0_f64)).acos();
    let (cx, cy, cz) = (12.0 - x, -16.0_f64, -2.0);
    let open = 2.0 * (PI - ((cx * cx + cy * cy + cz * cz + rho * rho - 12.0 * 12.0) / (2.0 * rho * cy.hypot(cz))).acos());
    let limit = ((apart / 2.0).tan() - apart / 2.0) * rho * open;
    close((8.0 * round(0.125) - 6.0 * round(0.25) + h) / 3.0, limit, 2e-4);

    // The blend as written (G2) ends the same way: on one line, and towards its own section
    // between flat faces (a quartic from contact to contact, its second points half way to
    // where the tangents cross and its middle one there: a tenth of the parallelogram on the
    // two tangents, each `size * tan(apart / 2)` long).
    let smooth = |s: f64| adds(balls, 15, s, "");
    close(smooth(3.0), between([smooth(1.0), smooth(2.0), smooth(4.0), smooth(6.0)]), 1e-3);
    let limit = 0.1 * (apart / 2.0).tan().powi(2) * apart.sin() * rho * open;
    close((8.0 * smooth(0.125) - 6.0 * smooth(0.25) + smooth(0.5)) / 3.0, limit, 2e-4);

    // Three ellipsoids (spline faces, the crease a spline carried on).
    let eggs = ["ellipsoid(44, 36, h: 38) at {x: 0, y: 0, z: 30}", "ellipsoid(30, 26, h: 34) at {x: 24, y: 0, z: 30}", "ellipsoid(24, 30, h: 22) at {x: 12, y: -16, z: 28}"];
    // (The sum's: 6.0348 and 4.3273.)
    close(adds(eggs, 15, 1.0, " continuity: G1"), 6.0348, 2e-3);
    close(adds(eggs, 15, 4.0, " continuity: G1"), 4.3273, 2e-3);

    // A loft and an ellipsoid under a ball, which kept flat ends: none now, and on one line
    // (1, 1.5, 2.5 and 3 at 2).
    let loft = ["loft(circle(d: 28), circle(d: 42), circle(d: 28), at: [0, 25, 50]) at {x: 0, y: -25, z: 30} along +y", eggs[1], "sphere(d: 24) at {x: 16, y: -14, z: 32}"];
    let l = |s: f64| adds(loft, 13, s, " continuity: G1");
    close(l(2.0), (4.0 * (l(1.5) + l(2.5)) - l(1.0) - l(3.0)) / 6.0, 1e-3);
}

/// A pull for a zip: a round loop with a square head, its outline one long curve and three
/// straight sides. The plane halving the corner between the two crosses the curve again a way on,
/// and what it cut off there, 8 mm of edge at each corner, was left sharp. As the size goes to
/// nothing the rounds take (1 - pi/4) of its square along every edge.
#[test]
fn a_round_goes_on_where_its_edge_bends_back_over_the_corners_plane() {
    let src = |r: &str| {
        format!(
            "part p material PLA {{\n  a = polygon([-8, 37, r: 4], [8, 37, r: 4], [8, 28.5], spline([18.02, 12.63], [22, 0], [15.55, -15.55], [0, -22], [-15.55, -15.55], [-22, 0], [-18.02, 12.63]), [-8, 28.5], h: 9)\n  h = cut cylinder(d: 30, h: 9) at {{x: 0, y: 0, z: 0}}\n{r}}}\n"
        )
    };
    let bare = clean(&src(""));
    let v0 = volume(&bare, "p");
    // Every sharp edge but the upright ones.
    let b = body(&bare, "p");
    let long: f64 = b.edges.iter().map(|e| (e.curve.eval(e.t0), e.curve.eval(e.t1), e.curve.length(e.t0, e.t1))).filter(|(p, q, _)| (p.z - q.z).abs() < 1e-9).map(|x| x.2).sum();
    let k = |r: f64| (v0 - volume(&clean(&src(&format!("  r = fillet [a.top.edges, a.bottom.edges] {r}\n"))), "p")) / (r * r);
    let (a, b, c) = (k(0.5), k(1.0), k(2.0));
    close(2.0 * a - b, (1.0 - PI / 4.0) * long, 1e-3);
    close(c, a + 3.0 * (b - a), 1e-3);
}

/// The mouth of a chameleon, cut flush with the flat of its head beside its eye: two copies of
/// the eye's outline lie 0.0001 mm apart there, and no point between them is clear of both.
#[test]
fn a_cut_past_two_copies_of_one_outline_builds() {
    let all = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../corpus/attempts/4be1fe4d4043a0da/design.weave")).unwrap();
    // (Its shape alone: none of its loads or checks.)
    let end = all.find("check single_solid").unwrap();
    let m = evaluate(&all[..end]);
    assert_eq!(m.errors(), 0, "{}", rendered(&m, &all[..end]));
}

/// Two toes on a turtle's belly, their rims and the creases they make picked together: the
/// creases' fills came apart from the rims' rounds and ended in flats six times their size. It
/// is refused, as any corner not built yet is.
#[test]
fn a_blend_that_ends_in_a_flat_larger_than_itself_is_refused() {
    let all = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../corpus/attempts/2bf2b92ae0e413c5/design.weave")).unwrap();
    let at = all.find("  hind_r = ").unwrap();
    let cut = all[at..].find('\n').unwrap() + at;
    let src = format!("{}  hind_r = fillet hind.top.edges 0.8\n}}\n", &all[..at]);
    assert!(cut > at);
    let m = evaluate(&src);
    let r = rendered(&m, &src);
    assert!(r.contains("hind_r") && m.errors() > 0, "{r}");
}

/// A ski rack's arm on its back plate: the arm's bottom ends in an inside round, and that round's
/// surface, carried on past the end of the crease, comes back over it lower down. What was cut away
/// behind it there left 1.9 mm of the crease bare in the middle of its fill.
#[test]
fn a_fill_is_not_bitten_by_the_round_it_ends_at() {
    let all = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../corpus/attempts/bbd39683a155ca6c/design.weave")).unwrap();
    let at = all.find("    root = ").unwrap();
    let with = |last: &str| format!("{}{last}  }}\n}}\n", all[..at].replace("for i in 1..3 {", "for i in 2..2 {"));
    let v = |last: &str| {
        let src = with(last);
        let m = evaluate(&src);
        assert_eq!(m.errors(), 0, "{}", rendered(&m, &src));
        m.parts.iter().map(|p| p.body.as_ref().map_or(0.0, ploceus_kernel::mass::body_volume)).sum::<f64>()
    };
    let v0 = v("");
    let k = |r: f64| (v(&format!("    root = fillet edges(web.side(-y), [arm, arm2]) {r}\n")) - v0) / (r * r);
    // (Two creases of 97.79 mm; the round of the arm takes a little off the top end.)
    close(k(0.3), 2.0 * 97.79 * (1.0 - PI / 4.0), 3e-3);
    close(k(2.4), 41.1, 3e-3);
}

/// A snap-on clip, the inside and outside edges of its two lips rounded one after the other: the
/// rounds over the lips' ends stop at the first ones. Its wall is the 1.6 mm between bore and
/// outside, not the 0.5 mm from that notch to the bore.
#[test]
fn a_clips_wall_is_not_measured_from_the_notch_between_its_rounds() {
    let src = "part clip material PETG {
  ring = cylinder(r: 5.1, h: 13)
  bore = cut cylinder(r: 3.5, h: 13) at {x: 0, y: 0, z: 0}
  gap = cut polygon([-2.8, 2.1], [2.8, 2.1], [7, 5.25], [-7, 5.25], h: 13) at {x: 0, y: 0, z: 0}
  lips = fillet edges(gap, bore) 0.5
  tips = fillet edges(gap, ring) 0.5
}
check min_wall(clip) >= 1.55
";
    let m = evaluate(src);
    assert_eq!(m.errors(), 0, "{}", rendered(&m, src));
    assert_eq!(m.checks[0].pass, Some(true), "{:?}", m.checks[0]);
}

/// A blind hole half a millimetre from a box's side, the box then hollowed to 1.6 mm walls: the
/// walls round the hole would stand out through the side. That was built, 1.1 mm outside the part.
#[test]
fn a_hollows_walls_do_not_stand_out_through_the_part() {
    let src = |y: f64, first: bool| {
        let (hole, shell) = (format!("  h = cut hole(d: 3, depth: 4) on b.top at {{x: 0, y: {y}}}\n"), "  v = shell b.bottom 1.6\n");
        let (one, two) = if first { (shell, hole.as_str()) } else { (hole.as_str(), shell) };
        format!("part p material PLA {{\n  b = box(35, 45, h: 25)\n{one}{two}}}\n")
    };
    for y in [-20.5, -19.9] {
        let m = evaluate(&src(y, false));
        let r = rendered(&m, &src(y, false));
        assert!(r.contains("thicker than half of a wall") && r.contains("shell first"), "{r}");
        clean(&src(y, true));
    }
    clean(&src(-10.0, false));
}
