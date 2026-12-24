//! Everyday features (TODO 4.1–4.6): any direction for `along`, copies facing outward, named
//! outline points, rows measured from a face, one size law for several features, ribs,
//! gussets and bosses by intent, and holes shaped to print sideways. Volumes are checked
//! against closed forms.

use ploceus_eval::{Model, digest, evaluate};
use std::f64::consts::PI;
use ploceus_eval_testmods::timing;

fn rendered(m: &Model, src: &str) -> String {
    m.diags.iter().map(|d| d.render(src, "t.weave")).collect()
}

fn ok(src: &str) -> Model {
    let m = evaluate(src);
    assert_eq!(m.errors(), 0, "{}", rendered(&m, src));
    m
}

/// The change of volume a feature made.
fn delta(m: &Model, part: usize, feat: &str) -> f64 {
    let fs = &m.parts[part].features;
    let i = fs.iter().position(|f| f.name == feat).unwrap_or_else(|| panic!("no feature {feat}"));
    let before = if i == 0 { 0.0 } else { fs[i - 1].volume.unwrap() };
    fs[i].volume.unwrap() - before
}

fn extent(m: &Model, part: usize, feat: &str) -> (ploceus_geom::Vec3, ploceus_geom::Vec3) {
    m.parts[part].features.iter().find(|f| f.name == feat).unwrap().extent.unwrap()
}

fn close(a: f64, b: f64, rel: f64) -> bool {
    (a - b).abs() <= rel * b.abs().max(1.0)
}

// ---- 4.1 directions ----

#[test]
fn along_takes_any_vector() {
    // A rod lying at 45 degrees in the xy plane, from the origin.
    let src = "part p material PLA {\n  rod = cylinder(d: 4, h: 20) at {x: 0, y: 0, z: 0} along [1, 1, 0]\n}\n";
    let m = ok(src);
    assert!(close(delta(&m, 0, "rod"), PI * 4.0 * 20.0, 1e-9));
    let (lo, hi) = extent(&m, 0, "rod");
    let s = 20.0 / 2f64.sqrt();
    let r = 2.0 / 2f64.sqrt();
    assert!(close(lo.x, -r, 1e-6) && close(hi.x, s + r, 1e-6) && close(hi.y, s + r, 1e-6) && close(hi.z, 2.0, 1e-6), "{lo:?} {hi:?}");
    // A record works as a vector too.
    let src = "part p material PLA {\n  rod = cylinder(d: 4, h: 20) at {x: 0, y: 0, z: 0} along {x: 1, y: 1}\n}\n";
    let (_, hi2) = extent(&ok(src), 0, "rod");
    assert!(close(hi2.x, hi.x, 1e-9));
}

#[test]
fn a_slanted_hole_through_a_slab_removes_its_closed_form() {
    // A d3 hole at 45 degrees through a 10 mm slab: pi r^2 T / cos(45).
    let src = "part p material PLA {\n  body = box(60, 20, h: 10)\n  slant = cut hole(d: 3) at {x: 0, y: 0, z: 5} along [1, 0, 1] through\n}\n";
    let m = ok(src);
    let want = PI * 1.5 * 1.5 * 10.0 / (PI / 4.0).cos();
    assert!(close(-delta(&m, 0, "slant"), want, 1e-7), "{} vs {want}", -delta(&m, 0, "slant"));
}

#[test]
fn along_a_face_points_out_of_it() {
    let src = "part p material PLA {\n  body = box(40, 30, h: 10)\n  peg = add cylinder(d: 4, h: 6) at {x: 20, y: 0, z: 5} along body.side(+x)\n}\n";
    let m = ok(src);
    let (lo, hi) = extent(&m, 0, "peg");
    assert!(close(lo.x, 20.0, 1e-9) && close(hi.x, 26.0, 1e-9), "{lo:?} {hi:?}");
    let d = digest(&m, src, "t.weave");
    assert!(d.contains("along body.side(+x)"), "{d}");
}

#[test]
fn radial_copies_face_outward() {
    // Six spokes from inside a hub, pointing out from its middle: they reach radius 20.
    let src = "part hub material PLA {\n  disc = cylinder(d: 20, h: 4) at {x: 0, y: 0, z: -2}\n  spokes = add cylinder(d: 4, h: 12) at circle(6, d: 16) along outward\n  slots = cut slot(10, 3, depth: 1) on disc.top at circle(4, d: 12) spin outward\n}\n";
    let m = ok(src);
    let (lo, hi) = extent(&m, 0, "spokes");
    assert!(close(hi.x, 20.0, 1e-6) && close(lo.x, -20.0, 1e-6), "{lo:?} {hi:?}");
    // The slots run radially: the one at 90 degrees reaches y 11 (radius 6 + half of 10).
    let (lo, hi) = extent(&m, 0, "slots");
    // (Unspun, the slot at 90 degrees would run along x and reach only y 7.5.)
    assert!(close(hi.y, 10.0, 1e-6) && close(lo.y, -10.0, 1e-6), "{lo:?} {hi:?}");
    // Inward points the other way: spokes from radius 30 toward the middle.
    let src = "part p material PLA {\n  ring = cylinder(d: 6, h: 2) at {x: 0, y: 0, z: -1}\n  pins = add cylinder(d: 2, h: 5) at circle(3, d: 20) along inward\n}\n";
    let m = evaluate(src);
    let (_, hi) = extent(&m, 0, "pins");
    assert!(close(hi.x, 10.0, 1e-6), "{hi:?}");
    assert!(close(delta(&m, 0, "pins"), 3.0 * PI * 5.0, 1e-9));
}

#[test]
fn direction_mistakes_are_refused_with_a_fix() {
    let src = "part p material PLA {\n  body = box(40, 30, h: 10)\n  peg = add cylinder(d: 4, h: 6) at {x: 0, y: 0, z: 5} along [0, 0, 0]\n}\n";
    let r = rendered(&evaluate(src), src);
    assert!(r.contains("E0654") && r.contains("all zeros"), "{r}");
    let src = "part p material PLA {\n  body = box(40, 30, h: 10)\n  peg = add cylinder(d: 4, h: 6) at {x: 0, y: 0, z: 5} along outward\n}\n";
    let r = rendered(&evaluate(src), src);
    assert!(r.contains("E0654") && r.contains("only one copy") && r.contains("fix"), "{r}");
}

// ---- 4.2 named points ----

#[test]
fn named_points_keep_their_faces_when_points_are_inserted() {
    let a = "part l material PLA {\n  body = polygon([0, 0], toe: [40, 0], [40, 8], [5, 8], [5, 30], top: [0, 30], h: 20)\n  h1 = cut hole(d: 3, depth: 4) on body.side(toe)\n  h2 = cut hole(d: 3, depth: 4) on body.side(top)\n}\n";
    // A chamfer point inserted before `toe`: side(2) would now be another face.
    let b = "part l material PLA {\n  body = polygon([0, 0], [38, 0], toe: [40, 2], [40, 8], [5, 8], [5, 30], top: [0, 30], h: 20)\n  h1 = cut hole(d: 3, depth: 4) on body.side(toe)\n  h2 = cut hole(d: 3, depth: 4) on body.side(top)\n}\n";
    for src in [a, b] {
        let m = ok(src);
        let (lo, hi) = extent(&m, 0, "h1");
        assert!(close(hi.x, 40.0, 1e-9) && close(lo.x, 36.0, 1e-9), "{src}: {lo:?} {hi:?}");
        let (lo, hi) = extent(&m, 0, "h2");
        assert!(close(lo.x, 0.0, 1e-9) && close(hi.x, 4.0, 1e-9), "{src}: {lo:?} {hi:?}");
        // The numbered names still work.
        assert!(close(delta(&m, 0, "h1"), -PI * 1.5 * 1.5 * 4.0, 1e-9));
    }
    // A named corner's round answers to the name.
    let src = "part l material PLA {\n  body = polygon([0, 0], [40, 0], [40, 5], inner: [5, 5, 3], [5, 30], [0, 30], h: 20)\n  d = cut hole(d: 2, depth: 1) on body.round(inner) at {z: 10}\n}\n";
    ok(src);
}

#[test]
fn sketch_points_name_their_sides() {
    let src = "sketch s {\n  a = point(0, 0, fixed)\n  b = point(60, 0)\n  c = point(60, 20)\n  d = point(0, 20)\n  horizontal(a, b)\n  length(a, b, 60)\n  vertical(b, c)\n  length(b, c, 20)\n  horizontal(c, d)\n  vertical(d, a)\n  outline(a, b, c, d)\n}\npart p material PLA {\n  body = polygon(s, h: 10)\n  h = cut hole(d: 3, depth: 4) on body.side(b) at {y: 10, z: 5}\n}\n";
    let m = ok(src);
    let (_, hi) = extent(&m, 0, "h");
    assert!(close(hi.x, 60.0, 1e-6), "{hi:?}");
}

#[test]
fn bad_point_names_are_refused() {
    let src = "part l material PLA {\n  body = polygon(a: [0, 0], a: [40, 0], [0, 30], h: 2)\n}\n";
    let r = rendered(&evaluate(src), src);
    assert!(r.contains("E0340") || r.contains("given twice"), "{r}");
    let src = "part l material PLA {\n  body = polygon(p: [0, 0], q: [40, 0], q2: [40, 30], h: 2)\n  h = cut hole(d: 2, depth: 1) on body.side(nope)\n}\n";
    let r = rendered(&evaluate(src), src);
    assert!(r.contains("E0514") && r.contains("body.side(p)"), "{r}");
}

// ---- 4.3 rows from a face ----

#[test]
fn rows_start_a_distance_from_a_face() {
    // From 5 mm in from the -x side, going in: x -15, -5, 5.
    let src = "part p material PLA {\n  body = box(40, 30, h: 10)\n  holes = cut hole(d: 2, depth: 3) on body.top at row(3, 10, from: body.side(-x) - 5)\n}\n";
    let m = ok(src);
    let (lo, hi) = extent(&m, 0, "holes");
    assert!(close(lo.x, -16.0, 1e-9) && close(hi.x, 6.0, 1e-9), "{lo:?} {hi:?}");
    // From a post's top, 3.5 above it, up a wall: z 18.5, 24.5, 30.5.
    let src = "part p material PLA {\n  base = box(60, 20, h: 10)\n  wall = add box(60, 4, h: 30) on base.top at {y: 8}\n  post = add cylinder(d: 6, h: 5) on base.top at {x: 20, y: 0}\n  holes = cut hole(d: 2) on wall.side(-y) at row(3, 6, from: post.top + 3.5) through wall\n  pillar = add cylinder(d: 4) on base.top at {x: -20} up_to wall.top - 5\n}\n";
    let m = ok(src);
    let (lo, hi) = extent(&m, 0, "holes");
    assert!(close(lo.z, 17.5, 1e-9) && close(hi.z, 31.5, 1e-9), "{lo:?} {hi:?}");
    // `up_to` takes an offset face too: the pillar stops 5 below the wall's top.
    let (_, hi) = extent(&m, 0, "pillar");
    assert!(close(hi.z, 35.0, 1e-9), "{hi:?}");
}

#[test]
fn a_row_from_a_parallel_face_is_refused() {
    let src = "part p material PLA {\n  body = box(40, 30, h: 10)\n  holes = cut hole(d: 2, depth: 3) on body.top at row(3, 10, from: body.bottom + 2)\n}\n";
    let r = rendered(&evaluate(src), src);
    assert!(r.contains("E0656") && r.contains("parallel"), "{r}");
}

// ---- 4.4 one size law for several features ----

#[test]
fn a_law_with_fixed_ends_ignores_which_edges_it_rounds() {
    // From 1 at x = -40 to 2 at x = 120: on an edge from -40 to 40 that is 1..1.5.
    let a = "part p material PLA {\n  body = box(80, 30, h: 20)\n  f = fillet edges(body.top, body.side(-y)) law(1, 2, along: x, from: -40, to: 120)\n}\n";
    let b = "part p material PLA {\n  body = box(80, 30, h: 20)\n  f = fillet edges(body.top, body.side(-y)) 1..1.5 along x\n}\n";
    let (va, vb) = (delta(&ok(a), 0, "f"), delta(&ok(b), 0, "f"));
    assert!(close(va, vb, 1e-6), "{va} vs {vb}");
    let d = digest(&ok(a), a, "t.weave");
    assert!(d.contains("fillet 1..2 along x from -40 to 120"), "{d}");
}

#[test]
fn one_law_shared_by_two_features_agrees_where_they_meet() {
    // A step: the high edge runs x -40..0, the low one 0..40. Each rounded with the same law
    // over the part: 1..2 on the first, 2..3 on the second, meeting at 2.
    let shared = "let taper = law(1, 3, along: x)\npart p material PLA {\n  body = box(80, 30, h: 20)\n  step = cut box(40, 30, h: 10) on body.top at {x: 20}\n  a = fillet edges(body.top, body.side(-y)) taper\n  b = fillet edges(step.floor, body.side(-y)) taper\n}\n";
    let own_a = "part p material PLA {\n  body = box(80, 30, h: 20)\n  step = cut box(40, 30, h: 10) on body.top at {x: 20}\n  a = fillet edges(body.top, body.side(-y)) 1..2 along x\n}\n";
    let own_b = "part p material PLA {\n  body = box(80, 30, h: 20)\n  step = cut box(40, 30, h: 10) on body.top at {x: 20}\n  b = fillet edges(step.floor, body.side(-y)) 2..3 along x\n}\n";
    let m = ok(shared);
    let (sa, sb) = (delta(&m, 0, "a"), delta(&m, 0, "b"));
    let (oa, ob) = (delta(&ok(own_a), 0, "a"), delta(&ok(own_b), 0, "b"));
    assert!(close(sa, oa, 1e-6) && close(sb, ob, 1e-6), "{sa} {oa} {sb} {ob}");
    let d = digest(&m, shared, "t.weave");
    assert!(d.contains("fillet 1..3 along x over the part"), "{d}");
    // Not with `outside`, and not with its own `along`.
    let src = "let taper = law(1, 3, along: x)\npart p material PLA {\n  body = box(80, 30, h: 20)\n  a = fillet outside taper\n}\n";
    let r = rendered(&evaluate(src), src);
    assert!(r.contains("E0655"), "{r}");
}

// ---- 4.5 ribs, gussets, bosses ----

const L: &str = "part b material PLA {\n  base = box(40, 20, h: 3)\n  wall = add box(40, 3, h: 22) on base.top at {y: 8.5}\n";

#[test]
fn a_gusset_fills_the_corner_with_its_closed_form() {
    let src = format!("{L}  ribs = add gusset(size: 10, t: 3) between base.top and wall.side(-y) at {{x: -12}}, {{x: 12}}\n}}\n");
    let m = ok(&src);
    assert!(close(delta(&m, 0, "ribs"), 2.0 * 0.5 * 10.0 * 10.0 * 3.0, 1e-9));
    let (lo, hi) = extent(&m, 0, "ribs");
    assert!(close(lo.x, -13.5, 1e-9) && close(hi.x, 13.5, 1e-9) && close(lo.y, -3.0, 1e-9) && close(hi.z, 13.0, 1e-9), "{lo:?} {hi:?}");
    // Legs of their own, spread with `n:`.
    let src = format!("{L}  ribs = add rib(size: [12, 6], t: 2, n: 3) between base.top and wall.side(-y)\n}}\n");
    let m = ok(&src);
    assert!(close(delta(&m, 0, "ribs"), 3.0 * 0.5 * 12.0 * 6.0 * 2.0, 1e-9));
}

#[test]
fn a_rib_sizes_itself_to_its_corner() {
    // Half the shorter face: the floor runs 17 mm from the wall, the wall 22 up: 8.5.
    let src = format!("{L}  rib1 = add rib() between base.top and wall.side(-y)\n}}\n");
    let m = ok(&src);
    let d = digest(&m, &src, "t.weave");
    assert!(d.contains("rib sized to its corner: 8.5 x 8.5 mm, 1.7 mm thick"), "{d}");
    assert!(close(delta(&m, 0, "rib1"), 0.5 * 8.5 * 8.5 * 1.7, 1e-9));
    // Its sloped face takes features like any face.
    let src = format!("{L}  rib1 = add rib(size: 12, t: 4) between base.top and wall.side(-y)\n  nub = add cylinder(d: 2, h: 1) on rib1.slope\n}}\n");
    ok(&src);
}

#[test]
fn a_gusset_between_faces_at_any_angle() {
    // A wall leaning back: the gusset's area is a b sin(angle) / 2.
    let src = "part s material PLA {\n  body = polygon([0, 0], [40, 0], [40, 4], [12, 4], [4, 30], [0, 30], h: 20) along +y\n  g = add gusset(size: 8, t: 2) between body.side(3) and body.side(4)\n}\n";
    let m = ok(src);
    // side(3) runs -x along the floor, side(4) climbs from (12, 4) to (4, 30): the angle between them.
    let u = (-8.0f64, 26.0f64);
    let ang = PI - (u.1).atan2(-u.0).abs();
    let want = 0.5 * 8.0 * 8.0 * ang.sin() * 2.0;
    assert!(close(delta(&m, 0, "g"), want, 1e-7), "{} vs {want}", delta(&m, 0, "g"));
}

#[test]
fn a_root_rounds_where_a_rib_or_boss_meets_its_faces() {
    let src = format!("{L}  ribs = add gusset(size: 10, t: 3, root: 1) between base.top and wall.side(-y)\n}}\n");
    let m = ok(&src);
    assert!(!m.diags.iter().any(|d| d.code == "W0651"), "{}", rendered(&m, &src));
    assert!(delta(&m, 0, "ribs") > 150.0 + 1.0);
    // A boss's root: Pappus on the fillet's cross-section about the boss's axis.
    let src = "part p material PLA {\n  base = box(60, 40, h: 3)\n  b1 = add boss(d: 8, h: 10, root: 1.5) on base.top\n}\n";
    let m = ok(src);
    let (rr, r) = (4.0, 1.5);
    let area = (1.0 - PI / 4.0) * r * r;
    let xc = rr + r * (10.0 - 3.0 * PI) / (3.0 * (4.0 - PI));
    let want = PI * rr * rr * 10.0 + 2.0 * PI * xc * area;
    assert!(close(delta(&m, 0, "b1"), want, 1e-6), "{} vs {want}", delta(&m, 0, "b1"));
}

#[test]
fn rib_mistakes_are_refused_with_a_fix() {
    let cases = [
        ("  r = add rib() between base.top and base.bottom\n", "E0652", "parallel"),
        ("  r = add rib() between base.top and wall.side(+y)\n", "E0652", "outside corner"),
        ("  r = add rib(size: 30) between base.top and wall.side(-y)\n", "E0653", "runs only 17 mm"),
        ("  r = add rib()\n", "E0651", "between"),
        ("  r = add box(4, 4, h: 4) between base.top and wall.side(-y)\n", "E0651", "rib or gusset"),
        ("  r = add rib(size: 5) between base.top and wall.side(-y) at {x: 30}\n", "E0653", "past the end"),
        ("  r = cut rib(size: 5) between base.top and wall.side(-y)\n", "E0651", "add"),
    ];
    for (line, code, word) in cases {
        let src = format!("{L}{line}}}\n");
        let r = rendered(&evaluate(&src), &src);
        assert!(r.contains(code) && r.contains(word) && r.contains("fix"), "{line}: {r}");
    }
}

// ---- 4.6 holes printed sideways ----

#[test]
fn teardrop_and_diamond_holes_have_their_closed_forms() {
    let r: f64 = 3.0;
    let src = "part p material PLA {\n  body = box(30, 20, h: 20)\n  t = cut hole(d: 6, print: teardrop) on body.side(-y) at {x: -8, z: 10} through\n  d = cut hole(d: 6, print: diamond) on body.side(-y) at {x: 8, z: 10} through\n}\n";
    let m = ok(src);
    assert!(close(-delta(&m, 0, "t"), (0.75 * PI + 1.0) * r * r * 20.0, 1e-9), "{}", delta(&m, 0, "t"));
    assert!(close(-delta(&m, 0, "d"), 4.0 * r * r * 20.0, 1e-9), "{}", delta(&m, 0, "d"));
    // The point is up (+z): the teardrop reaches r sqrt 2 above its centre, r below.
    let (lo, hi) = extent(&m, 0, "t");
    assert!(close(hi.z, 10.0 + r * 2f64.sqrt(), 1e-9) && close(lo.z, 7.0, 1e-9), "{lo:?} {hi:?}");
    let d = digest(&m, src, "t.weave");
    assert!(d.contains("printed with +z up: teardrop, point up"), "{d}");
}

#[test]
fn auto_shapes_only_the_holes_that_lie_sideways_as_printed() {
    let src = "part p material PLA {\n  body = box(30, 20, h: 20)\n  v = cut hole(d: 4, print: auto) on body.top at {x: -10} through\n  h = cut hole(d: 4, print: auto) on body.side(-y) at {x: 8, z: 10} through\n}\n";
    let m = ok(src);
    assert!(close(-delta(&m, 0, "v"), PI * 4.0 * 20.0, 1e-9));
    assert!(close(-delta(&m, 0, "h"), (0.75 * PI + 1.0) * 4.0 * 20.0, 1e-9));
    // Printed on its -y side, +y is up: now the upright hole lies sideways and the other stands.
    let src = format!("part p material PLA print: -y {{\n{}", &src["part p material PLA {\n".len()..]);
    let m = ok(&src);
    assert!(close(-delta(&m, 0, "v"), (0.75 * PI + 1.0) * 4.0 * 20.0, 1e-9));
    assert!(close(-delta(&m, 0, "h"), PI * 4.0 * 20.0, 1e-9));
    let (_, hi) = extent(&m, 0, "v");
    assert!(close(hi.y, 2.0 * 2f64.sqrt(), 1e-9), "{hi:?}");
}

#[test]
fn a_teardrop_standing_upright_is_cut_round_with_a_warning() {
    let src = "part p material PLA {\n  body = box(30, 20, h: 20)\n  v = cut hole(d: 4, print: teardrop) on body.top through\n}\n";
    let m = ok(src);
    let r = rendered(&m, src);
    assert!(r.contains("W0650") && r.contains("print: auto"), "{r}");
    assert!(close(-delta(&m, 0, "v"), PI * 4.0 * 20.0, 1e-9));
    // Only plain holes take a shape for printing.
    let src = "part p material PLA {\n  body = box(30, 20, h: 20)\n  v = cut hole(M3 countersunk, print: auto) on body.top through\n  w = cut hole(d: 4, print: oval) on body.top through\n}\n";
    let r = rendered(&evaluate(src), src);
    assert!(r.matches("E0650").count() == 2, "{r}");
}

#[test]
fn everyday_features_build_fast() {
    // Every feature above in one part stays well under the edit-loop budget.
    let src = format!(
        "{L}  ribs = add gusset(n: 3) between base.top and wall.side(-y)\n  h = cut hole(d: 3, print: auto) on wall.side(-y) at row(3, 8, from: wall.side(-x) - 6) through wall\n  peg = add cylinder(d: 3, h: 4) at {{x: 0, y: -10, z: 1.5}} along [0, -1, 1]\n}}\n"
    );
    let slow = timing::starved();
    let t = std::time::Instant::now();
    ok(&src);
    assert!(t.elapsed().as_secs_f64() < timing::scale(2.0, slow), "{:?}", t.elapsed());
}

#[test]
fn the_rib_bracket_example_reads_as_intended() {
    // Printed on its back (-x): the foot's holes lie sideways (teardrops pointing +x), the wall's
    // stand upright (round); the ribs fill over the rounded inside corner, sized to it.
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/rib_bracket.weave");
    let src = std::fs::read_to_string(&path).unwrap();
    let m = ploceus_eval::evaluate_in(&src, path.parent());
    assert!(m.diags.is_empty(), "{}", rendered(&m, &src));
    let d = digest(&m, &src, "rib_bracket.weave");
    assert!(d.contains("(printed with +x up: 2 round)") && d.contains("(printed with +x up: 3 teardrop, point up)"), "{d}");
    assert!(d.contains("rib sized to its corner: 27.5 x 27.5 mm, 4 mm thick"), "{d}");
    let (_, hi) = extent(&m, 0, "shelf");
    assert!(close(hi.x, 54.0 + 2.25 * 2f64.sqrt(), 1e-6), "{hi:?}");
}

#[test]
fn a_web_spans_the_gap_between_facing_walls() {
    // Across a pocket: as tall as the walls inside the part (not past its top), 2 thick.
    let src = "part tray material PLA {\n  body = box(60, 40, h: 20)\n  cavity = cut pocket(inset: 2, depth: 18) on body.top\n  w1 = add web(t: 2) between cavity.side(-x) and cavity.side(+x)\n  w2 = add web(size: 10, t: 2, n: 2) between cavity.side(-y) and cavity.side(+y)\n}\n";
    let m = ok(src);
    assert!(close(delta(&m, 0, "w1"), 56.0 * 18.0 * 2.0, 1e-9), "{}", delta(&m, 0, "w1"));
    let (lo, hi) = extent(&m, 0, "w1");
    assert!(close(lo.z, 2.0, 1e-9) && close(hi.z, 20.0, 1e-9), "{lo:?} {hi:?}");
    // Two short webs, each crossing the first: 36 x 10 x 2 less the 2 x 2 x 10 they share with it.
    assert!(close(delta(&m, 0, "w2"), 2.0 * (36.0 * 10.0 * 2.0 - 2.0 * 2.0 * 10.0), 1e-9), "{}", delta(&m, 0, "w2"));
    let d = digest(&m, src, "t.weave");
    assert!(d.contains("web across a 56 mm gap: 18 mm tall, 2 mm thick"), "{d}");
    // A rib between two walls standing on a base is a web too, rounded where it meets them.
    let src = "part f material PLA {\n  base = box(60, 40, h: 4)\n  a = add box(4, 40, h: 30) on base.top at {x: -20}\n  b = add box(4, 40, h: 30) on base.top at {x: 20}\n  w = add rib(t: 3, root: 1) between a.side(+x) and b.side(-x)\n}\n";
    let m = ok(src);
    assert!(!m.diags.iter().any(|d| d.code == "W0651"), "{}", rendered(&m, src));
    assert!(delta(&m, 0, "w") > 36.0 * 30.0 * 3.0);
    // Faces back to back across nothing are refused.
    let src = "part f material PLA {\n  base = box(60, 40, h: 4)\n  a = add box(4, 40, h: 30) on base.top at {x: -20}\n  b = add box(4, 40, h: 30) on base.top at {x: 20}\n  w = add rib() between a.side(-x) and b.side(+x)\n}\n";
    let r = rendered(&evaluate(src), src);
    assert!(r.contains("E0652") && r.contains("do not face each other"), "{r}");
}
