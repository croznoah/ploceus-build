//! Contact and wear points: Archard wear of a mechanism's pins from the joint forces over its
//! cycle (`check wear(…)`), and the rubbing of a run with momentum, against closed forms.

use panda_eval::{Model, evaluate};

fn check<'a>(m: &'a Model, start: &str) -> &'a panda_eval::CheckReport {
    m.checks.iter().find(|c| c.text.starts_with(start)).unwrap_or_else(|| panic!("no check `{start}` in {:?}", m.checks.iter().map(|c| &c.text).collect::<Vec<_>>()))
}
fn num_after(s: &str, key: &str) -> f64 {
    let i = s.find(key).unwrap_or_else(|| panic!("no `{key}` in {s}")) + key.len();
    let w: String = s[i..].trim_start().chars().take_while(|c| c.is_ascii_digit() || matches!(c, '.' | '-' | 'e')).collect();
    w.parse().unwrap_or_else(|_| panic!("no number after `{key}` in {s}"))
}

/// An arm on a 4 mm pin hole 8 long, swung 0..90 degrees about z, pushed sideways with 10 N.
const ARM: &str = "part base material PLA {\n  b = box(30, 30, h: 4) at {x: 0, y: 0, z: -4}\n}\npart arm material PLA {\n  hub = cylinder(d: 10, h: 8)\n  bar = add box(40, 6, h: 8) at {x: 23, y: 0, z: 0}\n  bore = cut hole(d: 4) on hub.top through\n}\nassembly {\n  arm hinge +z at {x: 0, y: 0} range [0, 90]\n}\nloadcase push {\n  load 10 N at {x: 40, y: 0, z: 8} toward +y\n}\n";

#[test]
fn a_pin_wears_by_archards_law() {
    let src = format!("{ARM}check wear(arm, case: push, cycles: 100000) <= 0.1 mm\n");
    let m = evaluate(&src);
    assert_eq!(m.errors(), 0, "{:#?}", m.diags);
    let c = check(&m, "wear(arm");
    assert_eq!(c.pass, Some(true), "{}", c.detail);
    // The hinge carries the 10 N push across its axis (the weight lies along it). Pressure on the
    // pin's projected area 10 / (4 x 8); sliding at its surface 2 mm x pi/2 there and back.
    let k = panda_sim::wear::wear_rate("PLA").unwrap();
    let want = panda_sim::wear::depth(k, 10.0 / 32.0, 2.0 * std::f64::consts::PI) * 1e5;
    let got = num_after(&c.detail, "wear is");
    assert!((got - want).abs() < 0.03 * want, "{got} vs {want}: {}", c.detail);
    assert!(c.detail.contains("at the `arm` hinge") && c.detail.contains("its 4 mm pin 8 mm long") && c.detail.contains("up to 10 N"), "{}", c.detail);
    assert!(c.detail.contains("there and back") && c.detail.contains("Archard"), "{}", c.detail);
    // Ten times the cycles, ten times as deep; a nylon arm wears far less.
    let m10 = evaluate(&format!("{ARM}check wear(arm, case: push, cycles: 1000000) <= 1 mm\n"));
    let got10 = num_after(&check(&m10, "wear(arm").detail, "wear is");
    assert!((got10 - 10.0 * want).abs() < 0.02 * got10, "{got10} vs {}", 10.0 * got);
    let ny = evaluate(&format!("{}check wear(arm, case: push, cycles: 100000) <= 0.1 mm\n", ARM.replace("part arm material PLA", "part arm material nylon").replace("part base material PLA", "part base material nylon")));
    let gn = num_after(&check(&ny, "wear(arm").detail, "wear is");
    assert!(gn < 0.2 * got, "nylon {gn} vs PLA {got}");
}

#[test]
fn a_puck_sliding_down_a_slope_says_what_it_rubs_and_wears() {
    let src = "part puck material PLA {\n  b = box(20, 20, h: 5)\n}\ncheck stays_put(puck, slope: 40 deg)\n";
    let m = evaluate(src);
    let c = check(&m, "stays_put(puck");
    assert_eq!(c.pass, Some(false), "{}", c.detail);
    assert!(c.detail.contains("rubs the floor") && c.detail.contains("peak") && c.detail.contains("s in contact") && c.detail.contains("mm³"), "{}", c.detail);
}
