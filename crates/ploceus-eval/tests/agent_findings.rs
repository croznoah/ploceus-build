//! What agents ran into in the unseen rounds, kept from coming back.

use ploceus_eval::{Model, evaluate};

fn codes(m: &Model) -> Vec<&str> {
    m.diags.iter().map(|d| d.code).collect()
}

#[test]
fn statements_may_share_a_line_and_start_on_the_brace_line() {
    let m = evaluate("part a { body = box(20, 20, 5); hole = cut hole(d: 3) on body.top through }\n");
    assert!(codes(&m).is_empty(), "{:?}", m.diags);
    assert_eq!(m.parts[0].features.len(), 2);
    // The first feature on the part's own line, the rest indented below it.
    let m = evaluate("part a { body = box(20, 20, 5)\n    boss = add cylinder(d: 6, h: 4) on body.top\n    hole = cut hole(d: 3) on boss.top\n      through\n}\n");
    assert!(codes(&m).is_empty(), "{:?}", m.diags);
    assert_eq!(m.parts[0].features.len(), 3);
}

#[test]
fn copies_turn_about_an_axis() {
    let one = "part a {\n  body = cylinder(d: 30, h: 10)\n  tooth = add box(4, 8, h: 10) at {x: 0, y: 16, z: 0}\n}\n";
    let v1 = evaluate(one).parts[0].body.as_ref().map(|b| ploceus_kernel::mass_props(b).volume).unwrap();
    let base = std::f64::consts::PI * 225.0 * 10.0;
    for axis in ["z", "body.side"] {
        let m = evaluate(&one.replace("z: 0}", &format!("z: 0}} repeat 6 around {axis}")));
        assert!(codes(&m).is_empty(), "{:?}", m.diags);
        let v = ploceus_kernel::mass_props(m.parts[0].body.as_ref().unwrap()).volume;
        assert!((v - base - 6.0 * (v1 - base)).abs() < 1e-3, "{axis}: {v} {v1}");
    }
    let m = evaluate(&one.replace("z: 0}", "z: 0} repeat 6"));
    assert_eq!(codes(&m), ["E0541"]);
    let m = evaluate(&one.replace("z: 0}", "z: 0} around z count 6"));
    assert!(m.diags[0].fix.as_deref().unwrap().contains("repeat 6 around z"), "{:?}", m.diags);
}

#[test]
fn accept_inside_a_part_names_that_part() {
    let src = "part a {\n  body = box(20, 20, 5)\n  far = add box(5, 5, 5) at {x: 0, y: 0, z: 20}\n  accept W0511 far \"joined by the other half\"\n}\n";
    let m = evaluate(src);
    assert!(!codes(&m).contains(&"W0511") && !codes(&m).contains(&"W0591"), "{:?}", m.diags);
    assert_eq!(m.accepted.len(), 1);
    // The part's own name in front reads the same.
    let m = evaluate(&src.replace("W0511 far", "W0511 a.far"));
    assert_eq!(m.accepted.len(), 1, "{:?}", m.diags);
}

#[test]
fn an_overlap_is_accepted_by_either_part() {
    let src = "part arm {\n  a = box(40, 10, 5)\n}\npart post {\n  p = box(10, 10, 20) at {x: 10, y: 0, z: 0}\n}\n";
    assert_eq!(codes(&evaluate(src)), ["W0520"]);
    for part in ["arm", "post"] {
        let m = evaluate(&format!("{src}accept W0520 {part} \"pressed in\"\n"));
        assert!(codes(&m).is_empty(), "{:?}", m.diags);
    }
}

#[test]
fn a_measure_at_its_limit_passes() {
    let m = evaluate("part a {\n  body = box(20, 20, 5)\n}\ncheck height(a) >= 5.00000004\ncheck height(a) >= 5.01\ncheck visible(a.body.top)\n");
    assert_eq!(m.checks.iter().map(|c| c.pass).collect::<Vec<_>>(), [Some(true), Some(false), Some(true)]);
}

#[test]
fn what_stood_on_a_failed_feature_is_no_finding() {
    let m = evaluate("part a {\n  body = box(20, 20, 5)\n  post = add box(5, 5, h: 5, q: 1) on body.top\n  cap = add box(5, 5, 5) at {x: 0, y: 0, z: 10}\n}\n");
    assert_eq!(codes(&m), ["E0321"], "{:?}", m.diags);
}

#[test]
fn raised_letters_on_an_upright_wall_print() {
    let src = "printer { nozzle: 0.4 mm }\npart a {\n  body = box(60, 6, 20)\n  name = add text(\"SOCKET\", h: 0.6, size: 8) on body.side(-y)\n}\n";
    let m = evaluate(src);
    assert!(codes(&m).is_empty(), "{:?}", m.diags);
    // Standing out further than two lines, their undersides do sag.
    let m = evaluate(&src.replace("h: 0.6", "h: 3"));
    assert!(codes(&m).contains(&"W0751"), "{:?}", m.diags);
}
