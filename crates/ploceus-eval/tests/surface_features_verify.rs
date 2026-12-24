//! Cases found by checking diamond knurls, text on free-form faces and drafted ribs against
//! designs an agent writes: each was refused, misreported or built far from what was asked.

use ploceus_eval::{Model, digest, evaluate};
use std::f64::consts::PI;

fn part<'a>(m: &'a Model, name: &str) -> &'a ploceus_eval::PartModel {
    m.parts.iter().find(|p| p.name == name).expect("part")
}
fn summary<'a>(m: &'a Model, p: &str, f: &str) -> &'a str {
    &part(m, p).features.iter().find(|x| x.name == f).expect("feature").summary
}
fn volume(m: &Model, name: &str) -> f64 {
    ploceus_kernel::mass_props(part(m, name).body.as_ref().expect("body")).volume
}
/// Built with no errors, every solid valid and clean.
fn built(src: &str) -> Model {
    let m = evaluate(src);
    assert_eq!(m.errors(), 0, "{}", digest(&m, src, "t.weave"));
    for p in &m.parts {
        let r = ploceus_kernel::validate(p.body.as_ref().expect("body"));
        assert!(r.is_clean(), "{}: {:?}", p.name, r.problems);
    }
    m
}
/// The number in `… <word> <number> deg` of a digest line.
fn degrees_after(line: &str, word: &str) -> f64 {
    let rest = &line[line.find(word).unwrap_or_else(|| panic!("{word} in {line}")) + word.len()..];
    rest.trim_start().split(' ').next().unwrap().parse().unwrap_or_else(|_| panic!("{line}"))
}

#[test]
fn a_fine_diamond_knurl_on_a_small_knob_builds() {
    // 0.6 deep grooves 1.6 apart leave a 0.4 mm ridge: fine, but a real knurl. It was refused
    // ("no ridge between them") because the tool's clearance over the face was reckoned for a
    // groove 0.5 mm wider than it is.
    let src = "part p material PLA {\n  body = cylinder(d: 10, h: 5)\n  k = cut knurl(pitch: 1.6, depth: 0.6, angle: 30 deg) on body.side\n}\n";
    let m = built(src);
    let removed = PI * 25.0 * 5.0 - volume(&m, "p");
    // Two hands of grooves, each about depth^2 per mm along it: between one hand and two.
    let s = summary(&m, "p", "k");
    let n: f64 = s.split(" each way").next().unwrap().rsplit(' ').next().unwrap().parse().unwrap();
    let one = n * 5.0 / 30f64.to_radians().cos() * 0.36;
    assert!(removed > 0.6 * one && removed < 2.0 * one, "{removed} against {one}: {s}");
}

#[test]
fn a_short_knurled_face_keeps_near_the_angle_asked() {
    // A 5 mm tall face: one crossing step more or less moved 30 degrees to 21.4; one groove
    // fewer each way keeps it within a few degrees.
    let src = "part p material PLA {\n  body = cylinder(d: 10, h: 5)\n  k = cut knurl(pitch: 1.7, depth: 0.6, angle: 30 deg) on body.side\n}\n";
    let m = built(src);
    let s = summary(&m, "p", "k");
    let a = degrees_after(s, "diamond at");
    assert!((a - 30.0).abs() < 3.0, "{s}");
}

#[test]
fn a_knurled_cone_reports_the_angle_it_has() {
    // A steep, short cone: the angle at the middle of the face is what the line says, between
    // the two it runs from and to.
    let src = "part knob material PLA {\n  body = revolve(polygon([0, 0], [14, 0], [14, 12], [10, 16], [0, 16]))\n  k = cut knurl(pitch: 2, depth: 0.5, angle: 30 deg) on body.side(3)\n}\n";
    let m = built(src);
    let s = summary(&m, "knob", "k");
    let mid = degrees_after(s, "diamond at");
    let ends: Vec<f64> = {
        let r = &s[s.find("the angle ").unwrap() + 10..];
        let mut w = r.split(' ');
        let a: f64 = w.next().unwrap().parse().unwrap();
        w.next();
        let b: f64 = w.next().unwrap().parse().unwrap();
        vec![a, b]
    };
    let (lo, hi) = (ends[0].min(ends[1]), ends[0].max(ends[1]));
    assert!(mid >= lo - 0.1 && mid <= hi + 0.1, "{s}");
    if (mid - 30.0).abs() > 0.05 {
        assert!(s.contains("(from 30 deg"), "{s}");
    }
}

#[test]
fn text_goes_round_a_narrow_revolved_neck() {
    // 'WATER' 8 mm high is about 33 mm long: round a bottle neck about 14 mm in radius that is
    // 135 degrees. A spline revolve's side is a surface of revolution, so it is rolled round
    // the axis as on a cylinder (it was refused: projected, it could not follow the face).
    let src = "part bottle material PLA {\n  body = revolve(polygon([0, 0], [20, 0], [20, 50], spline([14, 60], [8, 70]), [8, 80], [0, 80]))\n  label = add text(\"WATER\", size: 8, h: 0.8) on body.side(3) at {angle: 90, z: 62}\n}\n";
    let m = built(src);
    let line = summary(&m, "bottle", "label");
    assert!(line.contains("wrapped round the revolved free-form face"), "{line}");
    let fs = &part(&m, "bottle").features;
    let added = fs[1].volume.unwrap() - fs[0].volume.unwrap();
    // The same letters embossed on a flat face, against them rolled round: the letters' length
    // round the face is kept, their height kept along the face, the top grows by h/2r.
    let flat = built("part p material PLA {\n  body = box(80, 80, h: 10)\n  label = add text(\"WATER\", size: 8, h: 0.8) on body.top\n}\n");
    let ff = &part(&flat, "p").features;
    let flat_added = ff[1].volume.unwrap() - ff[0].volume.unwrap();
    assert!((added - flat_added).abs() < 0.12 * flat_added, "{added} against {flat_added} flat");
    // It reaches round past a quarter turn either side of where it was put (+y).
    let (lo, hi) = part(&m, "bottle").body.as_ref().unwrap().bounds().unwrap();
    assert!(lo.x < -14.0 && hi.x > 14.0, "{lo:?} {hi:?}");
}

#[test]
fn too_big_for_the_face_says_a_size_that_builds() {
    // The fix line's size was worked out from the face's bend alone and did not build (the
    // text folded); now it is the largest of a few smaller sizes that does.
    let src = "part bottle material PLA {\n  body = revolve(polygon([0, 0], [20, 0], [20, 40], spline([18, 52], [10, 58]), [10, 80], [0, 80]))\n  label = add text(\"OIL\", size: 16, h: 0.6) on body.side(3) at {angle: 0, z: 52}\n}\n";
    let m = evaluate(src);
    let d = m.diags.iter().find(|d| d.code == "E0663").unwrap_or_else(|| panic!("{}", digest(&m, src, "t.weave")));
    let fix = d.fix.clone().expect("a fix");
    let size = fix.split("`size: ").nth(1).and_then(|r| r.split('`').next()).unwrap_or_else(|| panic!("{fix}"));
    let fixed = src.replace("size: 16", &format!("size: {size}"));
    built(&fixed);
}

#[test]
fn a_mirrored_drafted_rib_still_says_its_draft() {
    let src = "part b material PLA {\n  base = box(60, 40, h: 4)\n  wall = add box(60, 4, h: 30) on base.top at {y: 18}\n  r = add rib(size: 18, t: 3) between base.top and wall.side(-y) at {x: 20} draft 1.5 mirror x\n}\n";
    let m = built(src);
    let s = summary(&m, "b", "r");
    assert!(s.contains("mirrored") && s.contains("draft 1.5°: 3 mm at the floor"), "{s}");
    // Both copies drafted: twice the closed form.
    let fs = &part(&m, "b").features;
    let want = 2.0 * 18.0 * 18.0 / 2.0 * (3.0 - 2.0 * 1.5f64.to_radians().tan() * 18.0 / 3.0);
    let got = fs[2].volume.unwrap() - fs[1].volume.unwrap();
    assert!((got - want).abs() < 1e-6 * want, "{got} against {want}");
}

#[test]
fn a_diamond_knurl_inside_a_bore_cuts_grooves_into_the_wall() {
    // Inside a bore the way out of the face is toward the axis: the grooves' roots go into the
    // wall and their open tops stand in the hole (they stood the other way round, cutting a
    // wedge as wide as the tops into the wall: about three and a half hands' worth).
    let src = "part sleeve material PLA {\n  body = cylinder(d: 40, h: 15)\n  bore = cut hole(d: 24) on body.top through\n  k = cut knurl(pitch: 2, depth: 0.5, angle: 30 deg) on bore.bore\n}\n";
    let m = built(src);
    let s = summary(&m, "sleeve", "k");
    let n: f64 = s.split(" each way").next().unwrap().rsplit(' ').next().unwrap().parse().unwrap();
    let a = degrees_after(s, "diamond at").to_radians();
    let fs = &part(&m, "sleeve").features;
    let removed = fs[1].volume.unwrap() - fs[2].volume.unwrap();
    let one = n * 15.0 / a.cos() * 0.25;
    assert!(removed > 0.9 * one && removed < 2.0 * one, "{removed} against one hand {one}: {s}");
    // The grooves reach the depth into the wall, no further.
    let (lo, hi) = part(&m, "sleeve").body.as_ref().unwrap().bounds().unwrap();
    assert!((hi.x - 20.0).abs() < 1e-6 && (lo.x + 20.0).abs() < 1e-6);
    let b = part(&m, "sleeve").body.as_ref().unwrap();
    let deepest = b.vertices.iter().map(|v| (v.point.x * v.point.x + v.point.y * v.point.y).sqrt()).filter(|r| *r < 19.0).fold(0.0, f64::max);
    assert!(deepest > 12.45 && deepest < 12.53, "{deepest}");
}
