//! Refusals that name their real cause: a blend with no room because an earlier blend narrowed
//! the face at the corner, and a profile side used up by the rounds at its two ends.

use panda_eval::fixes::{self, BUILDS};
use panda_eval::{Model, evaluate_in};
use std::time::Duration;

fn built(src: &str) -> Model {
    let mut m = evaluate_in(src, None);
    fixes::verify(&mut m, src, None, Duration::from_secs(120));
    m
}

/// A second chamfer at a corner an earlier one already cut into: the earlier one is named, and
/// the fix makes both in one line (tried), not just a smaller size.
#[test]
fn a_blend_narrowed_by_an_earlier_blend_says_so_and_offers_one_line() {
    let src = "part shelf {\n  seat  = box(60, 31.1, h: 4) at {x: 0, y: 12.75, z: 0}\n  lip   = add polygon([-2.8, 0], [-0.3, 0], [-0.3, -9], [-1.8, -9], [-2.8, -8], h: 60) at {x: -30, y: 0, z: 0} along +x\n  foot  = chamfer edges(seat.side(-x), seat) 0.4\n  foot2 = chamfer edges(seat.side(-x), lip) 0.4\n}\n";
    let m = built(src);
    let d = m.diags.iter().find(|d| d.code == "E0520").unwrap_or_else(|| panic!("{:?}", m.diags.iter().map(|d| &d.message).collect::<Vec<_>>()));
    assert!(d.message.contains("`foot` already cut into seat.side(-x) at this corner"), "{}", d.message);
    let fix = d.fix.clone().unwrap();
    let line = "foot = chamfer edges(seat.side(-x), [seat, lip]) 0.4";
    assert!(fix.contains(&format!("`{line}`{BUILDS}")), "{fix}");
    // Applied, both lines become that one, and it builds.
    let applied = fixes::apply_offered(&m, d, src, line).expect("applies");
    assert!(!applied.contains("foot2"), "{applied}");
    assert_eq!(evaluate_in(&applied, None).errors(), 0, "{applied}");
}

/// A side of an outline used up by the rounds at its two ends: said as gone, with its length
/// and the radii, and the rounds that took its place offered (tried) instead of an unrelated
/// side.
#[test]
fn a_side_used_up_by_its_rounds_says_so() {
    let src = "part p {\n  body = box(x: 40, y: 10, z: 40) at {x: 0, y: 5, z: 0}\n  feet = add polygon([-2, 9], [-40, 9, 7], [-40, 27, 3.5], [-33, 27, 3.5], [-33, 16, 2], [-10, 16], [-2, 16], h: 11) at {x: 0, y: 0, z: 0} along +x\n  soft = fillet edges(feet.side(3), feet) 1\n}\n";
    let m = built(src);
    let d = m.diags.iter().find(|d| d.code == "E0514").unwrap_or_else(|| panic!("{:?}", m.diags.iter().map(|d| &d.message).collect::<Vec<_>>()));
    assert!(d.message.contains("that side is gone: it is 7 mm long and the 3.5 mm rounds at points 3 and 4 use all of it"), "{}", d.message);
    let fix = d.fix.clone().unwrap();
    assert!(fix.contains("make a radius at point 3 or 4 smaller"), "{fix}");
    assert!(!fix.contains("side(7)"), "{fix}");
    let code = "[feet.round(3), feet.round(4)]";
    assert!(fix.contains(&format!("`{code}`{BUILDS}")), "{fix}");
    // Applied, only the face name is put right, inside `edges(…)`.
    let applied = fixes::apply_offered(&m, d, src, code).expect("applies");
    assert!(applied.contains("soft = fillet edges([feet.round(3), feet.round(4)], feet) 1"), "{applied}");
    // A side with a flat left keeps its name.
    let flat = src.replace("[-33, 27, 3.5]", "[-33, 27, 2]");
    assert!(!evaluate_in(&flat, None).diags.iter().any(|d| d.code == "E0514"));
}

/// The same corner at two sizes: the one line is offered at the earlier one's size (tried),
/// ahead of shrinking the second; it says so. Its fix never ends mid-sentence.
#[test]
fn a_blend_narrowed_at_a_corner_by_one_of_another_size_offers_one_line_at_one_size() {
    let src = "part shelf {\n  seat  = box(60, 31.1, h: 4) at {x: 0, y: 12.75, z: 0}\n  lip   = add polygon([-2.8, 0], [-0.3, 0], [-0.3, -9], [-1.8, -9], [-2.8, -8], h: 60) at {x: -30, y: 0, z: 0} along +x\n  foot  = chamfer edges(seat.side(-x), seat) 0.5\n  foot2 = chamfer edges(seat.side(-x), lip) 0.4\n}\n";
    let m = built(src);
    let d = m.diags.iter().find(|d| d.code == "E0520").unwrap_or_else(|| panic!("{:?}", m.diags.iter().map(|d| &d.message).collect::<Vec<_>>()));
    let fix = d.fix.clone().unwrap();
    let line = "foot = chamfer edges(seat.side(-x), [seat, lip]) 0.5";
    assert!(fix.starts_with("`foot` and this chamfer meet at the corner") && fix.contains("at one size (`foot`'s)") && fix.contains(&format!("`{line}`{BUILDS}")), "{fix}");
    let applied = fixes::apply_offered(&m, d, src, line).expect("applies");
    assert_eq!(evaluate_in(&applied, None).errors(), 0, "{applied}");
}

/// A chamfer on one edge of a thin face and one on the opposite edge: the earlier one is named,
/// but they do not meet at a corner, and making both in one line cannot help (together they
/// need more than the face is wide), so that is not offered.
#[test]
fn blends_on_opposite_edges_of_a_thin_face_need_more_than_it_has() {
    let src = "part tag {\n  plate = box(40, 20, h: 1.6)\n  top_c = chamfer edges(plate.side(-y), plate.top) 0.9\n  bot_c = chamfer edges(plate.side(-y), plate.bottom) 0.9\n}\n";
    let m = built(src);
    let d = m.diags.iter().find(|d| d.code == "E0520").unwrap_or_else(|| panic!("{:?}", m.diags.iter().map(|d| &d.message).collect::<Vec<_>>()));
    assert!(d.message.contains("`top_c` already cut into plate.side(-y) along this edge"), "{}", d.message);
    let fix = d.fix.clone().unwrap();
    assert!(!fix.contains(fixes::BOTH_LINES) && !fix.contains("meet at the corner") && fix.contains("together need more than it is wide"), "{fix}");
}

/// The gone side named as `feet.side(3).edges`: the rounds offered each with `.edges`, which
/// builds (a list has no `.edges`).
#[test]
fn a_gone_side_named_with_its_edges_offers_each_rounds_edges() {
    let src = "part p {\n  feet = polygon([-2, 9], [-40, 9, 7], [-40, 27, 3.5], [-33, 27, 3.5], [-33, 16, 2], [-10, 16], [-2, 16], h: 11)\n  soft = fillet feet.side(3).edges 1\n}\n";
    let m = built(src);
    let d = m.diags.iter().find(|d| d.code == "E0514").unwrap_or_else(|| panic!("{:?}", m.diags.iter().map(|d| &d.message).collect::<Vec<_>>()));
    let code = "[feet.round(3), feet.round(4)]";
    let fix = d.fix.clone().unwrap();
    assert!(fix.contains(&format!("`{code}`{BUILDS}")), "{fix}");
    let applied = fixes::apply_offered(&m, d, src, code).expect("applies");
    assert!(applied.contains("soft = fillet [feet.round(3).edges, feet.round(4).edges] 1"), "{applied}");
    assert_eq!(evaluate_in(&applied, None).errors(), 0, "{applied}");
}
