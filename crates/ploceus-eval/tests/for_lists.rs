//! `[for i in lo..hi: …]`: lists worked out from a formula, so a curve follows its params.

use ploceus_eval::evaluate;

fn volume(src: &str) -> f64 {
    let m = evaluate(src);
    assert!(!m.diags.iter().any(|d| d.code.starts_with('E')), "{:?}", m.diags);
    ploceus_kernel::mass_props(m.parts[0].body.as_ref().unwrap()).volume
}

fn refused(src: &str) -> (String, String) {
    let m = evaluate(src);
    let d = m.diags.iter().find(|d| d.code.starts_with('E')).unwrap_or_else(|| panic!("built: {src}"));
    (d.code.to_string(), format!("{} / {}", d.message, d.fix.clone().unwrap_or_default()))
}

#[test]
fn a_formula_makes_the_same_shape_as_its_points_written_out() {
    let by_hand = volume("part p material PLA {\n  a = polygon([[0, 0], [10, 1], [20, 4], [30, 9], [30, -5]], h: 4)\n}\n");
    let by_rule = volume("param n = 3\npart p material PLA {\n  a = polygon([for i in 0..n: [i * 10, i * i], [30, -5]], h: 4)\n}\n");
    assert!((by_hand - by_rule).abs() < 1e-9, "{by_hand} {by_rule}");
    // In a `let`, for a smooth outline, and for places.
    let round = volume("let ring = [for i in 0..23: [20 * cos(i * 15), 20 * sin(i * 15)]]\npart p material PLA {\n  a = spline(ring, h: 5)\n}\n");
    assert!((round / (std::f64::consts::PI * 400.0 * 5.0) - 1.0).abs() < 1e-3, "{round}");
    let holes = volume("part p material PLA {\n  a = box(60, 20, h: 4)\n  b = cut box(2, 2, h: 4) on a.top at [for i in -2..2: {x: i * 10, y: i}]\n}\n");
    assert!((holes - (4800.0 - 5.0 * 16.0)).abs() < 1e-6, "{holes}");
}

#[test]
fn one_inside_another_counts_both() {
    let v = volume("part p material PLA {\n  a = box(60, 60, h: 4)\n  b = cut box(2, 2, h: 4) on a.top at [for i in 0..2: for j in 0..3: {x: i * 6, y: j * 6}]\n}\n");
    assert!((v - (14400.0 - 12.0 * 16.0)).abs() < 1e-6, "{v}");
}

#[test]
fn mistakes_are_named() {
    let list = |l: &str| format!("param n = 3\npart p material PLA {{\n  a = polygon({l}, h: 4)\n}}\n");
    for (l, code, says) in [
        ("[for i in 0..2.5: [i, 0]]", "E0303", "whole numbers"),
        ("[for i in 3..0: [i, 0]]", "E0303", "0..3"),
        ("[for i in 0..100000: [i, 0]]", "E0303", "more than"),
        ("[for i in 0: [i, 0]]", "E0303", "0..8"),
        ("[for i 0..3: [i, 0]]", "E0101", "for i in 0..8"),
        ("[for n in 0..3: [n, n * n]]", "E0205", "same name"),
        ("[for i in 0..3: [i, i * k]]", "E0206", "`k`"),
    ] {
        let (c, m) = refused(&list(l));
        assert!(c == code && m.contains(says), "{l}: {c} {m}");
    }
}

#[test]
fn angles_from_sides() {
    // 3-4-5: each side worked back from the angle.
    let v = volume("part p material PLA {\n  a = box(10 * cos(atan2(4, 3)), 10 * sin(atan(4 / 3)), h: 10 * cos(asin(0.8) + acos(0.6) - 53.13010235415598))\n}\n");
    assert!((v - 6.0 * 8.0 * 6.0).abs() < 1e-6, "{v}");
    let (c, m) = refused("part p material PLA {\n  a = box(5, 5, h: asin(1.2))\n}\n");
    assert!(c == "E0315" && m.contains("sine of 1.2"), "{c} {m}");
}
