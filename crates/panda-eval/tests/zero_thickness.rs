//! A feature that meets the part only along a line or at a point builds (the two solids kept
//! touching, zero thickness between them) and is reported as W0536, with where and a move of
//! the feature that was tried and joins it (or, for a cut, leaves no wall of zero thickness).

use panda_eval::{Model, evaluate};

fn rendered(m: &Model, src: &str) -> String {
    m.diags.iter().map(|d| d.render(src, "t.panda")).collect()
}

fn built(src: &str) -> (Model, String) {
    let m = evaluate(src);
    let r = rendered(&m, src);
    assert_eq!(m.errors(), 0, "{r}");
    let b = m.parts[0].body.as_ref().expect("body");
    assert!(panda_kernel::check(b).is_valid(), "{:?}", panda_kernel::check(b).problems);
    (m, r)
}

/// The fix line's move (`move `x` 0.2 mm along +y`) applied to the source: it then builds with
/// no W0536.
fn fix_builds(src: &str, r: &str, feature: &str, at: &str, moved: impl Fn(f64, &str) -> String) {
    let line = r.lines().find(|l| l.contains("fix:") && l.contains("move `")).unwrap_or_else(|| panic!("no move in:\n{r}"));
    let after = line.split(&format!("move `{feature}` ")).nth(1).expect("the move names the feature");
    let step: f64 = after.split(" mm").next().unwrap().parse().unwrap();
    let dir = after.split("along ").nth(1).unwrap().split(' ').next().unwrap();
    let fixed = src.replace(at, &moved(step, dir));
    let (_, r2) = built(&fixed);
    assert!(!r2.contains("W0536"), "the tried move still touches:\n{fixed}\n{r2}");
}

#[test]
fn block_touching_along_an_edge_is_reported_with_a_move_that_joins_it() {
    let at = "at {x: 20, y: 20, z: 0}";
    let src = format!("part p {{\n  body = box(20, 20, h: 10)\n  tab = add box(20, 20, h: 10) {at}\n}}\n");
    let (m, r) = built(&src);
    assert!(r.contains("W0536") && r.contains("only along a line") && r.contains("(10, 10, 5)"), "{r}");
    assert!(!r.contains("W0511"), "{r}");
    let v = panda_kernel::mass_props(m.parts[0].body.as_ref().unwrap()).volume;
    assert!((v - 8000.0).abs() < 1e-6, "{v}");
    fix_builds(&src, &r, "tab", at, |s, d| {
        let (mut x, mut y, mut z) = (20.0, 20.0, 0.0);
        match d {
            "+x" => x += s,
            "-x" => x -= s,
            "+y" => y += s,
            "-y" => y -= s,
            "+z" => z += s,
            _ => z -= s,
        }
        format!("at {{x: {x}, y: {y}, z: {z}}}")
    });
}

#[test]
fn hole_tangent_to_two_sides_is_reported_for_the_cut() {
    let src = "part p {\n  body = box(15, 30, h: 10)\n  hole = cut cylinder(d: 15, h: 10)\n}\n";
    let (_, r) = built(src);
    assert!(r.contains("W0536") && r.contains("leaves `p` with solids touching only along a line"), "{r}");
}

#[test]
fn a_clean_join_is_not_reported() {
    let (_, r) = built("part p {\n  body = box(20, 20, h: 10)\n  tab = add box(20, 20, h: 10) at {x: 15, y: 0, z: 0}\n}\n");
    assert!(!r.contains("W0536"), "{r}");
}
