//! A feature that meets the part only along a line or at a point builds (the two solids kept
//! touching, zero thickness between them) and is reported as W0536, with where and a move of
//! the feature that was tried and joins it (or, for a cut, leaves no wall of zero thickness).

use ploceus_eval::{Model, evaluate};

fn rendered(m: &Model, src: &str) -> String {
    m.diags.iter().map(|d| d.render(src, "t.weave")).collect()
}

fn built(src: &str) -> (Model, String) {
    let m = evaluate(src);
    let r = rendered(&m, src);
    assert_eq!(m.errors(), 0, "{r}");
    let b = m.parts[0].body.as_ref().expect("body");
    assert!(ploceus_kernel::check(b).is_valid(), "{:?}", ploceus_kernel::check(b).problems);
    (m, r)
}

/// The fix line's move (`move `x` by (dx, dy, dz) mm`) applied to `at {x, y, z}` in the
/// source: it then builds with no W0536, and an added shape joins soundly (no W0511 or W0516).
fn fix_builds(src: &str, r: &str, feature: &str, at: [f64; 3]) {
    let line = r.lines().find(|l| (l.contains("fix:") || l.contains("idea:")) && l.contains(&format!("move `{feature}` by ("))).unwrap_or_else(|| panic!("no move in:\n{r}"));
    let after = line.split(&format!("move `{feature}` by (")).nth(1).unwrap();
    let d: Vec<f64> = after.split(')').next().unwrap().split(", ").map(|x| x.parse().unwrap()).collect();
    let fmt = |a: [f64; 3]| format!("at {{x: {}, y: {}, z: {}}}", a[0], a[1], a[2]);
    let fixed = src.replace(&fmt(at), &fmt([at[0] + d[0], at[1] + d[1], at[2] + d[2]]));
    assert_ne!(fixed, src);
    let (_, r2) = built(&fixed);
    for code in ["W0536", "W0511", "W0516"] {
        assert!(!r2.contains(code), "the tried move gives {code}:\n{fixed}\n{r2}");
    }
}

#[test]
fn block_touching_along_an_edge_is_reported_with_a_move_that_joins_it() {
    let src = "part p material PLA {\n  body = box(20, 20, h: 10)\n  tab = add box(20, 20, h: 10) at {x: 20, y: 20, z: 0}\n}\n";
    let (m, r) = built(src);
    assert!(r.contains("W0536") && r.contains("only along a line") && r.contains("(10, 10, 5)"), "{r}");
    assert!(!r.contains("W0511"), "{r}");
    let v = ploceus_kernel::mass_props(m.parts[0].body.as_ref().unwrap()).volume;
    assert!((v - 8000.0).abs() < 1e-6, "{v}");
    fix_builds(src, &r, "tab", [20.0, 20.0, 0.0]);
}

/// Steps standing on each other's edges, a ball on a plate and a cone on its tip: each
/// reported, each with a move that then joins soundly (a sideways move that only rubs the
/// faces together joins by a sliver, W0516: not offered).
#[test]
fn edge_and_point_contacts_get_a_move_that_joins_soundly() {
    let stairs = "part p material PLA {\n  s1 = box(10, 20, h: 5) at {x: 0, y: 0, z: 0}\n  s2 = add box(10, 20, h: 5) at {x: 10, y: 0, z: 5}\n}\n";
    let (_, r) = built(stairs);
    assert!(r.contains("W0536") && r.contains("only along a line near (5, 0, 5)"), "{r}");
    fix_builds(stairs, &r, "s2", [10.0, 0.0, 5.0]);
    let ball = "part p material PLA {\n  plate = box(40, 40, h: 5)\n  ball = add sphere(d: 10) at {x: 0, y: 0, z: 10}\n}\n";
    let (_, r) = built(ball);
    assert!(r.contains("W0536") && r.contains("at a single point near (0, 0, 5)"), "{r}");
    fix_builds(ball, &r, "ball", [0.0, 0.0, 10.0]);
    let checker = "part p material PLA {\n  a = box(10, 10, h: 5) at {x: 0, y: 0, z: 0}\n  b = add box(10, 10, h: 5) at {x: 10, y: 10, z: 0}\n}\n";
    let (_, r) = built(checker);
    assert!(r.contains("W0536") && r.contains("(5, 5, 2.5)"), "{r}");
    fix_builds(checker, &r, "b", [10.0, 10.0, 0.0]);
}

/// Two pockets meeting on a corner line: the part stays one solid, but the wall between them
/// is pinched to nothing along that line. Reported though the part is not in pieces.
#[test]
fn pockets_meeting_on_a_line_are_reported() {
    let src = "part p material PLA {\n  base = box(40, 40, h: 20)\n  p1 = cut box(10, 10, h: 10) at {x: 5, y: 5, z: 10}\n  p2 = cut box(10, 10, h: 10) at {x: -5, y: -5, z: 10}\n}\n";
    let (m, r) = built(src);
    let b = m.parts[0].body.as_ref().unwrap();
    assert_eq!(b.shells.len(), 1);
    assert!((ploceus_kernel::mass_props(b).volume - 30000.0).abs() < 1e-6);
    assert!(r.contains("W0536") && r.contains("pinched to nothing along a line near (0, 0, 15)"), "{r}");
    assert!(!r.contains("p.p1: `p1` leaves"), "{r}");
    fix_builds(src, &r, "p2", [-5.0, -5.0, 10.0]);
}

/// A ring of blocks whose last block joins the first at its side but touches the one before
/// it only along a corner line: one solid, pinched along that line.
#[test]
fn an_add_touching_where_it_does_not_join_is_reported() {
    let src = "part p material PLA {\n  a = box(30, 10, h: 10) at {x: 15, y: 5, z: 0}\n  b = add box(10, 20, h: 10) at {x: 25, y: 20, z: 0}\n  c = add box(10, 10, h: 10) at {x: 15, y: 25, z: 0}\n  d = add box(10, 10, h: 10) at {x: 5, y: 15, z: 0}\n}\n";
    let (m, r) = built(src);
    assert_eq!(m.parts[0].body.as_ref().unwrap().shells.len(), 1, "{r}");
    assert!(r.contains("W0536") && r.contains("`d` touches `p` along a line near (10, 20, 5) without joining it there"), "{r}");
    assert!(!r.contains("W0511"), "{r}");
    let src2 = "part p material PLA {\n  a = box(30, 10, h: 10) at {x: 15, y: 5, z: 0}\n  b = add box(10, 20, h: 10) at {x: 25, y: 20, z: 0}\n  c = add box(20, 10, h: 10) at {x: 10, y: 25, z: 0}\n  d = add box(10, 10, h: 10) at {x: 5, y: 15, z: 0}\n}\n";
    let (m, r) = built(src2);
    assert_eq!(m.parts[0].body.as_ref().unwrap().shells.len(), 1, "{r}");
    assert!(!r.contains("W0536"), "a closed ring: {r}");
}

#[test]
fn hole_tangent_to_two_sides_is_reported_for_the_cut() {
    let src = "part p material PLA {\n  body = box(15, 30, h: 10)\n  hole = cut cylinder(d: 15, h: 10)\n}\n";
    let (_, r) = built(src);
    assert!(r.contains("W0536") && r.contains("leaves `p` with solids touching only along a line"), "{r}");
}

#[test]
fn a_clean_join_is_not_reported() {
    let (_, r) = built("part p material PLA {\n  body = box(20, 20, h: 10)\n  tab = add box(20, 20, h: 10) at {x: 15, y: 0, z: 0}\n}\n");
    assert!(!r.contains("W0536"), "{r}");
}
