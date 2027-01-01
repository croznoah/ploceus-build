//! Shells whose walls are not all one thickness: `shell body.top 2 with body.bottom: 5`
//! (a heavier floor), against closed forms; and the refusals.

use ploceus_eval::{Model, evaluate};
use std::f64::consts::PI;

fn rendered(m: &Model, src: &str) -> String {
    m.diags.iter().map(|d| d.render(src, "t.weave")).collect()
}
fn volume(src: &str) -> f64 {
    let m = evaluate(src);
    assert_eq!(m.errors(), 0, "{}", rendered(&m, src));
    let b = m.parts[0].body.as_ref().expect("body");
    assert!(ploceus_kernel::check(b).problems.is_empty(), "{:?}", ploceus_kernel::check(b).problems);
    ploceus_kernel::mass_props(b).volume
}
fn close(a: f64, b: f64) {
    assert!((a - b).abs() <= 1e-9 * b.abs().max(1.0), "{a} != {b}");
}
fn fails_with(src: &str, code: &str, want: &str) {
    let m = evaluate(src);
    let r = rendered(&m, src);
    assert!(m.errors() > 0 && r.contains(code) && r.contains(want), "wanted {code} {want:?}:\n{r}");
}

#[test]
fn walls_of_their_own() {
    // A box: each side its own wall.
    let v = volume("part p material PLA {\n  body = box(40, 30, h: 20)\n  w = shell body.top 2 with body.side(+x): 4, body.side(-x): 1, body.bottom: 3\n}\n");
    close(v, 40.0 * 30.0 * 20.0 - (40.0 - 5.0) * (30.0 - 4.0) * (20.0 - 3.0));
    // Rounded corners follow, the floor heavier: the inside is a rounded rect (r - 2) 30 deep.
    let v = volume("part p material PLA {\n  body = rounded_box(80, 60, h: 35, r: 6)\n  w = shell body.top 2 with body.bottom: 5\n}\n");
    let outer = 80.0 * 60.0 - (4.0 - PI) * 36.0;
    let inner = 76.0 * 56.0 - (4.0 - PI) * 16.0;
    close(v, outer * 35.0 - inner * 30.0);
    // A cup: thin side, thick base.
    let v = volume("part p material PLA {\n  body = cylinder(d: 50, h: 60)\n  w = shell body.top 1.5 with body.bottom: 6\n}\n");
    close(v, PI * 625.0 * 60.0 - PI * 23.5f64.powi(2) * 54.0);
    // Several faces of one feature by name, and a closed hollow with a thick floor.
    let v = volume("part p material PLA {\n  body = box(40, 30, h: 20)\n  w = shell 2 with body.bottom: 4\n}\n");
    close(v, 40.0 * 30.0 * 20.0 - 36.0 * 26.0 * 14.0);
    // Thinner than the rest too.
    let v = volume("part p material PLA {\n  body = box(40, 30, h: 20)\n  w = shell body.top 3 with body.side(+y): 1\n}\n");
    close(v, 40.0 * 30.0 * 20.0 - 34.0 * 26.0 * 17.0);
}

#[test]
fn the_digest_says_which_walls() {
    let src = "part p material PLA {\n  body = box(40, 30, h: 20)\n  w = shell body.top 2 with body.bottom: 5\n}\n";
    let m = evaluate(src);
    let f = &m.parts[0].features[1];
    assert!(f.summary.contains("shell 2 open body.top (body.bottom 5 thick)"), "{}", f.summary);
}

#[test]
fn walls_that_cannot_be() {
    fails_with("part p material PLA {\n  body = box(40, 30, h: 20)\n  w = shell body.top 2 with body.top: 4\n}\n", "E0550", "opened by this shell");
    fails_with("part p material PLA {\n  body = box(40, 30, h: 20)\n  w = shell body.top 2 with body.bottom: 0\n}\n", "E0550", "more than 0");
    fails_with("part p material PLA {\n  body = box(40, 30, h: 20)\n  w = shell body.top 2 with body.botom: 3\n}\n", "E0514", "bottom");
    fails_with("part p material PLA {\n  body = box(40, 30, h: 20)\n  w = shell body.top 2 with body.bottom 3\n}\n", "E01", "with body.bottom: 4");
}

/// A fillet whose radius runs from 2 to 5 along one straight edge removes, per unit length,
/// (1 - pi/4) r^2: in all (1 - pi/4) L (r0^2 + r0 r1 + r1^2) / 3.
#[test]
fn a_fillet_that_grows_along_its_edge() {
    let base = 40.0 * 30.0 * 20.0;
    let v = volume("part p material PLA {\n  body = box(40, 30, h: 20)\n  r = fillet edges(body.top, body.side(+y)) 2..5\n}\n");
    let (a, b) = (2.0f64, 5.0f64);
    let removed = (1.0 - PI / 4.0) * 40.0 * (a * a + a * b + b * b) / 3.0;
    assert!((base - v - removed).abs() < 1e-5 * removed, "{} != {removed}", base - v);
}

#[test]
fn a_smooth_run_takes_one_thickness() {
    // A rounded corner thicker than the sides it runs into smoothly: the offsets would not
    // meet inside. Refused naming both, with every face of the run in the fix; the fix builds.
    let src = "part p material PLA {\n  body = box(80, 60, h: 40)\n  r = fillet body.edges(along: z) 8\n  w = shell body.top 2 with r.face: 4\n}\n";
    fails_with(src, "E0550", "runs on smoothly into");
    let m = evaluate(src);
    let r = rendered(&m, src);
    let fix = r.lines().find(|l| l.contains("= idea:")).expect("fix");
    let add = fix.split('`').nth(1).expect("the faces to add");
    for side in ["body.side(-y): 4", "body.side(+x): 4", "body.side(+y): 4", "body.side(-x): 4"] {
        assert!(add.contains(side), "{fix}");
    }
    let v = volume(&src.replace("r.face: 4", &format!("r.face: 4, {add}")));
    // Inside: a 72 x 52 rounded rectangle, corners 8 - 4 = 4, from the 2 mm floor up.
    let outer = 80.0 * 60.0 * 40.0 - (4.0 - PI) * 64.0 * 40.0;
    let inner = (72.0 * 52.0 - (4.0 - PI) * 16.0) * 38.0;
    close(v, outer - inner);
}
