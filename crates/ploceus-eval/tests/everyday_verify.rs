//! Everyday features, checked against designs an agent would plausibly write that the first
//! round of tests did not cover: sketches whose point names cannot name a face, a size law
//! over a part that grows between its uses, radial copies cut through from the middle, and
//! the wording of refusals on round faces.

use ploceus_eval::{Model, digest, evaluate};
use std::f64::consts::PI;

fn rendered(m: &Model, src: &str) -> String {
    m.diags.iter().map(|d| d.render(src, "t.weave")).collect()
}

fn ok(src: &str) -> Model {
    let m = evaluate(src);
    assert_eq!(m.errors(), 0, "{}", rendered(&m, src));
    m
}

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

#[test]
fn a_sketch_with_points_named_like_sizes_still_builds() {
    // `r` and `h` cannot name a face (they are sizes); the sketch must still make its polygon,
    // and its other points still name their sides.
    let src = "sketch s {\n  o = point(0, 0, fixed)\n  r = point(20, 0)\n  h = point(20, 10)\n  top = point(0, 10)\n  horizontal(o, r)\n  length(o, r, 20)\n  vertical(r, h)\n  length(r, h, 10)\n  horizontal(h, top)\n  vertical(top, o)\n  outline(o, r, h, top)\n}\npart p material PLA {\n  body = polygon(s, h: 10)\n  n = cut hole(d: 3, depth: 2) on body.side(top) at {x: 10, z: 5}\n  m = cut hole(d: 3, depth: 2) on body.side(3) at {x: 10, z: 5}\n}\n";
    let m = ok(src);
    assert!(close(m.parts[0].features[0].volume.unwrap(), 2000.0, 1e-9));
    // side(top) is the side from (0, 10) to (0, 0): x = 0; side(3) runs along y = 10.
    let (lo, hi) = extent(&m, 0, "n");
    assert!(close(lo.x, 0.0, 1e-9) && close(hi.x, 2.0, 1e-9), "{lo:?} {hi:?}");
    let (_, hi) = extent(&m, 0, "m");
    assert!(close(hi.y, 10.0, 1e-9), "{hi:?}");
}

#[test]
fn a_named_round_is_the_numbered_round() {
    let named = "part l material PLA {\n  body = polygon([0, 0], [40, 0], out: [40, 8, 3], [5, 8], [5, 30], [0, 30], h: 20)\n  c = cut hole(d: 2, depth: 1) on body.round(out) at {z: 10}\n}\n";
    let numbered = named.replace("out: ", "").replace("round(out)", "round(3)");
    let (a, b) = (ok(named), ok(&numbered));
    assert!(close(delta(&a, 0, "c"), delta(&b, 0, "c"), 1e-12) && delta(&a, 0, "c") < -1.0);
    assert_eq!(format!("{:?}", extent(&a, 0, "c")), format!("{:?}", extent(&b, 0, "c")));
}

#[test]
fn a_law_over_the_part_keeps_its_span_when_the_part_grows() {
    // `ext` makes the part longer in x between the two fillets. The law still runs over the
    // first shape (x -40..40), so `b` is the same as with those ends written out, and the
    // digest says where it ran.
    let shared = "let taper = law(1, 3, along: x)\npart p material PLA {\n  body = box(80, 30, h: 20)\n  a = fillet edges(body.top, body.side(-y)) taper\n  ext = add box(40, 30, h: 10) on body.side(+x)\n  b = fillet edges(body.top, body.side(+y)) taper\n}\n";
    let fixed = shared.replace("law(1, 3, along: x)", "law(1, 3, along: x, from: -40, to: 40)");
    let (ms, mf) = (ok(shared), ok(&fixed));
    assert!(close(delta(&ms, 0, "a"), delta(&ms, 0, "b"), 1e-6), "{} {}", delta(&ms, 0, "a"), delta(&ms, 0, "b"));
    assert!(close(delta(&ms, 0, "b"), delta(&mf, 0, "b"), 1e-6));
    let d = digest(&ms, shared, "t.weave");
    assert!(d.contains("fillet 1..3 along x over the part's first shape, from -40 to 40"), "{d}");
}

#[test]
fn radial_holes_cut_through_run_from_the_middle_out() {
    // Eight radial holes through a tube's wall at mid-height: each removes a d3 cylinder the
    // wall's thickness long (a chord-ended cylinder: within a percent of pi r^2 t), and none is
    // reported as cutting nothing although opposite ones share a line.
    let src = "part ring material PLA {\n  t = tube(od: 40, id: 30, h: 10)\n  pins = cut hole(d: 3) at circle(8, d: 35, centre: {z: 5}) along outward through\n}\n";
    let m = ok(src);
    assert!(m.diags.iter().all(|d| d.code != "W0514" && d.code != "W0515"), "{}", rendered(&m, src));
    let want = 8.0 * PI * 1.5 * 1.5 * 5.0;
    assert!(close(-delta(&m, 0, "pins"), want, 0.01), "{} vs {want}", -delta(&m, 0, "pins"));
    let (lo, hi) = extent(&m, 0, "pins");
    assert!(close(lo.z, 3.5, 1e-9) && close(hi.z, 6.5, 1e-9), "{lo:?} {hi:?}");
    // Inward, round a centre off the origin: the same holes.
    let src = "part ring material PLA {\n  t = tube(od: 40, id: 30, h: 10) at {x: 60}\n  pins = cut hole(d: 3) at circle(8, d: 35, centre: {x: 60, z: 5}) along inward through\n}\n";
    let m = ok(src);
    assert!(m.diags.iter().all(|d| d.code != "W0514"), "{}", rendered(&m, src));
    assert!(close(-delta(&m, 0, "pins"), want, 0.01), "{}", -delta(&m, 0, "pins"));
}

#[test]
fn round_faces_are_refused_in_words_about_the_clause_used() {
    let cases = [
        ("part p material PLA {\n  body = cylinder(d: 20, h: 10)\n  pin = add cylinder(d: 2, h: 5) at {x: 10, y: 0, z: 5} along body.side\n}\n", "`along` a face needs a flat face", "along outward"),
        ("part p material PLA {\n  body = cylinder(d: 40, h: 10)\n  h = cut hole(d: 3, depth: 3) on body.top at row(3, 8, from: body.side + 2)\n}\n", "a row's `from:` needs a flat face", "flat face"),
        ("part p material PLA {\n  plate = box(50, 50, h: 4)\n  post = add cylinder(d: 10, h: 20) on plate.top\n  g = add rib() between plate.top and post.side\n}\n", "`between` needs a flat face", "boss("),
    ];
    for (src, msg, fix) in cases {
        let r = rendered(&evaluate(src), src);
        assert!(r.contains("E0516") && r.contains(msg) && r.contains(fix) && !r.contains("`up_to`"), "{r}");
    }
}

#[test]
fn spin_outward_on_one_copy_says_so() {
    let src = "part ring material PLA {\n  t = tube(od: 40, id: 30, h: 10)\n  one = add box(4, 2, h: 3) on t.top at {x: 17.5, y: 0} spin outward\n}\n";
    let r = rendered(&evaluate(src), src);
    assert!(r.contains("E0654") && r.contains("only one copy") && r.contains("idea: place copies round a centre"), "{r}");
}

#[test]
fn a_gusset_given_its_size_reports_only_what_was_worked_out() {
    let src = "part b material PLA {\n  base = box(40, 20, h: 3)\n  wall = add box(40, 3, h: 22) on base.top at {y: 8.5}\n  g = add gusset(size: 8) between wall.side(-y) and base.top\n}\n";
    let m = ok(src);
    let d = digest(&m, src, "t.weave");
    assert!(d.contains("gusset 8x8") && d.contains("(gusset 1.6 mm thick, worked out from its size)") && !d.contains("sized to its corner"), "{d}");
    // Written wall first, floor second: the same corner, the same triangle.
    assert!(close(delta(&m, 0, "g"), 0.5 * 8.0 * 8.0 * 1.6, 1e-9), "{}", delta(&m, 0, "g"));
}

#[test]
fn a_circle_round_a_given_centre() {
    let src = "part p material PLA {\n  body = box(60, 60, h: 10)\n  h = cut hole(d: 2, depth: 2) on body.top at circle(4, d: 20, centre: {x: 10, y: 5})\n}\n";
    let m = ok(src);
    let (lo, hi) = extent(&m, 0, "h");
    assert!(close(lo.x, -1.0, 1e-9) && close(hi.x, 21.0, 1e-9) && close(lo.y, -6.0, 1e-9) && close(hi.y, 16.0, 1e-9), "{lo:?} {hi:?}");
    let src = "part p material PLA {\n  body = box(60, 60, h: 10)\n  h = cut hole(d: 2, depth: 2) on body.top at circle(4, d: 20, centre: 5)\n}\n";
    let r = rendered(&evaluate(src), src);
    assert!(r.contains("E0323") && r.contains("centre"), "{r}");
}
