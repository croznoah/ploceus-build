//! Refusals that name their real cause: a blend with no room because an earlier blend narrowed
//! the face at the corner, and a profile side used up by the rounds at its two ends.

use ploceus_eval::fixes::{self, BUILDS};
use ploceus_eval::{Model, evaluate_in};
use std::time::Duration;

fn built(src: &str) -> Model {
    let mut m = evaluate_in(src, None);
    fixes::verify(&mut m, src, None, Duration::from_secs(120));
    m
}

/// A second chamfer at a corner an earlier one cut into. It was refused ("`foot` already cut
/// into seat.side(-x) at this corner, leaving it only 0.18 mm wide"), but only because the
/// first chamfer stopped with a flat cap short of the lip's bevel it runs into, leaving a step
/// (0.4^3/6 mm^3) in the way. Ending on that bevel, the first is exact and the second has room:
/// both build, and so does the one line that makes both.
#[test]
fn a_second_chamfer_at_a_corner_the_first_ended_on_builds() {
    let src = "part shelf material PLA {\n  seat  = box(60, 31.1, h: 4) at {x: 0, y: 12.75, z: 0}\n  lip   = add polygon([-2.8, 0], [-0.3, 0], [-0.3, -9], [-1.8, -9], [-2.8, -8], h: 60) at {x: -30, y: 0, z: 0} along +x\n  foot  = chamfer edges(seat.side(-x), seat) 0.4\n  foot2 = chamfer edges(seat.side(-x), lip) 0.4\n}\n";
    let volume = |src: &str| {
        let m = evaluate_in(src, None);
        assert_eq!(m.errors(), 0, "{src}: {:?}", m.diags.iter().map(|d| &d.message).collect::<Vec<_>>());
        let b = m.parts[0].body.as_ref().expect("body");
        assert!(ploceus_kernel::check(b).problems.is_empty(), "{src}: {:?}", ploceus_kernel::check(b).problems);
        ploceus_kernel::mass_props(b).volume
    };
    let both = volume(src);
    let plain = volume(&src.replace("  foot  = chamfer edges(seat.side(-x), seat) 0.4\n  foot2 = chamfer edges(seat.side(-x), lip) 0.4\n", ""));
    let first = volume(&src.replace("  foot2 = chamfer edges(seat.side(-x), lip) 0.4\n", ""));
    // The first alone: 0.08 mm^2 along 75.7 mm of outline, less the overlap at its three
    // outside corners (0.4^3/3 each), and run on to the lip's 45 degree bevel below the
    // corner (0.4^3/6).
    let c: f64 = 0.4;
    let want = c * c / 2.0 * 75.7 - 3.0 * c.powi(3) / 3.0 + c.powi(3) / 6.0;
    assert!((plain - first - want).abs() < 1e-6, "{} != {want}", plain - first);
    assert!(both < first - 0.1, "{both} {first}");
    volume(&src.replace("  foot  = chamfer edges(seat.side(-x), seat) 0.4\n  foot2 = chamfer edges(seat.side(-x), lip) 0.4\n", "  foot = chamfer edges(seat.side(-x), [seat, lip]) 0.4\n"));
}

/// A side of an outline used up by the rounds at its two ends: said as gone, with its length
/// and the radii, and the rounds that took its place offered (tried) instead of an unrelated
/// side.
#[test]
fn a_side_used_up_by_its_rounds_says_so() {
    let src = "part p material PLA {\n  body = box(x: 40, y: 10, z: 40) at {x: 0, y: 5, z: 0}\n  feet = add polygon([-2, 9], [-40, 9, 7], [-40, 27, 3.5], [-33, 27, 3.5], [-33, 16, 2], [-10, 16], [-2, 16], h: 11) at {x: 0, y: 0, z: 0} along +x\n  soft = fillet edges(feet.side(3), feet) 1\n}\n";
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

/// The same corner at two sizes (refused before for the same flat-cap step): both build.
#[test]
fn a_second_chamfer_of_another_size_at_that_corner_builds() {
    let src = "part shelf material PLA {\n  seat  = box(60, 31.1, h: 4) at {x: 0, y: 12.75, z: 0}\n  lip   = add polygon([-2.8, 0], [-0.3, 0], [-0.3, -9], [-1.8, -9], [-2.8, -8], h: 60) at {x: -30, y: 0, z: 0} along +x\n  foot  = chamfer edges(seat.side(-x), seat) 0.5\n  foot2 = chamfer edges(seat.side(-x), lip) 0.4\n}\n";
    let m = built(src);
    assert_eq!(m.errors(), 0, "{:?}", m.diags.iter().map(|d| &d.message).collect::<Vec<_>>());
    let b = m.parts[0].body.as_ref().expect("body");
    assert!(ploceus_kernel::check(b).problems.is_empty(), "{:?}", ploceus_kernel::check(b).problems);
}

/// A chamfer on one edge of a thin face and one on the opposite edge: the earlier one is named,
/// but they do not meet at a corner, and making both in one line cannot help (together they
/// need more than the face is wide), so that is not offered.
#[test]
fn blends_on_opposite_edges_of_a_thin_face_need_more_than_it_has() {
    let src = "part tag material PLA {\n  plate = box(40, 20, h: 1.6)\n  top_c = chamfer edges(plate.side(-y), plate.top) 0.9\n  bot_c = chamfer edges(plate.side(-y), plate.bottom) 0.9\n}\n";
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
    let src = "part p material PLA {\n  feet = polygon([-2, 9], [-40, 9, 7], [-40, 27, 3.5], [-33, 27, 3.5], [-33, 16, 2], [-10, 16], [-2, 16], h: 11)\n  soft = fillet feet.side(3).edges 1\n}\n";
    let m = built(src);
    let d = m.diags.iter().find(|d| d.code == "E0514").unwrap_or_else(|| panic!("{:?}", m.diags.iter().map(|d| &d.message).collect::<Vec<_>>()));
    let code = "[feet.round(3), feet.round(4)]";
    let fix = d.fix.clone().unwrap();
    assert!(fix.contains(&format!("`{code}`{BUILDS}")), "{fix}");
    let applied = fixes::apply_offered(&m, d, src, code).expect("applies");
    assert!(applied.contains("soft = fillet [feet.round(3).edges, feet.round(4).edges] 1"), "{applied}");
    assert_eq!(evaluate_in(&applied, None).errors(), 0, "{applied}");
}
