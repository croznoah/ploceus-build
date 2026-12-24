//! What reads naturally and has one meaning is taken as written: `if … then … else`, `pow`,
//! how high a face lies, one copy's face, `along` in a load.

use ploceus_eval::{Model, evaluate};

fn built(src: &str) -> Model {
    let m = evaluate(src);
    assert!(!m.diags.iter().any(|d| d.code.starts_with('E')), "{:?}", m.diags);
    m
}

fn volume(src: &str) -> f64 {
    ploceus_kernel::mass_props(built(src).parts.last().unwrap().body.as_ref().unwrap()).volume
}

fn refused(src: &str) -> String {
    let m = evaluate(src);
    let d = m.diags.iter().find(|d| d.code.starts_with('E')).unwrap_or_else(|| panic!("built: {src}"));
    format!("{} {} / {}", d.code, d.message, d.fix.clone().unwrap_or_default())
}

#[track_caller]
fn near(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-6 * b.abs().max(1.0), "{a} {b}");
}

#[test]
fn one_value_or_the_other() {
    let of = |w: f64| volume(&format!("param w = {w}\nlet t = if w > 40 then 5 else 2\npart p material PETG {{ a = box(10, 10, h: t + (if w == 50 then 1 else 0)) }}\n"));
    near(of(30.0), 200.0);
    near(of(45.0), 500.0);
    near(of(50.0), 600.0);
    // In a `for`, for its first and last; one inside another; and only the one taken is worked out.
    near(volume("part p material PETG {\n  a = box(100, 10, h: 1)\n  for i in 1..3: b[i] = add box(2, 2, h: if i == 1 then 3 else if i == 3 then 5 else 4) at {x: i * 10, y: 0, z: 1}\n}\n"), 1000.0 + 4.0 * 12.0);
    near(volume("param n = 0\npart p material PETG { a = box(10, 10, h: if n == 0 then 3 else 12 / n) }\n"), 300.0);
    // In a list of points.
    near(volume("part p material PETG { a = polygon([for i in 0..3: if i < 2 then [i * 10, 0] else [30 - i * 10, 10]], h: 2) }\n"), 200.0);
}

#[test]
fn a_half_written_condition_says_its_form() {
    assert!(refused("part p material PETG { a = box(10, 10, h: if 3 > 2 then 4) }\n").contains("both always written"));
    assert!(refused("part p material PETG { a = box(10, 10, h: if 3 then 4 else 5) }\n").contains("compare two values"));
}

#[test]
fn powers() {
    near(volume("part p material PETG { a = box(pow(2, 3), pow(4, 0.5), h: pow(10, -1) * 10) }\n"), 16.0);
    near(volume("param w = 3 mm\npart p material PETG { a = box(pow(w, 2) / w, 1, h: 1) }\n"), 3.0);
    assert!(refused("part p material PETG { a = box(pow(-2, 0.5), 1, h: 1) }\n").contains("not a number"));
    assert!(refused("part p material PETG { a = box(2 ^ 3, 1, h: 1) }\n").contains("pow(x, 3)"));
}

#[test]
fn how_high_a_face_lies() {
    let m = built("part a material PETG { p = box(40, 40, h: 7) at {x: 5, y: 0, z: 3} }\npart b material PETG { q = box(10, 10, h: 2) at {x: 0, y: 0, z: a.p.top.z}\n  r = add box(x: 4, y: 4, z: 2) at {x: a.p.side(+x).x, y: 0, z: q.bottom.z} }\n");
    let (lo, hi) = m.parts[1].body.as_ref().unwrap().bounds().unwrap();
    near(lo.z, m.parts[0].body.as_ref().unwrap().bounds().unwrap().1.z);
    near(hi.x, 25.0 + 2.0);
    let said = refused("part a material PETG { p = box(40, 40, h: 7)\n q = add box(3, 3, h: 3) at {x: p.top.x, y: 0, z: 7} }\n");
    assert!(said.contains("p.top.z") && said.contains("p.center.x"), "{said}");
}

#[test]
fn a_copy_s_face_by_its_number() {
    let src = |f: &str| format!("part a material PETG {{ p = box(80, 20, h: 6)\n  h = cut hole(d: 5) on p.top at [{{x: -20, y: 0}}, {{x: 25, y: 0}}] through }}\nfixed a.p.side(-x)\nload 30 N on {f} toward -z\ncheck stress(a) <= 30 MPa\n");
    let d = |f: &str| { let m = built(&src(f)); assert_eq!(m.loads[0].loads.len(), 1); format!("{:?}", m.loads[0].loads[0].point) };
    assert_eq!(d("a.h.bore[2]"), d("a.h[2].bore"));
    assert_ne!(d("a.h.bore[2]"), d("a.h[1].bore"));
}

#[test]
fn a_load_goes_along_a_direction_too() {
    let of = |w: &str| format!("{:?}", built(&format!("part a material PETG {{ p = box(80, 20, h: 6) }}\nfixed a.p.side(-x)\nload 30 N on a.p.top {w} -z\n")).loads[0].loads[0].direction);
    assert_eq!(of("along"), of("toward"));
    let said = refused("part a material PETG { p = box(80, 20, h: 6) }\nfixed a.p.side(-x)\nload 30 N on a.p.top, a.p.side(+x)\n");
    assert!(said.contains("look different ways") && said.contains("line for each"), "{said}");
}

#[test]
fn a_tube_by_its_diameter_and_a_length_in_words() {
    near(volume("part p material PETG { a = tube(d: 10, id: 6, h: 5) }\n"), volume("part p material PETG { a = tube(od: 10, id: 6, h: 5) }\n"));
    near(volume("part p material PETG { a = std.v_slot(\"2020\", length: 40) }\n"), volume("part p material PETG { a = std.v_slot(\"2020\", l: 40) }\n"));
}

#[test]
fn what_is_pushed_on_and_held_at_once_is_said() {
    let codes = |fixed: &str, load: &str| evaluate(&format!("part a material PETG {{ p = box(80, 20, h: 6) }}\nfixed {fixed}\nload 30 N on {load}\n")).diags.iter().map(|d| d.code.to_string()).collect::<Vec<_>>();
    assert_eq!(codes("a.p.bottom", "a.p.bottom toward +z"), ["W0647"]);
    assert!(codes("a.p.side(-x)", "a.p.top toward -z").is_empty());
    // A `fixed` line that could not be read is the one thing wrong: not also "nothing holds it".
    assert_eq!(codes("a.p.nothere", "a.p.top toward -z"), ["E0641"]);
}

#[test]
fn a_plain_value_that_fails_is_shown() {
    let m = built("part a material PETG { p = box(80, 20, h: 6) }\ncheck material(PETG).E >= 9 GPa\n");
    assert!(m.checks[0].pass == Some(false) && m.checks[0].detail.contains("is 2 GPa"), "{}", m.checks[0].detail);
}
